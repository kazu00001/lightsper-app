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
    // Keep Tauri's file-drop handler: dropped files arrive with their paths.
    o.file_drop = true;
    o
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

pub fn add_paths(app: &AppHandle, list: &[String]) -> AppResult<bool> {
    let now = db::now_ms();
    let mut added = 0;
    {
        let conn = db::conn(app);
        for (i, s) in list.iter().enumerate() {
            let p = PathBuf::from(s);
            if !p.exists() {
                continue;
            }
            let kind = if p.is_file() && classify::is_image_path(&p) {
                "image"
            } else {
                "file"
            };
            // Keep drop order: the first dropped file ends on top.
            store::shelf_add(
                &conn,
                kind,
                None,
                Some(s),
                &name_of(&p),
                now + (list.len() - i) as i64,
            )?;
            added += 1;
        }
    }
    if added == 0 {
        return Err(AppError::new(
            "missing_file",
            "No se encontraron esos archivos. Probá arrastrarlos de nuevo.",
        ));
    }
    changed(app);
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
            {
                let conn = db::conn(app);
                store::shelf_add(
                    &conn,
                    "image",
                    None,
                    Some(&s),
                    &name_of(&file),
                    db::now_ms(),
                )?;
            }
            changed(app);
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
    let preview = (r.kind == "image").then(|| p.clone());
    actions::drag_files(app, window, vec![p], preview, false)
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
