//! GitLab (and self-managed GitLab) forge provider — REST v4 API.

use async_trait::async_trait;
use serde_json::Value;

use super::diff::file_diff_from_parts;
use super::{
    http_client, CiCheck, CiStatus, ForgeProvider, MergeMethod, PullRequest, ReviewComment,
};
use crate::error::CommitmentError;
use crate::git::dto::{FileDiff, FileStatus};

pub struct GitlabProvider {
    api_base: String,
    /// URL-encoded "owner/repo" project path.
    project: String,
    token: String,
}

/// REST API base for a GitLab host.
pub fn api_base(host: &str) -> String {
    let host = if host.is_empty() { "gitlab.com" } else { host };
    format!("https://{host}/api/v4")
}

/// GitLab identifies projects by URL-encoded full path (`group%2Fsub%2Frepo`).
pub fn project_path(owner: &str, repo: &str) -> String {
    let full = format!("{owner}/{repo}");
    full.replace('/', "%2F")
}

impl GitlabProvider {
    pub fn new(host: &str, owner: &str, repo: &str, token: &str) -> Self {
        Self {
            api_base: api_base(host),
            project: project_path(owner, repo),
            token: token.to_string(),
        }
    }

    fn project_url(&self, suffix: &str) -> String {
        format!("{}/projects/{}{suffix}", self.api_base, self.project)
    }

    fn auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("PRIVATE-TOKEN", &self.token)
    }
}

