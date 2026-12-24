//! Erreurs métier de NOVA AI Studio.
use crate::error::ApiError;
use axum::http::StatusCode;

#[derive(Debug, Clone)]
pub struct AIError {
    pub message: String,
    pub status: u16,
}

impl AIError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        Self { message: message.into(), status }
    }
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(message, 400)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(message, 404)
    }
}

impl std::fmt::Display for AIError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AIError {}

impl From<AIError> for ApiError {
    fn from(err: AIError) -> Self {
        ApiError::new(StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_REQUEST), err.message)
    }
}

impl From<std::io::Error> for AIError {
    fn from(err: std::io::Error) -> Self {
        AIError::new(format!("Erreur d'entrée/sortie : {err}"), 500)
    }
}
