//! The menu bar (system tray) icon.
//!
//! Beside the icon: the open repository's commits to push and pull on its
//! current branch (`↑2 ↓1`; nothing when up to date). The menu lists the saved
//! repositories, each with its current branch and where it stands against its
//! remote branch; choosing one opens it in the window. The list is rebuilt
//! when the pointer reaches the icon (at most every few seconds), so it's
//! fresh when the menu opens.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use git2::{Repository, StatusOptions};
use serde::Deserialize;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::db::ConfigStore;
use crate::git::status;

pub const TRAY_ID: &str = "commitment-tray";
/// Sent to the frontend with a repository path to open.
pub const TRAY_OPEN_REPO_EVENT: &str = "tray-open-repo";
const REPO_ITEM_PREFIX: &str = "tray-repo:";
/// Repositories listed in the menu.
const MAX_REPOS: i64 = 15;
/// Don't rebuild the menu more often than this.
const REBUILD_EVERY: Duration = Duration::from_secs(5);

/// The repository open in the window, as the frontend last reported it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRepo {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Default)]
pub struct TrayState {
    active: Mutex<Option<ActiveRepo>>,
    last_build: Mutex<Option<Instant>>,
}

/// Where one repository stands, for its menu line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoLine {
    pub branch: Option<String>,
    pub detached: bool,
    pub has_upstream: bool,
    pub ahead: usize,
    pub behind: usize,
    /// Files with uncommitted changes (untracked folders count once).
    pub changes: usize,
}

/// Read a repository's state for the menu. None when it can't be opened
/// (moved or deleted).
pub fn repo_line(path: &str) -> Option<RepoLine> {
    let repo = Repository::open(Path::new(path)).ok()?;
    let (branch, detached) = status::current_branch(&repo).ok()?;
    let (upstream, ahead, behind) = status::upstream_divergence(&repo).unwrap_or((None, 0, 0));
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(false);
    let changes = repo.statuses(Some(&mut opts)).map(|s| s.len()).unwrap_or(0);
    Some(RepoLine {
        branch,
        detached,
        has_upstream: upstream.is_some(),
        ahead,
        behind,
        changes,
    })
}

/// `↑2 ↓1`, or "" when there's nothing to push or pull.
pub fn arrows(ahead: usize, behind: usize) -> String {
    let mut parts = Vec::new();
    if ahead > 0 {
        parts.push(format!("↑{ahead}"));
    }
    if behind > 0 {
        parts.push(format!("↓{behind}"));
    }
    parts.join(" ")
}

/// One repository's menu line: `web — main  ↑2 ↓1 · 3 changed`.
pub fn line_label(name: &str, line: Option<&RepoLine>) -> String {
    let Some(l) = line else {
        return format!("{name} — can't be read (moved?)");
    };
    let branch = match (&l.branch, l.detached) {
        (Some(b), _) => b.clone(),
        (None, true) => "detached".to_string(),
        (None, false) => "no commits yet".to_string(),
    };
    let mut facts = Vec::new();
    let sync = arrows(l.ahead, l.behind);
    if !sync.is_empty() {
        facts.push(sync);
    } else if l.has_upstream {
        facts.push("✓ up to date".to_string());
    } else if l.branch.is_some() {
        facts.push("not published".to_string());
    }
    if l.changes > 0 {
        facts.push(format!("{} changed", l.changes));
    }
    if facts.is_empty() {
        format!("{name} — {branch}")
    } else {
        format!("{name} — {branch}   {}", facts.join(" · "))
    }
}

