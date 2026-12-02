//! Fetch the authenticated user's identity from a forge.
//!
//! After an OAuth device-flow sign-in we hold an access token but not the user's
//! login/email. This calls the forge's "current user" REST endpoint so the
//! linked account can be populated without the user typing their username.
//! Only GitHub and GitLab expose the device flow, so only they are supported.
//! The URL construction and response parsing are unit-tested; the round-trip
//! itself needs a live forge + token.

use serde::Serialize;

use super::accounts::Provider;
use crate::error::CommitmentError;

/// Identity of the authenticated user, as reported by the forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub username: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
}

/// API URL for the authenticated-user ("who am I") endpoint.
pub fn identity_url(provider: Provider, host: &str) -> Result<String, CommitmentError> {
    match provider {
        Provider::Github => {
            if host == "github.com" {
                Ok("https://api.github.com/user".to_string())
            } else {
                // GitHub Enterprise: https://<host>/api/v3/user
                Ok(format!("https://{host}/api/v3/user"))
            }
        }
        Provider::Gitlab => Ok(format!("https://{host}/api/v4/user")),
        Provider::Bitbucket | Provider::Generic => Err(CommitmentError::Auth(format!(
            "identity fetch is not supported for {}",
            provider.as_str()
        ))),
    }
}

/// Organisations (GitHub), groups (GitLab) or workspaces (Bitbucket) the
/// token's user belongs to, lowercased. Private GitHub memberships only show
/// with the `read:org` scope.
pub async fn fetch_orgs(
    provider: Provider,
    host: &str,
    token: &str,
) -> Result<Vec<String>, CommitmentError> {
    let (url, field) = match provider {
        Provider::Github => (
            if host == "github.com" {
                "https://api.github.com/user/orgs?per_page=100".to_string()
            } else {
                format!("https://{host}/api/v3/user/orgs?per_page=100")
            },
            "login",
        ),
        Provider::Gitlab => (
            format!("https://{host}/api/v4/groups?min_access_level=10&per_page=100"),
            "full_path",
        ),
        Provider::Bitbucket => (
            "https://api.bitbucket.org/2.0/workspaces?role=member&pagelen=100".to_string(),
            "slug",
        ),
        Provider::Generic => return Ok(Vec::new()),
    };
    let resp = client()?
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(CommitmentError::Network(format!(
            "forge returned {} listing organisations",
            resp.status()
        )));
    }
    let v: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    Ok(parse_orgs(&v, field))
}

/// Pull `field` from each entry of a list (or of `values`, for Bitbucket).
pub fn parse_orgs(v: &serde_json::Value, field: &str) -> Vec<String> {
    v.as_array()
        .or_else(|| v.get("values").and_then(serde_json::Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(|o| o.get(field).and_then(serde_json::Value::as_str))
        .map(str::to_lowercase)
        .collect()
}

/// Parse the forge's current-user JSON into an [`Identity`]. GitHub names the
/// login field `login`; GitLab uses `username`. Both expose `name` and `email`,
/// either of which may be null/empty (treated as absent).
pub fn parse_identity(provider: Provider, body: &str) -> Result<Identity, CommitmentError> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| CommitmentError::Auth(format!("bad user response: {e}")))?;
    let username_field = match provider {
        Provider::Github => "login",
        _ => "username",
    };
    let username = v
        .get(username_field)
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .ok_or_else(|| CommitmentError::Auth("user response missing username".into()))?;
    let non_empty = |key: &str| {
        v.get(key)
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Ok(Identity {
        username,
        display_name: non_empty("name"),
        email: non_empty("email"),
    })
}

fn client() -> Result<reqwest::Client, CommitmentError> {
    reqwest::Client::builder()
        .user_agent("commitment")
        .build()
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

/// Fetch the identity of the user owning `token` on `host`.
pub async fn fetch_identity(
    provider: Provider,
    host: &str,
    token: &str,
) -> Result<Identity, CommitmentError> {
    let url = identity_url(provider, host)?;
    let req = client()?.get(&url);
    // Both forges accept a Bearer OAuth token; GitHub wants its vendor Accept.
    let req = match provider {
        Provider::Github => req
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/vnd.github+json"),
        _ => req
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/json"),
    };
    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if !status.is_success() {
        return Err(CommitmentError::Auth(format!(
            "forge returned {status} fetching identity: {body}"
        )));
    }
    parse_identity(provider, &body)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_orgs_reads_github_and_bitbucket_shapes() {
        let gh = serde_json::json!([{"login": "Acme"}, {"login": "oss"}]);
        assert_eq!(super::parse_orgs(&gh, "login"), vec!["acme", "oss"]);
        let bb = serde_json::json!({"values": [{"slug": "team"}]});
        assert_eq!(super::parse_orgs(&bb, "slug"), vec!["team"]);
    }

    use super::*;

    #[test]
    fn github_identity_url() {
        assert_eq!(
            identity_url(Provider::Github, "github.com").unwrap(),
            "https://api.github.com/user"
        );
    }

    #[test]
    fn github_enterprise_identity_url() {
        assert_eq!(
            identity_url(Provider::Github, "ghe.corp.com").unwrap(),
            "https://ghe.corp.com/api/v3/user"
        );
    }

    #[test]
    fn gitlab_identity_url() {
        assert_eq!(
            identity_url(Provider::Gitlab, "gitlab.com").unwrap(),
            "https://gitlab.com/api/v4/user"
        );
    }

    #[test]
    fn bitbucket_identity_unsupported() {
        assert!(identity_url(Provider::Bitbucket, "bitbucket.org").is_err());
    }

    #[test]
    fn parse_github_user() {
        let body = r#"{"login":"octocat","name":"The Octocat","email":"octo@github.com"}"#;
        let id = parse_identity(Provider::Github, body).unwrap();
        assert_eq!(id.username, "octocat");
        assert_eq!(id.display_name.as_deref(), Some("The Octocat"));
        assert_eq!(id.email.as_deref(), Some("octo@github.com"));
    }

    #[test]
    fn parse_gitlab_user() {
        let body = r#"{"username":"jdoe","name":"Jane Doe","email":null}"#;
        let id = parse_identity(Provider::Gitlab, body).unwrap();
        assert_eq!(id.username, "jdoe");
        assert_eq!(id.display_name.as_deref(), Some("Jane Doe"));
        assert_eq!(id.email, None);
    }

    #[test]
    fn parse_treats_empty_strings_as_absent() {
        let body = r#"{"login":"x","name":"","email":""}"#;
        let id = parse_identity(Provider::Github, body).unwrap();
        assert_eq!(id.display_name, None);
        assert_eq!(id.email, None);
    }

    #[test]
    fn parse_missing_username_errors() {
        let body = r#"{"name":"nobody"}"#;
        assert!(parse_identity(Provider::Github, body).is_err());
    }
}
