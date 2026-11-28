//! Smart paste: remember where the user was typing, go back there and paste
//! exactly once.
//!
//! - The window comes from `GetForegroundWindow` at hotkey time (instant).
//! - The focused control is captured through UI Automation on a dedicated
//!   MTA worker thread *after* the folder is visible, with short timeouts, so
//!   a slow or hung app never delays the hotkey. Chromium/Firefox processes
//!   are skipped: querying UIA switches their accessibility tree on (slower
//!   pages), and they restore the focused field themselves when their window
//!   is reactivated.
//! - If the remembered control no longer exists, the paste goes to whatever
//!   has the focus in the same window.

use std::time::Duration;

use crate::platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Pasted into the target.
    Pasted,
    /// Text left on the clipboard (no target, or it was not reachable).
    Copied,
    /// Nothing done (copy and paste are both off).
    None,
}

#[derive(Debug, Clone)]
pub struct Target {
    pub hwnd: isize,
    /// Session generation used as the key of the UIA element.
    pub key: u64,
}

impl Target {
    /// Where the text goes. Usually the active window, but Windows can leave
    /// "active" on the desktop, the taskbar or an app on another monitor when
    /// you only looked at (did not click) the app you meant, e.g. a
    /// full-screen app.
    pub fn foreground(key: u64) -> Option<Self> {
        let fg = platform::foreground_window();
        let hwnd = pick_window(
            platform::window_info(fg),
            platform::window_info(platform::window_under_cursor()),
            || platform::topmost_app_window(),
        )
        .unwrap_or(fg);
        (hwnd != 0).then_some(Self { hwnd, key })
    }
}

/// - The active window wins when it is a real app, unless it is on another
///   monitor and the pointer is over a full-screen app (the one in view).
/// - Otherwise (desktop, taskbar, our own windows): the app under the
///   pointer, then the app on top of the z-order.
fn pick_window(fg: Option<platform::WindowInfo>, cursor: Option<platform::WindowInfo>, topmost: impl FnOnce() -> isize) -> Option<isize> {
    let cursor_app = cursor.filter(|c| c.app);
    if let Some(f) = fg.filter(|f| f.app) {
        return Some(match cursor_app {
            Some(c) if c.fullscreen && c.monitor != f.monitor => c.hwnd,
            _ => f.hwnd,
        });
    }
    if let Some(c) = cursor_app {
        return Some(c.hwnd);
    }
    Some(topmost()).filter(|&h| h != 0)
}

const BROWSERS: [&str; 9] = [
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
    "zen.exe",
    "thorium.exe",
];

/// Remember the focused control of the target (async, best effort).
pub fn remember_focus(t: &Target) {
    let skip = platform::window_process_name(t.hwnd)
        .map(|n| BROWSERS.contains(&n.to_lowercase().as_str()))
        .unwrap_or(true);
    if !skip {
        uia::request(uia::Req::Capture(t.key));
    }
}

/// Start the UIA worker (CoCreateInstance) at startup, off the hotkey path.
pub fn warm() {
    uia::request(uia::Req::Drop(0));
}

pub fn forget(t: &Target) {
    uia::request(uia::Req::Drop(t.key));
}

fn focus_target(t: &Target) -> bool {
    if !platform::window_exists(t.hwnd) {
        return false;
    }
    let was_foreground = platform::foreground_window() == t.hwnd;
    if !platform::focus_window(t.hwnd) {
        return false;
    }
    // Back to the exact control (no-op when it is gone: the window keeps
    // its own focused control).
    let _ = uia::focus(t.key, Duration::from_millis(300));
    if !was_foreground {
        // Let the target process its activation before the keystrokes.
        std::thread::sleep(Duration::from_millis(60));
    }
    true
}

/// Put the old clipboard back only if nothing was copied since our write.
fn should_restore(seq_after_write: u32, seq_now: u32) -> bool {
    seq_after_write == seq_now
}

