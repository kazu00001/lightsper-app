//! Recording windows: the controls bar (`recbar`) and the area frame
//! (`recframe`). Both are prewarmed hidden and only shown/moved on start.
//!
//! - `recbar` is excluded from capture and never takes focus.
//! - `recframe` covers the whole monitor, transparent and click-through; its
//!   border is drawn just OUTSIDE the recorded area (so it never shows in the
//!   video) and its drawing layer sits inside the area (so drawings are
//!   recorded). It becomes interactive only while drawing, dragging, or with
//!   the cursor over the border band — tracked by a light 40 ms poller.

use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::platform::{self, MonitorInfo, Rect};
use crate::winmgr::{self, WinOpts};

pub const BAR: &str = "recbar";
pub const FRAME: &str = "recframe";
pub const EVENT_FRAME: &str = "recording:frame";

/// Bar content size in logical px, reported by the page (`barSize`).
static BAR_SIZE: Mutex<(f64, f64)> = Mutex::new((372.0, 52.0));
static DRAW: AtomicBool = AtomicBool::new(false);
static DRAGGING: AtomicBool = AtomicBool::new(false);
static POLL_GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameInfo {
    pub visible: bool,
    /// Recorded area, physical virtual-desktop px.
    pub rect: Rect,
    /// Monitor the frame window covers.
    pub monitor: Rect,
    pub scale: f64,
    pub full_screen: bool,
    pub draw_mode: bool,
}

static FRAME_INFO: Mutex<Option<FrameInfo>> = Mutex::new(None);

pub fn frame_info() -> Option<FrameInfo> {
    FRAME_INFO.lock().clone()
}

pub fn prewarm(app: &AppHandle) {
    let mut bar = WinOpts::overlay(BAR, "recbar.html");
    bar.size = *BAR_SIZE.lock();
    bar.focusable = false;
    bar.exclude_from_capture = true;
    match winmgr::build(app, &bar) {
        Ok(w) => platform::set_no_activate(&w, true),
        Err(e) => log::error!("recbar window: {e}"),
    }
    let mut frame = WinOpts::overlay(FRAME, "recframe.html");
    frame.size = (800.0, 600.0);
    frame.focusable = false;
    match winmgr::build(app, &frame) {
        Ok(w) => {
            let _ = w.set_ignore_cursor_events(true);
            platform::set_no_activate(&w, true);
        }
        Err(e) => log::error!("recframe window: {e}"),
    }
}

fn win(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    app.get_webview_window(label)
}

/// Show (or move) both windows around `area`.
pub fn show(app: &AppHandle, monitor: &MonitorInfo, area: Rect, full_screen: bool) {
    let info = FrameInfo {
        visible: true,
        rect: area,
        monitor: monitor.rect,
        scale: monitor.scale,
        full_screen,
        draw_mode: DRAW.load(Ordering::Relaxed),
    };
    *FRAME_INFO.lock() = Some(info.clone());
    if let Some(w) = win(app, FRAME) {
        let _ = w.emit_to(FRAME, EVENT_FRAME, &info);
        platform::set_window_rect(&w, monitor.rect);
        platform::show_no_activate(&w);
    }
    place_bar(app, monitor, area);
    if let Some(w) = win(app, BAR) {
        platform::show_no_activate(&w);
    }
    start_poller(app);
}

fn place_bar(app: &AppHandle, monitor: &MonitorInfo, area: Rect) {
    let Some(w) = win(app, BAR) else { return };
    let (lw, lh) = *BAR_SIZE.lock();
    let size = (
        (lw * monitor.scale).round() as i32,
        (lh * monitor.scale).round() as i32,
    );
    let (x, y) = super::logic::place_bar(area, monitor.work, size, (10.0 * monitor.scale) as i32);
    platform::set_window_rect(&w, Rect::new(x, y, size.0, size.1));
}

/// The bar's content changed size (logical px).
pub fn set_bar_size(app: &AppHandle, w: f64, h: f64) {
    *BAR_SIZE.lock() = (w.clamp(120.0, 900.0), h.clamp(32.0, 200.0));
    if let Some(info) = frame_info().filter(|i| i.visible) {
        if let Some(m) = platform::monitors()
            .into_iter()
            .find(|m| m.rect == info.monitor)
        {
            place_bar(app, &m, info.rect);
        }
    }
}

pub fn hide(app: &AppHandle) {
    POLL_GEN.fetch_add(1, Ordering::SeqCst);
    DRAW.store(false, Ordering::Relaxed);
    DRAGGING.store(false, Ordering::Relaxed);
    if let Some(i) = FRAME_INFO.lock().as_mut() {
        i.visible = false;
        i.draw_mode = false;
    }
    for l in [BAR, FRAME] {
        if let Some(w) = win(app, l) {
            let _ = w.hide();
        }
    }
    if let Some(w) = win(app, FRAME) {
        let _ = w.set_ignore_cursor_events(true);
        let _ = w.emit_to(FRAME, EVENT_FRAME, frame_info());
    }
}

pub fn set_draw(app: &AppHandle, on: bool) {
    DRAW.store(on, Ordering::Relaxed);
    let info = {
        let mut g = FRAME_INFO.lock();
        if let Some(i) = g.as_mut() {
            i.draw_mode = on;
        }
        g.clone()
    };
    if let Some(w) = win(app, FRAME) {
        let _ = w.set_ignore_cursor_events(!on);
        let _ = w.emit_to(FRAME, EVENT_FRAME, info);
    }
}

pub fn set_dragging(on: bool) {
    DRAGGING.store(on, Ordering::Relaxed);
}

/// Pointer within the grab band around the area border.
pub fn on_border(p: (i32, i32), area: Rect, band: i32) -> bool {
    let outer = Rect::new(
        area.x - band,
        area.y - band,
        area.w + 2 * band,
        area.h + 2 * band,
    );
    let inner_pad = band / 3;
    let inner = Rect::new(
        area.x + inner_pad,
        area.y + inner_pad,
        area.w - 2 * inner_pad,
        area.h - 2 * inner_pad,
    );
    outer.contains(p.0, p.1) && !inner.contains(p.0, p.1)
}

fn start_poller(app: &AppHandle) {
    let gen = POLL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::Builder::new()
        .name("rec-frame-hover".into())
        .spawn(move || {
            let mut interactive = false;
            while POLL_GEN.load(Ordering::SeqCst) == gen {
                std::thread::sleep(Duration::from_millis(40));
                let Some(info) = frame_info() else { continue };
                if !info.visible {
                    break;
                }
                let want = DRAW.load(Ordering::Relaxed)
                    || DRAGGING.load(Ordering::Relaxed)
                    || (!info.full_screen
                        && on_border(
                            platform::cursor_pos(),
                            info.rect,
                            (14.0 * info.scale) as i32,
                        ));
                if want != interactive {
                    interactive = want;
                    if let Some(w) = app.get_webview_window(FRAME) {
                        let _ = w.set_ignore_cursor_events(!want);
                    }
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_band_is_outside_and_a_little_inside() {
        let a = Rect::new(100, 100, 400, 300);
        assert!(on_border((95, 200), a, 14)); // just outside left edge
        assert!(on_border((102, 200), a, 14)); // a hair inside
        assert!(!on_border((200, 200), a, 14)); // interior stays click-through
        assert!(!on_border((50, 200), a, 14)); // far outside
        assert!(on_border((510, 405), a, 14)); // bottom-right corner handle
    }
}
