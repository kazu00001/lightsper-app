//! History pipeline: listener signal → worker reads the clipboard → item is
//! classified, deduplicated (moves to the top) and stored; retention and
//! capacity run after every insert, on a timer and when settings change.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Listener};

use super::reader::{self, Prepared, Read};
use super::store::{self, ClipRow, OwnedFiles};
use super::win;
use crate::capture::files;
use crate::error::AppResult;
use crate::{db, paths, settings};

pub const EVENT_CHANGED: &str = "clipboard:changed";

/// Clipboard sequence number right after our own write (copy/paste from the
/// panel). The listener skips it: the item was already moved to the top.
static OWN_SEQ: AtomicU32 = AtomicU32::new(0);
static LAST_SEQ: AtomicU32 = AtomicU32::new(0);

/// "Editar con la voz" has the app in front copy its selection for a moment
/// and then puts the clipboard back: that copy is not the user's, so nothing
/// is recorded while this is up.
static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn pause(on: bool) {
    PAUSED.store(on, Ordering::SeqCst);
}

pub fn note_own_write() {
    OWN_SEQ.store(crate::platform::clipboard_sequence(), Ordering::SeqCst);
}

pub fn emit_changed(app: &AppHandle) {
    let _ = app.emit(EVENT_CHANGED, ());
}

pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    let s = settings::get(app).clipboard;
    let removed = {
        let conn = db::conn(app);
        store::create_tables(&conn)?;
        if s.clear_on_restart {
            store::clear_unpinned(&conn)?
        } else {
            Vec::new()
        }
    };
    if !removed.is_empty() {
        log::info!("clipboard: cleared {} items on restart", removed.len());
        remove_owned_files(app, &removed);
    }
    Ok(())
}

fn images_dir(app: &AppHandle) -> PathBuf {
    paths::clipboard_dir(app)
}

fn thumbs_dir(app: &AppHandle) -> PathBuf {
    let d = paths::clipboard_dir(app).join("thumbs");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Delete files the history owns (saved images, thumbnails). Never touches
/// files that live outside the clipboard folder (copied user files, videos).
pub fn remove_owned_files(app: &AppHandle, rows: &[OwnedFiles]) {
    let root = paths::clipboard_dir(app);
    for r in rows {
        let mut files: Vec<&str> = Vec::new();
        if r.kind == "image" {
            files.extend(r.paths.iter().map(String::as_str));
        }
        if let Some(t) = &r.thumb {
            files.push(t);
        }
        for f in files {
            let p = Path::new(f);
            if p.starts_with(&root) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Start the listener and the background maintenance.
pub fn start(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<()>();
    win::start(move || {
        let _ = tx.send(());
    });
    let worker_app = app.clone();
    std::thread::Builder::new()
        .name("clipboard-worker".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                // Apps often write the clipboard in several steps: settle.
                std::thread::sleep(Duration::from_millis(40));
                while rx.try_recv().is_ok() {}
                handle_change(&worker_app);
            }
        })
        .ok();

    let timer_app = app.clone();
    std::thread::Builder::new()
        .name("clipboard-retention".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(20));
            cleanup_orphans(&timer_app);
            loop {
                if prune(&timer_app) > 0 {
                    emit_changed(&timer_app);
                }
                std::thread::sleep(Duration::from_secs(600));
            }
        })
        .ok();

    let settings_app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut rx = settings::subscribe(&settings_app);
        let mut last = rx.borrow().clipboard.clone();
        while rx.changed().await.is_ok() {
            let now = rx.borrow().clipboard.clone();
            if now.retention != last.retention || now.max_items != last.max_items {
                let a = settings_app.clone();
                std::thread::spawn(move || {
                    if prune(&a) > 0 {
                        emit_changed(&a);
                    }
                });
            }
            last = now;
        }
    });

    // Recording/capture finished a transcript: attach it to copied videos.
    let media_app = app.clone();
    app.listen_any("media:changed", move |_| {
        let a = media_app.clone();
        std::thread::spawn(move || attach_transcripts(&a));
    });
}

