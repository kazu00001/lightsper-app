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
/// Tall enough for a two-line toast with its shadow (see the tests).
const H: f64 = 84.0;
/// Gap between the bottom of the work area and the window.
const BOTTOM: f64 = 22.0;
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

/// Toasts asked for before the toast page reported ready: its listener does
/// not exist yet, so an emitted event would be lost.
const MAX_PENDING: usize = 8;

#[derive(Default)]
struct Pending(Vec<(String, Kind)>);

impl Pending {
    fn push(&mut self, text: &str, kind: Kind) {
        if self.0.len() == MAX_PENDING {
            self.0.remove(0);
        }
        self.0.push((text.to_string(), kind));
    }

    /// A toast replaces the previous one, so only one can be seen: the latest
    /// error if any (never hide a failure behind an info), else the latest.
    fn take_to_show(&mut self) -> Option<(String, Kind)> {
        let all = std::mem::take(&mut self.0);
        let pick = all.iter().rposition(|(_, k)| matches!(k, Kind::Error)).or(all.len().checked_sub(1))?;
        all.into_iter().nth(pick)
    }
}

static PENDING: parking_lot::Mutex<Pending> = parking_lot::Mutex::new(Pending(Vec::new()));

/// The toast page is listening: show what was asked for before that.
pub fn on_ready(app: &AppHandle) {
    let next = PENDING.lock().take_to_show();
    if let Some((text, kind)) = next {
        show(app, &text, kind);
    }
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
    // Closed while hidden in "Ultra ahorro": built again, and the toast
    // waits in the queue until its page is ready.
    if app.get_webview_window(LABEL).is_none() {
        prewarm(app);
    }
    {
        // Decided under the queue lock so `on_ready` cannot miss this toast.
        let mut q = PENDING.lock();
        if !winmgr::is_ready(LABEL) {
            q.push(text, kind);
            return;
        }
    }
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let id = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let duration_ms = if matches!(kind, Kind::Error) { 3200 } else { 1600 };
    place(&w);
    let _ = w.emit_to(LABEL, "toast:show", Payload { id, text, kind, duration_ms });
    platform::show_no_activate(&w);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Leave room for the page's exit fade (130 ms, toast.css) before hiding.
        tokio::time::sleep(std::time::Duration::from_millis(duration_ms + 260)).await;
        if GEN.load(Ordering::SeqCst) == id {
            if let Some(w) = app.get_webview_window(LABEL) {
                crate::platform::hide_window(&w);
            }
        }
    });
}

