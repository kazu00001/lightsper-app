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
    let conn = crate::db::conn(app);
    conn.execute_batch(SCHEMA)?;
    ensure_columns(&conn)?;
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
    if item.kind == MediaKind::Image {
        crate::capture::read_new_captures(app);
    }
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

// ------------------------------------------- text inside captures (S11) ----
//
// Optional ("Buscar dentro de las capturas", `capture.searchText`, off by
// default). `ocr_text` holds what the offline OCR read in a capture: NULL =
// not read yet, "" = read with nothing found, or not readable. Neither is
// read again. The text never leaves this PC and never travels to the page.

/// Add the columns a table made before them lacks. Additive: every row stays
/// as it was, with no text yet and nothing known about its sound.
fn ensure_columns(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    for (name, kind) in [("ocr_text", "TEXT"), ("voice_only", "INTEGER")] {
        let there = conn.prepare("SELECT 1 FROM pragma_table_info('media_history') WHERE name = ?1")?.exists([name])?;
        if !there {
            conn.execute(&format!("ALTER TABLE media_history ADD COLUMN {name} {kind}"), [])?;
        }
    }
    Ok(())
}

/// Note that the sound of this video is the microphone alone.
pub fn set_voice_only(app: &AppHandle, id: &str) -> AppResult<()> {
    crate::db::conn(app).execute("UPDATE media_history SET voice_only = 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// Whether the sound of the video at `path` is known to be the microphone
/// alone. Unknown (older videos, files from elsewhere) counts as no.
pub fn is_voice_only(app: &AppHandle, path: &Path) -> bool {
    voice_only_at(&crate::db::conn(app), &path.to_string_lossy()).unwrap_or(false)
}

fn voice_only_at(conn: &rusqlite::Connection, path: &str) -> rusqlite::Result<bool> {
    conn.prepare("SELECT 1 FROM media_history WHERE path = ?1 AND voice_only = 1")?.exists([path])
}

/// A text as it is compared in a search: lowercased and without accents,
/// with every run of spaces and line breaks as one space (the OCR gives one
/// line per row of text, and the words searched may sit on two of them).
pub(crate) fn search_form(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&crate::clipboard::classify::fold(word));
    }
    out
}

/// Items whose text holds `query`, newest first: a capture by the text read
/// in it, a video by what was said. Case is ignored, and `%` and `_` are
/// plain characters.
fn search_rows(conn: &rusqlite::Connection, query: &str, limit: u32, offset: u32) -> rusqlite::Result<Vec<MediaItem>> {
    let needle = search_form(query);
    if needle.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    // The match is done here, not with LIKE: SQLite ignores case only for
    // ASCII, and here no character of the query is a wildcard.
    let mut st = conn.prepare(
        "SELECT id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio, ocr_text
         FROM media_history
         WHERE (kind = 'image' AND ocr_text IS NOT NULL AND ocr_text != '') OR (kind = 'video' AND transcript IS NOT NULL AND transcript != '')
         ORDER BY created_at DESC",
    )?;
    let mut rows = st.query([])?;
    let mut out = Vec::new();
    let mut skipped = 0;
    while let Some(r) = rows.next()? {
        // The text first: an item is built only for a match.
        let kind: String = r.get(1)?;
        let text: Option<String> = r.get(if kind == "video" { 8 } else { 10 })?;
        if !text.is_some_and(|t| search_form(&t).contains(&needle)) {
            continue;
        }
        if skipped < offset {
            skipped += 1;
            continue;
        }
        out.push(row(r)?);
        if out.len() as u32 >= limit {
            break;
        }
    }
    Ok(out)
}

/// `search_rows` on the app's database, with the missing files marked.
pub fn search(app: &AppHandle, query: &str, limit: u32, offset: u32) -> AppResult<Vec<MediaItem>> {
    let mut items = search_rows(&crate::db::conn(app), query, limit, offset)?;
    fill_missing(&mut items);
    Ok(items)
}

/// The captures not read yet, newest first: (id, path).
fn unread_images(conn: &rusqlite::Connection, limit: u32) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st = conn.prepare("SELECT id, path FROM media_history WHERE kind = 'image' AND ocr_text IS NULL ORDER BY created_at DESC LIMIT ?1")?;
    let rows = st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect();
    rows
}