fn handle_change(app: &AppHandle) {
    if PAUSED.load(Ordering::SeqCst) || settings::get(app).clipboard.incognito {
        return;
    }
    let seq = crate::platform::clipboard_sequence();
    if seq == OWN_SEQ.load(Ordering::SeqCst) || seq == LAST_SEQ.swap(seq, Ordering::SeqCst) {
        return;
    }
    let t0 = Instant::now();
    let excluded = settings::get(app).clipboard.excluded_apps;
    let mut res = win::read_filtered(&excluded);
    if matches!(res, Read::Skip("busy")) {
        // The copying app still holds the clipboard: one more try.
        std::thread::sleep(Duration::from_millis(150));
        res = win::read_filtered(&excluded);
        if matches!(res, Read::Skip("busy")) {
            log::info!("clipboard: still busy after a retry, copy not stored");
        }
    }
    match res {
        Read::Skip(why) => log::debug!("clipboard: skipped ({why})"),
        Read::Got(snap) => {
            if snap.seq == OWN_SEQ.load(Ordering::SeqCst) {
                return;
            }
            let Some(p) = reader::prepare(snap) else {
                return;
            };
            match ingest(app, p) {
                Ok(()) => {
                    log::debug!("clipboard: stored in {} ms", t0.elapsed().as_millis());
                    emit_changed(app);
                }
                Err(e) => log::warn!("clipboard: could not store item: {e:#}"),
            }
        }
    }
}

fn existing_id(app: &AppHandle, hash: &str) -> Option<String> {
    db::conn(app)
        .query_row(
            "SELECT id FROM clipboard_items WHERE hash = ?1 LIMIT 1",
            [hash],
            |r| r.get::<_, String>(0),
        )
        .ok()
}

fn ingest(app: &AppHandle, p: Prepared) -> anyhow::Result<()> {
    let Prepared {
        mut item,
        image,
        thumb_from,
    } = p;
    let known = existing_id(app, &item.hash).is_some();

    if item.kind == "video" && !known {
        // Never hold our DB lock here: media_history locks the same connection.
        if let Some(m) = item
            .paths
            .first()
            .and_then(|path| crate::media_history::find_by_path(app, path))
        {
            item.transcript = m.transcript.filter(|t| !t.trim().is_empty());
            if !m.thumb.is_empty() && Path::new(&m.thumb).exists() {
                item.thumb = Some(m.thumb);
            }
            if m.width > 0 {
                item.width = Some(m.width);
                item.height = Some(m.height);
            }
        }
    }

    if !known {
        let stem = &item.hash[..16];
        if let Some(img) = image {
            let file = images_dir(app).join(format!("{stem}.png"));
            let png = match img.png {
                Some(bytes) => bytes,
                None => img.bitmap.encode_png()?,
            };
            std::fs::write(&file, &png)?;
            item.size_bytes = png.len() as i64;
            item.paths = vec![file.to_string_lossy().to_string()];
            let thumb = thumbs_dir(app).join(format!("{stem}.png"));
            if let Ok(t) = img.bitmap.thumbnail_png(160) {
                if std::fs::write(&thumb, t).is_ok() {
                    item.thumb = Some(thumb.to_string_lossy().to_string());
                }
            }
        } else if let Some(src) = thumb_from.filter(|_| item.thumb.is_none()) {
            if let Some(t) = file_thumbnail(&src) {
                let thumb = thumbs_dir(app).join(format!("{stem}.png"));
                if std::fs::write(&thumb, t).is_ok() {
                    item.thumb = Some(thumb.to_string_lossy().to_string());
                }
            }
        }
    }

    let now = db::now_ms();
    let pruned = {
        let conn = db::conn(app);
        let up = store::upsert(&conn, &item, now)?;
        log::debug!(
            "clipboard: {} {} ({:?})",
            item.kind,
            up.id(),
            matches!(up, store::Upsert::Moved(_)).then_some("moved to top")
        );
        let s = settings::get(app).clipboard;
        store::prune(
            &conn,
            now,
            store::retention_ms(&s.retention),
            s.max_items as usize,
        )?
    };
    remove_owned_files(app, &pruned);
    Ok(())
}

/// Largest image (in pixels) decoded only to make a 160 px thumbnail: a
/// 50 MP photo is ~200 MB of RGBA, not worth it for a list tile.
const MAX_THUMB_SOURCE_PIXELS: u64 = 50_000_000;

fn thumbnail_pixels_ok(w: u32, h: u32) -> bool {
    u64::from(w) * u64::from(h) <= MAX_THUMB_SOURCE_PIXELS
}

