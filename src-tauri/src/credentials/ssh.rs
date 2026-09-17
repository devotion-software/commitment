//! SSH key management: detect existing keys, generate ed25519 keys, register
//! them with the ssh-agent, and read public keys for upload to a forge.

use std::path::{Path, PathBuf};

use serde::Serialize;
use ssh_key::rand_core::OsRng;
use ssh_key::{Algorithm, LineEnding, PrivateKey, PublicKey};

use crate::error::CommitmentError;

/// A detected or generated SSH key (public half only — private stays on disk).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyInfo {
    /// Path to the private key file.
    pub path: String,
    /// Path to the `.pub` file.
    pub public_key_path: String,
    /// The OpenSSH public-key line.
    pub public_key: String,
    /// Algorithm name, e.g. "ssh-ed25519".
    pub algorithm: String,
    /// Key comment (usually an email).
    pub comment: String,
    /// SHA256 fingerprint.
    pub fingerprint: String,
}

/// The user's `~/.ssh` directory.
pub fn ssh_dir() -> Result<PathBuf, CommitmentError> {
    let home = dirs::home_dir()
        .ok_or_else(|| CommitmentError::Ssh("cannot determine home directory".into()))?;
    Ok(home.join(".ssh"))
}

fn info_from_public(path: &Path, pub_path: &Path) -> Option<SshKeyInfo> {
    let content = std::fs::read_to_string(pub_path).ok()?;
    let public = PublicKey::from_openssh(content.trim()).ok()?;
    Some(SshKeyInfo {
        path: path.to_string_lossy().into_owned(),
        public_key_path: pub_path.to_string_lossy().into_owned(),
        public_key: content.trim().to_string(),
        algorithm: public.algorithm().as_str().to_string(),
        comment: public.comment().to_string(),
        fingerprint: public.fingerprint(Default::default()).to_string(),
    })
}

/// List SSH public keys found in `dir` (each `*.pub` with a private counterpart
/// preferred, but standalone `.pub` files are still reported).
pub fn detect_keys_in(dir: &Path) -> Result<Vec<SshKeyInfo>, CommitmentError> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(CommitmentError::Io(e)),
    };
    for entry in entries.flatten() {
        let pub_path = entry.path();
        if pub_path.extension().and_then(|e| e.to_str()) != Some("pub") {
            continue;
        }
        // Private key = same path without ".pub".
        let priv_path = pub_path.with_extension("");
        if let Some(info) = info_from_public(&priv_path, &pub_path) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.public_key_path.cmp(&b.public_key_path));
    Ok(out)
}

/// List SSH keys in the user's `~/.ssh`.
pub fn detect_keys() -> Result<Vec<SshKeyInfo>, CommitmentError> {
    detect_keys_in(&ssh_dir()?)
}

/// Generate a new ed25519 key pair, writing `<dir>/<name>` and `<name>.pub`.
/// Refuses to overwrite an existing key. Returns the generated public info.
pub fn generate_ed25519(
    dir: &Path,
    name: &str,
    comment: &str,
) -> Result<SshKeyInfo, CommitmentError> {
    std::fs::create_dir_all(dir).map_err(CommitmentError::Io)?;
    let priv_path = dir.join(name);
    let pub_path = dir.join(format!("{name}.pub"));
    if priv_path.exists() || pub_path.exists() {
        return Err(CommitmentError::Ssh(format!(
            "a key named {name} already exists"
        )));
    }

    let mut key = PrivateKey::random(&mut OsRng, Algorithm::Ed25519)
        .map_err(|e| CommitmentError::Ssh(e.to_string()))?;
    key.set_comment(comment);

    let priv_pem = key
        .to_openssh(LineEnding::LF)
        .map_err(|e| CommitmentError::Ssh(e.to_string()))?;
    let pub_line = key
        .public_key()
        .to_openssh()
        .map_err(|e| CommitmentError::Ssh(e.to_string()))?;

    std::fs::write(&priv_path, priv_pem.as_bytes()).map_err(CommitmentError::Io)?;
    std::fs::write(&pub_path, format!("{pub_line}\n")).map_err(CommitmentError::Io)?;
    set_key_permissions(&priv_path)?;

    info_from_public(&priv_path, &pub_path)
        .ok_or_else(|| CommitmentError::Ssh("failed to read back generated key".into()))
}

#[cfg(unix)]
fn set_key_permissions(path: &Path) -> Result<(), CommitmentError> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(path)
        .map_err(CommitmentError::Io)?
        .permissions();
    perms.set_mode(0o600);
    std::fs::set_permissions(path, perms).map_err(CommitmentError::Io)
}

#[cfg(not(unix))]
fn set_key_permissions(_path: &Path) -> Result<(), CommitmentError> {
    Ok(())
}

/// Register a private key with the running ssh-agent via `ssh-add`.
pub fn add_to_agent(private_key_path: &str) -> Result<(), CommitmentError> {
    let output = std::process::Command::new("ssh-add")
        .arg(private_key_path)
        .output()
        .map_err(|e| CommitmentError::Ssh(format!("ssh-add not available: {e}")))?;
    if !output.status.success() {
        return Err(CommitmentError::Ssh(format!(
            "ssh-add failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_and_detect_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let info = generate_ed25519(tmp.path(), "id_ed25519", "test@commitment").unwrap();
        assert_eq!(info.algorithm, "ssh-ed25519");
        assert_eq!(info.comment, "test@commitment");
        assert!(info.public_key.starts_with("ssh-ed25519 "));
        assert!(info.fingerprint.starts_with("SHA256:"));
        assert!(Path::new(&info.path).exists());
        assert!(Path::new(&info.public_key_path).exists());

        // Detection finds it.
        let detected = detect_keys_in(tmp.path()).unwrap();
        assert_eq!(detected.len(), 1);
        assert_eq!(detected[0].fingerprint, info.fingerprint);
    }

    #[test]
    fn generate_refuses_to_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        generate_ed25519(tmp.path(), "id_ed25519", "a").unwrap();
        let err = generate_ed25519(tmp.path(), "id_ed25519", "b").unwrap_err();
        assert!(matches!(err, CommitmentError::Ssh(_)));
    }

    #[test]
    fn detect_empty_dir_is_ok() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(detect_keys_in(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn detect_missing_dir_is_ok() {
        let missing = std::path::Path::new("/no/such/ssh/dir");
        assert!(detect_keys_in(missing).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn generated_private_key_is_0600() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let info = generate_ed25519(tmp.path(), "id_ed25519", "x").unwrap();
        let mode = std::fs::metadata(&info.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
