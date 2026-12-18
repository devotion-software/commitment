//! Forge integration: a `ForgeProvider` abstraction over GitHub, GitLab and
//! Bitbucket (including self-hosted/Enterprise via configurable base URLs).
//!
//! Repos whose remote matches no provider simply get `None` — core git still
//! works fully. Provider detection, repo-slug parsing, endpoint building and
//! response parsing are all pure and unit-tested; the HTTP round-trips need a
//! live forge + token.

pub mod bitbucket;
pub mod diff;
pub mod github;
pub mod gitlab;
pub mod repos;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::credentials::accounts::{parse_host, Provider};
use crate::error::CommitmentError;
use crate::git::dto::FileDiff;

/// A ref (branch, tag or SHA) for a URL path: percent-encoded but for
/// unreserved characters and `/`, which the forges take as part of a
/// branch name there.
pub(crate) fn encode_segment(s: &str) -> String {
    encode(s, b"-_.~/")
}

/// `s` as a query-string value: everything but unreserved characters
/// percent-encoded.
pub(crate) fn encode_query(s: &str) -> String {
    encode(s, b"-_.~")
}

/// Whether `s` is a full commit id rather than a branch name.
pub(crate) fn is_sha(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn encode(s: &str, keep: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || keep.contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A pull request / merge request.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    /// PR/MR number as shown in the UI.
    pub number: u64,
    pub title: String,
    /// "open" | "closed" | "merged" | "draft".
    pub state: String,
    pub author: String,
    pub source_branch: String,
    pub target_branch: String,
    pub web_url: String,
    pub draft: bool,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    /// Label names.
    pub labels: Vec<String>,
    /// People asked to review who haven't yet (logins / usernames).
    pub requested_reviewers: Vec<String>,
    /// Comment count, when the list response includes it.
    pub comment_count: Option<u64>,
    /// Whether it conflicts with its target, when the forge says.
    pub has_conflicts: Option<bool>,
    /// Whether its branch lives in another repository (a fork), when the forge
    /// says. Only a branch known to be in this repository is ever deleted
    /// after a merge: a fork's branch of the same name is somebody else's.
    pub from_fork: Option<bool>,
    /// The commit its branch points at, when the forge says: what its checks
    /// ran on (a fork's branch name means nothing in this repository).
    pub head_sha: Option<String>,
}

/// Pull requests per page of a merged / closed list.
pub const PR_PAGE_SIZE: usize = 50;

/// One page of pull requests, and where the next one starts (none: no more).
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestPage {
    pub items: Vec<PullRequest>,
    pub next: Option<String>,
}

/// The next page number for a forge that pages by number: a full page
/// suggests there are more.
pub fn next_page_number(got: usize, page: usize) -> Option<String> {
    (got >= PR_PAGE_SIZE).then(|| (page + 1).to_string())
}

/// Whether `pr` matches a search typed in the list (title, number, author or
/// branch), for forges searched here rather than on the server.
pub fn pr_matches(pr: &PullRequest, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let q = q.trim_start_matches('#');
    pr.title.to_lowercase().contains(q)
        || pr.number.to_string() == q
        || pr.author.to_lowercase().contains(q)
        || pr.source_branch.to_lowercase().contains(q)
}

/// One reviewer's latest verdict on a PR.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub author: String,
    /// "approved" | "changes_requested" | "commented".
    pub state: String,
    pub body: String,
    pub submitted_at: String,
}

/// The `field` of each object in array `key` (e.g. labels[].name).
/// How many pages of open pull requests to read at most (100 a page): past
/// that the list is cut off rather than taking minutes.
pub(crate) const MAX_PR_PAGES: usize = 20;

/// A rate-limited response as [`CommitmentError::RateLimited`], waiting as
/// long as the forge says (`Retry-After`, or GitHub's `x-ratelimit-reset`).
/// `None` when the response isn't a rate limit.
pub(crate) fn rate_limit(resp: &reqwest::Response) -> Option<CommitmentError> {
    let status = resp.status().as_u16();
    let h = resp.headers();
    let num = |name: &str| {
        h.get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
    };
    let exhausted = num("x-ratelimit-remaining") == Some(0);
    if !(status == 429 || (status == 403 && (exhausted || h.contains_key("retry-after")))) {
        return None;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let wait = num("retry-after")
        .or_else(|| num("x-ratelimit-reset").map(|reset| reset.saturating_sub(now)))
        .unwrap_or(15 * 60);
    Some(CommitmentError::RateLimited(wait))
}

/// The `rel="next"` URL of a `Link` header (GitHub, GitLab), if there's one.
pub fn next_link(link: Option<&str>) -> Option<String> {
    link?.split(',').find_map(|part| {
        let (url, params) = part.split_once(';')?;
        params
            .split(';')
            .any(|p| p.trim().replace(' ', "") == "rel=\"next\"")
            .then(|| {
                url.trim()
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .to_string()
            })
    })
}

pub(crate) fn names_in(v: &serde_json::Value, key: &str, field: &str) -> Vec<String> {
    v.get(key)
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.as_str()
                        .or_else(|| x.get(field).and_then(serde_json::Value::as_str))
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A single CI check / status.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CiCheck {
    pub name: String,
    /// "success" | "failure" | "pending" | "skipped".
    pub status: String,
    pub url: Option<String>,
    /// One line on why it failed / how far along it is (e.g. a failing test).
    pub summary: Option<String>,
    /// How long it ran (or has been running), in seconds.
    pub duration_secs: Option<u64>,
}

/// A review thread (file comments that can be resolved).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewThread {
    pub id: String,
    pub resolved: bool,
    pub path: Option<String>,
    pub line: Option<u64>,
    pub comments: Vec<ReviewComment>,
}

/// A preview deployment linked to the PR's head commit.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Deployment {
    pub environment: String,
    pub url: String,
}

