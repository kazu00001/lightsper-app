//! Window factory and popup behavior shared by every module.
//!
//! Rules that keep windows fast and flicker-free (S0):
//! - every window is created hidden with the theme background color, so it
//!   never flashes white;
//! - frequently used windows are prewarmed at startup and only shown/hidden;
//! - popups (tray menu, clipboard panel) hide on blur, and a click on the
//!   icon/hotkey right after that blur does not reopen them.

use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::platform::{self, Rect};

#[derive(Clone)]
pub struct WinOpts {
    pub label: String,
    /// Page file at the web root, e.g. `tray.html`. May carry a query string.
    pub page: String,
    pub title: String,
    /// Logical size.
    pub size: (f64, f64),
    pub min_size: Option<(f64, f64)>,
    pub transparent: bool,
    pub decorations: bool,
    pub always_on_top: bool,
    pub skip_taskbar: bool,
    pub focusable: bool,
    pub resizable: bool,
    pub shadow: bool,
    /// Keep Tauri's file-drop handler (true) or let the page use HTML5 drag & drop (false).
    pub file_drop: bool,
    /// Hide from Alt+Tab.
    pub tool_window: bool,
    /// Exclude from screenshots/recordings.
    pub exclude_from_capture: bool,
}

impl WinOpts {
    pub fn new(label: &str, page: &str) -> Self {
        Self {
            label: label.into(),
            page: page.into(),
            title: "Lightsper".into(),
            size: (800.0, 600.0),
            min_size: None,
            transparent: false,
            decorations: false,
            always_on_top: false,
            skip_taskbar: false,
            focusable: true,
            resizable: false,
            shadow: true,
            file_drop: false,
            tool_window: false,
            exclude_from_capture: false,
        }
    }

    /// Frameless, transparent, topmost overlay-style window.
    pub fn overlay(label: &str, page: &str) -> Self {
        let mut o = Self::new(label, page);
        o.transparent = true;
        o.always_on_top = true;
        o.skip_taskbar = true;
        o.shadow = false;
        o.tool_window = true;
        o
    }
}

/// Window background before the page paints, and behind it while the window
/// is resized: the same ground the page draws (--bg in src/shared/theme.css).
pub fn theme_bg(app: &AppHandle) -> tauri::window::Color {
    bg_for(&crate::settings::get(app).appearance.mode, platform::apps_use_light_theme())
}

/// Windows built with the ground behind their page (every opaque one).
static OPAQUE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The colour mode changed (the setting, or Windows itself in "Como
/// Windows"): every opaque window gets the new ground, whichever module
/// built it, so none shows the old one at its edge or on its next open.
pub fn repaint_ground(app: &AppHandle) {
    let bg = theme_bg(app);
    let labels: Vec<String> = OPAQUE.lock().iter().flatten().cloned().collect();
    for label in labels {
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.set_background_color(Some(bg));
        }
    }
}

/// Ground of opaque windows before their first paint, so a light colour mode
/// does not flash the dark ground (and the reverse).
fn bg_for(mode: &str, system_light: bool) -> tauri::window::Color {
    let light = mode == "light" || (mode == "system" && system_light);
    if light {
        tauri::window::Color(0xEE, 0xEE, 0xF0, 255)
    } else {
        tauri::window::Color(0x0C, 0x0C, 0x0E, 255)
    }
}

static MAIN_THREAD: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();

/// Called once from setup, which runs on the main thread.
pub fn mark_main_thread() {
    let _ = MAIN_THREAD.set(std::thread::current().id());
}

