//! Overlay windows: one prewarmed, hidden, topmost window per monitor
//! (`capture-<index>`), only moved and shown on the hotkey path.

use tauri::{AppHandle, Manager, WebviewWindow};

use crate::platform::{self, MonitorInfo, Rect};
use crate::winmgr::{self, WinOpts};

pub const PREFIX: &str = "capture-";
/// Far outside every monitor: moving there is instant and synchronous,
/// unlike `hide()`, which is dispatched to the main thread.
const PARK: i32 = -32000;

pub fn label(index: usize) -> String {
    format!("{PREFIX}{index}")
}

fn opts(index: usize) -> WinOpts {
    let mut o = WinOpts::overlay(&label(index), &format!("capture.html?m={index}"));
    o.title = "CaptionTool".into();
    o.size = (640.0, 400.0);
    o.exclude_from_capture = true;
    o
}

pub fn get(app: &AppHandle, index: usize) -> Option<WebviewWindow> {
    app.get_webview_window(&label(index))
}

/// The overlay of monitor `m`, created hidden and parked on that monitor on
/// first use (so its DPI already matches when it is shown).
pub fn ensure(app: &AppHandle, m: &MonitorInfo) -> Option<WebviewWindow> {
    if let Some(w) = get(app, m.index) {
        return Some(w);
    }
    match winmgr::build(app, &opts(m.index)) {
        Ok(w) => {
            place(&w, m.rect);
            Some(w)
        }
        Err(e) => {
            log::error!("capture overlay {}: {e}", m.index);
            None
        }
    }
}

/// Move/resize to `r` (physical px). Crossing monitors with a different DPI
/// makes Windows rescale the window (WM_DPICHANGED); re-apply once if so.
pub fn place(w: &WebviewWindow, r: Rect) {
    platform::set_window_rect(w, r);
    let pos = w.outer_position().ok();
    let size = w.outer_size().ok();
    let exact = matches!((pos, size), (Some(p), Some(s))
        if p.x == r.x && p.y == r.y && s.width as i32 == r.w && s.height as i32 == r.h);
    if !exact {
        platform::set_window_rect(w, r);
    }
}

/// Take the overlay off every screen instantly, keeping its size.
pub fn park(w: &WebviewWindow, monitor: Rect) {
    platform::set_window_rect(w, Rect::new(PARK, PARK, monitor.w, monitor.h));
}

/// Hide, then put the hidden window back on its monitor so the next show is
/// only a show (no move across DPI boundaries on the hotkey path).
/// Must run on the main thread (hide is then synchronous).
pub fn hide_and_rehome(w: &WebviewWindow, monitor: Rect) {
    crate::platform::hide_window(&w);
    place(w, monitor);
}
