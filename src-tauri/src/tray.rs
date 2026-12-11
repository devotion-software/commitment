//! The menu bar (system tray) icon.
//!
//! Beside the icon: the open repository's commits to push and pull on its
//! current branch (`↑2 ↓1`; nothing when up to date). The menu lists the saved
//! repositories, each with its current branch and where it stands against its
//! remote branch; choosing one opens it in the window. The list is rebuilt
//! when the pointer reaches the icon (at most every few seconds), so it's
//! fresh when the menu opens.
//!
//! On macOS and Windows a click on the icon opens a styled popover instead —
//! a small borderless window showing the `/tray` page (the same list, in the
//! app's own look) under the icon. It closes when it loses focus. The plain
//! menu stays on right-click (and is the only one on Linux, where tray icons
//! report no clicks).

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use git2::{Repository, StatusOptions};
use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, Wry,
};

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
/// The popover window's label (matches the `commitment-*` capability).
pub const POPOVER: &str = "commitment-tray";
/// Sent to the popover each time it opens, so it re-reads the list.
pub const POPOVER_SHOWN_EVENT: &str = "tray-popover-shown";
/// The popover's width, in points; its height follows its content.
const POPOVER_W: f64 = 340.0;
const POPOVER_MAX_H: f64 = 560.0;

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
    /// When the popover last closed by losing focus: a click on the icon
    /// takes its focus first, and shouldn't then open it again.
    popover_hidden: Mutex<Option<Instant>>,
}

/// One saved repository, for the popover's list.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepoSummary {
    pub path: String,
    pub name: String,
    /// False when it can't be read (moved or deleted).
    pub readable: bool,
    pub branch: Option<String>,
    pub detached: bool,
    pub has_upstream: bool,
    /// Its remote branch is gone (usually deleted after its pull request).
    pub upstream_gone: bool,
    /// …and everything on it is already in the main branch.
    pub merged: bool,
    pub ahead: usize,
    pub behind: usize,
    pub changes: usize,
    /// It's the one open in the window.
    pub open: bool,
}

impl RepoSummary {
    fn new(path: String, name: String, line: Option<&RepoLine>, open: bool) -> Self {
        Self {
            path,
            name,
            readable: line.is_some(),
            branch: line.and_then(|l| l.branch.clone()),
            detached: line.is_some_and(|l| l.detached),
            has_upstream: line.is_some_and(|l| l.has_upstream),
            upstream_gone: line.is_some_and(|l| l.upstream_gone),
            merged: line.is_some_and(|l| l.merged),
            ahead: line.map_or(0, |l| l.ahead),
            behind: line.map_or(0, |l| l.behind),
            changes: line.map_or(0, |l| l.changes),
            open,
        }
    }
}

