//! Bitbucket forge provider: Bitbucket Cloud (REST 2.0, bitbucket.org) and
//! Bitbucket Server / Data Center (REST 1.0 on the company's own host).
//!
//! The two APIs share little beyond the name: Server keeps repositories
//! under projects (`/projects/{KEY}/repos/{slug}`), names fields differently,
//! gives dates in milliseconds, keeps build statuses in a separate API keyed
//! by commit, lists a pull request's comments in its activity feed, and wants
//! the pull request's version to merge it.

use async_trait::async_trait;
use serde_json::Value;

use super::diff::parse_unified_diff;
use super::{
    http_client, CiCheck, CiStatus, ForgeProvider, MergeMethod, PullRequest, PullRequestPage,
    ReviewComment, PR_PAGE_SIZE,
};
use crate::error::CommitmentError;
use crate::git::dto::FileDiff;

pub struct BitbucketProvider {
    api_base: String,
    /// Bitbucket Server / Data Center rather than Cloud.
    server: bool,
    /// Server only: `https://{host}`, for the build-status API.
    host_base: String,
    /// Cloud: the workspace. Server: the project key (or `~user` for a
    /// personal repository).
    workspace: String,
    repo: String,
    token: String,
}

/// Whether `host` is Bitbucket Cloud (empty means Cloud).
pub fn is_cloud(host: &str) -> bool {
    host.is_empty() || host == "bitbucket.org"
}

/// REST API base for a Bitbucket host.
pub fn api_base(host: &str) -> String {
    if is_cloud(host) {
        "https://api.bitbucket.org/2.0".to_string()
    } else {
        // Bitbucket Server / Data Center.
        format!(
            "{}/rest/api/1.0",
            crate::credentials::accounts::web_base(host)
        )
    }
}

/// A Server repository's project from the owner part of its remote URL:
/// https remotes put `scm/` in front (`/scm/proj/repo.git`), and project keys
/// are upper case (`proj` → `PROJ`); personal repositories keep `~user`.
pub fn server_project(owner: &str) -> String {
    let key = owner.strip_prefix("scm/").unwrap_or(owner);
    if key.starts_with('~') {
        key.to_string()
    } else {
        key.to_ascii_uppercase()
    }
}

impl BitbucketProvider {
    pub fn new(host: &str, owner: &str, repo: &str, token: &str) -> Self {
        let server = !is_cloud(host);
        Self {
            api_base: api_base(host),
            server,
            host_base: crate::credentials::accounts::web_base(host),
            workspace: if server {
                server_project(owner)
            } else {
                owner.to_string()
            },
            repo: repo.to_string(),
            token: token.to_string(),
        }
    }

    fn repo_url(&self, suffix: &str) -> String {
        if self.server {
            format!(
                "{}/projects/{}/repos/{}{suffix}",
                self.api_base, self.workspace, self.repo
            )
        } else {
            format!(
                "{}/repositories/{}/{}{suffix}",
                self.api_base, self.workspace, self.repo
            )
        }
    }

    /// Server: a pull request's URL (`…/pull-requests/{n}{suffix}`).
    fn server_pr_url(&self, number: u64, suffix: &str) -> String {
        self.repo_url(&format!("/pull-requests/{number}{suffix}"))
    }

    fn auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        authorize(req, &self.token)
    }
}

/// How a stored Bitbucket secret signs in. An API token or app password is
/// stored as `user:secret` and goes as Basic auth (an API token's user is your
/// Atlassian email, an app password's your username). An access token
/// (repository / project / workspace) or OAuth token has no colon and goes as
/// a Bearer token.
#[derive(Debug, PartialEq, Eq)]
pub enum Secret<'a> {
    Basic { user: &'a str, secret: &'a str },
    Bearer(&'a str),
}

pub fn secret(token: &str) -> Secret<'_> {
    match token.split_once(':') {
        Some((user, secret)) if !user.is_empty() && !secret.is_empty() => {
            Secret::Basic { user, secret }
        }
        _ => Secret::Bearer(token),
    }
}

/// Sign a Bitbucket API request with a stored secret.
pub fn authorize(req: reqwest::RequestBuilder, token: &str) -> reqwest::RequestBuilder {
    match secret(token) {
        Secret::Basic { user, secret } => req.basic_auth(user, Some(secret)),
        Secret::Bearer(token) => req.header("Authorization", format!("Bearer {token}")),
    }
}

/// The user and password git sends over HTTPS. An API token or app password
/// goes with your Bitbucket username (not the email it uses for the API); on
/// Bitbucket Cloud an access or OAuth token goes with the literal user
/// `x-token-auth`. Bitbucket Server takes its HTTP access tokens with your
/// username.
pub fn git_credentials(host: &str, username: &str, token: &str) -> (String, String) {
    match secret(token) {
        Secret::Basic { secret, .. } => (username.to_string(), secret.to_string()),
        Secret::Bearer(token) if is_cloud(host) => ("x-token-auth".into(), token.to_string()),
        Secret::Bearer(token) => (username.to_string(), token.to_string()),
    }
}

