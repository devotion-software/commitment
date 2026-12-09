//! An account's access token, renewed when it's about to expire.
//!
//! GitLab's OAuth tokens last two hours; the refresh token that came with them
//! buys a new pair. What's needed to do that — the refresh token, the OAuth
//! app's client ID, the provider's base URL and when the access token expires —
//! is kept together in the keychain under [`SecretKind::RefreshToken`].
//! Personal access tokens and GitHub OAuth tokens have none and are used as
//! they are.

use serde::{Deserialize, Serialize};

use super::accounts::Account;
use super::keychain::{Keychain, SecretKind, SecretStore};
use super::oauth;
use crate::error::CommitmentError;

/// Renew this long before the access token runs out.
const MARGIN_SECS: i64 = 120;

/// How to renew an account's access token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renewal {
    pub refresh_token: String,
    pub client_id: String,
    pub base_url: Option<String>,
    /// Unix seconds when the access token expires.
    pub expires_at: i64,
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Whether a token expiring at `expires_at` should be renewed at `now`.
fn due(expires_at: i64, now: i64) -> bool {
    now >= expires_at - MARGIN_SECS
}

/// Keep what's needed to renew `account_id`'s token; `None` forgets it (a
/// token that doesn't expire).
pub fn save_renewal<S: SecretStore>(
    keychain: &Keychain<S>,
    account_id: &str,
    renewal: Option<&Renewal>,
) -> Result<(), CommitmentError> {
    match renewal {
        Some(r) => keychain.store(
            SecretKind::RefreshToken,
            account_id,
            &serde_json::to_string(r).map_err(|e| CommitmentError::Auth(e.to_string()))?,
        ),
        None => keychain.delete(SecretKind::RefreshToken, account_id),
    }
}

fn load_renewal<S: SecretStore>(keychain: &Keychain<S>, account_id: &str) -> Option<Renewal> {
    let raw = keychain.get(SecretKind::RefreshToken, account_id).ok()??;
    serde_json::from_str(&raw).ok()
}

/// Build the renewal record for tokens just obtained.
pub fn renewal_for(
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    client_id: &str,
    base_url: Option<&str>,
) -> Option<Renewal> {
    Some(Renewal {
        refresh_token: refresh_token?,
        client_id: client_id.to_string(),
        base_url: base_url.map(str::to_string),
        expires_at: now_secs() + expires_in? as i64,
    })
}