/// Where one repository stands, for its menu line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoLine {
    pub branch: Option<String>,
    pub detached: bool,
    pub has_upstream: bool,
    /// Its remote branch is gone (usually deleted after its pull request).
    pub upstream_gone: bool,
    /// …and everything on it is already in the main branch.
    pub merged: bool,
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
    // The menu and the popover name a detached HEAD and a repository with no
    // commits themselves: `current_branch` gives "HEAD" for the one and the
    // unborn branch's name for the other.
    let unborn = repo
        .head()
        .is_err_and(|e| e.code() == git2::ErrorCode::UnbornBranch);
    let branch = branch.filter(|_| !detached && !unborn);
    let (upstream, ahead, behind) = status::upstream_divergence(&repo).unwrap_or((None, 0, 0));
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(false);
    let changes = repo.statuses(Some(&mut opts)).map(|s| s.len()).unwrap_or(0);
    let gone = crate::git::branch_stats::gone_upstream(&repo);
    Some(RepoLine {
        branch,
        detached,
        has_upstream: upstream.is_some(),
        upstream_gone: gone.gone,
        merged: gone.merged_into.is_some(),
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
    } else if l.merged {
        facts.push("✓ merged".to_string());
    } else if l.upstream_gone {
        facts.push("deleted on remote".to_string());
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
    // Where clicks are reported, a left click opens the popover and the menu
    // is for right-click; elsewhere the menu is all there is.
    let popover = cfg!(any(target_os = "macos", target_os = "windows"));
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Commitment")
        .show_menu_on_left_click(!popover)
        .on_menu_event(|app, event| {
            let id = event.id().0.as_str();
            if let Some(path) = id.strip_prefix(REPO_ITEM_PREFIX) {
                open_in_window(app, path);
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
        .on_tray_icon_event(move |tray, event| match event {
            // The pointer reached the icon: refresh the list before it opens.
            TrayIconEvent::Enter { .. } => schedule_rebuild(tray.app_handle()),
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } if popover => toggle_popover(tray.app_handle(), rect),
            TrayIconEvent::Click { .. } => schedule_rebuild(tray.app_handle()),
            _ => {}
        });
    // macOS: a monochrome template image, so the menu bar tints it to match
    // light/dark. Elsewhere: the full-colour app icon.
    #[cfg(target_os = "macos")]
    {
        builder = builder
            .icon(tauri::image::Image::from_bytes(include_bytes!(
                "../icons/tray-template.png"
            ))?)
            .icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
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

/// The saved repositories (most recent first) and where each stands.
async fn read_repos(app: &AppHandle) -> Vec<(String, String, Option<RepoLine>)> {
    let Some(config) = app.try_state::<ConfigStore>() else {
        return Vec::new();
    };
    let repos = config
        .list_recent_repos(MAX_REPOS)
        .await
        .unwrap_or_default();
    let paths: Vec<(String, String)> = repos.into_iter().map(|r| (r.path, r.name)).collect();
    // Reading each repo's status touches the disk: off the async runtime.
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|(path, name)| {
                let line = repo_line(&path);
                (path, name, line)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default()
}

fn active_path(app: &AppHandle) -> Option<String> {
    app.state::<TrayState>()
        .active
        .lock()
        .unwrap()
        .as_ref()
        .map(|a| a.path.clone())
}

async fn rebuild(app: &AppHandle) -> tauri::Result<()> {
    if app.try_state::<ConfigStore>().is_none() {
        return Ok(());
    }
    let lines = read_repos(app).await;
    let active_path = active_path(app);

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

// ── The popover ──────────────────────────────────────────────────────────────

fn create_popover(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    #[allow(unused_mut)]
    let mut builder = WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App("tray".into()))
        .title("Commitment")
        .inner_size(POPOVER_W, 420.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false);
    #[cfg(target_os = "macos")]
    {
        use tauri::window::{Effect, EffectState, EffectsBuilder};
        // The system's popover material behind the page, with round corners.
        builder = builder
            .effects(
                EffectsBuilder::new()
                    .effect(Effect::Popover)
                    .state(EffectState::Active)
                    .radius(12.0)
                    .build(),
            )
            .visible_on_all_workspaces(true);
    }
    let window = builder.build()?;
    #[cfg(target_os = "macos")]
    float_over_full_screen(&window);
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            hide_popover(&handle);
        }
    });
    Ok(window)
}

/// Let the popover show over another app's full-screen window.
///
/// The "full-screen auxiliary" behaviour and a menu-level window level are
/// needed but not enough: showing a plain window means activating the app,
/// and macOS answers an activation by leaving the other app's full-screen
/// Space for one of ours, so the popover never appeared there. A
/// non-activating panel (what Spotlight and menu bar extras use) takes key
/// focus without activating the app, so the Space stays put. tao builds an
/// `NSWindow`, so the window's class is switched to an `NSPanel` subclass
/// that can still become key (a borderless panel otherwise can't, and the
/// list needs the keyboard).
#[cfg(target_os = "macos")]
fn float_over_full_screen(window: &WebviewWindow) {
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        use objc2_app_kit::{
            NSPanel, NSPopUpMenuWindowLevel, NSWindow, NSWindowCollectionBehavior,
            NSWindowStyleMask,
        };
        let Ok(ptr) = w.ns_window() else { return };
        // SAFETY: `ns_window` is the window's live NSWindow, used on the main thread.
        let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
        if let Some(panel_class) = popover_panel_class(ns_window) {
            // SAFETY: the panel class adds no ivars and NSPanel's instances are
            // no bigger than this window's (checked in `popover_panel_class`),
            // so the object's memory fits its new class.
            unsafe {
                objc2::ffi::object_setClass(
                    (ns_window as *const NSWindow).cast_mut().cast(),
                    panel_class,
                );
            }
            let panel: &NSPanel = unsafe { &*ptr.cast::<NSPanel>() };
            panel.setStyleMask(panel.styleMask() | NSWindowStyleMask::NonactivatingPanel);
            panel.setFloatingPanel(true);
            panel.setBecomesKeyOnlyIfNeeded(false);
        }
        // Closing on focus loss already covers this, and the app usually isn't
        // active while the popover is open.
        ns_window.setHidesOnDeactivate(false);
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns_window.setLevel(NSPopUpMenuWindowLevel);
    });
}

/// `CommitmentPopoverPanel`: an `NSPanel` that can become key but not main.
/// `None` if the swap wouldn't be safe for this window.
#[cfg(target_os = "macos")]
fn popover_panel_class(
    window: &objc2_app_kit::NSWindow,
) -> Option<&'static objc2::runtime::AnyClass> {
    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2::{sel, ClassType};
    use std::sync::OnceLock;

    struct Class(&'static AnyClass);
    // SAFETY: a registered class is immutable and lives for the whole process.
    unsafe impl Send for Class {}
    unsafe impl Sync for Class {}
    static CLASS: OnceLock<Option<Class>> = OnceLock::new();

    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }

    let class = CLASS
        .get_or_init(|| {
            let mut builder =
                ClassBuilder::new(c"CommitmentPopoverPanel", objc2_app_kit::NSPanel::class())?;
            // SAFETY: both are `- (BOOL)selector` methods on NSWindow.
            unsafe {
                builder.add_method(
                    sel!(canBecomeKeyWindow),
                    yes as extern "C-unwind" fn(_, _) -> _,
                );
                builder.add_method(
                    sel!(canBecomeMainWindow),
                    no as extern "C-unwind" fn(_, _) -> _,
                );
            }
            Some(Class(builder.register()))
        })
        .as_ref()?
        .0;
    // SAFETY: plain runtime queries on live classes.
    let fits = unsafe {
        objc2::ffi::class_getInstanceSize(class)
            <= objc2::ffi::class_getInstanceSize(window.class())
    };
    fits.then_some(class)
}

