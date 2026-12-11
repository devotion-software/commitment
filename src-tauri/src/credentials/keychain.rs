//! OS keychain access for secrets (PATs, OAuth tokens, SSH passphrases).
//!
//! No secret ever touches disk in plain form — everything goes through the OS
//! keychain via the `keyring` crate, matching Rowmance's approach. Secrets are
//! namespaced by a service string so tokens, refresh tokens and passphrases for
//! the same account never collide.

use crate::error::CommitmentError;

/// Keychain service prefix for all of Commitment's secrets.
const SERVICE: &str = "com.jherbert.commitment";

/// Kind of secret being stored for an account.
#[derive(Debug, Clone, Copy)]
pub enum SecretKind {
    /// OAuth access token or personal access token.
    Token,
    /// OAuth refresh token.
    RefreshToken,
    /// SSH key passphrase.
    SshPassphrase,
}

impl SecretKind {
    fn suffix(self) -> &'static str {
        match self {
            SecretKind::Token => "token",
            SecretKind::RefreshToken => "refresh",
            SecretKind::SshPassphrase => "ssh-passphrase",
        }
    }
}

/// Build the keychain service string for a secret kind.
fn service_for(kind: SecretKind) -> String {
    format!("{SERVICE}.{}", kind.suffix())
}

/// Backing store for secrets. Abstracted so tests can use an in-memory store
/// without touching the real OS keychain (whose mock backend is per-entry and
/// cannot round-trip across calls).
pub trait SecretStore: Send + Sync {
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), CommitmentError>;
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, CommitmentError>;
    fn delete(&self, service: &str, account: &str) -> Result<(), CommitmentError>;
}

/// Production store backed by the OS keychain.
pub struct KeyringStore;

impl SecretStore for KeyringStore {
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), CommitmentError> {
        keyring::Entry::new(service, account)
            .and_then(|e| e.set_password(secret))
            .map_err(|e| CommitmentError::Keychain(e.to_string()))
    }

    fn get(&self, service: &str, account: &str) -> Result<Option<String>, CommitmentError> {
        let entry = keyring::Entry::new(service, account)
            .map_err(|e| CommitmentError::Keychain(e.to_string()))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(CommitmentError::Keychain(e.to_string())),
        }
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), CommitmentError> {
        let entry = keyring::Entry::new(service, account)
            .map_err(|e| CommitmentError::Keychain(e.to_string()))?;
        match entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(CommitmentError::Keychain(e.to_string())),
        }
    }
}

/// A namespaced secret keychain over some [`SecretStore`].
pub struct Keychain<S: SecretStore> {
    store: S,
}

/// The store the app runs on: the OS keychain, or in debug builds a file that
/// reads the keychain once per secret (see [`super::dev_store`]), so rebuilds
/// don't ask for the login password every launch.
pub enum AppStore {
    Os(KeyringStore),
    #[cfg(debug_assertions)]
    Dev(super::dev_store::DevFileStore<KeyringStore>),
}

impl AppStore {
    fn inner(&self) -> &dyn SecretStore {
        match self {
            AppStore::Os(s) => s,
            #[cfg(debug_assertions)]
            AppStore::Dev(s) => s,
        }
    }
}

impl SecretStore for AppStore {
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), CommitmentError> {
        self.inner().set(service, account, secret)
    }
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, CommitmentError> {
        self.inner().get(service, account)
    }
    fn delete(&self, service: &str, account: &str) -> Result<(), CommitmentError> {
        self.inner().delete(service, account)
    }
}

impl Keychain<AppStore> {
    /// The app's keychain: the OS keyring in release builds; in debug builds a
    /// dev secrets file unless `COMMITMENT_DEV_SECRETS=keychain`.
    pub fn os() -> Self {
        #[cfg(debug_assertions)]
        if std::env::var("COMMITMENT_DEV_SECRETS").as_deref() != Ok("keychain") {
            if let Ok(path) = super::dev_store::default_path() {
                return Keychain {
                    store: AppStore::Dev(super::dev_store::DevFileStore::new(path, KeyringStore)),
                };
            }
        }
        Keychain {
            store: AppStore::Os(KeyringStore),
        }
    }
}

