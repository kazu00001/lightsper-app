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
/// Where the bar window is (physical virtual-desktop px), for the hole the
/// interactive frame leaves over it.
static BAR_RECT: Mutex<Option<Rect>> = Mutex::new(None);
/// Top-left the user dragged the bar to, kept until the recording ends.
static BAR_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// An ongoing bar drag: (cursor, bar top-left) when it started.
static BAR_DRAG: Mutex<Option<((i32, i32), (i32, i32))>> = Mutex::new(None);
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

/// Where the controls bar is (physical virtual-desktop px), once placed.
pub(super) fn bar_rect() -> Option<Rect> {
    *BAR_RECT.lock()
}

/// Build whichever of the two windows is missing (at startup, or on use in
/// "Ultra ahorro"); one that exists is left exactly as it is.
pub fn prewarm(app: &AppHandle) {
    if win(app, BAR).is_none() {
        build_bar(app);
    }
    if win(app, FRAME).is_none() {
        build_frame(app);
    }
}

fn build_bar(app: &AppHandle) {
    let mut bar = WinOpts::overlay(BAR, "recbar.html");
    bar.size = *BAR_SIZE.lock();
    bar.focusable = false;
    bar.exclude_from_capture = true;
    match winmgr::build(app, &bar) {
        Ok(w) => platform::set_no_activate(&w, true),
        Err(e) => log::error!("recbar window: {e}"),
    }
}

fn build_frame(app: &AppHandle) {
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
    // Built on use and closed after they hide: built again here when
    // missing. Both pages ask for their state when they load, so nothing sent
    // before is missed; the first show waits for them (the recording itself
    // already runs) so the controls never appear half drawn.
    prewarm(app);
    if !winmgr::wait_ready(&[BAR, FRAME], std::time::Duration::from_millis(1500)) {
        log::warn!("recording: controls shown before their pages were ready");
    }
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
    // Optional click rings: returns at once while that option is off.
    super::clicks::show(app, monitor.rect);
}

/// What the frame is doing besides showing its border.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interact {
    Idle,
    /// A drawing tool is on: the area takes the clicks.
    Drawing,
    /// A grip is being dragged: the border follows the cursor anywhere.
    Dragging,
}

/// Clickable/visible part of the frame window, relative to the monitor it
/// covers. `px` is device px per CSS px (monitor scale × text size).
pub fn frame_region(area: Rect, monitor: Rect, px: f64, full_screen: bool, mode: Interact, bar: Option<Rect>) -> Region {
    let out = platform::web_px_with(BAND_OUT, px, 1.0);
    let (x, y) = (area.x - monitor.x, area.y - monitor.y);
    // Always minus a hole over the bar: overlapping topmost windows do not
    // reliably keep the bar on top, a hole always works.
    let hole = match bar {
        Some(b) if b.w > 0 && b.h > 0 => Some(Rect::new(b.x - monitor.x, b.y - monitor.y, b.w, b.h)),
        _ => None,
    };
    match mode {
        Interact::Dragging => {
            return match hole {
                Some(inner) => Region::Ring { outer: Rect::new(0, 0, monitor.w, monitor.h), inner },
                None => Region::Full,
            };
        }
        // Only the area and its band: the rest of the window is never shown,
        // so nothing WebView2 left unpainted there can flash white.
        Interact::Drawing => {
            return Region::Ring {
                outer: Rect::new(x - out, y - out, area.w + 2 * out, area.h + 2 * out),
                inner: hole.unwrap_or(Rect::new(0, 0, 0, 0)),
            };
        }
        Interact::Idle => {}
    }
    if full_screen {
        return Region::Empty;
    }
    let inn = platform::web_px_with(BAND_IN, px, 1.0);
    Region::Ring {
        outer: Rect::new(x - out, y - out, area.w + 2 * out, area.h + 2 * out),
        inner: Rect::new(x + inn, y + inn, area.w - 2 * inn, area.h - 2 * inn),
    }
}

fn current_region() -> Region {
    match frame_info().filter(|i| i.visible) {
        Some(i) => {
            let px = i.scale * platform::text_scale();
            let mode = if DRAGGING.load(Ordering::Relaxed) {
                Interact::Dragging
            } else if DRAW.load(Ordering::Relaxed) {
                Interact::Drawing
            } else {
                Interact::Idle
            };
            let bar = *BAR_RECT.lock();
            frame_region(i.rect, i.monitor, px, i.full_screen, mode, bar)
        }
        None => Region::Empty,
    }
}