/// Show the popover and give it the keyboard without activating the app
/// (which would leave a full-screen Space; see `float_over_full_screen`).
#[cfg(target_os = "macos")]
fn show_popover_window(window: &WebviewWindow) {
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        use objc2_app_kit::NSWindow;
        let Ok(ptr) = w.ns_window() else { return };
        // SAFETY: `ns_window` is the window's live NSWindow, used on the main thread.
        let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
        ns_window.orderFrontRegardless();
        ns_window.makeKeyWindow();
    });
}

#[cfg(not(target_os = "macos"))]
fn show_popover_window(window: &WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

fn hide_popover(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(POPOVER) {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
            *app.state::<TrayState>().popover_hidden.lock().unwrap() = Some(Instant::now());
        }
    }
}

/// Where the popover goes: centred under the icon (above it when the icon
/// is at the bottom of the screen, as on Windows), kept on that screen.
/// All in physical pixels; `screen` is (x, y, width, height).
fn popover_position(
    icon: (f64, f64, f64, f64),
    size: (f64, f64),
    screen: Option<(f64, f64, f64, f64)>,
    gap: f64,
) -> (f64, f64) {
    let (ix, iy, iw, ih) = icon;
    let (w, h) = size;
    let mut x = ix + iw / 2.0 - w / 2.0;
    let mut y = iy + ih + gap;
    if let Some((sx, sy, sw, sh)) = screen {
        x = x.clamp(sx + gap, (sx + sw - w - gap).max(sx + gap));
        if y + h > sy + sh {
            y = (iy - h - gap).max(sy);
        }
    }
    (x, y)
}

