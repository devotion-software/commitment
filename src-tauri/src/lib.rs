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
mod tray;
mod watcher;
mod windows;

use db::ConfigStore;
use git::bisect::BisectManager;
use git::RepoRegistry;
use notifications::NotificationManager;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{Emitter, Manager};
use watcher::WatcherManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            build_menu(app)?;
            app.manage(RepoRegistry::new());
            app.manage(WatcherManager::new());
            app.manage(BisectManager::new());
            app.manage(NotificationManager::new());
            app.manage(credentials::keychain::Keychain::os());
            app.manage(credentials::flows::DeviceFlows::new());
            app.manage(windows::WindowRepos::new());
            // Initialise the config/session store synchronously at startup.
            let config = tauri::async_runtime::block_on(ConfigStore::init())
                .expect("failed to initialise config database");
            app.manage(config);
            // After the config store: the menu bar lists the saved repos.
            tray::build(app)?;
            // Start background monitoring for opted-in repos.
            notifications::poller::spawn(app.handle().clone());
            Ok(())
        })
        .on_menu_event(|app, event| {
            // Relay menu selections to the window in front, which owns the
            // actions (each window listens for its own).
            let id = event.id().0.clone();
            if id == "new-window" {
                let _ = windows::open(app, None);
                return;
            }
            match windows::focused_window(app) {
                Some(w) => {
                    let _ = app.emit_to(w.label(), "menu", id);
                }
                None => {
                    let _ = app.emit("menu", id);
                }
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                windows::closed(window.app_handle(), window.label());
            }
        })
        .invoke_handler(tauri::generate_handler![
            set_menu_items,
            windows::this_window,
            windows::set_window_repo,
            windows::focus_window_showing,
            windows::open_window,
            windows::restore_windows,
            tray::set_tray_status,
            tray::tray_repos,
            tray::tray_action,
            tray::tray_fit,
            // Repo lifecycle
            commands::git::open_repo,
            commands::git::find_parent_repo,
            commands::git::clone_repo,
            commands::git::init_repo,
            commands::git::link_folder_to_remote,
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
            commands::git::set_git_identity,
            commands::git::contributors,
            commands::git::amend_commit,
            // Branches
            commands::git::list_branches,
            commands::git::branch_stats,
            commands::git::branch_stats_quick,
            commands::git::check_branch_merges,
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
            commands::git::cancel_transfer,
            commands::git::add_to_gitignore,
            commands::git::list_tags,
            commands::git::create_tag,
            commands::git::delete_tag,
            commands::git::checkout_tag,
            commands::git::push_tag,
            commands::git::rename_remote,
            commands::git::remove_remote,
            commands::git::set_remote_url,
            commands::git::set_upstream,
            commands::git::fetch,
            commands::git::pull,
            commands::git::pull_branch,
            commands::git::pull_settings,
            commands::git::commit_template,
            commands::git::set_pull_strategy,
            commands::git::push,
            commands::git::push_to_commit,
            // History / graph
            commands::history::get_commit_graph,
            commands::history::file_history,
            commands::history::get_commit,
            commands::history::get_commit_files,
            commands::history::get_commit_file_diff,
            commands::history::search_commits,
            commands::history::search_history,
            commands::history::blame_file,
            commands::advanced::reflog,
            commands::forge::submit_review,
            commands::forge::set_pr_open,
            commands::forge::mark_pr_ready,
            commands::forge::set_pr_auto_merge,
            commands::advanced::last_operation,
            commands::advanced::restore_ref,
            commands::history::list_tree_files,
            commands::history::compare_branches,
            commands::history::compare_file_diff,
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
            commands::advanced::stash_save_with,
            commands::advanced::stash_list,
            commands::advanced::stash_overview,
            commands::advanced::stash_file_diff,
            commands::advanced::stash_switch_and_restore,
            commands::advanced::stash_to_branch,
            commands::advanced::stash_rename,
            commands::advanced::stash_apply,
            commands::advanced::stash_pop,
            commands::advanced::stash_drop,
            commands::advanced::stash_restore,
            // Cherry-pick
            commands::advanced::cherry_pick,
            commands::advanced::checkout_commit,
            commands::advanced::revert_commit,
            commands::advanced::undo_last_commit,
            commands::advanced::reset_preview,
            commands::advanced::reset_to_commit,
            commands::advanced::cherry_pick_onto,
            commands::advanced::move_commits,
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
            commands::advanced::take_conflict_side,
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
            commands::credentials::reauthorize_account,
            commands::credentials::has_account_token,
            // OAuth
            commands::credentials::oauth_device_flow_start,
            commands::credentials::oauth_device_flow_poll,
            commands::credentials::oauth_device_flow_end,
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
            commands::forge::list_pull_request_page,
            commands::forge::get_pr_diff,
            commands::forge::get_ci_status,
            commands::forge::my_pull_requests,
            commands::forge::list_account_repos,
            commands::forge::create_forge_repo,
            commands::forge::list_ci_runs,
            commands::forge::list_ci_jobs,
            commands::forge::get_ci_job_log,
            commands::forge::rerun_ci_run,
            commands::forge::get_pr_comments,
            commands::forge::get_pr_reviews,
            commands::forge::get_pr_details,
            commands::forge::fetch_forge_image,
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
            commands::notifications::get_notify_kinds,
            commands::notifications::set_notify_kinds,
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
        .build(tauri::generate_context!())
        .expect("error while building Commitment")
        .run(|app, event| {
            // Windows closing as the app quits stay saved for next launch.
            if let tauri::RunEvent::ExitRequested { .. } = event {
                app.state::<windows::WindowRepos>().set_quitting();
            }
        });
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
    let new_window = MenuItem::with_id(app, "new-window", "New Window", true, Some("cmd+shift+n"))?;
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &new_window,
            &PredefinedMenuItem::separator(app)?,
            &open_repo,
            &init_repo,
            &clone_repo,
        ],
    )?;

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
    // screen). Labels and keys here are only the defaults: the page rewrites
    // them from the keymap (`set_menu_items`), and the keys themselves are
    // handled by the page (`menu_shortcuts_display_only`).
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

    // The views' own keys: single letters, which only switch while you aren't
    // typing (in-app keybindings). The menu shows them but leaves the keys to
    // the page — see `view_menu_shortcuts_display_only`.
    let show_changes = MenuItem::with_id(app, "show-changes", "Show Changes", true, Some("c"))?;
    let show_history = MenuItem::with_id(app, "show-history", "Show History", true, Some("h"))?;
    let show_branches = MenuItem::with_id(app, "show-branches", "Show Branches", true, Some("b"))?;
    let show_stashes = MenuItem::with_id(app, "show-stashes", "Show Stashes", true, Some("s"))?;
    let show_prs = MenuItem::with_id(app, "show-prs", "Show Pull Requests", true, Some("p"))?;
    let show_checks = MenuItem::with_id(app, "show-checks", "Show Checks", true, Some("k"))?;
    let command_palette = MenuItem::with_id(
        app,
        "command-palette",
        "Command Palette",
        true,
        Some("cmd+k"),
    )?;
    let show_repositories =
        MenuItem::with_id(app, "show-repositories", "Repos", true, None::<&str>)?;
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
            &show_checks,
            &PredefinedMenuItem::separator(app)?,
            &command_palette,
            &show_repositories,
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
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(|| {
            menu_shortcuts_display_only(&["File", "Repository", "View"]);
        });
    }
    Ok(())
}