/// Set the frame's region on the window's own (main) thread. Callers run on
/// RPC and session threads; calling `SetWindowRgn` from there left the old
/// ring in place (the pen then clicked through to the desktop). The region is
/// computed when the closure runs, so queued updates always end on the latest
/// state.
fn apply_region(w: &WebviewWindow) {
    let w2 = w.clone();
    let queued = w.run_on_main_thread(move || platform::set_window_region(&w2, current_region()));
    if queued.is_err() {
        platform::set_window_region(w, current_region());
    }
}

fn place_bar(app: &AppHandle, monitor: &MonitorInfo, area: Rect) {
    let Some(w) = win(app, BAR) else { return };
    let (lw, lh) = *BAR_SIZE.lock();
    let size = (platform::web_px(lw, monitor.scale), platform::web_px(lh, monitor.scale));
    // A bar the user moved stays where they put it: the tools growing or the
    // area moving do not send it back under the area.
    // Copied out first: no lock stays held while the window moves.
    let pos = *BAR_POS.lock();
    let (x, y) = match pos {
        Some(p) => super::logic::drag_bar(p, (0, 0), (0, 0), size, monitor.rect),
        None => super::logic::place_bar(area, monitor.work, size, (10.0 * monitor.scale) as i32),
    };
    set_bar_rect(app, &w, Rect::new(x, y, size.0, size.1));
}

fn set_bar_rect(app: &AppHandle, w: &WebviewWindow, r: Rect) {
    platform::set_window_rect(w, r);
    *BAR_RECT.lock() = Some(r);
    // The bar grows when the tools show: move the frame's hole with it.
    if let Some(f) = win(app, FRAME) {
        apply_region(&f);
    }
}

/// The bar's content changed size (logical px).
pub fn set_bar_size(app: &AppHandle, w: f64, h: f64) {
    *BAR_SIZE.lock() = (w.clamp(120.0, 900.0), h.clamp(32.0, 200.0));
    if let Some(info) = frame_info().filter(|i| i.visible) {
        if let Some(m) = platform::monitors()
            .into_iter()
            .find(|m| m.rect == info.monitor)
        {
            // On screen: grow or shrink from the left edge. Re-centering
            // moved the window while the page still showed the old layout,
            // so the bar flashed doubled for a frame.
            let next = resized_bar(m.scale, m.rect);
            match (next, win(app, BAR)) {
                (Some(r), Some(bar)) => set_bar_rect(app, &bar, r),
                _ => place_bar(app, &m, info.rect),
            }
        }
    }
}

/// Where the bar on screen goes at its new size, or `None` before it is
/// placed. Every lock is released on return: the caller stores the rect in
/// BAR_RECT, and parking_lot locks are not reentrant.
fn resized_bar(scale: f64, monitor: Rect) -> Option<Rect> {
    let cur = (*BAR_RECT.lock())?;
    let (lw, lh) = *BAR_SIZE.lock();
    let size = (platform::web_px(lw, scale), platform::web_px(lh, scale));
    let (x, y) = super::logic::resize_bar(cur, size, monitor);
    Some(Rect::new(x, y, size.0, size.1))
}

/// The user drags the bar by its body. `start` notes the cursor and the bar;
/// each `move` reads the cursor again (physical px, so a monitor with another
/// scale or a negative origin needs no conversion); `end` lets go.
pub fn bar_drag(app: &AppHandle, phase: &str) {
    match phase {
        "start" => {
            let bar = *BAR_RECT.lock();
            if let Some(r) = bar {
                *BAR_DRAG.lock() = Some((platform::cursor_pos(), (r.x, r.y)));
            }
        }
        "move" => {
            let drag = *BAR_DRAG.lock();
            let bar = *BAR_RECT.lock();
            let (Some((from, origin)), Some(r), Some(info)) = (drag, bar, frame_info().filter(|i| i.visible)) else {
                return;
            };
            let (x, y) = super::logic::drag_bar(origin, from, platform::cursor_pos(), (r.w, r.h), info.monitor);
            if (x, y) == (r.x, r.y) {
                return;
            }
            *BAR_POS.lock() = Some((x, y));
            if let Some(w) = win(app, BAR) {
                set_bar_rect(app, &w, Rect::new(x, y, r.w, r.h));
            }
        }
        _ => *BAR_DRAG.lock() = None,
    }
}