fn toggle_popover(app: &AppHandle, rect: Rect) {
    let state = app.state::<TrayState>();
    if let Some(w) = app.get_webview_window(POPOVER) {
        if w.is_visible().unwrap_or(false) {
            hide_popover(app);
            return;
        }
    }
    // This very click took the popover's focus and so closed it.
    if state
        .popover_hidden
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
    {
        return;
    }
    let window = match app.get_webview_window(POPOVER) {
        Some(w) => w,
        None => match create_popover(app) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("tray: couldn't open the popover: {e}");
                return;
            }
        },
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let pos = rect.position.to_physical::<f64>(scale);
    let size = rect.size.to_physical::<f64>(scale);
    let outer = window
        .outer_size()
        .map(|s| (s.width as f64, s.height as f64))
        .unwrap_or((POPOVER_W * scale, 420.0 * scale));
    let screen = window
        .monitor_from_point(pos.x, pos.y)
        .ok()
        .flatten()
        .map(|m| {
            let (p, s) = (m.position(), m.size());
            (p.x as f64, p.y as f64, s.width as f64, s.height as f64)
        });
    let (x, y) = popover_position(
        (pos.x, pos.y, size.width, size.height),
        outer,
        screen,
        6.0 * scale,
    );
    let _ = window.set_position(PhysicalPosition::new(x, y));
    show_popover_window(&window);
    let _ = app.emit_to(POPOVER, POPOVER_SHOWN_EVENT, ());
}

/// The popover's list: every saved repository and where it stands.
#[tauri::command]
pub async fn tray_repos(app: AppHandle) -> Vec<RepoSummary> {
    let active = active_path(&app);
    read_repos(&app)
        .await
        .into_iter()
        .map(|(path, name, line)| {
            let open = active.as_deref() == Some(path.as_str());
            RepoSummary::new(path, name, line.as_ref(), open)
        })
        .collect()
}

