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
    o.title = "Lightsper".into();
    // Built tiny: the graphics memory of a window follows the largest size it
    // ever had, so a full-screen overlay would hold a monitor's worth while
    // it waits. It grows to its monitor as it shows (see `waiting_rect`).
    o.size = (WAITING_SIZE as f64, WAITING_SIZE as f64);
    o.exclude_from_capture = true;
    o
}

pub fn get(app: &AppHandle, index: usize) -> Option<WebviewWindow> {
    app.get_webview_window(&label(index))
}

/// Side of a hidden overlay waiting for a capture, in physical px.
pub const WAITING_SIZE: i32 = 16;

/// Where a hidden overlay waits: tiny, in the corner of its monitor, so its
/// DPI already matches when it grows and shows.
pub fn waiting_rect(monitor: Rect) -> Rect {
    Rect::new(monitor.x, monitor.y, WAITING_SIZE, WAITING_SIZE)
}

/// The overlay of monitor `m`, created hidden and waiting tiny on that
/// monitor (so its DPI already matches when it grows and shows).
pub fn ensure(app: &AppHandle, m: &MonitorInfo) -> Option<WebviewWindow> {
    if let Some(w) = get(app, m.index) {
        return Some(w);
    }
    match winmgr::build(app, &opts(m.index)) {
        Ok(w) => {
            super::place_waiting(&w, m);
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
///
/// The current rect comes from `GetWindowRect` (a direct call): Tauri's
/// `outer_position`/`outer_size` are blocking main-thread round trips, which
/// made placement the slowest part of the hotkey path (C1). A window that is
/// already where it should be is not touched.
pub fn place(w: &WebviewWindow, r: Rect) {
    if !needs_move(current_rect(w), r) {
        return;
    }
    platform::set_window_rect(w, r);
    if needs_move(current_rect(w), r) {
        platform::set_window_rect(w, r);
    }
}

/// Must the window be moved? Unknown position counts as yes.
pub fn needs_move(current: Option<Rect>, target: Rect) -> bool {
    current != Some(target)
}

#[cfg(windows)]
pub fn current_rect(w: &WebviewWindow) -> Option<Rect> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let hwnd = platform::hwnd_of(w);
    if hwnd == 0 {
        return None;
    }
    let mut rc = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut std::ffi::c_void), &mut rc).ok()? };
    Some(Rect::new(rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
}

#[cfg(not(windows))]
pub fn current_rect(w: &WebviewWindow) -> Option<Rect> {
    let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some(Rect::new(p.x, p.y, s.width as i32, s.height as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_overlay_waits_tiny_in_the_corner_of_its_monitor() {
        // On its monitor, so its DPI already matches when it grows and shows.
        let m = Rect::new(1920, -200, 3440, 1440);
        assert_eq!(waiting_rect(m), Rect::new(1920, -200, WAITING_SIZE, WAITING_SIZE));
        assert!(crate::power::recycles_when_hidden("capture-0", m.w) && !crate::power::recycles_when_hidden("capture-0", WAITING_SIZE));
    }

    #[test]
    fn skips_placement_only_when_already_exact() {
        let r = Rect::new(0, 0, 1920, 1080);
        assert!(!needs_move(Some(r), r));
        assert!(needs_move(Some(Rect::new(-32000, -32000, 1920, 1080)), r));
        assert!(needs_move(Some(Rect::new(0, 0, 1280, 720)), r));
        assert!(needs_move(None, r));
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
