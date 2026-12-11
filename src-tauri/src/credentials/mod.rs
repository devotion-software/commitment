//! Credentials, accounts and SSH.
//!
//! - [`keychain`] — OS keychain storage for tokens/passphrases (never on disk).
//! - [`dev_store`] — debug builds: secrets in a file, so rebuilds don't prompt.
//! - [`accounts`] — linked-account model + per-remote account resolution.
//! - [`oauth`]    — OAuth device flow for GitHub/GitLab sign-in.
//! - [`identity`] — fetch the authenticated user's identity from a forge.
//! - [`ssh`]      — SSH key detection / ed25519 generation / agent registration.
//! - [`upload`]   — upload an SSH public key to a forge.
//! - [`tokens`]   — an account's access token, renewed before it expires.

pub mod accounts;
#[cfg(debug_assertions)]
pub mod dev_store;
pub mod identity;
pub mod keychain;
pub mod oauth;
pub mod ssh;
pub mod tokens;
pub mod upload;
