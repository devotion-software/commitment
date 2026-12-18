//! The repositories an account can reach on its forge — for picking one to
//! clone instead of pasting its URL.

use serde_json::Value;

use super::http_client;
use crate::credentials::accounts::Provider;
use crate::error::CommitmentError;

/// One repository on a forge.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRepo {
    /// The user, organisation, group (`group/sub`) or workspace it's under.
    pub owner: String,
    pub name: String,
    /// `owner/name`.
    pub full_name: String,
    pub description: Option<String>,
    pub private: bool,
    pub https_url: String,
    pub ssh_url: String,
    pub web_url: String,
    /// Last push / activity (ISO-8601), for "most recent first".
    pub updated_at: Option<String>,
}

/// Stop after this many pages (100 a page) — enough for anyone's picker.
const MAX_PAGES: u32 = 10;

fn s(v: &Value, ptr: &str) -> String {
    v.pointer(ptr)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn opt(v: &Value, ptr: &str) -> Option<String> {
    v.pointer(ptr)
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
        .map(str::to_string)
}

pub fn parse_github(v: &Value) -> RemoteRepo {
    RemoteRepo {
        owner: s(v, "/owner/login"),
        name: s(v, "/name"),
        full_name: s(v, "/full_name"),
        description: opt(v, "/description"),
        private: v.get("private").and_then(Value::as_bool).unwrap_or(false),
        https_url: s(v, "/clone_url"),
        ssh_url: s(v, "/ssh_url"),
        web_url: s(v, "/html_url"),
        updated_at: opt(v, "/pushed_at").or_else(|| opt(v, "/updated_at")),
    }
}

pub fn parse_gitlab(v: &Value) -> RemoteRepo {
    RemoteRepo {
        owner: s(v, "/namespace/full_path"),
        name: s(v, "/path"),
        full_name: s(v, "/path_with_namespace"),
        description: opt(v, "/description"),
        private: v.get("visibility").and_then(Value::as_str) != Some("public"),
        https_url: s(v, "/http_url_to_repo"),
        ssh_url: s(v, "/ssh_url_to_repo"),
        web_url: s(v, "/web_url"),
        updated_at: opt(v, "/last_activity_at"),
    }
}

/// Bitbucket's https clone link carries the username (`https://me@bitbucket.org/…`);
/// it's dropped so the URL is the plain one.
fn strip_userinfo(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => match rest.split_once('@') {
            Some((user, host)) if !user.contains('/') => format!("{scheme}://{host}"),
            _ => url.to_string(),
        },
        None => url.to_string(),
    }
}

