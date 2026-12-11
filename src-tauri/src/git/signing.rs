//! Commit signing: the git-config settings, signing new commits, and
//! whether existing commits carry a signature (and of what kind).
//!
//! Every commit the app makes goes through [`write_commit`]. With
//! `commit.gpgsign` on it signs as git does, with the tool `gpg.format` names:
//! `gpg` (openpgp, the default), `ssh-keygen -Y sign` (ssh) or `gpgsm` (x509),
//! honouring `gpg.program`, `gpg.<format>.program` and `user.signingkey`. A
//! commit that should be signed and can't be is refused, never made unsigned.
//! Verifying signatures is a later enhancement.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use git2::{Commit, Oid, Repository, Signature, Tree};

use super::dto::{SignatureStatus, SigningConfig};
use crate::error::CommitmentError;

/// Create a commit, as `repo.commit` does (moving `update_ref`, usually
/// HEAD, to it), signed when the repository's `commit.gpgsign` says so.
pub fn write_commit(
    repo: &Repository,
    update_ref: Option<&str>,
    author: &Signature<'_>,
    committer: &Signature<'_>,
    message: &str,
    tree: &Tree<'_>,
    parents: &[&Commit<'_>],
) -> Result<Oid, CommitmentError> {
    let sign = repo
        .config()
        .and_then(|c| c.get_bool("commit.gpgsign"))
        .unwrap_or(false);
    if !sign {
        return Ok(repo.commit(update_ref, author, committer, message, tree, parents)?);
    }
    let buffer = repo.commit_create_buffer(author, committer, message, tree, parents)?;
    let content = buffer.as_str().ok_or_else(|| {
        CommitmentError::Refused("Couldn't sign a commit that isn't UTF-8.".into())
    })?;
    let signature = sign_buffer(repo, content, committer)?;
    let oid = repo.commit_signed(content, &signature, None)?;
    if let Some(name) = update_ref {
        let kind = if parents.is_empty() {
            "commit (initial)"
        } else {
            "commit"
        };
        move_ref(repo, name, oid, message, kind)?;
    }
    Ok(oid)
}

/// Point `name` (resolving HEAD to its branch, even an unborn one) at `oid`,
/// with a reflog entry like git's ("commit: <summary>").
pub(crate) fn move_ref(
    repo: &Repository,
    name: &str,
    oid: Oid,
    message: &str,
    kind: &str,
) -> Result<(), CommitmentError> {
    let summary = message.lines().next().unwrap_or_default();
    let log = format!("{kind}: {summary}");
    let mut target = name.to_string();
    // Follow symbolic refs (HEAD → refs/heads/main), which may not exist yet.
    for _ in 0..5 {
        match repo.find_reference(&target) {
            Ok(r) => match r.symbolic_target() {
                Some(next) => target = next.to_string(),
                None => break,
            },
            Err(_) => break,
        }
    }
    repo.reference(&target, oid, true, &log)?;
    Ok(())
}

/// Sign `content` (a commit buffer) the way git would with this repository's
/// config, returning the armored signature.
fn sign_buffer(
    repo: &Repository,
    content: &str,
    committer: &Signature<'_>,
) -> Result<String, CommitmentError> {
    let cfg = repo.config()?;
    let format = cfg
        .get_string("gpg.format")
        .unwrap_or_else(|_| "openpgp".into());
    let key = cfg.get_string("user.signingkey").ok();
    let refuse = |why: String| CommitmentError::Refused(format!("Couldn't sign the commit: {why}"));
    match format.as_str() {
        "ssh" => {
            let program = cfg
                .get_string("gpg.ssh.program")
                .unwrap_or_else(|_| "ssh-keygen".into());
            let key = key.ok_or_else(|| {
                refuse("signing with SSH needs a key (user.signingkey) in git config.".into())
            })?;
            sign_ssh(&tool(&program), &key, content).map_err(refuse)
        }
        other => {
            let (program, default) = if other == "x509" {
                ("gpg.x509.program", "gpgsm")
            } else {
                ("gpg.openpgp.program", "gpg")
            };
            let program = cfg
                .get_string(program)
                .or_else(|_| cfg.get_string("gpg.program"))
                .unwrap_or_else(|_| default.into());
            // No key set: the committer, as git does.
            let key = key.unwrap_or_else(|| {
                format!(
                    "{} <{}>",
                    committer.name().unwrap_or_default(),
                    committer.email().unwrap_or_default()
                )
            });
            sign_gpg(&tool(&program), &key, content).map_err(refuse)
        }
    }
}

/// `gpg --status-fd=2 -bsau <key>` with the buffer on stdin (gpgsm takes the
/// same arguments).
fn sign_gpg(program: &Path, key: &str, content: &str) -> Result<String, String> {
    let mut child = command(program)
        .args(["--status-fd=2", "-bsau", key])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{} couldn't run ({e}).", program.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(content.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let status = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() || !status.contains("SIG_CREATED") {
        return Err(last_line(&status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `ssh-keygen -Y sign -n git -f <key> <file>`, as git does. The key is a path
/// to a key file, or a literal public key (`ssh-ed25519 AAAA…`, optionally
/// `key::`-prefixed) whose private half is in the SSH agent.
fn sign_ssh(program: &Path, key: &str, content: &str) -> Result<String, String> {
    let dir = scratch_dir().map_err(|e| e.to_string())?;
    let buffer = dir.join("commit");
    std::fs::write(&buffer, content).map_err(|e| e.to_string())?;
    let literal = key.strip_prefix("key::").unwrap_or(key);
    let mut cmd = command(program);
    cmd.args(["-Y", "sign", "-n", "git"]);
    if literal.starts_with("ssh-") || literal.starts_with("ecdsa-") || literal.starts_with("sk-") {
        let pubkey = dir.join("key.pub");
        std::fs::write(&pubkey, literal).map_err(|e| e.to_string())?;
        cmd.arg("-U").arg("-f").arg(&pubkey);
    } else {
        cmd.arg("-f").arg(expand_home(key));
    }
    let out = cmd
        .arg(&buffer)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{} couldn't run ({e}).", program.display()));
    let result = out.and_then(|out| {
        if !out.status.success() {
            return Err(last_line(&String::from_utf8_lossy(&out.stderr)));
        }
        std::fs::read_to_string(dir.join("commit.sig")).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    // GUI apps get a short PATH; gpg finds its agent and pinentry from it.
    let mut dirs: Vec<PathBuf> = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into()];
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Ok(path) = std::env::join_paths(dirs) {
        cmd.env("PATH", path);
    }
    cmd
}

/// `name` as given when it's a path, else found where a terminal would find it
/// (Homebrew first: an app opened from the Finder has a short PATH).
fn tool(name: &str) -> PathBuf {
    let given = expand_home(name);
    if given.components().count() > 1 {
        return given;
    }
    let mut dirs: Vec<PathBuf> = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into()];
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.push("/usr/bin".into());
    dirs.into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .unwrap_or(given)
}

fn expand_home(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(p),
    }
}

fn scratch_dir() -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!(
        "commitment-sign-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn last_line(text: &str) -> String {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty() && !l.starts_with("[GNUPG:]"))
        .unwrap_or("the signing tool failed")
        .trim()
        .to_string()
}

/// Detect the signature kind from its armored header.
fn signature_kind(sig: &[u8]) -> String {
    let text = String::from_utf8_lossy(sig);
    if text.contains("BEGIN PGP SIGNATURE") {
        "gpg".to_string()
    } else if text.contains("BEGIN SSH SIGNATURE") {
        "ssh".to_string()
    } else if text.contains("BEGIN SIGNED MESSAGE") || text.contains("BEGIN CERTIFICATE") {
        "x509".to_string()
    } else {
        "unknown".to_string()
    }
}

/// Report whether a commit is signed, and with what kind of signature.
pub fn signature_status(
    repo: &Repository,
    oid_str: &str,
) -> Result<SignatureStatus, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    match repo.extract_signature(&oid, None) {
        Ok((sig, _signed_data)) => Ok(SignatureStatus {
            signed: true,
            kind: Some(signature_kind(&sig)),
        }),
        Err(_) => Ok(SignatureStatus {
            signed: false,
            kind: None,
        }),
    }
}

/// Read the repository's commit-signing configuration.
pub fn get_signing_config(repo: &Repository) -> Result<SigningConfig, CommitmentError> {
    let cfg = repo.config()?;
    Ok(SigningConfig {
        sign_commits: cfg.get_bool("commit.gpgsign").unwrap_or(false),
        signing_key: cfg.get_string("user.signingkey").ok(),
        format: cfg.get_string("gpg.format").ok(),
    })
}

/// Update the repository's commit-signing configuration.
pub fn set_signing_config(
    repo: &Repository,
    sign_commits: bool,
    signing_key: Option<&str>,
    format: Option<&str>,
) -> Result<(), CommitmentError> {
    let mut cfg = repo.config()?;
    cfg.set_bool("commit.gpgsign", sign_commits)?;
    match signing_key {
        Some(key) if !key.is_empty() => cfg.set_str("user.signingkey", key)?,
        _ => {
            let _ = cfg.remove("user.signingkey");
        }
    }
    match format {
        Some(fmt) if !fmt.is_empty() => cfg.set_str("gpg.format", fmt)?,
        _ => {
            let _ = cfg.remove("gpg.format");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    /// A stand-in for gpg: signs anything (or fails), printing what gpg would.
    fn fake_gpg(dir: &std::path::Path, works: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("fake-gpg");
        let body = if works {
            "#!/bin/sh\ncat >/dev/null\necho '[GNUPG:] SIG_CREATED D' >&2\nprintf -- '-----BEGIN PGP SIGNATURE-----\\n\\nabc\\n-----END PGP SIGNATURE-----\\n'\n"
        } else {
            "#!/bin/sh\ncat >/dev/null\necho 'gpg: signing failed: No secret key' >&2\nexit 2\n"
        };
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[test]
    fn commits_are_signed_when_git_config_says_so() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "1", "init");
        let gpg = fake_gpg(tmp.path(), true);
        let mut cfg = repo.config().unwrap();
        cfg.set_bool("commit.gpgsign", true).unwrap();
        cfg.set_str("gpg.program", gpg.to_str().unwrap()).unwrap();

        std::fs::write(repo.workdir().unwrap().join("b.txt"), "2").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("b.txt")).unwrap();
        index.write().unwrap();
        let info = crate::git::commit::create_commit(&repo, "add b", None).unwrap();

        let status = signature_status(&repo, &info.oid).unwrap();
        assert!(status.signed);
        assert_eq!(status.kind.as_deref(), Some("gpg"));
        let head = repo.head().unwrap();
        assert_eq!(head.target().unwrap().to_string(), info.oid);
        assert_eq!(head.peel_to_commit().unwrap().parent_count(), 1);

        let amended = crate::git::commit::amend_commit(&repo, Some("add b!"), None).unwrap();
        assert!(signature_status(&repo, &amended.oid).unwrap().signed);
        assert_eq!(
            repo.head().unwrap().target().unwrap().to_string(),
            amended.oid
        );
    }

    #[test]
    fn a_commit_that_cant_be_signed_isnt_made() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "1", "init");
        let before = repo.head().unwrap().target().unwrap();
        let gpg = fake_gpg(tmp.path(), false);
        let mut cfg = repo.config().unwrap();
        cfg.set_bool("commit.gpgsign", true).unwrap();
        cfg.set_str("gpg.program", gpg.to_str().unwrap()).unwrap();

        let err = crate::git::commit::create_commit(&repo, "nope", None).unwrap_err();
        assert!(err.to_string().contains("No secret key"), "{err}");
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
    }

    #[test]
    fn unsigned_commit_reports_unsigned() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oid = commit_file(&repo, "a.txt", "hi", "init");
        let status = signature_status(&repo, &oid).unwrap();
        assert!(!status.signed);
        assert!(status.kind.is_none());
    }

    #[test]
    fn signing_config_roundtrip() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();

        let cfg = get_signing_config(&repo).unwrap();
        assert!(!cfg.sign_commits);

        set_signing_config(&repo, true, Some("ABC123"), Some("ssh")).unwrap();
        let cfg = get_signing_config(&repo).unwrap();
        assert!(cfg.sign_commits);
        assert_eq!(cfg.signing_key.as_deref(), Some("ABC123"));
        assert_eq!(cfg.format.as_deref(), Some("ssh"));

        // Clearing the key removes it.
        set_signing_config(&repo, false, None, None).unwrap();
        let cfg = get_signing_config(&repo).unwrap();
        assert!(!cfg.sign_commits);
        assert!(cfg.signing_key.is_none());
    }

    #[test]
    fn signature_kind_detection() {
        assert_eq!(signature_kind(b"-----BEGIN PGP SIGNATURE-----\n..."), "gpg");
        assert_eq!(signature_kind(b"-----BEGIN SSH SIGNATURE-----\n..."), "ssh");
        assert_eq!(signature_kind(b"garbage"), "unknown");
    }
}