/// Map a Bitbucket PR JSON object to our DTO.
pub fn parse_pull(v: &Value) -> PullRequest {
    let raw_state = v.get("state").and_then(Value::as_str).unwrap_or("OPEN");
    let state = match raw_state {
        "MERGED" => "merged",
        "DECLINED" | "SUPERSEDED" => "closed",
        _ => "open",
    };
    PullRequest {
        number: v.get("id").and_then(Value::as_u64).unwrap_or(0),
        title: v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        state: state.to_string(),
        author: v
            .get("author")
            .and_then(|a| a.get("display_name").or_else(|| a.get("nickname")))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        source_branch: v
            .get("source")
            .and_then(|s| s.get("branch"))
            .and_then(|b| b.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        target_branch: v
            .get("destination")
            .and_then(|s| s.get("branch"))
            .and_then(|b| b.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        web_url: v
            .get("links")
            .and_then(|l| l.get("html"))
            .and_then(|h| h.get("href"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        draft: false,
        body: v
            .get("summary")
            .and_then(|s| s.get("raw"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        created_at: v
            .get("created_on")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        updated_at: v
            .get("updated_on")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        labels: Vec::new(),
        requested_reviewers: v
            .get("reviewers")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| r.get("display_name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        comment_count: v.get("comment_count").and_then(Value::as_u64),
        has_conflicts: None,
        from_fork: match (
            v.pointer("/source/repository/full_name")
                .and_then(Value::as_str),
            v.pointer("/destination/repository/full_name")
                .and_then(Value::as_str),
        ) {
            (Some(s), Some(d)) => Some(!s.eq_ignore_ascii_case(d)),
            _ => None,
        },
        head_sha: v
            .pointer("/source/commit/hash")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

/// Map Bitbucket commit statuses to a `CiStatus`.
pub fn parse_ci(statuses: &Value) -> CiStatus {
    let checks: Vec<CiCheck> = statuses
        .get("values")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|s| CiCheck {
                    name: s
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("build")
                        .to_string(),
                    status: normalise_state(
                        s.get("state")
                            .and_then(Value::as_str)
                            .unwrap_or("INPROGRESS"),
                    ),
                    url: s.get("url").and_then(Value::as_str).map(str::to_string),
                    summary: None,
                    duration_secs: None,
                })
                .collect()
        })
        .unwrap_or_default();
    let state = if checks.is_empty() {
        "none".to_string()
    } else if checks.iter().any(|c| c.status == "failure") {
        "failure".to_string()
    } else if checks.iter().any(|c| c.status == "pending") {
        "pending".to_string()
    } else {
        "success".to_string()
    };
    CiStatus { state, checks }
}

// ── Bitbucket Server ─────────────────────────────────────────────────────────

/// An ISO-8601 UTC time from Server's milliseconds since the epoch.
pub fn iso_from_millis(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn millis_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_i64)
        .map(iso_from_millis)
        .unwrap_or_default()
}

/// A Server user's name: `displayName`, else the login `name`.
fn server_user(u: Option<&Value>) -> String {
    u.and_then(|u| u.get("displayName").or_else(|| u.get("name")))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Map a Bitbucket Server pull request to our DTO.
pub fn parse_server_pull(v: &Value) -> PullRequest {
    let state = match v.get("state").and_then(Value::as_str).unwrap_or("OPEN") {
        "MERGED" => "merged",
        "DECLINED" => "closed",
        _ => "open",
    };
    let branch = |side: &str| {
        v.get(side)
            .and_then(|r| r.get("displayId"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    PullRequest {
        number: v.get("id").and_then(Value::as_u64).unwrap_or(0),
        title: v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        state: state.to_string(),
        author: server_user(v.get("author").and_then(|a| a.get("user"))),
        source_branch: branch("fromRef"),
        target_branch: branch("toRef"),
        web_url: v
            .get("links")
            .and_then(|l| l.get("self"))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|h| h.get("href"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        draft: v.get("draft").and_then(Value::as_bool).unwrap_or(false),
        body: v
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        created_at: millis_field(v, "createdDate"),
        updated_at: millis_field(v, "updatedDate"),
        labels: Vec::new(),
        requested_reviewers: v
            .get("reviewers")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|r| server_user(r.get("user")))
                    .filter(|n| !n.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        comment_count: v
            .get("properties")
            .and_then(|p| p.get("commentCount"))
            .and_then(Value::as_u64),
        has_conflicts: None,
        from_fork: match (
            v.pointer("/fromRef/repository/id").and_then(Value::as_u64),
            v.pointer("/toRef/repository/id").and_then(Value::as_u64),
        ) {
            (Some(s), Some(d)) => Some(s != d),
            _ => None,
        },
        head_sha: v
            .pointer("/fromRef/latestCommit")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

/// Map Server build statuses (`/rest/build-status/1.0/commits/{sha}`): the
/// same shape as Cloud's, but a status may have only a `key`.
pub fn parse_server_ci(statuses: &Value) -> CiStatus {
    let mut v = statuses.clone();
    if let Some(arr) = v.get_mut("values").and_then(Value::as_array_mut) {
        for s in arr {
            if s.get("name").and_then(Value::as_str).is_none() {
                if let Some(key) = s.get("key").cloned() {
                    s["name"] = key;
                }
            }
        }
    }
    parse_ci(&v)
}

/// A pull request's comments from its Server activity feed (oldest first;
/// the feed runs newest first). Replies are flattened in after their comment.
pub fn parse_server_comments(activities: &Value) -> Vec<ReviewComment> {
    fn push(c: &Value, anchor: Option<&Value>, out: &mut Vec<ReviewComment>) {
        out.push(ReviewComment {
            system: false,
            id: c
                .get("id")
                .and_then(Value::as_u64)
                .map(|x| x.to_string())
                .unwrap_or_default(),
            author: server_user(c.get("author")),
            body: c
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            path: anchor
                .and_then(|a| a.get("path"))
                .and_then(Value::as_str)
                .map(str::to_string),
            line: anchor.and_then(|a| a.get("line")).and_then(Value::as_u64),
            created_at: millis_field(c, "createdDate"),
        });
        for reply in c
            .get("comments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            push(reply, anchor, out);
        }
    }
    let mut out = Vec::new();
    let mut activities: Vec<&Value> = activities
        .get("values")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    activities.reverse();
    for a in activities {
        if a.get("action").and_then(Value::as_str) != Some("COMMENTED") {
            continue;
        }
        if let Some(c) = a.get("comment") {
            push(c, a.get("commentAnchor"), &mut out);
        }
    }
    out
}

fn normalise_state(s: &str) -> String {
    match s {
        "SUCCESSFUL" => "success",
        "FAILED" | "STOPPED" => "failure",
        _ => "pending",
    }
    .to_string()
}

/// Server's id for a merge strategy.
fn server_strategy(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Squash => "squash",
        MergeMethod::Rebase => "ff-only",
        MergeMethod::Merge => "no-ff",
    }
}

/// The body Server wants to open a pull request: both refs in full, each
/// naming its repository.
fn server_create_payload(
    project: &str,
    repo: &str,
    title: &str,
    body: &str,
    source: &str,
    target: &str,
) -> Value {
    let side = |branch: &str| {
        serde_json::json!({
            "id": format!("refs/heads/{branch}"),
            "repository": { "slug": repo, "project": { "key": project } },
        })
    };
    serde_json::json!({
        "title": title,
        "description": body,
        "fromRef": side(source),
        "toRef": side(target),
    })
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value, CommitmentError> {
    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if let Some(limited) = super::rate_limit(&resp) {
        return Err(limited);
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CommitmentError::Network(format!(
            "Bitbucket API {status}: {text}"
        )));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

/// Bitbucket Cloud's filter for a search typed in the list: the title, or
/// the source branch.
pub fn cloud_search(query: &str) -> String {
    let q = query.replace('\\', "\\\\").replace('"', "\\\"");
    format!("title ~ \"{q}\" OR source.branch.name ~ \"{q}\"")
}

/// A page from Bitbucket Server, with where the next one starts.
pub fn parse_server_page(v: &Value) -> PullRequestPage {
    let items = v
        .get("values")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(parse_server_pull).collect())
        .unwrap_or_default();
    let last = v.get("isLastPage").and_then(Value::as_bool).unwrap_or(true);
    let next = (!last)
        .then(|| v.get("nextPageStart").and_then(Value::as_u64))
        .flatten()
        .map(|n| n.to_string());
    PullRequestPage { items, next }
}

#[async_trait]
impl ForgeProvider for BitbucketProvider {
    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
        // Every open one, page by page: Cloud says where the next page is
        // (`next`), Server where it starts (`nextPageStart`).
        let client = http_client()?;
        let mut out = Vec::new();
        if self.server {
            let mut start = Some("0".to_string());
            for _ in 0..super::MAX_PR_PAGES {
                let Some(s) = start.take() else { break };
                let url = self.repo_url(&format!(
                    "/pull-requests?state=OPEN&order=NEWEST&limit=100&start={s}"
                ));
                let page = parse_server_page(&get_json(self.auth(client.get(url))).await?);
                out.extend(page.items);
                start = page.next;
            }
            return Ok(out);
        }
        let mut url = Some(self.repo_url("/pullrequests?state=OPEN&pagelen=50"));
        for _ in 0..super::MAX_PR_PAGES {
            let Some(u) = url.take() else { break };
            let v = get_json(self.auth(client.get(u))).await?;
            out.extend(
                v.get("values")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(parse_pull),
            );
            url = v.get("next").and_then(Value::as_str).map(str::to_string);
        }
        Ok(out)
    }

    async fn list_pull_requests_in(
        &self,
        state: &str,
    ) -> Result<Vec<PullRequest>, CommitmentError> {
        let bb = match state {
            "merged" => "MERGED",
            "closed" => "DECLINED",
            _ => "OPEN",
        };
        let client = http_client()?;
        if self.server {
            let url = self.repo_url(&format!("/pull-requests?state={bb}&order=NEWEST&limit=100"));
            let v = get_json(self.auth(client.get(url))).await?;
            return Ok(v
                .get("values")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(parse_server_pull).collect())
                .unwrap_or_default());
        }
        let url = self.repo_url(&format!("/pullrequests?state={bb}&sort=-updated_on"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.get("values")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(parse_pull).collect())
            .unwrap_or_default())
    }

    async fn list_pull_request_page(
        &self,
        state: &str,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<PullRequestPage, CommitmentError> {
        let bb = match state {
            "merged" => "MERGED",
            "closed" => "DECLINED",
            _ => "OPEN",
        };
        let query = query.trim();
        let client = http_client()?;
        if self.server {
            let start: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
            let url = self.repo_url(&format!(
                "/pull-requests?state={bb}&order=NEWEST&limit={PR_PAGE_SIZE}&start={start}"
            ));
            let mut req = client.get(url);
            if !query.is_empty() {
                req = req.query(&[("filterText", query)]);
            }
            let v = get_json(self.auth(req)).await?;
            return Ok(parse_server_page(&v));
        }
        let page: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(1);
        let url = self.repo_url(&format!(
            "/pullrequests?state={bb}&sort=-updated_on&pagelen={PR_PAGE_SIZE}&page={page}"
        ));
        let mut req = client.get(url);
        if !query.is_empty() {
            req = req.query(&[("q", cloud_search(query))]);
        }
        let v = get_json(self.auth(req)).await?;
        let items = v
            .get("values")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(parse_pull).collect())
            .unwrap_or_default();
        let next = v.get("next").is_some().then(|| (page + 1).to_string());
        Ok(PullRequestPage { items, next })
    }

    async fn get_pr_diff(&self, number: u64) -> Result<Vec<FileDiff>, CommitmentError> {
        let client = http_client()?;
        let url = if self.server {
            self.server_pr_url(number, ".diff")
        } else {
            self.repo_url(&format!("/pullrequests/{number}/diff"))
        };
        let resp = self
            .auth(client.get(url))
            .send()
            .await
            .map_err(|e| CommitmentError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CommitmentError::Network(format!(
                "Bitbucket API {status}: {text}"
            )));
        }
        let text = resp
            .text()
            .await
            .map_err(|e| CommitmentError::Network(e.to_string()))?;
        Ok(parse_unified_diff(&text))
    }

    async fn get_ci_status(&self, git_ref: &str) -> Result<CiStatus, CommitmentError> {
        let client = http_client()?;
        if self.server {
            // Build statuses are kept by commit: find the ref's tip first.
            let url = self.repo_url(&format!(
                "/commits?until={}&limit=1",
                super::encode_query(git_ref)
            ));
            let commits = get_json(self.auth(client.get(url))).await?;
            let Some(sha) = commits
                .pointer("/values/0/id")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                return Ok(parse_server_ci(&Value::Null));
            };
            let url = format!("{}/rest/build-status/1.0/commits/{sha}", self.host_base);
            return Ok(parse_server_ci(
                &get_json(self.auth(client.get(url))).await?,
            ));
        }
        let url = self.repo_url(&format!(
            "/commit/{}/statuses",
            super::encode_segment(git_ref)
        ));
        Ok(parse_ci(&get_json(self.auth(client.get(url))).await?))
    }

    async fn list_comments(&self, number: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
        let client = http_client()?;
        if self.server {
            let url = self.server_pr_url(number, "/activities?limit=500");
            return Ok(parse_server_comments(
                &get_json(self.auth(client.get(url))).await?,
            ));
        }
        let mut url = Some(self.repo_url(&format!("/pullrequests/{number}/comments?pagelen=100")));
        let mut all = Vec::new();
        for _ in 0..super::MAX_PR_PAGES {
            let Some(u) = url.take() else { break };
            let page = get_json(self.auth(client.get(u))).await?;
            all.extend(
                page.get("values")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
            url = page.get("next").and_then(Value::as_str).map(str::to_string);
        }
        let v = serde_json::json!({ "values": all });
        Ok(v.get("values")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|c| ReviewComment {
                        system: false,
                        id: c
                            .get("id")
                            .and_then(Value::as_u64)
                            .map(|x| x.to_string())
                            .unwrap_or_default(),
                        author: c
                            .get("user")
                            .and_then(|u| u.get("display_name"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        body: c
                            .get("content")
                            .and_then(|ct| ct.get("raw"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        path: c
                            .get("inline")
                            .and_then(|i| i.get("path"))
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        line: c
                            .get("inline")
                            .and_then(|i| i.get("to"))
                            .and_then(Value::as_u64),
                        created_at: c
                            .get("created_on")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn post_comment(&self, number: u64, body: &str) -> Result<(), CommitmentError> {
        let client = http_client()?;
        if self.server {
            let url = self.server_pr_url(number, "/comments");
            let payload = serde_json::json!({ "text": body });
            return get_json(self.auth(client.post(url)).json(&payload))
                .await
                .map(|_| ());
        }
        let url = self.repo_url(&format!("/pullrequests/{number}/comments"));
        let payload = serde_json::json!({ "content": { "raw": body } });
        get_json(self.auth(client.post(url)).json(&payload))
            .await
            .map(|_| ())
    }

    async fn submit_review(
        &self,
        number: u64,
        verdict: super::ReviewVerdict,
        body: &str,
    ) -> Result<(), CommitmentError> {
        use super::ReviewVerdict::*;
        if self.server && verdict != Comment {
            return Err(super::unsupported("Approving on Bitbucket Server"));
        }
        let path = match verdict {
            Approve => "/approve",
            RequestChanges => "/request-changes",
            Comment => return self.post_comment(number, body).await,
        };
        let client = http_client()?;
        let url = self.repo_url(&format!("/pullrequests/{number}{path}"));
        get_json(self.auth(client.post(url))).await?;
        if !body.trim().is_empty() {
            self.post_comment(number, body).await?;
        }
        Ok(())
    }

    async fn set_open(&self, number: u64, open: bool) -> Result<(), CommitmentError> {
        if open {
            return Err(CommitmentError::Refused(
                "Bitbucket can't reopen a declined pull request: open a new one from the same branch."
                    .into(),
            ));
        }
        if self.server {
            return Err(super::unsupported("Declining on Bitbucket Server"));
        }
        let client = http_client()?;
        let url = self.repo_url(&format!("/pullrequests/{number}/decline"));
        get_json(self.auth(client.post(url))).await.map(|_| ())
    }

    async fn mark_ready(&self, number: u64) -> Result<(), CommitmentError> {
        if self.server {
            return Err(super::unsupported("Marking ready on Bitbucket Server"));
        }
        // `draft` is a documented pull request field; the update takes a pull
        // request object, so send its title too rather than rely on a
        // partial body being accepted.
        let client = http_client()?;
        let url = self.repo_url(&format!("/pullrequests/{number}"));
        let pr = get_json(self.auth(client.get(&url))).await?;
        let title = pr.get("title").and_then(Value::as_str).unwrap_or_default();
        get_json(
            self.auth(client.put(url))
                .json(&serde_json::json!({ "title": title, "draft": false })),
        )
        .await
        .map(|_| ())
    }

    async fn merge_pr(&self, number: u64, method: MergeMethod) -> Result<(), CommitmentError> {
        let strategy = match method {
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "fast_forward",
            MergeMethod::Merge => "merge_commit",
        };
        let client = http_client()?;
        if self.server {
            // Server refuses a merge without the pull request's current version.
            let pr = get_json(self.auth(client.get(self.server_pr_url(number, "")))).await?;
            let version = pr.get("version").and_then(Value::as_i64).unwrap_or(0);
            let url = self.server_pr_url(number, &format!("/merge?version={version}"));
            let payload = serde_json::json!({ "strategyId": server_strategy(method) });
            return get_json(self.auth(client.post(url)).json(&payload))
                .await
                .map(|_| ());
        }
        let url = self.repo_url(&format!("/pullrequests/{number}/merge"));
        let payload = serde_json::json!({ "merge_strategy": strategy });
        get_json(self.auth(client.post(url)).json(&payload))
            .await
            .map(|_| ())
    }

    async fn create_pr(
        &self,
        title: &str,
        body: &str,
        source: &str,
        target: &str,
        draft: bool,
    ) -> Result<PullRequest, CommitmentError> {
        let client = http_client()?;
        if self.server {
            let url = self.repo_url("/pull-requests");
            let mut payload =
                server_create_payload(&self.workspace, &self.repo, title, body, source, target);
            if draft {
                payload["draft"] = Value::Bool(true);
            }
            return Ok(parse_server_pull(
                &get_json(self.auth(client.post(url)).json(&payload)).await?,
            ));
        }
        let url = self.repo_url("/pullrequests");
        let payload = serde_json::json!({
            "title": title,
            "summary": { "raw": body },
            "source": { "branch": { "name": source } },
            "destination": { "branch": { "name": target } },
            "draft": draft,
        });
        Ok(parse_pull(
            &get_json(self.auth(client.post(url)).json(&payload)).await?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_and_secret_goes_as_basic_anything_else_as_bearer() {
        assert_eq!(
            secret("me@example.com:ATATT3x"),
            Secret::Basic {
                user: "me@example.com",
                secret: "ATATT3x"
            }
        );
        assert_eq!(secret("ATCTT3x"), Secret::Bearer("ATCTT3x"));
        assert_eq!(secret(":x"), Secret::Bearer(":x"));
        let req = authorize(reqwest::Client::new().get("https://x"), "me:pw")
            .build()
            .unwrap();
        assert_eq!(
            req.headers()["authorization"],
            "Basic bWU6cHc=" // me:pw
        );
        let req = authorize(reqwest::Client::new().get("https://x"), "tok")
            .build()
            .unwrap();
        assert_eq!(req.headers()["authorization"], "Bearer tok");
    }

    #[test]
    fn git_gets_the_username_or_x_token_auth() {
        assert_eq!(
            git_credentials("bitbucket.org", "jdoe", "me@example.com:ATATT"),
            ("jdoe".into(), "ATATT".into())
        );
        assert_eq!(
            git_credentials("bitbucket.org", "jdoe", "ATCTT"),
            ("x-token-auth".into(), "ATCTT".into())
        );
        assert_eq!(
            git_credentials("git.corp.com", "jdoe", "BBDC-tok"),
            ("jdoe".into(), "BBDC-tok".into())
        );
    }

    #[test]
    fn a_cloud_search_matches_title_or_branch_and_escapes_quotes() {
        assert_eq!(
            cloud_search(r#"say "hi""#),
            r#"title ~ "say \"hi\"" OR source.branch.name ~ "say \"hi\"""#
        );
    }

    #[test]
    fn a_server_page_says_where_the_next_starts() {
        let more = serde_json::json!({ "values": [], "isLastPage": false, "nextPageStart": 50 });
        assert_eq!(parse_server_page(&more).next.as_deref(), Some("50"));
        let last = serde_json::json!({ "values": [], "isLastPage": true, "nextPageStart": 50 });
        assert_eq!(parse_server_page(&last).next, None);
    }

    #[test]
    fn api_base_cloud_and_server() {
        assert_eq!(api_base("bitbucket.org"), "https://api.bitbucket.org/2.0");
        assert_eq!(api_base("bb.corp.com"), "https://bb.corp.com/rest/api/1.0");
    }

    #[test]
    fn repo_url_composes() {
        let p = BitbucketProvider::new("bitbucket.org", "team", "repo", "t");
        assert_eq!(
            p.repo_url("/pullrequests"),
            "https://api.bitbucket.org/2.0/repositories/team/repo/pullrequests"
        );
    }

    #[test]
    fn parse_pull_maps_fields() {
        let v = serde_json::json!({
            "id": 3,
            "title": "BB PR",
            "state": "OPEN",
            "author": { "display_name": "Carol" },
            "source": { "branch": { "name": "feat" } },
            "destination": { "branch": { "name": "main" } },
            "links": { "html": { "href": "https://bitbucket.org/t/r/pull-requests/3" } },
            "summary": { "raw": "body" },
            "created_on": "2024-01-01",
            "updated_on": "2024-01-02"
        });
        let pr = parse_pull(&v);
        assert_eq!(pr.number, 3);
        assert_eq!(pr.state, "open");
        assert_eq!(pr.author, "Carol");
        assert_eq!(pr.source_branch, "feat");
    }

    #[test]
    fn parse_pull_merged() {
        let v = serde_json::json!({ "id": 1, "state": "MERGED" });
        assert_eq!(parse_pull(&v).state, "merged");
    }

    #[test]
    fn parse_ci_aggregates() {
        let v = serde_json::json!({
            "values": [
                { "name": "pipeline", "state": "FAILED", "url": "http://x" },
                { "name": "other", "state": "SUCCESSFUL" }
            ]
        });
        let ci = parse_ci(&v);
        assert_eq!(ci.checks.len(), 2);
        assert_eq!(ci.state, "failure");
    }

    #[test]
    fn normalise_bitbucket_states() {
        assert_eq!(normalise_state("SUCCESSFUL"), "success");
        assert_eq!(normalise_state("FAILED"), "failure");
        assert_eq!(normalise_state("INPROGRESS"), "pending");
        assert_eq!(normalise_state("STOPPED"), "failure");
        assert_eq!(normalise_state("something-new"), "pending");
    }

    #[test]
    fn api_base_defaults_to_cloud_for_an_empty_host() {
        assert_eq!(api_base(""), "https://api.bitbucket.org/2.0");
    }

    #[test]
    fn parse_pull_maps_every_field() {
        let v = serde_json::json!({
            "id": 42,
            "title": "Add search",
            "state": "OPEN",
            "author": { "display_name": "Dana", "nickname": "dana" },
            "source": { "branch": { "name": "feature/search" } },
            "destination": { "branch": { "name": "develop" } },
            "links": { "html": { "href": "https://bitbucket.org/t/r/pull-requests/42" } },
            "summary": { "raw": "Adds a search box.\n\nCloses #7" },
            "created_on": "2026-11-01T09:00:00.000000+00:00",
            "updated_on": "2026-11-02T09:00:00.000000+00:00",
            "reviewers": [
                { "display_name": "Eve" },
                { "nickname": "no-display-name" },
                { "display_name": "Frank" }
            ],
            "comment_count": 5
        });
        let pr = parse_pull(&v);
        assert_eq!(
            pr,
            PullRequest {
                number: 42,
                title: "Add search".into(),
                state: "open".into(),
                author: "Dana".into(),
                source_branch: "feature/search".into(),
                target_branch: "develop".into(),
                web_url: "https://bitbucket.org/t/r/pull-requests/42".into(),
                draft: false,
                body: "Adds a search box.\n\nCloses #7".into(),
                created_at: "2026-11-01T09:00:00.000000+00:00".into(),
                updated_at: "2026-11-02T09:00:00.000000+00:00".into(),
                labels: vec![],
                requested_reviewers: vec!["Eve".into(), "Frank".into()],
                comment_count: Some(5),
                has_conflicts: None,
                from_fork: None,
                head_sha: None,
            }
        );
    }

    #[test]
    fn parse_pull_declined_and_superseded_are_closed() {
        for s in ["DECLINED", "SUPERSEDED"] {
            assert_eq!(
                parse_pull(&serde_json::json!({ "state": s })).state,
                "closed"
            );
        }
        // Unknown or missing states read as open.
        assert_eq!(
            parse_pull(&serde_json::json!({ "state": "WEIRD" })).state,
            "open"
        );
        assert_eq!(parse_pull(&serde_json::json!({})).state, "open");
    }

    #[test]
    fn parse_pull_author_falls_back_to_nickname() {
        let v = serde_json::json!({ "author": { "nickname": "carol99" } });
        assert_eq!(parse_pull(&v).author, "carol99");
    }

    #[test]
    fn parse_pull_tolerates_an_empty_object() {
        let pr = parse_pull(&serde_json::json!({}));
        assert_eq!(pr.number, 0);
        assert_eq!(pr.title, "");
        assert_eq!(pr.author, "");
        assert_eq!(pr.source_branch, "");
        assert_eq!(pr.web_url, "");
        assert!(pr.requested_reviewers.is_empty());
        assert_eq!(pr.comment_count, None);
    }

    #[test]
    fn parse_ci_with_no_statuses_is_none() {
        let ci = parse_ci(&serde_json::json!({ "values": [] }));
        assert_eq!(ci.state, "none");
        assert!(ci.checks.is_empty());
        assert_eq!(parse_ci(&serde_json::json!({})).state, "none");
    }

    #[test]
    fn parse_ci_pending_beats_success_but_not_failure() {
        let v = serde_json::json!({ "values": [
            { "name": "build", "state": "SUCCESSFUL" },
            { "name": "deploy", "state": "INPROGRESS" }
        ]});
        assert_eq!(parse_ci(&v).state, "pending");
        let v = serde_json::json!({ "values": [
            { "name": "a", "state": "SUCCESSFUL" },
            { "name": "b", "state": "SUCCESSFUL" }
        ]});
        assert_eq!(parse_ci(&v).state, "success");
        let v = serde_json::json!({ "values": [
            { "name": "a", "state": "INPROGRESS" },
            { "name": "b", "state": "STOPPED" }
        ]});
        assert_eq!(parse_ci(&v).state, "failure");
    }

    #[test]
    fn parse_ci_fills_defaults_for_missing_fields() {
        let ci = parse_ci(&serde_json::json!({ "values": [ {} ] }));
        assert_eq!(
            ci.checks,
            vec![CiCheck {
                name: "build".into(),
                status: "pending".into(),
                url: None,
                summary: None,
                duration_secs: None,
            }]
        );
        assert_eq!(ci.state, "pending");
        let ci = parse_ci(&serde_json::json!({ "values": [
            { "name": "p", "state": "FAILED", "url": "https://bitbucket.org/t/r/pipelines/1" }
        ]}));
        assert_eq!(
            ci.checks[0].url.as_deref(),
            Some("https://bitbucket.org/t/r/pipelines/1")
        );
    }

    // ── Bitbucket Server ──────────────────────────────────────────────────

    #[test]
    fn server_urls_use_projects_and_repos() {
        let p = BitbucketProvider::new("git.corp.com", "scm/proj", "web", "t");
        assert!(p.server);
        assert_eq!(
            p.repo_url("/pull-requests"),
            "https://git.corp.com/rest/api/1.0/projects/PROJ/repos/web/pull-requests"
        );
        assert_eq!(
            p.server_pr_url(7, ".diff"),
            "https://git.corp.com/rest/api/1.0/projects/PROJ/repos/web/pull-requests/7.diff"
        );
        // Cloud is unchanged.
        let c = BitbucketProvider::new("bitbucket.org", "team", "web", "t");
        assert!(!c.server);
        assert_eq!(
            c.repo_url("/pullrequests"),
            "https://api.bitbucket.org/2.0/repositories/team/web/pullrequests"
        );
    }

    #[test]
    fn server_project_keys_from_remote_owners() {
        assert_eq!(server_project("proj"), "PROJ");
        assert_eq!(server_project("scm/Proj"), "PROJ");
        assert_eq!(server_project("~jsmith"), "~jsmith");
        assert_eq!(server_project("scm/~jsmith"), "~jsmith");
    }

    #[test]
    fn millis_become_iso_utc_times() {
        assert_eq!(iso_from_millis(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_millis(1_709_164_800_999), "2024-02-29T00:00:00Z");
        assert_eq!(iso_from_millis(1_796_818_186_000), "2026-12-09T12:09:46Z");
        let t = "2026-12-09T12:09:46Z";
        assert_eq!(super::super::iso_secs(t), Some(1_796_818_186));
    }

    #[test]
    fn parses_a_server_pull_request() {
        let v = serde_json::json!({
            "id": 12, "version": 3, "title": "Add login", "description": "Fixes #4",
            "state": "OPEN", "draft": true,
            "author": { "user": { "name": "jsmith", "displayName": "Jo Smith" } },
            "fromRef": { "id": "refs/heads/feature/login", "displayId": "feature/login" },
            "toRef": { "id": "refs/heads/main", "displayId": "main" },
            "links": { "self": [{ "href": "https://git.corp.com/projects/P/repos/web/pull-requests/12" }] },
            "createdDate": 0_i64, "updatedDate": 1_796_818_186_000_i64,
            "reviewers": [ { "user": { "displayName": "Al" } }, { "user": { "name": "bo" } }, {} ],
            "properties": { "commentCount": 5 }
        });
        let pr = parse_server_pull(&v);
        assert_eq!(pr.number, 12);
        assert_eq!(pr.title, "Add login");
        assert_eq!(pr.body, "Fixes #4");
        assert_eq!(pr.state, "open");
        assert!(pr.draft);
        assert_eq!(pr.author, "Jo Smith");
        assert_eq!(pr.source_branch, "feature/login");
        assert_eq!(pr.target_branch, "main");
        assert!(pr.web_url.ends_with("/pull-requests/12"));
        assert_eq!(pr.created_at, "1970-01-01T00:00:00Z");
        assert_eq!(pr.updated_at, "2026-12-09T12:09:46Z");
        assert_eq!(pr.requested_reviewers, vec!["Al", "bo"]);
        assert_eq!(pr.comment_count, Some(5));

        let state = |s: &str| parse_server_pull(&serde_json::json!({ "state": s })).state;
        assert_eq!(state("MERGED"), "merged");
        assert_eq!(state("DECLINED"), "closed");
        assert_eq!(state("WHATEVER"), "open");
        let empty = parse_server_pull(&serde_json::json!({}));
        assert_eq!((empty.number, empty.created_at.as_str()), (0, ""));
    }

    #[test]
    fn server_comments_come_from_the_activity_feed_oldest_first() {
        let v = serde_json::json!({ "values": [
            { "action": "COMMENTED",
              "comment": { "id": 3, "text": "Inline", "author": { "displayName": "Bo" },
                           "createdDate": 2000_i64 },
              "commentAnchor": { "path": "src/a.rs", "line": 14 } },
            { "action": "APPROVED", "user": { "displayName": "Al" } },
            { "action": "COMMENTED",
              "comment": { "id": 1, "text": "First", "author": { "name": "al" },
                           "createdDate": 1000_i64,
                           "comments": [ { "id": 2, "text": "Reply", "author": { "displayName": "Bo" } } ] } }
        ]});
        let c = parse_server_comments(&v);
        let ids: Vec<&str> = c.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["1", "2", "3"]);
        assert_eq!(c[0].author, "al");
        assert_eq!(c[0].body, "First");
        assert_eq!(c[0].created_at, "1970-01-01T00:00:01Z");
        assert_eq!((c[1].body.as_str(), c[1].path.as_deref()), ("Reply", None));
        assert_eq!(c[2].path.as_deref(), Some("src/a.rs"));
        assert_eq!(c[2].line, Some(14));
        assert!(parse_server_comments(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn server_build_statuses_fall_back_to_their_key_for_a_name() {
        let v = serde_json::json!({ "values": [
            { "key": "ci-unit", "state": "SUCCESSFUL", "url": "https://ci/1" },
            { "name": "Lint", "key": "lint", "state": "INPROGRESS" }
        ]});
        let ci = parse_server_ci(&v);
        assert_eq!(ci.state, "pending");
        assert_eq!(ci.checks[0].name, "ci-unit");
        assert_eq!(ci.checks[0].status, "success");
        assert_eq!(ci.checks[1].name, "Lint");
        assert_eq!(parse_server_ci(&Value::Null).state, "none");
    }

    #[test]
    fn server_create_and_merge_bodies() {
        let v = server_create_payload("PROJ", "web", "T", "B", "feature/x", "main");
        assert_eq!(v["title"], "T");
        assert_eq!(v["description"], "B");
        assert_eq!(v["fromRef"]["id"], "refs/heads/feature/x");
        assert_eq!(v["toRef"]["id"], "refs/heads/main");
        assert_eq!(v["toRef"]["repository"]["slug"], "web");
        assert_eq!(v["fromRef"]["repository"]["project"]["key"], "PROJ");
        assert_eq!(server_strategy(MergeMethod::Squash), "squash");
        assert_eq!(server_strategy(MergeMethod::Rebase), "ff-only");
        assert_eq!(server_strategy(MergeMethod::Merge), "no-ff");
    }
}
