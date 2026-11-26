//! Well-known folders. Every module stores its files under these roots so a
//! version upgrade never loses data (S10 "Configuración guardada").

use std::path::PathBuf;
use tauri::{AppHandle, Manager};

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    p
}

/// `%APPDATA%/com.captiontool.app` — settings, database, logs.
pub fn data_dir(app: &AppHandle) -> PathBuf {
    ensure(app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("CaptionTool")))
}

/// `%LOCALAPPDATA%/com.captiontool.app` — caches and downloaded tools.
pub fn local_dir(app: &AppHandle) -> PathBuf {
    ensure(app.path().app_local_data_dir().unwrap_or_else(|_| data_dir(app)))
}

pub fn settings_file(app: &AppHandle) -> PathBuf {
    data_dir(app).join("settings.json")
}

pub fn db_file(app: &AppHandle) -> PathBuf {
    data_dir(app).join("captiontool.db")
}

pub fn logs_dir(app: &AppHandle) -> PathBuf {
    ensure(data_dir(app).join("logs"))
}

/// Captured images kept for the capture history.
pub fn captures_dir(app: &AppHandle) -> PathBuf {
    ensure(data_dir(app).join("captures"))
}

/// Clipboard images and thumbnails.
pub fn clipboard_dir(app: &AppHandle) -> PathBuf {
    ensure(data_dir(app).join("clipboard"))
}

/// Dictation audio sessions (auto-deleted after 48 h).
pub fn sessions_dir(app: &AppHandle) -> PathBuf {
    ensure(data_dir(app).join("sessions"))
}

/// In-progress recording segments (used for crash recovery).
pub fn recordings_work_dir(app: &AppHandle) -> PathBuf {
    ensure(local_dir(app).join("recordings"))
}

/// Replay-buffer ring segments.
pub fn replay_work_dir(app: &AppHandle) -> PathBuf {
    ensure(local_dir(app).join("replay"))
}

/// Downloaded helper tools (ffmpeg, whisper.cpp, models).
pub fn tools_dir(app: &AppHandle) -> PathBuf {
    ensure(local_dir(app).join("tools"))
}

/// Thumbnails served to the UI.
pub fn thumbs_dir(app: &AppHandle) -> PathBuf {
    ensure(local_dir(app).join("thumbs"))
}

/// Temporary files (print jobs, drag sources).
pub fn temp_dir(app: &AppHandle) -> PathBuf {
    ensure(local_dir(app).join("tmp"))
}

/// `Videos/CaptionTool` — finished recordings.
pub fn videos_dir(app: &AppHandle) -> PathBuf {
    ensure(
        app.path()
            .video_dir()
            .unwrap_or_else(|_| data_dir(app))
            .join("CaptionTool"),
    )
}

/// `Pictures/CaptionTool` — default folder for saved captures.
pub fn pictures_dir(app: &AppHandle) -> PathBuf {
    ensure(
        app.path()
            .picture_dir()
            .unwrap_or_else(|_| data_dir(app))
            .join("CaptionTool"),
    )
}

/// Timestamp used in file names: `2026-11-26 16.05.33`.
pub fn file_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H.%M.%S").to_string()
}
