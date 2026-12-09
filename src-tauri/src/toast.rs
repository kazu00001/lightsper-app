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