/// Map a GitLab MR JSON object to our DTO.
pub fn parse_mr(v: &Value) -> PullRequest {
    let raw_state = v.get("state").and_then(Value::as_str).unwrap_or("opened");
    let draft = v.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || v.get("work_in_progress")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let state = match raw_state {
        "merged" => "merged",
        "closed" => "closed",
        _ if draft => "draft",
        _ => "open",
    };
    PullRequest {
        number: v.get("iid").and_then(Value::as_u64).unwrap_or(0),
        title: v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        state: state.to_string(),
        author: v
            .get("author")
            .and_then(|a| a.get("username"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        source_branch: v
            .get("source_branch")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        target_branch: v
            .get("target_branch")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        web_url: v
            .get("web_url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        draft,
        body: v
            .get("description")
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
        requested_reviewers: super::names_in(v, "reviewers", "username"),
        comment_count: v.get("user_notes_count").and_then(Value::as_u64),
        has_conflicts: v.get("has_conflicts").and_then(Value::as_bool),
    }
}

/// Approvals from /merge_requests/{iid}/approvals as reviews.
pub fn parse_approvals(v: &Value) -> Vec<super::Review> {
    v.get("approved_by")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("user")?.get("username")?.as_str())
                .map(|u| super::Review {
                    author: u.to_string(),
                    state: "approved".into(),
                    body: String::new(),
                    submitted_at: String::new(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Map a GitLab pipelines array to a `CiStatus`.
pub fn parse_ci(pipelines: &Value) -> CiStatus {
    let checks: Vec<CiCheck> = pipelines
        .as_array()
        .map(|arr| {
            arr.iter()
                .take(1) // latest pipeline
                .map(|p| CiCheck {
                    name: format!(
                        "pipeline #{}",
                        p.get("id").and_then(Value::as_u64).unwrap_or(0)
                    ),
                    status: normalise_state(
                        p.get("status").and_then(Value::as_str).unwrap_or("pending"),
                    ),
                    url: p.get("web_url").and_then(Value::as_str).map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();
    let state = if checks.is_empty() {
        "none".to_string()
    } else {
        checks[0].status.clone()
    };
    CiStatus { state, checks }
}

fn normalise_state(s: &str) -> String {
    match s {
        "success" => "success",
        "failed" => "failure",
        "canceled" | "skipped" => "skipped",
        _ => "pending",
    }
    .to_string()
}

/// Map GitLab's MR `changes` array to `FileDiff`s.
pub fn parse_changes(v: &Value) -> Vec<FileDiff> {
    let changes = v.get("changes").and_then(Value::as_array);
    changes
        .map(|arr| {
            arr.iter()
                .map(|c| {
                    let old_path = c
                        .get("old_path")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let new_path = c
                        .get("new_path")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let body = c.get("diff").and_then(Value::as_str).unwrap_or_default();
                    let status = if c.get("new_file").and_then(Value::as_bool).unwrap_or(false) {
                        FileStatus::New
                    } else if c
                        .get("deleted_file")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        FileStatus::Deleted
                    } else if c
                        .get("renamed_file")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        FileStatus::Renamed
                    } else {
                        FileStatus::Modified
                    };
                    file_diff_from_parts(old_path, new_path, status, body)
                })
                .collect()
        })
        .unwrap_or_default()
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
            "GitLab API {status}: {text}"
        )));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

#[async_trait]
impl ForgeProvider for GitlabProvider {
    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url("/merge_requests?state=opened&per_page=50");
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.as_array()
            .map(|a| a.iter().map(parse_mr).collect())
            .unwrap_or_default())
    }

    async fn get_pr_diff(&self, number: u64) -> Result<Vec<FileDiff>, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}/changes"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(parse_changes(&v))
    }

    async fn get_ci_status(&self, git_ref: &str) -> Result<CiStatus, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/pipelines?ref={git_ref}&per_page=1"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(parse_ci(&v))
    }

    async fn list_reviews(&self, number: u64) -> Result<Vec<super::Review>, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}/approvals"));
        Ok(parse_approvals(
            &get_json(self.auth(client.get(url))).await?,
        ))
    }

    async fn list_comments(&self, number: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}/notes"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.as_array()
            .map(|arr| {
                arr.iter()
                    .filter(|n| !n.get("system").and_then(Value::as_bool).unwrap_or(false))
                    .map(|n| ReviewComment {
                        id: n
                            .get("id")
                            .and_then(Value::as_u64)
                            .map(|x| x.to_string())
                            .unwrap_or_default(),
                        author: n
                            .get("author")
                            .and_then(|a| a.get("username"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        body: n
                            .get("body")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        path: None,
                        line: None,
                        created_at: n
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
        let url = self.project_url(&format!("/merge_requests/{number}/notes"));
        get_json(
            self.auth(client.post(url))
                .json(&serde_json::json!({ "body": body })),
        )
        .await
        .map(|_| ())
    }

    async fn merge_pr(&self, number: u64, method: MergeMethod) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}/merge"));
        let body = match method {
            MergeMethod::Squash => serde_json::json!({ "squash": true }),
            _ => serde_json::json!({}),
        };
        get_json(self.auth(client.put(url)).json(&body))
            .await
            .map(|_| ())
    }

    async fn create_pr(
        &self,
        title: &str,
        body: &str,
        source: &str,
        target: &str,
    ) -> Result<PullRequest, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url("/merge_requests");
        let req = self.auth(client.post(url)).json(&serde_json::json!({
            "title": title,
            "description": body,
            "source_branch": source,
            "target_branch": target,
        }));
        Ok(parse_mr(&get_json(req).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mr_reads_conflicts_reviewers_and_notes() {
        let v = serde_json::json!({
            "iid": 3, "state": "opened", "labels": ["ui"], "reviewers": [{"username": "tom"}],
            "user_notes_count": 5, "has_conflicts": true
        });
        let mr = parse_mr(&v);
        assert_eq!(mr.labels, vec!["ui"]);
        assert_eq!(mr.requested_reviewers, vec!["tom"]);
        assert_eq!(mr.comment_count, Some(5));
        assert_eq!(mr.has_conflicts, Some(true));
        let approvals =
            parse_approvals(&serde_json::json!({"approved_by": [{"user": {"username": "mei"}}]}));
        assert_eq!(approvals[0].author, "mei");
    }

    #[test]
    fn api_base_and_project() {
        assert_eq!(api_base("gitlab.com"), "https://gitlab.com/api/v4");
        assert_eq!(api_base("gl.corp"), "https://gl.corp/api/v4");
        assert_eq!(project_path("group/sub", "proj"), "group%2Fsub%2Fproj");
    }

    #[test]
    fn project_url_uses_encoded_path() {
        let p = GitlabProvider::new("gitlab.com", "group/sub", "proj", "t");
        assert_eq!(
            p.project_url("/merge_requests"),
            "https://gitlab.com/api/v4/projects/group%2Fsub%2Fproj/merge_requests"
        );
    }

    #[test]
    fn parse_mr_maps_fields() {
        let v = serde_json::json!({
            "iid": 7,
            "title": "MR title",
            "state": "opened",
            "author": { "username": "bob" },
            "source_branch": "feat",
            "target_branch": "main",
            "web_url": "https://gitlab.com/g/p/-/merge_requests/7",
            "description": "desc",
            "created_at": "2024-01-01",
            "updated_at": "2024-01-02"
        });
        let mr = parse_mr(&v);
        assert_eq!(mr.number, 7);
        assert_eq!(mr.state, "open");
        assert_eq!(mr.author, "bob");
    }

    #[test]
    fn parse_mr_draft_and_merged() {
        let draft = serde_json::json!({ "iid": 1, "state": "opened", "work_in_progress": true });
        assert_eq!(parse_mr(&draft).state, "draft");
        let merged = serde_json::json!({ "iid": 2, "state": "merged" });
        assert_eq!(parse_mr(&merged).state, "merged");
    }

    #[test]
    fn parse_ci_takes_latest_pipeline() {
        let v = serde_json::json!([
            { "id": 100, "status": "failed", "web_url": "http://x" },
            { "id": 99, "status": "success" }
        ]);
        let ci = parse_ci(&v);
        assert_eq!(ci.checks.len(), 1);
        assert_eq!(ci.state, "failure");
    }

    #[test]
    fn normalise_gitlab_states() {
        assert_eq!(normalise_state("failed"), "failure");
        assert_eq!(normalise_state("running"), "pending");
        assert_eq!(normalise_state("skipped"), "skipped");
    }

    #[test]
    fn parse_changes_maps_files() {
        let v = serde_json::json!({
            "changes": [
                {
                    "old_path": "a.txt",
                    "new_path": "a.txt",
                    "new_file": false,
                    "deleted_file": false,
                    "renamed_file": false,
                    "diff": "@@ -1,2 +1,2 @@\n x\n-y\n+z\n"
                },
                {
                    "old_path": "new.txt",
                    "new_path": "new.txt",
                    "new_file": true,
                    "deleted_file": false,
                    "renamed_file": false,
                    "diff": "@@ -0,0 +1 @@\n+hi\n"
                }
            ]
        });
        let files = parse_changes(&v);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].status, FileStatus::Modified);
        assert_eq!(files[1].status, FileStatus::New);
        assert!(!files[0].hunks.is_empty());
    }
}
