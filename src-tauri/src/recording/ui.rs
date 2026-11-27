//! Recording windows: the controls bar (`recbar`) and the area frame
//! (`recframe`). Both are prewarmed hidden and only shown/moved on start.
//!
//! - `recbar` is excluded from capture and never takes focus.
//! - `recframe` covers the whole monitor and is transparent; its border is
//!   drawn just OUTSIDE the recorded area (so it never shows in the video) and
//!   its drawing layer sits inside the area (so drawings are recorded). A
//!   window region clips it to the border band, so everywhere else clicks go
//!   to the apps below; while drawing or dragging the region is the whole
//!   window. (No `set_ignore_cursor_events`: tao re-applies its window flags
//!   on that call and hides a window shown with `show_no_activate`.)

use parking_lot::Mutex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::platform::{self, MonitorInfo, Rect, Region};
use crate::winmgr::{self, WinOpts};

pub const BAR: &str = "recbar";
pub const FRAME: &str = "recframe";
pub const EVENT_FRAME: &str = "recording:frame";

/// Bar content size in CSS px, reported by the page (`barSize`).
static BAR_SIZE: Mutex<(f64, f64)> = Mutex::new((372.0, 52.0));
static DRAW: AtomicBool = AtomicBool::new(false);
static DRAGGING: AtomicBool = AtomicBool::new(false);
/// Border band around the area, CSS px (matches the grips in frame.css).
const BAND_OUT: f64 = 16.0;
const BAND_IN: f64 = 5.0;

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
            platform::set_window_region(&w, Region::Empty);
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
        apply_region(&w);
        platform::show_no_activate(&w);
    }
    place_bar(app, monitor, area);
    if let Some(w) = win(app, BAR) {
        platform::show_no_activate(&w);
    }
}

/// Clickable/visible part of the frame window, relative to the monitor it
/// covers. `px` is device px per CSS px (monitor scale × text size).
pub fn frame_region(area: Rect, monitor: Rect, px: f64, full_screen: bool, interactive: bool) -> Region {
    if interactive {
        return Region::Full;
    }
    if full_screen {
        return Region::Empty;
    }
    let out = platform::web_px_with(BAND_OUT, px, 1.0);
    let inn = platform::web_px_with(BAND_IN, px, 1.0);
    let (x, y) = (area.x - monitor.x, area.y - monitor.y);
    Region::Ring {
        outer: Rect::new(x - out, y - out, area.w + 2 * out, area.h + 2 * out),
        inner: Rect::new(x + inn, y + inn, area.w - 2 * inn, area.h - 2 * inn),
    }
}

fn apply_region(w: &WebviewWindow) {
    let region = match frame_info().filter(|i| i.visible) {
        Some(i) => {
            let px = i.scale * platform::text_scale();
            let interactive = DRAW.load(Ordering::Relaxed) || DRAGGING.load(Ordering::Relaxed);
            frame_region(i.rect, i.monitor, px, i.full_screen, interactive)
        }
        None => Region::Empty,
    };
    platform::set_window_region(w, region);
}

fn place_bar(app: &AppHandle, monitor: &MonitorInfo, area: Rect) {
    let Some(w) = win(app, BAR) else { return };
    let (lw, lh) = *BAR_SIZE.lock();
    let size = (platform::web_px(lw, monitor.scale), platform::web_px(lh, monitor.scale));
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
    DRAW.store(false, Ordering::Relaxed);
    DRAGGING.store(false, Ordering::Relaxed);
    if let Some(i) = FRAME_INFO.lock().as_mut() {
        i.visible = false;
        i.draw_mode = false;
    }
    for l in [BAR, FRAME] {
        if let Some(w) = win(app, l) {
            crate::platform::hide_window(&w);
        }
    }
    if let Some(w) = win(app, FRAME) {
        apply_region(&w);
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
        apply_region(&w);
        let _ = w.emit_to(FRAME, EVENT_FRAME, info);
    }
}

/// A grip drag started/ended on the frame page.
pub fn set_dragging(app: &AppHandle, on: bool) {
    DRAGGING.store(on, Ordering::Relaxed);
    if let Some(w) = win(app, FRAME) {
        apply_region(&w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect { x: -1920, y: 1010, w: 1920, h: 1080 };

    #[test]
    fn idle_frame_is_a_ring_around_the_area_in_window_coordinates() {
        let area = Rect::new(-1820, 1110, 400, 300);
        let r = frame_region(area, MON, 1.0, false, false);
        assert_eq!(
            r,
            Region::Ring {
                outer: Rect::new(100 - 16, 100 - 16, 400 + 32, 300 + 32),
                inner: Rect::new(100 + 5, 100 + 5, 400 - 10, 300 - 10),
            }
        );
    }

    #[test]
    fn ring_band_follows_the_web_scale() {
        let area = Rect::new(-1820, 1110, 400, 300);
        let Region::Ring { outer, inner } = frame_region(area, MON, 1.1, false, false) else {
            panic!("expected a ring");
        };
        assert_eq!(outer.x, 100 - 18); // ceil(16 × 1.1)
        assert_eq!(inner.x, 100 + 6); // ceil(5 × 1.1)
    }

    #[test]
    fn drawing_or_dragging_takes_the_whole_window() {
        let area = Rect::new(-1820, 1110, 400, 300);
        assert_eq!(frame_region(area, MON, 1.0, false, true), Region::Full);
        assert_eq!(frame_region(area, MON, 1.0, true, true), Region::Full);
    }

    #[test]
    fn full_screen_frame_lets_every_click_through() {
        assert_eq!(frame_region(MON, MON, 1.0, true, false), Region::Empty);
    }
}
