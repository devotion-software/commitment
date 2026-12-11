//! GitLab (and self-managed GitLab) forge provider — REST v4 API.

use async_trait::async_trait;
use serde_json::Value;

use super::diff::file_diff_from_parts;
use super::{
    http_client, CiCheck, CiStatus, ForgeProvider, MergeMethod, PullRequest, PullRequestPage,
    ReviewComment, PR_PAGE_SIZE,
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
    format!("{}/api/v4", crate::credentials::accounts::web_base(host))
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
        // Bearer takes both OAuth tokens and personal access tokens;
        // PRIVATE-TOKEN only the latter.
        req.header("Authorization", format!("Bearer {}", self.token))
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
        from_fork: match (
            v.get("source_project_id").and_then(Value::as_u64),
            v.get("target_project_id").and_then(Value::as_u64),
        ) {
            (Some(s), Some(t)) => Some(s != t),
            _ => None,
        },
        head_sha: v.get("sha").and_then(Value::as_str).map(str::to_string),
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
                    summary: None,
                    duration_secs: None,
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

/// The pipeline's status with each of its jobs as a check (the pipeline as
/// its one check when it has none).
pub fn ci_from_jobs(pipeline: &CiStatus, jobs: &Value) -> CiStatus {
    let checks: Vec<CiCheck> = jobs
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|j| CiCheck {
                    name: j
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("job")
                        .to_string(),
                    status: match j.get("status").and_then(Value::as_str).unwrap_or("pending") {
                        // Waits for someone to start it: not part of the run.
                        "manual" => "skipped".to_string(),
                        other => normalise_state(other),
                    },
                    url: j.get("web_url").and_then(Value::as_str).map(str::to_string),
                    summary: j.get("stage").and_then(Value::as_str).map(str::to_string),
                    duration_secs: j
                        .get("duration")
                        .and_then(Value::as_f64)
                        .map(|d| d.round() as u64),
                })
                .collect()
        })
        .unwrap_or_default();
    if checks.is_empty() {
        return pipeline.clone();
    }
    CiStatus {
        state: pipeline.state.clone(),
        checks,
    }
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

/// Resolvable discussions as review threads.
pub fn parse_discussions(v: &Value) -> Vec<super::ReviewThread> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let notes = d.get("notes")?.as_array()?;
            let first = notes.first()?;
            if first.get("resolvable").and_then(Value::as_bool) != Some(true) {
                return None;
            }
            let path = first
                .pointer("/position/new_path")
                .and_then(Value::as_str)
                .map(str::to_string);
            let line = first.pointer("/position/new_line").and_then(Value::as_u64);
            Some(super::ReviewThread {
                id: d
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                resolved: first
                    .get("resolved")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                path: path.clone(),
                line,
                comments: notes
                    .iter()
                    .map(|n| ReviewComment {
                        system: n.get("system").and_then(Value::as_bool).unwrap_or(false),
                        id: n
                            .get("id")
                            .and_then(Value::as_u64)
                            .map(|x| x.to_string())
                            .unwrap_or_default(),
                        author: n
                            .pointer("/author/username")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        body: n
                            .get("body")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        path: path.clone(),
                        line,
                        created_at: n
                            .get("created_at")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                    .collect(),
            })
        })
        .collect()
}

/// A pipeline's or job's state in our words.
pub fn pipeline_status(s: &str) -> String {
    match s {
        "success" => "success",
        "failed" => "failure",
        "running" => "running",
        "canceled" | "canceling" => "cancelled",
        "skipped" => "skipped",
        // created, waiting_for_resource, preparing, pending, scheduled, manual
        _ => "pending",
    }
    .to_string()
}

fn s_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// `/pipelines` → runs.
pub fn parse_pipelines(v: &Value) -> Vec<super::CiRun> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let status = pipeline_status(s_at(p, "status").unwrap_or("pending"));
            let done = status != "running" && status != "pending";
            let sha = s_at(p, "sha").unwrap_or_default().to_string();
            super::CiRun {
                id: p.get("id").and_then(Value::as_u64).unwrap_or(0).to_string(),
                number: p.get("iid").and_then(Value::as_u64),
                name: s_at(p, "name")
                    .filter(|n| !n.is_empty())
                    .unwrap_or("Pipeline")
                    .to_string(),
                title: String::new(),
                status,
                branch: s_at(p, "ref").map(str::to_string),
                sha,
                event: s_at(p, "source").map(str::to_string),
                actor: p
                    .pointer("/user/username")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                url: s_at(p, "web_url").map(str::to_string),
                created_at: s_at(p, "created_at").unwrap_or_default().to_string(),
                duration_secs: super::duration_between(
                    s_at(p, "created_at"),
                    if done { s_at(p, "updated_at") } else { None },
                ),
            }
        })
        .collect()
}

