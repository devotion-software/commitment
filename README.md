# Commitment

A native, keyboard-first desktop Git client, built with **Tauri v2** (Rust) and
**Svelte 5**. Inspired by GitHub Desktop's approachability and Gitfox's
power-user depth — every git operation fast, visual, and fully reachable without
the mouse.

See [`docs/PLAN.md`](docs/PLAN.md) for the full design and phased roadmap.

## Status

Milestones **M0 (scaffolding)** and **M1 (core git loop)** are implemented:

- Open a repository (validated via the backend) as a workspace tab
- Working-tree status with whole-file **stage / unstage / discard**
- **Commit** (and amend) with an empty-message guard
- **Branches**: list, create, checkout, delete, rename
- **Remotes**: list/add, and **fetch / pull / push** (fast-forward + merge)
- **Unified diff** viewer for staged and unstaged changes
- Multi-tab shell, light/dark/high-contrast themes (core tokens shared with
  Rowmance)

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

## Local Release Builds (macOS)

Signed/notarised builds (M11) will read credentials from `~/.tauri/`, using
Commitment's **own** Developer ID identity and updater keypair (separate from
Rowmance's):

- `~/.tauri/commitment.key` / `.password` — Tauri updater signing key
- `~/.tauri/commitment.team_id` — Apple Team ID
- `~/.tauri/commitment.signing_identity` — codesign identity
- `src-tauri/embedded.provisionprofile` — provisioning profile

`make build` injects these and the Team ID into `entitlements.plist` at build
time (restoring the placeholder afterwards).

## License

MIT (pending final decision — see plan §24).
