//! Error type shared by every RPC handler.
//!
//! Errors cross the IPC boundary as `{ code, message, detail }` so the UI can
//! show a short, human message and keep the technical detail behind a click.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    /// Stable machine code (e.g. `groq_key_missing`, `busy_recording`).
    pub code: String,
    /// Short user-facing message, Spanish.
    pub message: String,
    /// Optional technical detail (HTTP body, OS error...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into(), detail: None }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn bad_args(detail: impl std::fmt::Display) -> Self {
        Self::new("bad_args", "Datos inválidos").with_detail(detail.to_string())
    }

    pub fn unknown_method(module: &str, method: &str) -> Self {
        Self::new("unknown_method", "Acción desconocida").with_detail(format!("{module}.{method}"))
    }

    pub fn internal(detail: impl std::fmt::Display) -> Self {
        Self::new("internal", "Algo salió mal").with_detail(detail.to_string())
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.detail {
            Some(d) => write!(f, "[{}] {} ({})", self.code, self.message, d),
            None => write!(f, "[{}] {}", self.code, self.message),
        }
    }
}

impl std::error::Error for AppError {}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        // Preserve an AppError that was wrapped in anyhow.
        match e.downcast::<AppError>() {
            Ok(app) => app,
            Err(e) => AppError::internal(format!("{e:#}")),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::bad_args(e)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::new("db", "Error de base de datos").with_detail(e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::new("io", "Error de archivo").with_detail(e.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        AppError::internal(e)
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// Deserialize RPC args into a typed struct with a clear error.
pub fn args<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> AppResult<T> {
    let v = if v.is_null() { serde_json::json!({}) } else { v };
    serde_json::from_value(v).map_err(AppError::bad_args)
}

/// Serialize a handler result.
pub fn ok<T: Serialize>(v: T) -> AppResult<serde_json::Value> {
    serde_json::to_value(v).map_err(AppError::internal)
}