/// `/pipelines/:id/jobs` → jobs (GitLab doesn't report steps).
pub fn parse_pipeline_jobs(v: &Value) -> Vec<super::CiJob> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|j| super::CiJob {
            id: j.get("id").and_then(Value::as_u64).unwrap_or(0).to_string(),
            name: s_at(j, "name").unwrap_or("job").to_string(),
            stage: s_at(j, "stage").map(str::to_string),
            status: pipeline_status(s_at(j, "status").unwrap_or("pending")),
            url: s_at(j, "web_url").map(str::to_string),
            duration_secs: j
                .get("duration")
                .and_then(Value::as_f64)
                .map(|d| d.round() as u64)
                .or_else(|| {
                    s_at(j, "started_at")
                        .and_then(|st| super::duration_between(Some(st), s_at(j, "finished_at")))
                }),
            steps: Vec::new(),
        })
        .collect()
}

/// What to say when GitLab turns the account's token down.
fn unauthorized(host: &str) -> String {
    format!("{host} no longer accepts the sign-in for your account. Sign in again in Settings › Accounts.")
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value, CommitmentError> {
    Ok(get_json_page(req).await?.0)
}

/// [`get_json`], with the next page's URL from the `Link` header.
async fn get_json_page(
    req: reqwest::RequestBuilder,
) -> Result<(Value, Option<String>), CommitmentError> {
    let resp = req
        .send()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if let Some(limited) = super::rate_limit(&resp) {
        return Err(limited);
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let host = resp.url().host_str().unwrap_or("GitLab").to_string();
        let text = resp.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(CommitmentError::Auth(unauthorized(&host)));
        }
        return Err(CommitmentError::Network(format!(
            "GitLab API {status}: {text}"
        )));
    }
    let next = super::next_link(
        resp.headers()
            .get(reqwest::header::LINK)
            .and_then(|v| v.to_str().ok()),
    );
    let v = resp
        .json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    Ok((v, next))
}