/// The icon's tooltip for the open repository.
fn tooltip(active: Option<&ActiveRepo>) -> String {
    let Some(a) = active else {
        return "Commitment".to_string();
    };
    let branch = a.branch.as_deref().unwrap_or("detached");
    let state = if a.upstream.is_none() {
        "not on a remote yet".to_string()
    } else if a.ahead == 0 && a.behind == 0 {
        "up to date".to_string()
    } else {
        let mut p = Vec::new();
        if a.ahead > 0 {
            p.push(format!("{} to push", a.ahead));
        }
        if a.behind > 0 {
            p.push(format!("{} to pull", a.behind));
        }
        p.join(", ")
    };
    format!("{} · {branch}: {state}", a.name)
}

/// Create the tray icon. The menu starts minimal and fills in on first hover.
pub fn build(app: &tauri::App) -> tauri::Result<()> {
    app.manage(TrayState::default());
    let fixed = fixed_items(app.handle())?;
    let refs: Vec<&dyn IsMenuItem<Wry>> = fixed.iter().map(|i| i.as_ref()).collect();
    let menu = Menu::with_items(app, &refs)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Commitment")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            let id = event.id().0.as_str();
            if let Some(path) = id.strip_prefix(REPO_ITEM_PREFIX) {
                reveal_main_window(app);
                let _ = app.emit(TRAY_OPEN_REPO_EVENT, path.to_string());
                return;
            }
            match id {
                "tray-show" => reveal_main_window(app),
                "tray-check" => {
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::notifications::poller::poll_once(&handle).await;
                    });
                }
                "tray-quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| match event {
            // The pointer reached the icon: refresh the list before it opens.
            TrayIconEvent::Enter { .. } => schedule_rebuild(tray.app_handle()),
            TrayIconEvent::Click { .. } => schedule_rebuild(tray.app_handle()),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    schedule_rebuild(app.handle());
    Ok(())
}

/// Show, Check for Activity and Quit — the end of every menu.
fn fixed_items(app: &AppHandle) -> tauri::Result<Vec<Box<dyn IsMenuItem<Wry>>>> {
    Ok(vec![
        Box::new(MenuItem::with_id(
            app,
            "tray-show",
            "Show Commitment",
            true,
            None::<&str>,
        )?),
        Box::new(PredefinedMenuItem::separator(app)?),
        Box::new(MenuItem::with_id(
            app,
            "tray-check",
            "Check for Activity",
            true,
            None::<&str>,
        )?),
        Box::new(MenuItem::with_id(
            app,
            "tray-quit",
            "Quit",
            true,
            None::<&str>,
        )?),
    ])
}

/// Rebuild the menu in the background unless it was rebuilt just now.
fn schedule_rebuild(app: &AppHandle) {
    let Some(state) = app.try_state::<TrayState>() else {
        return;
    };
    {
        let mut last = state.last_build.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < REBUILD_EVERY) {
            return;
        }
        *last = Some(Instant::now());
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = rebuild(&app).await {
            eprintln!("tray: couldn't rebuild the menu: {e}");
        }
    });
}

async fn rebuild(app: &AppHandle) -> tauri::Result<()> {
    let Some(config) = app.try_state::<ConfigStore>() else {
        return Ok(());
    };
    let repos = config
        .list_recent_repos(MAX_REPOS)
        .await
        .unwrap_or_default();
    let paths: Vec<(String, String)> = repos.into_iter().map(|r| (r.path, r.name)).collect();
    // Reading each repo's status touches the disk: off the async runtime.
    let lines = tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|(path, name)| {
                let line = repo_line(&path);
                (path, name, line)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();

    let active_path = app
        .state::<TrayState>()
        .active
        .lock()
        .unwrap()
        .as_ref()
        .map(|a| a.path.clone());

    let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::new();
    if lines.is_empty() {
        items.push(Box::new(MenuItem::with_id(
            app,
            "tray-none",
            "No repositories yet",
            false,
            None::<&str>,
        )?));
    } else {
        items.push(Box::new(MenuItem::with_id(
            app,
            "tray-heading",
            "Repositories",
            false,
            None::<&str>,
        )?));
        for (path, name, line) in &lines {
            let label = line_label(name, line.as_ref());
            let id = format!("{REPO_ITEM_PREFIX}{path}");
            let open = active_path.as_deref() == Some(path.as_str());
            items.push(Box::new(CheckMenuItem::with_id(
                app,
                id,
                label,
                line.is_some(),
                open,
                None::<&str>,
            )?));
        }
    }
    items.push(Box::new(PredefinedMenuItem::separator(app)?));
    items.extend(fixed_items(app)?);

    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i.as_ref()).collect();
    let menu = Menu::with_items(app, &refs)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(menu))?;
    }
    Ok(())
}

