//! OAuth 2.0 device authorization grant for GitHub and GitLab.
//!
//! The device flow lets the user sign in without pasting a PAT: we request a
//! device+user code, the user enters the user code at a verification URL, and we
//! poll until they approve. Requires an OAuth app's `client_id` (provided by the
//! caller / app config) — self-hosted instances pass their own base URL.
//!
//! Only the pure endpoint configuration and response parsing are unit-tested;
//! the HTTP round-trips require a live provider.

use serde::{Deserialize, Serialize};

use super::accounts::Provider;
use crate::error::CommitmentError;

/// Resolved OAuth endpoints for a provider instance.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub device_code_url: String,
    pub token_url: String,
}

/// Compute the device-flow endpoints for a provider, honouring a custom base
/// URL for self-hosted GitHub Enterprise / GitLab.
pub fn endpoints(provider: Provider, base_url: Option<&str>) -> Endpoints {
    match provider {
        Provider::Github => {
            let base = base_url
                .unwrap_or("https://github.com")
                .trim_end_matches('/');
            Endpoints {
                device_code_url: format!("{base}/login/device/code"),
                token_url: format!("{base}/login/oauth/access_token"),
            }
        }
        Provider::Gitlab => {
            let base = base_url
                .unwrap_or("https://gitlab.com")
                .trim_end_matches('/');
            Endpoints {
                device_code_url: format!("{base}/oauth/authorize_device"),
                token_url: format!("{base}/oauth/token"),
            }
        }
        // Bitbucket and generic hosts do not support this device flow.
        Provider::Bitbucket | Provider::Generic => Endpoints {
            device_code_url: String::new(),
            token_url: String::new(),
        },
    }
}

/// Response to a device-code request, surfaced to the UI so it can show the user
/// code and verification URL.
/// Fields deserialize from the provider's snake_case body and serialize to the
/// frontend as camelCase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    #[serde(rename(serialize = "deviceCode"))]
    pub device_code: String,
    #[serde(rename(serialize = "userCode"))]
    pub user_code: String,
    #[serde(rename(serialize = "verificationUri"))]
    pub verification_uri: String,
    #[serde(default, rename(serialize = "verificationUriComplete"))]
    pub verification_uri_complete: Option<String>,
    #[serde(rename(serialize = "expiresIn"))]
    pub expires_in: u64,
    #[serde(default = "default_interval")]
    pub interval: u64,
}

fn default_interval() -> u64 {
    5
}

/// Raw token endpoint response (either success or a pending/error status).
#[derive(Debug, Clone, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    /// Seconds the access token lasts (GitLab: 2 hours; GitHub OAuth app
    /// tokens don't expire and leave it out).
    expires_in: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Outcome of a single poll of the token endpoint.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum PollResult {
    /// User has not yet approved — keep polling.
    Pending,
    /// Provider asked us to back off; the UI should increase its interval.
    SlowDown,
    /// Approved — tokens obtained.
    Authorized {
        #[serde(rename = "accessToken")]
        access_token: String,
        #[serde(rename = "refreshToken")]
        refresh_token: Option<String>,
        #[serde(rename = "expiresIn")]
        expires_in: Option<u64>,
    },
    /// Terminal failure (expired, denied, etc.).
    Failed { message: String },
}

/// Interpret a token endpoint JSON body into a [`PollResult`].
fn interpret_token_body(body: &str) -> Result<PollResult, CommitmentError> {
    let parsed: TokenResponse = serde_json::from_str(body)
        .map_err(|e| CommitmentError::Auth(format!("bad token response: {e}")))?;
    if let Some(token) = parsed.access_token {
        return Ok(PollResult::Authorized {
            access_token: token,
            refresh_token: parsed.refresh_token,
            expires_in: parsed.expires_in,
        });
    }
    match parsed.error.as_deref() {
        Some("authorization_pending") => Ok(PollResult::Pending),
        Some("slow_down") => Ok(PollResult::SlowDown),
        Some(other) => Ok(PollResult::Failed {
            message: other.to_string(),
        }),
        None => Ok(PollResult::Failed {
            message: "no access token and no error in response".into(),
        }),
    }
}