#[async_trait]
impl ForgeProvider for GitlabProvider {
    async fn fetch_image(&self, url: &str) -> Result<super::FetchedImage, CommitmentError> {
        let web = self.api_base.trim_end_matches("/api/v4");
        let client = http_client()?;
        // Uploads are written relative to the project ("/uploads/<secret>/<file>")
        // and private projects only hand them over through the API.
        if let Some(rest) = url.strip_prefix("/uploads/") {
            if let Some((secret, file)) = rest.split_once('/') {
                let api = self.project_url(&format!("/uploads/{secret}/{file}"));
                if let Ok(img) = super::download_image(self.auth(client.get(&api))).await {
                    return Ok(img);
                }
            }
            let project = self.project.replace("%2F", "/");
            let page = format!("{web}/{project}{url}");
            return super::download_image(self.auth(client.get(&page))).await;
        }
        if url.starts_with('/') {
            return super::download_image(self.auth(client.get(format!("{web}{url}")))).await;
        }
        if url.starts_with(&format!("{web}/")) {
            return super::download_image(self.auth(client.get(url))).await;
        }
        if !url.starts_with("https://") {
            return Err(CommitmentError::Refused(format!(
                "Can't load the image at {url}."
            )));
        }
        super::download_image(client.get(url)).await
    }

    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
        // Every open one, page by page (see GitHub's).
        let client = http_client()?;
        let mut url = Some(self.project_url("/merge_requests?state=opened&per_page=100"));
        let mut out = Vec::new();
        for _ in 0..super::MAX_PR_PAGES {
            let Some(u) = url.take() else { break };
            let (v, next) = get_json_page(self.auth(client.get(u))).await?;
            out.extend(v.as_array().into_iter().flatten().map(parse_mr));
            url = next;
        }
        Ok(out)
    }

    async fn list_pull_requests_in(
        &self,
        state: &str,
    ) -> Result<Vec<PullRequest>, CommitmentError> {
        let gl = match state {
            "merged" => "merged",
            "closed" => "closed",
            _ => "opened",
        };
        let client = http_client()?;
        let url = self.project_url(&format!(
            "/merge_requests?state={gl}&order_by=updated_at&per_page=50"
        ));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.as_array()
            .map(|a| a.iter().map(parse_mr).collect())
            .unwrap_or_default())
    }

    async fn list_pull_request_page(
        &self,
        state: &str,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<PullRequestPage, CommitmentError> {
        let gl = match state {
            "merged" => "merged",
            "closed" => "closed",
            _ => "opened",
        };
        let page: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(1);
        let client = http_client()?;
        let url = self.project_url(&format!(
            "/merge_requests?state={gl}&order_by=updated_at&per_page={PR_PAGE_SIZE}&page={page}"
        ));
        let mut req = client.get(url);
        if !query.trim().is_empty() {
            req = req.query(&[("search", query.trim())]);
        }
        let v = get_json(self.auth(req)).await?;
        let items: Vec<PullRequest> = v
            .as_array()
            .map(|a| a.iter().map(parse_mr).collect())
            .unwrap_or_default();
        let next = super::next_page_number(items.len(), page);
        Ok(PullRequestPage { items, next })
    }

    async fn pr_details(&self, number: u64) -> Result<super::PrDetails, CommitmentError> {
        let client = http_client()?;
        let get = |suffix: String| {
            let url = self.project_url(&suffix);
            get_json(self.auth(client.get(url)))
        };
        let mr = get(format!(
            "/merge_requests/{number}?include_diverged_commits_count=true"
        ))
        .await?;
        let approvals = get(format!("/merge_requests/{number}/approvals"))
            .await
            .ok();
        let commits = get(format!("/merge_requests/{number}/commits?per_page=100"))
            .await
            .ok();
        let discussions = get(format!("/merge_requests/{number}/discussions?per_page=100"))
            .await
            .ok();
        let project = get(String::new()).await.ok();
        let mut methods = vec!["merge".to_string()];
        if project
            .as_ref()
            .and_then(|p| p.get("squash_option"))
            .and_then(Value::as_str)
            != Some("never")
        {
            methods.insert(0, "squash".into());
        }
        Ok(super::PrDetails {
            additions: None,
            deletions: None,
            changed_files: mr
                .get("changes_count")
                .and_then(Value::as_str)
                .and_then(|s| s.trim_end_matches('+').parse().ok()),
            commits: commits
                .as_ref()
                .and_then(Value::as_array)
                .map(|a| a.len() as u64),
            behind_by: mr.get("diverged_commits_count").and_then(Value::as_u64),
            has_conflicts: mr.get("has_conflicts").and_then(Value::as_bool),
            required_approvals: approvals
                .as_ref()
                .and_then(|a| a.get("approvals_required"))
                .and_then(Value::as_u64),
            merge_methods: methods,
            threads_supported: discussions.is_some(),
            threads: discussions
                .as_ref()
                .map(parse_discussions)
                .unwrap_or_default(),
            deployments: Vec::new(),
            auto_merge: Some(
                mr.get("merge_when_pipeline_succeeds")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
        })
    }

    async fn resolve_thread(
        &self,
        number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!(
            "/merge_requests/{number}/discussions/{thread_id}?resolved={resolved}"
        ));
        get_json(self.auth(client.put(url))).await.map(|_| ())
    }

    async fn reply_to_thread(
        &self,
        number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!(
            "/merge_requests/{number}/discussions/{thread_id}/notes"
        ));
        get_json(
            self.auth(client.post(url))
                .json(&serde_json::json!({ "body": body })),
        )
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
        match verdict {
            Approve => {
                let client = http_client()?;
                let url = self.project_url(&format!("/merge_requests/{number}/approve"));
                get_json(self.auth(client.post(url))).await?;
                if !body.trim().is_empty() {
                    self.post_comment(number, body).await?;
                }
                Ok(())
            }
            // GitLab's API has no "request changes" review: withdraw an
            // approval and say what needs changing in a comment.
            RequestChanges => {
                if body.trim().is_empty() {
                    return Err(CommitmentError::Refused(
                        "Say what needs changing: on GitLab that's a comment.".into(),
                    ));
                }
                let client = http_client()?;
                let url = self.project_url(&format!("/merge_requests/{number}/unapprove"));
                // Fails when you hadn't approved: nothing to withdraw.
                let _ = get_json(self.auth(client.post(url))).await;
                self.post_comment(number, body).await
            }
            Comment => self.post_comment(number, body).await,
        }
    }

    async fn set_open(&self, number: u64, open: bool) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}"));
        let event = if open { "reopen" } else { "close" };
        get_json(
            self.auth(client.put(url))
                .json(&serde_json::json!({ "state_event": event })),
        )
        .await
        .map(|_| ())
    }

    async fn mark_ready(&self, number: u64) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}"));
        let mr = get_json(self.auth(client.get(&url))).await?;
        let title = mr.get("title").and_then(Value::as_str).unwrap_or("");
        let ready = undraft_title(title);
        if ready == title {
            return Ok(());
        }
        get_json(
            self.auth(client.put(url))
                .json(&serde_json::json!({ "title": ready })),
        )
        .await
        .map(|_| ())
    }

    async fn set_auto_merge(
        &self,
        number: u64,
        method: MergeMethod,
        on: bool,
    ) -> Result<(), CommitmentError> {
        let client = http_client()?;
        if !on {
            let url = self.project_url(&format!(
                "/merge_requests/{number}/cancel_merge_when_pipeline_succeeds"
            ));
            return get_json(self.auth(client.post(url))).await.map(|_| ());
        }
        let url = self.project_url(&format!("/merge_requests/{number}/merge"));
        let body = serde_json::json!({
            "merge_when_pipeline_succeeds": true,
            "squash": method == MergeMethod::Squash,
        });
        get_json(self.auth(client.put(url)).json(&body))
            .await
            .map(|_| ())
    }

    async fn request_review(&self, number: u64, who: &[String]) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let mr =
            get_json(self.auth(client.get(self.project_url(&format!("/merge_requests/{number}")))))
                .await?;
        let mut ids: Vec<u64> = mr
            .get("reviewers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|r| r.get("id").and_then(Value::as_u64))
            .collect();
        for name in who {
            let url = format!("{}/users?username={name}", self.api_base);
            let users = get_json(self.auth(client.get(url))).await?;
            match users.pointer("/0/id").and_then(Value::as_u64) {
                Some(id) if !ids.contains(&id) => ids.push(id),
                Some(_) => {}
                None => {
                    return Err(CommitmentError::Refused(format!(
                        "There's no GitLab user called {name}."
                    )))
                }
            }
        }
        let url = self.project_url(&format!("/merge_requests/{number}"));
        get_json(
            self.auth(client.put(url))
                .json(&serde_json::json!({ "reviewer_ids": ids })),
        )
        .await
        .map(|_| ())
    }

    async fn rerun_failed_checks(
        &self,
        number: u64,
        _head_ref: &str,
    ) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}/pipelines?per_page=1"));
        let v = get_json(self.auth(client.get(url))).await?;
        let Some(id) = v.pointer("/0/id").and_then(Value::as_u64) else {
            return Err(CommitmentError::Refused(
                "This merge request has no pipeline to re-run.".into(),
            ));
        };
        let url = self.project_url(&format!("/pipelines/{id}/retry"));
        get_json(self.auth(client.post(url))).await.map(|_| ())
    }

    async fn get_pr_diff(&self, number: u64) -> Result<Vec<FileDiff>, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/merge_requests/{number}/changes"));
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(parse_changes(&v))
    }

    async fn list_ci_runs(
        &self,
        branch: Option<&str>,
    ) -> Result<Vec<super::CiRun>, CommitmentError> {
        let client = http_client()?;
        let mut req = self
            .auth(client.get(self.project_url("/pipelines")))
            .query(&[("per_page", "30")]);
        if let Some(b) = branch {
            req = req.query(&[("ref", b)]);
        }
        let mut runs = parse_pipelines(&get_json(req).await?);
        // The list has no commit headlines: fetch each distinct commit's once.
        let mut titles: std::collections::HashMap<String, String> = Default::default();
        for run in &mut runs {
            if run.sha.is_empty() {
                continue;
            }
            if !titles.contains_key(&run.sha) {
                let url = self.project_url(&format!("/repository/commits/{}", run.sha));
                let title = get_json(self.auth(client.get(url)))
                    .await
                    .ok()
                    .and_then(|c| c.get("title").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_default();
                titles.insert(run.sha.clone(), title);
            }
            run.title = titles[&run.sha].clone();
        }
        Ok(runs)
    }

    async fn list_ci_jobs(&self, run_id: &str) -> Result<Vec<super::CiJob>, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/pipelines/{run_id}/jobs?per_page=100"));
        Ok(parse_pipeline_jobs(
            &get_json(self.auth(client.get(url))).await?,
        ))
    }

    async fn get_ci_job_log(&self, job_id: &str) -> Result<String, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url(&format!("/jobs/{job_id}/trace"));
        let resp = self
            .auth(client.get(url))
            .send()
            .await
            .map_err(|e| CommitmentError::Network(e.to_string()))?;
        let status = resp.status();
        if status.as_u16() == 404 {
            return Err(CommitmentError::Refused(
                "GitLab has no log for this job yet.".into(),
            ));
        }
        if !status.is_success() {
            return Err(CommitmentError::Network(format!(
                "GitLab API {status}: couldn't fetch the log"
            )));
        }
        // Only its end, and never the whole of a log hundreds of MB long.
        let (text, cut) = super::read_tail(resp, super::MAX_LOG_BYTES).await?;
        let log = super::clean_log(&text);
        Ok(if cut {
            super::log_cut_note("GitLab") + &log
        } else {
            log
        })
    }

    async fn rerun_ci_run(&self, run_id: &str, failed_only: bool) -> Result<(), CommitmentError> {
        let client = http_client()?;
        if failed_only {
            let url = self.project_url(&format!("/pipelines/{run_id}/retry"));
            return get_json(self.auth(client.post(url))).await.map(|_| ());
        }
        // Everything again: a new pipeline for the same branch.
        let url = self.project_url(&format!("/pipelines/{run_id}"));
        let p = get_json(self.auth(client.get(url))).await?;
        let Some(git_ref) = p.get("ref").and_then(Value::as_str) else {
            return Err(CommitmentError::Refused(
                "This pipeline has no branch to run again.".into(),
            ));
        };
        let req = self
            .auth(client.post(self.project_url("/pipeline")))
            .query(&[("ref", git_ref)]);
        get_json(req).await.map(|_| ())
    }

    async fn get_ci_status(&self, git_ref: &str) -> Result<CiStatus, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url("/pipelines");
        // A commit (a merge request's head) or a branch name.
        let by = if super::is_sha(git_ref) { "sha" } else { "ref" };
        let req = client.get(url).query(&[(by, git_ref), ("per_page", "1")]);
        let v = get_json(self.auth(req)).await?;
        let pipeline_ci = parse_ci(&v);
        // Each job of the latest pipeline is a check, as on GitHub, so a row
        // can say "11 of 12 checks passed"; the pipeline alone if that fails.
        let Some(id) = v
            .as_array()
            .and_then(|a| a.first())
            .and_then(|p| p.get("id"))
            .and_then(Value::as_u64)
        else {
            return Ok(pipeline_ci);
        };
        let url = self.project_url(&format!("/pipelines/{id}/jobs?per_page=100"));
        match get_json(self.auth(client.get(url))).await {
            Ok(jobs) => Ok(ci_from_jobs(&pipeline_ci, &jobs)),
            Err(_) => Ok(pipeline_ci),
        }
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
        // Every page, oldest first (the default is 20, newest first).
        let mut url = Some(self.project_url(&format!(
            "/merge_requests/{number}/notes?per_page=100&sort=asc"
        )));
        let mut all = Vec::new();
        for _ in 0..super::MAX_PR_PAGES {
            let Some(u) = url.take() else { break };
            let (page, next) = get_json_page(self.auth(client.get(u))).await?;
            all.extend(page.as_array().into_iter().flatten().cloned());
            url = next;
        }
        let v = Value::Array(all);
        Ok(v.as_array()
            .map(|arr| {
                arr.iter()
                    .filter(|n| !n.get("system").and_then(Value::as_bool).unwrap_or(false))
                    .map(|n| ReviewComment {
                        system: n.get("system").and_then(Value::as_bool).unwrap_or(false),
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
        draft: bool,
    ) -> Result<PullRequest, CommitmentError> {
        let client = http_client()?;
        let url = self.project_url("/merge_requests");
        // GitLab marks a draft by its title.
        let title = draft_title(title, draft);
        let req = self.auth(client.post(url)).json(&serde_json::json!({
            "title": title,
            "description": body,
            "source_branch": source,
            "target_branch": target,
        }));
        Ok(parse_mr(&get_json(req).await?))
    }
}

/// A merge request's title, starting "Draft: " when it's a draft (GitLab's
/// way of marking one), unless it says so already.
fn draft_title(title: &str, draft: bool) -> String {
    let lower = title.trim_start().to_ascii_lowercase();
    if !draft || lower.starts_with("draft:") || lower.starts_with("[draft]") {
        title.to_string()
    } else {
        format!("Draft: {title}")
    }
}

/// A merge request's title without GitLab's draft marker ("Draft:",
/// "[Draft]", "(Draft)"): how GitLab takes one out of draft.
pub fn undraft_title(title: &str) -> String {
    let t = title.trim_start();
    let lower = t.to_ascii_lowercase();
    for marker in ["draft:", "[draft]", "(draft)", "draft -"] {
        if lower.starts_with(marker) {
            return t[marker.len()..].trim_start().to_string();
        }
    }
    title.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_merge_request_says_so_in_its_title() {
        assert_eq!(draft_title("Add login", true), "Draft: Add login");
        assert_eq!(draft_title("Draft: Add login", true), "Draft: Add login");
        assert_eq!(draft_title("Add login", false), "Add login");
    }

    #[test]
    fn each_pipeline_job_is_a_check() {
        let pipeline = parse_ci(&serde_json::json!([{"id": 9, "status": "running"}]));
        let jobs = serde_json::json!([
            {"name": "unit", "stage": "test", "status": "success", "duration": 61.4, "web_url": "u"},
            {"name": "e2e", "stage": "test", "status": "running"},
            {"name": "lint", "stage": "test", "status": "failed"},
            {"name": "deploy", "stage": "deploy", "status": "manual"}
        ]);
        let ci = ci_from_jobs(&pipeline, &jobs);
        assert_eq!(ci.state, "pending");
        let st: Vec<&str> = ci.checks.iter().map(|c| c.status.as_str()).collect();
        assert_eq!(st, ["success", "pending", "failure", "skipped"]);
        assert_eq!(ci.checks[0].duration_secs, Some(61));
        // No jobs: the pipeline is the one check.
        assert_eq!(ci_from_jobs(&pipeline, &serde_json::json!([])), pipeline);
    }

    #[test]
    fn parse_discussions_keeps_resolvable_threads() {
        let v = serde_json::json!([
            {"id": "d1", "notes": [{"id": 1, "resolvable": true, "resolved": false, "body": "Hm",
              "author": {"username": "mei"}, "created_at": "x",
              "position": {"new_path": "a.rb", "new_line": 4}}]},
            {"id": "d2", "notes": [{"id": 2, "resolvable": false, "body": "general"}]}
        ]);
        let t = parse_discussions(&v);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].path.as_deref(), Some("a.rb"));
        assert_eq!(t[0].comments[0].author, "mei");
    }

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
    fn parses_pipelines_and_jobs() {
        let v = serde_json::json!([
            { "id": 501, "iid": 77, "sha": "abc", "ref": "main", "status": "failed",
              "source": "push", "web_url": "https://gitlab.com/g/p/-/pipelines/501",
              "created_at": "2026-12-01T10:00:00Z", "updated_at": "2026-12-01T10:05:00Z",
              "user": { "username": "ada" } },
            { "id": 502, "sha": "def", "ref": "fix", "status": "manual",
              "created_at": "2026-12-01T10:00:00Z", "updated_at": "2026-12-01T10:00:00Z" }
        ]);
        let r = parse_pipelines(&v);
        assert_eq!(r[0].id, "501");
        assert_eq!(r[0].number, Some(77));
        assert_eq!(r[0].name, "Pipeline");
        assert_eq!(r[0].status, "failure");
        assert_eq!(r[0].actor.as_deref(), Some("ada"));
        assert_eq!(r[0].duration_secs, Some(300));
        assert_eq!(r[1].status, "pending");

        let jobs = serde_json::json!([
            { "id": 9, "name": "rspec", "stage": "test", "status": "failed", "duration": 61.6,
              "web_url": "https://gitlab.com/g/p/-/jobs/9" },
            { "id": 10, "name": "deploy", "stage": "deploy", "status": "created" }
        ]);
        let j = parse_pipeline_jobs(&jobs);
        assert_eq!(j[0].stage.as_deref(), Some("test"));
        assert_eq!(j[0].status, "failure");
        assert_eq!(j[0].duration_secs, Some(62));
        assert_eq!(j[1].status, "pending");
        assert!(j[1].duration_secs.is_none());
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

    #[test]
    fn undraft_title_drops_the_draft_marker() {
        assert_eq!(undraft_title("Draft: Fix login"), "Fix login");
        assert_eq!(undraft_title("[Draft] Fix login"), "Fix login");
        assert_eq!(undraft_title("(draft) Fix login"), "Fix login");
        assert_eq!(undraft_title("Fix draft: login"), "Fix draft: login");
    }
}
