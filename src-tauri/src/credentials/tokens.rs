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
}
