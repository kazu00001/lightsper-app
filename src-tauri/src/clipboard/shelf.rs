//! The shelf ("Estante"): a small always-on-top window that holds files,
//! images and text for a while, so you can drop them later in another app.
//! Items are references (paths) or inline text; they persist until removed.

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use super::reader::{self, Raw, Read};
use super::store::{self, ShelfRow};
use super::{actions, classify, win};
use crate::error::{AppError, AppResult};
use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};
use crate::{db, paths, toast};

pub const LABEL: &str = "shelf";
/// Module-internal event: the shelf list changed.
pub const EVENT_CHANGED: &str = "clipboard:shelf-changed";
const W: f64 = 320.0;
const H: f64 = 440.0;

fn opts() -> WinOpts {
    let mut o = WinOpts::new(LABEL, "shelf.html");
    o.title = "Estante".into();
    o.size = (W, H);
    o.min_size = Some((260.0, 240.0));
    o.resizable = true;
    o.always_on_top = true;
    o.skip_taskbar = true;
    o.tool_window = true;
    // No Tauri file-drop handler: it refuses any drag without file paths
    // (text, links, browser images). The page takes every drop and posts
    // dropped files here with their paths (`on_dropped_files`).
    o.file_drop = false;
    o
}

/// Message the shelf page posts with dropped files (src/shelf/drop.ts).
const DROP_MESSAGE: &str = "lightsper:shelf-drop";

fn is_drop_message(m: &str) -> bool {
    m == DROP_MESSAGE
}

/// Is `p` inside the temp folder? Browsers hand a dragged image or video
/// over as a temp file they delete later; the shelf keeps its own copy.
fn needs_own_copy(p: &Path, temp: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    let (p, t) = (norm(p), norm(temp));
    p.len() > t.len() && p.starts_with(&t) && p.as_bytes()[t.len()] == b'/'
}

/// A copy of a temp file in the shelf folder; the original path if that fails.
fn keep_copy(app: &AppHandle, p: &Path) -> PathBuf {
    let dir = paths::clipboard_dir(app).join("shelf");
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Archivo".into());
    let ext = p.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let name = if ext.is_empty() {
        stem
    } else {
        unique_name(&stem, &ext, |n| dir.join(n).exists())
    };
    let dest = dir.join(name);
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(p, &dest)) {
        Ok(_) => dest,
        Err(e) => {
            log::warn!("shelf: could not keep a copy of a dropped temp file: {e}");
            p.to_path_buf()
        }
    }
}

pub fn open(app: &AppHandle) {
    let fresh = app.get_webview_window(LABEL).is_none();
    let w = match winmgr::build(app, &opts()) {
        Ok(w) => w,
        Err(e) => {
            log::error!("shelf window: {e}");
            toast::error(app, "No se pudo abrir el estante. Probá de nuevo.");
            return;
        }
    };
    if fresh {
        let a = app.clone();
        platform::on_dropped_files(&w, is_drop_message, move |list| {
            // This runs on the UI thread: the disk work happens elsewhere.
            let a = a.clone();
            std::thread::spawn(move || {
                if let Err(e) = add_paths(&a, &list) {
                    log::warn!("shelf drop: {}", e.message);
                    toast::error(&a, &e.message);
                }
            });
        });
        // First open: dock to the right edge of the monitor under the cursor.
        if let Some(m) = platform::monitor_under_cursor() {
            let (pw, ph) = (platform::web_px(W, m.scale), platform::web_px(H, m.scale));
            let margin = (16.0 * m.scale) as i32;
            let x = m.work.right() - pw - margin;
            let y = m.work.y + (m.work.h - ph) / 2;
            platform::set_window_rect(&w, Rect::new(x, y, pw, ph));
        }
    }
    winmgr::show_when_ready(&w);
}

fn changed(app: &AppHandle) {
    let _ = app.emit(EVENT_CHANGED, ());
}

pub fn list(app: &AppHandle) -> AppResult<Vec<ShelfRow>> {
    let conn = db::conn(app);
    Ok(store::shelf_list(&conn)?)
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string_lossy().to_string())
}

/// A dropped file that exists, ready to store.
struct Dropped {
    kind: &'static str,
    path: PathBuf,
    /// Added to the time of the drop: the first dropped file ends on top.
    rank: i64,
}

/// Everything a drop needs from the disk (checks, and copies of temp files).
/// Runs before the database is locked: a large video or a sleeping drive
/// must not stall every window.
fn prepare_drop(list: &[String], temp: &Path, keep: impl Fn(&Path) -> PathBuf) -> Vec<Dropped> {
    let mut out = Vec::new();
    for (i, s) in list.iter().enumerate() {
        let mut p = PathBuf::from(s);
        if !p.exists() {
            continue;
        }
        if p.is_file() && needs_own_copy(&p, temp) {
            p = keep(&p);
        }
        let kind = if p.is_file() && classify::is_image_path(&p) {
            "image"
        } else {
            "file"
        };
        out.push(Dropped { kind, path: p, rank: (list.len() - i) as i64 });
    }
    out
}

/// Stores the prepared files; returns `(id, path)` of the images.
fn store_drop(conn: &rusqlite::Connection, files: Vec<Dropped>, now: i64) -> rusqlite::Result<Vec<(String, PathBuf)>> {
    let mut images = Vec::new();
    for f in files {
        let s = f.path.to_string_lossy().to_string();
        let id = store::shelf_add(conn, f.kind, None, Some(&s), &name_of(&f.path), now + f.rank)?;
        if f.kind == "image" {
            images.push((id, f.path));
        }
    }
    Ok(images)
}

/// One drop at a time: two copies must not pick the same free file name.
static DROPS: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub fn add_paths(app: &AppHandle, list: &[String]) -> AppResult<bool> {
    let now = db::now_ms();
    let images = {
        let _one = DROPS.lock();
        let files = prepare_drop(list, &std::env::temp_dir(), |p| keep_copy(app, p));
        if files.is_empty() {
            return Err(AppError::new(
                "missing_file",
                "No se encontraron esos archivos. Probá arrastrarlos de nuevo.",
            ));
        }
        let conn = db::conn(app);
        store_drop(&conn, files, now)?
    };
    changed(app);
    // After the shelf was told and outside the database lock: the first
    // display of an item loads the original, later ones the thumbnail.
    spawn_thumbnails(app, images);
    Ok(true)
}

fn text_name(text: &str) -> String {
    let first = text.trim().lines().next().unwrap_or("").trim();
    let mut name: String = first.chars().take(60).collect();
    if first.chars().count() > 60 {
        name.push('…');
    }
    name
}