/// Everything the details panel needs beyond the list entry. Each field is
/// optional: a forge fills in what it can.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PrDetails {
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub changed_files: Option<u64>,
    pub commits: Option<u64>,
    /// Commits on the target branch the PR doesn't have yet (0 = up to date).
    pub behind_by: Option<u64>,
    pub has_conflicts: Option<bool>,
    /// Approvals the target branch requires before merging.
    pub required_approvals: Option<u64>,
    /// Merge methods the repository allows ("merge" | "squash" | "rebase").
    pub merge_methods: Vec<String>,
    /// Whether `threads` is meaningful (the forge reports review threads).
    pub threads_supported: bool,
    pub threads: Vec<ReviewThread>,
    pub deployments: Vec<Deployment>,
    /// Whether it merges by itself once checks pass (None: the forge can't).
    pub auto_merge: Option<bool>,
}

/// A review's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewVerdict {
    Approve,
    RequestChanges,
    Comment,
}

/// Aggregate CI status for a ref/PR.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CiStatus {
    /// "success" | "failure" | "pending" | "none".
    pub state: String,
    pub checks: Vec<CiCheck>,
}

/// One CI run: a GitHub Actions workflow run or a GitLab pipeline.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CiRun {
    /// The forge's id, passed back for its jobs / re-running.
    pub id: String,
    /// The run (or pipeline) number shown on the forge.
    pub number: Option<u64>,
    /// Workflow name ("CI"); GitLab: "Pipeline".
    pub name: String,
    /// The commit's headline (GitHub's display title).
    pub title: String,
    /// "success" | "failure" | "running" | "pending" | "cancelled" | "skipped".
    pub status: String,
    pub branch: Option<String>,
    pub sha: String,
    /// What started it: "push", "pull_request", "schedule", …
    pub event: Option<String>,
    pub actor: Option<String>,
    pub url: Option<String>,
    pub created_at: String,
    /// How long it ran (or has been running), in seconds.
    pub duration_secs: Option<u64>,
}

/// A job in a CI run, with its steps where the forge reports them.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CiJob {
    pub id: String,
    pub name: String,
    /// GitLab's stage ("test"); None on GitHub.
    pub stage: Option<String>,
    /// Same words as [`CiRun::status`].
    pub status: String,
    pub url: Option<String>,
    pub duration_secs: Option<u64>,
    pub steps: Vec<CiStep>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CiStep {
    pub number: u64,
    pub name: String,
    pub status: String,
}

/// A review comment on a PR/MR.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewComment {
    pub id: String,
    pub author: String,
    pub body: String,
    pub path: Option<String>,
    pub line: Option<u64>,
    pub created_at: String,
    /// Written by the forge itself ("changed this line in version 3 of the
    /// diff"), not a person.
    #[serde(default)]
    pub system: bool,
}

/// Merge strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    pub fn from_str(s: &str) -> Self {
        match s {
            "squash" => MergeMethod::Squash,
            "rebase" => MergeMethod::Rebase,
            _ => MergeMethod::Merge,
        }
    }
}

/// One of your open pull requests on a forge, found by its search.
#[derive(Debug, Clone, PartialEq)]
pub struct MyOpenPull {
    /// `owner/repo`, lowercased.
    pub repo: String,
    /// "author" (yours) or "reviewer" (waiting for your review).
    pub role: &'static str,
    pub pr: PullRequest,
}

/// An open pull request as the notifier needs it: its checks' overall state
/// and how many comments others left on it, read along with the list.
#[derive(Debug, Clone, PartialEq)]
pub struct PolledPull {
    pub pr: PullRequest,
    /// "success" | "failure" | "pending" | "none".
    pub ci_state: String,
    /// Comments by anyone but you.
    pub others_comments: usize,
}