/// `unread_images` on the app's database.
pub(crate) fn next_unread(app: &AppHandle, limit: u32) -> AppResult<Vec<(String, String)>> {
    Ok(unread_images(&crate::db::conn(app), limit)?)
}

/// Keep what was read in a capture ("" when nothing, or when it cannot be read).
fn store_text(conn: &rusqlite::Connection, id: &str, text: &str) -> rusqlite::Result<usize> {
    conn.execute("UPDATE media_history SET ocr_text = ?2 WHERE id = ?1", rusqlite::params![id, text])
}

/// `store_text` on the app's database.
pub(crate) fn set_text(app: &AppHandle, id: &str, text: &str) -> AppResult<()> {
    store_text(&crate::db::conn(app), id, text)?;
    Ok(())
}

#[derive(Deserialize)]
struct ListArgs {
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    offset: u32,
    /// "Buscar dentro de las capturas": only the items whose text holds it.
    #[serde(default)]
    query: String,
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
            let searching = !a.query.trim().is_empty() && crate::settings::get(&app).capture.search_text;
            let items = tauri::async_runtime::spawn_blocking(move || if searching { search(&app, &a.query, a.limit.min(500), a.offset) } else { list(&app, a.limit.min(500), a.offset) })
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
mod text_tests {
    use super::*;
    use rusqlite::Connection;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        ensure_columns(&c).unwrap();
        c
    }

    fn put(c: &Connection, id: &str, kind: &str, created_at: i64, ocr: Option<&str>, transcript: Option<&str>) {
        c.execute(
            "INSERT INTO media_history (id, kind, path, created_at, transcript) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, kind, format!("C:/x/{id}.png"), created_at, transcript],
        )
        .unwrap();
        if let Some(t) = ocr {
            store_text(c, id, t).unwrap();
        }
    }