/// Create a hidden window (or return the existing one).
///
/// Off the main thread the build is queued onto it and awaited. Tauri checks
/// for an existing label and registers the new window in two separate steps,
/// so two threads building the same label at once could leave a duplicate.
/// Building only on the main thread runs those steps one window at a time.
pub fn build(app: &AppHandle, o: &WinOpts) -> tauri::Result<WebviewWindow> {
    if MAIN_THREAD.get().is_some_and(|id| *id != std::thread::current().id()) {
        let (tx, rx) = std::sync::mpsc::channel();
        let (h, opts) = (app.clone(), o.clone());
        app.run_on_main_thread(move || {
            let _ = tx.send(build(&h, &opts));
        })?;
        return rx.recv().map_err(|_| tauri::Error::FailedToReceiveMessage)?;
    }
    if let Some(w) = app.get_webview_window(&o.label) {
        return Ok(w);
    }
    let mut b = WebviewWindowBuilder::new(app, &o.label, WebviewUrl::App(o.page.clone().into()))
        .title(&o.title)
        .inner_size(o.size.0, o.size.1)
        .visible(false)
        .decorations(o.decorations)
        .transparent(o.transparent)
        .always_on_top(o.always_on_top)
        .skip_taskbar(o.skip_taskbar)
        .focusable(o.focusable)
        .resizable(o.resizable)
        .shadow(o.shadow)
        .focused(false);
    if let Some((w, h)) = o.min_size {
        b = b.min_inner_size(w, h);
    }
    if !o.transparent {
        b = b.background_color(theme_bg(app));
        OPAQUE.lock().get_or_insert_with(HashSet::new).insert(o.label.clone());
    }
    if !o.file_drop {
        b = b.disable_drag_drop_handler();
    }
    let w = b.build()?;
    if o.tool_window {
        platform::set_tool_window(&w);
    }
    if o.exclude_from_capture {
        platform::exclude_from_capture(&w, true);
    }
    // Built hidden: a prewarmed window that is never shown would otherwise
    // keep its full renderer memory forever. Showing it cancels the trim.
    platform::trim_when_idle(&w);
    // A dead renderer is reloaded at once, hidden or not. The hook only hands
    // the label over; the reload runs off the UI thread.
    let handle = app.clone();
    let label = o.label.clone();
    platform::on_renderer_exit(&w, move || {
        let handle = handle.clone();
        let label = label.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(w) = handle.get_webview_window(&label) {
                platform::wake_for_reload(&w);
                crate::watchdog::recover(&w);
            }
        });
    });
    Ok(w)
}

// ------------------------------------------------------- show-when-ready ----

/// How long a window waits for its page to report ready before it is shown
/// anyway: a page that failed to load must not leave the click doing nothing.
const READY_FALLBACK: Duration = Duration::from_secs(5);

/// What `show_when_ready` should do with a window.
#[derive(Debug, PartialEq, Eq)]
enum ShowNow {
    /// The page rendered before: show it now.
    Now,
    /// Wait for the page; the id names this wait for its fallback timer.
    Queued(u64),
    /// A wait for this window is already running.
    AlreadyQueued,
}

/// Pages that rendered and windows waiting for theirs, under one lock: a page
/// reporting ready between the check and the wait must not leave its window
/// hidden for good.
#[derive(Default)]
struct ShowState {
    ready: HashSet<String>,
    pending: HashMap<String, u64>,
    next_id: u64,
}

impl ShowState {
    fn request(&mut self, label: &str) -> ShowNow {
        if self.ready.contains(label) {
            return ShowNow::Now;
        }
        if self.pending.contains_key(label) {
            return ShowNow::AlreadyQueued;
        }
        self.next_id += 1;
        self.pending.insert(label.to_string(), self.next_id);
        ShowNow::Queued(self.next_id)
    }

    /// The page reported ready. True when its window was waiting to show.
    fn mark_ready(&mut self, label: &str) -> bool {
        self.ready.insert(label.to_string());
        self.pending.remove(label).is_some()
    }

    /// The fallback timer of wait `id` fired. True when that same wait is
    /// still open (the page never reported ready): the caller shows it.
    fn expire(&mut self, label: &str, id: u64) -> bool {
        if self.pending.get(label) == Some(&id) {
            self.pending.remove(label);
            true
        } else {
            false
        }
    }
}

static SHOW: Mutex<Option<ShowState>> = Mutex::new(None);

fn with_show<T>(f: impl FnOnce(&mut ShowState) -> T) -> T {
    f(SHOW.lock().get_or_insert_with(ShowState::default))
}

/// Show the window as soon as its page reports ready (first open), or now if
/// it already rendered once. A page that never reports ready is shown after
/// `READY_FALLBACK` instead of leaving the window hidden.
pub fn show_when_ready(w: &WebviewWindow) {
    let label = w.label().to_string();
    match with_show(|s| s.request(&label)) {
        ShowNow::Now => {
            let _ = w.unminimize();
            platform::show_and_focus(w);
        }
        ShowNow::Queued(id) => {
            let app = w.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(READY_FALLBACK).await;
                if with_show(|s| s.expire(&label, id)) {
                    log::warn!("window '{label}': page not ready after {} s, showing it anyway", READY_FALLBACK.as_secs());
                    if let Some(w) = app.get_webview_window(&label) {
                        platform::show_and_focus(&w);
                    }
                }
            });
        }
        ShowNow::AlreadyQueued => {}
    }
}

