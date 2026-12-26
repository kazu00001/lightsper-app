//! Short notices ("Copiado", "Elemento fijado", "Video copiado para pegar").
//!
//! One prewarmed, click-through, never-focused window at the bottom center of
//! the monitor under the cursor. Excluded from captures and recordings.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};

pub const LABEL: &str = "toast";
const W: f64 = 420.0;
/// Tall enough for a three-line toast with its shadow (see the tests).
const H: f64 = 100.0;
/// Gap between the bottom of the work area and the window.
const BOTTOM: f64 = 14.0;

/// How long a notice stays: enough to be read, errors never too briefly.
fn duration_ms(text: &str, kind: Kind) -> u64 {
    let least = if matches!(kind, Kind::Error) { 3200 } else { 1600 };
    (text.chars().count() as u64 * 60).clamp(least, 6000)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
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

/// Who owns the window. An error on screen is not cut short: a later notice
/// waits for it in one place (the latest error if any, else the latest notice).
/// Success and info otherwise replace each other at once.
#[derive(Default)]
struct Screen {
    /// The toast or countdown that owns the window.
    id: u64,
    /// The text of the error it shows.
    error: Option<String>,
    waiting: Option<(String, Kind)>,
}

/// What the end of a toast or countdown leads to.
#[derive(Debug, PartialEq, Eq)]
enum Finished {
    /// Something else owns the window by now.
    Stale,
    Hide,
    Next(String, Kind),
}

impl Screen {
    /// The id to show this notice with, or `None` when it has to wait.
    fn request(&mut self, text: &str, kind: Kind) -> Option<u64> {
        if self.error.is_some() {
            self.hold(text.to_string(), kind);
            return None;
        }
        self.id += 1;
        self.error = (kind == Kind::Error).then(|| text.to_string());
        Some(self.id)
    }

    fn hold(&mut self, text: String, kind: Kind) {
        if kind == Kind::Error || !matches!(self.waiting, Some((_, Kind::Error))) {
            self.waiting = Some((text, kind));
        }
    }

    /// The id of a countdown step (see `countdown_id`). A countdown never
    /// waits; an error it covers is shown again once it ends.
    fn count(&mut self, prev: Option<u64>) -> u64 {
        if let Some(id) = countdown_id(prev, self.id) {
            return id;
        }
        if let Some(text) = self.error.take() {
            self.hold(text, Kind::Error);
        }
        self.id += 1;
        self.id
    }

    fn finish(&mut self, id: u64) -> Finished {
        if id != self.id {
            return Finished::Stale;
        }
        self.error = None;
        match self.waiting.take() {
            Some((text, kind)) => Finished::Next(text, kind),
            None => Finished::Hide,
        }
    }
}

/// Never held across a window call: those can wait for the main thread, which
/// shows toasts too.
static SCREEN: parking_lot::Mutex<Screen> = parking_lot::Mutex::new(Screen { id: 0, error: None, waiting: None });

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
    // Gone only if it was destroyed: built again, and the toast waits in the
    // queue until its page is ready.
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
    let Some(id) = SCREEN.lock().request(text, kind) else { return };
    let duration_ms = duration_ms(text, kind);
    place(&w);
    let _ = w.emit_to(LABEL, "toast:show", Payload { id, text, kind, duration_ms });
    platform::show_no_activate(&w);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Leave room for the page's exit fade (130 ms, toast.css) before hiding.
        tokio::time::sleep(std::time::Duration::from_millis(duration_ms + 260)).await;
        finish(&app, id);
    });
}

/// The toast or countdown `id` is over: show what waited for it, else hide.
fn finish(app: &AppHandle, id: u64) {
    let next = SCREEN.lock().finish(id);
    match next {
        Finished::Stale => {}
        Finished::Next(text, kind) => show(app, &text, kind),
        Finished::Hide => {
            if let Some(w) = app.get_webview_window(LABEL) {
                platform::hide_window(&w);
            }
        }
    }
}

/// Build the toast page if it is gone and wait, up to `max`, until it listens
/// (it may be loading or reloading). From a worker thread.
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
    let id = SCREEN.lock().count(prev);
    if prev != Some(id) {
        place(&w);
    }
    let _ = w.emit_to(LABEL, "toast:show", Payload { id, text, kind: Kind::Info, duration_ms: COUNTDOWN_HOLD_MS });
    platform::show_no_activate(&w);
    Some(id)
}

