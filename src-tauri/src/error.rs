use serde::Serialize;
use thiserror::Error;

/// Structured error returned to the frontend via Tauri IPC.
/// Every error has a stable `code` string so the frontend can branch
/// without parsing the human-readable `message`.
#[derive(Debug, Serialize, Clone)]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// Internal domain errors that are converted to `AppError` at command boundaries.
#[derive(Debug, Error)]
pub enum CommitmentError {
    #[error("Git error: {0}")]
    Git(#[from] git2::Error),

    #[error("Database error: {0}")]
    Db(String),

    #[error("Keychain error: {0}")]
    Keychain(String),

    #[error("Authentication error: {0}")]
    Auth(String),

    #[error("Network error: {0}")]
    Network(String),

    #[error("SSH error: {0}")]
    Ssh(String),

    #[error("Repository not found: {0}")]
    RepoNotFound(String),

    #[error("Repository not open: {0}")]
    RepoNotOpen(String),

    #[error("Invalid path: {0}")]
    InvalidPath(String),

    #[error("Not on a branch (detached HEAD)")]
    DetachedHead,

    #[allow(dead_code)]
    #[error("Authentication required for {0}")]
    AuthRequired(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialisation error: {0}")]
    Serialisation(#[from] serde_json::Error),

    /// An operation we declined, with a plain sentence saying why and what to
    /// do instead (shown to the user as-is).
    #[error("{0}")]
    Refused(String),

    /// A commit needs a name and email and git has none (`user.name` /
    /// `user.email` unset, and no linked account chosen).
    #[error("Git doesn't know who you are yet")]
    IdentityRequired,

    /// The forge asked us to slow down; try again after this many seconds.
    #[error("Rate limited for {0}s")]
    RateLimited(u64),

    /// A git hook said no; `output` is what it printed.
    #[error("The {hook} hook stopped it")]
    HookFailed { hook: String, output: String },
}

impl From<CommitmentError> for AppError {
    fn from(err: CommitmentError) -> Self {
        match err {
            // A sign-in turned down: our own sentence, as-is.
            CommitmentError::Git(ref e) if e.code() == git2::ErrorCode::Auth => {
                AppError::new("AUTH_ERROR", e.message().to_string()).with_detail(format!("{e:#}"))
            }
            CommitmentError::Git(ref e) => {
                AppError::new("GIT_ERROR", err.to_string()).with_detail(format!("{e:#}"))
            }
            CommitmentError::Db(ref msg) => AppError::new("DB_ERROR", msg.clone()),
            CommitmentError::Keychain(ref msg) => AppError::new("KEYCHAIN_ERROR", msg.clone()),
            CommitmentError::Auth(ref msg) => AppError::new("AUTH_ERROR", msg.clone()),
            CommitmentError::Network(ref msg) => AppError::new("NETWORK_ERROR", msg.clone()),
            CommitmentError::Ssh(ref msg) => AppError::new("SSH_ERROR", msg.clone()),
            CommitmentError::RepoNotFound(ref path) => {
                AppError::new("REPO_NOT_FOUND", format!("No git repository at {path}"))
            }
            CommitmentError::RepoNotOpen(ref path) => {
                AppError::new("REPO_NOT_OPEN", format!("Repository {path} is not open"))
            }
            CommitmentError::InvalidPath(ref path) => {
                AppError::new("INVALID_PATH", format!("Invalid path: {path}"))
            }
            CommitmentError::DetachedHead => {
                AppError::new("DETACHED_HEAD", "HEAD is not on a branch")
            }
            CommitmentError::AuthRequired(ref remote) => AppError::new(
                "AUTH_REQUIRED",
                format!("Authentication required for {remote}"),
            ),
            CommitmentError::Io(ref e) => AppError::new("IO_ERROR", e.to_string()),
            CommitmentError::Serialisation(ref e) => {
                AppError::new("SERIALISATION_ERROR", e.to_string())
            }
            CommitmentError::Refused(ref msg) => AppError::new("REFUSED", msg.clone()),
            CommitmentError::RateLimited(secs) => AppError::new(
                "RATE_LIMITED",
                format!(
                    "The server is limiting how often it's asked. Try again in {} minutes.",
                    secs.div_ceil(60).max(1)
                ),
            ),
            CommitmentError::HookFailed {
                ref hook,
                ref output,
            } => AppError::new("HOOK_FAILED", format!("The {hook} hook stopped it."))
                .with_detail(output.clone()),
            CommitmentError::IdentityRequired => AppError::new(
                "IDENTITY_REQUIRED",
                "Git doesn't know who you are yet. Set your name and email, or commit as a \
                 linked account.",
            ),
        }
    }
}

/// Convenience alias for command results returned across the IPC boundary.
pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_error_new_sets_fields() {
        let err = AppError::new("TEST_CODE", "something went wrong");
        assert_eq!(err.code, "TEST_CODE");
        assert_eq!(err.message, "something went wrong");
        assert!(err.detail.is_none());
    }

    #[test]
    fn app_error_with_detail_sets_detail() {
        let err = AppError::new("E", "msg").with_detail("context here");
        assert_eq!(err.detail.as_deref(), Some("context here"));
    }

    #[test]
    fn repo_not_found_maps_to_code() {
        let err: AppError = CommitmentError::RepoNotFound("/tmp/x".into()).into();
        assert_eq!(err.code, "REPO_NOT_FOUND");
        assert!(err.message.contains("/tmp/x"));
    }

    #[test]
    fn repo_not_open_maps_to_code() {
        let err: AppError = CommitmentError::RepoNotOpen("/tmp/y".into()).into();
        assert_eq!(err.code, "REPO_NOT_OPEN");
    }

    #[test]
    fn detached_head_maps_to_code() {
        let err: AppError = CommitmentError::DetachedHead.into();
        assert_eq!(err.code, "DETACHED_HEAD");
    }

    #[test]
    fn io_error_maps_to_code() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
        let err: AppError = CommitmentError::Io(io).into();
        assert_eq!(err.code, "IO_ERROR");
    }
}
