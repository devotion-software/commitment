//! Repository windows: one repository per window, any number of windows.
//!
//! The main window is the one from the app's config; others are made from the
//! same config under a `repo-N` label. Rust keeps which repository each window
//! shows, so:
//! - opening a repository already open elsewhere brings that window forward
//!   instead of opening it twice (its watcher and store stay single);
//! - menu selections and the menu bar's "open" go to the right window;
//! - the extra windows come back at the next launch.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, LogicalPosition, Manager, WebviewWindow, WebviewWindowBuilder};

use crate::db::ConfigStore;
use crate::error::CommitmentError;

pub const MAIN: &str = "main";
const PREFIX: &str = "repo-";
/// The settings key the extra windows' repositories are saved under.
const SAVED_KEY: &str = "extra_windows";

#[derive(Default)]
pub struct WindowRepos {
    shown: Mutex<HashMap<String, Option<String>>>,
    next: AtomicU32,
    /// The app is quitting: windows closing now are not the user closing
    /// them, so they stay saved for next time.
    quitting: AtomicBool,
}

/// What a window learns about itself when its page starts.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThisWindow {
    pub label: String,
    pub main: bool,
    /// The repository it was opened for (extra windows), if any.
    pub repo: Option<String>,
}

impl WindowRepos {
    pub fn new() -> Self {
        Self::default()
    }

    fn next_label(&self) -> String {
        format!("{PREFIX}{}", self.next.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// Record what `label` shows (None: nothing, the Repositories page).
    pub fn set(&self, label: &str, path: Option<String>) {
        self.shown.lock().unwrap().insert(label.to_string(), path);
    }

    pub fn get(&self, label: &str) -> Option<String> {
        self.shown.lock().unwrap().get(label).cloned().flatten()
    }

    pub fn forget(&self, label: &str) {
        self.shown.lock().unwrap().remove(label);
    }

    /// Another window (not `except`) showing `path`.
    pub fn showing(&self, path: &str, except: Option<&str>) -> Option<String> {
        self.shown
            .lock()
            .unwrap()
            .iter()
            .find(|(l, p)| Some(l.as_str()) != except && p.as_deref() == Some(path))
            .map(|(l, _)| l.clone())
    }

    /// The extra windows' repositories, in label order, for saving.
    fn extra_paths(&self) -> Vec<String> {
        let shown = self.shown.lock().unwrap();
        let mut extra: Vec<(u32, &String)> = shown
            .iter()
            .filter_map(|(l, p)| {
                let n = l.strip_prefix(PREFIX)?.parse::<u32>().ok()?;
                Some((n, p.as_ref()?))
            })
            .collect();
        extra.sort();
        extra.into_iter().map(|(_, p)| p.clone()).collect()
    }

    pub fn set_quitting(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
}

/// Save which repositories the extra windows show (best-effort).
fn save(app: &AppHandle) {
    let paths = app.state::<WindowRepos>().extra_paths();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(json) = serde_json::to_string(&paths) {
            let _ = app
                .state::<ConfigStore>()
                .set_setting(SAVED_KEY, &json)
                .await;
        }
    });
}

fn bring_forward(w: &WebviewWindow) {
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}

/// The window in front (among repository windows), else main, else any.
pub fn focused_window(app: &AppHandle) -> Option<WebviewWindow> {
    let windows = app.webview_windows();
    let repo_windows = || {
        windows
            .values()
            .filter(|w| w.label() == MAIN || w.label().starts_with(PREFIX))
    };
    repo_windows()
        .find(|w| w.is_focused().unwrap_or(false))
        .or_else(|| windows.get(MAIN))
        .or_else(|| repo_windows().next())
        .cloned()
}

/// Make a new repository window, cascaded from the one in front, showing
/// `path` (or the Repositories page).
fn create(app: &AppHandle, path: Option<String>) -> Result<WebviewWindow, CommitmentError> {
    let state = app.state::<WindowRepos>();
    let label = state.next_label();
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN)
        .cloned()
        .ok_or_else(|| CommitmentError::Refused("No window settings to copy.".into()))?;
    config.label = label.clone();
    // Recorded first: the page asks what to show as soon as it loads.
    state.set(&label, path);
    let mut builder = WebviewWindowBuilder::from_config(app, &config)
        .map_err(|e| CommitmentError::Refused(e.to_string()))?;
    if let Some(front) = focused_window(app) {
        if let (Ok(pos), Ok(scale)) = (front.outer_position(), front.scale_factor()) {
            let at: LogicalPosition<f64> = pos.to_logical(scale);
            builder = builder.position(at.x + 28.0, at.y + 28.0);
        }
    }
    let window = builder.build().map_err(|e| {
        state.forget(&label);
        CommitmentError::Refused(e.to_string())
    })?;
    save(app);
    Ok(window)
}

