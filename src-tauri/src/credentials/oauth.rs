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

/// Response to a device-code request. The provider's snake_case body. Kept in Rust (the device code with it):
/// the page gets a [`DeviceFlowStarted`].
#[derive(Debug, Clone, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default)]
    pub verification_uri_complete: Option<String>,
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

/// Outcome of a single poll of the token endpoint. Holds the tokens, so it
/// stays in Rust: the page gets a [`PollStatus`].
#[derive(Debug, Clone)]
pub enum PollResult {
    /// User has not yet approved — keep polling.
    Pending,
    /// Provider asked us to back off; the UI should increase its interval.
    SlowDown,
    /// Approved — tokens obtained.
    Authorized {
        access_token: String,
        refresh_token: Option<String>,
        expires_in: Option<u64>,
    },
    /// Terminal failure (expired, denied, etc.).
    Failed { message: String },
}

/// A poll's outcome as the page sees it: never the tokens.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum PollStatus {
    Pending,
    SlowDown,
    Authorized,
    Failed { message: String },
}

/// A started device flow as the page sees it: what to show the user, and the
/// flow's id to poll with — not the device code.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceFlowStarted {
    pub flow_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    pub interval: u64,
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
        // The provider's own explanation when it gives one ("The user has
        // denied your application access."), not just its code.
        Some(other) => Ok(PollResult::Failed {
            message: parsed
                .error_description
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| other.to_string()),
        }),
        None => Ok(PollResult::Failed {
            message: "no access token and no error in response".into(),
        }),
    }
}