fn client() -> Result<reqwest::Client, CommitmentError> {
    reqwest::Client::builder()
        .user_agent("commitment")
        .build()
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

/// Request a device + user code to begin the flow.
pub async fn start(
    provider: Provider,
    base_url: Option<&str>,
    client_id: &str,
    scope: &str,
) -> Result<DeviceCodeResponse, CommitmentError> {
    if client_id.is_empty() {
        return Err(CommitmentError::Auth(
            "no OAuth client_id configured for this provider".into(),
        ));
    }
    let ep = endpoints(provider, base_url);
    if ep.device_code_url.is_empty() {
        return Err(CommitmentError::Auth(
            "provider does not support the device flow".into(),
        ));
    }
    let body = client()?
        .post(&ep.device_code_url)
        .header("Accept", "application/json")
        .form(&[("client_id", client_id), ("scope", scope)])
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?
        .text()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;

    serde_json::from_str(&body)
        .map_err(|e| CommitmentError::Auth(format!("bad device-code response: {e} — body: {body}")))
}

/// Poll the token endpoint once.
pub async fn poll(
    provider: Provider,
    base_url: Option<&str>,
    client_id: &str,
    device_code: &str,
) -> Result<PollResult, CommitmentError> {
    let ep = endpoints(provider, base_url);
    let body = client()?
        .post(&ep.token_url)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?
        .text()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;

    interpret_token_body(&body)
}

/// Trade a refresh token for a new access token (and, on GitLab, a new
/// refresh token: each one works once). Returns the [`PollResult::Authorized`]
/// fields, or an error saying why the provider refused.
pub async fn refresh(
    provider: Provider,
    base_url: Option<&str>,
    client_id: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>, Option<u64>), CommitmentError> {
    let ep = endpoints(provider, base_url);
    if ep.token_url.is_empty() {
        return Err(CommitmentError::Auth(
            "provider has no token endpoint".into(),
        ));
    }
    let body = client()?
        .post(&ep.token_url)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?
        .text()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    interpret_refresh_body(&body)
}

fn interpret_refresh_body(
    body: &str,
) -> Result<(String, Option<String>, Option<u64>), CommitmentError> {
    let parsed: TokenResponse = serde_json::from_str(body)
        .map_err(|e| CommitmentError::Auth(format!("bad token response: {e}")))?;
    match parsed.access_token {
        Some(token) => Ok((token, parsed.refresh_token, parsed.expires_in)),
        None => Err(CommitmentError::Auth(
            parsed
                .error_description
                .or(parsed.error)
                .unwrap_or_else(|| "the provider didn't renew the sign-in".into()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_body_gives_the_new_tokens_or_the_reason() {
        let ok = interpret_refresh_body(
            r#"{"access_token":"a2","refresh_token":"r2","expires_in":7200,"token_type":"Bearer"}"#,
        )
        .unwrap();
        assert_eq!(ok, ("a2".into(), Some("r2".into()), Some(7200)));
        let err = interpret_refresh_body(
            r#"{"error":"invalid_grant","error_description":"The provided authorization grant is invalid"}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("grant is invalid"));
    }

    #[test]
    fn github_endpoints() {
        let ep = endpoints(Provider::Github, None);
        assert_eq!(ep.device_code_url, "https://github.com/login/device/code");
        assert_eq!(ep.token_url, "https://github.com/login/oauth/access_token");
    }

    #[test]
    fn github_enterprise_uses_base_url() {
        let ep = endpoints(Provider::Github, Some("https://ghe.corp.com/"));
        assert_eq!(ep.device_code_url, "https://ghe.corp.com/login/device/code");
    }

    #[test]
    fn gitlab_endpoints() {
        let ep = endpoints(Provider::Gitlab, None);
        assert_eq!(
            ep.device_code_url,
            "https://gitlab.com/oauth/authorize_device"
        );
        assert_eq!(ep.token_url, "https://gitlab.com/oauth/token");
    }

    #[test]
    fn bitbucket_has_no_device_flow() {
        assert!(endpoints(Provider::Bitbucket, None)
            .device_code_url
            .is_empty());
    }

    #[test]
    fn parse_device_code_defaults_interval() {
        let json = r#"{"device_code":"d","user_code":"WXYZ-1234","verification_uri":"https://github.com/login/device","expires_in":900}"#;
        let r: DeviceCodeResponse = serde_json::from_str(json).unwrap();
        assert_eq!(r.user_code, "WXYZ-1234");
        assert_eq!(r.interval, 5);
    }

    #[test]
    fn interpret_pending() {
        let r = interpret_token_body(r#"{"error":"authorization_pending"}"#).unwrap();
        assert!(matches!(r, PollResult::Pending));
    }

    #[test]
    fn interpret_slow_down() {
        let r = interpret_token_body(r#"{"error":"slow_down"}"#).unwrap();
        assert!(matches!(r, PollResult::SlowDown));
    }

    #[test]
    fn interpret_success() {
        let r = interpret_token_body(r#"{"access_token":"gho_xyz","refresh_token":"r1"}"#).unwrap();
        match r {
            PollResult::Authorized {
                access_token,
                refresh_token,
                ..
            } => {
                assert_eq!(access_token, "gho_xyz");
                assert_eq!(refresh_token.as_deref(), Some("r1"));
            }
            _ => panic!("expected Authorized"),
        }
    }

    #[test]
    fn interpret_terminal_error() {
        let r = interpret_token_body(r#"{"error":"expired_token"}"#).unwrap();
        match r {
            PollResult::Failed { message } => assert_eq!(message, "expired_token"),
            _ => panic!("expected Failed"),
        }
    }
}
