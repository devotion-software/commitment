//! Upload an SSH public key to a forge via its REST API.
//!
//! Uses the account's stored token. Only GitHub and GitLab are supported here;
//! Bitbucket and generic hosts return a clear error. The request construction is
//! unit-tested; the round-trip itself needs a live forge + token.

use super::accounts::Provider;
use crate::error::CommitmentError;

/// Compute the API URL for adding an SSH key.
pub fn upload_url(provider: Provider, host: &str) -> Result<String, CommitmentError> {
    match provider {
        Provider::Github => {
            if host == "github.com" {
                Ok("https://api.github.com/user/keys".to_string())
            } else {
                // GitHub Enterprise: https://<host>/api/v3/user/keys
                Ok(format!(
                    "{}/api/v3/user/keys",
                    crate::credentials::accounts::web_base(host)
                ))
            }
        }
        Provider::Gitlab => Ok(format!(
            "{}/api/v4/user/keys",
            crate::credentials::accounts::web_base(host)
        )),
        Provider::Bitbucket | Provider::Generic => Err(CommitmentError::Auth(format!(
            "SSH key upload is not supported for {}",
            provider.as_str()
        ))),
    }
}

/// Build the JSON body for the key-upload request for a provider.
pub fn upload_body(provider: Provider, title: &str, public_key: &str) -> serde_json::Value {
    match provider {
        Provider::Gitlab => serde_json::json!({ "title": title, "key": public_key }),
        // GitHub uses "title" + "key" as well.
        _ => serde_json::json!({ "title": title, "key": public_key }),
    }
}

/// Upload `public_key` (an OpenSSH line) to the forge for `host`, authenticating
/// with `token`.
pub async fn upload_key(
    provider: Provider,
    host: &str,
    token: &str,
    title: &str,
    public_key: &str,
) -> Result<(), CommitmentError> {
    let url = upload_url(provider, host)?;
    let body = upload_body(provider, title, public_key);
    let client = crate::forge::http_client()?;

    let mut req = client.post(&url).json(&body);
    req = match provider {
        Provider::Github => req
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/vnd.github+json"),
        Provider::Gitlab => req.header("Authorization", format!("Bearer {token}")),
        _ => req,
    };

    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        Err(CommitmentError::Auth(format!(
            "key upload failed ({status}): {text}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_com_url() {
        assert_eq!(
            upload_url(Provider::Github, "github.com").unwrap(),
            "https://api.github.com/user/keys"
        );
    }

    #[test]
    fn github_enterprise_url() {
        assert_eq!(
            upload_url(Provider::Github, "ghe.corp.com").unwrap(),
            "https://ghe.corp.com/api/v3/user/keys"
        );
    }

    #[test]
    fn gitlab_url() {
        assert_eq!(
            upload_url(Provider::Gitlab, "gitlab.com").unwrap(),
            "https://gitlab.com/api/v4/user/keys"
        );
    }

    #[test]
    fn bitbucket_unsupported() {
        assert!(upload_url(Provider::Bitbucket, "bitbucket.org").is_err());
    }

    #[test]
    fn body_has_title_and_key() {
        let body = upload_body(Provider::Github, "laptop", "ssh-ed25519 AAAA...");
        assert_eq!(body["title"], "laptop");
        assert_eq!(body["key"], "ssh-ed25519 AAAA...");
    }
}
