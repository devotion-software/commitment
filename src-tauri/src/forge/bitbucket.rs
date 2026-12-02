//! Bitbucket Cloud forge provider — REST 2.0 API.

use async_trait::async_trait;
use serde_json::Value;

use super::diff::parse_unified_diff;
use super::{
    http_client, CiCheck, CiStatus, ForgeProvider, MergeMethod, PullRequest, ReviewComment,
};
use crate::error::CommitmentError;
use crate::git::dto::FileDiff;

pub struct BitbucketProvider {
    api_base: String,
    workspace: String,
    repo: String,
    token: String,
}

/// REST API base for a Bitbucket host (Cloud only for now).
pub fn api_base(host: &str) -> String {
    if host.is_empty() || host == "bitbucket.org" {
        "https://api.bitbucket.org/2.0".to_string()
    } else {
        // Bitbucket Server / Data Center.
        format!("https://{host}/rest/api/1.0")
    }
}

impl BitbucketProvider {
    pub fn new(host: &str, owner: &str, repo: &str, token: &str) -> Self {
        Self {
            api_base: api_base(host),
            workspace: owner.to_string(),
            repo: repo.to_string(),
            token: token.to_string(),
        }
    }

    fn repo_url(&self, suffix: &str) -> String {
        format!(
            "{}/repositories/{}/{}{suffix}",
            self.api_base, self.workspace, self.repo
        )
    }

    fn auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("Authorization", format!("Bearer {}", self.token))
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

fn normalise_state(s: &str) -> String {
    match s {
        "SUCCESSFUL" => "success",
        "FAILED" | "STOPPED" => "failure",
        _ => "pending",
    }
    .to_string()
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
            "Bitbucket API {status}: {text}"
        )));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))
}

#[async_trait]
impl ForgeProvider for BitbucketProvider {
    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
        let client = http_client()?;
        let v = get_json(self.auth(client.get(self.repo_url("/pullrequests?state=OPEN")))).await?;
        Ok(v.get("values")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(parse_pull).collect())
            .unwrap_or_default())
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
        let url = self.repo_url(&format!("/pullrequests?state={bb}&sort=-updated_on"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.get("values")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(parse_pull).collect())
            .unwrap_or_default())
    }

    async fn get_pr_diff(&self, number: u64) -> Result<Vec<FileDiff>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pullrequests/{number}/diff"));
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
        let url = self.repo_url(&format!("/commit/{git_ref}/statuses"));
        Ok(parse_ci(&get_json(self.auth(client.get(url))).await?))
    }

    async fn list_comments(&self, number: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pullrequests/{number}/comments"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.get("values")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|c| ReviewComment {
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
        let url = self.repo_url(&format!("/pullrequests/{number}/comments"));
        let payload = serde_json::json!({ "content": { "raw": body } });
        get_json(self.auth(client.post(url)).json(&payload))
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
    ) -> Result<PullRequest, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url("/pullrequests");
        let payload = serde_json::json!({
            "title": title,
            "summary": { "raw": body },
            "source": { "branch": { "name": source } },
            "destination": { "branch": { "name": target } },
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
    }
}
