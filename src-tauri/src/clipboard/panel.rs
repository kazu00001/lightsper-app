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
/// When the last open started (hotkey/tray), for the latency log.
static OPENED_AT: Mutex<Option<Instant>> = Mutex::new(None);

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
    let t0 = Instant::now();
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
                toggle(&app);
            });
            return;
        }
    };
    if !w.is_visible().unwrap_or(false) {
        TARGET.store(win::paste_target(), Ordering::SeqCst);
    }
    let scale = win::cursor_scale();
    let size = (crate::platform::web_px(W, scale), crate::platform::web_px(H, scale));
    if winmgr::toggle_popup_near_cursor(app, LABEL, size) {
        *OPENED_AT.lock() = Some(t0);
        log::info!(
            "latency: clipboard hotkey->shown {}ms",
            t0.elapsed().as_millis()
        );
    }
}

/// The page painted its first frame after `popup:opened`.
pub fn painted() {
    if let Some(t0) = OPENED_AT.lock().take() {
        log::info!(
            "latency: clipboard hotkey->visible {}ms",
            t0.elapsed().as_millis()
        );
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