/// Copy and/or paste `text` according to the settings. Blocking (sleeps):
/// call from a worker thread.
pub fn deliver(text: &str, target: Option<&Target>, auto_copy: bool, auto_paste: bool) -> Outcome {
    if text.trim().is_empty() {
        return Outcome::None;
    }
    if auto_paste {
        if let Some(t) = target {
            let snapshot = if auto_copy { None } else { platform::clipboard_snapshot() };
            if platform::clipboard_set_text(text, !auto_copy).is_err() {
                return Outcome::None;
            }
            // Taken right after our write, so a copy made while focusing or
            // pasting also counts as "someone copied meanwhile".
            let ours = platform::clipboard_sequence();
            if focus_target(t) {
                platform::send_paste();
                if let Some(snap) = snapshot {
                    // The target reads the clipboard asynchronously after Ctrl+V,
                    // so the old clipboard comes back a moment later, off this
                    // path: the folder can close as soon as the paste is sent.
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(450));
                        if should_restore(ours, platform::clipboard_sequence()) {
                            let _ = platform::clipboard_restore(&snap);
                        }
                    });
                }
                return Outcome::Pasted;
            }
            // Not reachable: keep the text copied (as a normal clipboard item).
            let _ = platform::clipboard_set_text(text, false);
            return Outcome::Copied;
        }
    }
    if auto_copy || auto_paste {
        if platform::clipboard_set_text(text, false).is_ok() {
            return Outcome::Copied;
        }
    }
    Outcome::None
}

#[cfg(windows)]
mod uia {
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::time::Duration;

    use once_cell::sync::Lazy;
    use parking_lot::Mutex;
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationElement};

    pub enum Req {
        Capture(u64),
        Focus(u64, mpsc::Sender<bool>),
        Drop(u64),
    }

    static TX: Lazy<Mutex<mpsc::Sender<Req>>> = Lazy::new(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("ct-uia".into()).spawn(move || worker(rx)).expect("uia thread");
        Mutex::new(tx)
    });

    pub fn request(r: Req) {
        let _ = TX.lock().send(r);
    }

    pub fn focus(key: u64, timeout: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        request(Req::Focus(key, tx));
        rx.recv_timeout(timeout).unwrap_or(false)
    }

    fn worker(rx: mpsc::Receiver<Req>) {
        // MTA for the life of the thread: elements stay valid between calls.
        let auto: Option<IUIAutomation> = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        };
        if let Some(a) = &auto {
            if let Ok(a2) = a.cast::<IUIAutomation2>() {
                unsafe {
                    let _ = a2.SetConnectionTimeout(400);
                    let _ = a2.SetTransactionTimeout(400);
                }
            }
        }
        let mut elements: HashMap<u64, IUIAutomationElement> = HashMap::new();
        while let Ok(req) = rx.recv() {
            match req {
                Req::Capture(key) => {
                    if let Some(a) = &auto {
                        if let Ok(el) = unsafe { a.GetFocusedElement() } {
                            elements.retain(|k, _| *k + 4 > key); // keep only recent sessions
                            elements.insert(key, el);
                        }
                    }
                }
                Req::Focus(key, reply) => {
                    let ok = elements.get(&key).map(|el| unsafe { el.SetFocus().is_ok() }).unwrap_or(false);
                    let _ = reply.send(ok);
                }
                Req::Drop(key) => {
                    elements.remove(&key);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod uia {
    use std::sync::mpsc;
    use std::time::Duration;

    pub enum Req {
        Capture(u64),
        #[allow(dead_code)]
        Focus(u64, mpsc::Sender<bool>),
        Drop(u64),
    }

    pub fn request(_r: Req) {}

    pub fn focus(_key: u64, _timeout: Duration) -> bool {
        false
    }
}

#[cfg(test)]
mod restore_tests {
    use super::*;

    fn win(hwnd: isize, app: bool, fullscreen: bool, monitor: isize) -> Option<platform::WindowInfo> {
        Some(platform::WindowInfo { hwnd, app, fullscreen, monitor })
    }

    #[test]
    fn the_active_app_wins_on_its_own_monitor() {
        assert_eq!(pick_window(win(1, true, false, 10), win(2, true, true, 10), || 9), Some(1));
        assert_eq!(pick_window(win(1, true, false, 10), win(2, true, false, 20), || 9), Some(1));
    }

    #[test]
    fn a_full_screen_app_under_the_pointer_on_another_monitor_wins() {
        assert_eq!(pick_window(win(1, true, false, 10), win(2, true, true, 20), || 9), Some(2));
    }

    #[test]
    fn desktop_or_taskbar_active_falls_back_to_what_is_in_view() {
        assert_eq!(pick_window(win(1, false, true, 10), win(2, true, false, 10), || 9), Some(2));
        assert_eq!(pick_window(win(1, false, true, 10), win(3, false, false, 10), || 9), Some(9));
        assert_eq!(pick_window(None, None, || 0), None);
    }

    #[test]
    fn restores_only_if_nobody_copied_meanwhile() {
        assert!(should_restore(41, 41));
        assert!(!should_restore(41, 42));
    }
}
