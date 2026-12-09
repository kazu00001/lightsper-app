//! Optional "Resaltar los clics" (`capture.videoClickHighlight`, off by
//! default): every press inside the recorded area shows in the video as a
//! ring that grows and fades.
//!
//! The rings are drawn by their own overlay (`recclicks`: the `recframe` page
//! in `?clicks` mode). It covers the recorded monitor, lets every click
//! through and, unlike the controls bar, is NOT excluded from capture, so the
//! rings are recorded. A low-level mouse hook reports presses only while a
//! recording is on screen. While the option is off there is no window, no
//! hook and no thread.
use serde_json::json;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use super::session::{self, Phase};
use super::ui;
use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};

pub const LABEL: &str = "recclicks";
const PAGE: &str = "recframe.html?clicks=1";
/// Payload `{x, y}` (monitor-relative physical px) or `null` (clear).
pub const EVENT_CLICK: &str = "recording:click";

/// What the option needs right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// The overlay window exists (hidden until a recording shows).
    pub window: bool,
    /// The mouse hook runs.
    pub hook: bool,
}

pub fn plan(enabled: bool, recording_on_screen: bool) -> Plan {
    Plan {
        window: enabled,
        hook: enabled && recording_on_screen,
    }
}

/// Where the ring for a press at `at` (physical virtual-desktop px) goes,
/// relative to the monitor the overlay covers. `None` outside the recorded
/// area and on the controls bar (the bar is not in the video).
pub fn ring_point(at: (i32, i32), area: Rect, monitor: Rect, bar: Option<Rect>) -> Option<(i32, i32)> {
    if !area.contains(at.0, at.1) || bar.is_some_and(|b| b.contains(at.0, at.1)) {
        return None;
    }
    Some((at.0 - monitor.x, at.1 - monitor.y))
}

fn enabled(app: &AppHandle) -> bool {
    crate::settings::get(app).capture.video_click_highlight
}

/// Monitor of the recording on screen, if one is.
fn recording_monitor() -> Option<Rect> {
    ui::frame_info().filter(|i| i.visible).map(|i| i.monitor)
}

/// One `sync` at a time: a quick ON→OFF toggle must not let the ON pass,
/// still building the window, finish after the OFF pass.
static SYNC: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// App start and every change of the option: create or drop the overlay, and
/// start or stop listening when a recording is on screen.
pub fn sync(app: &AppHandle) {
    // Never wait for the lock here: this may be the main thread, and the
    // holder may be waiting on it to build the window. Queue behind it
    // instead; the queued pass reads the option fresh.
    if let Some(_guard) = SYNC.try_lock() {
        sync_locked(app);
    } else {
        let app = app.clone();
        std::thread::spawn(move || {
            let _guard = SYNC.lock();
            sync_locked(&app);
        });
    }
}

fn sync_locked(app: &AppHandle) {
    let monitor = recording_monitor();
    let p = plan(enabled(app), monitor.is_some());
    if !p.window {
        drop_overlay(app);
        return;
    }
    let Some(w) = ensure_window(app) else { return };
    // Turned off while the window was being built: undo, do not cover.
    if !enabled(app) {
        drop_overlay(app);
        return;
    }
    if let (true, Some(m)) = (p.hook, monitor) {
        cover(app, &w, m);
    }
}

fn drop_overlay(app: &AppHandle) {
    hook::stop();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}

/// A recording shows, or its area moved. Nothing happens while off.
pub fn show(app: &AppHandle, monitor: Rect) {
    if !plan(enabled(app), true).hook {
        return;
    }
    if let Some(w) = ensure_window(app) {
        cover(app, &w, monitor);
    }
}

/// The recording ended: stop listening, clear and hide the rings.
pub fn hide(app: &AppHandle) {
    hook::stop();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.emit_to(LABEL, EVENT_CLICK, serde_json::Value::Null);
        platform::hide_window(&w);
    }
}

fn ensure_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some(w);
    }
    let mut o = WinOpts::overlay(LABEL, PAGE);
    o.size = (800.0, 600.0);
    o.focusable = false;
    match winmgr::build(app, &o) {
        Ok(w) => {
            // Click-through for good, set while it is still hidden: on a shown
            // window tao re-applies its flags and hides it (see `ui`).
            let _ = w.set_ignore_cursor_events(true);
            platform::set_no_activate(&w, true);
            Some(w)
        }
        Err(e) => {
            log::error!("recclicks window: {e}");
            None
        }
    }
}

/// Cover `monitor` and listen for presses.
fn cover(app: &AppHandle, w: &WebviewWindow, monitor: Rect) {
    // A hidden page may still hold a ring from the last recording.
    let _ = w.emit_to(LABEL, EVENT_CLICK, serde_json::Value::Null);
    platform::set_window_rect(w, monitor);
    hook::start(app.clone());
    if winmgr::is_ready(LABEL) {
        platform::show_no_activate(w);
        return;
    }
    // Created just now (the option was turned on mid-recording): show it once
    // its page is ready, if the recording is still on screen then.
    let (app, w) = (app.clone(), w.clone());
    std::thread::spawn(move || {
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            if winmgr::is_ready(LABEL) {
                if recording_monitor().is_some() && enabled(&app) {
                    platform::show_no_activate(&w);
                }
                return;
            }
        }
    });
}

