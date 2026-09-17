# Commitment — Project Plan

## Table of Contents

1. [Project Overview](#1-project-overview)
2. [Tech Stack](#2-tech-stack)
3. [Architecture Overview](#3-architecture-overview)
4. [Directory Structure](#4-directory-structure)
5. [Local Data Storage](#5-local-data-storage)
6. [Tauri Command Surface](#6-tauri-command-surface)
7. [Rust Backend Design](#7-rust-backend-design)
8. [Frontend Architecture](#8-frontend-architecture)
9. [Feature Breakdown](#9-feature-breakdown)
10. [Layout System](#10-layout-system)
11. [Theme System (shared with Rowmance)](#11-theme-system-shared-with-rowmance)
12. [Keyboard Shortcut System](#12-keyboard-shortcut-system)
13. [Credentials, Accounts & SSH](#13-credentials-accounts--ssh)
14. [Forge Integration (GitHub/GitLab/Bitbucket)](#14-forge-integration-githubgitlabbitbucket)
15. [Conflict Resolution UX](#15-conflict-resolution-ux)
16. [Secret Detection](#16-secret-detection)
17. [Background Behavior & Notifications](#17-background-behavior--notifications)
18. [Development Standards & CI](#18-development-standards--ci)
19. [Distribution & Signing](#19-distribution--signing)
20. [Accessibility](#20-accessibility)
21. [Phased Implementation Plan](#21-phased-implementation-plan)
22. [Key Design Decisions](#22-key-design-decisions)
23. [Risk Register](#23-risk-register)
24. [Dependency Reference](#24-dependency-reference)

---

## 1. Project Overview

**Commitment** is a native, keyboard-first desktop Git client, built with Tauri v2 (Rust backend) and Svelte 5 (frontend) — the same foundation as [Rowmance](../../rowmance), Commitment's sister app. It's inspired by GitHub Desktop's approachability and Gitfox's power-user feature depth, aiming to make every git operation — from a simple commit to an interactive rebase — fast, visual, and fully reachable without touching the mouse.

### Goals

- A daily-driver git client that is *fully featured*, not a simplified subset — interactive rebase, stash, submodules, worktrees, LFS, cherry-pick, bisect, and commit signing are all in scope, not deferred indefinitely.
- Keyboard-first, with a fully user-remappable keybinding system from day one (no hardcoded scheme).
- Multi-repo, tab-based workspace (Gitfox-style) — several repos open and instantly switchable.
- Deep forge integration: in-app PR/MR review (diffs, comments, CI checks, merge) for GitHub, GitLab, and Bitbucket, including self-hosted/enterprise instances.
- A visual commit graph (branch topology, like GitKraken/Gitfox) as the default history view, with a simple linear list as a switchable alternative.
- Fully themeable, sharing a common core CSS-variable token vocabulary with Rowmance so theme files are portable between the two apps.
- Secure credential storage via OS keychain, with OAuth device-flow sign-in for forges and in-app SSH key management.
- Built-in secret detection that warns before committing likely credentials/keys.
- Native, fast, no Electron overhead — comfortable on large/monorepo-scale working trees.
- Fully offline-capable for all local git operations; only push/pull/fetch/forge features require connectivity.
- Open source (license TBD, defaulting to MIT-style).

### Non-Goals (v1)

- Plugin/extension system (revisit post-v1 if there's demand).
- General-purpose code review tooling beyond what's needed for PR/MR review (i.e. not a full code-hosting replacement).
- Team/cloud sync of app settings across machines (local config only, consistent with Rowmance).

---

## 2. Tech Stack

### Runtime and Build

| Layer | Choice | Notes |
|---|---|---|
| Desktop runtime | Tauri | v2, mirrors Rowmance |
| Backend language | Rust | stable |
| Frontend language | TypeScript via Svelte | Svelte 5 (runes API) |
| Package manager | bun | latest stable |
| Bundler | Vite | via `@tauri-apps/cli` |

### Rust Crates

| Crate | Purpose |
|---|---|
| `git2` (libgit2 bindings) | Core git engine — repo state, refs, commits, branches, diff, merge, rebase (step-driven), stash, worktrees, submodules |
| `keyring` | OS keychain access for PATs, SSH passphrases — same pattern as Rowmance |
| `notify` | Native filesystem watching (FSEvents/inotify/ReadDirectoryChangesW) for instant status refresh without polling |
| `tauri-plugin-updater` | Auto-update via GitHub Releases |
| `tauri-plugin-fs` | Filesystem access (theme files, repo trees) |
| `tauri-plugin-dialog` | Native file/folder open dialogs (clone/open repo) |
| `tauri-plugin-notification` | Native OS notifications (CI status, PR comments, incoming changes) |
| `tauri-plugin-global-shortcut` | Optional global hotkey to summon the app |
| `ssh-key` + system `ssh-agent` integration | SSH key generation (ed25519) and agent registration |
| `reqwest` (rustls) | HTTP client for GitHub/GitLab/Bitbucket REST/GraphQL APIs |
| `oauth2` | OAuth device-flow authentication against GitHub/GitLab |
| `serde` + `serde_json` | IPC and config serialisation |
| `tokio` | Async runtime |
| `sqlx` (sqlite) | Local config/session database, consistent with Rowmance's approach |
| `uuid` | ID generation |
| `anyhow` / `thiserror` | Error propagation / typed domain errors |
| `dashmap` | Concurrent registry of open repo handles across tabs |
| Secret-scanning rule engine | Regex/entropy-based detection (custom, or vendored gitleaks-style rule set) run pre-commit |

### Frontend npm Packages

| Package | Purpose |
|---|---|
| Svelte 5 | UI framework (runes) |
| A virtualization library (e.g. `svelte-virtual` or custom) | Virtualized commit graph/list and file trees for large-repo performance |
| A diffing/highlighting layer (e.g. CodeMirror 6 or Monaco, TBD) | Diff rendering, syntax highlighting, and the built-in 3-way merge editor |
| Command palette component (custom, shared design language with Rowmance) | Cmd+K universal search/actions |

---

## 3. Architecture Overview

- **Multi-repo tabs**: each open repository is a tab in a single window; tabs persist across restarts (session restore). Each tab owns an independent Svelte store tree and a corresponding Rust-side repo handle (`git2::Repository` + cached status) keyed by path, held in a `dashmap` registry so background refresh (file watcher events, background fetch/CI polling) can update the right tab even if it's not focused.
- **Backend-owned git state**: all `git2` interaction happens in Rust; the frontend never touches the filesystem or git objects directly. Commands are invoked over Tauri IPC and return typed, serialisable structs (status, diff hunks, graph nodes, etc.).
- **File watcher → status refresh pipeline**: `notify` watches each open repo's working tree (respecting `.gitignore`); changes debounce into a status recompute, pushed to the frontend via a Tauri event rather than polled.
- **Forge integration as a provider abstraction**: a `ForgeProvider` trait (GitHub, GitHub Enterprise, GitLab.com, self-managed GitLab, Bitbucket) implements PR/MR listing, CI status, review comments, and merge — generic remotes with no matching provider simply get no PR/CI panel, core git still works fully.
- **Background service**: a lightweight always-resident piece (menu bar/tray icon) keeps polling/webhook-listening for CI status and PR activity on repos the user has opted into notifications for, independent of whether a window is open.
- **Secret scanner as a pre-commit hook stage**: runs against staged hunks before a commit is created, surfaces warnings inline in the commit UI (not a hard block, but a clear confirm-to-proceed step).

---

## 4. Directory Structure

```
commitment/
├── src/                        # Svelte frontend
│   ├── lib/
│   │   ├── components/         # UI components (sidebar, diff view, graph, PR panel, palette...)
│   │   ├── stores/              # Per-tab repo state, settings, keybindings, theme
│   │   ├── commands/            # Command palette action registry
│   │   └── keybindings/         # Default keymaps + remap engine
│   ├── styles/
│   │   ├── core-tokens.css      # Shared base tokens (see §11) — kept in sync with Rowmance
│   │   ├── variables.css        # Commitment-specific token extensions (diff/graph/conflict colors)
│   │   └── themes/               # Built-in themes (light, dark, high-contrast, ...)
│   └── routes/
├── src-tauri/
│   ├── src/
│   │   ├── git/                  # git2 wrapper: status, diff, branch, rebase, stash, worktree, submodule, LFS
│   │   ├── forge/                # ForgeProvider trait + GitHub/GitLab/Bitbucket implementations
│   │   ├── credentials/          # keyring + OAuth device flow + SSH key management
│   │   ├── secrets/               # Secret-detection rule engine
│   │   ├── watcher/               # notify-based file watching per repo
│   │   ├── notifications/         # Background polling + native notification dispatch
│   │   ├── db/                    # sqlx-backed local config/session store
│   │   └── commands/              # Tauri command handlers (thin, delegate to above modules)
│   └── tauri.conf.json
└── docs/
    └── PLAN.md
```

---

## 5. Local Data Storage

Following Rowmance's convention, user data lives in `~/.config/commitment/` (or the platform-appropriate AppData folder):

- `config.sqlite` — known repositories, tab/session state, recently opened list, per-repo notification opt-in, cached PR/CI status, linked forge accounts (account metadata only — tokens live in the OS keychain, never in this file).
- `settings.json` — application settings: active theme, keybinding overrides, diff view preferences (unified/split), commit-graph vs. list default, secret-detection rule toggles.
- `themes/` — user-created/custom CSS-variable theme files, same format as Rowmance's.

Credentials (PATs, OAuth tokens, SSH passphrases) are never written to disk in plain form — stored via the OS keychain (`keyring` crate / Tauri keychain plugin), matching Rowmance exactly.

---

## 6. Tauri Command Surface

Grouped by domain (illustrative, not exhaustive):

- **Repo lifecycle**: `open_repo`, `clone_repo`, `close_tab`, `list_recent_repos`
- **Status & staging**: `get_status`, `stage_file`, `unstage_file`, `stage_hunk`, `unstage_hunk`, `discard_changes`
- **Commit**: `create_commit`, `amend_commit`, `get_commit_template` (secret scan runs as part of `create_commit`'s pipeline)
- **Branches**: `list_branches`, `create_branch`, `checkout_branch`, `delete_branch`, `rename_branch`
- **History/graph**: `get_commit_graph`, `get_commit_diff`, `search_commits`
- **Remote**: `fetch`, `pull`, `push`, `list_remotes`, `add_remote`
- **Rebase**: `start_interactive_rebase`, `rebase_next_step`, `rebase_reorder`, `rebase_edit`, `rebase_squash`, `rebase_drop`, `rebase_continue`, `rebase_abort`
- **Stash**: `stash_save`, `stash_list`, `stash_apply`, `stash_pop`, `stash_drop`
- **Submodules**: `list_submodules`, `add_submodule`, `update_submodule`
- **Worktrees**: `list_worktrees`, `add_worktree`, `remove_worktree`
- **Cherry-pick / bisect**: `cherry_pick`, `bisect_start`, `bisect_mark`, `bisect_reset`
- **LFS**: `lfs_status`, `lfs_track`, `lfs_pull`
- **Merge/conflicts**: `get_conflicts`, `resolve_hunk`, `mark_resolved`, `open_in_external_editor`
- **Signing**: `list_signing_keys`, `set_signing_key`, `get_signature_status`
- **Forge**: `list_pull_requests`, `get_pr_diff`, `post_pr_comment`, `merge_pr`, `get_ci_status`
- **Accounts/SSH**: `oauth_device_flow_start`, `oauth_device_flow_poll`, `list_ssh_keys`, `generate_ssh_key`, `upload_ssh_key_to_forge`
- **Settings/theme**: `get_settings`, `update_settings`, `list_themes`, `save_custom_theme`, `get_keybindings`, `update_keybindings`

---

## 7. Rust Backend Design

- **`git` module**: thin, well-tested wrappers around `git2` calls, returning serialisable DTOs (never leaking `git2` types across the IPC boundary). Owns the per-repo handle registry (`dashmap<PathBuf, RepoHandle>`), each `RepoHandle` bundling the `git2::Repository`, a cached status snapshot, and a watcher subscription.
- **`forge` module**: a `ForgeProvider` trait (`list_pull_requests`, `get_ci_status`, `merge_pr`, `post_comment`, ...) with concrete implementations per provider (GitHub REST/GraphQL, GitHub Enterprise via configurable base URL, GitLab REST, self-managed GitLab via configurable base URL, Bitbucket Cloud/Server). Repos with a remote matching none of these simply get `None` for their forge provider — core git UI is unaffected.
- **`credentials` module**: wraps `keyring` for token/passphrase storage, implements OAuth device-flow for GitHub/GitLab sign-in, manages multiple linked accounts (so a user can, e.g., have both a personal and work GitHub account and Commitment picks the right one per remote).
- **`secrets` module**: rule-based scanner (common secret patterns + entropy heuristics) run against staged diff hunks before commit creation; returns findings with confidence, surfaced as a non-blocking confirmation step in the commit UI.
- **`watcher` module**: one `notify` watcher per open repo's working tree, debounced and gitignore-aware, emitting Tauri events consumed by the relevant tab's frontend store.
- **`notifications` module**: background scheduler (independent of window focus) polling forge APIs for CI/PR changes on opted-in repos, dispatching native notifications via `tauri-plugin-notification`.
- **`db` module**: `sqlx`-backed local store for session/config state described in §5.

---

## 8. Frontend Architecture

- **Svelte 5 runes** for all state — per-tab repo state (status, current branch, graph, staged hunks) lives in a store scoped to that tab, not global singletons, so multiple repos can be open without cross-talk.
- **View composition**: sidebar (branches/tags/stashes/remotes), central panel (changes/staging view, diff viewer, or commit graph — switchable), right panel (PR/CI details when a forge is linked), bottom status bar, top tab bar.
- **Command palette** (`Cmd+K`): fuzzy-searches commands/actions, branches, files, commits (by message/hash/author), and open repos — the universal entry point. Contextual quick-filters (e.g. a lightweight filter box within the branch list or history view) supplement it for fast in-panel narrowing.
- **Keybinding engine**: default keymap ships out of the box, but every binding is remappable and stored in `settings.json`'s keybindings section (or a dedicated `keybindings.json`, mirroring Rowmance's approach) — the UI never hardcodes a shortcut, it always resolves through the keymap layer.

---

## 9. Feature Breakdown

Full-featured scope, confirmed in scope (sequenced in §21, not deferred indefinitely):

- Clone / open / init repositories
- Status, stage/unstage (whole-file and hunk/line-level interactive staging), discard
- Commit (with secret-detection pre-check), amend
- Branching: create/checkout/rename/delete, branch comparison
- Push/pull/fetch, remote management
- Commit history: full visual branch graph (default) and simple linear list (switchable)
- Diff viewer: side-by-side and unified, syntax-highlighted
- Interactive rebase: reorder, edit, squash, drop, via a visual step-through UI
- Stash: save/list/apply/pop/drop
- Submodules: view/init/update/add
- Worktrees: list/add/remove
- Git LFS: track/untrack, status, pull
- Cherry-pick and guided bisect
- GPG/SSH commit signing management and verification status display
- Merge conflict resolution: built-in 3-way merge editor with per-hunk accept-left/right/both, plus an "open in external editor" escape hatch
- Secret detection before commit
- Multiple account management (per-remote credential/account resolution)
- Deep forge integration: PR/MR listing, diff/comment review, CI status, merge — GitHub (.com + Enterprise), GitLab (.com + self-managed), Bitbucket, generic remotes without forge features
- SSH key detection/generation/upload-to-forge
- OAuth device-flow sign-in
- Full offline support for all local operations
- Session restore (tabs, layout, scroll position) across restarts
- Native filesystem watching for instant, pollless status refresh
- Background monitoring + native notifications for CI/PR activity (configurable per repo)
- Fully themeable UI, shared core tokens with Rowmance
- Fully remappable keybindings + universal command palette

---

## 10. Layout System

- **Tab bar** (top): one tab per open repo, drag-to-reorder, keyboard-navigable (next/prev tab shortcuts).
- **Left sidebar**: current repo's branches, tags, stashes, remotes, submodules/worktrees — collapsible sections, resizable width (bounds consistent with Rowmance's sidebar min/max pattern).
- **Center panel**: mode-switchable between (a) Changes view (staging area + diff viewer) and (b) History view (commit graph or linear list, toggle persisted per user preference).
- **Right panel** (contextual, appears when relevant): PR/MR details, CI checks, review comments — only populated when the current branch/repo has an associated forge PR.
- **Status bar** (bottom): current branch, ahead/behind counts, sync status, background operation indicators (fetching, pushing).
- **Merge conflict mode**: when conflicts are present, the center panel switches to the 3-way merge editor for the selected conflicted file, with a file list to navigate between remaining conflicts.

---

## 11. Theme System (shared with Rowmance)

Rowmance's existing theming is plain CSS custom properties: a master `variables.css` defining the full token set (colors, spacing, typography, radius, shadows, plus its own domain tokens like editor syntax colors and table row colors), with theme files (`light.css`, `dark.css`, etc.) overriding values per `[data-theme='...']` selector, and user themes dropped into `~/.config/rowmance/themes/` following the same pattern.

Commitment adopts a **shared core token set + app-specific extensions** model:

- **Core tokens** (identical name and intended meaning in both apps): background/text/border layers (`--color-bg-primary/secondary/tertiary`, `--color-text-primary/secondary/muted`, `--color-border`...), accent/danger/warning/success, spacing scale, typography, radius scale, shadows, transitions, scrollbar colors. A theme file that only sets core tokens works visually in both apps without modification.
- **App-specific extension tokens**: each app defines additional tokens for its own domain under a clearly namespaced block — Rowmance keeps `--color-editor-*` and `--color-table-*`; Commitment adds `--color-diff-added`, `--color-diff-removed`, `--color-diff-modified`, `--color-conflict-*`, `--color-graph-line-{1..n}` (branch line palette), `--color-commit-graph-node`, `--color-pr-status-{success,failure,pending}`. A theme author sharing a file between apps sets the core tokens once and can optionally add either app's extension block in the same file — each app simply ignores tokens it doesn't recognise.
- **Sync mechanism**: the core token list itself (names + intended semantics, not values) is treated as a small shared contract. Practically, keep a `core-tokens.css` (defines the *variables* with sensible defaults, no theme-specific values) identical in both repos, diffed/synced manually or via a tiny shared script when either app's core vocabulary evolves — no runtime dependency between the two apps, just a maintained convention.
- Built-in themes ship: light, dark, high-contrast (mirroring Rowmance), plus Commitment's own defaults for the diff/graph/conflict extension tokens per built-in theme.
- User custom themes live in `~/.config/commitment/themes/`, loaded the same way Rowmance loads its own.

---

## 12. Keyboard Shortcut System

- Default keymap ships with sensible mnemonic bindings (documented, discoverable via the command palette which always shows the current binding next to each action) but **every binding is remappable from first run** — there is no "hardcoded" tier of shortcuts.
- Bindings stored in user config (`keybindings.json`-style, under `~/.config/commitment/`), loaded into a runtime keymap resolver that the UI consults rather than embedding key combinations in components.
- Conflict detection when remapping (warn if a chosen combination is already bound elsewhere).
- `Cmd+K` command palette is itself rebindable, and searches actions, branches, files, and commits in one place; contextual quick-filter inputs exist within specific panels (branch list, history) for fast local narrowing without opening the full palette.

---

## 13. Credentials, Accounts & SSH

- **Credential storage**: OS keychain via `keyring`/Tauri keychain plugin — no PATs, OAuth tokens, or SSH passphrases ever touch disk in plain form, matching Rowmance's approach exactly.
- **OAuth device flow**: "Sign in with GitHub" / "Sign in with GitLab" using the device authorization grant — no manual PAT pasting required for the common case (PAT entry remains available as a fallback, and is the only option for most self-hosted/Enterprise/Bitbucket setups unless their OAuth app is configured).
- **Multiple accounts**: a user can link more than one account per provider (e.g. personal + work GitHub); Commitment resolves which account/credential to use per-remote based on the linked account's association with that remote's host + a per-repo override when ambiguous.
- **SSH keys**: on first push/clone needing SSH, Commitment detects existing keys in the system SSH agent/`~/.ssh`; if none are found, it offers to generate a new ed25519 key, add it to the agent, and (where a forge account is linked) upload the public key via that provider's API — removing a common first-run friction point.

---

## 14. Forge Integration (GitHub/GitLab/Bitbucket)

- `ForgeProvider` trait implemented for: GitHub.com, GitHub Enterprise (configurable base URL), GitLab.com, self-managed GitLab (configurable base URL), Bitbucket Cloud, Bitbucket Server. Generic remotes (Gitea, Forgejo, plain SSH/HTTP with no matching provider) get full core git functionality with no PR/CI panel.
- Deep integration surface: list PRs/MRs for the current repo/branch, view PR diff and inline review comments in-app, view CI/check status per commit and per PR, merge a PR (respecting the repo's configured merge method), create a PR from a just-pushed branch.
- CI status and PR activity for opted-in repos feed the background notification pipeline (§17).

---

## 15. Conflict Resolution UX

- **Built-in 3-way merge editor** as the default experience: base/ours/theirs shown per conflicted hunk, with accept-left/accept-right/accept-both/manual-edit actions per hunk, keyboard-navigable between conflicts and files.
- **Escape hatch**: "Open in external editor" always available per conflicted file, for users who prefer resolving in VS Code or another configured tool — Commitment picks the resolution back up and marks the file resolved once saved.
- Conflict mode is entered automatically whenever the repo state has unresolved conflicts (post-merge, post-rebase-step, post-cherry-pick), with a persistent file list showing remaining conflicts.

---

## 16. Secret Detection

- Runs against staged hunks as part of the commit pipeline (not a separate manual step) — pattern-based (common token/key formats: AWS keys, private key blocks, generic API key shapes) plus entropy-based heuristics for high-entropy strings.
- Non-blocking by default: surfaces findings inline in the commit dialog with file/line context, requiring explicit confirmation to proceed if a likely secret is detected, rather than hard-blocking the commit (avoids false-positive lockouts while still making the risk visible).
- Rule set configurable/toggleable per repo in settings for cases with known false positives.

---

## 17. Background Behavior & Notifications

- A menu bar/tray-resident background presence (matching GitHub Desktop/Gitfox convention), independent of any open window.
- Per-repo opt-in for background monitoring: polls (or uses webhooks where the forge integration supports them) for CI status changes and new PR/MR comments, dispatching native OS notifications.
- Off by default per repo, so background network activity is opt-in and predictable.

---

## 18. Development Standards & CI

Mirrors Rowmance's toolchain for consistency across both apps:

- `svelte-check`, `tsc`, `eslint`, `prettier` for the frontend; `rustfmt`, `clippy` (warnings-as-errors), `cargo test` for the backend — same `make check` / `make lint` / `make format` / `make rust-check` target conventions.
- **Additive to Rowmance's setup**: an end-to-end UI test layer (e.g. Playwright or WebDriver driving the Tauri window) given how stateful and failure-prone git flows are (rebase-in-progress, conflict states, multi-step forge auth) — these are exactly the flows most worth testing through the real UI rather than only unit-testing the underlying `git2` wrappers.
- `make ci` runs the full matrix (frontend checks + Rust checks + e2e suite) equivalent to what CI runs on PRs.

---

## 19. Distribution & Signing

- Open source (license TBD, defaulting to MIT-style pending final decision).
- macOS builds follow the same mechanism as Rowmance (stable Developer ID signing identity substituted into `entitlements.plist` at build time, credentials read from `~/.tauri/`, notarization via `make build`) but **with Commitment's own separate Apple Developer ID identity and provisioning profile** rather than sharing Rowmance's.
- **Version bumping**: a `scripts/bump-version.sh` matching Rowmance's — bumps `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and the matching `Cargo.lock` entry in one step, with `--commit`/`--tag` flags to commit the bump and create the annotated `vX.Y.Z` tag in one command.
- **Release workflow**: a tag-triggered `.github/workflows/release.yml` mirroring Rowmance's — pushing a `v[0-9]+.[0-9]+.[0-9]+` tag runs `tauri-apps/tauri-action` on macOS, building a `universal-apple-darwin` binary, injecting the Apple Team ID/provisioning profile/signing secrets at CI time (never committed), publishing a **draft** GitHub Release for manual review before publishing, with `updaterJsonKeepUniversal` so the updater manifest matches. A separate cache-warmup workflow (Rust dependency prebuild on `main` pushes touching `src-tauri`) keeps release/CI builds fast, same as Rowmance.
- **Auto-update**: `tauri-plugin-updater` checking GitHub Releases, using Commitment's own updater signing keypair (`~/.tauri/commitment.key`/`.password`, distinct from Rowmance's), same mechanism otherwise.
- Secrets required in CI (GitHub Actions repo secrets, per-app): `TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)`, `APPLE_CERTIFICATE(_PASSWORD)`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`/`APPLE_PASSWORD`/`APPLE_TEAM_ID`, `APPLE_PROVISIONING_PROFILE_BASE64` — all separate values from Rowmance's, consistent with the separate signing identity decision (§22).

---

## 20. Accessibility

- Standard baseline: semantic HTML/ARIA roles throughout, full keyboard operability (a natural consequence of the keyboard-first design goal), respect for `prefers-reduced-motion`, and a high-contrast built-in theme (mirroring Rowmance's).
- Custom-rendered views with no native semantic equivalent (commit graph, diff viewer, merge editor) get deliberate ARIA-equivalent structure (e.g. list semantics + descriptive labels for graph nodes) rather than being purely canvas/visual with no accessible fallback — not a dedicated screen-reader-first redesign, but not ignored either.

---

## 21. Phased Implementation Plan

No fixed calendar — side-project pace, phases ordered so each milestone produces something genuinely usable before the next begins.

**M0 — Scaffolding**
Tauri v2 + Svelte 5 project setup mirroring Rowmance's tooling (Makefile, CI, lint/format config); core token CSS file shared/copied from Rowmance; basic window chrome, tab bar shell.

**M1 — Core git loop (single repo)**
Open/clone repo, status, stage/unstage whole files, commit, branch list/checkout/create, push/pull/fetch, basic unified diff viewer. This alone is a usable, if minimal, daily driver.

**M2 — Multi-repo tabs & history**
Tab bar with multiple repos, session restore on relaunch, native file watching replacing any interim polling, commit graph view (full graph + simple list toggle), search/command palette (global + contextual).

**M3 — Staging & diff depth**
Hunk/line-level interactive staging, side-by-side diff mode, discard granularity (hunk-level), syntax highlighting in diffs.

**M4 — Advanced git operations**
Interactive rebase UI, stash management, cherry-pick, guided bisect, submodules, worktrees, GPG/SSH signing management, Git LFS.

**M5 — Conflict resolution**
Built-in 3-way merge editor, external-editor escape hatch, conflict-mode navigation across files.

**M6 — Credentials, accounts & SSH**
OS keychain integration, OAuth device flow for GitHub/GitLab, multi-account resolution, SSH key detection/generation/upload.

**M7 — Secret detection**
Pre-commit scanning pipeline, inline findings UI, configurable rule set.

**M8 — Forge integration (deep)**
`ForgeProvider` trait + GitHub/GitHub Enterprise/GitLab/self-managed GitLab/Bitbucket implementations; PR/MR listing, diff/comment review, CI status, merge.

**M9 — Background & notifications**
Menu bar/tray presence, per-repo notification opt-in, background CI/PR polling, native notifications.

**M10 — Theming & keybinding polish**
Full built-in theme set (light/dark/high-contrast) with Commitment's extension tokens, custom theme loading from `~/.config/commitment/themes/`, complete remappable keybinding UI with conflict detection.

**M11 — Testing, accessibility & distribution**
E2E test suite covering the stateful flows (rebase, conflicts, auth), accessibility pass, signed/notarized macOS build pipeline with Commitment's own Developer ID identity, Windows/Linux build validation.

---

## 22. Key Design Decisions

| Decision | Choice | Rationale |
|---|---|---|
| Git backend | Pure `git2`/libgit2, no CLI shell-out | Simpler single-path architecture; libgit2's step-driven rebase/stash/worktree APIs cover the full-featured scope without needing a second code path. Revisit only if a specific libgit2 gap (e.g. a hook-fidelity issue) forces it. |
| Repo model | Tabs, multiple repos open at once | Matches Gitfox-style workflow the user favors over GitHub Desktop's single-repo switcher. |
| Theme compatibility | Shared core tokens + app-specific extensions | Balances true drop-in portability for the common design system against each app needing its own domain-specific tokens (diff/graph colors vs. editor/table colors). |
| Commit history default | Full branch graph, switchable to simple list | Graph view is the more powerful default; list mode remains available for those who prefer GitHub Desktop's minimalism. |
| Keybindings | Fully remappable from day one, no hardcoded tier | Keyboard-first is a core identity of the app, not a bolt-on. |
| Conflict resolution | Built-in 3-way editor + external editor escape hatch | Keeps users in-app by default without forcing it for people with a strong existing editor preference. |
| Signing identity | Separate from Rowmance | Keeps the two apps' distribution/security posture independent even though build tooling is shared. |
| Telemetry | Opt-in crash reporting only, no usage analytics | Respects privacy while still giving the maintainer visibility into real-world crashes. |

---

## 23. Risk Register

| Risk | Impact | Mitigation |
|---|---|---|
| Full-featured-from-start scope inflates time-to-first-usable-build | Delayed daily-driver readiness | Phased plan (§21) front-loads a genuinely usable core loop in M1–M2 before advanced features begin. |
| libgit2 hook/credential-helper/signing fidelity gaps vs. real git | Subtle behavioral mismatches (e.g. a custom pre-commit hook not firing as expected) | Track known libgit2 limitations; if a specific gap becomes a real problem, selectively shell out to system git for that one operation rather than a wholesale architecture change. |
| Forge API surface (5+ providers/variants) is a lot of integration surface to maintain | Maintenance burden, API drift | `ForgeProvider` trait keeps implementations isolated; ship GitHub first (most-used, best-documented API), add others incrementally. |
| Commit graph rendering performance on very large/monorepo-scale histories | Sluggish history view undermines "fast, native" goal | Virtualized rendering, background/incremental graph computation, explicit large-repo performance target carried through design (per earlier decision). |
| Secret-detection false positives eroding trust or false negatives missing real leaks | Either alert fatigue or false sense of security | Non-blocking confirm-to-proceed UX, configurable rule set, treat as a safety net rather than a guarantee. |
| Two independent signing identities (Rowmance vs. Commitment) doubles Apple Developer setup/maintenance | More credential/cert management overhead | Document the setup once (per-app `~/.tauri/<app>.*` files, matching Rowmance's existing convention), same Makefile pattern reused verbatim. |

---

## 24. Dependency Reference

See §2 for the full crate/package list. Notable choices deferred to implementation time (not yet locked in):

- Diff/merge-editor rendering library (CodeMirror 6 vs. Monaco vs. custom) — evaluate against bundle size and 3-way-merge-editor feasibility.
- Virtualization library for large commit graphs/file trees.
- Specific secret-detection rule set (hand-rolled vs. vendoring/porting a known ruleset like gitleaks').
- Final OSS license text (MIT vs. Apache-2.0 vs. other permissive option).