/// A native menu item's new wording and key, from the keymap.
#[derive(serde::Deserialize)]
struct MenuItemUpdate {
    id: String,
    text: String,
    accelerator: Option<String>,
}

/// Word and key the menu's items as the keymap does, again after every remap,
/// so the menu never shows (or, in the app menu, fires) a stale key. A key the
/// menu can't show is left off; the item still works from the menu.
#[tauri::command]
fn set_menu_items<R: tauri::Runtime>(app: tauri::AppHandle<R>, items: Vec<MenuItemUpdate>) {
    let Some(menu) = app.menu() else {
        return;
    };
    let Ok(menus) = menu.items() else {
        return;
    };
    for update in items {
        let item = menus.iter().find_map(|kind| match kind {
            tauri::menu::MenuItemKind::Submenu(sub) => match sub.get(update.id.as_str()) {
                Some(tauri::menu::MenuItemKind::MenuItem(item)) => Some(item),
                _ => None,
            },
            _ => None,
        });
        let Some(item) = item else {
            continue;
        };
        let _ = item.set_text(&update.text);
        if item.set_accelerator(update.accelerator.as_deref()).is_err() {
            let _ = item.set_accelerator(None::<&str>);
        }
    }
}

/// Let the menus titled `titles` show their items' shortcuts without taking
/// the keys. A menu shortcut takes its key before the page sees it, so a plain
/// letter there (the View menu's C, H, B…) would stop that letter being typed
/// in the commit message or a filter, and a remapped one would still fire.
/// Their delegate claims no key equivalents, so every key reaches the page,
/// where the in-app keybindings (which step aside while you're typing, and
/// which every item in these menus has) act on it. Choosing the items from the
/// menu still works. The app menu and Edit keep their keys (⌘Q, ⌘C…).
#[cfg(target_os = "macos")]
fn menu_shortcuts_display_only(titles: &[&str]) {
    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, NSObject, Sel};
    use objc2::{msg_send, sel, ClassType};
    use std::ffi::CStr;
    use std::sync::OnceLock;

    struct Class(&'static AnyClass);
    // SAFETY: a registered class is immutable and lives for the whole process.
    unsafe impl Send for Class {}
    unsafe impl Sync for Class {}
    static CLASS: OnceLock<Option<Class>> = OnceLock::new();

    extern "C-unwind" fn no_key_equivalent(
        _: &AnyObject,
        _: Sel,
        _menu: *mut AnyObject,
        _event: *mut AnyObject,
        // `id *` and `SEL *` (unused, so untyped here).
        _target: *mut std::ffi::c_void,
        _action: *mut std::ffi::c_void,
    ) -> Bool {
        Bool::NO
    }

    let Some(class) = CLASS
        .get_or_init(|| {
            let mut builder =
                ClassBuilder::new(c"CommitmentDisplayOnlyShortcuts", NSObject::class())?;
            // SAFETY: matches NSMenuDelegate's
            // `- (BOOL)menuHasKeyEquivalent:forEvent:target:action:`.
            unsafe {
                builder.add_method(
                    sel!(menuHasKeyEquivalent:forEvent:target:action:),
                    no_key_equivalent as extern "C-unwind" fn(_, _, _, _, _, _) -> _,
                );
            }
            Some(Class(builder.register()))
        })
        .as_ref()
    else {
        return;
    };

    // SAFETY: plain AppKit calls on the main thread (run_on_main_thread); the
    // delegate object is leaked on purpose (NSMenu holds its delegate weakly).
    unsafe {
        let Some(ns_app) = AnyClass::get(c"NSApplication") else {
            return;
        };
        let app: *mut AnyObject = msg_send![ns_app, sharedApplication];
        let main: *mut AnyObject = msg_send![app, mainMenu];
        if main.is_null() {
            return;
        }
        let count: isize = msg_send![main, numberOfItems];
        for i in 0..count {
            let item: *mut AnyObject = msg_send![main, itemAtIndex: i];
            let name: *mut AnyObject = msg_send![item, title];
            let utf8: *const std::ffi::c_char = msg_send![name, UTF8String];
            if utf8.is_null() {
                continue;
            }
            let Ok(title) = CStr::from_ptr(utf8).to_str() else {
                continue;
            };
            if !titles.contains(&title) {
                continue;
            }
            let submenu: *mut AnyObject = msg_send![item, submenu];
            if submenu.is_null() {
                continue;
            }
            let delegate: *mut AnyObject = msg_send![class.0, new];
            let _: () = msg_send![submenu, setDelegate: delegate];
        }
    }
}