/// Open `path` (or the Repositories page) in a window of its own; a window
/// already showing it is brought forward instead. Returns the window's label.
pub fn open(app: &AppHandle, path: Option<String>) -> Result<String, CommitmentError> {
    if let Some(p) = &path {
        if let Some(label) = app.state::<WindowRepos>().showing(p, None) {
            if let Some(w) = app.get_webview_window(&label) {
                bring_forward(&w);
                return Ok(label);
            }
        }
    }
    Ok(create(app, path)?.label().to_string())
}

/// The window to open `path` in from outside one (the menu bar): the one
/// showing it, else the one in front. Brought forward.
pub fn window_for(app: &AppHandle, path: &str) -> Option<WebviewWindow> {
    let state = app.state::<WindowRepos>();
    let w = state
        .showing(path, None)
        .and_then(|l| app.get_webview_window(&l))
        .or_else(|| focused_window(app))
        .or_else(|| create(app, None).ok())?;
    bring_forward(&w);
    Some(w)
}

/// A window closed by the user: forget it, and don't bring it back.
pub fn closed(app: &AppHandle, label: &str) {
    let state = app.state::<WindowRepos>();
    if state.quitting() || !label.starts_with(PREFIX) {
        return;
    }
    state.forget(label);
    save(app);
}

// ── Commands ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn this_window(window: WebviewWindow, state: tauri::State<WindowRepos>) -> ThisWindow {
    let label = window.label().to_string();
    ThisWindow {
        main: label == MAIN,
        repo: state.get(&label),
        label,
    }
}

/// The page reports what it shows. True when it may: false when another
/// window already shows that repository — which is then brought forward, and
/// this one should show something else.
#[tauri::command]
pub fn set_window_repo(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<WindowRepos>,
    path: Option<String>,
) -> bool {
    let label = window.label().to_string();
    if let Some(p) = &path {
        if let Some(other) = state.showing(p, Some(&label)) {
            if let Some(w) = app.get_webview_window(&other) {
                bring_forward(&w);
                return false;
            }
            state.forget(&other);
        }
    }
    state.set(&label, path);
    if label.starts_with(PREFIX) {
        save(&app);
    }
    true
}

/// Another window showing `path`, brought forward; false when there's none.
#[tauri::command]
pub fn focus_window_showing(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<WindowRepos>,
    path: String,
) -> bool {
    match state
        .showing(&path, Some(window.label()))
        .and_then(|l| app.get_webview_window(&l))
    {
        Some(w) => {
            bring_forward(&w);
            true
        }
        None => false,
    }
}

/// Open `path` (or the Repositories page, with none) in a new window.
#[tauri::command]
pub fn open_window(app: AppHandle, path: Option<String>) -> Result<String, crate::error::AppError> {
    Ok(open(&app, path)?)
}

/// Bring back the windows open when the app last quit (the main window
/// restores its own repository).
#[tauri::command]
pub async fn restore_windows(
    app: AppHandle,
    config: tauri::State<'_, ConfigStore>,
) -> Result<(), crate::error::AppError> {
    let saved = config.get_setting(SAVED_KEY).await?.unwrap_or_default();
    let paths: Vec<String> = serde_json::from_str(&saved).unwrap_or_default();
    for p in paths {
        if std::path::Path::new(&p).exists() {
            let _ = open(&app, Some(p));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_window_shows_what() {
        let s = WindowRepos::new();
        s.set(MAIN, Some("/a".into()));
        let l = s.next_label();
        assert_eq!(l, "repo-1");
        s.set(&l, Some("/b".into()));
        assert_eq!(s.showing("/b", None).as_deref(), Some("repo-1"));
        assert_eq!(s.showing("/b", Some("repo-1")), None);
        assert_eq!(s.showing("/a", Some("repo-1")).as_deref(), Some(MAIN));
        assert_eq!(s.get("repo-1").as_deref(), Some("/b"));
        s.forget("repo-1");
        assert_eq!(s.showing("/b", None), None);
    }

    #[test]
    fn saves_only_the_extra_windows_repositories_in_order() {
        let s = WindowRepos::new();
        s.set(MAIN, Some("/main".into()));
        s.set("repo-10", Some("/ten".into()));
        s.set("repo-2", Some("/two".into()));
        s.set("repo-3", None);
        assert_eq!(
            s.extra_paths(),
            vec!["/two".to_string(), "/ten".to_string()]
        );
    }
}
