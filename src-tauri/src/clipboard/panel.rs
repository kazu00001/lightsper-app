//! The popup panel window: prewarmed hidden, shown near the cursor, hidden on
//! blur (core winmgr). Remembers the app to paste into.

use parking_lot::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;
use tauri::{AppHandle, Manager};

use super::win;
use crate::winmgr::{self, WinOpts};

pub const LABEL: &str = "clipboard";
const W: f64 = 400.0;
const H: f64 = 560.0;

/// Window that was in front when the panel opened (paste target).
static TARGET: AtomicIsize = AtomicIsize::new(0);
/// When the open in progress started (hotkey/tray), for the latency log.
static OPENED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Start timing an open at `t0`. Set before the window shows: its page may
/// report the painted frame before the show call returns.
fn begin_open(slot: &mut Option<Instant>, t0: Instant) {
    *slot = Some(t0);
}

/// The page painted: the time since the open began, once per open.
fn painted_since(slot: &mut Option<Instant>, now: Instant) -> Option<std::time::Duration> {
    slot.take().map(|t0| now.saturating_duration_since(t0))
}

fn opts() -> WinOpts {
    let mut o = WinOpts::new(LABEL, "clipboard.html");
    o.title = "Portapapeles".into();
    o.size = (W, H);
    o.always_on_top = true;
    o.skip_taskbar = true;
    o.tool_window = true;
    o.shadow = true;
    o
}

pub fn prewarm(app: &AppHandle) {
    winmgr::register_popup(LABEL);
    if let Err(e) = winmgr::build(app, &opts()) {
        log::error!("clipboard panel window: {e}");
    }
}

pub fn is_visible(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false)
}

pub fn toggle(app: &AppHandle) {
    toggle_from(app, Instant::now());
}

/// Toggle for an open that began at `t0` (a rebuilt panel keeps the hotkey's
/// time, so the latency log counts the build).
fn toggle_from(app: &AppHandle, t0: Instant) {
    let w = match app.get_webview_window(LABEL) {
        Some(w) => w,
        None => {
            // Built on demand (the prewarmed page was lost): showing it now
            // would show an empty panel and its page would miss
            // `popup:opened`. Open it once the page reports ready.
            winmgr::register_popup(LABEL);
            if let Err(e) = winmgr::build(app, &opts()) {
                log::error!("clipboard panel window: {e}");
                crate::toast::error(app, "No se pudo abrir el portapapeles. Probá de nuevo.");
                return;
            }
            let app = app.clone();
            std::thread::spawn(move || {
                let until = Instant::now() + std::time::Duration::from_secs(3);
                while !winmgr::is_ready(LABEL) && Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                toggle_from(&app, t0);
            });
            return;
        }
    };
    if !w.is_visible().unwrap_or(false) {
        TARGET.store(win::paste_target(), Ordering::SeqCst);
    }
    let scale = win::cursor_scale();
    let size = (crate::platform::web_px(W, scale), crate::platform::web_px(H, scale));
    let opening = !w.is_visible().unwrap_or(false);
    if opening {
        begin_open(&mut OPENED_AT.lock(), t0);
    }
    if winmgr::toggle_popup_near_cursor(app, LABEL, size) {
        log::info!(
            "latency: clipboard hotkey->shown {}ms",
            t0.elapsed().as_millis()
        );
    } else if opening {
        OPENED_AT.lock().take();
    }
}

/// The page painted its first frame after `popup:opened`.
pub fn painted() {
    if let Some(d) = painted_since(&mut OPENED_AT.lock(), Instant::now()) {
        log::info!("latency: clipboard hotkey->visible {}ms", d.as_millis());
    }
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        crate::platform::hide_window(&w);
    }
}

/// The app that was in front before the panel opened (0 = unknown).
pub fn target() -> isize {
    TARGET.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_paint_counts_from_the_open_that_began_before_the_show() {
        let mut slot = None;
        let t0 = Instant::now();
        begin_open(&mut slot, t0);
        assert_eq!(painted_since(&mut slot, t0 + Duration::from_millis(40)), Some(Duration::from_millis(40)));
    }

    #[test]
    fn a_paint_is_counted_once_and_a_stray_one_logs_nothing() {
        let mut slot = None;
        let t0 = Instant::now();
        assert_eq!(painted_since(&mut slot, t0), None);
        begin_open(&mut slot, t0);
        assert!(painted_since(&mut slot, t0).is_some());
        assert_eq!(painted_since(&mut slot, t0 + Duration::from_secs(5)), None, "a later paint is not this open");
    }
}
