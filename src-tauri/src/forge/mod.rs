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
use serde::Serialize;

use crate::credentials::accounts::{parse_host, Provider};
use crate::error::CommitmentError;
use crate::git::dto::FileDiff;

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

/// The provider-agnostic forge interface.
#[async_trait]
pub trait ForgeProvider: Send + Sync {
    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError>;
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
    ) -> Result<PullRequest, CommitmentError>;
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
pub fn detect_provider(url: &str) -> Provider {
    let host = parse_host(url).unwrap_or_default();
    if host == "github.com" || host.starts_with("github.") || host.contains("github") {
        Provider::Github
    } else if host == "gitlab.com" || host.starts_with("gitlab.") || host.contains("gitlab") {
        Provider::Gitlab
    } else if host == "bitbucket.org" || host.contains("bitbucket") {
        Provider::Bitbucket
    } else {
        Provider::Generic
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
/// Seconds since the epoch for an ISO-8601 UTC time ("2026-12-01T10:00:00Z").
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
    Some(days * 86_400 + h * 3600 + mi * 60 + se)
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
    let client = reqwest::Client::builder()
        .user_agent("commitment")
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
    fn merge_method_parsing() {
        assert_eq!(MergeMethod::from_str("squash"), MergeMethod::Squash);
        assert_eq!(MergeMethod::from_str("rebase"), MergeMethod::Rebase);
        assert_eq!(MergeMethod::from_str("anything"), MergeMethod::Merge);
    }
}
