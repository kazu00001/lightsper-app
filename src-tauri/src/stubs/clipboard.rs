//! STUB of the clipboard-history module — the public API other modules rely on.
//! The real module (src/clipboard/) must keep every signature below.

use serde_json::Value;
use tauri::{AppHandle, WebviewWindow};

use crate::error::{AppError, AppResult};
use crate::rpc::ProtoResponse;

pub fn init(_app: &AppHandle) -> anyhow::Result<()> {
    Ok(())
}

/// Create the hidden panel window and start the clipboard listener.
pub fn prewarm(_app: &AppHandle) {}

/// Hotkey / tray: show the panel near the cursor, or hide it.
pub fn toggle_panel(app: &AppHandle) {
    crate::toast::error(app, "El portapapeles no está disponible en esta compilación.");
}

/// Nothing records what is copied in this build.
pub fn pause_history(_on: bool) {}

/// Open the shelf window.
pub fn open_shelf(_app: &AppHandle) {}

pub async fn rpc(_app: &AppHandle, _window: &WebviewWindow, method: &str, _args: Value) -> AppResult<Value> {
    Err(AppError::unknown_method("clipboard", method))
}

/// `http://ct.localhost/clipboard/<path>`
pub fn protocol(_app: &AppHandle, _path: &str) -> Option<ProtoResponse> {
    None
}