impl<S: SecretStore> Keychain<S> {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(store: S) -> Self {
        Keychain { store }
    }

    pub fn store(
        &self,
        kind: SecretKind,
        account_id: &str,
        secret: &str,
    ) -> Result<(), CommitmentError> {
        self.store.set(&service_for(kind), account_id, secret)
    }

    pub fn get(
        &self,
        kind: SecretKind,
        account_id: &str,
    ) -> Result<Option<String>, CommitmentError> {
        self.store.get(&service_for(kind), account_id)
    }

    pub fn delete(&self, kind: SecretKind, account_id: &str) -> Result<(), CommitmentError> {
        self.store.delete(&service_for(kind), account_id)
    }

    /// Remove every secret associated with an account (called on unlink).
    pub fn delete_all(&self, account_id: &str) -> Result<(), CommitmentError> {
        self.delete(SecretKind::Token, account_id)?;
        self.delete(SecretKind::RefreshToken, account_id)?;
        self.delete(SecretKind::SshPassphrase, account_id)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory store keyed by (service, account).
    #[derive(Default)]
    struct MemoryStore {
        map: Mutex<HashMap<(String, String), String>>,
    }

    impl SecretStore for MemoryStore {
        fn set(&self, service: &str, account: &str, secret: &str) -> Result<(), CommitmentError> {
            self.map
                .lock()
                .unwrap()
                .insert((service.into(), account.into()), secret.into());
            Ok(())
        }
        fn get(&self, service: &str, account: &str) -> Result<Option<String>, CommitmentError> {
            Ok(self
                .map
                .lock()
                .unwrap()
                .get(&(service.into(), account.into()))
                .cloned())
        }
        fn delete(&self, service: &str, account: &str) -> Result<(), CommitmentError> {
            self.map
                .lock()
                .unwrap()
                .remove(&(service.into(), account.into()));
            Ok(())
        }
    }

    fn kc() -> Keychain<MemoryStore> {
        Keychain::new(MemoryStore::default())
    }

    #[test]
    fn store_get_delete_roundtrip() {
        let kc = kc();
        let id = "acct-1";
        assert_eq!(kc.get(SecretKind::Token, id).unwrap(), None);
        kc.store(SecretKind::Token, id, "ghp_secret").unwrap();
        assert_eq!(
            kc.get(SecretKind::Token, id).unwrap().as_deref(),
            Some("ghp_secret")
        );
        kc.delete(SecretKind::Token, id).unwrap();
        assert_eq!(kc.get(SecretKind::Token, id).unwrap(), None);
        // Idempotent delete.
        kc.delete(SecretKind::Token, id).unwrap();
    }

    #[test]
    fn different_kinds_do_not_collide() {
        let kc = kc();
        let id = "acct-2";
        kc.store(SecretKind::Token, id, "access").unwrap();
        kc.store(SecretKind::RefreshToken, id, "refresh").unwrap();
        assert_eq!(
            kc.get(SecretKind::Token, id).unwrap().as_deref(),
            Some("access")
        );
        assert_eq!(
            kc.get(SecretKind::RefreshToken, id).unwrap().as_deref(),
            Some("refresh")
        );
    }

    #[test]
    fn delete_all_clears_every_kind() {
        let kc = kc();
        let id = "acct-3";
        kc.store(SecretKind::Token, id, "a").unwrap();
        kc.store(SecretKind::RefreshToken, id, "b").unwrap();
        kc.store(SecretKind::SshPassphrase, id, "c").unwrap();
        kc.delete_all(id).unwrap();
        assert_eq!(kc.get(SecretKind::Token, id).unwrap(), None);
        assert_eq!(kc.get(SecretKind::RefreshToken, id).unwrap(), None);
        assert_eq!(kc.get(SecretKind::SshPassphrase, id).unwrap(), None);
    }

    #[test]
    fn service_names_are_distinct_per_kind() {
        assert_ne!(
            service_for(SecretKind::Token),
            service_for(SecretKind::RefreshToken)
        );
    }
}
