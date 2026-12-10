//! Item actions from the panel. Rule (S0): hide first, then do the work off
//! the IPC worker, and always give feedback (toast or the paste itself).

use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, WebviewWindow};

use super::history::{self, emit_changed, note_own_write};
use super::store::{self, ClipRow};
use super::{panel, reader};
use crate::error::{AppError, AppResult};
use crate::{db, platform, settings, toast};

fn missing() -> AppError {
    AppError::new(
        "missing_file",
        "El archivo ya no existe. Eliminá el elemento del historial.",
    )
}

fn existing_paths(row: &ClipRow) -> AppResult<Vec<PathBuf>> {
    let paths: Vec<PathBuf> = row
        .paths
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
    if paths.is_empty() {
        return Err(missing());
    }
    Ok(paths)
}

/// Toast when the target window is an administrator's: no Ctrl+V is sent.
const ADMIN_TOAST: &str = "Esa ventana es de administrador. Quedó copiado: pegalo con Ctrl+V.";

/// Put an item on the clipboard. Returns the toast text for a plain copy.
fn write_item(app: &AppHandle, row: &ClipRow) -> AppResult<&'static str> {
    let res = match row.kind.as_str() {
        "text" | "link" => {
            let text = row.text.as_deref().unwrap_or_default();
            platform::clipboard_set_text(text, false).map(|_| "Copiado")
        }
        "image" => {
            let path = row
                .paths
                .first()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .ok_or_else(missing)?;
            let (bmp, png) = reader::load_bitmap_and_png(&path).map_err(|e| {
                AppError::new("decode", "No se pudo leer la imagen.").with_detail(e.to_string())
            })?;
            platform::clipboard_set_image_with_png(&bmp, png.as_deref(), false).map(|_| "Copiado")
        }
        "video" => {
            let paths: Vec<_> = existing_paths(row)?
                .iter()
                .flat_map(|p| crate::recording::video_clipboard_files(app, p))
                .collect();
            let with_text = settings::get(app).clipboard.include_transcript_on_copy;
            let text = if with_text {
                row.transcript.as_deref()
            } else {
                None
            };
            platform::clipboard_set_files(&paths, text, false).map(|_| "Video copiado para pegar")
        }
        _ => {
            let paths = existing_paths(row)?;
            platform::clipboard_set_files(&paths, None, false).map(|_| "Copiado")
        }
    };
    let label = res.map_err(|e| {
        AppError::new(
            "clipboard_busy",
            "No se pudo copiar: otra app está usando el portapapeles. Probá de nuevo.",
        )
        .with_detail(e.to_string())
    })?;
    note_own_write();
    let conn = db::conn(app);
    let _ = store::touch(&conn, &row.id, db::now_ms());
    Ok(label)
}

/// Copy only: the panel closes and a short toast confirms.
pub fn copy(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = history::get(app, id)?;
    panel::hide(app);
    let app = app.clone();
    std::thread::spawn(move || match write_item(&app, &row) {
        Ok(label) => {
            toast::success(&app, label);
            emit_changed(&app);
        }
        Err(e) => toast::error(&app, &e.message),
    });
    Ok(())
}

/// Paste into the app that was in front before the panel opened.
pub fn paste(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = history::get(app, id)?;
    let target = panel::target();
    panel::hide(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let label = match write_item(&app, &row) {
            Ok(l) => l,
            Err(e) => {
                toast::error(&app, &e.message);
                return;
            }
        };
        emit_changed(&app);
        if target != 0 && platform::input_blocked(target) {
            // The item is on the clipboard; Windows would drop the Ctrl+V.
            log::info!("clipboard paste: the target window is elevated, copied only");
            toast::success(&app, ADMIN_TOAST);
        } else if target != 0 && platform::focus_window(target) {
            // Let the target restore its caret before the keystroke arrives.
            std::thread::sleep(Duration::from_millis(30));
            platform::send_paste();
        } else {
            log::info!("clipboard paste: no target window, copied only");
            toast::success(&app, label);
        }
    });
    Ok(())
}

pub fn pin(app: &AppHandle, id: &str, pinned: bool) -> AppResult<()> {
    let found = {
        let conn = db::conn(app);
        store::set_pinned(&conn, id, pinned)?
    };
    if !found {
        return Err(AppError::new(
            "not_found",
            "Ese elemento ya no está en el historial.",
        ));
    }
    if pinned {
        toast::success(app, "Elemento fijado");
    }
    emit_changed(app);
    Ok(())
}

pub fn remove(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = {
        let conn = db::conn(app);
        store::delete(&conn, id)?
    };
    if let Some(r) = row {
        history::remove_owned_files(app, &[(&r).into()]);
    }
    emit_changed(app);
    Ok(())
}

