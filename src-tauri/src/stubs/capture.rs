//! STUB of the capture module — the public API other modules rely on.
//! The real module (src/capture/) must keep every signature below.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use tauri::{AppHandle, WebviewWindow};

use crate::error::{AppError, AppResult};
use crate::rpc::ProtoResponse;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureMode {
    /// Screenshot → editor (or copy on release).
    Image,
    /// Pick an area / screen for a screen recording → `recording::start_with`.
    Video,
}

/// Create tables, load state. Called once in setup.
pub fn init(_app: &AppHandle) -> anyhow::Result<()> {
    Ok(())
}

/// Create the hidden overlay windows (one per monitor) so the first capture is instant.
pub fn prewarm(_app: &AppHandle) {}

/// Freeze every monitor and show the selection overlay.
pub fn start(app: &AppHandle, _mode: CaptureMode) {
    crate::toast::error(app, "La captura no está disponible en esta compilación.");
}

/// Open an existing image file in the capture editor (clipboard panel "Editar").
pub fn open_image_editor(app: &AppHandle, _path: PathBuf) {
    crate::toast::error(app, "El editor no está disponible en esta compilación.");
}

/// An overlay is currently on screen.
pub fn is_active(_app: &AppHandle) -> bool {
    false
}

pub async fn rpc(_app: &AppHandle, _window: &WebviewWindow, method: &str, _args: Value) -> AppResult<Value> {
    Err(AppError::unknown_method("capture", method))
}

pub async fn rpc_bin(_app: &AppHandle, _window: &WebviewWindow, method: &str, _args: Value, _body: Vec<u8>) -> AppResult<Value> {
    Err(AppError::unknown_method("capture", method))
}

/// `http://ct.localhost/capture/<path>`
pub fn protocol(_app: &AppHandle, _path: &str) -> Option<ProtoResponse> {
    None
}

/// Window event hook: `true` = prevent the close.
pub fn on_close_requested(_app: &AppHandle, _label: &str) -> bool {
    false
}