pub fn add_text(app: &AppHandle, text: &str) -> AppResult<bool> {
    if text.trim().is_empty() {
        return Err(AppError::new("empty_text", "No hay texto para guardar."));
    }
    {
        let conn = db::conn(app);
        store::shelf_add(
            &conn,
            "text",
            Some(text),
            None,
            &text_name(text),
            db::now_ms(),
        )?;
    }
    changed(app);
    Ok(true)
}

/// `stem.ext`, or `stem (2).ext`, `stem (3).ext`... until `exists` says no:
/// two images pasted within the same second must not overwrite each other.
fn unique_name(stem: &str, ext: &str, exists: impl Fn(&str) -> bool) -> String {
    let first = format!("{stem}.{ext}");
    if !exists(&first) {
        return first;
    }
    (2..)
        .map(|n| format!("{stem} ({n}).{ext}"))
        .find(|name| !exists(name))
        .expect("unbounded range")
}

/// "Pegar" in the shelf: whatever is on the clipboard right now.
pub fn paste_from_clipboard(app: &AppHandle) -> AppResult<bool> {
    let Read::Got(snap) = win::read() else {
        return Err(AppError::new(
            "clipboard_empty",
            "El portapapeles está vacío o no se puede leer.",
        ));
    };
    match snap.raw {
        Raw::Text(t) => add_text(app, &t),
        Raw::Files(p) => add_paths(
            app,
            &p.iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>(),
        ),
        raw @ (Raw::Png(_) | Raw::Dib(_)) => {
            let bmp = match raw {
                Raw::Dib(b) => reader::dib_to_bitmap(&b),
                Raw::Png(b) => image::load_from_memory(&b)
                    .ok()
                    .map(|i| i.to_rgba8())
                    .map(|i| platform::Bitmap::from_rgba(i.width(), i.height(), i.as_raw())),
                _ => None,
            }
            .ok_or_else(|| {
                AppError::new("decode", "No se pudo leer la imagen del portapapeles.")
            })?;
            let dir = paths::clipboard_dir(app).join("shelf");
            std::fs::create_dir_all(&dir)?;
            let file = dir.join(unique_name(&format!("Imagen {}", paths::file_stamp()), "png", |n| {
                dir.join(n).exists()
            }));
            std::fs::write(&file, bmp.encode_png()?)?;
            let s = file.to_string_lossy().to_string();
            let id = {
                let conn = db::conn(app);
                store::shelf_add(
                    &conn,
                    "image",
                    None,
                    Some(&s),
                    &name_of(&file),
                    db::now_ms(),
                )?
            };
            changed(app);
            spawn_thumbnails(app, vec![(id, file)]);
            Ok(true)
        }
    }
}

fn get(app: &AppHandle, id: &str) -> AppResult<ShelfRow> {
    let conn = db::conn(app);
    store::shelf_get(&conn, id)?
        .ok_or_else(|| AppError::new("not_found", "Ese elemento ya no está en el estante."))
}