/// The frontend reports the open repository (or none) whenever it or its
/// branch's push / pull counts change.
#[tauri::command]
pub fn set_tray_status(app: AppHandle, active: Option<ActiveRepo>) -> crate::error::AppResult<()> {
    let state = app.state::<TrayState>();
    let changed = {
        let mut cur = state.active.lock().unwrap();
        let changed = *cur != active;
        *cur = active.clone();
        changed
    };
    if !changed {
        return Ok(());
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let title = active
            .as_ref()
            .map(|a| arrows(a.ahead, a.behind))
            .filter(|t| !t.is_empty());
        let _ = tray.set_title(title.as_deref());
        let _ = tray.set_tooltip(Some(tooltip(active.as_ref())));
    }
    // The open repo's tick (and its numbers) changed: refresh soon.
    *state.last_build.lock().unwrap() = None;
    schedule_rebuild(&app);
    Ok(())
}

/// Bring the main window to the foreground.
pub fn reveal_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    #[test]
    fn arrows_show_only_what_there_is() {
        assert_eq!(arrows(0, 0), "");
        assert_eq!(arrows(2, 0), "↑2");
        assert_eq!(arrows(0, 3), "↓3");
        assert_eq!(arrows(2, 3), "↑2 ↓3");
    }

    #[test]
    fn menu_lines_say_where_each_repo_stands() {
        let line = |branch: Option<&str>, up: bool, a, b, c| RepoLine {
            branch: branch.map(str::to_string),
            detached: branch.is_none(),
            has_upstream: up,
            ahead: a,
            behind: b,
            changes: c,
        };
        assert_eq!(
            line_label("web", Some(&line(Some("main"), true, 2, 1, 3))),
            "web — main   ↑2 ↓1 · 3 changed"
        );
        assert_eq!(
            line_label("web", Some(&line(Some("main"), true, 0, 0, 0))),
            "web — main   ✓ up to date"
        );
        assert_eq!(
            line_label("web", Some(&line(Some("spike"), false, 0, 0, 0))),
            "web — spike   not published"
        );
        assert_eq!(
            line_label("web", Some(&line(None, false, 0, 0, 1))),
            "web — detached   1 changed"
        );
        assert_eq!(line_label("gone", None), "gone — can't be read (moved?)");
    }

    #[test]
    fn reads_a_repos_branch_and_changes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        write_file(Path::new(&path), "a.txt", "two\n");
        write_file(Path::new(&path), "new/b.txt", "x\n");
        let line = repo_line(&path).unwrap();
        assert!(line.branch.is_some());
        assert!(!line.has_upstream);
        assert_eq!(line.changes, 2);
        assert!(repo_line("/no/such/repo").is_none());
    }

    #[test]
    fn tooltip_spells_it_out() {
        let a = ActiveRepo {
            path: "/x/web".into(),
            name: "web".into(),
            branch: Some("main".into()),
            upstream: Some("origin/main".into()),
            ahead: 2,
            behind: 1,
        };
        assert_eq!(tooltip(Some(&a)), "web · main: 2 to push, 1 to pull");
        let up = ActiveRepo {
            ahead: 0,
            behind: 0,
            ..a.clone()
        };
        assert_eq!(tooltip(Some(&up)), "web · main: up to date");
        assert_eq!(tooltip(None), "Commitment");
    }
}
