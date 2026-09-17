// Prevents additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod db;
mod error;
mod git;
mod watcher;

use db::ConfigStore;
use git::RepoRegistry;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{Emitter, Manager};
use watcher::WatcherManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        // NOTE: the updater plugin is intentionally not initialised yet — it
        // requires a `plugins.updater` config (pubkey + endpoints) that is set
        // up in M11 (Distribution). Initialising it now panics on the missing
        // config. Re-enable alongside the release pipeline.
        .setup(|app| {
            build_menu(app)?;
            app.manage(RepoRegistry::new());
            app.manage(WatcherManager::new());
            // Initialise the config/session store synchronously at startup.
            let config = tauri::async_runtime::block_on(ConfigStore::init())
                .expect("failed to initialise config database");
            app.manage(config);
            Ok(())
        })
        .on_menu_event(|app, event| {
            // Relay menu selections to the frontend, which owns the actions.
            let _ = app.emit("menu", event.id().0.clone());
        })
        .invoke_handler(tauri::generate_handler![
            // Repo lifecycle
            commands::git::open_repo,
            commands::git::clone_repo,
            commands::git::close_repo,
            // Status & staging
            commands::git::get_status,
            commands::git::stage_file,
            commands::git::unstage_file,
            commands::git::discard_changes,
            commands::git::stage_hunk,
            commands::git::unstage_hunk,
            commands::git::discard_hunk,
            commands::git::stage_lines,
            commands::git::unstage_lines,
            commands::git::discard_lines,
            // Diff
            commands::git::get_file_diff,
            // Commit
            commands::git::create_commit,
            commands::git::amend_commit,
            // Branches
            commands::git::list_branches,
            commands::git::create_branch,
            commands::git::checkout_branch,
            commands::git::delete_branch,
            commands::git::rename_branch,
            // Remotes
            commands::git::list_remotes,
            commands::git::add_remote,
            commands::git::fetch,
            commands::git::pull,
            commands::git::push,
            // History / graph
            commands::history::get_commit_graph,
            commands::history::get_commit,
            commands::history::get_commit_diff,
            // Session / config
            commands::config::load_session,
            commands::config::save_session,
            commands::config::list_recent_repos,
            commands::config::remove_recent_repo,
            commands::config::get_setting,
            commands::config::set_setting,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Commitment");
}

/// Build the native application menu. Selections are emitted to the frontend via
/// the `menu` event (see `on_menu_event`).
fn build_menu(app: &tauri::App) -> tauri::Result<()> {
    let settings = MenuItem::with_id(app, "settings", "Settings", true, Some("cmd+,"))?;
    let check_updates = MenuItem::with_id(
        app,
        "check-updates",
        "Check for Updates…",
        true,
        None::<&str>,
    )?;
    let app_menu = Submenu::with_items(
        app,
        "Commitment",
        true,
        &[
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &check_updates,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;

    let open_repo = MenuItem::with_id(app, "open-repo", "Open Repository…", true, Some("cmd+o"))?;
    let clone_repo = MenuItem::with_id(app, "clone-repo", "Clone Repository…", true, None::<&str>)?;
    let file_menu = Submenu::with_items(app, "File", true, &[&open_repo, &clone_repo])?;

    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let command_palette = MenuItem::with_id(
        app,
        "command-palette",
        "Command Palette",
        true,
        Some("cmd+k"),
    )?;
    let toggle_sidebar =
        MenuItem::with_id(app, "toggle-sidebar", "Toggle Sidebar", true, None::<&str>)?;
    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &command_palette,
            &PredefinedMenuItem::separator(app)?,
            &toggle_sidebar,
        ],
    )?;

    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;

    let menu = Menu::with_items(
        app,
        &[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu],
    )?;
    app.set_menu(menu)?;
    Ok(())
}
