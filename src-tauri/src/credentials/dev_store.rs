//! Debug-build secret store that keeps the OS keychain from prompting on
//! every rebuild.
//!
//! macOS ties a keychain item's "Always Allow" to the code signature of the
//! binary that was allowed. A debug build is ad-hoc signed, so every rebuild is
//! a new binary to the keychain and asks for the login password again — and the
//! notification poller reads tokens at every launch, so an agent restarting the
//! app makes it ask over and over.
//!
//! In debug builds secrets live in a JSON file next to the config database
//! (owner-only permissions) instead. A secret the file doesn't have yet is read
//! from the OS keychain once — one prompt — and kept in the file from then on.
//! Writes and deletes only touch the file, so a dev build never changes the
//! installed app's keychain items; a delete is remembered as a tombstone so the
//! keychain copy isn't read back.
//!
//! Release builds never use this. Set `COMMITMENT_DEV_SECRETS=keychain` to make
//! a debug build use the OS keychain directly.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::keychain::SecretStore;
use crate::error::CommitmentError;

/// service → account → secret, where `None` marks a secret deleted in dev.
type SecretMap = BTreeMap<String, BTreeMap<String, Option<String>>>;

pub struct DevFileStore<F: SecretStore> {
    path: PathBuf,
    fallback: F,
    lock: Mutex<()>,
}

impl<F: SecretStore> DevFileStore<F> {
    pub fn new(path: PathBuf, fallback: F) -> Self {
        DevFileStore {
            path,
            fallback,
            lock: Mutex::new(()),
        }
    }

    fn load(&self) -> Result<SecretMap, CommitmentError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| CommitmentError::Keychain(format!("dev secrets file: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SecretMap::new()),
            Err(e) => Err(CommitmentError::Io(e)),
        }
    }

    fn save(&self, map: &SecretMap) -> Result<(), CommitmentError> {
        let json = serde_json::to_vec_pretty(map)
            .map_err(|e| CommitmentError::Keychain(format!("dev secrets file: {e}")))?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(CommitmentError::Io)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        write_private(&tmp, &json)?;
        std::fs::rename(&tmp, &self.path).map_err(CommitmentError::Io)
    }

    fn put(
        &self,
        service: &str,
        account: &str,
        value: Option<String>,
    ) -> Result<(), CommitmentError> {
        let mut map = self.load()?;
        map.entry(service.to_string())
            .or_default()
            .insert(account.to_string(), value);
        self.save(&map)
    }
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), CommitmentError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(CommitmentError::Io)?;
    f.write_all(bytes).map_err(CommitmentError::Io)
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), CommitmentError> {
    std::fs::write(path, bytes).map_err(CommitmentError::Io)
}

impl<F: SecretStore> SecretStore for DevFileStore<F> {
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), CommitmentError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.put(service, account, Some(secret.to_string()))
    }

    fn get(&self, service: &str, account: &str) -> Result<Option<String>, CommitmentError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(value) = self.load()?.get(service).and_then(|m| m.get(account)) {
            return Ok(value.clone());
        }
        // Not seen in dev yet: read the keychain once and keep what it holds.
        let found = self.fallback.get(service, account)?;
        if let Some(secret) = &found {
            self.put(service, account, Some(secret.clone()))?;
        }
        Ok(found)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), CommitmentError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.put(service, account, None)
    }
}

/// Where the debug build keeps its secrets: beside the config database.
pub fn default_path() -> Result<PathBuf, CommitmentError> {
    Ok(crate::db::db_path()?.with_file_name("dev-secrets.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stand-in for the OS keychain that counts reads and refuses writes.
    #[derive(Default)]
    struct FakeKeychain {
        items: HashMap<(String, String), String>,
        reads: AtomicUsize,
    }

    impl SecretStore for FakeKeychain {
        fn set(&self, _: &str, _: &str, _: &str) -> Result<(), CommitmentError> {
            panic!("dev store must not write to the keychain");
        }
        fn get(&self, service: &str, account: &str) -> Result<Option<String>, CommitmentError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(self.items.get(&(service.into(), account.into())).cloned())
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), CommitmentError> {
            panic!("dev store must not delete from the keychain");
        }
    }

    fn store(dir: &tempfile::TempDir, items: &[(&str, &str, &str)]) -> DevFileStore<FakeKeychain> {
        let mut fake = FakeKeychain::default();
        for (s, a, v) in items {
            fake.items
                .insert((s.to_string(), a.to_string()), v.to_string());
        }
        DevFileStore::new(dir.path().join("dev-secrets.json"), fake)
    }

    #[test]
    fn keychain_is_read_once_then_cached() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(&dir, &[("svc", "acct", "tok")]);
        assert_eq!(s.get("svc", "acct").unwrap().as_deref(), Some("tok"));
        assert_eq!(s.get("svc", "acct").unwrap().as_deref(), Some("tok"));
        assert_eq!(s.fallback.reads.load(Ordering::SeqCst), 1);

        // A fresh store (the next launch) reads the file, not the keychain.
        let next = store(&dir, &[("svc", "acct", "tok")]);
        assert_eq!(next.get("svc", "acct").unwrap().as_deref(), Some("tok"));
        assert_eq!(next.fallback.reads.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn writes_stay_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(&dir, &[("svc", "acct", "old")]);
        s.set("svc", "acct", "new").unwrap();
        assert_eq!(s.get("svc", "acct").unwrap().as_deref(), Some("new"));
        assert_eq!(s.fallback.reads.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn delete_is_not_undone_by_the_keychain_copy() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(&dir, &[("svc", "acct", "tok")]);
        s.delete("svc", "acct").unwrap();
        assert_eq!(s.get("svc", "acct").unwrap(), None);
        assert_eq!(s.fallback.reads.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_secret_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let s = store(&dir, &[]);
        assert_eq!(s.get("svc", "acct").unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let s = store(&dir, &[]);
        s.set("svc", "acct", "tok").unwrap();
        let mode = std::fs::metadata(dir.path().join("dev-secrets.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
