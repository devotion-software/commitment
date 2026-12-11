//! Git hooks: the ones git runs around a commit (pre-commit,
//! prepare-commit-msg, commit-msg, post-commit) and a push (pre-push), from
//! `core.hooksPath` or `.git/hooks`. libgit2 runs none of them itself.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use git2::Repository;

use crate::error::CommitmentError;

/// The executable for hook `name`, if the repository has one.
pub fn hook_path(repo: &Repository, name: &str) -> Option<PathBuf> {
    let dir = match repo.config().ok()?.get_path("core.hooksPath") {
        Ok(p) if p.is_absolute() => p,
        // Relative to where hooks run: the top of the working tree.
        Ok(p) => repo.workdir().unwrap_or(repo.path()).join(p),
        Err(_) => repo.path().join("hooks"),
    };
    let path = dir.join(name);
    is_executable(&path).then_some(path)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Run hook `name` (if there is one) with `args` and `stdin`, from the top of
/// the working tree as git does. A non-zero exit is [`CommitmentError::HookFailed`]
/// carrying what the hook printed.
pub fn run(
    repo: &Repository,
    name: &str,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<(), CommitmentError> {
    match hook_path(repo, name) {
        Some(hook) => run_at(&hook, repo_cwd(repo), name, args, stdin),
        None => Ok(()),
    }
}

/// Where hooks run: the working tree, or the git dir of a bare repository.
pub fn repo_cwd(repo: &Repository) -> PathBuf {
    repo.workdir().unwrap_or(repo.path()).to_path_buf()
}

/// Run the hook at `hook` (found with [`hook_path`]).
pub fn run_at(
    hook: &Path,
    cwd: PathBuf,
    name: &str,
    args: &[&str],
    stdin: Option<&str>,
) -> Result<(), CommitmentError> {
    // Through sh so stdout and stderr come back interleaved, as in a terminal.
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg("exec \"$0\" \"$@\" 2>&1")
        .arg(hook)
        .args(args)
        .current_dir(cwd)
        .env("PATH", search_path())
        // Hooks that would open an editor get one that changes nothing.
        .env("GIT_EDITOR", ":")
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| CommitmentError::HookFailed {
        hook: name.to_string(),
        output: format!("Couldn't run {} ({e}).", hook.display()),
    })?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        // A hook that doesn't read its input closes the pipe early: fine.
        let _ = pipe.write_all(text.as_bytes());
    }
    let out = child.wait_with_output()?;
    if out.status.success() {
        return Ok(());
    }
    Err(CommitmentError::HookFailed {
        hook: name.to_string(),
        output: strip_ansi(&String::from_utf8_lossy(&out.stdout))
            .trim_end()
            .to_string(),
    })
}

/// A terminal's PATH: an app opened from the Finder gets a short one, and hooks
/// (husky, lint-staged, pre-commit) need node, python and Homebrew's tools.
fn search_path() -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into()];
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".volta/bin"));
        dirs.push(home.join(".cargo/bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    for d in ["/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        dirs.push(d.into());
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

/// Drop colour codes, which hooks print and the commit box can't show.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn install(repo: &Repository, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = repo.path().join("hooks").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

    #[test]
    fn a_failing_hook_reports_what_it_printed() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        install(
            &repo,
            "pre-commit",
            "echo 'lint: 2 problems' >&2\nprintf '\\033[31mred\\033[0m\\n'\nexit 1",
        );
        match run(&repo, "pre-commit", &[], None).unwrap_err() {
            CommitmentError::HookFailed { hook, output } => {
                assert_eq!(hook, "pre-commit");
                assert_eq!(output, "lint: 2 problems\nred");
            }
            e => panic!("{e}"),
        }
    }

    #[test]
    fn hooks_path_is_honoured_and_non_executables_are_skipped() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        assert!(run(&repo, "pre-commit", &[], None).is_ok(), "no hook");
        let dir = repo.workdir().unwrap().join(".husky");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
        repo.config()
            .unwrap()
            .set_str("core.hooksPath", ".husky")
            .unwrap();
        assert!(hook_path(&repo, "pre-commit").is_none(), "not executable");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            dir.join("pre-commit"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert!(run(&repo, "pre-commit", &[], None).is_err());
    }
}
