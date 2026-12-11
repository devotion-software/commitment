//! Linked forge accounts and per-remote account resolution.
//!
//! An account is metadata only (id, provider, host, username) — its token lives
//! in the OS keychain (see [`super::keychain`]). Given a git remote URL,
//! [`resolve`] picks the linked account whose host matches, so a user with both
//! a personal and a work GitHub account uses the right credential per remote.

use serde::{Deserialize, Serialize};

/// A forge provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Github,
    Gitlab,
    Bitbucket,
    Generic,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Github => "github",
            Provider::Gitlab => "gitlab",
            Provider::Bitbucket => "bitbucket",
            Provider::Generic => "generic",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "github" => Provider::Github,
            "gitlab" => Provider::Gitlab,
            "bitbucket" => Provider::Bitbucket,
            _ => Provider::Generic,
        }
    }
}

/// How an account authenticates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthType {
    Oauth,
    Pat,
    Ssh,
}

impl AuthType {
    pub fn as_str(self) -> &'static str {
        match self {
            AuthType::Oauth => "oauth",
            AuthType::Pat => "pat",
            AuthType::Ssh => "ssh",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "oauth" => AuthType::Oauth,
            "ssh" => AuthType::Ssh,
            _ => AuthType::Pat,
        }
    }
}

/// A linked account (metadata only — token is in the keychain, keyed by `id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub provider: Provider,
    /// Host the account is for, e.g. "github.com" or "gitlab.example.com".
    pub host: String,
    pub username: String,
    pub display_name: Option<String>,
    /// Email used as the git author/committer identity when committing as this
    /// account. `None` for accounts linked before emails were captured.
    pub email: Option<String>,
    pub auth_type: AuthType,
    pub created_at: i64,
    /// What kind of account this is, set by the user ("Work", "Personal").
    #[serde(default)]
    pub label: Option<String>,
}

/// Extract the host from a git remote URL. Handles:
///   * `https://host/owner/repo.git`
///   * `git@host:owner/repo.git` (scp-like)
///   * `ssh://git@host:22/owner/repo.git`
///   * `http://host:8080/...`
pub fn parse_host(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }

    // scp-like syntax: user@host:path (no scheme, has ':' before any '/').
    if !url.contains("://") {
        if let Some(at) = url.find('@') {
            let after_at = &url[at + 1..];
            if let Some(colon) = after_at.find(':') {
                let host = &after_at[..colon];
                return normalise_host(host);
            }
        }
    }

    // scheme://[user@]host[:port]/path
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    // Strip credentials.
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    // Strip port.
    let host = host_port.split(':').next().unwrap_or(host_port);
    normalise_host(host)
}

