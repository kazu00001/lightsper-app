//! Optional window detection (S4, `capture.windowDetect`, off by default).
//!
//! Right after the freeze, the rects of the visible top-level windows are
//! read front to back and sent with `capture:begin`, so the overlay can mark
//! the window under the mouse and take it whole with a click. Nothing here
//! runs while the setting is off.

use crate::platform::Rect;

/// Smallest window worth offering (physical px).
const MIN_SIDE: i32 = 24;
/// At most this many windows per monitor in the payload.
const MAX_PER_VIEW: usize = 64;
/// The desktop itself: a click on it should not take the whole screen.
const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

/// One top-level window as the OS reports it.
#[derive(Debug, Clone, Default)]
pub(super) struct RawWindow {
    /// Visible bounds, physical px of the virtual desktop.
    pub rect: Rect,
    pub visible: bool,
    pub minimized: bool,
    /// On another virtual desktop, or a suspended store app.
    pub cloaked: bool,
    /// Click-through (`WS_EX_TRANSPARENT`): GPU and game overlays that cover
    /// the screen without being seen.
    pub click_through: bool,
    /// Lightsper's own tool windows (overlays, toast, bubble, tray menu).
    pub own_tool: bool,
    pub class: String,
}

/// The windows a click may take, front to back.
pub(super) fn candidates(raw: Vec<RawWindow>) -> Vec<Rect> {
    raw.into_iter()
        .filter(|w| {
            w.visible
                && !w.minimized
                && !w.cloaked
                && !w.click_through
                && !w.own_tool
                && w.rect.w >= MIN_SIDE
                && w.rect.h >= MIN_SIDE
                && !DESKTOP_CLASSES.contains(&w.class.as_str())
        })
        .map(|w| w.rect)
        .collect()
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x && inner.y >= outer.y && inner.right() <= outer.right() && inner.bottom() <= outer.bottom()
}

/// The windows on `monitor`, clipped to it and relative to its top-left
/// corner (image px of that overlay), front to back. A window entirely
/// behind one in front of it can never be the one under the mouse: dropped.
pub(super) fn for_monitor(wins: &[Rect], monitor: Rect) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for w in wins {
        let Some(c) = w.intersect(&monitor) else { continue };
        let r = Rect::new(c.x - monitor.x, c.y - monitor.y, c.w, c.h);
        if out.iter().any(|front| contains(front, &r)) {
            continue;
        }
        out.push(r);
        if out.len() == MAX_PER_VIEW {
            break;
        }
    }
    out
}

/// Visible top-level windows, front to back (physical px).
#[cfg(windows)]
pub(super) fn list() -> Vec<Rect> {
    use std::ffi::c_void;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<RawWindow>);
        let visible = IsWindowVisible(hwnd).as_bool();
        if !visible {
            return BOOL(1); // most windows: skip the rest of the queries
        }
        let mut bounds = RECT::default();
        let dwm = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut bounds as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        );
        if dwm.is_err() && GetWindowRect(hwnd, &mut bounds).is_err() {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        out.push(RawWindow {
            rect: Rect::new(bounds.left, bounds.top, bounds.right - bounds.left, bounds.bottom - bounds.top),
            visible,
            minimized: IsIconic(hwnd).as_bool(),
            cloaked: cloaked != 0,
            click_through: ex & WS_EX_TRANSPARENT.0 != 0,
            own_tool: pid == GetCurrentProcessId() && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0,
            class: String::from_utf16_lossy(&buf[..n]),
        });
        BOOL(1)
    }

    let mut raw: Vec<RawWindow> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut raw as *mut Vec<RawWindow> as isize));
    }
    candidates(raw)
}

#[cfg(not(windows))]
pub(super) fn list() -> Vec<Rect> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(x: i32, y: i32, w: i32, h: i32) -> RawWindow {
        RawWindow { rect: Rect::new(x, y, w, h), visible: true, class: "App".into(), ..Default::default() }
    }

    #[test]
    fn offers_only_windows_a_user_can_see_and_mean() {
        let keep = win(10, 10, 400, 300);
        let wins = vec![
            RawWindow { visible: false, ..win(0, 0, 500, 500) },
            RawWindow { minimized: true, ..win(0, 0, 500, 500) },
            RawWindow { cloaked: true, ..win(0, 0, 500, 500) },
            RawWindow { click_through: true, ..win(0, 0, 1920, 1080) },
            RawWindow { own_tool: true, ..win(0, 0, 300, 80) },
            RawWindow { class: "Progman".into(), ..win(0, 0, 1920, 1080) },
            RawWindow { class: "WorkerW".into(), ..win(0, 0, 1920, 1080) },
            win(5, 5, 20, 400),
            keep.clone(),
            win(0, 1040, 1920, 40),
        ];
        assert_eq!(candidates(wins), vec![keep.rect, Rect::new(0, 1040, 1920, 40)]);
    }

    #[test]
    fn maps_windows_to_each_monitor_front_to_back() {
        let left = Rect::new(0, 0, 1920, 1080);
        let right = Rect::new(1920, 0, 2560, 1440);
        let wins = [
            Rect::new(100, 100, 400, 300),   // left only
            Rect::new(1800, 200, 400, 300),  // across both
            Rect::new(2000, 100, 1000, 800), // right only
        ];
        assert_eq!(for_monitor(&wins, left), vec![Rect::new(100, 100, 400, 300), Rect::new(1800, 200, 120, 300)]);
        assert_eq!(for_monitor(&wins, right), vec![Rect::new(0, 200, 280, 300), Rect::new(80, 100, 1000, 800)]);
    }

    #[test]
    fn drops_windows_hidden_behind_one_in_front() {
        let mon = Rect::new(0, 0, 1920, 1080);
        let wins = [Rect::new(0, 0, 1920, 1040), Rect::new(100, 100, 400, 300), Rect::new(0, 1040, 1920, 40)];
        assert_eq!(for_monitor(&wins, mon), vec![Rect::new(0, 0, 1920, 1040), Rect::new(0, 1040, 1920, 40)]);
    }

    #[test]
    fn caps_the_list_per_monitor() {
        let mon = Rect::new(0, 0, 1920, 1080);
        let wins: Vec<Rect> = (0..100).map(|i| Rect::new(i * 10, 0, 30, 30)).collect();
        assert_eq!(for_monitor(&wins, mon).len(), MAX_PER_VIEW);
    }
}
