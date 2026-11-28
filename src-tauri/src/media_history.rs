//! Captures & videos history (Settings › Capturas y video, Historial tab).
//! Written by the capture and recording modules; the UI shows the last 12.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::error::{args, ok, AppError, AppResult};

pub const EVENT_CHANGED: &str = "media:changed";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Image,
    Video,
}

impl MediaKind {
    fn as_str(&self) -> &'static str {
        match self {
            MediaKind::Image => "image",
            MediaKind::Video => "video",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub id: String,
    pub kind: MediaKind,
    /// Absolute path of the image/video file.
    pub path: String,
    /// Absolute path of a small PNG thumbnail (may be empty).
    pub thumb: String,
    pub created_at: i64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub transcript: Option<String>,
    pub has_audio: bool,
    /// Computed on read: the file no longer exists.
    #[serde(default)]
    pub missing: bool,
}

impl MediaItem {
    pub fn new(kind: MediaKind, path: &Path) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            path: path.to_string_lossy().to_string(),
            thumb: String::new(),
            created_at: crate::db::now_ms(),
            width: 0,
            height: 0,
            duration_ms: 0,
            transcript: None,
            has_audio: false,
            missing: false,
        }
    }
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS media_history (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            path TEXT NOT NULL,
            thumb TEXT NOT NULL DEFAULT '',
            created_at INTEGER NOT NULL,
            width INTEGER NOT NULL DEFAULT 0,
            height INTEGER NOT NULL DEFAULT 0,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            transcript TEXT,
            has_audio INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS media_history_created ON media_history(created_at DESC);
        CREATE INDEX IF NOT EXISTS media_history_path ON media_history(path);";

pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    crate::db::conn(app).execute_batch(
        SCHEMA,
    )?;
    Ok(())
}

pub fn add(app: &AppHandle, item: &MediaItem) -> AppResult<()> {
    crate::db::conn(app).execute(
        "INSERT OR REPLACE INTO media_history (id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        rusqlite::params![
            item.id,
            item.kind.as_str(),
            item.path,
            item.thumb,
            item.created_at,
            item.width,
            item.height,
            item.duration_ms as i64,
            item.transcript,
            item.has_audio as i32
        ],
    )?;
    let _ = app.emit(EVENT_CHANGED, ());
    Ok(())
}

/// Update the transcript of a video item (set later by background transcription).
pub fn set_transcript(app: &AppHandle, id: &str, transcript: &str) -> AppResult<()> {
    crate::db::conn(app).execute("UPDATE media_history SET transcript = ?2 WHERE id = ?1", rusqlite::params![id, transcript])?;
    let _ = app.emit(EVENT_CHANGED, ());
    Ok(())
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<MediaItem> {
    let kind: String = r.get(1)?;
    let path: String = r.get(2)?;
    Ok(MediaItem {
        id: r.get(0)?,
        kind: if kind == "video" { MediaKind::Video } else { MediaKind::Image },
        missing: !Path::new(&path).exists(),
        path,
        thumb: r.get(3)?,
        created_at: r.get(4)?,
        width: r.get(5)?,
        height: r.get(6)?,
        duration_ms: r.get::<_, i64>(7)? as u64,
        transcript: r.get(8)?,
        has_audio: r.get::<_, i32>(9)? != 0,
    })
}

pub fn list(app: &AppHandle, limit: u32, offset: u32) -> AppResult<Vec<MediaItem>> {
    let conn = crate::db::conn(app);
    let mut st = conn.prepare(
        "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio
         FROM media_history ORDER BY created_at DESC LIMIT ?1 OFFSET ?2",
    )?;
    let items = st.query_map(rusqlite::params![limit, offset], row)?.filter_map(Result::ok).collect();
    Ok(items)
}

pub fn get(app: &AppHandle, id: &str) -> AppResult<MediaItem> {
    let conn = crate::db::conn(app);
    conn.query_row(
        "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio FROM media_history WHERE id = ?1",
        [id],
        row,
    )
    .map_err(|_| AppError::new("not_found", "Ese elemento ya no está en el historial."))
}

/// Find by file path (used when the clipboard panel trims/edits an item).
pub fn find_by_path(app: &AppHandle, path: &str) -> Option<MediaItem> {
    let conn = crate::db::conn(app);
    conn.query_row(
        "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio FROM media_history WHERE path = ?1",
        [path],
        row,
    )
    .ok()
}

/// Copy an item again: images as pixels, videos as a file (+ transcript).
pub fn copy_item(app: &AppHandle, item: &MediaItem) -> AppResult<()> {
    let path = PathBuf::from(&item.path);
    if !path.exists() {
        return Err(AppError::new("missing_file", "El archivo ya no existe."));
    }
    match item.kind {
        MediaKind::Image => {
            let img = image::open(&path).map_err(|e| AppError::new("decode", "No se pudo abrir la imagen").with_detail(e.to_string()))?;
            let rgba = img.to_rgba8();
            let bmp = crate::platform::Bitmap::from_rgba(rgba.width(), rgba.height(), rgba.as_raw());
            crate::platform::clipboard_set_image(&bmp, false).map_err(AppError::from)?;
            crate::toast::success(app, "Copiado");
        }
        MediaKind::Video => {
            let s = crate::settings::get(app);
            let text = if s.clipboard.include_transcript_on_copy { item.transcript.as_deref() } else { None };
            let files = crate::recording::video_clipboard_files(app, &path);
            crate::platform::clipboard_set_files(&files, text, false).map_err(AppError::from)?;
            crate::toast::success(app, "Video copiado para pegar");
        }
    }
    Ok(())
}

pub fn remove(app: &AppHandle, id: &str) -> AppResult<()> {
    crate::db::conn(app).execute("DELETE FROM media_history WHERE id = ?1", [id])?;
    let _ = app.emit(EVENT_CHANGED, ());
    Ok(())
}

#[derive(Deserialize)]
struct ListArgs {
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    offset: u32,
}

fn default_limit() -> u32 {
    12
}

#[derive(Deserialize)]
struct IdArgs {
    id: String,
}

pub async fn rpc(app: &AppHandle, method: &str, a: Value) -> AppResult<Value> {
    match method {
        "list" => {
            let a: ListArgs = args(a)?;
            ok(list(app, a.limit.min(500), a.offset)?)
        }
        "copy" => {
            let a: IdArgs = args(a)?;
            let item = get(app, &a.id)?;
            copy_item(app, &item)?;
            ok(true)
        }
        "open" => {
            let a: IdArgs = args(a)?;
            let item = get(app, &a.id)?;
            crate::platform::open_path(Path::new(&item.path)).map_err(AppError::from)?;
            ok(true)
        }
        "reveal" => {
            let a: IdArgs = args(a)?;
            let item = get(app, &a.id)?;
            crate::platform::reveal_path(Path::new(&item.path)).map_err(AppError::from)?;
            ok(true)
        }
        "remove" => {
            let a: IdArgs = args(a)?;
            remove(app, &a.id)?;
            ok(true)
        }
        _ => Err(AppError::unknown_method("media", method)),
    }
}

#[cfg(test)]
mod schema_tests {
    use super::SCHEMA;

    #[test]
    fn lookup_by_path_uses_an_index() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let plan: String = c
            .query_row("EXPLAIN QUERY PLAN SELECT id FROM media_history WHERE path = ?1", ["x"], |r| r.get(3))
            .unwrap();
        assert!(plan.contains("media_history_path"), "{plan}");
    }
}