    fn found(c: &Connection, q: &str) -> Vec<String> {
        search_rows(c, q, 100, 0).unwrap().into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn a_table_made_before_the_text_column_gets_it_and_keeps_its_rows() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute(
            "INSERT INTO media_history (id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio)
             VALUES ('old', 'video', 'C:/v.mp4', 'C:/t.png', 77, 1920, 1080, 5000, 'hola', 1)",
            [],
        )
        .unwrap();
        ensure_columns(&c).unwrap();
        // A second start finds the column and changes nothing.
        ensure_columns(&c).unwrap();
        let (path, created, w, transcript, audio, text): (String, i64, u32, Option<String>, i32, Option<String>) = c
            .query_row("SELECT path, created_at, width, transcript, has_audio, ocr_text FROM media_history WHERE id = 'old'", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })
            .unwrap();
        assert_eq!((path.as_str(), created, w, transcript.as_deref(), audio, text), ("C:/v.mp4", 77, 1920, Some("hola"), 1, None));
        assert_eq!(c.query_row("SELECT COUNT(*) FROM media_history", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    /// A trim is sent to be transcribed only when this says yes, so an older
    /// video with who knows what sound must say no.
    #[test]
    fn a_video_is_voice_only_when_it_was_noted_and_never_by_default() {
        let c = db();
        put(&c, "mic", "video", 2, None, None);
        put(&c, "older", "video", 1, None, None);
        c.execute("UPDATE media_history SET voice_only = 1 WHERE id = 'mic'", []).unwrap();
        assert!(voice_only_at(&c, "C:/x/mic.png").unwrap());
        assert!(!voice_only_at(&c, "C:/x/older.png").unwrap());
        assert!(!voice_only_at(&c, "C:/elsewhere.mp4").unwrap());
    }

    #[test]
    fn a_capture_is_found_by_its_text_and_a_video_by_what_was_said_ignoring_case() {
        let c = db();
        put(&c, "bill", "image", 4, Some("Factura N° 123\r\nÉL pagó"), None);
        put(&c, "blank", "image", 3, Some(""), None);
        put(&c, "unread", "image", 2, None, None);
        put(&c, "talk", "video", 1, None, Some("Hola, Ñandú"));
        assert_eq!(found(&c, "factura"), ["bill"]);
        assert_eq!(found(&c, "él PAGÓ"), ["bill"]);
        assert_eq!(found(&c, "ñandú"), ["talk"]);
        assert_eq!(found(&c, "  hola  "), ["talk"]);
        assert!(found(&c, "nada de esto").is_empty());
        // Not by its path, its kind or its id.
        assert!(found(&c, "png").is_empty());
        assert!(found(&c, "image").is_empty());
    }

    #[test]
    fn a_search_of_several_words_finds_them_across_a_line_break() {
        let c = db();
        put(&c, "a", "image", 1, Some("Total\r\nfactura   de  luz"), None);
        assert_eq!(found(&c, "total factura"), ["a"]);
        assert_eq!(found(&c, "factura de luz"), ["a"]);
        assert_eq!(found(&c, "total   factura"), ["a"]);
        assert!(found(&c, "totalfactura").is_empty());
    }

    #[test]
    fn adding_an_item_again_drops_its_text_so_it_is_read_again() {
        let c = db();
        put(&c, "a", "image", 1, Some("recibo"), None);
        c.execute(
            "INSERT OR REPLACE INTO media_history (id, kind, path, thumb, created_at, width, height, duration_ms, transcript, has_audio)
             VALUES ('a', 'image', 'C:/x/a.png', '', 1, 0, 0, 0, NULL, 0)",
            [],
        )
        .unwrap();
        assert_eq!(unread_images(&c, 5).unwrap().len(), 1);
        assert!(found(&c, "recibo").is_empty());
    }

    #[test]
    fn percent_and_underscore_are_plain_characters() {
        let c = db();
        put(&c, "pct", "image", 2, Some("100% listo"), None);
        put(&c, "und", "image", 1, Some("mi_archivo"), None);
        assert_eq!(found(&c, "%"), ["pct"]);
        assert_eq!(found(&c, "_"), ["und"]);
        assert_eq!(found(&c, "0% l"), ["pct"]);
    }

    #[test]
    fn matches_come_newest_first_and_in_pages() {
        let c = db();
        for (id, at) in [("a", 10), ("b", 30), ("c", 20), ("d", 40)] {
            put(&c, id, "image", at, Some("recibo"), None);
        }
        assert_eq!(found(&c, "recibo"), ["d", "b", "c", "a"]);
        let page = |limit, offset| search_rows(&c, "recibo", limit, offset).unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(page(2, 0), ["d", "b"]);
        assert_eq!(page(2, 2), ["c", "a"]);
        assert!(page(2, 4).is_empty());
    }

    #[test]
    fn an_empty_search_finds_nothing() {
        let c = db();
        put(&c, "a", "image", 1, Some("recibo"), None);
        assert!(found(&c, "").is_empty());
        assert!(found(&c, "   ").is_empty());
    }

    #[test]
    fn the_captures_still_to_read_are_the_images_without_text_newest_first() {
        let c = db();
        put(&c, "new", "image", 30, None, None);
        put(&c, "old", "image", 10, None, None);
        put(&c, "blank", "image", 40, Some(""), None);
        put(&c, "read", "image", 50, Some("algo"), None);
        put(&c, "clip", "video", 60, None, None);
        let ids = |n| unread_images(&c, n).unwrap().into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(10), ["new", "old"]);
        assert_eq!(ids(1), ["new"]);
        assert_eq!(unread_images(&c, 1).unwrap()[0].1, "C:/x/new.png");
    }

    #[test]
    fn a_capture_read_once_is_not_read_again_even_with_nothing_in_it() {
        let c = db();
        put(&c, "a", "image", 1, None, None);
        assert_eq!(store_text(&c, "a", "").unwrap(), 1);
        assert!(unread_images(&c, 10).unwrap().is_empty());
        // A capture that left the history meanwhile is nobody's text.
        assert_eq!(store_text(&c, "gone", "x").unwrap(), 0);
    }

    #[test]
    fn removing_an_item_removes_its_text() {
        let c = db();
        put(&c, "a", "image", 1, Some("recibo"), None);
        c.execute("DELETE FROM media_history WHERE id = ?1", ["a"]).unwrap();
        assert!(found(&c, "recibo").is_empty());
        assert_eq!(c.query_row("SELECT COUNT(*) FROM media_history WHERE ocr_text IS NOT NULL", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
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