/// Small PNG of an image file (skips huge files: decoding them is not worth it).
fn file_thumbnail(src: &Path) -> Option<Vec<u8>> {
    // Videos: the same preview Explorer shows (a frame, from Windows).
    if super::classify::is_video_path(src) {
        return crate::platform::shell_thumbnail(src, 160)?.thumbnail_png(160).ok();
    }
    let meta = std::fs::metadata(src).ok()?;
    if meta.len() > 40 * 1024 * 1024 {
        return None;
    }
    // Header only: know the size before allocating the decoded pixels.
    let (w, h) = image::image_dimensions(src).ok()?;
    if !thumbnail_pixels_ok(w, h) {
        log::info!("clipboard: no thumbnail for {w}x{h} image (above {MAX_THUMB_SOURCE_PIXELS} px)");
        return None;
    }
    let bmp = reader::load_bitmap(src).ok()?;
    bmp.thumbnail_png(160).ok()
}

/// Apply retention and capacity now. Returns how many items were removed.
pub fn prune(app: &AppHandle) -> usize {
    let s = settings::get(app).clipboard;
    let res = {
        let conn = db::conn(app);
        store::prune(
            &conn,
            db::now_ms(),
            store::retention_ms(&s.retention),
            s.max_items as usize,
        )
    };
    match res {
        Ok(rows) => {
            remove_owned_files(app, &rows);
            rows.len()
        }
        Err(e) => {
            log::warn!("clipboard prune: {e}");
            0
        }
    }
}

/// Items that limits like these would delete now (to confirm before saving them).
pub fn prunable_count(app: &AppHandle, retention: &str, max_items: u32) -> AppResult<usize> {
    let conn = db::conn(app);
    Ok(store::count_prunable(&conn, db::now_ms(), store::retention_ms(retention), max_items as usize)?)
}

