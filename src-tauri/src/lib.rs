// Prevents additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod credentials;
mod db;
mod error;
mod forge;
mod git;
mod notifications;
mod secrets;
mod watcher;

use db::ConfigStore;
use git::bisect::BisectManager;
use git::RepoRegistry;
use notifications::NotificationManager;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};
use watcher::WatcherManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            build_menu(app)?;
            build_tray(app)?;
            app.manage(RepoRegistry::new());
            app.manage(WatcherManager::new());
            app.manage(BisectManager::new());
            app.manage(NotificationManager::new());
            app.manage(credentials::keychain::Keychain::os());
            // Initialise the config/session store synchronously at startup.
            let config = tauri::async_runtime::block_on(ConfigStore::init())
                .expect("failed to initialise config database");
            app.manage(config);
            // Start background monitoring for opted-in repos.
            notifications::poller::spawn(app.handle().clone());
            Ok(())
        })
        .on_menu_event(|app, event| {
            // Relay menu selections to the frontend, which owns the actions.
            let _ = app.emit("menu", event.id().0.clone());
        })
        .invoke_handler(tauri::generate_handler![
            // Repo lifecycle
            commands::git::open_repo,
            commands::git::find_parent_repo,
            commands::git::clone_repo,
            commands::git::init_repo,
            commands::git::close_repo,
            commands::git::watch_failure,
            // Status & staging
            commands::git::get_status,
            commands::git::stage_file,
            commands::git::unstage_file,
            commands::git::stage_files,
            commands::git::unstage_files,
            commands::git::discard_changes,
            commands::git::discard_files,
            commands::git::stage_hunk,
            commands::git::unstage_hunk,
            commands::git::discard_hunk,
            commands::git::stage_lines,
            commands::git::unstage_lines,
            commands::git::discard_lines,
            // Diff
            commands::git::get_file_diff,
            commands::git::get_file_diff_full,
            commands::git::read_image,
            commands::git::set_staged_lines,
            commands::git::discard_selected_lines,
            // Commit
            commands::git::create_commit,
            commands::git::push_branch,
            commands::git::delete_remote_branch,
            commands::git::checkout_remote_branch,
            commands::git::merge_branch,
            commands::git::git_identity,
            commands::git::contributors,
            commands::git::amend_commit,
            // Branches
            commands::git::list_branches,
            commands::git::branch_stats,
            commands::git::project_info,
            commands::git::project_line_counts,
            commands::git::project_readme,
            commands::git::create_branch,
            commands::git::checkout_branch,
            commands::git::delete_branch,
            commands::git::rename_branch,
            // Remotes
            commands::git::list_remotes,
            commands::git::add_remote,
            commands::git::fetch,
            commands::git::pull,
            commands::git::pull_branch,
            commands::git::push,
            // History / graph
            commands::history::get_commit_graph,
            commands::history::file_history,
            commands::history::get_commit,
            commands::history::get_commit_files,
            commands::history::get_commit_file_diff,
            commands::history::search_commits,
            commands::history::list_tree_files,
            commands::history::compare_branches,
            commands::history::unpushed_commits,
            commands::history::remote_overview,
            // Session / config
            commands::config::load_session,
            commands::config::save_session,
            commands::config::list_recent_repos,
            commands::config::remove_recent_repo,
            commands::config::list_project_groups,
            commands::config::create_project_group,
            commands::config::rename_project_group,
            commands::config::delete_project_group,
            commands::config::set_project_group_order,
            commands::config::set_repo_group,
            commands::config::get_setting,
            commands::config::set_setting,
            // Stash
            commands::advanced::stash_save,
            commands::advanced::stash_list,
            commands::advanced::stash_overview,
            commands::advanced::stash_file_diff,
            commands::advanced::stash_switch_and_restore,
            commands::advanced::stash_to_branch,
            commands::advanced::stash_rename,
            commands::advanced::stash_apply,
            commands::advanced::stash_pop,
            commands::advanced::stash_drop,
            // Cherry-pick
            commands::advanced::cherry_pick,
            commands::advanced::checkout_commit,
            commands::advanced::revert_commit,
            commands::advanced::cherry_pick_onto,
            // Worktrees
            commands::advanced::list_worktrees,
            commands::advanced::add_worktree,
            commands::advanced::remove_worktree,
            commands::advanced::set_worktree_locked,
            // Submodules
            commands::advanced::list_submodules,
            commands::advanced::add_submodule,
            commands::advanced::init_submodule,
            commands::advanced::update_submodule,
            // Signing
            commands::advanced::get_signature_status,
            commands::advanced::get_signing_config,
            commands::advanced::set_signing_config,
            // LFS
            commands::advanced::lfs_status,
            commands::advanced::lfs_track,
            commands::advanced::lfs_untrack,
            commands::advanced::lfs_pull,
            // Interactive rebase
            commands::advanced::rebase_todo,
            commands::advanced::run_rebase,
            // Bisect
            commands::advanced::bisect_start,
            commands::advanced::bisect_mark,
            commands::advanced::bisect_reset,
            commands::advanced::bisect_state,
            // Conflict resolution
            commands::advanced::operation_state,
            commands::advanced::get_conflict,
            commands::advanced::resolve_conflict,
            commands::advanced::mark_resolved,
            commands::advanced::continue_operation,
            commands::advanced::abort_operation,
            commands::advanced::open_in_external_editor,
            // Accounts / credentials
            commands::credentials::list_accounts,
            commands::credentials::link_account,
            commands::credentials::unlink_account,
            commands::credentials::set_account_label,
            commands::credentials::account_orgs,
            commands::credentials::resolve_account,
            commands::credentials::set_account_token,
            commands::credentials::has_account_token,
            // OAuth
            commands::credentials::oauth_device_flow_start,
            commands::credentials::oauth_device_flow_poll,
            commands::credentials::fetch_account_identity,
            // SSH
            commands::credentials::list_ssh_keys,
            commands::credentials::generate_ssh_key,
            commands::credentials::upload_ssh_key_to_forge,
            // Secret detection
            commands::secrets::list_secret_rules,
            commands::secrets::get_disabled_secret_rules,
            commands::secrets::set_disabled_secret_rules,
            commands::secrets::scan_staged_secrets,
            // Forge (PR/MR/CI)
            commands::forge::has_forge,
            commands::forge::list_pull_requests,
            commands::forge::get_pr_diff,
            commands::forge::get_ci_status,
            commands::forge::get_pr_comments,
            commands::forge::get_pr_reviews,
            commands::forge::get_pr_details,
            commands::forge::resolve_pr_thread,
            commands::forge::reply_pr_thread,
            commands::forge::request_pr_review,
            commands::forge::rerun_pr_checks,
            commands::forge::post_pr_comment,
            commands::forge::merge_pr,
            commands::forge::create_pr,
            // Notifications
            commands::notifications::get_notification_optin,
            commands::notifications::set_notification_optin,
            commands::notifications::poll_now,
            // Fonts
            commands::fonts::list_fonts,
            // Themes
            commands::themes::themes_list,
            commands::themes::themes_open,
            commands::themes::themes_read,
            commands::themes::themes_write,
            commands::themes::themes_delete,
            commands::themes::themes_rename,
            commands::themes::themes_duplicate,
            commands::themes::themes_export,
            commands::themes::themes_import,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Commitment");
}

/// Build the native application menu. Selections are emitted to the frontend via
/// the `menu` event (see `on_menu_event`).
fn build_menu(app: &tauri::App) -> tauri::Result<()> {
    let settings = MenuItem::with_id(app, "settings", "Settings", true, Some("cmd+,"))?;
    let manage_accounts = MenuItem::with_id(
        app,
        "manage-accounts",
        "Manage Accounts & SSH Keys…",
        true,
        Some("cmd+shift+a"),
    )?;
    let keybindings = MenuItem::with_id(
        app,
        "keybindings",
        "Keyboard Shortcuts…",
        true,
        None::<&str>,
    )?;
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
            &manage_accounts,
            &keybindings,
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
    let init_repo = MenuItem::with_id(app, "init-repo", "New Repository…", true, Some("cmd+n"))?;
    let clone_repo = MenuItem::with_id(app, "clone-repo", "Clone Repository…", true, None::<&str>)?;
    let file_menu = Submenu::with_items(app, "File", true, &[&open_repo, &init_repo, &clone_repo])?;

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

    // Repository menu — actions operate on the active repo (no-ops on the home
    // screen). Accelerators mirror the in-app keybindings; on macOS the native
    // menu intercepts the chord, so there is no double-firing with the webview.
    let add_remote = MenuItem::with_id(app, "add-remote", "Add Remote…", true, None::<&str>)?;
    let fetch = MenuItem::with_id(app, "fetch", "Fetch", true, None::<&str>)?;
    let pull = MenuItem::with_id(app, "pull", "Pull", true, None::<&str>)?;
    let push = MenuItem::with_id(app, "push", "Push", true, None::<&str>)?;
    let force_push = MenuItem::with_id(app, "force-push", "Force Push…", true, None::<&str>)?;
    let commit = MenuItem::with_id(app, "commit", "Commit", true, None::<&str>)?;
    let commit_all = MenuItem::with_id(
        app,
        "commit-all",
        "Stage All and Commit",
        true,
        None::<&str>,
    )?;
    let stage_all = MenuItem::with_id(app, "stage-all", "Stage All", true, Some("cmd+shift+s"))?;
    let unstage_all =
        MenuItem::with_id(app, "unstage-all", "Unstage All", true, Some("cmd+shift+u"))?;
    let stash = MenuItem::with_id(app, "stash", "Stash All Changes", true, None::<&str>)?;
    let stash_pop = MenuItem::with_id(app, "stash-pop", "Pop Latest Stash", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Refresh", true, Some("cmd+r"))?;
    let bisect = MenuItem::with_id(app, "bisect", "Start Bisect…", true, None::<&str>)?;
    let repo_settings = MenuItem::with_id(
        app,
        "repo-settings",
        "Repository Settings…",
        true,
        None::<&str>,
    )?;
    let repo_menu = Submenu::with_items(
        app,
        "Repository",
        true,
        &[
            &add_remote,
            &fetch,
            &pull,
            &push,
            &force_push,
            &PredefinedMenuItem::separator(app)?,
            &commit,
            &commit_all,
            &stage_all,
            &unstage_all,
            &stash,
            &stash_pop,
            &PredefinedMenuItem::separator(app)?,
            &refresh,
            &PredefinedMenuItem::separator(app)?,
            &bisect,
            &repo_settings,
        ],
    )?;

    let show_changes = MenuItem::with_id(app, "show-changes", "Show Changes", true, Some("cmd+1"))?;
    let show_history = MenuItem::with_id(app, "show-history", "Show History", true, Some("cmd+2"))?;
    let show_branches =
        MenuItem::with_id(app, "show-branches", "Show Branches", true, Some("cmd+3"))?;
    let show_stashes = MenuItem::with_id(app, "show-stashes", "Show Stashes", true, Some("cmd+4"))?;
    let show_prs = MenuItem::with_id(app, "show-prs", "Show Pull Requests", true, Some("cmd+5"))?;
    let command_palette = MenuItem::with_id(
        app,
        "command-palette",
        "Command Palette",
        true,
        Some("cmd+k"),
    )?;
    let toggle_projects = MenuItem::with_id(app, "toggle-projects", "Repos", true, None::<&str>)?;
    let toggle_sidebar = MenuItem::with_id(
        app,
        "toggle-sidebar",
        "Collapse / Expand Sidebar",
        true,
        None::<&str>,
    )?;
    let toggle_details = MenuItem::with_id(
        app,
        "toggle-details",
        "Show / Hide Details",
        true,
        None::<&str>,
    )?;
    // No native accelerators on the panel toggles: their shortcuts are
    // user-remappable in-app keybindings, so the menu just mirrors the action.
    let toggle_file_list = MenuItem::with_id(
        app,
        "toggle-file-list",
        "Toggle File List",
        true,
        None::<&str>,
    )?;
    let toggle_diff_layout = MenuItem::with_id(
        app,
        "toggle-diff-layout",
        "Toggle Unified / Split Diff",
        true,
        None::<&str>,
    )?;
    let cycle_theme =
        MenuItem::with_id(app, "cycle-theme", "Cycle Theme", true, Some("cmd+shift+t"))?;
    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &show_changes,
            &show_history,
            &show_branches,
            &show_stashes,
            &show_prs,
            &PredefinedMenuItem::separator(app)?,
            &command_palette,
            &toggle_projects,
            &PredefinedMenuItem::separator(app)?,
            &toggle_sidebar,
            &toggle_details,
            &toggle_file_list,
            &toggle_diff_layout,
            &PredefinedMenuItem::separator(app)?,
            &cycle_theme,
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
        &[
            &app_menu,
            &file_menu,
            &edit_menu,
            &repo_menu,
            &view_menu,
            &window_menu,
        ],
    )?;
    app.set_menu(menu)?;
    Ok(())
}

/// Build the menu bar / system tray icon: a resident presence that reveals the
/// window and offers a background "check now" + quit, independent of any window.
fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "tray-show", "Show Commitment", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "tray-check", "Check for Activity", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray-quit", "Quit", true, None::<&str>)?;
    let tray_menu = Menu::with_items(
        app,
        &[&show, &PredefinedMenuItem::separator(app)?, &check, &quit],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&tray_menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().0.as_str() {
            "tray-show" => reveal_main_window(app),
            "tray-check" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    notifications::poller::poll_once(&handle).await;
                });
            }
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { .. } = event {
                reveal_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Bring the main window to the foreground (used by the tray).
fn reveal_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}