/// End a countdown at once, unless another toast took the window since.
pub fn clear(app: &AppHandle, id: u64) {
    if SCREEN.lock().id != id {
        return;
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        // `durationMs: 0` tells the page to drop the pill right away.
        let _ = w.emit_to(LABEL, "toast:show", Payload { id, text: "", kind: Kind::Info, duration_ms: 0 });
    }
    finish(app, id);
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
    fn a_toast_stays_long_enough_to_be_read() {
        assert_eq!(duration_ms("Copiado", Kind::Success), 1600);
        assert_eq!(duration_ms("Copiado", Kind::Error), 3200);
        assert_eq!(duration_ms(&"a".repeat(50), Kind::Info), 3000);
        // Characters, not bytes.
        assert_eq!(duration_ms(&"á".repeat(60), Kind::Success), 3600);
        assert_eq!(duration_ms(&"a".repeat(300), Kind::Info), 6000);
        assert_eq!(duration_ms(&"a".repeat(300), Kind::Error), 6000);
    }

    fn next(text: &str, kind: Kind) -> Finished {
        Finished::Next(text.to_string(), kind)
    }

    #[test]
    fn notices_replace_each_other_at_once_when_no_error_is_on_screen() {
        let mut s = Screen::default();
        let a = s.request("Copiado", Kind::Success).unwrap();
        let b = s.request("Elemento fijado", Kind::Info).unwrap();
        assert_eq!(s.finish(a), Finished::Stale);
        assert_eq!(s.finish(b), Finished::Hide);
    }

    #[test]
    fn an_info_waits_for_the_error_on_screen() {
        let mut s = Screen::default();
        let e = s.request("No se pudo guardar.", Kind::Error).unwrap();
        assert_eq!(s.request("Listo", Kind::Info), None);
        assert_eq!(s.finish(e), next("Listo", Kind::Info));
        // The error is over: the next notice goes straight up.
        assert!(s.request("Copiado", Kind::Success).is_some());
    }

    #[test]
    fn an_error_waits_for_the_error_on_screen_and_beats_a_waiting_info() {
        let mut s = Screen::default();
        let e = s.request("uno", Kind::Error).unwrap();
        assert_eq!(s.request("info", Kind::Info), None);
        assert_eq!(s.request("dos", Kind::Error), None);
        assert_eq!(s.request("otra info", Kind::Info), None);
        assert_eq!(s.finish(e), next("dos", Kind::Error));
    }

    #[test]
    fn only_the_latest_of_the_waiting_notices_is_kept() {
        let mut s = Screen::default();
        let e = s.request("uno", Kind::Error).unwrap();
        s.request("primero", Kind::Info);
        s.request("segundo", Kind::Success);
        assert_eq!(s.finish(e), next("segundo", Kind::Success));
    }

    #[test]
    fn an_error_after_an_info_replaces_it_at_once() {
        let mut s = Screen::default();
        let i = s.request("Listo", Kind::Info).unwrap();
        let e = s.request("No se pudo guardar.", Kind::Error).unwrap();
        assert_eq!(s.finish(i), Finished::Stale);
        assert_eq!(s.finish(e), Finished::Hide);
    }

    #[test]
    fn a_countdown_takes_over_an_error_and_shows_it_again_after() {
        let mut s = Screen::default();
        let e = s.request("No se pudo guardar.", Kind::Error).unwrap();
        let c = s.count(None);
        assert_ne!(c, e);
        assert_eq!(s.count(Some(c)), c, "one pill for the whole countdown");
        assert_eq!(s.finish(e), Finished::Stale);
        assert_eq!(s.finish(c), next("No se pudo guardar.", Kind::Error));
    }

    #[test]
    fn an_error_during_a_countdown_is_not_lost_to_the_next_step() {
        let mut s = Screen::default();
        let c = s.count(None);
        s.request("No se pudo guardar.", Kind::Error).unwrap();
        let c2 = s.count(Some(c));
        assert_ne!(c2, c);
        assert_eq!(s.finish(c2), next("No se pudo guardar.", Kind::Error));
    }

    #[test]
    fn a_countdown_never_waits_and_nothing_stays_waiting_for_it() {
        let mut s = Screen::default();
        let c = s.count(None);
        // Success feedback is not held back by a countdown.
        let ok = s.request("Copiado", Kind::Success).unwrap();
        assert_eq!(s.finish(c), Finished::Stale);
        assert_eq!(s.finish(ok), Finished::Hide);
    }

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

    /// toast.css: a one-line pill is 44 px; three lines of 14.5 px at 1.3 line
    /// height plus 6 px padding and 1 px borders on each side.
    const ONE_LINE: f64 = 44.0;
    const THREE_LINES: f64 = 3.0 * 14.5 * 1.3 + 2.0 * 6.0 + 2.0;
    /// The pill's `0 4px 10px` shadow reaches 14 px below it.
    const SHADOW: f64 = 14.0;

    #[test]
    fn a_one_line_toast_sits_where_it_always_did() {
        // The pill is centered in the window: its bottom edge stays 42 px
        // above the work area.
        assert_eq!(BOTTOM + (H - ONE_LINE) / 2.0, 42.0);
    }

    #[test]
    fn a_three_line_toast_keeps_its_shadow_inside_the_window() {
        assert!((H - THREE_LINES) / 2.0 >= SHADOW, "window {H} too short for {THREE_LINES}");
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