/// Saved images, thumbnails and kept shelf copies nobody references anymore
/// (crash leftovers).
fn cleanup_orphans(app: &AppHandle) {
    let degraded = db::is_degraded();
    let referenced: HashSet<String> = {
        let conn = db::conn(app);
        match store::referenced_files(&conn) {
            Ok(v) => v.iter().map(|p| files::path_key(Path::new(p))).collect(),
            Err(_) => return,
        }
    };
    let now = db::now_ms();
    for dir in [
        images_dir(app),
        thumbs_dir(app),
        paths::clipboard_dir(app).join("shelf"),
    ] {
        for p in orphans_to_delete(&files::list_files(&dir), &referenced, degraded, now) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// The files of `entries` (path, modified ms) the orphan sweep deletes: no
/// item or shelf entry points to them, and they are old enough not to be
/// one still being saved (ingest and the shelf write the file a moment
/// before its row). None while the database is degraded (recovered empty or
/// in memory): its missing rows say nothing about the real history.
fn orphans_to_delete(
    entries: &[(PathBuf, i64)],
    referenced: &HashSet<String>,
    degraded: bool,
    now_ms: i64,
) -> Vec<PathBuf> {
    if degraded {
        return Vec::new();
    }
    files::select_orphans(entries, referenced, now_ms, files::ORPHAN_MIN_AGE_MS)
}

fn attach_transcripts(app: &AppHandle) {
    let pending = {
        let conn = db::conn(app);
        store::videos_missing_transcript(&conn, 50).unwrap_or_default()
    };
    let mut changed = false;
    for (id, path) in pending {
        let Some(m) = crate::media_history::find_by_path(app, &path) else {
            continue;
        };
        let Some(t) = m.transcript.filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        let conn = db::conn(app);
        if store::set_transcript(&conn, &id, &t).is_ok() {
            changed = true;
        }
    }
    if changed {
        emit_changed(app);
    }
}

/// Thumbnail URL versioned by the thumbnail file name (a content hash), so
/// it can be cached for good: a different thumbnail is a different URL.
fn thumb_url(id: &str, thumb_path: &str) -> String {
    let version = Path::new(thumb_path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    format!("{}clipboard/thumb/{id}?v={version}", super::ct_base())
}

fn with_url(mut r: ClipRow) -> ClipRow {
    if r.thumb.is_some() {
        r.thumb_url = Some(thumb_url(&r.id, r.thumb.as_deref().unwrap_or_default()));
    }
    r
}

pub fn list(
    app: &AppHandle,
    filter: &str,
    query: &str,
    offset: u32,
    limit: u32,
) -> AppResult<(Vec<ClipRow>, u32)> {
    let (rows, total) = {
        let conn = db::conn(app);
        store::list(&conn, filter, query, offset, limit)?
    };
    Ok((rows.into_iter().map(with_url).collect(), total))
}

pub fn get(app: &AppHandle, id: &str) -> AppResult<ClipRow> {
    let r = {
        let conn = db::conn(app);
        store::get(&conn, id)?
    };
    r.ok_or_else(|| {
        crate::error::AppError::new("not_found", "Ese elemento ya no está en el historial.")
    })
}

pub fn clear_all(app: &AppHandle) -> AppResult<usize> {
    let rows = {
        let conn = db::conn(app);
        store::clear_unpinned(&conn)?
    };
    remove_owned_files(app, &rows);
    emit_changed(app);
    Ok(rows.len())
}

pub fn stats(app: &AppHandle) -> AppResult<(u32, u32, i64)> {
    let conn = db::conn(app);
    Ok(store::stats(&conn)?)
}

pub fn thumb_path(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let conn = db::conn(app);
    conn.query_row(
        "SELECT thumb FROM clipboard_items WHERE id = ?1",
        [id],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
    .map(PathBuf::from)
}

pub fn image_path(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let row = {
        let conn = db::conn(app);
        store::get(&conn, id).ok().flatten()
    }?;
    let p = row.paths.first().map(PathBuf::from)?;
    (row.kind == "image" || super::classify::is_image_path(&p)).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_urls_are_versioned_by_the_file() {
        let a = thumb_url("id1", "C:/x/thumbs/abc123.png");
        assert!(a.ends_with("clipboard/thumb/id1?v=abc123"));
        assert_ne!(a, thumb_url("id1", "C:/x/thumbs/def456.png"));
    }

    #[test]
    fn thumbnail_budget_is_about_fifty_megapixels() {
        assert!(thumbnail_pixels_ok(1920, 1080));
        assert!(thumbnail_pixels_ok(7000, 7000)); // 49 MP
        assert!(!thumbnail_pixels_ok(8000, 7000)); // 56 MP
        assert!(!thumbnail_pixels_ok(65_535, 65_535), "no u32 overflow");
    }

    #[test]
    fn small_image_files_still_get_a_thumbnail() {
        let dir = std::env::temp_dir().join(format!("lightsper-thumb-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.png");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([1, 2, 3, 255]))
            .save(&file)
            .unwrap();
        assert!(file_thumbnail(&file).is_some());
        assert!(file_thumbnail(&dir.join("missing.png")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    const NOW: i64 = 1_765_000_000_000;
    const MINUTE: i64 = 60 * 1000;

    fn listed(name: &str, age_ms: i64) -> (PathBuf, i64) {
        (PathBuf::from(format!("C:/app/clipboard/{name}")), NOW - age_ms)
    }

    fn rows_point_to(names: &[&str]) -> HashSet<String> {
        names
            .iter()
            .map(|n| files::path_key(Path::new(&format!("C:/app/clipboard/{n}"))))
            .collect()
    }

    // A degraded database (recovered empty or in memory) references nothing:
    // the sweep deleted every saved image, thumbnail and shelf copy.
    #[test]
    fn a_degraded_database_deletes_no_file() {
        let old = listed("a.png", 60 * MINUTE);
        assert!(orphans_to_delete(&[old], &rows_point_to(&[]), true, NOW).is_empty());
    }

    // Ingest writes the image a moment before its row.
    #[test]
    fn a_file_written_a_minute_ago_is_not_an_orphan_yet() {
        let fresh = listed("a.png", MINUTE);
        assert!(orphans_to_delete(&[fresh], &rows_point_to(&[]), false, NOW).is_empty());
    }

    #[test]
    fn an_old_file_no_item_points_to_is_deleted() {
        let old = listed("a.png", 60 * MINUTE);
        let got = orphans_to_delete(&[old.clone()], &rows_point_to(&[]), false, NOW);
        assert_eq!(got, vec![old.0]);
    }

    #[test]
    fn an_old_file_an_item_points_to_is_kept() {
        let old = listed("a.png", 60 * MINUTE);
        assert!(orphans_to_delete(&[old], &rows_point_to(&["a.png"]), false, NOW).is_empty());
    }
}
