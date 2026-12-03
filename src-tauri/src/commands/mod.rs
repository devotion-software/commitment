//! Tauri command handlers. These are thin: they resolve the repo registry from
//! managed state, delegate to the `git` module, and map domain errors to the
//! serialisable `AppError` at the boundary.

pub mod advanced;
pub mod config;
pub mod credentials;
pub mod fonts;
pub mod forge;
pub mod git;
pub mod history;
pub mod notifications;
pub mod secrets;
pub mod themes;
