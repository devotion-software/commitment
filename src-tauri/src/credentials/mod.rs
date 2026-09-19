//! Credentials, accounts and SSH.
//!
//! - [`keychain`] — OS keychain storage for tokens/passphrases (never on disk).
//! - [`accounts`] — linked-account model + per-remote account resolution.
//! - [`oauth`]    — OAuth device flow for GitHub/GitLab sign-in.
//! - [`identity`] — fetch the authenticated user's identity from a forge.
//! - [`ssh`]      — SSH key detection / ed25519 generation / agent registration.
//! - [`upload`]   — upload an SSH public key to a forge.

pub mod accounts;
pub mod identity;
pub mod keychain;
pub mod oauth;
pub mod ssh;
pub mod upload;
