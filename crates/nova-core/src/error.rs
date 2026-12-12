use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum NovaError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("file not found: {0}")]
    NotFound(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("not a playable media file: {0}")]
    NotMedia(String),
}

pub type Result<T> = std::result::Result<T, NovaError>;

/// Error shape sent to the frontend: a stable `code` the UI can switch on plus a human message.
#[derive(Debug, Serialize, Clone)]
pub struct UiError {
    pub code: &'static str,
    pub message: String,
}

impl From<&NovaError> for UiError {
    fn from(e: &NovaError) -> Self {
        let code = match e {
            NovaError::Db(_) => "db",
            NovaError::Io(_) => "io",
            NovaError::Json(_) => "json",
            NovaError::Invalid(_) => "invalid",
            NovaError::NotFound(_) => "not_found",
            NovaError::PermissionDenied(_) => "permission_denied",
            NovaError::NotMedia(_) => "not_media",
        };
        UiError {
            code,
            message: e.to_string(),
        }
    }
}
