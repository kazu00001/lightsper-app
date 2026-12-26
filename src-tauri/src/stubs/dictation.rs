//! STUB of the dictation module — the public API other modules rely on.
//! The real module (src/dictation/) must keep every signature below.

use serde_json::Value;
use tauri::{AppHandle, WebviewWindow};

use crate::error::{AppError, AppResult};

/// The real helpers: pure code the recording module uses too.
#[path = "../dictation/dsp.rs"]
pub(crate) mod dsp;

pub fn init(_app: &AppHandle) -> anyhow::Result<()> {
    Ok(())
}

/// Create the hidden floating folder window.
pub fn prewarm(_app: &AppHandle) {}

/// Global hotkey: start when idle, stop + transcribe when recording/paused.
pub fn toggle(app: &AppHandle) {
    crate::toast::error(app, "El dictado no está disponible en esta compilación.");
}

/// Recording, paused or transcribing (blocks hotkey edits).
pub fn is_busy(_app: &AppHandle) -> bool {
    false
}

/// Open the full recorder window.
pub fn open_recorder(_app: &AppHandle) {}

/// Open the recorder window on its "Transcribir archivo" tab.
pub fn open_transcribe_file(_app: &AppHandle) {}

/// Transcribe a WAV/MP3/... file with the configured engine (used by the
/// recording module for "Voz de los videos"). Returns the corrected text.
pub async fn transcribe_path(_app: &AppHandle, _path: &std::path::Path) -> AppResult<String> {
    Err(AppError::new("unavailable", "El dictado no está disponible en esta compilación."))
}

/// One transcribed sentence and when it starts (ms from the audio start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub start_ms: u64,
    pub text: String,
}

impl Segment {
    pub fn new(start_ms: u64, text: impl Into<String>) -> Self {
        Self { start_ms, text: text.into() }
    }
}

/// Like `transcribe_path`, with the start time of each sentence.
pub async fn transcribe_path_timed(_app: &AppHandle, _path: &std::path::Path) -> AppResult<Vec<Segment>> {
    Err(AppError::new("unavailable", "El dictado no está disponible en esta compilación."))
}

pub async fn rpc(_app: &AppHandle, _window: &WebviewWindow, method: &str, _args: Value) -> AppResult<Value> {
    Err(AppError::unknown_method("dictation", method))
}
