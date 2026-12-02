//! GitHub (and GitHub Enterprise) forge provider — REST v3 API.

use async_trait::async_trait;
use serde_json::Value;

use super::diff::parse_unified_diff;
use super::{
    http_client, CiCheck, CiStatus, ForgeProvider, MergeMethod, PullRequest, ReviewComment,
};
use crate::error::CommitmentError;
use crate::git::dto::FileDiff;

pub struct GithubProvider {
    api_base: String,
    owner: String,
    repo: String,
    token: String,
}

/// The REST API base URL for a GitHub host.
pub fn api_base(host: &str) -> String {
    if host == "github.com" || host.is_empty() {
        "https://api.github.com".to_string()
    } else {
        // GitHub Enterprise Server.
        format!("https://{host}/api/v3")
    }
}

impl GithubProvider {
    pub fn new(host: &str, owner: &str, repo: &str, token: &str) -> Self {
        Self {
            api_base: api_base(host),
            owner: owner.to_string(),
            repo: repo.to_string(),
            token: token.to_string(),
        }
    }

    fn repo_url(&self, suffix: &str) -> String {
        format!(
            "{}/repos/{}/{}{suffix}",
            self.api_base, self.owner, self.repo
        )
    }

    fn auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
    }
}

/// Map a GitHub PR JSON object to our DTO.
pub fn parse_pull(v: &Value) -> PullRequest {
    let draft = v.get("draft").and_then(Value::as_bool).unwrap_or(false);
    let merged = v.get("merged_at").map(|m| !m.is_null()).unwrap_or(false);
    let raw_state = v.get("state").and_then(Value::as_str).unwrap_or("open");
    let state = if merged {
        "merged"
    } else if draft {
        "draft"
    } else {
        raw_state
    };
    PullRequest {
        number: v.get("number").and_then(Value::as_u64).unwrap_or(0),
        title: v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        state: state.to_string(),
        author: v
            .get("user")
            .and_then(|u| u.get("login"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        source_branch: v
            .get("head")
            .and_then(|h| h.get("ref"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        target_branch: v
            .get("base")
            .and_then(|b| b.get("ref"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        web_url: v
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        draft,
        body: v
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        created_at: v
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        updated_at: v
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        labels: super::names_in(v, "labels", "name"),
        requested_reviewers: super::names_in(v, "requested_reviewers", "login"),
        comment_count: v.get("comments").and_then(Value::as_u64),
        has_conflicts: v
            .get("mergeable_state")
            .and_then(Value::as_str)
            .map(|s| s == "dirty"),
    }
}

/// Each reviewer's latest verdict from /pulls/{n}/reviews (a later approval or
/// change request replaces an earlier one; a plain comment doesn't).
pub fn parse_reviews(v: &Value) -> Vec<super::Review> {
    let mut out: Vec<super::Review> = Vec::new();
    for r in v.as_array().into_iter().flatten() {
        let author = r
            .get("user")
            .and_then(|u| u.get("login"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let state = match r.get("state").and_then(Value::as_str).unwrap_or_default() {
            "APPROVED" => "approved",
            "CHANGES_REQUESTED" => "changes_requested",
            "COMMENTED" => "commented",
            _ => continue,
        };
        let review = super::Review {
            author: author.clone(),
            state: state.to_string(),
            body: r
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            submitted_at: r
                .get("submitted_at")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        };
        match out.iter_mut().find(|x| x.author == author) {
            Some(prev) if state != "commented" || prev.state == "commented" => *prev = review,
            Some(_) => {}
            None => out.push(review),
        }
    }
    out
}

/// Map a GitHub combined-status + check-runs response to a `CiStatus`.
pub fn parse_ci(combined: &Value, check_runs: &Value) -> CiStatus {
    let mut checks = Vec::new();

    // Legacy commit statuses.
    if let Some(statuses) = combined.get("statuses").and_then(Value::as_array) {
        for s in statuses {
            checks.push(CiCheck {
                name: s
                    .get("context")
                    .and_then(Value::as_str)
                    .unwrap_or("status")
                    .to_string(),
                status: normalise_state(
                    s.get("state").and_then(Value::as_str).unwrap_or("pending"),
                ),
                url: s
                    .get("target_url")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }

    // Check runs (GitHub Actions etc.).
    if let Some(runs) = check_runs.get("check_runs").and_then(Value::as_array) {
        for r in runs {
            let conclusion = r.get("conclusion").and_then(Value::as_str);
            let status = match conclusion {
                Some(c) => normalise_state(c),
                None => "pending".to_string(),
            };
            checks.push(CiCheck {
                name: r
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("check")
                    .to_string(),
                status,
                url: r
                    .get("html_url")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }

    let state = aggregate(&checks);
    CiStatus { state, checks }
}

fn normalise_state(s: &str) -> String {
    match s {
        "success" | "completed" => "success",
        "failure" | "error" | "timed_out" | "cancelled" | "action_required" => "failure",
        "neutral" | "skipped" | "stale" => "skipped",
        _ => "pending",
    }
    .to_string()
}

/// Aggregate individual checks into an overall state.
pub fn aggregate(checks: &[CiCheck]) -> String {
    if checks.is_empty() {
        return "none".to_string();
    }
    if checks.iter().any(|c| c.status == "failure") {
        "failure".to_string()
    } else if checks.iter().any(|c| c.status == "pending") {
        "pending".to_string()
    } else {
        "success".to_string()
    }
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value, CommitmentError> {
    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CommitmentError::Network(format!(
            "GitHub API {status}: {text}"
        )));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

#[async_trait]
impl ForgeProvider for GithubProvider {
    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url("/pulls?state=open&per_page=50");
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.as_array()
            .map(|arr| arr.iter().map(parse_pull).collect())
            .unwrap_or_default())
    }

    async fn get_pr_diff(&self, number: u64) -> Result<Vec<FileDiff>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}"));
        let resp = client
            .get(url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github.diff")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|e| CommitmentError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CommitmentError::Network(format!(
                "GitHub API {status}: {text}"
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
        let combined =
            get_json(self.auth(client.get(self.repo_url(&format!("/commits/{git_ref}/status")))))
                .await?;
        let check_runs = get_json(
            self.auth(client.get(self.repo_url(&format!("/commits/{git_ref}/check-runs")))),
        )
        .await
        .unwrap_or(Value::Null);
        Ok(parse_ci(&combined, &check_runs))
    }

    async fn list_reviews(&self, number: u64) -> Result<Vec<super::Review>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}/reviews?per_page=100"));
        Ok(parse_reviews(&get_json(self.auth(client.get(url))).await?))
    }

    async fn list_comments(&self, number: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/issues/{number}/comments"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.as_array()
            .map(|arr| {
                arr.iter()
                    .map(|c| ReviewComment {
                        id: c
                            .get("id")
                            .and_then(Value::as_u64)
                            .map(|n| n.to_string())
                            .unwrap_or_default(),
                        author: c
                            .get("user")
                            .and_then(|u| u.get("login"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        body: c
                            .get("body")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        path: c.get("path").and_then(Value::as_str).map(str::to_string),
                        line: c.get("line").and_then(Value::as_u64),
                        created_at: c
                            .get("created_at")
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
        let url = self.repo_url(&format!("/issues/{number}/comments"));
        let req = self
            .auth(client.post(url))
            .json(&serde_json::json!({ "body": body }));
        get_json(req).await.map(|_| ())
    }

    async fn merge_pr(&self, number: u64, method: MergeMethod) -> Result<(), CommitmentError> {
        let method_str = match method {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}/merge"));
        let req = self
            .auth(client.put(url))
            .json(&serde_json::json!({ "merge_method": method_str }));
        get_json(req).await.map(|_| ())
    }

    async fn create_pr(
        &self,
        title: &str,
        body: &str,
        source: &str,
        target: &str,
    ) -> Result<PullRequest, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url("/pulls");
        let req = self.auth(client.post(url)).json(&serde_json::json!({
            "title": title,
            "body": body,
            "head": source,
            "base": target,
        }));
        let v = get_json(req).await?;
        Ok(parse_pull(&v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_base_github_com() {
        assert_eq!(api_base("github.com"), "https://api.github.com");
        assert_eq!(api_base(""), "https://api.github.com");
    }

    #[test]
    fn api_base_enterprise() {
        assert_eq!(api_base("ghe.corp.com"), "https://ghe.corp.com/api/v3");
    }

    #[test]
    fn repo_url_composes() {
        let p = GithubProvider::new("github.com", "octocat", "Hello-World", "t");
        assert_eq!(
            p.repo_url("/pulls"),
            "https://api.github.com/repos/octocat/Hello-World/pulls"
        );
    }

    #[test]
    fn parse_pull_reads_labels_and_requested_reviewers() {
        let v = serde_json::json!({
            "number": 7, "state": "open", "labels": [{"name": "bug"}],
            "requested_reviewers": [{"login": "tom"}], "comments": 3
        });
        let pr = parse_pull(&v);
        assert_eq!(pr.labels, vec!["bug"]);
        assert_eq!(pr.requested_reviewers, vec!["tom"]);
        assert_eq!(pr.comment_count, Some(3));
    }

    #[test]
    fn parse_reviews_keeps_each_reviewers_latest_verdict() {
        let v = serde_json::json!([
            {"user": {"login": "tom"}, "state": "CHANGES_REQUESTED", "body": "fix", "submitted_at": "1"},
            {"user": {"login": "tom"}, "state": "COMMENTED", "body": "also", "submitted_at": "2"},
            {"user": {"login": "mei"}, "state": "APPROVED", "body": "", "submitted_at": "3"}
        ]);
        let r = parse_reviews(&v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].state, "changes_requested");
        assert_eq!(r[1].state, "approved");
    }

    #[test]
    fn parse_pull_open() {
        let v = serde_json::json!({
            "number": 42,
            "title": "Add feature",
            "state": "open",
            "draft": false,
            "merged_at": null,
            "user": { "login": "alice" },
            "head": { "ref": "feature" },
            "base": { "ref": "main" },
            "html_url": "https://github.com/o/r/pull/42",
            "body": "Does things",
            "created_at": "2024-01-01T00:00:00Z",
            "updated_at": "2024-01-02T00:00:00Z"
        });
        let pr = parse_pull(&v);
        assert_eq!(pr.number, 42);
        assert_eq!(pr.state, "open");
        assert_eq!(pr.author, "alice");
        assert_eq!(pr.source_branch, "feature");
        assert_eq!(pr.target_branch, "main");
    }

    #[test]
    fn parse_pull_merged_and_draft() {
        let merged = serde_json::json!({ "number": 1, "state": "closed", "merged_at": "2024-01-01T00:00:00Z" });
        assert_eq!(parse_pull(&merged).state, "merged");
        let draft = serde_json::json!({ "number": 2, "state": "open", "draft": true });
        assert_eq!(parse_pull(&draft).state, "draft");
        assert!(parse_pull(&draft).draft);
    }

    #[test]
    fn parse_ci_aggregates() {
        let combined = serde_json::json!({
            "statuses": [
                { "context": "lint", "state": "success", "target_url": "http://x" }
            ]
        });
        let runs = serde_json::json!({
            "check_runs": [
                { "name": "build", "conclusion": "failure", "html_url": "http://y" },
                { "name": "test", "conclusion": null }
            ]
        });
        let ci = parse_ci(&combined, &runs);
        assert_eq!(ci.checks.len(), 3);
        // A failure dominates.
        assert_eq!(ci.state, "failure");
    }

    #[test]
    fn aggregate_states() {
        assert_eq!(aggregate(&[]), "none");
        let ok = vec![CiCheck {
            name: "a".into(),
            status: "success".into(),
            url: None,
        }];
        assert_eq!(aggregate(&ok), "success");
        let pending = vec![CiCheck {
            name: "a".into(),
            status: "pending".into(),
            url: None,
        }];
        assert_eq!(aggregate(&pending), "pending");
    }

    #[test]
    fn normalise_maps_conclusions() {
        assert_eq!(normalise_state("success"), "success");
        assert_eq!(normalise_state("timed_out"), "failure");
        assert_eq!(normalise_state("skipped"), "skipped");
        assert_eq!(normalise_state("queued"), "pending");
    }
}
