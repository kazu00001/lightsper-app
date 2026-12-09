//! What happens to a finished capture: copy, save, print, and the capture
//! history. Overlays are already off screen when these run (hide first).

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use super::files;
use super::frame::{self, ImageFmt};
use super::{end, restore, with_session, Kind};
use crate::error::{ok, AppError, AppResult};
use crate::media_history::{self, MediaItem, MediaKind};
use crate::platform::{self, Bitmap};
use crate::{paths, settings, toast};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Copy,
    Save,
    Print,
}

pub struct Timing {
    /// When Rust received the request.
    pub since: Instant,
    /// Milliseconds between the key press and the request (measured by the page).
    pub key_ms: f64,
}

impl Timing {
    fn total_ms(&self) -> f64 {
        self.key_ms + self.since.elapsed().as_secs_f64() * 1000.0
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(AppError::internal)
}

pub async fn deliver(app: &AppHandle, gen: u64, action: Action, bmp: Arc<Bitmap>, t: Timing) -> AppResult<Value> {
    match action {
        Action::Copy => copy(app, gen, bmp, t).await,
        Action::Save => save(app, gen, bmp).await,
        Action::Print => print(app, gen, bmp).await,
    }
}

async fn copy(app: &AppHandle, gen: u64, bmp: Arc<Bitmap>, t: Timing) -> AppResult<Value> {
    let b = bmp.clone();
    let res = blocking(move || platform::clipboard_set_image(&b, false)).await?;
    if let Err(e) = res {
        log::error!("capture copy: {e:#}");
        restore(app, gen);
        toast::error(app, "No se pudo copiar la captura. Probá de nuevo.");
        return ok(json!({ "status": "failed" }));
    }
    log::info!("latency: capture key->clipboard ready {:.0}ms ({}x{})", t.total_ms(), bmp.w, bmp.h);
    toast::success(app, "Copiado");
    end(app, gen, false);
    if settings::get(app).capture.keep_copied_captures {
        persist(app, bmp, None);
    }
    ok(json!({ "status": "done" }))
}

fn default_target(app: &AppHandle, kind: Kind, source: Option<&Path>) -> (PathBuf, String) {
    if let (Kind::Editor, Some(src)) = (kind, source) {
        if let Some(dir) = src.parent().filter(|d| d.is_dir()) {
            return (dir.to_path_buf(), frame::edited_file_name(src));
        }
    }
    let dir = settings::get(app)
        .capture
        .last_save_dir
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| paths::pictures_dir(app));
    (dir, frame::default_file_name(&paths::file_stamp()))
}

fn encode(bmp: &Bitmap, fmt: ImageFmt) -> anyhow::Result<Vec<u8>> {
    match fmt {
        ImageFmt::Png => bmp.encode_png(),
        ImageFmt::Jpeg => {
            let mut rgb = Vec::with_capacity((bmp.w * bmp.h * 3) as usize);
            for px in bmp.bgra.chunks_exact(4) {
                rgb.extend_from_slice(&[px[2], px[1], px[0]]);
            }
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode(
                &rgb,
                bmp.w,
                bmp.h,
                image::ExtendedColorType::Rgb8,
            )?;
            Ok(out)
        }
    }
}

async fn save(app: &AppHandle, gen: u64, bmp: Arc<Bitmap>) -> AppResult<Value> {
    let (kind, source) = with_session(gen, |s| Ok((s.kind, s.source.clone())))?;
    let (dir, name) = default_target(app, kind, source.as_deref());
    let dialog = app
        .dialog()
        .file()
        .set_title("Guardar captura")
        .set_directory(&dir)
        .set_file_name(&name)
        .add_filter("Imagen PNG", &["png"])
        .add_filter("Imagen JPG", &["jpg", "jpeg"]);
    let picked = blocking(move || dialog.blocking_save_file()).await?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        // Cancelled: back to the editor with everything as it was.
        restore(app, gen);
        return ok(json!({ "status": "cancelled" }));
    };
    let (path, fmt) = frame::output_format(&path);
    let b = bmp.clone();
    let p = path.clone();
    let written = blocking(move || -> anyhow::Result<()> {
        // Never truncate an existing file before the new bytes are complete (C4).
        files::write_atomic(&p, &encode(&b, fmt)?)?;
        Ok(())
    })
    .await?;
    if let Err(e) = written {
        log::error!("capture save {}: {e:#}", path.display());
        restore(app, gen);
        toast::error(app, "No se pudo guardar. Elegí otra carpeta o revisá el espacio libre.");
        return ok(json!({ "status": "failed" }));
    }
    if let Some(parent) = path.parent() {
        let _ = settings::update(app, &json!({ "capture": { "lastSaveDir": parent.to_string_lossy() } }));
    }
    toast::success(app, "Guardado");
    end(app, gen, true);
    persist(app, bmp, Some(path));
    ok(json!({ "status": "done" }))
}

async fn print(app: &AppHandle, gen: u64, bmp: Arc<Bitmap>) -> AppResult<Value> {
    let path = paths::temp_dir(app).join(format!("Captura {}.png", paths::file_stamp()));
    let p = path.clone();
    let res = blocking(move || -> anyhow::Result<()> {
        std::fs::write(&p, bmp.encode_png()?)?;
        platform::print_file(&p)
    })
    .await?;
    if let Err(e) = res {
        log::error!("capture print: {e:#}");
        restore(app, gen);
        toast::error(app, "No se pudo imprimir. Guardá la captura e imprimila desde otra app.");
        return ok(json!({ "status": "failed" }));
    }
    // The print dialog takes the focus; do not give it back to the previous app.
    end(app, gen, false);
    ok(json!({ "status": "done" }))
}

/// Capture history (last images): PNG under the captures folder (unless the
/// user saved it somewhere) + thumbnail. Background thread, off every hot path.
fn persist(app: &AppHandle, bmp: Arc<Bitmap>, saved: Option<PathBuf>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let t = Instant::now();
        let res = (|| -> anyhow::Result<()> {
            let path = match saved {
                Some(p) => p,
                None => {
                    let dir = paths::captures_dir(&app);
                    let p = frame::unique_path(&dir, &frame::default_file_name(&paths::file_stamp()), |p| p.exists());
                    std::fs::write(&p, bmp.encode_png()?)?;
                    p
                }
            };
            let mut item = MediaItem::new(MediaKind::Image, &path);
            item.width = bmp.w;
            item.height = bmp.h;
            let thumb = paths::thumbs_dir(&app).join(format!("{}.png", item.id));
            if let Ok(png) = bmp.thumbnail_png(320) {
                if std::fs::write(&thumb, png).is_ok() {
                    item.thumb = thumb.to_string_lossy().to_string();
                }
            }
            media_history::add(&app, &item)?;
            Ok(())
        })();
        match res {
            Ok(()) => log::info!("capture: history saved in {} ms", t.elapsed().as_millis()),
            Err(e) => log::warn!("capture history: {e:#}"),
        }
        let (expired, orphans) = media_history::enforce_retention(&app);
        if expired + orphans > 0 {
            log::info!("capture: retention removed {expired} copied captures and {orphans} orphan files");
        }
    });
}
