//! Floating folder window (`dictation`) and recorder window (`recorder`).
//!
//! The folder is prewarmed hidden at startup: transparent, topmost,
//! WS_EX_NOACTIVATE (never steals focus), excluded from captures. A hotkey
//! only positions and shows it. Its size follows the page content
//! (`setFolderSize`). The folder models are anchored at their bottom-center
//! so bubbles grow upward without moving the folder; the island is anchored
//! at its top-center, under the top edge of the screen, and grows downward.

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};

pub const FOLDER: &str = "dictation";
pub const RECORDER: &str = "recorder";

/// Logical content size reported by the page.
static SIZE: Mutex<(f64, f64)> = Mutex::new((232.0, 176.0));
/// Where the window was last put (its top-left) and the anchor point it was
/// put for, which differ when a bubble had to be moved to fit on the screen.
static PLACED: Mutex<Option<((i32, i32), (i32, i32))>> = Mutex::new(None);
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

/// Which edge of the window stays put when its size changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// The folder: bottom-center, so bubbles grow upward.
    Bottom,
    /// The island: top-center, so it hangs from the top edge.
    Top,
}

fn anchor_kind(app: &AppHandle) -> Anchor {
    if crate::settings::get(app).appearance.folder_model == "island" {
        Anchor::Top
    } else {
        Anchor::Bottom
    }
}

/// Window rect (physical px) for an anchor point and a size.
pub(crate) fn rect_at(ax: i32, ay: i32, pw: i32, ph: i32, kind: Anchor) -> Rect {
    match kind {
        Anchor::Bottom => Rect::new(ax - pw / 2, ay - ph, pw, ph),
        Anchor::Top => Rect::new(ax - pw / 2, ay, pw, ph),
    }
}

/// `r` moved up or down until it fits in the monitor, so the bubble of an
/// island parked near the bottom (or of a folder near the top) stays on
/// screen. Never sideways: the window has clear margins that may stick out.
pub(crate) fn fit(r: Rect, monitor: Rect) -> Rect {
    let y = r.y.min(monitor.bottom() - r.h).max(monitor.y);
    Rect::new(r.x, y, r.w, r.h)
}

/// The anchor point of a window at `top_left` with `size` (physical px):
/// what is saved when the user drags it, and what `rect_at` builds from.
pub(crate) fn anchor_of(top_left: (i32, i32), size: (i32, i32), kind: Anchor) -> (i32, i32) {
    match kind {
        Anchor::Bottom => (top_left.0 + size.0 / 2, top_left.1 + size.1),
        Anchor::Top => (top_left.0 + size.0 / 2, top_left.1),
    }
}

