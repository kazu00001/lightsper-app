//! Captures & videos history (Settings › Capturas y video, Historial tab).
//! Written by the capture and recording modules; the UI shows the last 12.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::capture::files;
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
        // Filled in by `fill_missing` once the DB lock is released (N4).
        missing: false,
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

/// Mark the items whose file no longer exists. Touches the disk (a sleeping
/// USB or network folder can block), so it must never run under the DB lock.
fn fill_missing(items: &mut [MediaItem]) {
    for it in items {
        it.missing = !Path::new(&it.path).exists();
    }
}

pub fn list(app: &AppHandle, limit: u32, offset: u32) -> AppResult<Vec<MediaItem>> {
    // Read the rows and release the lock first; only then look at the disk (N4).
    let mut items: Vec<MediaItem> = {
        let conn = crate::db::conn(app);
        let mut st = conn.prepare(
            "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio
             FROM media_history ORDER BY created_at DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = st.query_map(rusqlite::params![limit, offset], row)?.filter_map(Result::ok).collect();
        rows
    };
    fill_missing(&mut items);
    Ok(items)
}

pub fn get(app: &AppHandle, id: &str) -> AppResult<MediaItem> {
    let found = {
        let conn = crate::db::conn(app);
        conn.query_row(
            "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio FROM media_history WHERE id = ?1",
            [id],
            row,
        )
    };
    let mut item = found.map_err(|_| AppError::new("not_found", "Ese elemento ya no está en el historial."))?;
    fill_missing(std::slice::from_mut(&mut item));
    Ok(item)
}

/// Find by file path (used when the clipboard panel trims/edits an item).
pub fn find_by_path(app: &AppHandle, path: &str) -> Option<MediaItem> {
    let found = {
        let conn = crate::db::conn(app);
        conn.query_row(
            "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio FROM media_history WHERE path = ?1",
            [path],
            row,
        )
        .ok()
    };
    let mut item = found?;
    fill_missing(std::slice::from_mut(&mut item));
    Some(item)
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

/// Delete the row, then the files the app owns for it (the copied capture in
/// its captures folder and the thumbnail). A capture the user saved elsewhere
/// is never deleted (C2).
pub fn remove(app: &AppHandle, id: &str) -> AppResult<()> {
    let item = get(app, id).ok();
    crate::db::conn(app).execute("DELETE FROM media_history WHERE id = ?1", [id])?;
    if let Some(item) = item {
        delete_owned_files(app, &item);
    }
    let _ = app.emit(EVENT_CHANGED, ());
    Ok(())
}

fn delete_owned_files(app: &AppHandle, item: &MediaItem) {
    let files = files::files_to_delete(
        item.kind == MediaKind::Image,
        &item.path,
        &item.thumb,
        &crate::paths::captures_dir(app),
        &crate::paths::thumbs_dir(app),
    );
    for f in files {
        if let Err(e) = std::fs::remove_file(&f) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("media history: could not delete {}: {e}", f.display());
            }
        }
    }
}

/// Whether files no row points to may be deleted. Never when the session is not
/// on the user's real database (recovered empty, or in memory), when a row could
/// not be read, or when the history is empty: in all three the missing rows say
/// nothing about whether the files are still wanted.
pub(crate) fn orphan_sweep_allowed(db_degraded: bool, rows_all_read: bool, no_rows: bool) -> bool {
    !db_degraded && rows_all_read && !no_rows
}

/// Apply the retention settings to copied captures and sweep orphan files
/// from the app's captures/thumbs folders. Returns (expired items, orphans).
pub fn enforce_retention(app: &AppHandle) -> (usize, usize) {
    let cs = crate::settings::get(app).capture;
    let captures = crate::paths::captures_dir(app);
    let thumbs = crate::paths::thumbs_dir(app);
    let mut rows_all_read = true;
    let rows: Vec<MediaItem> = {
        let conn = crate::db::conn(app);
        let Ok(mut st) = conn.prepare(
            "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio FROM media_history",
        ) else {
            return (0, 0);
        };
        let Ok(it) = st.query_map([], row) else { return (0, 0) };
        let mut rows = Vec::new();
        for r in it {
            match r {
                Ok(r) => rows.push(r),
                Err(e) => {
                    log::warn!("media history: unreadable row ({e}); orphan sweep skipped");
                    rows_all_read = false;
                }
            }
        }
        rows
    };
    // Only captures kept by the app itself are subject to retention.
    let owned: Vec<files::Candidate> = rows
        .iter()
        .filter(|r| r.kind == MediaKind::Image && files::is_direct_child(&captures, Path::new(&r.path)))
        .map(|r| files::Candidate { id: r.id.clone(), created_at: r.created_at })
        .collect();
    let expired = files::select_expired(&owned, crate::db::now_ms(), cs.copied_captures_days, cs.copied_captures_max);
    let mut removed = 0;
    for id in &expired {
        let Some(item) = rows.iter().find(|r| &r.id == id) else { continue };
        let deleted = crate::db::conn(app).execute("DELETE FROM media_history WHERE id = ?1", [id]).unwrap_or(0);
        if deleted > 0 {
            delete_owned_files(app, item);
            removed += 1;
        }
    }
    if !orphan_sweep_allowed(crate::db::is_degraded(), rows_all_read, rows.is_empty()) {
        if removed > 0 {
            let _ = app.emit(EVENT_CHANGED, ());
        }
        return (removed, 0);
    }
    // Orphans: files in our folders that no remaining row points to.
    let alive: Vec<&MediaItem> = rows.iter().filter(|r| !expired.contains(&r.id)).collect();
    let ref_paths: std::collections::HashSet<String> =
        alive.iter().map(|r| files::path_key(Path::new(&r.path))).collect();
    let ref_thumbs: std::collections::HashSet<String> =
        alive.iter().filter(|r| !r.thumb.is_empty()).map(|r| files::path_key(Path::new(&r.thumb))).collect();
    let now = crate::db::now_ms();
    let mut orphans = files::select_orphans(&files::list_files(&captures), &ref_paths, now, files::ORPHAN_MIN_AGE_MS);
    orphans.extend(files::select_orphans(&files::list_files(&thumbs), &ref_thumbs, now, files::ORPHAN_MIN_AGE_MS));
    let mut swept = 0;
    for f in orphans {
        if std::fs::remove_file(&f).is_ok() {
            swept += 1;
        }
    }
    if removed > 0 {
        let _ = app.emit(EVENT_CHANGED, ());
    }
    (removed, swept)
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
            // The disk checks must not run on the async runtime (N4).
            let app = app.clone();
            let items = tauri::async_runtime::spawn_blocking(move || list(&app, a.limit.min(500), a.offset))
                .await
                .map_err(AppError::internal)??;
            ok(items)
        }
        "copy" => {
            let a: IdArgs = args(a)?;
            // Decoding a PNG is CPU work: keep it off the async runtime (N6).
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || -> AppResult<()> {
                let item = get(&app, &a.id)?;
                copy_item(&app, &item)
            })
            .await
            .map_err(AppError::internal)??;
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

#[cfg(test)]
mod sweep_tests {
    use super::orphan_sweep_allowed;

    #[test]
    fn no_orphan_sweep_unless_the_real_history_was_fully_read() {
        // Recovered-empty or in-memory database: every file would look orphaned.
        assert!(!orphan_sweep_allowed(true, true, false));
        // A row failed to decode: its files would look orphaned.
        assert!(!orphan_sweep_allowed(false, false, false));
        // Empty history: nothing to compare the folder against.
        assert!(!orphan_sweep_allowed(false, true, true));
        assert!(orphan_sweep_allowed(false, true, false));
    }
}