/// One renewal at a time: GitLab's refresh tokens each work once, so two
/// renewing together would leave the second with a spent one.
static RENEWING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The account's access token, renewed first if it has expired or is about
/// to. If renewal fails the old token is returned — the forge then says it's
/// no longer accepted, which points at signing in again.
pub async fn access_token<S: SecretStore>(
    keychain: &Keychain<S>,
    account: &Account,
) -> Result<Option<String>, CommitmentError> {
    let Some(renewal) = load_renewal(keychain, &account.id) else {
        return keychain.get(SecretKind::Token, &account.id);
    };
    if !due(renewal.expires_at, now_secs()) {
        return keychain.get(SecretKind::Token, &account.id);
    }
    let _guard = RENEWING.lock().await;
    // Another call may have renewed it while this one waited.
    let Some(renewal) = load_renewal(keychain, &account.id) else {
        return keychain.get(SecretKind::Token, &account.id);
    };
    if !due(renewal.expires_at, now_secs()) {
        return keychain.get(SecretKind::Token, &account.id);
    }
    match oauth::refresh(
        account.provider,
        renewal.base_url.as_deref(),
        &renewal.client_id,
        &renewal.refresh_token,
    )
    .await
    {
        Ok((token, refresh_token, expires_in)) => {
            keychain.store(SecretKind::Token, &account.id, &token)?;
            let next = Renewal {
                refresh_token: refresh_token.unwrap_or(renewal.refresh_token.clone()),
                expires_at: now_secs() + expires_in.unwrap_or(7200) as i64,
                ..renewal
            };
            save_renewal(keychain, &account.id, Some(&next))?;
            Ok(Some(token))
        }
        Err(_) => keychain.get(SecretKind::Token, &account.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renews_shortly_before_expiry() {
        assert!(!due(10_000, 10_000 - MARGIN_SECS - 1));
        assert!(due(10_000, 10_000 - MARGIN_SECS));
        assert!(due(10_000, 20_000));
    }

    #[test]
    fn only_tokens_that_expire_get_a_renewal() {
        assert_eq!(renewal_for(None, Some(7200), "cid", None), None);
        assert_eq!(renewal_for(Some("r".into()), None, "cid", None), None);
        let r = renewal_for(
            Some("r".into()),
            Some(7200),
            "cid",
            Some("https://gl.example"),
        )
        .unwrap();
        assert_eq!(r.client_id, "cid");
        assert_eq!(r.base_url.as_deref(), Some("https://gl.example"));
        assert!(r.expires_at > now_secs() + 7000);
    }

    use super::super::accounts::{AuthType, Provider};
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory secret store, so the real keychain is never touched.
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

    fn account(id: &str, provider: Provider) -> Account {
        Account {
            id: id.into(),
            provider,
            host: "example.com".into(),
            username: "me".into(),
            display_name: None,
            email: None,
            auth_type: AuthType::Oauth,
            created_at: 0,
            label: None,
        }
    }

    fn renewal(expires_at: i64) -> Renewal {
        Renewal {
            refresh_token: "r1".into(),
            client_id: "cid".into(),
            base_url: None,
            expires_at,
        }
    }

    #[test]
    fn renewal_round_trips_through_the_keychain_and_can_be_forgotten() {
        let kc = Keychain::new(MemoryStore::default());
        assert_eq!(load_renewal(&kc, "a"), None);
        let r = renewal(12_345);
        save_renewal(&kc, "a", Some(&r)).unwrap();
        assert_eq!(load_renewal(&kc, "a"), Some(r));
        // Kept under the refresh-token kind, not the access token.
        assert_eq!(kc.get(SecretKind::Token, "a").unwrap(), None);
        save_renewal(&kc, "a", None).unwrap();
        assert_eq!(load_renewal(&kc, "a"), None);
        assert_eq!(kc.get(SecretKind::RefreshToken, "a").unwrap(), None);
    }

    #[test]
    fn a_bare_refresh_token_from_before_renewals_is_ignored() {
        let kc = Keychain::new(MemoryStore::default());
        kc.store(SecretKind::RefreshToken, "a", "glrt-plain-string")
            .unwrap();
        assert_eq!(load_renewal(&kc, "a"), None);
    }

    #[tokio::test]
    async fn token_without_renewal_is_used_as_is() {
        let kc = Keychain::new(MemoryStore::default());
        let acct = account("pat", Provider::Github);
        assert_eq!(access_token(&kc, &acct).await.unwrap(), None);
        kc.store(SecretKind::Token, "pat", "ghp_x").unwrap();
        assert_eq!(
            access_token(&kc, &acct).await.unwrap().as_deref(),
            Some("ghp_x")
        );
    }

    #[tokio::test]
    async fn token_not_yet_due_is_not_renewed() {
        let kc = Keychain::new(MemoryStore::default());
        let acct = account("gl", Provider::Gitlab);
        kc.store(SecretKind::Token, "gl", "old").unwrap();
        let r = renewal(now_secs() + 3600);
        save_renewal(&kc, "gl", Some(&r)).unwrap();
        assert_eq!(
            access_token(&kc, &acct).await.unwrap().as_deref(),
            Some("old")
        );
        // Renewal record untouched.
        assert_eq!(load_renewal(&kc, "gl"), Some(r));
    }

    #[tokio::test]
    async fn failed_renewal_falls_back_to_the_old_token() {
        // Bitbucket has no token endpoint, so the refresh fails at once
        // without a request.
        let kc = Keychain::new(MemoryStore::default());
        let acct = account("bb", Provider::Bitbucket);
        kc.store(SecretKind::Token, "bb", "stale").unwrap();
        let r = renewal(now_secs() - 10);
        save_renewal(&kc, "bb", Some(&r)).unwrap();
        assert_eq!(
            access_token(&kc, &acct).await.unwrap().as_deref(),
            Some("stale")
        );
        // Nothing renewed, so the record stays as it was.
        assert_eq!(load_renewal(&kc, "bb"), Some(r));
    }

    #[test]
    fn renewal_serializes_for_the_keychain() {
        let r = Renewal {
            refresh_token: "r".into(),
            client_id: "c".into(),
            base_url: Some("https://gl".into()),
            expires_at: 99,
        };
        let raw = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Renewal>(&raw).unwrap(), r);
        assert!(raw.contains("\"expires_at\":99"));
    }
}