fn client() -> Result<reqwest::Client, CommitmentError> {
    crate::forge::http_client()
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
    fn a_terminal_error_uses_the_providers_description() {
        let r = interpret_token_body(
            r#"{"error":"access_denied","error_description":"The user has denied your application access."}"#,
        )
        .unwrap();
        match r {
            PollResult::Failed { message } => {
                assert_eq!(message, "The user has denied your application access.")
            }
            _ => panic!("expected Failed"),
        }
        let blank = interpret_token_body(r#"{"error":"access_denied","error_description":" "}"#);
        match blank.unwrap() {
            PollResult::Failed { message } => assert_eq!(message, "access_denied"),
            _ => panic!("expected Failed"),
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

    #[test]
    fn gitlab_self_hosted_uses_base_url_and_trims_slashes() {
        let ep = endpoints(Provider::Gitlab, Some("https://gl.corp.io//"));
        assert_eq!(
            ep.device_code_url,
            "https://gl.corp.io/oauth/authorize_device"
        );
        assert_eq!(ep.token_url, "https://gl.corp.io/oauth/token");
        let gh = endpoints(Provider::Github, Some("https://ghe.corp.com"));
        assert_eq!(
            gh.token_url,
            "https://ghe.corp.com/login/oauth/access_token"
        );
    }

    #[test]
    fn generic_hosts_have_no_endpoints() {
        let ep = endpoints(Provider::Generic, Some("https://git.example.com"));
        assert!(ep.device_code_url.is_empty());
        assert!(ep.token_url.is_empty());
        assert!(endpoints(Provider::Bitbucket, None).token_url.is_empty());
    }

    #[test]
    fn device_code_keeps_explicit_interval_and_complete_uri() {
        let json = r#"{"device_code":"d","user_code":"ABCD","verification_uri":"https://gitlab.com/oauth/device",
            "verification_uri_complete":"https://gitlab.com/oauth/device?user_code=ABCD","expires_in":300,"interval":10}"#;
        let r: DeviceCodeResponse = serde_json::from_str(json).unwrap();
        assert_eq!(r.interval, 10);
        assert_eq!(r.expires_in, 300);
        assert_eq!(
            r.verification_uri_complete.as_deref(),
            Some("https://gitlab.com/oauth/device?user_code=ABCD")
        );
    }

    #[test]
    fn device_code_without_required_fields_is_rejected() {
        let json = r#"{"user_code":"ABCD","verification_uri":"https://x","expires_in":300}"#;
        assert!(serde_json::from_str::<DeviceCodeResponse>(json).is_err());
        // GitHub answers an unknown client with an error body, not a code.
        assert!(serde_json::from_str::<DeviceCodeResponse>(r#"{"error":"Not Found"}"#).is_err());
    }

    #[test]
    fn device_code_serializes_camel_case_for_the_frontend() {
        let r = DeviceCodeResponse {
            device_code: "d".into(),
            user_code: "U".into(),
            verification_uri: "https://v".into(),
            verification_uri_complete: None,
            expires_in: 900,
            interval: 5,
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["deviceCode"], "d");
        assert_eq!(v["userCode"], "U");
        assert_eq!(v["verificationUri"], "https://v");
        assert!(v["verificationUriComplete"].is_null());
        assert_eq!(v["expiresIn"], 900);
        assert!(v.get("device_code").is_none());
    }

    #[test]
    fn poll_result_serializes_with_a_status_tag() {
        let v = serde_json::to_value(PollResult::Pending).unwrap();
        assert_eq!(v, serde_json::json!({"status": "pending"}));
        let v = serde_json::to_value(PollResult::SlowDown).unwrap();
        assert_eq!(v["status"], "slowDown");
        let v = serde_json::to_value(PollResult::Authorized {
            access_token: "a".into(),
            refresh_token: Some("r".into()),
            expires_in: Some(7200),
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"status": "authorized", "accessToken": "a", "refreshToken": "r", "expiresIn": 7200})
        );
        let v = serde_json::to_value(PollResult::Failed {
            message: "access_denied".into(),
        })
        .unwrap();
        assert_eq!(v["status"], "failed");
        assert_eq!(v["message"], "access_denied");
    }

    #[test]
    fn interpret_success_carries_expiry_and_wins_over_an_error_field() {
        let r = interpret_token_body(
            r#"{"access_token":"glo","expires_in":7200,"error":"authorization_pending"}"#,
        )
        .unwrap();
        match r {
            PollResult::Authorized {
                access_token,
                refresh_token,
                expires_in,
            } => {
                assert_eq!(access_token, "glo");
                assert_eq!(refresh_token, None);
                assert_eq!(expires_in, Some(7200));
            }
            other => panic!("expected Authorized, got {other:?}"),
        }
    }

    #[test]
    fn interpret_empty_or_bad_bodies() {
        match interpret_token_body("{}").unwrap() {
            PollResult::Failed { message } => assert!(message.contains("no access token")),
            other => panic!("expected Failed, got {other:?}"),
        }
        let err = interpret_token_body("<html>502</html>").unwrap_err();
        assert!(matches!(err, CommitmentError::Auth(_)));
        assert!(err.to_string().contains("bad token response"));
    }

    #[test]
    fn refresh_body_error_fallbacks() {
        // No description: the error code is the reason.
        let err = interpret_refresh_body(r#"{"error":"invalid_client"}"#).unwrap_err();
        assert!(err.to_string().contains("invalid_client"));
        // Neither: a plain-words reason.
        let err = interpret_refresh_body("{}").unwrap_err();
        assert!(err.to_string().contains("didn't renew"));
        // Not JSON at all.
        let err = interpret_refresh_body("oops").unwrap_err();
        assert!(err.to_string().contains("bad token response"));
        // GitHub-style: no new refresh token or expiry.
        assert_eq!(
            interpret_refresh_body(r#"{"access_token":"a3"}"#).unwrap(),
            ("a3".into(), None, None)
        );
    }

    // These refuse before any request is made, so no network is touched.
    #[tokio::test]
    async fn start_refuses_without_a_client_id() {
        let err = start(Provider::Github, None, "", "repo").await.unwrap_err();
        assert!(err.to_string().contains("client_id"));
    }

    #[tokio::test]
    async fn start_refuses_providers_without_a_device_flow() {
        let err = start(Provider::Bitbucket, None, "cid", "repo")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("does not support the device flow"));
        assert!(start(Provider::Generic, None, "cid", "").await.is_err());
    }

    #[tokio::test]
    async fn refresh_refuses_providers_without_a_token_endpoint() {
        let err = refresh(Provider::Bitbucket, None, "cid", "r")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no token endpoint"));
    }
}