/// The provider-agnostic forge interface.
#[async_trait]
pub trait ForgeProvider: Send + Sync {
    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError>;
    /// Your open pull requests and the ones waiting for your review, on every
    /// repository of this forge, from its search (a request or two, not one
    /// per repository). `None` when the forge has no such search.
    async fn my_open_pull_requests(&self) -> Option<Result<Vec<MyOpenPull>, CommitmentError>> {
        None
    }
    /// Every open pull request with its checks and others' comment count, in
    /// one query rather than a list plus calls per pull request (`me` is the
    /// account's login). `None` when the forge can't.
    async fn poll_open_pulls(&self, _me: &str) -> Option<Result<Vec<PolledPull>, CommitmentError>> {
        None
    }
    async fn get_pr_diff(&self, number: u64) -> Result<Vec<FileDiff>, CommitmentError>;
    async fn get_ci_status(&self, git_ref: &str) -> Result<CiStatus, CommitmentError>;
    async fn list_comments(&self, number: u64) -> Result<Vec<ReviewComment>, CommitmentError>;
    async fn post_comment(&self, number: u64, body: &str) -> Result<(), CommitmentError>;
    async fn merge_pr(&self, number: u64, method: MergeMethod) -> Result<(), CommitmentError>;
    /// Each reviewer's latest verdict (none where the forge isn't supported).
    async fn list_reviews(&self, _number: u64) -> Result<Vec<Review>, CommitmentError> {
        Ok(Vec::new())
    }
    /// Pull requests in a state: "open" | "merged" | "closed".
    async fn list_pull_requests_in(
        &self,
        state: &str,
    ) -> Result<Vec<PullRequest>, CommitmentError> {
        if state == "open" {
            self.list_pull_requests().await
        } else {
            Ok(Vec::new())
        }
    }
    /// One page of pull requests in a state, most recently updated first,
    /// matching `query` when it isn't empty; `cursor` is the previous page's
    /// `next`. Forges that can't page or search get one page, searched here.
    async fn list_pull_request_page(
        &self,
        state: &str,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<PullRequestPage, CommitmentError> {
        if cursor.is_some() {
            return Ok(PullRequestPage::default());
        }
        let items = self
            .list_pull_requests_in(state)
            .await?
            .into_iter()
            .filter(|p| pr_matches(p, query))
            .collect();
        Ok(PullRequestPage { items, next: None })
    }
    /// Size, review threads, merge rules and deployments for one PR.
    async fn pr_details(&self, _number: u64) -> Result<PrDetails, CommitmentError> {
        Ok(PrDetails::default())
    }
    /// Mark a review thread resolved (or unresolved).
    async fn resolve_thread(
        &self,
        _number: u64,
        _thread_id: &str,
        _resolved: bool,
    ) -> Result<(), CommitmentError> {
        Err(unsupported("Resolving conversations"))
    }
    /// Reply within a review thread.
    async fn reply_to_thread(
        &self,
        _number: u64,
        _thread_id: &str,
        _body: &str,
    ) -> Result<(), CommitmentError> {
        Err(unsupported("Replying to a conversation"))
    }
    /// Ask people (logins / usernames) to review.
    /// Approve, request changes or just comment, as a review.
    async fn submit_review(
        &self,
        _number: u64,
        _verdict: ReviewVerdict,
        _body: &str,
    ) -> Result<(), CommitmentError> {
        Err(unsupported("Reviewing"))
    }
    /// Close it without merging (`open` false), or reopen it.
    async fn set_open(&self, _number: u64, _open: bool) -> Result<(), CommitmentError> {
        Err(unsupported("Closing and reopening"))
    }
    /// Take it out of draft.
    async fn mark_ready(&self, _number: u64) -> Result<(), CommitmentError> {
        Err(unsupported("Marking ready for review"))
    }
    /// Merge it by itself once its checks pass (`on`), or stop that.
    async fn set_auto_merge(
        &self,
        _number: u64,
        _method: MergeMethod,
        _on: bool,
    ) -> Result<(), CommitmentError> {
        Err(unsupported("Auto-merge"))
    }
    async fn request_review(&self, _number: u64, _who: &[String]) -> Result<(), CommitmentError> {
        Err(unsupported("Requesting a review"))
    }
    /// Re-run the failed checks on the PR's head commit.
    async fn rerun_failed_checks(
        &self,
        _number: u64,
        _head_ref: &str,
    ) -> Result<(), CommitmentError> {
        Err(unsupported("Re-running checks"))
    }
    /// Recent CI runs (newest first), on `branch` when given.
    async fn list_ci_runs(&self, _branch: Option<&str>) -> Result<Vec<CiRun>, CommitmentError> {
        Err(unsupported("Seeing CI runs"))
    }
    /// The jobs (and their steps) of one run.
    async fn list_ci_jobs(&self, _run_id: &str) -> Result<Vec<CiJob>, CommitmentError> {
        Err(unsupported("Seeing CI jobs"))
    }
    /// A job's log, as plain text.
    async fn get_ci_job_log(&self, _job_id: &str) -> Result<String, CommitmentError> {
        Err(unsupported("Reading CI logs"))
    }
    /// Run a CI run again: only its failed jobs, or all of them.
    async fn rerun_ci_run(&self, _run_id: &str, _failed_only: bool) -> Result<(), CommitmentError> {
        Err(unsupported("Re-running CI"))
    }
    async fn create_pr(
        &self,
        title: &str,
        body: &str,
        source: &str,
        target: &str,
        draft: bool,
    ) -> Result<PullRequest, CommitmentError>;
    /// An image from a comment (`url` as the comment has it), signed in where
    /// the forge needs it: images on private repositories aren't public.
    async fn fetch_image(&self, url: &str) -> Result<FetchedImage, CommitmentError> {
        if !url.starts_with("https://") {
            return Err(CommitmentError::Refused(format!(
                "Can't load the image at {url}."
            )));
        }
        download_image(http_client()?.get(url)).await
    }
}

/// An image's bytes and type, as a `data:` URL the page can show.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FetchedImage {
    pub data_url: String,
}

/// Images in comments larger than this aren't shown inline.
const MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;

/// Send an image request and turn the answer into a `data:` URL.
pub(crate) async fn download_image(
    req: reqwest::RequestBuilder,
) -> Result<FetchedImage, CommitmentError> {
    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(CommitmentError::Network(format!(
            "The image couldn't be loaded ({}).",
            resp.status()
        )));
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or(v).trim().to_string())
        .unwrap_or_default();
    // The URL comes from a comment anyone could write: stop reading at the
    // cap rather than load whatever the server sends.
    let bytes = read_capped(resp, MAX_IMAGE_BYTES)
        .await?
        .ok_or_else(|| CommitmentError::Refused("The image is too large to show here.".into()))?;
    let mime = if mime.starts_with("image/") {
        mime
    } else {
        sniff_image(&bytes).to_string()
    };
    Ok(FetchedImage {
        data_url: format!("data:{mime};base64,{}", base64(&bytes)),
    })
}

