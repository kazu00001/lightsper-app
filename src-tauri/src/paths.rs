//! Well-known folders. Every module stores its files under these roots so a
//! version upgrade never loses data (S10 "Configuración guardada").

use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::AppHandle;

static ROOTS: OnceLock<crate::dir_rename::Roots> = OnceLock::new();

/// First thing on startup: move the old CaptionTool folders to their
/// Lightsper names (see dir_rename) and settle the folders to use.
pub fn init(app: &AppHandle) {
    if ROOTS.set(crate::dir_rename::run(app)).is_err() {
        log::warn!("folders: settled before the move ran; using them until the next start");
    }
}

fn roots(app: &AppHandle) -> &'static crate::dir_rename::Roots {
    ROOTS.get_or_init(|| crate::dir_rename::resolve(app))
}

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    p
}

/// `%APPDATA%/com.lightsper.app` — settings, database, logs.
pub fn data_dir(app: &AppHandle) -> PathBuf {
    ensure(roots(app).data.clone().unwrap_or_else(|| std::env::temp_dir().join("Lightsper")))
}

/// `%LOCALAPPDATA%/com.lightsper.app` — caches and downloaded tools.
pub fn local_dir(app: &AppHandle) -> PathBuf {
    ensure(roots(app).local.clone().unwrap_or_else(|| data_dir(app)))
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

/// `Videos/Lightsper` — finished recordings.
pub fn videos_dir(app: &AppHandle) -> PathBuf {
    ensure(roots(app).videos.clone().unwrap_or_else(|| data_dir(app).join("Videos")))
}

/// `Pictures/Lightsper` — default folder for saved captures.
pub fn pictures_dir(app: &AppHandle) -> PathBuf {
    ensure(roots(app).pictures.clone().unwrap_or_else(|| data_dir(app).join("Pictures")))
}

/// Timestamp used in file names: `2026-11-26 16.05.33`.
pub fn file_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H.%M.%S").to_string()
}
