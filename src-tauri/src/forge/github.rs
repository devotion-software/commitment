//! GitHub (and GitHub Enterprise) forge provider — REST v3 API.

use async_trait::async_trait;
use serde_json::Value;

use super::diff::parse_unified_diff;
use super::{
    http_client, CiCheck, CiStatus, ForgeProvider, MergeMethod, MyOpenPull, PolledPull,
    PullRequest, PullRequestPage, ReviewComment, PR_PAGE_SIZE,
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
        format!("{}/api/v3", crate::credentials::accounts::web_base(host))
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
        from_fork: match (
            v.pointer("/head/repo/full_name").and_then(Value::as_str),
            v.pointer("/base/repo/full_name").and_then(Value::as_str),
        ) {
            (Some(head), Some(base)) => Some(!head.eq_ignore_ascii_case(base)),
            // A deleted fork: its branch is nowhere we could delete.
            (None, Some(_)) if v.pointer("/head/repo").is_some_and(Value::is_null) => Some(true),
            _ => None,
        },
        head_sha: v
            .pointer("/head/sha")
            .and_then(Value::as_str)
            .map(str::to_string),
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
                summary: None,
                duration_secs: None,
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
                summary: r
                    .get("output")
                    .and_then(|o| o.get("title"))
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
                duration_secs: super::duration_between(
                    r.get("started_at").and_then(Value::as_str),
                    r.get("completed_at").and_then(Value::as_str),
                ),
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

/// The fields of a pull request in a list, for `parse_pull_node`.
const PULL_FIELDS: &str = "fragment F on PullRequest{number title state isDraft url body createdAt updatedAt author{login} headRefName headRefOid baseRefName isCrossRepository labels(first:20){nodes{name}} comments{totalCount}}";
/// One page of a state's pull requests, most recently updated first.
const PULLS_PAGE_QUERY: &str = "query($owner:String!,$repo:String!,$states:[PullRequestState!],$n:Int!,$after:String){repository(owner:$owner,name:$repo){pullRequests(states:$states,first:$n,after:$after,orderBy:{field:UPDATED_AT,direction:DESC}){pageInfo{hasNextPage endCursor} nodes{...F}}}}";
/// One page of a search across all of them.
const PULLS_SEARCH_QUERY: &str = "query($q:String!,$n:Int!,$after:String){search(query:$q,type:ISSUE,first:$n,after:$after){pageInfo{hasNextPage endCursor} nodes{...F}}}";

/// One page of a search for your pull requests anywhere, with each one's
/// repository.
const MY_PULLS_SEARCH_QUERY: &str = "query($q:String!,$n:Int!,$after:String){search(query:$q,type:ISSUE,first:$n,after:$after){pageInfo{hasNextPage endCursor} nodes{...F ... on PullRequest{repository{nameWithOwner}}}}}";

/// The notifier's poll: open pull requests with their checks' rollup and
/// the authors of their latest comments (aliased: the fragment has its own
/// `comments`).
const POLL_QUERY: &str = "query($owner:String!,$repo:String!,$after:String){repository(owner:$owner,name:$repo){pullRequests(states:OPEN,first:100,after:$after,orderBy:{field:UPDATED_AT,direction:DESC}){pageInfo{hasNextPage endCursor} nodes{...F commits(last:1){nodes{commit{statusCheckRollup{state}}}} recent:comments(last:100){totalCount nodes{author{login}}}}}}}";

/// One page of [`POLL_QUERY`]: each pull request with its checks' state and
/// how many comments aren't `me`'s (older than the last 100 count as
/// others': they don't change between polls), and the next page's cursor.
pub fn parse_poll_page(conn: Option<&Value>, me: &str) -> (Vec<PolledPull>, Option<String>) {
    let page = parse_pull_page(conn);
    let nodes: Vec<&Value> = conn
        .and_then(|c| c.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|n| n.get("headRefName").is_some())
        .collect();
    let items = page
        .items
        .into_iter()
        .zip(nodes)
        .map(|(pr, n)| {
            let ci_state = match n
                .pointer("/commits/nodes/0/commit/statusCheckRollup/state")
                .and_then(Value::as_str)
            {
                Some("SUCCESS") => "success",
                Some("FAILURE" | "ERROR") => "failure",
                Some("PENDING" | "EXPECTED") => "pending",
                _ => "none",
            }
            .to_string();
            let recent = n
                .pointer("/recent/nodes")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let total = n
                .pointer("/recent/totalCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let mine = recent
                .iter()
                .filter(|c| {
                    c.pointer("/author/login")
                        .and_then(Value::as_str)
                        .is_some_and(|l| l.eq_ignore_ascii_case(me))
                })
                .count();
            PolledPull {
                pr,
                ci_state,
                others_comments: total.saturating_sub(mine),
            }
        })
        .collect();
    (items, page.next)
}

/// The searches behind My pull requests: yours, and those asking for your
/// review (directly or through a team).
pub const MY_PULLS_SEARCHES: [(&str, &str); 2] = [
    (
        "author",
        "is:pr is:open archived:false author:@me sort:updated-desc",
    ),
    (
        "reviewer",
        "is:pr is:open archived:false review-requested:@me sort:updated-desc",
    ),
];

/// A page of [`MY_PULLS_SEARCH_QUERY`]: each pull request with its
/// lowercased `owner/repo`, and the cursor of the next page.
pub fn parse_my_pulls_page(conn: Option<&Value>) -> (Vec<(String, PullRequest)>, Option<String>) {
    let Some(conn) = conn else {
        return (Vec::new(), None);
    };
    let items = conn
        .get("nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|n| n.get("headRefName").is_some())
        .filter_map(|n| {
            let repo = n.pointer("/repository/nameWithOwner")?.as_str()?;
            Some((repo.to_lowercase(), parse_pull_node(n)))
        })
        .collect();
    let next = conn
        .pointer("/pageInfo/hasNextPage")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        .then(|| conn.pointer("/pageInfo/endCursor").and_then(Value::as_str))
        .flatten()
        .map(str::to_string);
    (items, next)
}

/// What GitHub's search is asked for: this repository's pull requests in
/// `state` matching the words typed.
pub fn search_terms(owner: &str, repo: &str, state: &str, query: &str) -> String {
    let state = match state {
        "merged" => "is:merged",
        "closed" => "is:closed is:unmerged",
        _ => "is:open",
    };
    format!(
        "repo:{owner}/{repo} is:pr {state} sort:updated-desc {}",
        query.trim()
    )
}

/// A pull request from the GraphQL API (a list or search result).
pub fn parse_pull_node(v: &Value) -> PullRequest {
    let s = |key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let draft = v.get("isDraft").and_then(Value::as_bool).unwrap_or(false);
    let state = match v.get("state").and_then(Value::as_str).unwrap_or("OPEN") {
        "MERGED" => "merged",
        "CLOSED" => "closed",
        _ if draft => "draft",
        _ => "open",
    };
    PullRequest {
        number: v.get("number").and_then(Value::as_u64).unwrap_or(0),
        title: s("title"),
        state: state.to_string(),
        author: v
            .pointer("/author/login")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        source_branch: s("headRefName"),
        target_branch: s("baseRefName"),
        web_url: s("url"),
        draft,
        body: s("body"),
        created_at: s("createdAt"),
        updated_at: s("updatedAt"),
        labels: v
            .pointer("/labels/nodes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|l| l.get("name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        requested_reviewers: Vec::new(),
        comment_count: v.pointer("/comments/totalCount").and_then(Value::as_u64),
        has_conflicts: None,
        from_fork: v.get("isCrossRepository").and_then(Value::as_bool),
        head_sha: v
            .get("headRefOid")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

/// A page of pull requests from a `pullRequests` or `search` connection.
pub fn parse_pull_page(conn: Option<&Value>) -> PullRequestPage {
    let Some(conn) = conn else {
        return PullRequestPage::default();
    };
    let items = conn
        .get("nodes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                // A search can return issues too: only pull requests have a head.
                .filter(|n| n.get("headRefName").is_some())
                .map(parse_pull_node)
                .collect()
        })
        .unwrap_or_default();
    let more = conn
        .pointer("/pageInfo/hasNextPage")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let next = more
        .then(|| conn.pointer("/pageInfo/endCursor").and_then(Value::as_str))
        .flatten()
        .map(str::to_string);
    PullRequestPage { items, next }
}

const DETAILS_QUERY: &str = "query($owner:String!,$repo:String!,$n:Int!){repository(owner:$owner,name:$repo){squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed autoMergeAllowed pullRequest(number:$n){autoMergeRequest{enabledAt} additions deletions changedFiles headRefOid baseRefName commits{totalCount} mergeable baseRef{branchProtectionRule{requiredApprovingReviewCount}} reviewThreads(first:100){nodes{id isResolved path line originalLine comments(first:50){nodes{databaseId author{login} body createdAt}}}}}}}";

/// The PR details from the GraphQL response (`data.repository`).
pub fn parse_details(v: &Value) -> super::PrDetails {
    let repo = v.pointer("/data/repository").unwrap_or(&Value::Null);
    let pr = repo.get("pullRequest").unwrap_or(&Value::Null);
    let mut methods = Vec::new();
    for (key, name) in [
        ("squashMergeAllowed", "squash"),
        ("mergeCommitAllowed", "merge"),
        ("rebaseMergeAllowed", "rebase"),
    ] {
        if repo.get(key).and_then(Value::as_bool) == Some(true) {
            methods.push(name.to_string());
        }
    }
    let threads = pr
        .pointer("/reviewThreads/nodes")
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .map(|t| super::ReviewThread {
                    id: t
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    resolved: t
                        .get("isResolved")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    path: t.get("path").and_then(Value::as_str).map(str::to_string),
                    line: t
                        .get("line")
                        .and_then(Value::as_u64)
                        .or_else(|| t.get("originalLine").and_then(Value::as_u64)),
                    comments: t
                        .pointer("/comments/nodes")
                        .and_then(Value::as_array)
                        .map(|cs| {
                            cs.iter()
                                .map(|c| ReviewComment {
                                    system: false,
                                    id: c
                                        .get("databaseId")
                                        .and_then(Value::as_u64)
                                        .map(|n| n.to_string())
                                        .unwrap_or_default(),
                                    author: c
                                        .pointer("/author/login")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_string(),
                                    body: c
                                        .get("body")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_string(),
                                    path: t.get("path").and_then(Value::as_str).map(str::to_string),
                                    line: t.get("line").and_then(Value::as_u64),
                                    created_at: c
                                        .get("createdAt")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    super::PrDetails {
        additions: pr.get("additions").and_then(Value::as_u64),
        deletions: pr.get("deletions").and_then(Value::as_u64),
        changed_files: pr.get("changedFiles").and_then(Value::as_u64),
        commits: pr.pointer("/commits/totalCount").and_then(Value::as_u64),
        behind_by: None,
        has_conflicts: match pr.get("mergeable").and_then(Value::as_str) {
            Some("CONFLICTING") => Some(true),
            Some("MERGEABLE") => Some(false),
            _ => None,
        },
        required_approvals: pr
            .pointer("/baseRef/branchProtectionRule/requiredApprovingReviewCount")
            .and_then(Value::as_u64),
        merge_methods: methods,
        threads_supported: true,
        threads,
        deployments: Vec::new(),
        // Only where the repository allows it.
        auto_merge: (repo.get("autoMergeAllowed").and_then(Value::as_bool) == Some(true))
            .then(|| pr.get("autoMergeRequest").is_some_and(|a| !a.is_null())),
    }
}

/// Logins and teams ("org/team" or "@org/team") asked to review, split for
/// GitHub's two lists: (reviewers, team_reviewers by slug).
pub fn split_reviewers(who: &[String]) -> (Vec<String>, Vec<String>) {
    let mut people = Vec::new();
    let mut teams = Vec::new();
    for w in who {
        let w = w.trim_start_matches('@');
        match w.split_once('/') {
            Some((_, team)) => teams.push(team.to_string()),
            None => people.push(w.to_string()),
        }
    }
    (people, teams)
}

/// GitHub starts every log line with a timestamp ("2026-12-01T10:00:00.1234567Z ");
/// drop it so the log reads like the terminal output it was.
pub fn strip_timestamps(log: &str) -> String {
    log.lines()
        .map(|l| {
            let b = l.as_bytes();
            let stamped = b.len() > 20
                && b[4] == b'-'
                && b[10] == b'T'
                && l.find("Z ").is_some_and(|i| i < 40);
            if stamped {
                &l[l.find("Z ").unwrap() + 2..]
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A workflow run's or job's state in our words, from GitHub's `status` and
/// `conclusion`.
pub fn run_status(status: Option<&str>, conclusion: Option<&str>) -> String {
    match status {
        Some("completed") => match conclusion {
            Some("success" | "neutral") => "success",
            Some("failure" | "timed_out" | "startup_failure") => "failure",
            Some("cancelled") => "cancelled",
            Some("skipped" | "stale") => "skipped",
            Some("action_required") => "pending",
            _ => "success",
        },
        Some("in_progress") => "running",
        _ => "pending",
    }
    .to_string()
}

fn str_at<'a>(v: &'a Value, ptr: &str) -> Option<&'a str> {
    v.pointer(ptr).and_then(Value::as_str)
}

/// `/actions/runs` → runs.
pub fn parse_runs(v: &Value) -> Vec<super::CiRun> {
    v.get("workflow_runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|r| {
            let status = run_status(str_at(r, "/status"), str_at(r, "/conclusion"));
            let done = status != "running" && status != "pending";
            super::CiRun {
                id: r.get("id").and_then(Value::as_u64).unwrap_or(0).to_string(),
                number: r.get("run_number").and_then(Value::as_u64),
                name: str_at(r, "/name").unwrap_or("Workflow").to_string(),
                title: str_at(r, "/display_title")
                    .or_else(|| str_at(r, "/head_commit/message"))
                    .unwrap_or_default()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string(),
                status,
                branch: str_at(r, "/head_branch").map(str::to_string),
                sha: str_at(r, "/head_sha").unwrap_or_default().to_string(),
                event: str_at(r, "/event").map(str::to_string),
                actor: str_at(r, "/actor/login").map(str::to_string),
                url: str_at(r, "/html_url").map(str::to_string),
                created_at: str_at(r, "/created_at").unwrap_or_default().to_string(),
                duration_secs: super::duration_between(
                    str_at(r, "/run_started_at").or_else(|| str_at(r, "/created_at")),
                    if done { str_at(r, "/updated_at") } else { None },
                ),
            }
        })
        .collect()
}

/// `/actions/runs/{id}/jobs` → jobs with their steps.
pub fn parse_jobs(v: &Value) -> Vec<super::CiJob> {
    v.get("jobs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|j| {
            let status = run_status(str_at(j, "/status"), str_at(j, "/conclusion"));
            super::CiJob {
                id: j.get("id").and_then(Value::as_u64).unwrap_or(0).to_string(),
                name: str_at(j, "/name").unwrap_or("job").to_string(),
                stage: None,
                status,
                url: str_at(j, "/html_url").map(str::to_string),
                duration_secs: str_at(j, "/started_at").and_then(|start| {
                    super::duration_between(Some(start), str_at(j, "/completed_at"))
                }),
                steps: j
                    .get("steps")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|st| super::CiStep {
                        number: st.get("number").and_then(Value::as_u64).unwrap_or(0),
                        name: str_at(st, "/name").unwrap_or_default().to_string(),
                        status: run_status(str_at(st, "/status"), str_at(st, "/conclusion")),
                    })
                    .collect(),
            }
        })
        .collect()
}

impl GithubProvider {
    fn graphql_url(&self) -> String {
        match self.api_base.strip_suffix("/v3") {
            Some(base) => format!("{base}/graphql"),
            None => format!("{}/graphql", self.api_base),
        }
    }

    async fn graphql(&self, query: &str, variables: Value) -> Result<Value, CommitmentError> {
        let client = http_client()?;
        let req = self
            .auth(client.post(self.graphql_url()))
            .json(&serde_json::json!({ "query": query, "variables": variables }));
        let v = get_json(req).await?;
        if let Some(err) = v.pointer("/errors/0/message").and_then(Value::as_str) {
            return Err(CommitmentError::Network(format!("GitHub: {err}")));
        }
        Ok(v)
    }

    /// Both [`MY_PULLS_SEARCHES`], every page; a pull request both yours and
    /// asking for your review counts as yours.
    async fn search_my_pulls(&self) -> Result<Vec<MyOpenPull>, CommitmentError> {
        let mut out: Vec<MyOpenPull> = Vec::new();
        for (role, q) in MY_PULLS_SEARCHES {
            let mut after: Option<String> = None;
            for _ in 0..super::MAX_PR_PAGES {
                let v = self
                    .graphql(
                        &format!("{MY_PULLS_SEARCH_QUERY}{PULL_FIELDS}"),
                        serde_json::json!({ "q": q, "n": 100, "after": after }),
                    )
                    .await?;
                let (items, next) = parse_my_pulls_page(v.pointer("/data/search"));
                for (repo, pr) in items {
                    if !out
                        .iter()
                        .any(|m| m.repo == repo && m.pr.number == pr.number)
                    {
                        out.push(MyOpenPull { repo, role, pr });
                    }
                }
                match next {
                    Some(n) => after = Some(n),
                    None => break,
                }
            }
        }
        Ok(out)
    }

    /// The pull request's GraphQL id (for mutations).
    async fn pr_node_id(&self, number: u64) -> Result<String, CommitmentError> {
        let client = http_client()?;
        let pr =
            get_json(self.auth(client.get(self.repo_url(&format!("/pulls/{number}"))))).await?;
        pr.get("node_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| CommitmentError::Network("GitHub: no pull request id".into()))
    }

    /// Preview deployments for a commit (environment + its live URL).
    async fn deployments(&self, sha: &str) -> Vec<super::Deployment> {
        let Ok(client) = http_client() else {
            return Vec::new();
        };
        let url = self.repo_url(&format!("/deployments?sha={sha}&per_page=5"));
        let Ok(list) = get_json(self.auth(client.get(url))).await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for d in list.as_array().into_iter().flatten() {
            let (Some(id), Some(env)) = (
                d.get("id").and_then(Value::as_u64),
                d.get("environment").and_then(Value::as_str),
            ) else {
                continue;
            };
            let url = self.repo_url(&format!("/deployments/{id}/statuses?per_page=1"));
            if let Ok(st) = get_json(self.auth(client.get(url))).await {
                if let Some(link) = st
                    .pointer("/0/environment_url")
                    .and_then(Value::as_str)
                    .filter(|u| !u.is_empty())
                {
                    if !out.iter().any(|x: &super::Deployment| x.environment == env) {
                        out.push(super::Deployment {
                            environment: env.to_string(),
                            url: link.to_string(),
                        });
                    }
                }
            }
        }
        out
    }
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value, CommitmentError> {
    Ok(get_json_page(req).await?.0)
}

/// [`get_json`], with the next page's URL from the `Link` header.
async fn get_json_page(
    req: reqwest::RequestBuilder,
) -> Result<(Value, Option<String>), CommitmentError> {
    let (client, req) = req.build_split();
    let mut req = req.map_err(|e| CommitmentError::Network(e.to_string()))?;
    // A GET asked before is asked again conditionally: a 304 (no change)
    // costs nothing against the rate limit, and the copy kept is used.
    let key = (req.method() == reqwest::Method::GET).then(|| etag_cache::key(&req));
    let cached = key.and_then(etag_cache::get);
    if let Some((etag, _, _)) = &cached {
        if let Ok(v) = reqwest::header::HeaderValue::from_str(etag) {
            req.headers_mut().insert(reqwest::header::IF_NONE_MATCH, v);
        }
    }
    let resp = client
        .execute(req)
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        if let Some((_, v, next)) = cached {
            return Ok((v, next));
        }
    }
    if let Some(limited) = super::rate_limit(&resp) {
        return Err(limited);
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(CommitmentError::Network(format!(
            "GitHub API {status}: {text}"
        )));
    }
    let next = super::next_link(
        resp.headers()
            .get(reqwest::header::LINK)
            .and_then(|v| v.to_str().ok()),
    );
    let etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let v = resp
        .json::<Value>()
        .await
        .map_err(|e| CommitmentError::Network(e.to_string()))?;
    if let (Some(key), Some(etag)) = (key, etag) {
        etag_cache::put(key, etag, v.clone(), next.clone());
    }
    Ok((v, next))
}

/// The last answer to each GitHub GET that came with an ETag, so the next
/// asking can be conditional. Keyed by the URL and (a hash of) the token, so
/// one account never sees another's copy; the oldest go past a few hundred.
mod etag_cache {
    use serde_json::Value;
    use std::collections::{HashMap, VecDeque};
    use std::hash::{Hash, Hasher};
    use std::sync::Mutex;

    const MAX: usize = 300;

    type Entry = (String, Value, Option<String>);

    #[derive(Default)]
    struct Cache {
        entries: HashMap<u64, Entry>,
        order: VecDeque<u64>,
    }

    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

    pub fn key(req: &reqwest::Request) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        req.url().as_str().hash(&mut h);
        req.headers()
            .get(reqwest::header::AUTHORIZATION)
            .map(|v| v.as_bytes())
            .hash(&mut h);
        req.headers()
            .get(reqwest::header::ACCEPT)
            .map(|v| v.as_bytes())
            .hash(&mut h);
        h.finish()
    }

    /// The ETag, body and next-page link kept for `key`.
    pub fn get(key: u64) -> Option<Entry> {
        CACHE.lock().ok()?.as_ref()?.entries.get(&key).cloned()
    }

    pub fn put(key: u64, etag: String, body: Value, next: Option<String>) {
        let Ok(mut guard) = CACHE.lock() else { return };
        let cache = guard.get_or_insert_with(Cache::default);
        if cache.entries.insert(key, (etag, body, next)).is_none() {
            cache.order.push_back(key);
        }
        while cache.order.len() > MAX {
            if let Some(old) = cache.order.pop_front() {
                cache.entries.remove(&old);
            }
        }
    }
}

#[async_trait]
impl ForgeProvider for GithubProvider {
    async fn fetch_image(&self, url: &str) -> Result<super::FetchedImage, CommitmentError> {
        if !url.starts_with("https://") {
            return Err(CommitmentError::Refused(format!(
                "Can't load the image at {url}."
            )));
        }
        // Attachments on private repositories need the token; a redirect to
        // the storage host drops it again (reqwest strips it across hosts).
        let req = http_client()?.get(url);
        let req = if image_needs_token(&self.api_base, url) {
            req.header("Authorization", format!("Bearer {}", self.token))
        } else {
            req
        };
        super::download_image(req).await
    }

    async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
        // Every open one, page by page: a list cut at one page makes the
        // oldest look closed to the notifier each time a new one opens.
        let client = http_client()?;
        let mut url = Some(self.repo_url("/pulls?state=open&per_page=100"));
        let mut out = Vec::new();
        for _ in 0..super::MAX_PR_PAGES {
            let Some(u) = url.take() else { break };
            let (v, next) = get_json_page(self.auth(client.get(u))).await?;
            out.extend(v.as_array().into_iter().flatten().map(parse_pull));
            url = next;
        }
        Ok(out)
    }

    async fn poll_open_pulls(&self, me: &str) -> Option<Result<Vec<PolledPull>, CommitmentError>> {
        let mut out = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..super::MAX_PR_PAGES {
            let v = match self
                .graphql(
                    &format!("{POLL_QUERY}{PULL_FIELDS}"),
                    serde_json::json!({ "owner": self.owner, "repo": self.repo, "after": after }),
                )
                .await
            {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            let (items, next) = parse_poll_page(v.pointer("/data/repository/pullRequests"), me);
            out.extend(items);
            match next {
                Some(n) => after = Some(n),
                None => break,
            }
        }
        Some(Ok(out))
    }

    async fn my_open_pull_requests(&self) -> Option<Result<Vec<MyOpenPull>, CommitmentError>> {
        Some(self.search_my_pulls().await)
    }

    async fn list_pull_requests_in(
        &self,
        state: &str,
    ) -> Result<Vec<PullRequest>, CommitmentError> {
        if state == "open" {
            return self.list_pull_requests().await;
        }
        let client = http_client()?;
        let url = self.repo_url("/pulls?state=closed&sort=updated&direction=desc&per_page=50");
        let v = get_json(self.auth(client.get(url))).await?;
        Ok(v.as_array()
            .map(|arr| {
                arr.iter()
                    .map(parse_pull)
                    .filter(|p| p.state == state)
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn list_pull_request_page(
        &self,
        state: &str,
        query: &str,
        cursor: Option<&str>,
    ) -> Result<PullRequestPage, CommitmentError> {
        if query.trim().is_empty() {
            let states = match state {
                "merged" => "MERGED",
                "closed" => "CLOSED",
                _ => "OPEN",
            };
            let v = self
                .graphql(
                    &format!("{PULLS_PAGE_QUERY}{PULL_FIELDS}"),
                    serde_json::json!({
                        "owner": self.owner, "repo": self.repo, "states": [states],
                        "n": PR_PAGE_SIZE, "after": cursor,
                    }),
                )
                .await?;
            return Ok(parse_pull_page(v.pointer("/data/repository/pullRequests")));
        }
        let v = self
            .graphql(
                &format!("{PULLS_SEARCH_QUERY}{PULL_FIELDS}"),
                serde_json::json!({
                    "q": search_terms(&self.owner, &self.repo, state, query),
                    "n": PR_PAGE_SIZE, "after": cursor,
                }),
            )
            .await?;
        Ok(parse_pull_page(v.pointer("/data/search")))
    }

    async fn pr_details(&self, number: u64) -> Result<super::PrDetails, CommitmentError> {
        let v = self
            .graphql(
                DETAILS_QUERY,
                serde_json::json!({ "owner": self.owner, "repo": self.repo, "n": number }),
            )
            .await?;
        let mut d = parse_details(&v);
        let pr = v.pointer("/data/repository/pullRequest");
        let head = pr.and_then(|p| p.get("headRefOid")).and_then(Value::as_str);
        let base = pr
            .and_then(|p| p.get("baseRefName"))
            .and_then(Value::as_str);
        if let (Some(head), Some(base)) = (head, base) {
            let client = http_client()?;
            let url = self.repo_url(&format!("/compare/{base}...{head}"));
            if let Ok(cmp) = get_json(self.auth(client.get(url))).await {
                d.behind_by = cmp.get("behind_by").and_then(Value::as_u64);
            }
            d.deployments = self.deployments(head).await;
        }
        Ok(d)
    }

    async fn resolve_thread(
        &self,
        _number: u64,
        thread_id: &str,
        resolved: bool,
    ) -> Result<(), CommitmentError> {
        let m = if resolved {
            "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{id}}}"
        } else {
            "mutation($id:ID!){unresolveReviewThread(input:{threadId:$id}){thread{id}}}"
        };
        self.graphql(m, serde_json::json!({ "id": thread_id }))
            .await
            .map(|_| ())
    }

    async fn reply_to_thread(
        &self,
        _number: u64,
        thread_id: &str,
        body: &str,
    ) -> Result<(), CommitmentError> {
        let m = "mutation($id:ID!,$body:String!){addPullRequestReviewThreadReply(input:{pullRequestReviewThreadId:$id,body:$body}){comment{id}}}";
        self.graphql(m, serde_json::json!({ "id": thread_id, "body": body }))
            .await
            .map(|_| ())
    }

    async fn request_review(&self, number: u64, who: &[String]) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}/requested_reviewers"));
        let (reviewers, teams) = split_reviewers(who);
        let req = self
            .auth(client.post(url))
            .json(&serde_json::json!({ "reviewers": reviewers, "team_reviewers": teams }));
        get_json(req).await.map(|_| ())
    }

    async fn submit_review(
        &self,
        number: u64,
        verdict: super::ReviewVerdict,
        body: &str,
    ) -> Result<(), CommitmentError> {
        use super::ReviewVerdict::*;
        if verdict != Approve && body.trim().is_empty() {
            return Err(CommitmentError::Refused(
                "Say what needs changing: GitHub needs a comment with that review.".into(),
            ));
        }
        let event = match verdict {
            Approve => "APPROVE",
            RequestChanges => "REQUEST_CHANGES",
            Comment => "COMMENT",
        };
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}/reviews"));
        let req = self
            .auth(client.post(url))
            .json(&serde_json::json!({ "event": event, "body": body }));
        get_json(req).await.map(|_| ())
    }

    async fn set_open(&self, number: u64, open: bool) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}"));
        let state = if open { "open" } else { "closed" };
        let req = self
            .auth(client.patch(url))
            .json(&serde_json::json!({ "state": state }));
        get_json(req).await.map(|_| ())
    }

    async fn mark_ready(&self, number: u64) -> Result<(), CommitmentError> {
        let id = self.pr_node_id(number).await?;
        let m = "mutation($id:ID!){markPullRequestReadyForReview(input:{pullRequestId:$id}){pullRequest{id}}}";
        self.graphql(m, serde_json::json!({ "id": id }))
            .await
            .map(|_| ())
    }

    async fn set_auto_merge(
        &self,
        number: u64,
        method: MergeMethod,
        on: bool,
    ) -> Result<(), CommitmentError> {
        let id = self.pr_node_id(number).await?;
        if !on {
            let m = "mutation($id:ID!){disablePullRequestAutoMerge(input:{pullRequestId:$id}){pullRequest{id}}}";
            return self
                .graphql(m, serde_json::json!({ "id": id }))
                .await
                .map(|_| ());
        }
        let method = match method {
            MergeMethod::Merge => "MERGE",
            MergeMethod::Squash => "SQUASH",
            MergeMethod::Rebase => "REBASE",
        };
        let m = "mutation($id:ID!,$m:PullRequestMergeMethod!){enablePullRequestAutoMerge(input:{pullRequestId:$id,mergeMethod:$m}){pullRequest{id}}}";
        self.graphql(m, serde_json::json!({ "id": id, "m": method }))
            .await
            .map(|_| ())
    }

    async fn rerun_failed_checks(
        &self,
        number: u64,
        _head_ref: &str,
    ) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let pr =
            get_json(self.auth(client.get(self.repo_url(&format!("/pulls/{number}"))))).await?;
        let sha = pr
            .pointer("/head/sha")
            .and_then(Value::as_str)
            .ok_or_else(|| CommitmentError::Network("GitHub: no head commit".into()))?;
        let url = self.repo_url(&format!("/actions/runs?head_sha={sha}&per_page=50"));
        let runs = get_json(self.auth(client.get(url))).await?;
        let failed: Vec<u64> = runs
            .get("workflow_runs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| {
                matches!(
                    r.get("conclusion").and_then(Value::as_str),
                    Some("failure" | "timed_out" | "cancelled")
                )
            })
            .filter_map(|r| r.get("id").and_then(Value::as_u64))
            .collect();
        if failed.is_empty() {
            return Err(CommitmentError::Refused(
                "There are no failed GitHub Actions runs to re-run.".into(),
            ));
        }
        for id in failed {
            let url = self.repo_url(&format!("/actions/runs/{id}/rerun-failed-jobs"));
            let resp = self
                .auth(client.post(url))
                .send()
                .await
                .map_err(|e| CommitmentError::Network(e.to_string()))?;
            if !resp.status().is_success() {
                let status = resp.status();
                return Err(CommitmentError::Network(format!(
                    "GitHub API {status}: couldn't re-run the checks"
                )));
            }
        }
        Ok(())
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

    async fn list_ci_runs(
        &self,
        branch: Option<&str>,
    ) -> Result<Vec<super::CiRun>, CommitmentError> {
        let client = http_client()?;
        let mut req = self
            .auth(client.get(self.repo_url("/actions/runs")))
            .query(&[("per_page", "30")]);
        if let Some(b) = branch {
            req = req.query(&[("branch", b)]);
        }
        Ok(parse_runs(&get_json(req).await?))
    }

    async fn list_ci_jobs(&self, run_id: &str) -> Result<Vec<super::CiJob>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/actions/runs/{run_id}/jobs?per_page=100"));
        Ok(parse_jobs(&get_json(self.auth(client.get(url))).await?))
    }

    async fn get_ci_job_log(&self, job_id: &str) -> Result<String, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/actions/jobs/{job_id}/logs"));
        // GitHub answers with a redirect to a short-lived download link.
        let resp = self
            .auth(client.get(url))
            .send()
            .await
            .map_err(|e| CommitmentError::Network(e.to_string()))?;
        let status = resp.status();
        if status.as_u16() == 404 || status.as_u16() == 410 {
            return Err(CommitmentError::Refused(
                "GitHub has no log for this job (it hasn't started, or the log has expired)."
                    .into(),
            ));
        }
        if !status.is_success() {
            return Err(CommitmentError::Network(format!(
                "GitHub API {status}: couldn't fetch the log"
            )));
        }
        // Only its end, and never the whole of a log hundreds of MB long.
        let (text, cut) = super::read_tail(resp, super::MAX_LOG_BYTES).await?;
        let log = super::clean_log(&strip_timestamps(&text));
        Ok(if cut {
            super::log_cut_note("GitHub") + &log
        } else {
            log
        })
    }

    async fn rerun_ci_run(&self, run_id: &str, failed_only: bool) -> Result<(), CommitmentError> {
        let client = http_client()?;
        let what = if failed_only {
            "rerun-failed-jobs"
        } else {
            "rerun"
        };
        let url = self.repo_url(&format!("/actions/runs/{run_id}/{what}"));
        let resp = self
            .auth(client.post(url))
            .send()
            .await
            .map_err(|e| CommitmentError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string))
                .unwrap_or(text);
            return Err(CommitmentError::Network(format!(
                "GitHub API {status}: {msg}"
            )));
        }
        Ok(())
    }

    async fn get_ci_status(&self, git_ref: &str) -> Result<CiStatus, CommitmentError> {
        let client = http_client()?;
        // A branch name may hold `#`, `?` or `%`: escaped as one path segment.
        let r = super::encode_segment(git_ref);
        let combined = get_json(
            self.auth(client.get(self.repo_url(&format!("/commits/{r}/status?per_page=100")))),
        )
        .await?;
        // Every page of check runs: a failing one past the first 30 is still
        // a failure.
        let mut runs: Vec<Value> = Vec::new();
        let mut url = Some(self.repo_url(&format!("/commits/{r}/check-runs?per_page=100")));
        let mut pages = 0;
        while let Some(u) = url.take() {
            let Ok((page, next)) = get_json_page(self.auth(client.get(u))).await else {
                break;
            };
            if let Some(a) = page.get("check_runs").and_then(Value::as_array) {
                runs.extend(a.iter().cloned());
            }
            pages += 1;
            if pages < super::MAX_PR_PAGES {
                url = next;
            }
        }
        let check_runs = serde_json::json!({ "check_runs": runs });
        Ok(parse_ci(&combined, &check_runs))
    }

    async fn list_reviews(&self, number: u64) -> Result<Vec<super::Review>, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url(&format!("/pulls/{number}/reviews?per_page=100"));
        Ok(parse_reviews(&get_json(self.auth(client.get(url))).await?))
    }

    async fn list_comments(&self, number: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
        let client = http_client()?;
        // Every page: one page (30) would stop the count, and the thread.
        let mut url = Some(self.repo_url(&format!("/issues/{number}/comments?per_page=100")));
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
                    .map(|c| ReviewComment {
                        system: false,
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
        draft: bool,
    ) -> Result<PullRequest, CommitmentError> {
        let client = http_client()?;
        let url = self.repo_url("/pulls");
        let req = self.auth(client.post(url)).json(&serde_json::json!({
            "title": title,
            "body": body,
            "head": source,
            "base": target,
            "draft": draft,
        }));
        let v = get_json(req).await?;
        Ok(parse_pull(&v))
    }
}

/// Whether an image at `url` belongs to the same GitHub as `api_base`, so the
/// account's token may go with the request. github.com and its
/// githubusercontent.com hosts count only for a github.com account: a GitHub
/// Enterprise token must never be sent to public GitHub. For an Enterprise
/// server, only its own host and its subdomains (media., raw., ...) count.
fn image_needs_token(api_base: &str, url: &str) -> bool {
    fn host_of(u: &str) -> Option<String> {
        let rest = u.strip_prefix("https://")?;
        let authority = rest.split(['/', '?', '#']).next()?;
        // Drop any userinfo and port, so `github.com@evil.com` can't pass.
        let host = authority.rsplit('@').next()?;
        let host = host.split(':').next()?;
        (!host.is_empty()).then(|| host.to_ascii_lowercase())
    }
    let (Some(host), Some(api_host)) = (host_of(url), host_of(api_base)) else {
        return false;
    };
    if api_host == "api.github.com" {
        return host == "github.com"
            || host == "api.github.com"
            || host.ends_with(".githubusercontent.com");
    }
    let server = api_host.strip_prefix("api.").unwrap_or(&api_host);
    host == api_host || host == server || host.ends_with(&format!(".{server}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn image_token_stays_with_its_own_github() {
        let dotcom = "https://api.github.com";
        assert!(super::image_needs_token(
            dotcom,
            "https://github.com/user-attachments/assets/x"
        ));
        assert!(super::image_needs_token(
            dotcom,
            "https://raw.githubusercontent.com/o/r/x.png"
        ));
        assert!(!super::image_needs_token(
            dotcom,
            "https://example.com/x.png"
        ));
        assert!(!super::image_needs_token(
            dotcom,
            "https://github.com@evil.com/x.png"
        ));

        let ghe = "https://ghe.corp.com/api/v3";
        assert!(super::image_needs_token(
            ghe,
            "https://ghe.corp.com/o/r/assets/x"
        ));
        assert!(super::image_needs_token(
            ghe,
            "https://media.ghe.corp.com/user/1/x.png"
        ));
        assert!(super::image_needs_token(
            ghe,
            "https://raw.ghe.corp.com/o/r/x.png"
        ));
        assert!(!super::image_needs_token(
            ghe,
            "https://raw.githubusercontent.com/o/r/x.png"
        ));
        assert!(!super::image_needs_token(
            ghe,
            "https://github.com/user-attachments/assets/x"
        ));
        assert!(!super::image_needs_token(
            ghe,
            "https://evilghe.corp.com/x.png"
        ));
    }

    use super::*;

    #[test]
    fn search_terms_ask_for_this_repos_prs_in_the_state() {
        assert_eq!(
            search_terms("o", "r", "merged", " login "),
            "repo:o/r is:pr is:merged sort:updated-desc login"
        );
        assert!(search_terms("o", "r", "closed", "x").contains("is:closed is:unmerged"));
    }

    #[test]
    fn a_page_of_graphql_pulls_parses_with_its_next_cursor() {
        let conn = serde_json::json!({
            "pageInfo": { "hasNextPage": true, "endCursor": "abc" },
            "nodes": [
                {
                    "number": 7, "title": "Fix login", "state": "MERGED", "isDraft": false,
                    "url": "https://github.com/o/r/pull/7", "body": "b",
                    "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
                    "author": { "login": "octocat" },
                    "headRefName": "fix/login", "baseRefName": "main",
                    "labels": { "nodes": [{ "name": "bug" }] },
                    "comments": { "totalCount": 3 }
                },
                // An issue in a search result: skipped.
                { "number": 8, "title": "An issue" }
            ]
        });
        let page = parse_pull_page(Some(&conn));
        assert_eq!(page.next.as_deref(), Some("abc"));
        assert_eq!(page.items.len(), 1);
        let pr = &page.items[0];
        assert_eq!(pr.number, 7);
        assert_eq!(pr.state, "merged");
        assert_eq!(pr.author, "octocat");
        assert_eq!(pr.source_branch, "fix/login");
        assert_eq!(pr.labels, vec!["bug".to_string()]);
        assert_eq!(pr.comment_count, Some(3));

        let last = serde_json::json!({ "pageInfo": { "hasNextPage": false, "endCursor": "z" }, "nodes": [] });
        assert_eq!(parse_pull_page(Some(&last)).next, None);
        assert_eq!(parse_pull_page(None), PullRequestPage::default());
    }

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
    fn parses_workflow_runs_and_jobs() {
        let runs = serde_json::json!({ "workflow_runs": [
            { "id": 11, "run_number": 42, "name": "CI", "display_title": "Fix cart\n\nbody",
              "status": "completed", "conclusion": "failure", "head_branch": "fix/cart",
              "head_sha": "abc", "event": "push", "actor": { "login": "ada" },
              "html_url": "https://github.com/o/r/actions/runs/11",
              "created_at": "2026-12-01T10:00:00Z", "run_started_at": "2026-12-01T10:00:00Z",
              "updated_at": "2026-12-01T10:03:20Z" },
            { "id": 12, "name": "Deploy", "status": "in_progress", "conclusion": null,
              "head_sha": "def", "created_at": "2026-12-01T10:00:00Z" }
        ]});
        let r = parse_runs(&runs);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].id, "11");
        assert_eq!(r[0].number, Some(42));
        assert_eq!(r[0].title, "Fix cart");
        assert_eq!(r[0].status, "failure");
        assert_eq!(r[0].branch.as_deref(), Some("fix/cart"));
        assert_eq!(r[0].actor.as_deref(), Some("ada"));
        assert_eq!(r[0].duration_secs, Some(200));
        assert_eq!(r[1].status, "running");

        let jobs = serde_json::json!({ "jobs": [
            { "id": 7, "name": "test", "status": "completed", "conclusion": "failure",
              "started_at": "2026-12-01T10:00:00Z", "completed_at": "2026-12-01T10:01:00Z",
              "steps": [
                { "number": 1, "name": "Checkout", "status": "completed", "conclusion": "success" },
                { "number": 2, "name": "Run tests", "status": "completed", "conclusion": "failure" },
                { "number": 3, "name": "Upload", "status": "completed", "conclusion": "skipped" }
              ] },
            { "id": 8, "name": "lint", "status": "queued", "conclusion": null, "steps": [] }
        ]});
        let j = parse_jobs(&jobs);
        assert_eq!(j[0].id, "7");
        assert_eq!(j[0].duration_secs, Some(60));
        assert_eq!(
            j[0].steps
                .iter()
                .map(|s| s.status.as_str())
                .collect::<Vec<_>>(),
            ["success", "failure", "skipped"]
        );
        assert_eq!(j[1].status, "pending");
        assert_eq!(j[1].duration_secs, None);
    }

    #[test]
    fn log_timestamps_are_dropped() {
        let log = "2026-12-01T10:00:00.1234567Z ##[group]Run npm test\n2026-12-01T10:00:01.0000000Z ok\nplain";
        assert_eq!(strip_timestamps(log), "##[group]Run npm test\nok\nplain");
    }

    /// Serve `pages` (JSON bodies, each with a Link to the next) over HTTP on
    /// localhost, one request at a time.
    async fn serve_pages(pages: Vec<String>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let link_base = base.clone();
        tokio::spawn(async move {
            for (i, body) in pages.iter().enumerate() {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let link = if i + 1 < pages.len() {
                    format!(
                        "Link: <{link_base}/repos/o/r/pulls?page={}>; rel=\"next\", <{link_base}/x>; rel=\"last\"\r\n",
                        i + 2
                    )
                } else {
                    String::new()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{link}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        });
        base
    }

    fn pr_json(n: u64) -> serde_json::Value {
        serde_json::json!({
            "number": n, "title": format!("PR {n}"), "state": "open",
            "html_url": "", "user": {"login": "me"},
            "head": {"ref": format!("b{n}"), "sha": "abc"}, "base": {"ref": "main"}
        })
    }

    #[tokio::test]
    async fn open_pull_requests_follow_every_page() {
        let page1 = serde_json::Value::Array((1..=100).map(pr_json).collect()).to_string();
        let page2 = serde_json::Value::Array((101..=130).map(pr_json).collect()).to_string();
        let base = serve_pages(vec![page1, page2]).await;
        let gh = GithubProvider {
            api_base: base,
            owner: "o".into(),
            repo: "r".into(),
            token: "t".into(),
        };
        let prs = gh.list_pull_requests().await.unwrap();
        assert_eq!(prs.len(), 130);
        assert_eq!(prs.last().unwrap().number, 130);
    }

    fn search_node(n: u64, repo: &str) -> serde_json::Value {
        serde_json::json!({
            "number": n, "title": format!("PR {n}"), "state": "OPEN", "isDraft": false,
            "url": "", "author": { "login": "me" }, "headRefName": format!("b{n}"),
            "baseRefName": "main", "repository": { "nameWithOwner": repo }
        })
    }

    fn search_page(nodes: Vec<serde_json::Value>, next: Option<&str>) -> String {
        serde_json::json!({ "data": { "search": {
            "pageInfo": { "hasNextPage": next.is_some(), "endCursor": next },
            "nodes": nodes,
        } } })
        .to_string()
    }

    #[tokio::test]
    async fn my_pull_requests_come_from_two_searches_across_every_repository() {
        let base = serve_pages(vec![
            // Yours, over two pages, in two repositories.
            search_page(
                vec![search_node(1, "Acme/Web"), search_node(2, "acme/api")],
                Some("c1"),
            ),
            search_page(vec![search_node(3, "acme/web")], None),
            // Asking for your review; #1 again (also yours) counts once, as yours.
            search_page(
                vec![
                    search_node(9, "acme/web"),
                    search_node(1, "acme/web"),
                    serde_json::json!({ "number": 5, "title": "An issue" }),
                ],
                None,
            ),
        ])
        .await;
        let gh = GithubProvider {
            api_base: base,
            owner: "acme".into(),
            repo: "web".into(),
            token: "t".into(),
        };
        let found = gh.my_open_pull_requests().await.unwrap().unwrap();
        let got: Vec<_> = found
            .iter()
            .map(|m| (m.repo.as_str(), m.pr.number, m.role))
            .collect();
        assert_eq!(
            got,
            vec![
                ("acme/web", 1, "author"),
                ("acme/api", 2, "author"),
                ("acme/web", 3, "author"),
                ("acme/web", 9, "reviewer"),
            ]
        );
    }

    #[tokio::test]
    async fn a_repeated_get_is_conditional_and_a_304_reuses_the_copy() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (tx, mut seen) = tokio::sync::mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            let body = serde_json::Value::Array(vec![pr_json(1), pr_json(2)]).to_string();
            for i in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap();
                tx.send(String::from_utf8_lossy(&buf[..n]).to_lowercase())
                    .unwrap();
                let resp = if i == 0 {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n"
                        .to_string()
                };
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        });
        let gh = GithubProvider {
            api_base: base,
            owner: "o".into(),
            repo: "etag".into(),
            token: "t".into(),
        };
        let first = gh.list_pull_requests().await.unwrap();
        assert!(!seen.recv().await.unwrap().contains("if-none-match"));
        let second = gh.list_pull_requests().await.unwrap();
        assert!(seen.recv().await.unwrap().contains("if-none-match: \"v1\""));
        assert_eq!(first, second);
        assert_eq!(second.len(), 2);
    }

    #[test]
    fn a_poll_page_reads_checks_and_counts_others_comments() {
        let node = |n: u64, rollup: serde_json::Value, total: u64, authors: &[&str]| {
            let mut v = search_node(n, "o/r");
            v["commits"] =
                serde_json::json!({ "nodes": [{ "commit": { "statusCheckRollup": rollup } }] });
            v["recent"] = serde_json::json!({
                "totalCount": total,
                "nodes": authors.iter().map(|a| serde_json::json!({ "author": { "login": a } })).collect::<Vec<_>>(),
            });
            v
        };
        let conn = serde_json::json!({
            "pageInfo": { "hasNextPage": true, "endCursor": "c2" },
            "nodes": [
                node(1, serde_json::json!({ "state": "FAILURE" }), 3, &["Me", "ana", "bob"]),
                // 120 in all: the 20 older than the last 100 count as others'.
                node(2, serde_json::json!({ "state": "PENDING" }), 120, &["me"; 100]),
                node(3, serde_json::Value::Null, 0, &[]),
            ],
        });
        let (items, next) = parse_poll_page(Some(&conn), "me");
        assert_eq!(next.as_deref(), Some("c2"));
        let got: Vec<_> = items
            .iter()
            .map(|p| (p.pr.number, p.ci_state.as_str(), p.others_comments))
            .collect();
        assert_eq!(
            got,
            vec![(1, "failure", 2), (2, "pending", 20), (3, "none", 0)]
        );
    }

    #[tokio::test]
    async fn ci_status_reads_every_page_of_check_runs() {
        let run = |name: String, conclusion: &str| serde_json::json!({"name": name, "status": "completed", "conclusion": conclusion});
        let page1 = serde_json::json!({
            "check_runs": (0..100).map(|i| run(format!("ok {i}"), "success")).collect::<Vec<_>>()
        });
        let page2 = serde_json::json!({ "check_runs": [run("late".into(), "failure")] });
        let base = serve_pages(vec![
            serde_json::json!({"statuses": []}).to_string(),
            page1.to_string(),
            page2.to_string(),
        ])
        .await;
        let gh = GithubProvider {
            api_base: base,
            owner: "o".into(),
            repo: "r".into(),
            token: "t".into(),
        };
        let ci = gh.get_ci_status("fix#1").await.unwrap();
        assert_eq!(ci.checks.len(), 101);
        assert_ne!(ci.state, "success");
        assert!(ci.checks.iter().any(|c| c.name == "late"));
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
    fn parse_details_reads_size_threads_and_rules() {
        let v = serde_json::json!({"data": {"repository": {
            "squashMergeAllowed": true, "mergeCommitAllowed": false, "rebaseMergeAllowed": true,
            "pullRequest": {
                "additions": 120, "deletions": 30, "changedFiles": 7, "commits": {"totalCount": 4},
                "mergeable": "CONFLICTING",
                "baseRef": {"branchProtectionRule": {"requiredApprovingReviewCount": 2}},
                "reviewThreads": {"nodes": [
                    {"id": "T1", "isResolved": false, "path": "src/a.ts", "line": 12,
                     "comments": {"nodes": [{"databaseId": 9, "author": {"login": "tom"}, "body": "Rename", "createdAt": "x"}]}},
                    {"id": "T2", "isResolved": true, "path": "b.ts", "line": null, "originalLine": 3,
                     "comments": {"nodes": []}}
                ]}
            }
        }}});
        let d = parse_details(&v);
        assert_eq!(
            (d.additions, d.deletions, d.changed_files, d.commits),
            (Some(120), Some(30), Some(7), Some(4))
        );
        assert_eq!(d.has_conflicts, Some(true));
        assert_eq!(d.required_approvals, Some(2));
        assert_eq!(d.merge_methods, vec!["squash", "rebase"]);
        assert_eq!(d.threads.len(), 2);
        assert_eq!(d.threads[0].comments[0].author, "tom");
        assert_eq!(d.threads[1].line, Some(3));
        assert!(d.threads[1].resolved);
    }

    #[test]
    fn check_runs_carry_summary_and_duration() {
        let runs = serde_json::json!({"check_runs": [{
            "name": "e2e", "conclusion": "failure", "html_url": "u",
            "output": {"title": "checkout.spec: 1 failed"},
            "started_at": "2026-12-01T10:00:00Z", "completed_at": "2026-12-01T10:03:20Z"
        }]});
        let ci = parse_ci(&serde_json::Value::Null, &runs);
        assert_eq!(
            ci.checks[0].summary.as_deref(),
            Some("checkout.spec: 1 failed")
        );
        assert_eq!(ci.checks[0].duration_secs, Some(200));
    }

    #[test]
    fn parse_pull_says_whether_the_branch_is_in_a_fork() {
        let same = serde_json::json!({
            "head": {"ref": "fix", "repo": {"full_name": "acme/app"}},
            "base": {"ref": "main", "repo": {"full_name": "acme/app"}}
        });
        assert_eq!(parse_pull(&same).from_fork, Some(false));
        let fork = serde_json::json!({
            "head": {"ref": "fix", "repo": {"full_name": "someone/app"}},
            "base": {"ref": "main", "repo": {"full_name": "acme/app"}}
        });
        assert_eq!(parse_pull(&fork).from_fork, Some(true));
        let gone = serde_json::json!({
            "head": {"ref": "fix", "repo": null},
            "base": {"ref": "main", "repo": {"full_name": "acme/app"}}
        });
        assert_eq!(parse_pull(&gone).from_fork, Some(true));
        assert_eq!(parse_pull(&serde_json::json!({})).from_fork, None);
        let node = serde_json::json!({"isCrossRepository": false});
        assert_eq!(parse_pull_node(&node).from_fork, Some(false));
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
            summary: None,
            duration_secs: None,
        }];
        assert_eq!(aggregate(&ok), "success");
        let pending = vec![CiCheck {
            name: "a".into(),
            status: "pending".into(),
            url: None,
            summary: None,
            duration_secs: None,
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

    #[test]
    fn teams_go_to_team_reviewers_and_auto_merge_shows_only_where_allowed() {
        let (people, teams) =
            split_reviewers(&["sam".into(), "@acme/web".into(), "acme/api".into()]);
        assert_eq!(people, ["sam"]);
        assert_eq!(teams, ["web", "api"]);

        let on = serde_json::json!({"data":{"repository":{"autoMergeAllowed":true,
            "pullRequest":{"autoMergeRequest":{"enabledAt":"2026-01-01T00:00:00Z"}}}}});
        assert_eq!(parse_details(&on).auto_merge, Some(true));
        let off = serde_json::json!({"data":{"repository":{"autoMergeAllowed":true,
            "pullRequest":{"autoMergeRequest":null}}}});
        assert_eq!(parse_details(&off).auto_merge, Some(false));
        let not_allowed = serde_json::json!({"data":{"repository":{"autoMergeAllowed":false,
            "pullRequest":{}}}});
        assert_eq!(parse_details(&not_allowed).auto_merge, None);
    }
}
