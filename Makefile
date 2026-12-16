# Commitment — developer convenience targets.
# Requires: bun, cargo (with rustfmt + clippy components).
# Rust coverage also needs cargo-llvm-cov (`brew install cargo-llvm-cov`).
# Run `make help` to list all targets.

.PHONY: help dev build check lint format test test-frontend test-backend test-watch test-coverage \
        rust-check rust-lint rust-test rust-fmt rust-doc rust-coverage rust-coverage-html \
        clean install update ci

## Show all available targets
help:
	@grep -E '^## ' Makefile | sed 's/## //'

## Install all dependencies (frontend + Rust toolchain components)
install:
	bun install
	rustup component add rustfmt clippy llvm-tools-preview

## Start the app in development mode (hot reload)
dev:
	bunx tauri dev

## Build a production release for the current platform
## Mirrors the release CI: injects the real Apple Team ID into entitlements.plist
## before building (restoring the __APPLE_TEAM_ID__ placeholder afterwards so the
## tracked file never stays dirty) and requires a real embedded.provisionprofile.
build:
	@test -f ~/.tauri/commitment.key || { echo "Missing ~/.tauri/commitment.key (Tauri updater signing private key). See 'Local Release Builds' in README.md."; exit 1; }
	@test -f ~/.tauri/commitment.password || { echo "Missing ~/.tauri/commitment.password (password for commitment.key). See 'Local Release Builds' in README.md."; exit 1; }
	@test -f ~/.tauri/commitment.team_id || { echo "Missing ~/.tauri/commitment.team_id (your Apple Team ID, e.g. WEEZR2L997). See 'Local Release Builds' in README.md."; exit 1; }
	@test -f ~/.tauri/commitment.signing_identity || { echo "Missing ~/.tauri/commitment.signing_identity (your codesign identity, e.g. 'Developer ID Application: Name (TEAMID)'). See 'Local Release Builds' in README.md."; exit 1; }
	@test -s src-tauri/embedded.provisionprofile || { echo "Missing/empty src-tauri/embedded.provisionprofile. See 'Local Release Builds' in README.md."; exit 1; }
	@cp src-tauri/entitlements.plist src-tauri/entitlements.plist.bak
	@trap 'mv src-tauri/entitlements.plist.bak src-tauri/entitlements.plist' EXIT; \
	sed -i '' "s/__APPLE_TEAM_ID__/$$(cat ~/.tauri/commitment.team_id)/" src-tauri/entitlements.plist; \
	TAURI_SIGNING_PRIVATE_KEY=$$(cat ~/.tauri/commitment.key) \
	TAURI_SIGNING_PRIVATE_KEY_PASSWORD=$$(cat ~/.tauri/commitment.password) \
	APPLE_TEAM_ID=$$(cat ~/.tauri/commitment.team_id) \
	APPLE_SIGNING_IDENTITY=$$(cat ~/.tauri/commitment.signing_identity) \
	KEYCHAIN_ACCESS_GROUP=$$(cat ~/.tauri/commitment.team_id).software.devotion.commitment \
	bunx tauri build

# ── Frontend ──────────────────────────────────────────────────────────────────

## Run all frontend checks: svelte-check, tsc, eslint, prettier
check:
	bun run check
	bunx tsc --noEmit
	bunx eslint src/
	bunx prettier --check src/

## Run ESLint and Prettier checks only
lint:
	bunx eslint src/
	bunx prettier --check src/

## Auto-fix formatting with Prettier
format:
	bunx prettier --write src/

## Run all tests, frontend and backend
test: test-frontend test-backend

## Run frontend tests once
test-frontend:
	bun run test

## Run backend (Rust) tests once
test-backend:
	cargo test --manifest-path src-tauri/Cargo.toml

## Run the end-to-end UI flow tests (rebase, conflicts, auth)
test-e2e:
	bun run test:e2e

## Run frontend tests in watch mode
test-watch:
	bun run test:watch

## Run frontend tests with coverage report
test-coverage:
	bun run test:coverage

# ── Rust ──────────────────────────────────────────────────────────────────────

## Run rustfmt check, clippy, and cargo test
rust-check:
	cargo fmt --check --manifest-path src-tauri/Cargo.toml
	cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
	$(MAKE) test-backend

## Run Clippy linter (warnings as errors)
rust-lint:
	cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings

## Run Rust test suite (alias for test-backend)
rust-test: test-backend

## Run Rust tests with a per-file coverage summary (needs cargo-llvm-cov)
rust-coverage:
	cargo llvm-cov --manifest-path src-tauri/Cargo.toml --lib --summary-only

## Rust coverage as an HTML report, opened in the browser
rust-coverage-html:
	cargo llvm-cov --manifest-path src-tauri/Cargo.toml --lib --html --open

## Auto-fix Rust formatting
rust-fmt:
	cargo fmt --manifest-path src-tauri/Cargo.toml

## Build and verify Rust documentation
rust-doc:
	cargo doc --manifest-path src-tauri/Cargo.toml --no-deps

# ── Combined ──────────────────────────────────────────────────────────────────

## Run all checks — frontend and Rust (equivalent to CI)
ci: check rust-check

## Remove all build artefacts
clean:
	cargo clean --manifest-path src-tauri/Cargo.toml
	rm -rf node_modules .svelte-kit src-tauri/target

## Update all dependencies to their latest compatible versions
update:
	bun update
	cargo update --manifest-path src-tauri/Cargo.toml