/// Something chosen in the popover: `open` (a repository, by `path`), `show`
/// the window, `check` for activity, `quit`, or just `close` the popover.
#[tauri::command]
pub fn tray_action(app: AppHandle, action: String, path: Option<String>) {
    hide_popover(&app);
    match action.as_str() {
        "open" => {
            if let Some(path) = path {
                open_in_window(&app, &path);
            }
        }
        "show" => reveal_main_window(&app),
        "check" => {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                crate::notifications::poller::poll_once(&handle).await;
            });
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

/// The popover's page reports its content's height; the window follows it.
#[tauri::command]
pub fn tray_fit(app: AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window(POPOVER) {
        let h = height.clamp(120.0, POPOVER_MAX_H);
        let _ = w.set_size(LogicalSize::new(POPOVER_W, h));
    }
}

/// Open `path` from the menu bar: in the window showing it, else the one in
/// front (brought forward).
fn open_in_window(app: &AppHandle, path: &str) {
    if let Some(w) = crate::windows::window_for(app, path) {
        let _ = app.emit_to(w.label(), TRAY_OPEN_REPO_EVENT, path.to_string());
    }
}

/// Bring a repository window to the foreground: main, else the one in front,
/// else a new one.
pub fn reveal_main_window(app: &AppHandle) {
    let window = app
        .get_webview_window(crate::windows::MAIN)
        .or_else(|| crate::windows::focused_window(app));
    match window {
        Some(w) => {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        None => {
            let _ = crate::windows::open(app, None);
        }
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
            upstream_gone: false,
            merged: false,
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
        let gone = |merged| RepoLine {
            upstream_gone: true,
            merged,
            ..line(Some("feature"), false, 0, 0, 0)
        };
        assert_eq!(
            line_label("web", Some(&gone(true))),
            "web — feature   ✓ merged"
        );
        assert_eq!(
            line_label("web", Some(&gone(false))),
            "web — feature   deleted on remote"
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

    #[test]
    fn the_popover_sits_under_the_icon_and_on_screen() {
        let screen = Some((0.0, 0.0, 1000.0, 800.0));
        // Under the icon, centred.
        assert_eq!(
            popover_position((500.0, 0.0, 20.0, 24.0), (340.0, 400.0), screen, 6.0),
            (340.0, 30.0)
        );
        // Near the right edge: moved left to stay on screen.
        assert_eq!(
            popover_position((980.0, 0.0, 20.0, 24.0), (340.0, 400.0), screen, 6.0).0,
            654.0
        );
        // An icon at the bottom (Windows): above it.
        assert_eq!(
            popover_position((500.0, 770.0, 20.0, 30.0), (340.0, 400.0), screen, 6.0).1,
            364.0
        );
    }

    #[test]
    fn a_summary_says_where_a_repo_stands() {
        let line = RepoLine {
            branch: Some("main".into()),
            detached: false,
            has_upstream: true,
            upstream_gone: false,
            merged: false,
            ahead: 2,
            behind: 0,
            changes: 3,
        };
        let s = RepoSummary::new("/r".into(), "r".into(), Some(&line), true);
        assert!(s.readable && s.open && s.has_upstream);
        assert_eq!(
            (s.ahead, s.changes, s.branch.as_deref()),
            (2, 3, Some("main"))
        );
        assert!(!RepoSummary::new("/x".into(), "x".into(), None, false).readable);
    }
    fn plain_line() -> RepoLine {
        RepoLine {
            branch: Some("main".into()),
            detached: false,
            has_upstream: false,
            upstream_gone: false,
            merged: false,
            ahead: 0,
            behind: 0,
            changes: 0,
        }
    }

    #[test]
    fn a_new_repo_has_no_commits_yet_and_says_nothing_else() {
        let empty = RepoLine {
            branch: None,
            ..plain_line()
        };
        assert_eq!(line_label("new", Some(&empty)), "new — no commits yet");
        let detached = RepoLine {
            branch: None,
            detached: true,
            ..plain_line()
        };
        // Detached with nothing changed: just the name and where it is.
        assert_eq!(line_label("r", Some(&detached)), "r — detached");
        // Detached but tracking something can still be up to date.
        let tracking = RepoLine {
            has_upstream: true,
            ..detached
        };
        assert_eq!(
            line_label("r", Some(&tracking)),
            "r — detached   ✓ up to date"
        );
    }

    #[test]
    fn push_and_pull_counts_win_over_every_other_state() {
        // Ahead of a branch whose remote is gone: the count is what matters.
        let l = RepoLine {
            upstream_gone: true,
            merged: true,
            ahead: 1,
            ..plain_line()
        };
        assert_eq!(line_label("r", Some(&l)), "r — main   ↑1");
        let behind = RepoLine {
            has_upstream: true,
            behind: 4,
            changes: 2,
            ..plain_line()
        };
        assert_eq!(line_label("r", Some(&behind)), "r — main   ↓4 · 2 changed");
        // Tracked and level beats merged / gone flags.
        let level = RepoLine {
            has_upstream: true,
            upstream_gone: true,
            merged: true,
            ..plain_line()
        };
        assert_eq!(line_label("r", Some(&level)), "r — main   ✓ up to date");
        // Unpublished with changes.
        let local = RepoLine {
            changes: 12,
            ..plain_line()
        };
        assert_eq!(
            line_label("r", Some(&local)),
            "r — main   not published · 12 changed"
        );
    }

    #[test]
    fn tooltip_covers_unpublished_detached_and_one_way_states() {
        let a = ActiveRepo {
            path: "/x/web".into(),
            name: "web".into(),
            branch: Some("feat".into()),
            upstream: None,
            ahead: 3,
            behind: 0,
        };
        // No upstream: its counts don't mean anything yet.
        assert_eq!(tooltip(Some(&a)), "web · feat: not on a remote yet");
        let pushing = ActiveRepo {
            upstream: Some("origin/feat".into()),
            ..a.clone()
        };
        assert_eq!(tooltip(Some(&pushing)), "web · feat: 3 to push");
        let pulling = ActiveRepo {
            ahead: 0,
            behind: 5,
            ..pushing.clone()
        };
        assert_eq!(tooltip(Some(&pulling)), "web · feat: 5 to pull");
        let detached = ActiveRepo {
            branch: None,
            ..pulling
        };
        assert_eq!(tooltip(Some(&detached)), "web · detached: 5 to pull");
    }

    #[test]
    fn the_popover_stays_inside_the_left_edge_and_any_screen_origin() {
        let size = (340.0, 400.0);
        // An icon near the left edge: pushed right to the gap.
        assert_eq!(
            popover_position(
                (10.0, 0.0, 20.0, 24.0),
                size,
                Some((0.0, 0.0, 1000.0, 800.0)),
                6.0
            ),
            (6.0, 30.0)
        );
        // A second monitor to the right, offset vertically: clamped to it.
        let second = Some((1000.0, 100.0, 800.0, 600.0));
        assert_eq!(
            popover_position((1005.0, 100.0, 20.0, 24.0), size, second, 6.0),
            (1006.0, 130.0)
        );
        assert_eq!(
            popover_position((1790.0, 100.0, 20.0, 24.0), size, second, 6.0).0,
            1800.0 - 340.0 - 6.0
        );
        // A monitor to the left (negative coordinates).
        let left = Some((-1000.0, 0.0, 1000.0, 800.0));
        assert_eq!(
            popover_position((-20.0, 0.0, 20.0, 24.0), size, left, 6.0).0,
            -346.0
        );
    }

    #[test]
    fn without_a_screen_the_popover_is_just_centred_under_the_icon() {
        assert_eq!(
            popover_position((5.0, 0.0, 20.0, 24.0), (340.0, 400.0), None, 6.0),
            (-155.0, 30.0)
        );
        assert_eq!(
            popover_position((500.0, 900.0, 20.0, 24.0), (340.0, 400.0), None, 6.0),
            (340.0, 930.0)
        );
    }

    #[test]
    fn the_popover_handles_screens_smaller_than_itself() {
        // Narrower than the popover: pinned to the left gap rather than
        // panicking on an inverted clamp range.
        let narrow = Some((0.0, 0.0, 300.0, 800.0));
        assert_eq!(
            popover_position((140.0, 0.0, 20.0, 24.0), (340.0, 400.0), narrow, 6.0),
            (6.0, 30.0)
        );
        // Too short to fit above or below: kept at the top of the screen.
        let short = Some((0.0, 0.0, 1000.0, 300.0));
        assert_eq!(
            popover_position((500.0, 0.0, 20.0, 24.0), (340.0, 400.0), short, 6.0).1,
            0.0
        );
        // Exactly fits below: stays below.
        let exact = Some((0.0, 0.0, 1000.0, 430.0));
        assert_eq!(
            popover_position((500.0, 0.0, 20.0, 24.0), (340.0, 400.0), exact, 6.0).1,
            30.0
        );
    }

    #[test]
    fn a_summary_of_an_unreadable_repo_is_all_defaults() {
        let s = RepoSummary::new("/x".into(), "x".into(), None, true);
        assert_eq!(
            s,
            RepoSummary {
                path: "/x".into(),
                name: "x".into(),
                readable: false,
                branch: None,
                detached: false,
                has_upstream: false,
                upstream_gone: false,
                merged: false,
                ahead: 0,
                behind: 0,
                changes: 0,
                open: true,
            }
        );
        let gone = RepoLine {
            branch: None,
            detached: true,
            upstream_gone: true,
            merged: true,
            behind: 7,
            ..plain_line()
        };
        let s = RepoSummary::new("/g".into(), "g".into(), Some(&gone), false);
        assert!(s.readable && s.detached && s.upstream_gone && s.merged && !s.open);
        assert_eq!((s.branch, s.behind), (None, 7));
    }

    #[test]
    fn summaries_serialise_in_camel_case_for_the_popover() {
        let s = RepoSummary::new("/r".into(), "r".into(), Some(&plain_line()), false);
        let v = serde_json::to_value(&s).unwrap();
        for key in ["hasUpstream", "upstreamGone", "readable", "changes", "open"] {
            assert!(v.get(key).is_some(), "{key} missing from {v}");
        }
        assert!(v.get("has_upstream").is_none());
    }

    #[test]
    fn the_active_repo_parses_from_the_frontend() {
        let a: ActiveRepo = serde_json::from_str(
            r#"{"path":"/x","name":"x","branch":null,"upstream":"origin/main","ahead":1,"behind":2}"#,
        )
        .unwrap();
        assert_eq!(
            a,
            ActiveRepo {
                path: "/x".into(),
                name: "x".into(),
                branch: None,
                upstream: Some("origin/main".into()),
                ahead: 1,
                behind: 2,
            }
        );
    }

    #[test]
    fn reads_an_empty_repo_and_a_detached_head() {
        let (_tmp, path) = init_repo();
        let empty = repo_line(&path).unwrap();
        assert_eq!(empty.changes, 0);
        assert!(!empty.detached && !empty.has_upstream && !empty.upstream_gone);
        assert_eq!(empty.branch, None);
        assert_eq!(line_label("e", Some(&empty)), "e — no commits yet");

        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "1\n", "one");
        commit_file(&repo, "a.txt", "2\n", "two");
        repo.set_head_detached(git2::Oid::from_str(&first).unwrap())
            .unwrap();
        let line = repo_line(&path).unwrap();
        assert!(line.detached);
        assert_eq!(line.branch, None);
        assert_eq!(line_label("r", Some(&line)), "r — detached   1 changed");
        // HEAD moved but the working tree didn't: a.txt differs from it.
        assert_eq!(line.changes, 1);
    }

    #[test]
    fn untracked_folders_count_once() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "1\n", "one");
        for f in ["new/a", "new/b", "new/deep/c"] {
            write_file(Path::new(&path), f, "x\n");
        }
        write_file(Path::new(&path), "loose.txt", "x\n");
        assert_eq!(repo_line(&path).unwrap().changes, 2);
    }

    #[test]
    fn reads_push_and_pull_counts_against_the_remote_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let base = commit_file(&repo, "a.txt", "1\n", "base");
        let branch = repo.head().unwrap().shorthand().unwrap().to_string();
        // A remote-tracking branch one commit ahead of the base, and a local
        // branch one commit ahead the other way.
        let base_commit = repo
            .find_commit(git2::Oid::from_str(&base).unwrap())
            .unwrap();
        let tree = base_commit.tree().unwrap();
        let sig = crate::git::test_support::sig();
        let theirs = repo
            .commit(None, &sig, &sig, "theirs", &tree, &[&base_commit])
            .unwrap();
        repo.remote("origin", "https://example.com/r.git").unwrap();
        repo.reference(
            &format!("refs/remotes/origin/{branch}"),
            theirs,
            true,
            "test",
        )
        .unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str(&format!("branch.{branch}.remote"), "origin")
            .unwrap();
        cfg.set_str(
            &format!("branch.{branch}.merge"),
            &format!("refs/heads/{branch}"),
        )
        .unwrap();
        commit_file(&repo, "b.txt", "2\n", "ours");
        commit_file(&repo, "c.txt", "3\n", "ours again");

        let line = repo_line(&path).unwrap();
        assert!(line.has_upstream);
        assert!(!line.upstream_gone);
        assert_eq!((line.ahead, line.behind), (2, 1));
        assert_eq!(
            line_label("r", Some(&line)),
            format!("r — {branch}   ↑2 ↓1")
        );
    }
}