/// Called by every page once React rendered (`app.windowReady`).
pub fn mark_ready(app: &AppHandle, label: &str) {
    // The show lock is released before the toast queue is touched: `toast::show`
    // takes its queue lock first and `is_ready` second.
    let pending = with_show(|s| s.mark_ready(label));
    if label == crate::toast::LABEL {
        crate::toast::on_ready(app);
    }
    if pending {
        if let Some(w) = app.get_webview_window(label) {
            platform::show_and_focus(&w);
        }
    }
}

pub fn is_ready(label: &str) -> bool {
    with_show(|s| s.ready.contains(label))
}

/// Wait until every page in `labels` reported ready, at most `max`. True
/// when all did. On the main thread it returns false at once: the pages load
/// on that thread, so waiting there would only hold them up.
pub fn wait_ready(labels: &[&str], max: std::time::Duration) -> bool {
    if MAIN_THREAD.get().is_some_and(|id| *id == std::thread::current().id()) {
        return labels.iter().all(|l| is_ready(l));
    }
    let t0 = Instant::now();
    loop {
        if labels.iter().all(|l| is_ready(l)) {
            return true;
        }
        if t0.elapsed() >= max {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// A reloaded/recreated page must report ready again.
pub fn forget_ready(label: &str) {
    with_show(|s| s.ready.remove(label));
}

// ---------------------------------------------------------------- popups ----

static BLUR_HIDDEN_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static POPUPS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Mark a window as a popup: it hides when it loses focus.
pub fn register_popup(label: &str) {
    POPUPS.lock().get_or_insert_with(HashSet::new).insert(label.to_string());
}

/// Window-event hook (called from lib.rs for every window).
pub fn on_focus_changed(w: &tauri::Window, focused: bool) {
    let label = w.label().to_string();
    let is_popup = POPUPS.lock().get_or_insert_with(HashSet::new).contains(&label);
    if is_popup && !focused {
        if w.is_visible().unwrap_or(false) {
            // The click that opened the popup (tray icon, taskbar) can hand
            // focus back to the shell right after we took it. A blur that
            // early is not the user clicking elsewhere: take focus back.
            let since = SHOWN_AT.lock().get_or_insert_with(HashMap::new).get(&label).map(|t| t.elapsed());
            if since.is_some_and(|d| d < Duration::from_millis(EARLY_BLUR_MS)) {
                log::debug!("popup {label}: early blur after {} ms, refocusing", since.unwrap_or_default().as_millis());
                if let Some(ww) = w.app_handle().get_webview_window(&label) {
                    platform::show_and_focus(&ww);
                }
                return;
            }
            log::debug!("popup {label}: blur after {:?} → hide", since);
            // Through the platform layer, so the closed page goes to rest.
            match w.app_handle().get_webview_window(&label) {
                Some(ww) => platform::hide_window(&ww),
                None => {
                    let _ = w.hide();
                }
            }
            BLUR_HIDDEN_AT.lock().get_or_insert_with(HashMap::new).insert(label, Instant::now());
        }
    }
}

/// Blurs this soon after a popup opened are treated as the shell taking focus
/// back from the opening click, not as a click outside.
const EARLY_BLUR_MS: u64 = 350;
static SHOWN_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

/// Was this popup hidden by a blur in the last `ms` milliseconds? (The click
/// on the tray icon blurs the menu first; that same click must not reopen it.)
pub fn hidden_by_blur_recently(label: &str, ms: u64) -> bool {
    BLUR_HIDDEN_AT
        .lock()
        .get_or_insert_with(HashMap::new)
        .get(label)
        .map(|t| t.elapsed() < Duration::from_millis(ms))
        .unwrap_or(false)
}

/// Toggle a popup near the cursor. `size` is physical pixels.
/// Returns true when it is now visible.
pub fn toggle_popup_near_cursor(app: &AppHandle, label: &str, size_physical: (i32, i32)) -> bool {
    let Some(w) = app.get_webview_window(label) else { return false };
    if w.is_visible().unwrap_or(false) {
        crate::platform::hide_window(&w);
        return false;
    }
    if hidden_by_blur_recently(label, 300) {
        return false;
    }
    let cursor = platform::cursor_pos();
    if let Some(m) = platform::monitor_at(cursor.0, cursor.1) {
        let (x, y) = platform::place_near_cursor(cursor, m.rect, m.work, size_physical, (8.0 * m.scale) as i32);
        platform::set_window_rect(&w, Rect::new(x, y, size_physical.0, size_physical.1));
    }
    let _ = tauri::Emitter::emit_to(&w, label, "popup:opened", ());
    SHOWN_AT.lock().get_or_insert_with(HashMap::new).insert(label.to_string(), Instant::now());
    platform::show_and_focus(&w);
    true
}

// ------------------------------------------------------- common windows ----

pub fn settings_opts() -> WinOpts {
    let mut o = WinOpts::new("settings", "settings.html");
    o.title = "Lightsper".into();
    o.size = (1080.0, 720.0);
    o.min_size = Some((880.0, 580.0));
    o.resizable = true;
    // Tu espacio › Transcribir un archivo takes files dropped from Explorer.
    o.file_drop = true;
    o
}

pub fn onboarding_opts() -> WinOpts {
    let mut o = WinOpts::new("onboarding", "onboarding.html");
    o.title = "Lightsper".into();
    o.size = (760.0, 560.0);
    o
}

static SETTINGS_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);

/// Settings is destroyed on close: remember where it was.
pub fn remember_position(w: &tauri::Window) {
    if let Ok(p) = w.outer_position() {
        *SETTINGS_POS.lock() = Some((p.x, p.y));
    }
}

/// Where a newly built settings window goes: its last position if still on a
/// monitor, else centered.
pub fn initial_position(saved: Option<(i32, i32)>, on_screen: impl Fn(i32, i32) -> bool) -> Option<(i32, i32)> {
    saved.filter(|(x, y)| on_screen(*x + 40, *y + 40))
}

fn place_settings(w: &WebviewWindow) {
    let saved = *SETTINGS_POS.lock();
    match initial_position(saved, |x, y| platform::monitor_at(x, y).is_some()) {
        Some((x, y)) => {
            let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
        }
        None => {
            let _ = w.center();
        }
    }
}

/// Size and minimum size for a window that must fit `avail` (a work area in
/// logical px), with a 16 px margin each side. A roomy screen keeps the
/// design size; a small one shrinks the window, never under 480 x 360.
fn fit_window(size: (f64, f64), min: (f64, f64), avail: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    const MARGIN: f64 = 32.0;
    const FLOOR: (f64, f64) = (480.0, 360.0);
    let fit = (
        size.0.min(avail.0 - MARGIN).max(FLOOR.0),
        size.1.min(avail.1 - MARGIN).max(FLOOR.1),
    );
    (fit, (min.0.min(fit.0), min.1.min(fit.1)))
}

/// On a screen smaller than the settings window (a small laptop at 125 %),
/// the window fits the work area and is centred on it.
fn fit_settings(w: &WebviewWindow) {
    let o = settings_opts();
    fit_to_screen(w, o.size, o.min_size.unwrap_or(o.size));
}

/// A window built at `size` (logical px) that does not fit the work area of
/// its monitor shrinks to it and is centred on it; otherwise nothing moves.
pub fn fit_to_screen(w: &WebviewWindow, size: (f64, f64), min_size: (f64, f64)) {
    let (Ok(pos), Ok(now)) = (w.outer_position(), w.outer_size()) else { return };
    let Some(m) = platform::monitor_at(pos.x + now.width as i32 / 2, pos.y + now.height as i32 / 2) else { return };
    let avail = (m.work.w as f64 / m.scale, m.work.h as f64 / m.scale);
    let (fit, min) = fit_window(size, min_size, avail);
    if fit == size {
        return;
    }
    let _ = w.set_min_size(Some(tauri::LogicalSize::new(min.0, min.1)));
    let _ = w.set_size(tauri::LogicalSize::new(fit.0, fit.1));
    let (pw, ph) = ((fit.0 * m.scale).round() as i32, (fit.1 * m.scale).round() as i32);
    let x = m.work.x + (m.work.w - pw).max(0) / 2;
    let y = m.work.y + (m.work.h - ph).max(0) / 2;
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

/// Open (or focus) the settings window, optionally on a section id.
pub fn open_settings(app: &AppHandle, section: Option<String>) {
    let mut opts = settings_opts();
    let fresh = app.get_webview_window(&opts.label).is_none();
    if fresh {
        // The page is not listening yet: pass the section in the URL instead.
        if let Some(s) = &section {
            opts.page = format!("settings.html?section={}", url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>());
        }
    }
    match build(app, &opts) {
        Ok(w) => {
            if let Some(s) = section.filter(|_| !fresh) {
                let _ = tauri::Emitter::emit_to(&w, "settings", "settings:navigate", s);
            }
            if fresh {
                place_settings(&w);
                fit_settings(&w);
            }
            show_when_ready(&w);
        }
        Err(e) => log::error!("settings window: {e}"),
    }
}

pub fn open_onboarding(app: &AppHandle) {
    match build(app, &onboarding_opts()) {
        Ok(w) => {
            let _ = w.center();
            show_when_ready(&w);
        }
        Err(e) => log::error!("onboarding window: {e}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn waiting_for_pages_returns_once_they_report_ready_or_at_the_limit() {
        with_show(|s| s.mark_ready("wait-a"));
        let t = std::time::Instant::now();
        assert!(wait_ready(&["wait-a"], std::time::Duration::from_secs(5)));
        assert!(t.elapsed() < std::time::Duration::from_secs(1), "a ready page is not waited for");
        assert!(!wait_ready(&["wait-a", "wait-never"], std::time::Duration::from_millis(60)));
    }

    use super::*;

    #[test]
    fn settings_take_files_dropped_from_explorer() {
        // Tu espacio › Transcribir un archivo.
        assert!(settings_opts().file_drop);
        assert!(!onboarding_opts().file_drop);
    }

    #[test]
    fn settings_keep_their_size_on_a_roomy_screen() {
        assert_eq!(fit_window((1080.0, 720.0), (880.0, 580.0), (1920.0, 1040.0)), ((1080.0, 720.0), (880.0, 580.0)));
    }

    #[test]
    fn settings_fit_a_small_laptop_screen() {
        // 1366x768 at 125 %, taskbar at the bottom: 1093 x 576 logical px free.
        let (size, min) = fit_window((1080.0, 720.0), (880.0, 580.0), (1093.0, 576.0));
        assert_eq!(size, (1061.0, 544.0));
        assert_eq!(min, (880.0, 544.0));
        // Narrower still: both sides give way, never below a usable floor.
        let (size, min) = fit_window((1080.0, 720.0), (880.0, 580.0), (700.0, 400.0));
        assert_eq!(size, (668.0, 368.0));
        assert_eq!(min, (668.0, 368.0));
        let (size, _) = fit_window((1080.0, 720.0), (880.0, 580.0), (200.0, 100.0));
        assert_eq!(size, (480.0, 360.0));
    }

    #[test]
    fn opaque_windows_open_on_the_ground_of_the_colour_mode() {
        // The page grounds: --bg in src/shared/theme.css (dark and light sets).
        let dark = (0x0C, 0x0C, 0x0E);
        let light = (0xEE, 0xEE, 0xF0);
        let rgb = |c: tauri::window::Color| (c.0, c.1, c.2);
        assert_eq!(rgb(bg_for("dark", true)), dark, "dark ignores Windows");
        assert_eq!(rgb(bg_for("light", false)), light);
        assert_eq!(rgb(bg_for("system", true)), light);
        assert_eq!(rgb(bg_for("system", false)), dark);
    }

    #[test]
    fn settings_returns_to_its_last_position_when_still_on_screen() {
        assert_eq!(initial_position(Some((300, 200)), |_, _| true), Some((300, 200)));
        assert_eq!(initial_position(Some((9000, 200)), |x, _| x < 2000), None);
        assert_eq!(initial_position(None, |_, _| true), None);
    }

    #[test]
    fn a_window_waits_for_its_page_then_shows_once() {
        let mut s = ShowState::default();
        let ShowNow::Queued(id) = s.request("settings") else { panic!("first open waits") };
        assert_eq!(s.request("settings"), ShowNow::AlreadyQueued, "a second click does not start a second wait");
        assert!(s.mark_ready("settings"), "the waiting window is shown when the page is ready");
        assert!(!s.expire("settings", id), "its fallback timer then does nothing");
        assert_eq!(s.request("settings"), ShowNow::Now, "later opens show at once");
    }

    #[test]
    fn a_page_that_never_reports_ready_is_shown_by_its_own_fallback() {
        let mut s = ShowState::default();
        let ShowNow::Queued(old) = s.request("trimmer-1") else { panic!() };
        assert!(s.expire("trimmer-1", old));
        assert!(!s.mark_ready("trimmer-1"), "already shown by the fallback");
        // A stale timer from an earlier wait never cuts a newer one short.
        let mut s = ShowState::default();
        let ShowNow::Queued(first) = s.request("x") else { panic!() };
        s.mark_ready("x");
        s.ready.remove("x");
        let ShowNow::Queued(second) = s.request("x") else { panic!() };
        assert!(!s.expire("x", first));
        assert!(s.expire("x", second));
    }

    #[test]
    fn ready_before_the_request_shows_now_and_queues_nothing() {
        let mut s = ShowState::default();
        assert!(!s.mark_ready("recorder"), "nobody was waiting");
        assert_eq!(s.request("recorder"), ShowNow::Now);
        assert!(s.pending.is_empty());
    }
}