/// Build the toast page if it was let go (Ultra ahorro closes it while
/// hidden) and wait, up to `max`, until it listens. From a worker thread.
pub fn ensure_ready(app: &AppHandle, max: std::time::Duration) -> bool {
    if app.get_webview_window(LABEL).is_none() {
        prewarm(app);
    }
    let t0 = std::time::Instant::now();
    while !winmgr::is_ready(LABEL) {
        if t0.elapsed() >= max {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    true
}

/// Bottom center of the work area of the monitor under the cursor.
fn place(w: &tauri::WebviewWindow) {
    if let Some(m) = platform::monitor_under_cursor() {
        let pw = platform::web_px(W, m.scale);
        let ph = platform::web_px(H, m.scale);
        let x = m.work.x + (m.work.w - pw) / 2;
        let y = m.work.bottom() - ph - (BOTTOM * m.scale) as i32;
        platform::set_window_rect(w, Rect::new(x, y, pw, ph));
    }
}

/// Longer than a countdown step, so the page never fades the pill between two.
const COUNTDOWN_HOLD_MS: u64 = 1600;

/// The id a countdown step keeps: its own while it still owns the window,
/// none (take a new one) once another toast replaced it.
fn countdown_id(prev: Option<u64>, current: u64) -> Option<u64> {
    prev.filter(|&id| id == current)
}

/// One step of a countdown (S9: "Captura con espera"). Every step keeps the
/// id it returns, so the page swaps the text inside the same pill instead of
/// animating a new one. Nothing hides it on a timer: `clear` ends it. Returns
/// `None` while the toast page is not ready (the step is just not shown);
/// call `ensure_ready` first so the page exists.
pub fn countdown(app: &AppHandle, prev: Option<u64>, text: &str) -> Option<u64> {
    if app.get_webview_window(LABEL).is_none() {
        prewarm(app);
    }
    if !winmgr::is_ready(LABEL) {
        return None;
    }
    let w = app.get_webview_window(LABEL)?;
    let id = match countdown_id(prev, GEN.load(Ordering::SeqCst)) {
        Some(id) => id,
        None => {
            place(&w);
            GEN.fetch_add(1, Ordering::SeqCst) + 1
        }
    };
    let _ = w.emit_to(LABEL, "toast:show", Payload { id, text, kind: Kind::Info, duration_ms: COUNTDOWN_HOLD_MS });
    platform::show_no_activate(&w);
    Some(id)
}

/// End a countdown at once, unless another toast took the window since.
pub fn clear(app: &AppHandle, id: u64) {
    if GEN.load(Ordering::SeqCst) != id {
        return;
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        // `durationMs: 0` tells the page to drop the pill right away.
        let _ = w.emit_to(LABEL, "toast:show", Payload { id, text: "", kind: Kind::Info, duration_ms: 0 });
        crate::platform::hide_window(&w);
    }
}

pub fn success(app: &AppHandle, text: &str) {
    show(app, text, Kind::Success);
}

pub fn error(app: &AppHandle, text: &str) {
    show(app, text, Kind::Error);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_toasts_are_kept_until_the_page_is_ready() {
        let mut q = Pending::default();
        q.push("Lightsper está listo en la bandeja", Kind::Info);
        let (text, kind) = q.take_to_show().unwrap();
        assert_eq!(text, "Lightsper está listo en la bandeja");
        assert!(matches!(kind, Kind::Info));
        assert!(q.take_to_show().is_none());
    }

    #[test]
    fn a_pending_error_wins_over_later_infos() {
        let mut q = Pending::default();
        q.push("1 atajo no se activó", Kind::Error);
        q.push("listo", Kind::Info);
        assert_eq!(q.take_to_show().unwrap().0, "1 atajo no se activó");
    }

    /// toast.css: a one-line pill is 44 px; two lines of 14.5 px at 1.3 line
    /// height plus 6 px padding and 1 px borders on each side.
    const ONE_LINE: f64 = 44.0;
    const TWO_LINES: f64 = 2.0 * 14.5 * 1.3 + 2.0 * 6.0 + 2.0;
    /// The pill's `0 4px 10px` shadow reaches 14 px below it.
    const SHADOW: f64 = 14.0;

    #[test]
    fn a_one_line_toast_sits_where_it_always_did() {
        // The pill is centered in the window: its bottom edge stays 42 px
        // above the work area.
        assert_eq!(BOTTOM + (H - ONE_LINE) / 2.0, 42.0);
    }

    #[test]
    fn a_two_line_toast_keeps_its_shadow_inside_the_window() {
        assert!((H - TWO_LINES) / 2.0 >= SHADOW, "window {H} too short for {TWO_LINES}");
    }

    /// S9: a countdown keeps one pill while it owns the window, and starts a
    /// new one when another toast replaced it.
    #[test]
    fn a_countdown_keeps_its_pill_until_another_toast_takes_it() {
        assert_eq!(countdown_id(None, 4), None);
        assert_eq!(countdown_id(Some(4), 4), Some(4));
        assert_eq!(countdown_id(Some(4), 5), None);
    }

    #[test]
    fn the_queue_is_bounded() {
        let mut q = Pending::default();
        for i in 0..20 {
            q.push(&i.to_string(), Kind::Success);
        }
        assert_eq!(q.0.len(), MAX_PENDING);
        assert_eq!(q.take_to_show().unwrap().0, "19");
    }
}