/// Anchor point (physical px). Where the user dragged it, if that spot is
/// still on a monitor; else the island hangs from the top-center of the work
/// area of the monitor under the cursor, and the folder sits above its taskbar.
fn anchor(app: &AppHandle) -> (i32, i32, f64) {
    if anchor_kind(app) == Anchor::Top {
        if let Some((x, y)) = crate::settings::get(app).ui_state.island_pos {
            if let Some(m) = platform::monitor_at(x, y) {
                return (x, y, m.scale);
            }
        }
        let m = platform::monitor_under_cursor().or_else(platform::primary_monitor);
        return match m {
            Some(m) => (m.work.x + m.work.w / 2, m.work.y + (10.0 * m.scale) as i32, m.scale),
            None => (800, 10, 1.0),
        };
    }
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

fn rect_for(ax: i32, ay: i32, scale: f64, kind: Anchor) -> Rect {
    let (w, h) = *SIZE.lock();
    let (pw, ph) = (platform::web_px(w, scale), platform::web_px(h, scale));
    rect_at(ax, ay, pw, ph, kind)
}

fn put(w: &WebviewWindow, (ax, ay, scale): (i32, i32, f64), kind: Anchor) {
    let r = rect_for(ax, ay, scale, kind);
    let r = platform::monitor_at(ax, if kind == Anchor::Bottom { ay - 1 } else { ay }).map_or(r, |m| fit(r, m.rect));
    *PLACED.lock() = Some(((r.x, r.y), (ax, ay)));
    platform::set_window_rect(w, r);
}

fn place(app: &AppHandle, w: &WebviewWindow) {
    put(w, anchor(app), anchor_kind(app));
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

/// The anchor point the window stands for: the one it was put for, or a new
/// one when it was dragged since.
fn current_anchor(w: &WebviewWindow, kind: Anchor) -> Option<(i32, i32, f64)> {
    let pos = w.outer_position().ok()?;
    let size = w.outer_size().ok()?;
    let scale = w.scale_factor().unwrap_or(1.0);
    let (x, y) = standing((pos.x, pos.y), (size.width as i32, size.height as i32), kind, *PLACED.lock());
    Some((x, y, scale))
}

fn standing(top_left: (i32, i32), size: (i32, i32), kind: Anchor, placed: Option<((i32, i32), (i32, i32))>) -> (i32, i32) {
    match placed {
        Some((at, anchor)) if at == top_left => anchor,
        _ => anchor_of(top_left, size, kind),
    }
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
        let kind = anchor_kind(app);
        let at = if w.is_visible().unwrap_or(false) {
            current_anchor(&w, kind).unwrap_or_else(|| anchor(app))
        } else {
            anchor(app)
        };
        put(&w, at, kind);
    }
}

/// The user dragged the folder or the island: `x, y` = new top-left
/// (physical px). Each model keeps its own spot.
pub fn save_position(app: &AppHandle, x: i32, y: i32) {
    let kind = anchor_kind(app);
    let Some(w) = folder(app) else { return };
    let size = w.outer_size().map(|s| (s.width as i32, s.height as i32)).unwrap_or((0, 0));
    let a = anchor_of((x, y), size, kind);
    let ui = crate::settings::get(app).ui_state;
    let saved = if kind == Anchor::Top { ui.island_pos } else { ui.folder_pos };
    if saved == Some(a) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = crate::settings::mutate(&app, |s| match kind {
            Anchor::Top => s.ui_state.island_pos = Some(a),
            Anchor::Bottom => s.ui_state.folder_pos = Some(a),
        });
    });
}

// -------------------------------------------------------------- recorder ----

fn recorder_opts() -> WinOpts {
    let mut o = WinOpts::new(RECORDER, "recorder.html");
    o.title = "Grabadora — Lightsper".into();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_grows_up_from_its_bottom_centre() {
        assert_eq!(rect_at(500, 900, 200, 100, Anchor::Bottom), Rect::new(400, 800, 200, 100));
    }

    #[test]
    fn the_island_hangs_down_from_its_top_centre() {
        assert_eq!(rect_at(500, 12, 200, 100, Anchor::Top), Rect::new(400, 12, 200, 100));
    }

    #[test]
    fn a_dragged_island_is_saved_by_its_top_centre() {
        assert_eq!(anchor_of((-1500, 300), (200, 40), Anchor::Top), (-1400, 300));
        assert_eq!(rect_at(-1400, 300, 200, 40, Anchor::Top), Rect::new(-1500, 300, 200, 40));
    }

    const SCREEN: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };

    #[test]
    fn a_bubble_near_an_edge_stays_on_the_screen() {
        // An island parked near the bottom, a folder near the top.
        assert_eq!(fit(rect_at(500, 1000, 320, 200, Anchor::Top), SCREEN), Rect::new(340, 880, 320, 200));
        assert_eq!(fit(rect_at(500, 120, 200, 300, Anchor::Bottom), SCREEN), Rect::new(400, 0, 200, 300));
    }

    #[test]
    fn what_fits_stays_where_it_was_put() {
        let island = rect_at(1900, 12, 320, 60, Anchor::Top);
        assert_eq!(fit(island, SCREEN), island, "clear margins may stick out sideways");
    }

    #[test]
    fn a_moved_bubble_gives_the_island_its_place_back() {
        let r = fit(rect_at(500, 1000, 320, 200, Anchor::Top), SCREEN);
        let placed = Some(((r.x, r.y), (500, 1000)));
        assert_eq!(standing((r.x, r.y), (320, 200), Anchor::Top, placed), (500, 1000));
        // Dragged since: the new spot counts.
        assert_eq!(standing((600, 300), (320, 200), Anchor::Top, placed), (760, 300));
    }

    #[test]
    fn a_dragged_folder_is_saved_by_its_bottom_centre() {
        assert_eq!(anchor_of((300, 800), (200, 100), Anchor::Bottom), (400, 900));
    }
}
