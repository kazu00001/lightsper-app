//! Short notices ("Copiado", "Elemento fijado", "Video copiado para pegar").
//!
//! One prewarmed, click-through, never-focused window at the bottom center of
//! the monitor under the cursor. Excluded from captures and recordings.

use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager};

use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};

pub const LABEL: &str = "toast";
const W: f64 = 420.0;
const H: f64 = 72.0;
static GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    Success,
    Info,
    Error,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Payload<'a> {
    id: u64,
    text: &'a str,
    kind: Kind,
    duration_ms: u64,
}

pub fn prewarm(app: &AppHandle) {
    let mut o = WinOpts::overlay(LABEL, "toast.html");
    o.size = (W, H);
    o.focusable = false;
    o.exclude_from_capture = true;
    match winmgr::build(app, &o) {
        Ok(w) => {
            let _ = w.set_ignore_cursor_events(true);
            platform::set_no_activate(&w, true);
        }
        Err(e) => log::error!("toast window: {e}"),
    }
}

/// Show a toast. Safe from any thread.
pub fn show(app: &AppHandle, text: &str, kind: Kind) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let id = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let duration_ms = if matches!(kind, Kind::Error) { 3200 } else { 1600 };
    if let Some(m) = platform::monitor_under_cursor() {
        let pw = platform::web_px(W, m.scale);
        let ph = platform::web_px(H, m.scale);
        let x = m.work.x + (m.work.w - pw) / 2;
        let y = m.work.bottom() - ph - (28.0 * m.scale) as i32;
        platform::set_window_rect(&w, Rect::new(x, y, pw, ph));
    }
    let _ = w.emit_to(LABEL, "toast:show", Payload { id, text, kind, duration_ms });
    platform::show_no_activate(&w);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Leave room for the exit animation (220 ms) before hiding.
        tokio::time::sleep(std::time::Duration::from_millis(duration_ms + 260)).await;
        if GEN.load(Ordering::SeqCst) == id {
            if let Some(w) = app.get_webview_window(LABEL) {
                crate::platform::hide_window(&w);
            }
        }
    });
}

pub fn success(app: &AppHandle, text: &str) {
    show(app, text, Kind::Success);
}

pub fn error(app: &AppHandle, text: &str) {
    show(app, text, Kind::Error);
}
