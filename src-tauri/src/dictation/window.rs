//! Floating folder window (`dictation`) and recorder window (`recorder`).
//!
//! The folder is prewarmed hidden at startup: transparent, topmost,
//! WS_EX_NOACTIVATE (never steals focus), excluded from captures. A hotkey
//! only positions and shows it. Its size follows the page content
//! (`setFolderSize`); it is anchored at its bottom-center so bubbles grow
//! upward without moving the folder.

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};

pub const FOLDER: &str = "dictation";
pub const RECORDER: &str = "recorder";

/// Logical content size reported by the page.
static SIZE: Mutex<(f64, f64)> = Mutex::new((232.0, 176.0));
/// Pending recorder tab ("record" | "file" | "pending") for the next mount.
static PENDING_TAB: Mutex<Option<String>> = Mutex::new(None);

pub fn prewarm(app: &AppHandle) {
    let mut o = WinOpts::overlay(FOLDER, "dictation.html");
    o.size = *SIZE.lock();
    o.focusable = false;
    o.exclude_from_capture = true;
    match winmgr::build(app, &o) {
        Ok(w) => {
            platform::set_no_activate(&w, true);
            place(app, &w);
        }
        Err(e) => log::error!("dictation window: {e}"),
    }
}

fn folder(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(FOLDER)
}

/// Bottom-center anchor (physical px): saved by the user, else above the
/// taskbar of the monitor under the cursor.
fn anchor(app: &AppHandle) -> (i32, i32, f64) {
    if let Some((x, y)) = crate::settings::get(app).ui_state.folder_pos {
        if let Some(m) = platform::monitor_at(x, y - 1) {
            return (x, y, m.scale);
        }
    }
    let m = platform::monitor_under_cursor().or_else(platform::primary_monitor);
    match m {
        Some(m) => (m.work.x + m.work.w / 2, m.work.bottom() - (36.0 * m.scale) as i32, m.scale),
        None => (800, 800, 1.0),
    }
}

fn rect_for(ax: i32, ay: i32, scale: f64) -> Rect {
    let (w, h) = *SIZE.lock();
    let (pw, ph) = (platform::web_px(w, scale), platform::web_px(h, scale));
    Rect::new(ax - pw / 2, ay - ph, pw, ph)
}

fn place(app: &AppHandle, w: &WebviewWindow) {
    let (ax, ay, scale) = anchor(app);
    platform::set_window_rect(w, rect_for(ax, ay, scale));
}

/// Position (when hidden) and show without activating. Cheap: no disk, no
/// network, the page is already rendered.
pub fn show_folder(app: &AppHandle) {
    // Startup builds the folder right after setup; a hotkey can beat it.
    if folder(app).is_none() {
        prewarm(app);
    }
    let Some(w) = folder(app) else { return };
    if !w.is_visible().unwrap_or(false) {
        place(app, &w);
    }
    platform::show_no_activate(&w);
}

pub fn hide_folder(app: &AppHandle) {
    if let Some(w) = folder(app) {
        crate::platform::hide_window(&w);
    }
}

fn current_anchor(w: &WebviewWindow) -> Option<(i32, i32, f64)> {
    let pos = w.outer_position().ok()?;
    let size = w.outer_size().ok()?;
    let scale = w.scale_factor().unwrap_or(1.0);
    Some((pos.x + size.width as i32 / 2, pos.y + size.height as i32, scale))
}

/// The page reports its content size (logical px).
pub fn set_size(app: &AppHandle, width: f64, height: f64) {
    let (width, height) = (width.clamp(40.0, 640.0), height.clamp(40.0, 640.0));
    {
        let mut s = SIZE.lock();
        if (s.0 - width).abs() < 0.5 && (s.1 - height).abs() < 0.5 {
            return;
        }
        *s = (width, height);
    }
    if let Some(w) = folder(app) {
        let (ax, ay, scale) = if w.is_visible().unwrap_or(false) {
            current_anchor(&w).unwrap_or_else(|| anchor(app))
        } else {
            anchor(app)
        };
        platform::set_window_rect(&w, rect_for(ax, ay, scale));
    }
}

/// The user dragged the folder: `x, y` = new top-left (physical px).
pub fn save_position(app: &AppHandle, x: i32, y: i32) {
    let Some(w) = folder(app) else { return };
    let size = w.outer_size().map(|s| (s.width as i32, s.height as i32)).unwrap_or((0, 0));
    let a = (x + size.0 / 2, y + size.1);
    if crate::settings::get(app).ui_state.folder_pos == Some(a) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = crate::settings::mutate(&app, |s| s.ui_state.folder_pos = Some(a));
    });
}

// -------------------------------------------------------------- recorder ----

fn recorder_opts() -> WinOpts {
    let mut o = WinOpts::new(RECORDER, "recorder.html");
    o.title = "Grabadora — CaptionTool".into();
    o.size = (860.0, 620.0);
    o.min_size = Some((660.0, 500.0));
    o.resizable = true;
    // Tauri's drop handler gives real file paths ("Transcribir archivo").
    o.file_drop = true;
    o
}

pub fn open_recorder(app: &AppHandle, tab: Option<&str>) {
    let existed = app.get_webview_window(RECORDER).is_some();
    match winmgr::build(app, &recorder_opts()) {
        Ok(w) => {
            if let Some(t) = tab {
                *PENDING_TAB.lock() = Some(t.to_string());
                let _ = w.emit_to(RECORDER, "dictation:recorder-tab", t);
            }
            if !existed {
                let _ = w.center();
            }
            winmgr::show_when_ready(&w);
        }
        Err(e) => log::error!("recorder window: {e}"),
    }
}

pub fn take_pending_tab() -> Option<String> {
    PENDING_TAB.lock().take()
}
