use std::path::Path;

use thiserror::Error;

/// Domain error type shared by the desktop host, CLI, and service crates.
#[derive(Debug, Error)]
pub enum AgentDockError {
    #[error("{context}: {message}")]
    Io { context: String, message: String },

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("unsupported: {0}")]
    Unsupported(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("operation plan expired; create a new plan")]
    PlanExpired,

    #[error("operation plan not found: {0}")]
    PlanNotFound(String),

    #[error("security check failed: {0}")]
    Security(String),

    #[error("parse error in {path}: {message}")]
    Parse { path: String, message: String },

    #[error("network error: {0}")]
    Network(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("authentication failed: {0}")]
    Authentication(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("database error: {0}")]
    Database(String),

    #[error("internal invariant failed: {0}")]
    Internal(String),

    /// The command already printed its machine-readable result before deciding
    /// to exit non-zero. The CLI must not print a second JSON document.
    #[error("{0}")]
    Reported(String),

    #[error("transaction failed and was rolled back: {0}")]
    TransactionRolledBack(String),

    #[error("transaction failed and rollback also failed: original={original}; rollback={rollback}")]
    RollbackFailed { original: String, rollback: String },
}

impl AgentDockError {
    /// Stable machine-readable error code for IPC and CLI exit handling.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io { .. } => "io_error",
            Self::InvalidInput(_) => "invalid_input",
            Self::NotFound(_) => "not_found",
            Self::PermissionDenied(_) => "permission_denied",
            Self::Unsupported(_) => "unsupported",
            Self::Conflict(_) => "conflict",
            Self::PlanExpired => "plan_expired",
            Self::PlanNotFound(_) => "plan_not_found",
            Self::Security(_) => "security_blocked",
            Self::Parse { .. } => "parse_error",
            Self::Network(_) => "network_error",
            Self::Protocol(_) => "protocol_error",
            Self::Authentication(_) => "authentication_failed",
            Self::Cancelled => "cancelled",
            Self::Database(_) => "database_error",
            Self::Internal(_) => "internal_error",
            Self::Reported(_) => "reported_failure",
            Self::TransactionRolledBack(_) => "rolled_back",
            Self::RollbackFailed { .. } => "rollback_failed",
        }
    }

    pub fn io(context: impl Into<String>, error: std::io::Error) -> Self {
        let context = context.into();
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound(format!("{context}: {error}")),
            std::io::ErrorKind::PermissionDenied => Self::PermissionDenied(format!("{context}: {error}")),
            _ => Self::Io {
                context,
                message: error.to_string(),
            },
        }
    }

    pub fn io_path(action: &str, path: &Path, error: std::io::Error) -> Self {
        Self::io(format!("{action} {}", path.display()), error)
    }

    pub fn parse(path: &Path, error: impl std::fmt::Display) -> Self {
        Self::Parse {
            path: path.display().to_string(),
            message: error.to_string(),
        }
    }
}

impl From<std::io::Error> for AgentDockError {
    fn from(error: std::io::Error) -> Self {
        Self::io("I/O error", error)
    }
}

impl From<serde_json::Error> for AgentDockError {
    fn from(error: serde_json::Error) -> Self {
        Self::InvalidInput(format!("JSON error: {error}"))
    }
}

pub type Result<T> = std::result::Result<T, AgentDockError>;
