//! Commit-signing configuration and signature-status display.
//!
//! Actually *producing* GPG/SSH signatures requires the external `gpg`/`ssh`
//! toolchain and is out of scope for M4; this module manages the git-config
//! signing settings and reports whether existing commits carry a signature
//! (and of what kind). Cryptographic verification of the signature is a later
//! enhancement.

use git2::{Oid, Repository};

use super::dto::{SignatureStatus, SigningConfig};
use crate::error::CommitmentError;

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