/// A response's body, or None once it passes `max` bytes (said up front by
/// Content-Length, or found while reading): never more than `max` is held.
pub(crate) async fn read_capped(
    mut resp: reqwest::Response,
    max: usize,
) -> Result<Option<Vec<u8>>, CommitmentError> {
    if resp.content_length().is_some_and(|n| n > max as u64) {
        return Ok(None);
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?
    {
        if out.len() + chunk.len() > max {
            return Ok(None);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(Some(out))
}

/// The most a CI log sends to the app: its end, where a failure is.
pub(crate) const MAX_LOG_BYTES: usize = 2 * 1024 * 1024;

/// The last `max` bytes of a response's body (from a line start, when cut),
/// read in chunks so a huge log is never held whole; and whether it was cut.
pub(crate) async fn read_tail(
    mut resp: reqwest::Response,
    max: usize,
) -> Result<(String, bool), CommitmentError> {
    let mut buf: Vec<u8> = Vec::new();
    let mut cut = false;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?
    {
        buf.extend_from_slice(&chunk);
        // Trim only once well past the cap, so it isn't shifted every chunk.
        if buf.len() > max * 2 {
            buf.drain(..buf.len() - max);
            cut = true;
        }
    }
    if buf.len() > max {
        buf.drain(..buf.len() - max);
        cut = true;
    }
    if cut {
        // Start at a whole line (and a whole character).
        if let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            buf.drain(..=nl);
        }
    }
    Ok((String::from_utf8_lossy(&buf).into_owned(), cut))
}

/// A cut log's first line, saying where the rest is.
pub(crate) fn log_cut_note(forge: &str) -> String {
    format!(
        "… The start of this log is left out (it's over {} MB). Open the job on {forge} for all of it.\n",
        MAX_LOG_BYTES / (1024 * 1024)
    )
}

/// The image type from its first bytes, for servers that say
/// "application/octet-stream".
fn sniff_image(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG") {
        "image/png"
    } else if b.starts_with(b"\xff\xd8") {
        "image/jpeg"
    } else if b.starts_with(b"GIF8") {
        "image/gif"
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else if b.iter().take(512).any(|&c| c == b'<')
        && String::from_utf8_lossy(&b[..b.len().min(512)]).contains("<svg")
    {
        "image/svg+xml"
    } else {
        "application/octet-stream"
    }
}

/// Standard base64, padded.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Strip ANSI colour / cursor codes and carriage-return overwrites from a CI
/// log, and GitLab's section markers, so it reads as plain text.
pub fn clean_log(raw: &str) -> String {
    static ANSI: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let ansi = ANSI.get_or_init(|| {
        regex::Regex::new(
            r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07|section_(start|end):\d+:[^\r\n\x1b]*",
        )
        .expect("valid regex")
    });
    let stripped = ansi.replace_all(raw, "");
    stripped
        .split('\n')
        .map(|line| {
            // A progress bar redraws with \r: keep what was shown last.
            let line = line.strip_suffix('\r').unwrap_or(line);
            line.rsplit('\r').next().unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Owner + repo name parsed from a remote URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSlug {
    pub owner: String,
    pub repo: String,
}

/// Parse the owner/repo (or group/subgroup/repo) from a git remote URL.
/// GitLab supports nested groups, so `owner` may contain slashes.
pub fn parse_slug(url: &str) -> Option<RepoSlug> {
    let url = url.trim();
    // Get the path after the host.
    let path = if let Some((_, rest)) = url.split_once("://") {
        // scheme://[user@]host[:port]/owner/repo
        let after_authority = rest.split_once('/').map(|(_, p)| p)?;
        after_authority.to_string()
    } else if let Some((_, rest)) = url.split_once('@') {
        // scp-like: git@host:owner/repo(.git)
        rest.split_once(':').map(|(_, p)| p)?.to_string()
    } else {
        return None;
    };

    let path = path.trim_start_matches('/').trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    let repo = parts.pop().unwrap().to_string();
    let owner = parts.join("/");
    if owner.is_empty() || repo.is_empty() {
        None
    } else {
        Some(RepoSlug { owner, repo })
    }
}

/// Detect the forge provider from a remote URL's host.
///
/// A part of the host that is exactly a forge's name decides first
/// (`github-mirror.gitlab.example.com` is GitLab), then the first part that
/// contains one (`git.github-enterprise.corp` is GitHub).
pub fn detect_provider(url: &str) -> Provider {
    let host = parse_host(url).unwrap_or_default().to_ascii_lowercase();
    const NAMES: [(&str, Provider); 3] = [
        ("github", Provider::Github),
        ("gitlab", Provider::Gitlab),
        ("bitbucket", Provider::Bitbucket),
    ];
    let labels: Vec<&str> = host.split('.').collect();
    let exact = labels
        .iter()
        .find_map(|l| NAMES.iter().find(|(n, _)| l == n).map(|(_, p)| *p));
    let partial = || {
        labels
            .iter()
            .find_map(|l| NAMES.iter().find(|(n, _)| l.contains(n)).map(|(_, p)| *p))
    };
    exact.or_else(partial).unwrap_or(Provider::Generic)
}

/// [`detect_provider`], falling back to the forge of an account linked for
/// the remote's host: a self-hosted GitLab on `git.corp.com` has no forge
/// name in it.
pub fn detect_provider_with(
    accounts: &[crate::credentials::accounts::Account],
    url: &str,
) -> Provider {
    match detect_provider(url) {
        Provider::Generic => crate::credentials::accounts::resolve(accounts, url, None)
            .map_or(Provider::Generic, |a| a.provider),
        p => p,
    }
}

/// Configuration for building a provider instance.
pub struct ForgeConfig {
    pub provider: Provider,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub token: String,
}

/// Build a boxed provider for a repo, or `None` for generic/unknown remotes.
pub fn build_provider(cfg: ForgeConfig) -> Option<Box<dyn ForgeProvider>> {
    match cfg.provider {
        Provider::Github => Some(Box::new(github::GithubProvider::new(
            &cfg.host, &cfg.owner, &cfg.repo, &cfg.token,
        ))),
        Provider::Gitlab => Some(Box::new(gitlab::GitlabProvider::new(
            &cfg.host, &cfg.owner, &cfg.repo, &cfg.token,
        ))),
        Provider::Bitbucket => Some(Box::new(bitbucket::BitbucketProvider::new(
            &cfg.host, &cfg.owner, &cfg.repo, &cfg.token,
        ))),
        Provider::Generic => None,
    }
}

/// Shared reqwest client builder.
/// Seconds since the epoch for an ISO-8601 time: UTC ("2026-12-01T10:00:00Z")
/// or with an offset ("…10:00:00+02:00", as Bitbucket and self-hosted forges
/// give), fractional seconds allowed. No zone at all is taken as UTC.
pub(crate) fn iso_secs(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Days from civil (Howard Hinnant's algorithm).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se - utc_offset(&s[19..])?)
}

/// The zone after an ISO time's seconds, in seconds east of UTC: `Z`, none,
/// `+02:00`, `-0530` or `+05`, after any fractional seconds.
fn utc_offset(rest: &str) -> Option<i64> {
    let rest = match rest.strip_prefix('.') {
        Some(frac) => frac.trim_start_matches(|c: char| c.is_ascii_digit()),
        None => rest,
    };
    let (sign, zone) = match rest.chars().next() {
        None | Some('Z') | Some('z') => return Some(0),
        Some('+') => (1, &rest[1..]),
        Some('-') => (-1, &rest[1..]),
        Some(_) => return None,
    };
    let digits: String = zone.chars().filter(|c| *c != ':').collect();
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (h, m) = match digits.len() {
        2 => (digits.parse::<i64>().ok()?, 0),
        4 => (
            digits[..2].parse::<i64>().ok()?,
            digits[2..].parse::<i64>().ok()?,
        ),
        _ => return None,
    };
    Some(sign * (h * 3600 + m * 60))
}

/// Seconds between two ISO times, or from `start` until now when `end` is None.
pub(crate) fn duration_between(start: Option<&str>, end: Option<&str>) -> Option<u64> {
    let a = iso_secs(start?)?;
    let b = match end {
        Some(e) => iso_secs(e)?,
        None => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs() as i64,
    };
    u64::try_from(b - a).ok()
}

/// A plain-words refusal for something this forge can't do from here.
pub(crate) fn unsupported(what: &str) -> CommitmentError {
    CommitmentError::Refused(format!("{what} isn't available for this forge yet."))
}

/// The shared HTTP client: one connection pool for every forge request, so
/// they reuse connections instead of a fresh TLS handshake each. (A
/// `reqwest::Client` is a cheap handle to the pool.)
pub(crate) fn http_client() -> Result<reqwest::Client, CommitmentError> {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c.clone());
    }
    // A server that stops answering mustn't hold up everything behind it
    // (the notifier polls repo after repo): give up on a dead connection.
    let client = reqwest::Client::builder()
        .user_agent("commitment")
        .connect_timeout(std::time::Duration::from_secs(10))
        .read_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    Ok(CLIENT.get_or_init(|| client).clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn clean_log_strips_colours_and_overwrites() {
        let raw = "\x1b[36;1mRun tests\x1b[0m\r\nsection_start:1700000000:step_script\r\x1b[0KStep\n10%\r50%\r100%\nok";
        assert_eq!(clean_log(raw), "Run tests\nStep\n100%\nok");
    }

    #[test]
    fn iso_secs_parses_utc_times() {
        assert_eq!(super::iso_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(super::iso_secs("2026-12-01T10:00:00Z"), Some(1_796_119_200));
        assert_eq!(super::iso_secs("nope"), None);
    }

    use super::*;

    /// One response, `body`, from a server on localhost (Content-Length
    /// sent or not).
    async fn serve_once(body: Vec<u8>, length: bool) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let head = if length {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
            } else {
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string()
            };
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        });
        url
    }

    #[tokio::test]
    async fn read_capped_stops_at_the_cap_with_or_without_a_length() {
        let client = reqwest::Client::new();
        for length in [true, false] {
            let url = serve_once(vec![b'x'; 5000], length).await;
            let resp = client.get(url).send().await.unwrap();
            assert_eq!(read_capped(resp, 4096).await.unwrap(), None, "{length}");
            let url = serve_once(vec![b'x'; 100], length).await;
            let resp = client.get(url).send().await.unwrap();
            assert_eq!(read_capped(resp, 4096).await.unwrap().unwrap().len(), 100);
        }
    }

    #[tokio::test]
    async fn read_tail_keeps_the_end_of_a_long_log_from_a_line_start() {
        let client = reqwest::Client::new();
        let log: String = (0..2000).map(|i| format!("line {i}\n")).collect();
        let url = serve_once(log.clone().into_bytes(), false).await;
        let resp = client.get(url).send().await.unwrap();
        let (tail, cut) = read_tail(resp, 1000).await.unwrap();
        assert!(cut);
        assert!(tail.len() <= 1000);
        assert!(tail.starts_with("line "), "{}", &tail[..20]);
        assert!(tail.ends_with("line 1999\n"));
        let url = serve_once(b"short\n".to_vec(), true).await;
        let resp = client.get(url).send().await.unwrap();
        assert_eq!(
            read_tail(resp, 1000).await.unwrap(),
            ("short\n".into(), false)
        );
    }

    #[test]
    fn parse_slug_https() {
        let s = parse_slug("https://github.com/octocat/Hello-World.git").unwrap();
        assert_eq!(s.owner, "octocat");
        assert_eq!(s.repo, "Hello-World");
    }

    #[test]
    fn parse_slug_scp() {
        let s = parse_slug("git@github.com:octocat/Hello-World.git").unwrap();
        assert_eq!(s.owner, "octocat");
        assert_eq!(s.repo, "Hello-World");
    }

    #[test]
    fn parse_slug_gitlab_nested_group() {
        let s = parse_slug("https://gitlab.com/group/subgroup/project.git").unwrap();
        assert_eq!(s.owner, "group/subgroup");
        assert_eq!(s.repo, "project");
    }

    #[test]
    fn parse_slug_without_git_suffix() {
        let s = parse_slug("https://github.com/a/b").unwrap();
        assert_eq!(s.repo, "b");
    }

    #[test]
    fn parse_slug_rejects_incomplete() {
        assert!(parse_slug("https://github.com/onlyowner").is_none());
        assert!(parse_slug("not a url").is_none());
    }

    #[test]
    fn a_linked_account_names_the_forge_of_a_custom_domain() {
        use crate::credentials::accounts::{Account, AuthType};
        let acct = Account {
            id: "a".into(),
            provider: Provider::Gitlab,
            host: "git.corp.com:8443".into(),
            username: "me".into(),
            display_name: None,
            email: None,
            auth_type: AuthType::Pat,
            created_at: 1,
            label: None,
        };
        let url = "git@git.corp.com:team/app.git";
        assert_eq!(detect_provider(url), Provider::Generic);
        assert_eq!(detect_provider_with(&[acct.clone()], url), Provider::Gitlab);
        assert_eq!(detect_provider_with(&[], url), Provider::Generic);
        // A name in the host still wins.
        assert_eq!(
            detect_provider_with(&[acct], "https://github.com/a/b"),
            Provider::Github
        );
    }

    #[test]
    fn detect_providers() {
        assert_eq!(detect_provider("https://github.com/a/b"), Provider::Github);
        assert_eq!(detect_provider("git@gitlab.com:a/b.git"), Provider::Gitlab);
        assert_eq!(
            detect_provider("https://gitlab.corp.io/a/b"),
            Provider::Gitlab
        );
        assert_eq!(
            detect_provider("https://bitbucket.org/a/b"),
            Provider::Bitbucket
        );
        assert_eq!(
            detect_provider("https://git.example.com/a/b"),
            Provider::Generic
        );
    }

    #[test]
    fn generic_remote_has_no_provider() {
        let cfg = ForgeConfig {
            provider: Provider::Generic,
            host: "git.example.com".into(),
            owner: "a".into(),
            repo: "b".into(),
            token: "t".into(),
        };
        assert!(build_provider(cfg).is_none());
    }

    #[test]
    fn base64_pads_like_everyone_else() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn images_are_recognised_by_their_first_bytes() {
        assert_eq!(sniff_image(b"\x89PNG\r\n"), "image/png");
        assert_eq!(sniff_image(b"<?xml?><svg xmlns=''></svg>"), "image/svg+xml");
        assert_eq!(sniff_image(b"hello"), "application/octet-stream");
    }

    #[test]
    fn merge_method_parsing() {
        assert_eq!(MergeMethod::from_str("squash"), MergeMethod::Squash);
        assert_eq!(MergeMethod::from_str("rebase"), MergeMethod::Rebase);
        assert_eq!(MergeMethod::from_str("anything"), MergeMethod::Merge);
        assert_eq!(MergeMethod::from_str("Squash"), MergeMethod::Merge);
    }

    #[test]
    fn parse_slug_ssh_scheme_with_port() {
        let s = parse_slug("ssh://git@gitlab.corp.io:2222/group/sub/proj.git").unwrap();
        assert_eq!(s.owner, "group/sub");
        assert_eq!(s.repo, "proj");
    }

    #[test]
    fn parse_slug_https_with_credentials_trailing_slash_and_spaces() {
        let s = parse_slug("  https://me:tok@github.com/acme/site/  ").unwrap();
        assert_eq!(
            s,
            RepoSlug {
                owner: "acme".into(),
                repo: "site".into()
            }
        );
        // Doubled slashes collapse.
        let s = parse_slug("https://github.com//acme//site.git").unwrap();
        assert_eq!((s.owner.as_str(), s.repo.as_str()), ("acme", "site"));
    }

    #[test]
    fn parse_slug_scp_with_a_leading_slash_and_nested_group() {
        let s = parse_slug("git@gitlab.com:/a/b/c.git").unwrap();
        assert_eq!(s.owner, "a/b");
        assert_eq!(s.repo, "c");
    }

    #[test]
    fn parse_slug_rejects_urls_without_a_path() {
        assert!(parse_slug("https://github.com").is_none());
        assert!(parse_slug("https://github.com/").is_none());
        assert!(parse_slug("git@github.com").is_none());
        assert!(parse_slug("git@github.com:repo.git").is_none());
        assert!(parse_slug("/local/path/repo").is_none());
        assert!(parse_slug("").is_none());
        // A bare ".git" leaves no repo name.
        assert!(parse_slug("https://github.com/acme/.git").is_none());
    }

    #[test]
    fn detect_providers_for_enterprise_and_odd_remotes() {
        assert_eq!(
            detect_provider("git@github.corp.com:a/b.git"),
            Provider::Github
        );
        assert_eq!(
            detect_provider("ssh://git@ghe-mycompany-github.net:22/a/b"),
            Provider::Github
        );
        assert_eq!(
            detect_provider("https://user@GitLab.Example.com/a/b"),
            Provider::Gitlab
        );
        assert_eq!(
            detect_provider("ssh://git@bitbucket.corp.com:7999/proj/r.git"),
            Provider::Bitbucket
        );
        assert_eq!(detect_provider(""), Provider::Generic);
        assert_eq!(detect_provider("/srv/git/r.git"), Provider::Generic);
    }

    #[test]
    fn known_providers_build_a_client() {
        for provider in [Provider::Github, Provider::Gitlab, Provider::Bitbucket] {
            let cfg = ForgeConfig {
                provider,
                host: "example.com".into(),
                owner: "a".into(),
                repo: "b".into(),
                token: "t".into(),
            };
            assert!(build_provider(cfg).is_some(), "{provider:?}");
        }
    }

    #[test]
    fn iso_secs_handles_fractions_leap_days_and_garbage() {
        // Fractional seconds and the zone suffix are ignored.
        assert_eq!(
            iso_secs("2026-12-01T10:00:00.123Z"),
            iso_secs("2026-12-01T10:00:00Z")
        );
        // 29 Feb 2024 is the day before 1 Mar.
        assert_eq!(
            iso_secs("2024-03-01T00:00:00Z").unwrap() - iso_secs("2024-02-29T00:00:00Z").unwrap(),
            86_400
        );
        assert_eq!(iso_secs("2000-01-01T00:00:00Z"), Some(946_684_800));
        assert_eq!(iso_secs("1969-12-31T23:59:59Z"), Some(-1));
        assert_eq!(iso_secs("2026-12-01T10:00"), None);
        assert_eq!(iso_secs("2026-xx-01T10:00:00Z"), None);
        assert_eq!(iso_secs(""), None);
    }

    #[test]
    fn duration_between_two_times_or_until_now() {
        assert_eq!(
            duration_between(Some("2026-12-01T10:00:00Z"), Some("2026-12-01T10:03:20Z")),
            Some(200)
        );
        // Ending before it started: no duration.
        assert_eq!(
            duration_between(Some("2026-12-01T10:03:20Z"), Some("2026-12-01T10:00:00Z")),
            None
        );
        assert_eq!(duration_between(None, Some("2026-12-01T10:00:00Z")), None);
        assert_eq!(duration_between(Some("bad"), None), None);
        assert_eq!(
            duration_between(Some("2026-12-01T10:00:00Z"), Some("bad")),
            None
        );
        // Still running: measured until now, so at least since 2020.
        let running = duration_between(Some("2020-01-01T00:00:00Z"), None).unwrap();
        assert!(running > 6 * 365 * 86_400);
    }

    #[test]
    fn names_in_reads_strings_or_object_fields() {
        let v = serde_json::json!({
            "labels": [ { "name": "bug" }, "plain", { "title": "skipped" }, 3 ],
            "other": "not a list"
        });
        assert_eq!(names_in(&v, "labels", "name"), vec!["bug", "plain"]);
        assert!(names_in(&v, "other", "name").is_empty());
        assert!(names_in(&v, "missing", "name").is_empty());
    }

    #[test]
    fn more_image_types_are_recognised() {
        assert_eq!(sniff_image(b"\xff\xd8\xff\xe0"), "image/jpeg");
        assert_eq!(sniff_image(b"GIF89a"), "image/gif");
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        // RIFF but not WebP (a WAV file).
        assert_eq!(
            sniff_image(b"RIFF\0\0\0\0WAVEfmt "),
            "application/octet-stream"
        );
        // A '<' without an svg element.
        assert_eq!(sniff_image(b"<html></html>"), "application/octet-stream");
        assert_eq!(sniff_image(b""), "application/octet-stream");
    }

    #[test]
    fn base64_covers_every_alphabet_position() {
        let all: Vec<u8> = (0..=255).collect();
        let enc = base64(&all);
        assert_eq!(enc.len(), 344);
        assert!(enc.starts_with("AAECAwQFBgcICQoL"));
        assert!(enc.ends_with("+/w=="));
    }

    #[test]
    fn clean_log_strips_osc_sequences_and_cr_lf() {
        let raw = "\x1b]0;title\x07line one\r\nsection_end:1700000001:step_script\r\x1b[0Kdone\r\n";
        assert_eq!(clean_log(raw), "line one\ndone\n");
        assert_eq!(clean_log("plain\ntext"), "plain\ntext");
    }

    #[test]
    fn unsupported_is_a_plain_words_refusal() {
        let e = unsupported("Doing a thing");
        assert!(matches!(e, CommitmentError::Refused(_)));
        assert!(e.to_string().contains("Doing a thing isn't available"));
    }

    fn response(status: u16, headers: &[(&str, &str)]) -> reqwest::Response {
        let mut b = http::Response::builder().status(status);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        reqwest::Response::from(b.body("").unwrap())
    }

    #[test]
    fn rate_limits_are_recognised_with_their_wait() {
        let wait = |r: &reqwest::Response| match rate_limit(r) {
            Some(CommitmentError::RateLimited(s)) => Some(s),
            _ => None,
        };
        assert_eq!(wait(&response(429, &[("retry-after", "90")])), Some(90));
        let reset = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 600)
            .to_string();
        let gh = response(
            403,
            &[
                ("x-ratelimit-remaining", "0"),
                ("x-ratelimit-reset", &reset),
            ],
        );
        assert!(matches!(wait(&gh), Some(s) if (598..=600).contains(&s)));
        // A plain 403 (no access) isn't a rate limit.
        assert_eq!(
            wait(&response(403, &[("x-ratelimit-remaining", "4999")])),
            None
        );
        assert_eq!(wait(&response(200, &[])), None);
    }

    #[test]
    fn refs_are_escaped_for_urls() {
        assert_eq!(encode_segment("feature/x"), "feature/x");
        assert_eq!(encode_segment("fix#12?a%b c"), "fix%2312%3Fa%25b%20c");
        assert_eq!(encode_query("a/b&c"), "a%2Fb%26c");
        assert_eq!(encode_segment("é"), "%C3%A9");
        assert!(is_sha(&"a1".repeat(20)));
        assert!(!is_sha("main"));
        assert!(!is_sha(&"g1".repeat(20)));
    }

    #[test]
    fn next_link_reads_rel_next() {
        let h = r#"<https://api.github.com/r?page=2>; rel="next", <https://api.github.com/r?page=9>; rel="last""#;
        assert_eq!(
            next_link(Some(h)).as_deref(),
            Some("https://api.github.com/r?page=2")
        );
        let last = r#"<https://x/r?page=1>; rel="first", <https://x/r?page=8>; rel="prev""#;
        assert_eq!(next_link(Some(last)), None);
        assert_eq!(next_link(None), None);
    }

    #[test]
    fn http_client_is_shared() {
        assert!(http_client().is_ok());
        assert!(http_client().is_ok());
    }

    /// A forge that implements only the required methods, to exercise the
    /// trait's defaults. None of its methods make a request.
    struct Minimal;

    #[async_trait]
    impl ForgeProvider for Minimal {
        async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
            Ok(vec![PullRequest {
                number: 1,
                title: "t".into(),
                state: "open".into(),
                author: String::new(),
                source_branch: String::new(),
                target_branch: String::new(),
                web_url: String::new(),
                draft: false,
                body: String::new(),
                created_at: String::new(),
                updated_at: String::new(),
                labels: vec![],
                requested_reviewers: vec![],
                comment_count: None,
                has_conflicts: None,
                from_fork: None,
                head_sha: None,
            }])
        }
        async fn get_pr_diff(&self, _: u64) -> Result<Vec<FileDiff>, CommitmentError> {
            Ok(vec![])
        }
        async fn get_ci_status(&self, _: &str) -> Result<CiStatus, CommitmentError> {
            Ok(CiStatus {
                state: "none".into(),
                checks: vec![],
            })
        }
        async fn list_comments(&self, _: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
            Ok(vec![])
        }
        async fn post_comment(&self, _: u64, _: &str) -> Result<(), CommitmentError> {
            Ok(())
        }
        async fn merge_pr(&self, _: u64, _: MergeMethod) -> Result<(), CommitmentError> {
            Ok(())
        }
        async fn create_pr(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
            _: bool,
        ) -> Result<PullRequest, CommitmentError> {
            Err(unsupported("Creating"))
        }
    }

    #[tokio::test]
    async fn trait_defaults_list_open_prs_and_refuse_the_rest() {
        let f = Minimal;
        assert_eq!(f.list_pull_requests_in("open").await.unwrap().len(), 1);
        assert!(f.list_pull_requests_in("merged").await.unwrap().is_empty());
        assert!(f.list_pull_requests_in("closed").await.unwrap().is_empty());
        assert!(f.list_reviews(1).await.unwrap().is_empty());
        assert_eq!(f.pr_details(1).await.unwrap(), PrDetails::default());

        let refusals = [
            f.resolve_thread(1, "t", true).await.unwrap_err(),
            f.reply_to_thread(1, "t", "b").await.unwrap_err(),
            f.request_review(1, &["x".into()]).await.unwrap_err(),
            f.rerun_failed_checks(1, "main").await.unwrap_err(),
            f.list_ci_runs(None).await.unwrap_err(),
            f.list_ci_jobs("1").await.unwrap_err(),
            f.get_ci_job_log("1").await.unwrap_err(),
            f.rerun_ci_run("1", true).await.unwrap_err(),
        ];
        for e in refusals {
            assert!(matches!(e, CommitmentError::Refused(_)), "{e}");
        }
    }

    #[tokio::test]
    async fn default_page_is_one_page_searched_here() {
        let page = Minimal
            .list_pull_request_page("open", "", None)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.next, None);
        let none = Minimal
            .list_pull_request_page("open", "zzz", None)
            .await
            .unwrap();
        assert!(none.items.is_empty());
        let after = Minimal
            .list_pull_request_page("open", "", Some("2"))
            .await
            .unwrap();
        assert!(after.items.is_empty());
    }

    #[test]
    fn a_full_page_has_a_next_one() {
        assert_eq!(next_page_number(PR_PAGE_SIZE, 1).as_deref(), Some("2"));
        assert_eq!(next_page_number(PR_PAGE_SIZE - 1, 1), None);
    }

    #[test]
    fn a_search_matches_title_number_author_or_branch() {
        let pr = PullRequest {
            number: 42,
            title: "Fix the Login page".into(),
            state: "merged".into(),
            author: "octocat".into(),
            source_branch: "fix/login".into(),
            target_branch: "main".into(),
            web_url: String::new(),
            draft: false,
            body: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            labels: vec![],
            requested_reviewers: vec![],
            comment_count: None,
            has_conflicts: None,
            from_fork: None,
            head_sha: None,
        };
        for q in ["", "login", "LOGIN", "#42", "42", "octo", "fix/"] {
            assert!(pr_matches(&pr, q), "{q}");
        }
        assert!(!pr_matches(&pr, "4"));
        assert!(!pr_matches(&pr, "signup"));
    }

    #[tokio::test]
    async fn fetch_image_refuses_non_https_urls_without_a_request() {
        for url in [
            "http://example.com/a.png",
            "file:///etc/passwd",
            "data:image/png;base64,AA",
        ] {
            let e = Minimal.fetch_image(url).await.unwrap_err();
            assert!(matches!(e, CommitmentError::Refused(_)), "{url}");
            assert!(e.to_string().contains(url));
        }
    }

    #[test]
    fn iso_times_with_an_offset_are_read_as_utc() {
        let utc = iso_secs("2026-12-01T10:00:00Z").unwrap();
        assert_eq!(iso_secs("2026-12-01T12:00:00+02:00"), Some(utc));
        assert_eq!(iso_secs("2026-12-01T04:30:00-0530"), Some(utc));
        assert_eq!(iso_secs("2026-12-01T11:00:00.123456+01"), Some(utc));
        assert_eq!(iso_secs("2026-12-01T10:00:00+00:00"), Some(utc));
        assert_eq!(iso_secs("2026-12-01T10:00:00"), Some(utc));
        assert_eq!(iso_secs("2026-12-01T10:00:00+2"), None);
        assert_eq!(iso_secs("2026-12-01T10:00:00 junk"), None);
        assert_eq!(
            duration_between(
                Some("2026-12-01T10:00:00+01:00"),
                Some("2026-12-01T10:00:00Z")
            ),
            Some(3600)
        );
    }

    #[test]
    fn a_host_part_named_after_a_forge_beats_one_that_only_contains_a_name() {
        assert_eq!(
            detect_provider("https://github-mirror.gitlab.example.com/a/b.git"),
            Provider::Gitlab
        );
        assert_eq!(
            detect_provider("git@bitbucket.github-ish.io:a/b.git"),
            Provider::Bitbucket
        );
        assert_eq!(
            detect_provider("https://git.github-enterprise.corp/a/b"),
            Provider::Github
        );
        assert_eq!(
            detect_provider("https://mygitlabhost.corp/a/b"),
            Provider::Gitlab
        );
        assert_eq!(detect_provider("https://GitHub.com/a/b"), Provider::Github);
        assert_eq!(
            detect_provider("https://git.example.com/a/b"),
            Provider::Generic
        );
    }
}