pub fn parse_bitbucket(v: &Value) -> RemoteRepo {
    let clone = |kind: &str| {
        v.pointer("/links/clone")
            .and_then(Value::as_array)
            .and_then(|links| {
                links
                    .iter()
                    .find(|l| l.get("name").and_then(Value::as_str) == Some(kind))
            })
            .and_then(|l| l.get("href"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    RemoteRepo {
        owner: s(v, "/workspace/slug"),
        name: s(v, "/slug"),
        full_name: s(v, "/full_name"),
        description: opt(v, "/description"),
        private: v
            .get("is_private")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        https_url: strip_userinfo(&clone("https")),
        ssh_url: clone("ssh"),
        web_url: s(v, "/links/html/href"),
        updated_at: opt(v, "/updated_on"),
    }
}

/// A repository name GitHub takes: letters, digits, `-`, `_` and `.`, not
/// `.` or `..` alone, at most 100 characters.
pub fn valid_github_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Make a new, empty repository `name` for the signed-in GitHub user on
/// `host` (Publish to GitHub…). Nothing is pushed here.
pub async fn create_github_repo(
    host: &str,
    token: &str,
    name: &str,
    private: bool,
    description: Option<&str>,
) -> Result<RemoteRepo, CommitmentError> {
    create_github_repo_at(
        &super::github::api_base(host),
        token,
        name,
        private,
        description,
    )
    .await
}

pub(crate) async fn create_github_repo_at(
    base: &str,
    token: &str,
    name: &str,
    private: bool,
    description: Option<&str>,
) -> Result<RemoteRepo, CommitmentError> {
    let name = name.trim();
    if !valid_github_name(name) {
        return Err(CommitmentError::Refused(
            "A repository name can have letters, numbers, - _ and . only.".into(),
        ));
    }
    let mut body = serde_json::json!({ "name": name, "private": private, "auto_init": false });
    if let Some(d) = description.map(str::trim).filter(|d| !d.is_empty()) {
        body["description"] = Value::from(d);
    }
    let resp = http_client()?
        .post(format!("{base}/user/repos"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .json(&body)
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if status == reqwest::StatusCode::UNPROCESSABLE_ENTITY {
        let taken = v
            .pointer("/errors")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|e| s(e, "/message").contains("already exists"));
        return Err(CommitmentError::Refused(if taken {
            format!("You already have a repository called {name} on GitHub. Pick another name.")
        } else {
            format!("GitHub didn't take that: {}", s(&v, "/message"))
        }));
    }
    if !status.is_success() {
        return Err(CommitmentError::Network(format!(
            "GitHub {status}: {}",
            s(&v, "/message")
        )));
    }
    Ok(parse_github(&v))
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value, CommitmentError> {
    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CommitmentError::Network(format!("{status}: {text}")));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

/// Every repository `token` can reach on `host`: your own, ones you
/// collaborate on, and your organisations' / groups' / workspaces'. Most
/// recently active first.
pub async fn list_repos(
    provider: Provider,
    host: &str,
    token: &str,
) -> Result<Vec<RemoteRepo>, CommitmentError> {
    let client = http_client()?;
    let bearer = format!("Bearer {token}");
    let mut out = Vec::new();
    match provider {
        Provider::Github => {
            let base = super::github::api_base(host);
            for page in 1..=MAX_PAGES {
                let url = format!(
                    "{base}/user/repos?per_page=100&page={page}&sort=pushed\
                     &affiliation=owner,collaborator,organization_member"
                );
                let v = get_json(
                    client
                        .get(url)
                        .header("Authorization", &bearer)
                        .header("Accept", "application/vnd.github+json")
                        .header("X-GitHub-Api-Version", "2022-11-28"),
                )
                .await?;
                let items = v.as_array().cloned().unwrap_or_default();
                out.extend(items.iter().map(parse_github));
                if items.len() < 100 {
                    break;
                }
            }
        }
        Provider::Gitlab => {
            let base = super::gitlab::api_base(host);
            for page in 1..=MAX_PAGES {
                let url = format!(
                    "{base}/projects?membership=true&simple=true&per_page=100&page={page}\
                     &order_by=last_activity_at&archived=false"
                );
                let v = get_json(client.get(url).header("Authorization", &bearer)).await?;
                let items = v.as_array().cloned().unwrap_or_default();
                out.extend(items.iter().map(parse_gitlab));
                if items.len() < 100 {
                    break;
                }
            }
        }
        Provider::Bitbucket => {
            if !(host.is_empty() || host == "bitbucket.org") {
                return Err(super::unsupported(
                    "Listing repositories on Bitbucket Server",
                ));
            }
            let mut next = Some(format!(
                "{}/repositories?role=member&pagelen=100&sort=-updated_on",
                super::bitbucket::api_base(host)
            ));
            let mut pages = 0;
            while let Some(url) = next.take() {
                let v = get_json(super::bitbucket::authorize(client.get(url), token)).await?;
                if let Some(items) = v.get("values").and_then(Value::as_array) {
                    out.extend(items.iter().map(parse_bitbucket));
                }
                pages += 1;
                if pages < MAX_PAGES {
                    next = v.get("next").and_then(Value::as_str).map(str::to_string);
                }
            }
        }
        Provider::Generic => {}
    }
    // GitLab's `simple` projects and paging can repeat one; keep the first.
    let mut seen = std::collections::HashSet::new();
    out.retain(|r| seen.insert(r.full_name.to_lowercase()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A server answering one request per entry with (status, body), handing
    /// back what each request said.
    async fn serve(
        answers: Vec<(u16, String)>,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap();
                tx.send(String::from_utf8_lossy(&buf[..n]).to_string())
                    .unwrap();
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        });
        (base, rx)
    }

    #[test]
    fn github_names_are_checked() {
        assert!(valid_github_name("my-app_2.0"));
        assert!(!valid_github_name("my app"));
        assert!(!valid_github_name(".."));
        assert!(!valid_github_name(""));
    }

    #[tokio::test]
    async fn publishing_makes_the_repository_or_says_the_name_is_taken() {
        let made = json!({
            "name": "app", "full_name": "me/app", "owner": { "login": "me" }, "private": true,
            "clone_url": "https://github.com/me/app.git", "ssh_url": "git@github.com:me/app.git",
            "html_url": "https://github.com/me/app"
        });
        let taken = json!({
            "message": "Repository creation failed.",
            "errors": [{ "resource": "Repository", "field": "name", "message": "name already exists on this account" }]
        });
        let (base, mut seen) = serve(vec![(201, made.to_string()), (422, taken.to_string())]).await;

        let repo = create_github_repo_at(&base, "t", " app ", true, Some("A thing"))
            .await
            .unwrap();
        assert_eq!(repo.https_url, "https://github.com/me/app.git");
        let req = seen.recv().await.unwrap();
        assert!(req.starts_with("POST /user/repos"));
        let body: Value = serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(
            body,
            json!({ "name": "app", "private": true, "auto_init": false, "description": "A thing" })
        );

        let err = create_github_repo_at(&base, "t", "app", false, None)
            .await
            .unwrap_err();
        assert!(err
            .to_string()
            .contains("already have a repository called app"));

        // A bad name never reaches GitHub.
        assert!(create_github_repo_at(&base, "t", "my app", false, None)
            .await
            .is_err());
    }

    #[test]
    fn github_repo() {
        let r = parse_github(&json!({
            "name": "hello", "full_name": "acme/hello", "owner": { "login": "acme" },
            "description": "Says hi", "private": true,
            "clone_url": "https://github.com/acme/hello.git",
            "ssh_url": "git@github.com:acme/hello.git",
            "html_url": "https://github.com/acme/hello",
            "pushed_at": "2026-12-01T10:00:00Z"
        }));
        assert_eq!(r.owner, "acme");
        assert_eq!(r.full_name, "acme/hello");
        assert!(r.private);
        assert_eq!(r.ssh_url, "git@github.com:acme/hello.git");
        assert_eq!(r.updated_at.as_deref(), Some("2026-12-01T10:00:00Z"));
    }

    #[test]
    fn gitlab_project_in_a_subgroup() {
        let r = parse_gitlab(&json!({
            "path": "api", "path_with_namespace": "acme/backend/api",
            "namespace": { "full_path": "acme/backend" },
            "description": "", "visibility": "internal",
            "http_url_to_repo": "https://gitlab.com/acme/backend/api.git",
            "ssh_url_to_repo": "git@gitlab.com:acme/backend/api.git",
            "web_url": "https://gitlab.com/acme/backend/api",
            "last_activity_at": "2026-11-30T09:00:00Z"
        }));
        assert_eq!(r.owner, "acme/backend");
        assert_eq!(r.name, "api");
        assert_eq!(r.description, None);
        assert!(r.private);
    }

    #[test]
    fn bitbucket_repo_drops_the_username_from_its_https_link() {
        let r = parse_bitbucket(&json!({
            "slug": "site", "full_name": "team/site", "workspace": { "slug": "team" },
            "is_private": false,
            "links": {
                "clone": [
                    { "name": "https", "href": "https://me@bitbucket.org/team/site.git" },
                    { "name": "ssh", "href": "git@bitbucket.org:team/site.git" }
                ],
                "html": { "href": "https://bitbucket.org/team/site" }
            },
            "updated_on": "2026-11-01T00:00:00Z"
        }));
        assert_eq!(r.https_url, "https://bitbucket.org/team/site.git");
        assert_eq!(r.ssh_url, "git@bitbucket.org:team/site.git");
        assert!(!r.private);
    }

    #[test]
    fn github_repo_maps_every_field() {
        let r = parse_github(&json!({
            "name": "hello", "full_name": "acme/hello", "owner": { "login": "acme" },
            "description": "Says hi", "private": false,
            "clone_url": "https://github.com/acme/hello.git",
            "ssh_url": "git@github.com:acme/hello.git",
            "html_url": "https://github.com/acme/hello",
            "pushed_at": "2026-12-01T10:00:00Z", "updated_at": "2026-11-01T10:00:00Z"
        }));
        assert_eq!(
            r,
            RemoteRepo {
                owner: "acme".into(),
                name: "hello".into(),
                full_name: "acme/hello".into(),
                description: Some("Says hi".into()),
                private: false,
                https_url: "https://github.com/acme/hello.git".into(),
                ssh_url: "git@github.com:acme/hello.git".into(),
                web_url: "https://github.com/acme/hello".into(),
                updated_at: Some("2026-12-01T10:00:00Z".into()),
            }
        );
    }

    #[test]
    fn github_repo_never_pushed_falls_back_to_updated_at() {
        let r = parse_github(&json!({
            "name": "empty", "description": null, "pushed_at": null,
            "updated_at": "2026-10-10T00:00:00Z"
        }));
        assert_eq!(r.updated_at.as_deref(), Some("2026-10-10T00:00:00Z"));
        assert_eq!(r.description, None);
        // Missing `private` reads as public; missing strings as empty.
        assert!(!r.private);
        assert_eq!(r.owner, "");
        assert_eq!(r.https_url, "");
        assert_eq!(parse_github(&json!({})).updated_at, None);
    }

    #[test]
    fn gitlab_visibility_decides_private() {
        let public = parse_gitlab(&json!({ "visibility": "public" }));
        assert!(!public.private);
        assert!(parse_gitlab(&json!({ "visibility": "private" })).private);
        // `simple=true` projects may omit visibility: treated as private.
        assert!(parse_gitlab(&json!({})).private);
    }

    #[test]
    fn gitlab_project_maps_urls_and_activity() {
        let r = parse_gitlab(&json!({
            "path": "web", "path_with_namespace": "me/web",
            "namespace": { "full_path": "me" }, "description": "  The site  ",
            "visibility": "public",
            "http_url_to_repo": "https://gl.corp.io/me/web.git",
            "ssh_url_to_repo": "ssh://git@gl.corp.io:2222/me/web.git",
            "web_url": "https://gl.corp.io/me/web",
            "last_activity_at": "2026-11-30T09:00:00.000Z"
        }));
        assert_eq!(r.https_url, "https://gl.corp.io/me/web.git");
        assert_eq!(r.ssh_url, "ssh://git@gl.corp.io:2222/me/web.git");
        assert_eq!(r.web_url, "https://gl.corp.io/me/web");
        assert_eq!(r.full_name, "me/web");
        // Non-blank descriptions are kept as they are.
        assert_eq!(r.description.as_deref(), Some("  The site  "));
        assert_eq!(r.updated_at.as_deref(), Some("2026-11-30T09:00:00.000Z"));
    }

    #[test]
    fn strip_userinfo_only_drops_credentials_in_the_authority() {
        assert_eq!(
            strip_userinfo("https://me@bitbucket.org/t/r.git"),
            "https://bitbucket.org/t/r.git"
        );
        assert_eq!(
            strip_userinfo("https://me:pw@bitbucket.org/t/r.git"),
            "https://bitbucket.org/t/r.git"
        );
        // An @ in the path (after a /) is not userinfo.
        assert_eq!(
            strip_userinfo("https://bitbucket.org/t/r@v2.git"),
            "https://bitbucket.org/t/r@v2.git"
        );
        assert_eq!(
            strip_userinfo("https://bitbucket.org/t/r.git"),
            "https://bitbucket.org/t/r.git"
        );
        // Not a URL with a scheme: unchanged.
        assert_eq!(
            strip_userinfo("git@bitbucket.org:t/r.git"),
            "git@bitbucket.org:t/r.git"
        );
        assert_eq!(strip_userinfo(""), "");
    }

    #[test]
    fn bitbucket_repo_without_clone_links() {
        let r = parse_bitbucket(&json!({
            "slug": "x", "full_name": "team/x", "is_private": true,
            "links": { "clone": [ { "name": "ftp", "href": "ftp://nope" } ] },
            "description": ""
        }));
        assert_eq!(r.https_url, "");
        assert_eq!(r.ssh_url, "");
        assert_eq!(r.web_url, "");
        assert!(r.private);
        assert_eq!(r.description, None);
        let r = parse_bitbucket(&json!({ "slug": "y" }));
        assert_eq!(r.https_url, "");
        assert!(!r.private);
        assert_eq!(r.updated_at, None);
    }

    #[test]
    fn remote_repo_serializes_camel_case() {
        let v = serde_json::to_value(parse_github(&json!({
            "full_name": "a/b", "clone_url": "https://h/a/b.git", "ssh_url": "git@h:a/b.git",
            "html_url": "https://h/a/b"
        })))
        .unwrap();
        assert_eq!(v["fullName"], "a/b");
        assert_eq!(v["httpsUrl"], "https://h/a/b.git");
        assert_eq!(v["sshUrl"], "git@h:a/b.git");
        assert_eq!(v["webUrl"], "https://h/a/b");
        assert!(v["updatedAt"].is_null());
    }

    // These return before any request is sent.
    #[tokio::test]
    async fn generic_hosts_list_nothing() {
        assert!(list_repos(Provider::Generic, "git.example.com", "t")
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn bitbucket_server_listing_is_refused() {
        let err = list_repos(Provider::Bitbucket, "bb.corp.com", "t")
            .await
            .unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
        assert!(err.to_string().contains("Bitbucket Server"));
    }
}