/// One press seen by the hook (on its worker thread, never in the hook).
#[cfg_attr(not(windows), allow(dead_code))]
fn on_press(app: &AppHandle, at: (i32, i32)) {
    // A hook left behind by a late toggle never draws while the option is off.
    if !enabled(app) || session::state().phase != Phase::Recording {
        return;
    }
    let Some(i) = ui::frame_info().filter(|i| i.visible && !i.draw_mode) else {
        return;
    };
    if let Some((x, y)) = ring_point(at, i.rect, i.monitor, ui::bar_rect()) {
        let _ = app.emit_to(LABEL, EVENT_CLICK, json!({ "x": x, "y": y }));
    }
}

/// Low-level mouse hook (WH_MOUSE_LL), installed only while a recording is on
/// screen with the option on.
#[cfg(windows)]
mod hook {
    use parking_lot::Mutex;
    use std::cell::RefCell;
    use std::sync::mpsc::{channel, Sender};
    use tauri::AppHandle;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// Id of the hook thread while it runs.
    static THREAD: Mutex<Option<u32>> = Mutex::new(None);
    /// Windows silently drops a low-level hook that once answered too slowly:
    /// it is installed again this often, as the keyboard hook is.
    const REINSTALL_MS: u32 = 30_000;

    thread_local! {
        /// Presses go to a worker: every mouse event on the system waits for
        /// the hook callback, so it only forwards button presses.
        static SINK: RefCell<Option<Sender<(i32, i32)>>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32
            && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
        {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let at = (info.pt.x, info.pt.y);
            SINK.with(|s| {
                if let Some(tx) = s.borrow().as_ref() {
                    let _ = tx.send(at);
                }
            });
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe fn install() -> Option<HHOOK> {
        let module = GetModuleHandleW(None).ok();
        SetWindowsHookExW(WH_MOUSE_LL, Some(proc), module.map(|m| HINSTANCE(m.0)), 0).ok()
    }

    pub fn start(app: AppHandle) {
        let mut running = THREAD.lock();
        if running.is_some() {
            return;
        }
        let (ready_tx, ready_rx) = channel::<Option<u32>>();
        let (tx, rx) = channel::<(i32, i32)>();
        let spawned = std::thread::Builder::new()
            .name("rec-clicks-hook".into())
            .spawn(move || unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                SINK.with(|s| *s.borrow_mut() = Some(tx));
                let Some(mut hook) = install() else {
                    log::error!("click highlight: mouse hook failed");
                    let _ = ready_tx.send(None);
                    return;
                };
                let _ = ready_tx.send(Some(GetCurrentThreadId()));
                let timer = SetTimer(None, 0, REINSTALL_MS, None);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_TIMER && msg.hwnd.0.is_null() {
                        // New hook first, then drop the old one: no gap.
                        if let Some(fresh) = install() {
                            let _ = UnhookWindowsHookEx(hook);
                            hook = fresh;
                        }
                        continue;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if timer != 0 {
                    let _ = KillTimer(None, timer);
                }
                let _ = UnhookWindowsHookEx(hook);
                // Dropping the sender ends the worker.
                SINK.with(|s| s.borrow_mut().take());
            });
        if spawned.is_err() {
            log::error!("click highlight: could not spawn the hook thread");
            return;
        }
        let id = ready_rx.recv().ok().flatten();
        if id.is_some() {
            let worker = std::thread::Builder::new()
                .name("rec-clicks".into())
                .spawn(move || {
                    for at in rx {
                        super::on_press(&app, at);
                    }
                });
            if worker.is_err() {
                log::error!("click highlight: could not spawn its worker");
            }
        }
        *running = id;
    }

    pub fn stop() {
        if let Some(id) = THREAD.lock().take() {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(not(windows))]
mod hook {
    pub fn start(_app: tauri::AppHandle) {}
    pub fn stop() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect { x: -1920, y: 1010, w: 1920, h: 1080 };

    #[test]
    fn while_off_there_is_no_window_and_no_hook() {
        assert_eq!(plan(false, false), Plan { window: false, hook: false });
        assert_eq!(plan(false, true), Plan { window: false, hook: false });
    }

    #[test]
    fn on_keeps_the_overlay_ready_and_hooks_only_while_recording() {
        assert_eq!(plan(true, false), Plan { window: true, hook: false });
        assert_eq!(plan(true, true), Plan { window: true, hook: true });
    }

    #[test]
    fn a_press_inside_the_area_rings_at_its_spot_on_the_monitor() {
        let area = Rect::new(-1820, 1110, 400, 300);
        assert_eq!(ring_point((-1700, 1200), area, MON, None), Some((220, 190)));
        // Corners of the area count; one past the edge does not.
        assert_eq!(ring_point((-1820, 1110), area, MON, None), Some((100, 100)));
        assert_eq!(ring_point((-1420, 1200), area, MON, None), None);
    }

    #[test]
    fn presses_outside_the_area_or_on_the_bar_leave_no_ring() {
        let area = Rect::new(-1820, 1110, 400, 300);
        assert_eq!(ring_point((-1900, 1020), area, MON, None), None);
        let bar = Rect::new(-1700, 1350, 200, 50);
        assert_eq!(ring_point((-1650, 1370), area, MON, Some(bar)), None);
        assert_eq!(ring_point((-1650, 1200), area, MON, Some(bar)), Some((270, 190)));
    }
}