fn remove_owned(app: &AppHandle, rows: &[ShelfRow]) {
    let root = paths::clipboard_dir(app).join("shelf");
    // Every thumbnail (and leftover temp file) of these items, by item id,
    // whatever their source path was: one pass over the folder.
    let ids: std::collections::HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    if let Ok(entries) = std::fs::read_dir(thumbs_dir(app)) {
        for e in entries.flatten() {
            if is_thumb_of(&e.file_name().to_string_lossy(), &ids) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    for r in rows {
        if let Some(p) = &r.path {
            let p = Path::new(p);
            if p.starts_with(&root) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

pub fn remove(app: &AppHandle, id: &str) -> AppResult<bool> {
    let r = {
        let conn = db::conn(app);
        store::shelf_remove(&conn, id)?
    };
    if let Some(r) = r {
        remove_owned(app, &[r]);
    }
    changed(app);
    Ok(true)
}

pub fn clear(app: &AppHandle) -> AppResult<bool> {
    let rows = {
        let conn = db::conn(app);
        store::shelf_clear(&conn)?
    };
    remove_owned(app, &rows);
    changed(app);
    Ok(true)
}

fn existing_path(r: &ShelfRow) -> AppResult<PathBuf> {
    r.path
        .as_ref()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .ok_or_else(|| {
            AppError::new(
                "missing_file",
                "El archivo ya no existe. Quitalo del estante.",
            )
        })
}

pub fn copy(app: &AppHandle, id: &str) -> AppResult<()> {
    let r = get(app, id)?;
    let busy = |e: anyhow::Error| {
        AppError::new("clipboard_busy", "No se pudo copiar. Probá de nuevo.")
            .with_detail(e.to_string())
    };
    match r.kind.as_str() {
        "text" => platform::clipboard_set_text(r.text.as_deref().unwrap_or_default(), false)
            .map_err(busy)?,
        "image" => {
            let p = existing_path(&r)?;
            let (bmp, png) = reader::load_bitmap_and_png(&p).map_err(|e| {
                AppError::new("decode", "No se pudo leer la imagen.").with_detail(e.to_string())
            })?;
            platform::clipboard_set_image_with_png(&bmp, png.as_deref(), false).map_err(busy)?
        }
        _ => {
            let p = existing_path(&r)?;
            platform::clipboard_set_files(&[p], None, false).map_err(busy)?
        }
    }
    toast::success(app, "Copiado");
    Ok(())
}

pub fn start_drag(app: &AppHandle, window: &WebviewWindow, id: &str) -> AppResult<bool> {
    let r = get(app, id)?;
    if r.kind == "text" {
        return Ok(false);
    }
    let p = existing_path(&r)?;
    let preview = drag_preview(&thumbs_dir(app), &r, &p);
    actions::drag_files(app, window, vec![p], preview, false)
}

/// What the drag ghost shows: the drag decodes it on the UI thread, so the
/// thumbnail when there is one. The dragged file is always the original.
fn drag_preview(thumbs: &Path, r: &ShelfRow, original: &Path) -> Option<PathBuf> {
    (r.kind == "image").then(|| served_file(thumbs, &r.id, original.to_path_buf()))
}

pub fn image_path(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let r = {
        let conn = db::conn(app);
        store::shelf_get(&conn, id).ok().flatten()
    }?;
    (r.kind == "image")
        .then(|| r.path.map(PathBuf::from))
        .flatten()
}

/// File the `shelf` protocol serves for an image item: its thumbnail when it
/// exists and was built from exactly this version of the original, else the
/// original.
pub fn served_path(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let original = image_path(app, id)?;
    Some(served_file(&thumbs_dir(app), id, original))
}

/// The thumbnail of `original` when one was built from exactly this version of
/// it (same byte length, same modified time), else `original` itself.
fn served_file(dir: &Path, id: &str, original: PathBuf) -> PathBuf {
    // One reading of the original: its length and time belong to one version.
    let Ok(meta) = std::fs::metadata(&original) else {
        return original;
    };
    let thumb = thumb_file(dir, id, meta.len());
    let built_from = std::fs::metadata(&thumb).and_then(|m| m.modified()).ok();
    let fresh = serve_thumbnail(built_from, meta.modified().ok());
    pick_served(thumb, fresh, original)
}

fn thumbs_dir(app: &AppHandle) -> PathBuf {
    paths::clipboard_dir(app).join("shelf-thumbs")
}

// ------------------------------------------------------------ thumbnails ----

/// A tile is 36 CSS px (`.sh-tile`) and its image uses `object-fit: cover`, so
/// the shorter side of the image fills the tile. Display scaling (up to 350 %)
/// multiplies with the Windows text size (up to 225 %), which also zooms the
/// WebView: about 7.9 device px per CSS px, so 36 * 8 px on the shorter side.
const TILE_CSS_PX: u32 = 36;
const TILE_SCALE: u32 = 8;
const THUMB_SHORT_SIDE: u32 = TILE_CSS_PX * TILE_SCALE;
/// Only originals at least twice the thumbnail: the block average used to
/// shrink is clean from a 2x reduction up, and a smaller file is cheap to serve.
const MIN_ORIGINAL_SHORT_SIDE: u32 = THUMB_SHORT_SIDE * 2;
/// Same guards as `history::file_thumbnail`.
const MAX_THUMB_FILE_BYTES: u64 = 40 * 1024 * 1024;
const MAX_THUMB_SOURCE_PIXELS: u64 = 50_000_000;

/// Thumbnail size for a `w`×`h` original: the shorter side becomes
/// `THUMB_SHORT_SIDE`, same aspect ratio. `None` when the original is too
/// small to be worth it.
fn thumb_target(w: u32, h: u32) -> Option<(u32, u32)> {
    let short = w.min(h);
    if short < MIN_ORIGINAL_SHORT_SIDE {
        return None;
    }
    let scale = |side: u32| ((u64::from(side) * u64::from(THUMB_SHORT_SIDE) + u64::from(short) / 2) / u64::from(short)).max(1) as u32;
    Some((scale(w), scale(h)))
}

/// Where the thumbnail of shelf item `id`, built from an original of `len`
/// bytes, lives inside `dir`: the length is part of its identity.
fn thumb_file(dir: &Path, id: &str, len: u64) -> PathBuf {
    dir.join(format!("{id}.{len}.png"))
}

/// Is this file name in the thumbnails folder (`<id>.<len>.png` or the temp
/// `<id>.<uuid>.tmp`) one of an item in `ids`?
fn is_thumb_of(name: &str, ids: &std::collections::HashSet<&str>) -> bool {
    name.split_once('.').is_some_and(|(id, _)| ids.contains(id))
}

/// Serve the thumbnail only when both modified times are readable and equal:
/// the thumbnail carries the modified time of the original it was built from.
fn serve_thumbnail(thumb: Option<std::time::SystemTime>, original: Option<std::time::SystemTime>) -> bool {
    matches!((thumb, original), (Some(t), Some(o)) if t == o)
}

/// Which file the `shelf` protocol serves.
fn pick_served(thumb: PathBuf, use_thumb: bool, original: PathBuf) -> PathBuf {
    if use_thumb {
        thumb
    } else {
        original
    }
}

/// Does this JPEG have one baseline or progressive 8-bit frame of 1 component
/// or 3 components with ids 1, 2, 3, and no APP2 or APP14 segment before the
/// first scan, and does the file end with the EOI marker (FF D9)? Anything
/// else (CMYK, RGB-labelled, 12-bit, multi-picture, Adobe, truncated, or a
/// complete image followed by trailing bytes) may render differently in the
/// WebView than in our decoder, which fills missing rows with grey.
fn is_plain_jpeg(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&[0xFF, 0xD8]) || !bytes.ends_with(&[0xFF, 0xD9]) {
        return false;
    }
    let mut i = 2;
    let mut frames = 0;
    loop {
        if bytes.get(i) != Some(&0xFF) {
            return false;
        }
        while bytes.get(i) == Some(&0xFF) {
            i += 1;
        }
        let Some(&marker) = bytes.get(i) else {
            return false;
        };
        i += 1;
        match marker {
            // Stuffed zero, TEM and RSTn have no length; a second SOI or an
            // EOI before the first scan is not a plain file.
            0x01 | 0xD0..=0xD7 => continue,
            0x00 | 0xD8 | 0xD9 => return false,
            _ => {}
        }
        let Some(len) = bytes.get(i..i + 2).map(|l| usize::from(u16::from_be_bytes([l[0], l[1]]))) else {
            return false;
        };
        let Some(seg) = (len >= 2).then(|| bytes.get(i + 2..i + len)).flatten() else {
            return false;
        };
        match marker {
            0xC0..=0xC2 => {
                frames += 1;
                // Precision, height, width, component count, then 3 bytes each.
                let ok = frames == 1
                    && seg.len() >= 6
                    && seg[0] == 8
                    && seg.len() == 6 + 3 * usize::from(seg[5])
                    && match seg[5] {
                        1 => true,
                        3 => seg[6] == 1 && seg[9] == 2 && seg[12] == 3,
                        _ => false,
                    };
                if !ok {
                    return false;
                }
            }
            // Lossless, differential and arithmetic frames.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return false,
            // APP2 (ICC, multi-picture, gain maps) and APP14 (Adobe).
            0xE2 | 0xEE => return false,
            0xDA => return frames == 1,
            _ => {}
        }
        i += len;
    }
}

/// Decoder for a file that may get a thumbnail, picked from its extension like
/// `image::open` does. `None` for every other format and for a file over
/// `MAX_THUMB_FILE_BYTES`: such a file is not even read.
fn thumb_format(ext: &str, len: u64) -> Option<image::ImageFormat> {
    if len > MAX_THUMB_FILE_BYTES {
        return None;
    }
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some(image::ImageFormat::Png),
        "jpg" | "jpeg" => Some(image::ImageFormat::Jpeg),
        // GIF, WebP (may be animated) and everything else: the original.
        _ => None,
    }
}

/// Opaque RGB PNG thumbnail of an image file's bytes, only when it looks the
/// same in the tile as the original; `None` means "serve the original". `ext`
/// is the file extension, which picks the decoder like `image::open` does.
fn thumbnail_from_bytes(ext: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    use image::{ImageDecoder, ImageFormat};
    let format = thumb_format(ext, bytes.len() as u64)?;
    let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    if u64::from(w) * u64::from(h) > MAX_THUMB_SOURCE_PIXELS {
        return None;
    }
    let (tw, th) = thumb_target(w, h)?;
    let img = if format == ImageFormat::Png {
        // Only a plain PNG: no animation, colour, physical-size or orientation
        // data (and no tRNS) that the WebView would honour and a re-encode drops.
        if !reader::is_plain_png(bytes) {
            return None;
        }
        image::load_from_memory_with_format(bytes, format).ok()?
    } else {
        if !is_plain_jpeg(bytes) {
            return None;
        }
        let mut decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        if decoder.icc_profile().ok()?.is_some() {
            return None;
        }
        if decoder.orientation().ok()? != image::metadata::Orientation::NoTransforms {
            return None;
        }
        image::DynamicImage::from_decoder(decoder).ok()?
    };
    // Opaque 8-bit images only: no alpha arithmetic, nothing that a plain
    // block average would render differently from the WebView.
    let opaque = match &img {
        image::DynamicImage::ImageLuma8(_) | image::DynamicImage::ImageRgb8(_) => true,
        image::DynamicImage::ImageRgba8(p) => reader::all_opaque(p.as_raw()),
        _ => false,
    };
    if !opaque {
        return None;
    }
    let thumb = image::DynamicImage::ImageRgb8(img.thumbnail_exact(tw, th).to_rgb8());
    let mut out = std::io::Cursor::new(Vec::new());
    thumb.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Build the thumbnail of the image file `original` into `dir` as
/// `<id>.<length of the original>.png`.
/// Returns its path, or `None` when the original is better served as it is.
fn build_thumbnail_file(original: &Path, dir: &Path, id: &str) -> Option<PathBuf> {
    use std::io::Write;
    // Before the bytes: if the file changes in between, the times differ and
    // the original is served.
    let meta = std::fs::metadata(original).ok()?;
    let modified = meta.modified().ok()?;
    let ext = original.extension()?.to_string_lossy().to_string();
    // Decided before reading: a file that cannot get a thumbnail is not read.
    thumb_format(&ext, meta.len())?;
    let bytes = std::fs::read(original).ok()?;
    // The length is in the thumbnail's name: it must be the one that was read.
    if bytes.len() as u64 != meta.len() {
        return None;
    }
    let png = thumbnail_from_bytes(&ext, &bytes)?;
    std::fs::create_dir_all(dir).ok()?;
    // A unique temp name: two builds for one id never share a file, and a
    // half-written thumbnail is never under its final name.
    let tmp = dir.join(format!("{id}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(&png)?;
        f.set_modified(modified)
    });
    let target = thumb_file(dir, id, meta.len());
    if written.is_err() || std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    Some(target)
}

/// One decode at a time in the whole process: separate calls to
/// `spawn_thumbnails` run on separate threads and each decode can hold a large
/// buffer. The guard is held only around `build_thumbnail_file`, which takes no
/// other lock (file system and image code only, never the database or this
/// lock), and it is released before the database lookup, so no lock order
/// exists that could deadlock.
static BUILD_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// Build the thumbnails of these shelf images one after another on one
/// background thread, so adding them to the shelf never waits for a decode.
fn spawn_thumbnails(app: &AppHandle, images: Vec<(String, PathBuf)>) {
    if images.is_empty() {
        return;
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("shelf-thumbnails".into())
        .spawn(move || {
            let dir = thumbs_dir(&app);
            for (id, original) in images {
                let built = {
                    let _one_at_a_time = BUILD_LOCK.lock();
                    build_thumbnail_file(&original, &dir, &id)
                };
                let Some(thumb) = built else {
                    continue;
                };
                // The item may have been removed while the thumbnail was built.
                let row = {
                    let conn = db::conn(&app);
                    store::shelf_get(&conn, &id).ok().flatten()
                };
                if !still_listed(row.as_ref(), &original) {
                    let _ = std::fs::remove_file(thumb);
                }
            }
        })
        .ok();
}

/// Is `row` still the shelf item whose original is `original`?
fn still_listed(row: Option<&ShelfRow>, original: &Path) -> bool {
    row.is_some_and(|r| r.path.as_deref().map(Path::new) == Some(original))
}

#[cfg(test)]
mod name_tests {
    use super::unique_name;
    use std::collections::HashSet;

    #[test]
    fn same_second_images_get_distinct_names() {
        let mut taken: HashSet<String> = HashSet::new();
        for _ in 0..3 {
            let n = unique_name("Imagen 2026-12-09 10.00.00", "png", |n| taken.contains(n));
            assert!(taken.insert(n), "name reused");
        }
        assert!(taken.contains("Imagen 2026-12-09 10.00.00.png"));
        assert!(taken.contains("Imagen 2026-12-09 10.00.00 (2).png"));
        assert!(taken.contains("Imagen 2026-12-09 10.00.00 (3).png"));
    }
}

#[cfg(test)]
mod thumb_tests {
    use super::*;
    use image::ImageEncoder;

    fn png_with(w: u32, h: u32, pixel: [u8; 4], last_alpha: u8) -> Vec<u8> {
        let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba(pixel));
        img.put_pixel(w - 1, h - 1, image::Rgba([pixel[0], pixel[1], pixel[2], last_alpha]));
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn opaque_png(w: u32, h: u32) -> Vec<u8> {
        png_with(w, h, [10, 120, 200, 255], 255)
    }

    fn jpeg_of(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([10, 120, 200]));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut out)
            .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    /// Insert a chunk after IHDR. CRCs and payloads are stubs: the plain-PNG
    /// check does not decode.
    fn with_png_chunk(png: &[u8], kind: &[u8; 4]) -> Vec<u8> {
        let at = 8 + 12 + 13;
        let mut out = png[..at].to_vec();
        out.extend_from_slice(&3u32.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&png[at..]);
        out
    }

    /// Insert an APP segment right after the JPEG start marker.
    fn with_jpeg_segment(jpeg: &[u8], marker: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, marker]);
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(payload);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn exif_orientation(value: u16) -> Vec<u8> {
        let mut p = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        p.extend_from_slice(&value.to_be_bytes());
        p.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        p
    }

    fn decoded(thumb: &[u8]) -> image::DynamicImage {
        image::load_from_memory_with_format(thumb, image::ImageFormat::Png).unwrap()
    }

    // Hand-built JPEG headers: the structure check does not decode, so the
    // scan data is absent.
    fn sof(marker: u8, precision: u8, ids: &[u8]) -> (u8, Vec<u8>) {
        let mut p = vec![precision, 2, 0, 2, 0, ids.len() as u8];
        for id in ids {
            p.extend_from_slice(&[*id, 0x11, 0]);
        }
        (marker, p)
    }

    fn jpeg_stream(segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        for (marker, payload) in segments {
            out.extend_from_slice(&[0xFF, *marker]);
            out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
            out.extend_from_slice(payload);
        }
        out.extend_from_slice(&[0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 63, 0]);
        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }

    fn scratch_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lightsper-shelf-thumb-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn modified_of(p: &Path) -> std::time::SystemTime {
        std::fs::metadata(p).unwrap().modified().unwrap()
    }

    fn set_modified(p: &Path, t: std::time::SystemTime) {
        std::fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0 >> 33
        }
    }

    #[test]
    fn the_thumbnail_covers_the_tile_at_eight_times_its_size() {
        assert_eq!(THUMB_SHORT_SIDE, 288);
        assert_eq!(thumb_target(3840, 2160), Some((512, 288)));
        assert_eq!(thumb_target(1000, 576), Some((500, 288)));
    }

    #[test]
    fn only_originals_at_least_twice_the_thumbnail_get_one() {
        assert_eq!(thumb_target(3000, 575), None);
        assert!(thumb_target(3000, 576).is_some());
        assert_eq!(thumb_target(288, 288), None);
        assert_eq!(thumbnail_from_bytes("png", &opaque_png(575, 700)), None);
        assert!(thumbnail_from_bytes("png", &opaque_png(576, 700)).is_some());
        assert_eq!(thumbnail_from_bytes("jpg", &jpeg_of(900, 575)), None);
        assert!(thumbnail_from_bytes("jpg", &jpeg_of(900, 576)).is_some());
    }

    #[test]
    fn an_opaque_png_gets_an_opaque_rgb_thumbnail_of_the_same_aspect() {
        let thumb = thumbnail_from_bytes("PNG", &png_with(800, 600, [10, 120, 200, 255], 255)).expect("thumbnail");
        let img = decoded(&thumb);
        assert_eq!((img.width(), img.height()), (384, 288));
        assert_eq!(img.color(), image::ColorType::Rgb8);
    }

    #[test]
    fn any_transparency_keeps_the_original() {
        let one_pixel = png_with(800, 600, [10, 120, 200, 255], 254);
        assert_eq!(thumbnail_from_bytes("png", &one_pixel), None);
        assert_eq!(thumbnail_from_bytes("png", &png_with(800, 600, [10, 120, 200, 0], 0)), None);
    }

    #[test]
    fn other_decoded_types_keep_the_original() {
        let mut out = Vec::new();
        let la = vec![100u8, 255].repeat(800 * 600);
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&la, 800, 600, image::ExtendedColorType::La8)
            .unwrap();
        assert_eq!(thumbnail_from_bytes("png", &out), None);
        let mut out = Vec::new();
        let rgb16 = vec![0u8; 800 * 600 * 6];
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&rgb16, 800, 600, image::ExtendedColorType::Rgb16)
            .unwrap();
        assert_eq!(thumbnail_from_bytes("png", &out), None);
        // Grey 8-bit is fine.
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&vec![90u8; 800 * 600], 800, 600, image::ExtendedColorType::L8)
            .unwrap();
        let thumb = thumbnail_from_bytes("png", &out).expect("thumbnail");
        assert_eq!(decoded(&thumb).color(), image::ColorType::Rgb8);
    }

    #[test]
    fn a_plain_jpeg_gets_a_thumbnail() {
        let thumb = thumbnail_from_bytes("jpeg", &jpeg_of(800, 1000)).expect("thumbnail");
        let img = decoded(&thumb);
        assert_eq!((img.width(), img.height()), (288, 360));
        let normal = with_jpeg_segment(&jpeg_of(800, 1000), 0xE1, &exif_orientation(1));
        assert!(thumbnail_from_bytes("jpg", &normal).is_some());
        assert_eq!(thumbnail_from_bytes("jpg", &normal[..10]), None);
    }

    #[test]
    fn animated_and_other_formats_keep_the_original() {
        let mut gif = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut gif)
            .encode(&[10u8, 120, 200, 255].repeat(700 * 700), 700, 700, image::ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(thumbnail_from_bytes("gif", &gif), None);
        assert_eq!(thumbnail_from_bytes("webp", &opaque_png(700, 700)), None);
        assert_eq!(thumbnail_from_bytes("bmp", &opaque_png(700, 700)), None);
        assert_eq!(thumbnail_from_bytes("", &opaque_png(700, 700)), None);
        assert_eq!(thumbnail_from_bytes("png", &with_png_chunk(&opaque_png(700, 700), b"acTL")), None);
    }

    #[test]
    fn png_colour_size_and_orientation_data_keep_the_original() {
        assert!(thumbnail_from_bytes("png", &opaque_png(700, 700)).is_some());
        for kind in [b"iCCP", b"gAMA", b"sRGB", b"pHYs", b"eXIf", b"tRNS"] {
            let png = with_png_chunk(&opaque_png(700, 700), kind);
            assert_eq!(thumbnail_from_bytes("png", &png), None, "{}", String::from_utf8_lossy(kind));
        }
    }

    #[test]
    fn a_rotated_jpeg_or_one_with_a_colour_profile_keeps_the_original() {
        for value in [2, 3, 6, 8] {
            let jpeg = with_jpeg_segment(&jpeg_of(800, 1000), 0xE1, &exif_orientation(value));
            assert_eq!(thumbnail_from_bytes("jpg", &jpeg), None, "orientation {value}");
        }
        let mut icc = b"ICC_PROFILE\0\x01\x01".to_vec();
        icc.extend_from_slice(&[0u8; 32]);
        let jpeg = with_jpeg_segment(&jpeg_of(800, 1000), 0xE2, &icc);
        assert_eq!(thumbnail_from_bytes("jpg", &jpeg), None);
        // An Adobe segment (colour transform) is not a plain file either.
        let adobe = with_jpeg_segment(&jpeg_of(800, 1000), 0xEE, b"Adobe\0\x64\0\0\0\0\x01");
        assert_eq!(thumbnail_from_bytes("jpg", &adobe), None);
    }

    #[test]
    fn undecodable_bytes_keep_the_original() {
        assert_eq!(thumbnail_from_bytes("png", b"not an image"), None);
        assert_eq!(thumbnail_from_bytes("jpg", &opaque_png(700, 700)), None);
        assert_eq!(thumbnail_from_bytes("png", &[]), None);
    }

    #[test]
    fn a_plain_jpeg_structure_is_accepted() {
        assert!(is_plain_jpeg(&jpeg_stream(&[sof(0xC0, 8, &[1, 2, 3])])));
        assert!(is_plain_jpeg(&jpeg_stream(&[sof(0xC1, 8, &[1, 2, 3])])));
        assert!(is_plain_jpeg(&jpeg_stream(&[sof(0xC2, 8, &[1, 2, 3])])));
        assert!(is_plain_jpeg(&jpeg_stream(&[sof(0xC0, 8, &[1])])));
        let app0 = (0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0".to_vec());
        let app1 = (0xE1, b"Exif\0\0".to_vec());
        assert!(is_plain_jpeg(&jpeg_stream(&[app0, app1, sof(0xC0, 8, &[1, 2, 3])])));
    }

    #[test]
    fn other_jpeg_structures_are_rejected() {
        let rejected = |segments: &[(u8, Vec<u8>)]| assert!(!is_plain_jpeg(&jpeg_stream(segments)));
        rejected(&[sof(0xC0, 8, &[1, 2, 3, 4])]);
        rejected(&[sof(0xC0, 8, &[b'R', b'G', b'B'])]);
        rejected(&[sof(0xC0, 8, &[0, 1, 2])]);
        rejected(&[sof(0xC0, 8, &[1, 2])]);
        rejected(&[sof(0xC1, 12, &[1, 2, 3])]);
        rejected(&[sof(0xC3, 8, &[1, 2, 3])]);
        rejected(&[sof(0xC9, 8, &[1, 2, 3])]);
        rejected(&[sof(0xC0, 8, &[1, 2, 3]), (0xE2, b"MPF\0".to_vec())]);
        rejected(&[(0xE2, b"MPF\0".to_vec()), sof(0xC0, 8, &[1, 2, 3])]);
        rejected(&[(0xEE, b"Adobe\0\0\0\0\0\0\0".to_vec()), sof(0xC0, 8, &[1, 2, 3])]);
        rejected(&[sof(0xC0, 8, &[1, 2, 3]), sof(0xC2, 8, &[1, 2, 3])]);
        rejected(&[]);
        // Truncated segment, truncated header, no JPEG at all.
        let mut cut = jpeg_stream(&[sof(0xC0, 8, &[1, 2, 3])]);
        cut.truncate(12);
        assert!(!is_plain_jpeg(&cut));
        assert!(!is_plain_jpeg(&[0xFF, 0xD8]));
        assert!(!is_plain_jpeg(b"not a jpeg"));
        assert!(!is_plain_jpeg(&[]));
    }

    #[test]
    fn thumbnails_live_in_their_own_folder_named_by_item_id() {
        let dir = Path::new("data/clipboard/shelf-thumbs");
        assert_eq!(thumb_file(dir, "abc", 1234), dir.join("abc.1234.png"));
        assert_ne!(thumb_file(dir, "abc", 1234), thumb_file(dir, "abc", 1235));
    }

    #[test]
    fn the_thumbnail_is_served_only_when_the_modified_times_are_equal() {
        use std::time::{Duration, SystemTime};
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later = t + Duration::from_secs(1);
        let earlier = t - Duration::from_secs(1);
        assert!(serve_thumbnail(Some(t), Some(t)));
        assert!(!serve_thumbnail(Some(t), Some(later)));
        assert!(!serve_thumbnail(Some(t), Some(earlier)));
        assert!(!serve_thumbnail(None, Some(t)));
        assert!(!serve_thumbnail(Some(t), None));
        assert!(!serve_thumbnail(None, None));
        let (th, o) = (PathBuf::from("t.png"), PathBuf::from("o.jpg"));
        assert_eq!(pick_served(th.clone(), true, o.clone()), th);
        assert_eq!(pick_served(th, false, o.clone()), o);
    }

    #[test]
    fn a_removed_or_changed_item_is_not_listed() {
        let row = |path: &str| ShelfRow {
            id: "a".into(),
            kind: "image".into(),
            text: None,
            path: Some(path.into()),
            name: "a".into(),
            added_at: 0,
        };
        let original = Path::new("C:/x/a.png");
        assert!(still_listed(Some(&row("C:/x/a.png")), original));
        assert!(!still_listed(Some(&row("C:/x/b.png")), original));
        assert!(!still_listed(None, original));
    }

    #[test]
    fn only_png_and_jpeg_within_the_size_limit_are_candidates() {
        use image::ImageFormat;
        assert_eq!(thumb_format("png", 1), Some(ImageFormat::Png));
        assert_eq!(thumb_format("JPG", 1), Some(ImageFormat::Jpeg));
        assert_eq!(thumb_format("jpeg", MAX_THUMB_FILE_BYTES), Some(ImageFormat::Jpeg));
        assert_eq!(thumb_format("png", MAX_THUMB_FILE_BYTES + 1), None);
        for ext in ["gif", "webp", "bmp", "tiff", ""] {
            assert_eq!(thumb_format(ext, 1), None, "{ext}");
        }
    }

    #[test]
    fn building_a_thumbnail_file_follows_the_original() {
        let scratch = scratch_dir();
        let thumbs = scratch.join("shelf-thumbs");
        let big = scratch.join("big.png");
        std::fs::write(&big, opaque_png(800, 700)).unwrap();
        let small = scratch.join("small.png");
        std::fs::write(&small, opaque_png(100, 100)).unwrap();
        let len = std::fs::metadata(&big).unwrap().len();

        let built = build_thumbnail_file(&big, &thumbs, "item1").expect("thumbnail file");
        assert_eq!(built, thumb_file(&thumbs, "item1", len));
        assert!(built.exists());
        assert_eq!(modified_of(&built), modified_of(&big));
        let leftovers: Vec<_> = std::fs::read_dir(&thumbs).unwrap().flatten().collect();
        assert_eq!(leftovers.len(), 1, "no temp file may stay");
        assert!(serve_thumbnail(Some(modified_of(&built)), Some(modified_of(&big))));
        assert_eq!(served_file(&thumbs, "item1", big.clone()), built);
        // The original is replaced by an older file: the thumbnail is not served.
        set_modified(&big, modified_of(&big) - std::time::Duration::from_secs(3600));
        assert!(!serve_thumbnail(Some(modified_of(&built)), Some(modified_of(&big))));
        assert_eq!(served_file(&thumbs, "item1", big.clone()), big);
        // A second build for the same id replaces the file and matches again.
        build_thumbnail_file(&big, &thumbs, "item1").expect("rebuilt");
        assert!(serve_thumbnail(Some(modified_of(&built)), Some(modified_of(&big))));
        assert_eq!(std::fs::read_dir(&thumbs).unwrap().flatten().count(), 1);
        // Too small, missing and not an image: nothing is written.
        assert_eq!(build_thumbnail_file(&small, &thumbs, "item2"), None);
        assert_eq!(build_thumbnail_file(&scratch.join("none.png"), &thumbs, "item3"), None);
        assert_eq!(std::fs::read_dir(&thumbs).unwrap().flatten().count(), 1);
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn a_replaced_original_with_the_same_modified_time_is_not_served_the_old_thumbnail() {
        let scratch = scratch_dir();
        let thumbs = scratch.join("shelf-thumbs");
        let original = scratch.join("o.png");
        std::fs::write(&original, opaque_png(800, 700)).unwrap();
        let time = modified_of(&original);
        let built = build_thumbnail_file(&original, &thumbs, "x").expect("thumbnail file");
        assert_eq!(served_file(&thumbs, "x", original.clone()), built);
        // Different content (so another length), the same time restored: a copy
        // that keeps times, or an extracted archive.
        std::fs::write(&original, opaque_png(900, 800)).unwrap();
        set_modified(&original, time);
        assert_eq!(modified_of(&original), time);
        assert_eq!(served_file(&thumbs, "x", original.clone()), original);
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn a_thumbnail_is_found_by_item_id_and_length_in_a_thumbs_folder_name() {
        use std::collections::HashSet;
        let ids: HashSet<&str> = ["ab12", "cd34"].into_iter().collect();
        assert!(is_thumb_of("ab12.2048.png", &ids));
        assert!(is_thumb_of("cd34.9.png", &ids));
        assert!(is_thumb_of("ab12.0123456789abcdef0123456789abcdef.tmp", &ids));
        // Another id that only shares leading characters, other ids, no id.
        assert!(!is_thumb_of("ab123.2048.png", &ids));
        assert!(!is_thumb_of("ab1.2048.png", &ids));
        assert!(!is_thumb_of("ef56.2048.png", &ids));
        assert!(!is_thumb_of("ab12", &ids));
        assert!(!is_thumb_of("", &ids));
    }

    #[test]
    fn a_jpeg_must_be_complete_to_get_a_thumbnail() {
        let base = jpeg_of(900, 700);
        assert!(thumbnail_from_bytes("jpg", &base).is_some());
        // Cut in half, and only lacking the end-of-image marker.
        assert!(thumbnail_from_bytes("jpg", &base[..base.len() / 2]).is_none());
        assert!(thumbnail_from_bytes("jpg", &base[..base.len() - 2]).is_none());
        // Complete, followed by extra bytes.
        let mut trailing = base.clone();
        trailing.extend_from_slice(b"extra");
        assert!(thumbnail_from_bytes("jpg", &trailing).is_none());
        assert!(!is_plain_jpeg(&trailing));
        assert!(is_plain_jpeg(&base));
    }

    #[test]
    fn the_thumbnail_size_is_exact_for_any_original_size() {
        for short in [576u32, 577, 1000, 4000, 20000, 65535] {
            for long in [short, short + 1, short * 2, short * 3 + 7, 65535, 1_000_000, u32::MAX / 2, u32::MAX] {
                if long < short {
                    continue;
                }
                for (w, h) in [(long, short), (short, long)] {
                    let (tw, th) = thumb_target(w, h).unwrap();
                    assert!(tw >= 1 && th >= 1);
                    assert_eq!(tw.min(th), THUMB_SHORT_SIDE, "{w}x{h}");
                    let exact = f64::from(w.max(h)) * f64::from(THUMB_SHORT_SIDE) / f64::from(short);
                    assert!((f64::from(tw.max(th)) - exact).abs() <= 0.5 + 1e-6, "{w}x{h} -> {tw}x{th}");
                }
            }
        }
        assert!(thumb_target(u32::MAX, u32::MAX).is_some());
        assert_eq!(thumb_target(0, 1000), None);
        assert_eq!(thumb_target(0, 0), None);
    }

    #[test]
    fn the_jpeg_structure_walk_never_panics_on_damaged_input() {
        let base = jpeg_of(64, 64);
        let mut rng = Lcg(7);
        for n in 0..=base.len().min(700) {
            let _ = is_plain_jpeg(&base[..n]);
        }
        for _ in 0..10_000 {
            let mut b = base[..base.len().min(700)].to_vec();
            for _ in 0..(1 + rng.next() % 4) {
                let i = (rng.next() as usize) % b.len();
                b[i] = if rng.next() % 3 == 0 { 0xFF } else { rng.next() as u8 };
            }
            let n = (rng.next() as usize) % (b.len() + 1);
            let _ = is_plain_jpeg(&b[..n]);
        }
        // 0xFF-heavy garbage after the start marker.
        for _ in 0..10_000 {
            let mut b = vec![0xFF, 0xD8];
            for _ in 0..(rng.next() % 64) {
                b.push(match rng.next() % 4 {
                    0 => 0xFF,
                    1 => 0xC0 + (rng.next() % 16) as u8,
                    2 => 0,
                    _ => rng.next() as u8,
                });
            }
            let _ = is_plain_jpeg(&b);
        }
    }

    #[test]
    fn the_modified_time_survives_close_and_rename_for_unusual_times() {
        use std::time::{Duration, SystemTime};
        let scratch = scratch_dir();
        let thumbs = scratch.join("shelf-thumbs");
        let times = [
            // 1980 (a zip extract), 100 ns ticks, sub-tick nanoseconds, 2100, 1970.
            SystemTime::UNIX_EPOCH + Duration::new(315_532_801, 0),
            SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_700),
            SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789),
            SystemTime::UNIX_EPOCH + Duration::new(4_102_444_800, 0),
            SystemTime::UNIX_EPOCH,
        ];
        let mut built_count = 0;
        for (n, t) in times.iter().enumerate() {
            let f = scratch.join(format!("o{n}.png"));
            std::fs::write(&f, opaque_png(800, 700)).unwrap();
            set_modified(&f, *t);
            // A build either matches the original's time exactly or does not
            // exist (the original is then served): never a different time.
            if let Some(b) = build_thumbnail_file(&f, &thumbs, &format!("id{n}")) {
                built_count += 1;
                assert_eq!(modified_of(&b), modified_of(&f), "case {n}");
            }
        }
        assert!(built_count >= 2, "only {built_count} thumbnails were built");
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn concurrent_builds_and_readers_never_see_a_half_file() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;
        let scratch = scratch_dir();
        let thumbs = scratch.join("shelf-thumbs");
        let f = scratch.join("o.png");
        std::fs::write(&f, opaque_png(1600, 1400)).unwrap();
        let target = thumb_file(&thumbs, "same", std::fs::metadata(&f).unwrap().len());
        let stop = Arc::new(AtomicBool::new(false));
        let bad = Arc::new(AtomicUsize::new(0));
        let readers: Vec<_> = (0..3)
            .map(|_| {
                let (stop, bad, target) = (stop.clone(), bad.clone(), target.clone());
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        if let Ok(bytes) = std::fs::read(&target) {
                            if image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).is_err() {
                                bad.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                })
            })
            .collect();
        let builders: Vec<_> = (0..4)
            .map(|_| {
                let (f, thumbs) = (f.clone(), thumbs.clone());
                std::thread::spawn(move || {
                    for _ in 0..10 {
                        let _ = build_thumbnail_file(&f, &thumbs, "same");
                    }
                })
            })
            .collect();
        for b in builders {
            b.join().unwrap();
        }
        stop.store(true, Ordering::Relaxed);
        for r in readers {
            r.join().unwrap();
        }
        assert_eq!(bad.load(Ordering::Relaxed), 0, "a reader saw a half-written thumbnail");
        let left: Vec<_> = std::fs::read_dir(&thumbs).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(left, vec![target.clone()], "one thumbnail and no temp file may stay");
        assert_eq!(modified_of(&target), modified_of(&f));
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn unreadable_or_mismatched_candidates_are_not_built_and_leave_nothing() {
        let scratch = scratch_dir();
        let thumbs = scratch.join("shelf-thumbs");
        // A folder named like an image, a JPEG named .png, an empty file, a PNG named .jpg.
        std::fs::create_dir_all(scratch.join("dir.png")).unwrap();
        assert_eq!(build_thumbnail_file(&scratch.join("dir.png"), &thumbs, "a"), None);
        std::fs::write(scratch.join("j.png"), jpeg_of(900, 900)).unwrap();
        assert_eq!(build_thumbnail_file(&scratch.join("j.png"), &thumbs, "b"), None);
        std::fs::write(scratch.join("e.png"), b"").unwrap();
        assert_eq!(build_thumbnail_file(&scratch.join("e.png"), &thumbs, "c"), None);
        std::fs::write(scratch.join("p.jpg"), opaque_png(900, 900)).unwrap();
        assert_eq!(build_thumbnail_file(&scratch.join("p.jpg"), &thumbs, "d"), None);
        let left = std::fs::read_dir(&thumbs).map(|r| r.count()).unwrap_or(0);
        assert_eq!(left, 0, "no file may be left");
        let _ = std::fs::remove_dir_all(&scratch);
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;

    // A browser hands a dragged image over as a file in its temp folder,
    // which it deletes later: the shelf keeps its own copy of those.
    #[test]
    fn only_files_in_the_temp_folder_are_copied() {
        let temp = Path::new("C:/Users/u/AppData/Local/Temp");
        assert!(needs_own_copy(Path::new("C:/Users/u/AppData/Local/Temp/chrome_drag1/foto.png"), temp));
        assert!(needs_own_copy(Path::new("c:/users/U/appdata/local/temp/x.mp4"), temp));
        assert!(!needs_own_copy(Path::new("C:/Users/u/Videos/clip.mp4"), temp));
        assert!(!needs_own_copy(Path::new("C:/Users/u/AppData/Local/Temporal/x.png"), temp));
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ls-drop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_drop_is_stored_with_the_first_file_on_top_and_temp_files_copied() {
        let dir = scratch("order");
        let (temp, docs) = (dir.join("temp"), dir.join("docs"));
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::create_dir_all(docs.join("carpeta.png")).unwrap();
        let (doc, shot) = (docs.join("a.txt"), temp.join("b.png"));
        std::fs::write(&doc, b"a").unwrap();
        std::fs::write(&shot, b"b").unwrap();
        let kept = dir.join("kept.png");
        let list: Vec<String> = [&doc, &docs.join("gone.txt"), &shot, &docs.join("carpeta.png")]
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let files = prepare_drop(&list, &temp, |p| {
            std::fs::copy(p, &kept).unwrap();
            kept.clone()
        });
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        store::create_tables(&conn).unwrap();
        let images = store_drop(&conn, files, 1000).unwrap();
        let rows = store::shelf_list(&conn).unwrap();
        let got: Vec<(&str, &str)> = rows.iter().map(|r| (r.name.as_str(), r.kind.as_str())).collect();
        assert_eq!(got, [("a.txt", "file"), ("kept.png", "image"), ("carpeta.png", "file")]);
        assert_eq!(images.iter().map(|i| i.1.clone()).collect::<Vec<_>>(), [kept]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drag_ghost_is_the_thumbnail_when_there_is_one() {
        let dir = scratch("ghost");
        let thumbs = dir.join("shelf-thumbs");
        let original = dir.join("o.png");
        image::RgbaImage::from_pixel(800, 700, image::Rgba([1, 2, 3, 255])).save(&original).unwrap();
        let row = |kind: &str| ShelfRow { id: "x".into(), kind: kind.into(), text: None, path: None, name: "o".into(), added_at: 0 };
        assert_eq!(drag_preview(&thumbs, &row("image"), &original), Some(original.clone()), "none built yet");
        let built = build_thumbnail_file(&original, &thumbs, "x").expect("thumbnail file");
        assert_eq!(drag_preview(&thumbs, &row("image"), &original), Some(built));
        assert_eq!(drag_preview(&thumbs, &row("file"), &original), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_shelf_drop_message_is_taken() {
        assert!(is_drop_message("lightsper:shelf-drop"));
        assert!(!is_drop_message("{\"cmd\":\"x\"}"));
        assert!(!is_drop_message(""));
    }
}
