//! STUB of the recording module — the public API other modules rely on.
//! The real module (src/recording/) must keep every signature below.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use tauri::{AppHandle, WebviewWindow};

use crate::error::{AppError, AppResult};
use crate::platform::Rect;

/// What to record, chosen in the capture overlay (video mode).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTarget {
    /// `MonitorInfo.id` of the monitor that contains the area.
    pub monitor_id: String,
    /// Physical px, virtual-desktop coordinates. Full monitor = monitor rect.
    pub rect: Rect,
    pub full_screen: bool,
}

pub fn init(_app: &AppHandle) -> anyhow::Result<()> {
    Ok(())
}

/// Create hidden recording bar/frame windows; start the replay buffer if enabled.
pub fn prewarm(_app: &AppHandle) {}

/// Global hotkey: stop and save when recording, otherwise open the area picker.
pub fn toggle(app: &AppHandle) {
    crate::toast::error(app, "La grabación no está disponible en esta compilación.");
}

/// Called by the capture overlay when the user released the selection.
pub fn start_with(app: &AppHandle, _target: StartTarget) {
    crate::toast::error(app, "La grabación no está disponible en esta compilación.");
}

/// Replay-buffer hotkey: save the last N seconds and open the trimmer.
pub fn replay_save(app: &AppHandle) {
    crate::toast::error(app, "La grabación hacia atrás no está disponible en esta compilación.");
}

/// Open the trimmer for a video file.
pub fn open_trimmer(_app: &AppHandle, _path: PathBuf) {}

/// A screen recording is running (including paused/finishing).
pub fn is_busy(_app: &AppHandle) -> bool {
    false
}

pub async fn rpc(_app: &AppHandle, _window: &WebviewWindow, method: &str, _args: Value) -> AppResult<Value> {
    Err(AppError::unknown_method("recording", method))
}

/// Files to copy for a video: the video, plus its transcript when enabled.
pub fn video_clipboard_files(_app: &AppHandle, video: &std::path::Path) -> Vec<PathBuf> {
    vec![video.to_path_buf()]
}

pub fn running() -> bool {
    false
}