pub fn update_text(app: &AppHandle, id: &str, text: &str) -> AppResult<()> {
    if text.trim().is_empty() {
        return Err(AppError::new(
            "empty_text",
            "El texto está vacío. Escribí algo o eliminá el elemento.",
        ));
    }
    let (kind, tk) = reader::text_kinds(text);
    // Links are stored (and hashed) trimmed, like a fresh copy.
    let text = if kind == "link" { text.trim() } else { text };
    let ok = {
        let conn = db::conn(app);
        store::update_text(&conn, id, text, tk, kind, &reader::item_text_hash(kind, text))?
    };
    if !ok {
        return Err(AppError::new(
            "not_editable",
            "Solo se pueden editar textos y enlaces.",
        ));
    }
    emit_changed(app);
    Ok(())
}

fn first_path(row: &ClipRow) -> AppResult<PathBuf> {
    row.paths
        .first()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .ok_or_else(missing)
}

pub fn edit_image(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = history::get(app, id)?;
    let path = first_path(&row)?;
    if !(row.kind == "image" || super::classify::is_image_path(&path)) {
        return Err(AppError::new(
            "not_image",
            "Solo se pueden editar imágenes.",
        ));
    }
    panel::hide(app);
    crate::capture::open_image_editor(app, path);
    Ok(())
}

pub fn trim_video(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = history::get(app, id)?;
    if row.kind != "video" {
        return Err(AppError::new(
            "not_video",
            "Solo se pueden recortar videos.",
        ));
    }
    let path = first_path(&row)?;
    panel::hide(app);
    crate::recording::open_trimmer(app, path);
    Ok(())
}

pub fn reveal(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = history::get(app, id)?;
    let path = first_path(&row)?;
    panel::hide(app);
    platform::reveal_path(&path).map_err(|e| {
        AppError::new("reveal", "No se pudo abrir la carpeta.").with_detail(e.to_string())
    })
}

pub fn open(app: &AppHandle, id: &str) -> AppResult<()> {
    let row = history::get(app, id)?;
    if row.kind == "link" {
        let url = row.text.unwrap_or_default();
        panel::hide(app);
        return open_url(&url);
    }
    let path = first_path(&row)?;
    panel::hide(app);
    platform::open_path(&path).map_err(|e| {
        AppError::new("open", "No se pudo abrir el archivo.").with_detail(e.to_string())
    })
}

fn open_url(url: &str) -> AppResult<()> {
    let u = if url.to_ascii_lowercase().starts_with("www.") {
        format!("https://{url}")
    } else {
        url.to_string()
    };
    let parsed =
        url::Url::parse(&u).map_err(|_| AppError::new("bad_link", "El enlace no es válido."))?;
    if !matches!(parsed.scheme(), "http" | "https" | "mailto" | "ftp") {
        return Err(AppError::new(
            "bad_link",
            "Ese tipo de enlace no se abre desde acá.",
        ));
    }
    platform::open_path(Path::new(parsed.as_str())).map_err(|e| {
        AppError::new("open", "No se pudo abrir el enlace.").with_detail(e.to_string())
    })
}

/// Drag files/images out of a window into another app (OS drag & drop).
/// Text is dragged by the page itself (HTML5). Returns false for text.
pub fn drag_files(
    app: &AppHandle,
    window: &WebviewWindow,
    paths: Vec<PathBuf>,
    preview: Option<PathBuf>,
    hide_panel_on_drop: bool,
) -> AppResult<bool> {
    let w = window.clone();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let image = match preview.filter(|p| p.exists()) {
            Some(p) => drag::Image::File(p),
            None => drag::Image::Raw(Vec::new()),
        };
        let res = drag::start_drag(
            &w,
            drag::DragItem::Files(paths),
            image,
            move |result, _pos| {
                if hide_panel_on_drop && matches!(result, drag::DragResult::Dropped) {
                    panel::hide(&handle);
                }
            },
            drag::Options::default(),
        );
        if let Err(e) = res {
            log::warn!("clipboard drag: {e}");
        }
    })?;
    Ok(true)
}

pub fn start_drag(app: &AppHandle, window: &WebviewWindow, id: &str) -> AppResult<bool> {
    let row = history::get(app, id)?;
    if row.kind == "text" || row.kind == "link" {
        return Ok(false);
    }
    let paths = existing_paths(&row)?;
    let preview = row
        .thumb
        .as_ref()
        .map(PathBuf::from)
        .or_else(|| (row.kind == "image").then(|| paths[0].clone()));
    drag_files(app, window, paths, preview, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_administrator_toast_tells_the_user_to_paste_by_hand() {
        assert_eq!(ADMIN_TOAST, "Esa ventana es de administrador. Quedó copiado: pegalo con Ctrl+V.");
    }

    #[test]
    fn the_administrator_toast_fits_the_two_lines_a_toast_shows() {
        assert!(ADMIN_TOAST.chars().count() <= 90);
    }
}