pub fn hide(app: &AppHandle) {
    *BAR_POS.lock() = None;
    *BAR_DRAG.lock() = None;
    DRAW.store(false, Ordering::Relaxed);
    DRAGGING.store(false, Ordering::Relaxed);
    if let Some(i) = FRAME_INFO.lock().as_mut() {
        i.visible = false;
        i.draw_mode = false;
    }
    for l in [BAR, FRAME] {
        if let Some(w) = win(app, l) {
            let t = std::time::Instant::now();
            crate::platform::hide_window(&w);
            log::info!("latency: recording hide {l} in {} ms", t.elapsed().as_millis());
        }
    }
    if let Some(w) = win(app, FRAME) {
        apply_region(&w);
        let _ = w.emit_to(FRAME, EVENT_FRAME, frame_info());
    }
    super::clicks::hide(app);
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

/// Re-send the current frame state to the frame page, without moving or
/// showing anything.
pub fn refresh_frame(app: &AppHandle) {
    if let Some(w) = win(app, FRAME) {
        let _ = w.emit_to(FRAME, EVENT_FRAME, frame_info());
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
        let r = frame_region(area, MON, 1.0, false, Interact::Idle, None);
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
        let Region::Ring { outer, inner } = frame_region(area, MON, 1.1, false, Interact::Idle, None) else {
            panic!("expected a ring");
        };
        assert_eq!(outer.x, 100 - 18); // ceil(16 × 1.1)
        assert_eq!(inner.x, 100 + 6); // ceil(5 × 1.1)
    }

    #[test]
    fn dragging_takes_the_whole_window() {
        // The border follows the cursor anywhere on the monitor.
        let area = Rect::new(-1820, 1110, 400, 300);
        assert_eq!(frame_region(area, MON, 1.0, false, Interact::Dragging, None), Region::Full);
        assert_eq!(frame_region(area, MON, 1.0, true, Interact::Dragging, None), Region::Full);
    }

    #[test]
    fn dragging_leaves_a_hole_over_the_bar() {
        // MON starts at (-1920, 1010); the bar sits at (-1500, 1900).
        let area = Rect::new(-1820, 1110, 400, 300);
        let bar = Rect::new(-1500, 1900, 300, 50);
        assert_eq!(
            frame_region(area, MON, 1.0, false, Interact::Dragging, Some(bar)),
            Region::Ring { outer: Rect::new(0, 0, 1920, 1080), inner: Rect::new(420, 890, 300, 50) }
        );
    }

    // Drawing only happens inside the area. Showing the whole window exposed
    // parts WebView2 never repainted after the region change: a white strip.
    #[test]
    fn drawing_covers_only_the_area_and_its_band() {
        let area = Rect::new(-1820, 1110, 400, 300);
        assert_eq!(
            frame_region(area, MON, 1.0, false, Interact::Drawing, None),
            Region::Ring { outer: Rect::new(100 - 16, 100 - 16, 400 + 32, 300 + 32), inner: Rect::new(0, 0, 0, 0) }
        );
    }

    #[test]
    fn drawing_leaves_a_hole_over_the_bar() {
        // Full screen: the bar sits inside the area.
        let bar = Rect::new(-1500, 1900, 300, 50);
        assert_eq!(
            frame_region(MON, MON, 1.0, true, Interact::Drawing, Some(bar)),
            Region::Ring { outer: Rect::new(-16, -16, 1920 + 32, 1080 + 32), inner: Rect::new(420, 890, 300, 50) }
        );
    }

    #[test]
    fn full_screen_frame_lets_every_click_through() {
        assert_eq!(frame_region(MON, MON, 1.0, true, Interact::Idle, Some(Rect::new(-1500, 1900, 300, 50))), Region::Empty);
    }

    // v0.5.4 froze the app: the bar's resize held BAR_RECT while it stored
    // the new rect, and parking_lot locks are not reentrant. The resize must
    // hand back the rect with every lock released.
    #[test]
    fn a_resized_bar_releases_its_locks_before_moving() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            *BAR_RECT.lock() = Some(Rect::new(-1500, 1100, 400, 60));
            *BAR_SIZE.lock() = (320.0, 30.0);
            let next = resized_bar(2.0, MON);
            // What set_bar_rect does next: store the rect.
            *BAR_RECT.lock() = next;
            let _ = tx.send(next);
        });
        let next = rx.recv_timeout(std::time::Duration::from_secs(2)).expect("the resize deadlocked");
        let size = (platform::web_px(320.0, 2.0), platform::web_px(30.0, 2.0));
        assert_eq!(next, Some(Rect::new(-1500, 1100, size.0, size.1)));
    }
}
