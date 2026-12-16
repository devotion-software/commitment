# Commitment

A native, keyboard-first desktop Git client, built with **Tauri v2** (Rust) and
**Svelte 5**. Inspired by GitHub Desktop's approachability and Gitfox's
power-user depth — every git operation fast, visual, and fully reachable without
the mouse.

See [`docs/PLAN.md`](docs/PLAN.md) for the full design and phased roadmap.

## Status

Milestones **M0–M4** are implemented:

- **M1 — core loop**: open a repo as a tab, working-tree status with whole-file
  stage/unstage/discard, commit + amend, branches (create/checkout/rename/delete),
  remotes with fetch/pull/push, unified diff viewer.
- **M2 — multi-repo & history**: multi-tab workspace with session restore, native
  file-watching (auto-refresh, no polling), a visual commit graph (graph/list
  toggle), and a `⌘K` command palette.
- **M3 — staging & diff depth**: hunk- and line-level interactive staging/discard,
  side-by-side diff mode, and syntax highlighting.
- **M4 — advanced operations**: interactive rebase (pick/reword/squash/fixup/drop
  + reorder), stash, cherry-pick, guided bisect, worktrees, submodules, GPG/SSH
  signing config + status, and Git LFS track/untrack/pull.
- **M5 — conflict resolution**: automatic conflict mode with a built-in 3-way
  merge editor (per-hunk accept ours/theirs/both/base), external-editor escape
  hatch, cross-file conflict navigation, and continue/abort for the in-progress
  merge / cherry-pick / revert.
- **M6 — credentials, accounts & SSH**: OS-keychain secret storage, linked forge
  accounts with per-remote credential resolution (used automatically by
  fetch/pull/push), OAuth device-flow sign-in for GitHub/GitLab (client IDs from
  `.env` — see `.env.example` — or per-host in Settings → Accounts for
  self-hosted instances) alongside personal-access-token linking, per-repo
  account selection, and SSH key detection / ed25519 generation / agent
  registration / upload-to-forge.
- **M7 — secret detection**: pre-commit scanning of staged changes (regex rules
  for AWS/GitHub/GitLab/Slack/Stripe/Google keys, private-key blocks, JWTs,
  generic assignments, plus a Shannon-entropy heuristic), non-blocking
  confirm-to-proceed findings in the commit box, and a per-repo toggleable rule
  set in repository settings.
- **M8 — forge integration**: a `ForgeProvider` abstraction with GitHub
  (+ Enterprise), GitLab (+ self-managed) and Bitbucket implementations —
  PR/MR listing, **in-app PR diff review** (per-file, syntax-highlighted),
  CI status, review comments (view + post), merge (merge/squash/rebase) and
  create-PR — surfaced in a contextual right-hand PR panel that appears whenever
  the repo's remote is a supported forge.
- **M9 — background & notifications**: a system-tray presence, per-repo opt-in
  background monitoring that polls the forge for PR/CI/comment activity and fires
  native OS notifications on changes (with change detection that stays quiet on
  first observation), independent of any open window.
- **M10 — theming & keybindings**: a titlebar theme picker with built-in themes
  plus user custom themes loaded from `~/.config/commitment/themes/*.css`, and a
  fully remappable keybinding system — every command's chord is user-editable
  with live conflict detection, persisted overrides, per-command reset, and
  shortcuts shown in the command palette.
- **M11 — testing, accessibility & distribution**: an end-to-end UI test layer
  driving real components through the stateful flows (rebase / conflicts / auth),
  an accessibility pass (ARIA structure for the custom diff/graph/merge views,
  labelled controls, reduced-motion + high-contrast support), and a signed,
  notarised macOS release pipeline with in-app auto-update.

**All 11 milestones (M0–M11) are complete.**

Multi-tab shell with light/dark/high-contrast themes (core tokens shared with
Rowmance) throughout.

## Development

Requires [bun](https://bun.sh) and a Rust toolchain (with `rustfmt` + `clippy`).

```sh
make install     # bun install + rustup components
make dev         # run the app with hot reload (bunx tauri dev)
make ci          # everything CI runs: frontend checks + rust fmt/clippy/test
```

Common targets:

| Target              | What it does                                       |
| ------------------- | -------------------------------------------------- |
| `make check`        | svelte-check, tsc, eslint, prettier                |
| `make test`         | frontend (vitest) + backend (cargo test)           |
| `make test-e2e`     | end-to-end UI flow tests (rebase, conflicts, auth) |
| `make lint`         | eslint + prettier check                            |
| `make format`       | prettier --write                                   |
| `make rust-check`   | rustfmt --check + clippy -D warnings + cargo test  |
| `make rust-fmt`     | cargo fmt                                           |

Run `make help` for the full list.

## Architecture

- **Backend (`src-tauri/`)** — all `git2`/libgit2 interaction lives in Rust and
  is exposed as typed Tauri commands. Open repositories are held in a concurrent
  `RepoRegistry` keyed by canonical working-directory path; each git operation
  runs under a per-repo mutex. Domain errors map to a stable, serialisable
  `AppError { code, message, detail }` at the command boundary.
- **Frontend (`src/`)** — Svelte 5 runes. Per-tab repository state lives in a
  `RepoStore` (one per repo path, never a global singleton), which calls the
  typed IPC wrappers in `src/lib/commands/` and drives the changes/diff/branch
  UI.

## Releases & auto-update

Commitment ships signed, notarised macOS builds via GitHub Releases, with
in-app auto-update through `tauri-plugin-updater`. It uses Commitment's **own**
Developer ID identity and updater keypair (entirely separate from Rowmance's).

**Auto-update**: the updater public key lives in `src-tauri/tauri.conf.json`
and the updater manifest is published to
`github.com/devotion-software/commitment/releases/latest/download/latest.json`.
The "Check for Updates…" menu item checks, prompts, and installs+relaunches.

**Release flow**: push a `vX.Y.Z` tag →
[`.github/workflows/release.yml`](.github/workflows/release.yml) runs
`tauri-action` on macOS, builds a `universal-apple-darwin` binary, injects the
signing secrets at CI time, and publishes a **draft** GitHub Release for manual
review. A [cache-warmup workflow](.github/workflows/cache-warmup.yml) prebuilds
Rust deps on `main` pushes. Use `scripts/bump-version.sh X.Y.Z --tag` to bump
every manifest and tag in one step.

**CI secrets** (GitHub Actions, all distinct from Rowmance's):
`TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)`, `APPLE_CERTIFICATE(_PASSWORD)`,
`APPLE_SIGNING_IDENTITY`, `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID`,
`APPLE_PROVISIONING_PROFILE_BASE64`.

### Local release builds

`make build` reads credentials from `~/.tauri/`:

- `~/.tauri/commitment.key` / `.password` — Tauri updater signing key
- `~/.tauri/commitment.team_id` — Apple Team ID
- `~/.tauri/commitment.signing_identity` — codesign identity
- `src-tauri/embedded.provisionprofile` — provisioning profile

It injects the Team ID into `entitlements.plist` at build time (restoring the
`__APPLE_TEAM_ID__` placeholder afterwards so the tracked file never stays
dirty).

## Testing

- `make test` — Rust unit/integration tests (git2 wrappers, forge parsing,
  secret detection, …) + the frontend Vitest suite.
- `make test-e2e` — end-to-end UI flow tests that render the real Svelte
  components (interactive rebase, conflict resolution, account linking) against
  mocked IPC — the stateful flows most worth exercising through the UI.

## License

MIT (pending final decision — see plan §24).