fn normalise_host(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

/// An account's host as typed when linking it ("https://GitLab.corp.com:8443/"),
/// kept as `host[:port]`, lower case, with `http://` kept for a forge served
/// without TLS (https is the default, so it's dropped).
pub fn normalise_account_host(input: &str) -> String {
    let s = input.trim();
    let (scheme, rest) = match s.split_once("://") {
        Some((sc, rest)) => (sc.to_ascii_lowercase(), rest),
        None => ("https".to_string(), s),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let authority = authority.trim_end_matches('.').to_lowercase();
    if scheme == "http" {
        format!("http://{authority}")
    } else {
        authority
    }
}

/// Just the host name of an account host (no scheme, no port), to compare
/// with a remote's.
pub fn host_name(account_host: &str) -> String {
    let rest = account_host
        .split_once("://")
        .map_or(account_host, |(_, r)| r);
    let rest = rest.split('/').next().unwrap_or(rest);
    rest.split(':')
        .next()
        .unwrap_or(rest)
        .trim_end_matches('.')
        .to_lowercase()
}

/// The web address of a forge host: `https://host[:port]`, or the `http://`
/// one an account was linked with.
pub fn web_base(host: &str) -> String {
    let h = host.trim_end_matches('/');
    if h.starts_with("http://") || h.starts_with("https://") {
        h.to_string()
    } else {
        format!("https://{h}")
    }
}

/// Resolve the best account for a remote URL: the one whose host matches. When
/// several accounts share a host, `preferred_id` (a per-repo override) wins,
/// otherwise the first by creation order.
pub fn resolve<'a>(
    accounts: &'a [Account],
    remote_url: &str,
    preferred_id: Option<&str>,
) -> Option<&'a Account> {
    let host = parse_host(remote_url)?;
    let matching: Vec<&Account> = accounts
        .iter()
        .filter(|a| host_name(&a.host) == host)
        .collect();
    if matching.is_empty() {
        return None;
    }
    if let Some(pref) = preferred_id {
        if let Some(found) = matching.iter().find(|a| a.id == pref) {
            return Some(found);
        }
    }
    matching.into_iter().min_by_key(|a| a.created_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(id: &str, host: &str, created: i64) -> Account {
        Account {
            id: id.into(),
            provider: Provider::Github,
            host: host.into(),
            username: "me".into(),
            display_name: None,
            email: None,
            auth_type: AuthType::Oauth,
            created_at: created,
            label: None,
        }
    }

    #[test]
    fn parse_https_url() {
        assert_eq!(
            parse_host("https://github.com/me/repo.git").as_deref(),
            Some("github.com")
        );
    }

    #[test]
    fn parse_scp_url() {
        assert_eq!(
            parse_host("git@github.com:me/repo.git").as_deref(),
            Some("github.com")
        );
    }

    #[test]
    fn parse_ssh_url_with_port() {
        assert_eq!(
            parse_host("ssh://git@gitlab.example.com:2222/me/repo.git").as_deref(),
            Some("gitlab.example.com")
        );
    }

    #[test]
    fn parse_http_with_port() {
        assert_eq!(
            parse_host("http://localhost:8080/x/y").as_deref(),
            Some("localhost")
        );
    }

    #[test]
    fn parse_is_case_insensitive() {
        assert_eq!(
            parse_host("https://GitHub.com/x").as_deref(),
            Some("github.com")
        );
    }

    #[test]
    fn parse_empty_is_none() {
        assert_eq!(parse_host(""), None);
        assert_eq!(parse_host("   "), None);
    }

    #[test]
    fn account_hosts_keep_port_and_plain_http() {
        assert_eq!(
            normalise_account_host("https://GitLab.Corp.com/"),
            "gitlab.corp.com"
        );
        assert_eq!(
            normalise_account_host(" git.corp.com:8443/some/path "),
            "git.corp.com:8443"
        );
        assert_eq!(
            normalise_account_host("http://git.corp.com:8080"),
            "http://git.corp.com:8080"
        );
        assert_eq!(host_name("http://git.corp.com:8080"), "git.corp.com");
        assert_eq!(web_base("git.corp.com:8443"), "https://git.corp.com:8443");
        assert_eq!(
            web_base("http://git.corp.com:8080"),
            "http://git.corp.com:8080"
        );
        let a = acct("a", "git.corp.com:8443", 1);
        assert_eq!(
            resolve(&[a], "git@git.corp.com:team/app.git", None).map(|a| a.id.as_str()),
            Some("a")
        );
    }

    #[test]
    fn resolve_matches_by_host() {
        let accounts = vec![acct("a", "github.com", 1), acct("b", "gitlab.com", 2)];
        let found = resolve(&accounts, "git@gitlab.com:x/y.git", None).unwrap();
        assert_eq!(found.id, "b");
    }

    #[test]
    fn resolve_no_match_returns_none() {
        let accounts = vec![acct("a", "github.com", 1)];
        assert!(resolve(&accounts, "https://bitbucket.org/x/y", None).is_none());
    }

    #[test]
    fn resolve_prefers_override_then_oldest() {
        let accounts = vec![acct("old", "github.com", 1), acct("new", "github.com", 2)];
        // No preference → oldest.
        assert_eq!(
            resolve(&accounts, "https://github.com/x", None).unwrap().id,
            "old"
        );
        // Preference wins.
        assert_eq!(
            resolve(&accounts, "https://github.com/x", Some("new"))
                .unwrap()
                .id,
            "new"
        );
    }
}
