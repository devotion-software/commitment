//! Background poller: periodically fetches forge activity for opted-in repos and
//! dispatches native notifications for changes.

use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use super::{NotificationManager, PrState, RepoSnapshot};
use crate::commands::credentials::AppKeychain;
use crate::credentials::accounts::{self, parse_host, Provider};
use crate::db::ConfigStore;
use crate::forge::{build_provider, detect_provider, parse_slug, ForgeConfig, ForgeProvider};
use crate::git::{remote, RepoRegistry};

/// Event emitted to the frontend when background monitoring sees activity, so
/// the relevant tab can refresh its PR panel.
pub const FORGE_ACTIVITY_EVENT: &str = "forge-activity";

/// Poll interval for background monitoring.
const POLL_INTERVAL: Duration = Duration::from_secs(120);

/// Spawn the background polling loop.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // A short initial delay so startup is not slowed by network calls.
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            poll_once(&app).await;
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    });
}

/// Build a forge provider for a repo path (background variant of the command
/// helper). Returns `None` when there is no forge/account/token.
async fn provider_for(app: &AppHandle, path: &str) -> Option<Box<dyn ForgeProvider>> {
    let registry = app.state::<RepoRegistry>();
    let config = app.state::<ConfigStore>();
    let keychain = app.state::<AppKeychain>();

    let url = registry
        .with_repo(path, |repo| Ok(remote::remote_url(repo, "origin")))
        .ok()
        .flatten()?;
    let provider = detect_provider(&url);
    if provider == Provider::Generic {
        return None;
    }
    let slug = parse_slug(&url)?;
    let host = parse_host(&url).unwrap_or_default();
    let list = config.list_accounts().await.ok()?;
    let account = accounts::resolve(&list, &url, None)?;
    let token = crate::credentials::tokens::access_token(keychain.inner(), account)
        .await
        .ok()??;

    build_provider(ForgeConfig {
        provider,
        host,
        owner: slug.owner,
        repo: slug.repo,
        token,
    })
}

/// Build the current snapshot for a repo from live forge data.
async fn build_snapshot(provider: &dyn ForgeProvider) -> Option<RepoSnapshot> {
    let prs = provider.list_pull_requests().await.ok()?;
    let mut snapshot = RepoSnapshot::new();
    for pr in prs {
        let ci_state = provider
            .get_ci_status(&pr.source_branch)
            .await
            .map(|c| c.state)
            .unwrap_or_else(|_| "none".to_string());
        let comment_count = provider
            .list_comments(pr.number)
            .await
            .map(|c| c.len())
            .unwrap_or(0);
        snapshot.insert(
            pr.number,
            PrState {
                title: pr.title,
                state: pr.state,
                ci_state,
                comment_count,
            },
        );
    }
    Some(snapshot)
}

/// A single polling pass over all opted-in repos.
pub async fn poll_once(app: &AppHandle) {
    let config = app.state::<ConfigStore>();
    let repos = match config.notification_repos().await {
        Ok(r) => r,
        Err(_) => return,
    };
    let manager = app.state::<NotificationManager>();

    for path in repos {
        let Some(provider) = provider_for(app, &path).await else {
            continue;
        };
        let Some(snapshot) = build_snapshot(provider.as_ref()).await else {
            continue;
        };
        let repo_name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
        let notices = manager.observe(&repo_name, snapshot);
        if notices.is_empty() {
            continue;
        }
        for notice in &notices {
            let _ = app
                .notification()
                .builder()
                .title(&notice.title)
                .body(&notice.body)
                .show();
        }
        // Tell the frontend to refresh this repo's PR panel.
        let _ = app.emit(FORGE_ACTIVITY_EVENT, &path);
    }
}
