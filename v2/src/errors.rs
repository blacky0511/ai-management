//! Stable error classifications shared by the probe adapters.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorType {
    MissingConfiguration,
    UnconfirmedModelId,
    AuthenticationFailed,
    PermissionDenied,
    ModelNotFound,
    EndpointError,
    Timeout,
    NetworkFailed,
    ProviderError,
    InvalidResponse,
}

impl ErrorType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingConfiguration => "missing_configuration",
            Self::UnconfirmedModelId => "unconfirmed_model_id",
            Self::AuthenticationFailed => "authentication_failed",
            Self::PermissionDenied => "permission_denied",
            Self::ModelNotFound => "model_not_found",
            Self::EndpointError => "endpoint_error",
            Self::Timeout => "timeout",
            Self::NetworkFailed => "network_failed",
            Self::ProviderError => "provider_error",
            Self::InvalidResponse => "invalid_response",
        }
    }
}

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid state: {0}")]
    InvalidState(String),
    #[error("policy blocked: {0}")]
    PolicyBlocked(String),
}

pub type CoreResult<T> = Result<T, CoreError>;
