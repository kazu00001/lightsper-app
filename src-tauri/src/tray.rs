//! Tray icon + custom (non-native) tray menu window.
//!
//! The menu window is prewarmed so the first click is instant (S3/S0); a
//! second click on the icon closes it; clicking anywhere else closes it.

use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};
use crate::hotkeys;
use crate::platform::{self, Rect};
use crate::settings::{self, CaptureSettings};
use crate::status::Status;
use crate::toast;
use crate::winmgr::{self, WinOpts};

pub const LABEL: &str = "tray";
const MENU_W: f64 = 340.0;
static TRAY: OnceCell<TrayIcon> = OnceCell::new();
static MENU_HEIGHT: Mutex<f64> = Mutex::new(470.0);
static BASE_ICON: OnceCell<(u32, u32, Vec<u8>)> = OnceCell::new();

const ICON_PNG: &[u8] = include_bytes!("../icons/tray.png");

fn base_icon() -> &'static (u32, u32, Vec<u8>) {
    BASE_ICON.get_or_init(|| match image::load_from_memory(ICON_PNG) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            (rgba.width(), rgba.height(), rgba.into_raw())
        }
        Err(_) => (1, 1, vec![0, 0, 0, 0]),
    })
}

/// How the tray mark shows the app's state. Never a dot: the L itself
/// lights up in the task's colour, or greys out while paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Light([u8; 3]),
    Dim,
}

/// Grey of a paused mark.
const DIM: [u8; 3] = [128, 128, 134];

/// Recolours the bright mark in an RGBA buffer; the dark tile, the
/// transparent corners and every alpha stay as they are.
fn paint(base: &[u8], look: Option<Look>) -> Vec<u8> {
    let mut px = base.to_vec();
    let Some(look) = look else { return px };
    let target = match look {
        Look::Light(c) => c,
        Look::Dim => DIM,
    };
    for p in px.chunks_exact_mut(4) {
        let bright = p[0].max(p[1]).max(p[2]) as f32;
        // 0 on the tile, 1 on the core of the L; the edge blends between.
        let w = ((bright - 60.0) / 120.0).clamp(0.0, 1.0);
        if w == 0.0 {
            continue;
        }
        for (ch, t) in p[..3].iter_mut().zip(target) {
            *ch = (*ch as f32 + (t as f32 - *ch as f32) * w).round() as u8;
        }
    }
    px
}

fn tray_icon(look: Option<Look>) -> Image<'static> {
    let (w, h, base) = base_icon();
    Image::new_owned(paint(base, look), *w, *h)
}

static LAST_CLICK: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// The system double-click time (ms), the default when it cannot be read.
fn double_click_time() -> std::time::Duration {
    #[cfg(windows)]
    let ms = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
    #[cfg(not(windows))]
    let ms = 500;
    std::time::Duration::from_millis(ms.clamp(100, 5000) as u64)
}

/// Whether a click-up is the second half of a double-click: it comes within
/// `window` of the previous accepted one. The second click would close the
/// menu the first one just opened.
fn is_second_click(prev: Option<std::time::Instant>, now: std::time::Instant, window: std::time::Duration) -> bool {
    prev.is_some_and(|t| now.saturating_duration_since(t) < window)
}

/// Record a tray click; false when it must be ignored as a double-click's second click.
fn accept_click() -> bool {
    let now = std::time::Instant::now();
    let mut last = LAST_CLICK.lock();
    if is_second_click(*last, now, double_click_time()) {
        return false;
    }
    *last = Some(now);
    true
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let tray = TrayIconBuilder::with_id("main")
        .icon(tray_icon(None))
        .tooltip("Lightsper")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } = event {
                if matches!(button, MouseButton::Left | MouseButton::Right) && accept_click() {
                    toggle_menu(tray.app_handle());
                }
            }
        })
        .build(app)?;
    let _ = TRAY.set(tray);
    Ok(())
}

pub fn prewarm(app: &AppHandle) {
    let mut o = WinOpts::overlay(LABEL, "tray.html");
    o.size = (MENU_W, *MENU_HEIGHT.lock());
    o.exclude_from_capture = true;
    o.shadow = false;
    if let Err(e) = winmgr::build(app, &o) {
        log::error!("tray window: {e}");
    }
    winmgr::register_popup(LABEL);
}

pub fn toggle_menu(app: &AppHandle) {
    let scale = platform::monitor_under_cursor().map(|m| m.scale).unwrap_or(1.0);
    let size = (platform::web_px(MENU_W, scale), platform::web_px(*MENU_HEIGHT.lock(), scale));
    winmgr::toggle_popup_near_cursor(app, LABEL, size);
}

pub fn hide_menu(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        crate::platform::hide_window(&w);
    }
}

/// The menu page reports its content height (CSS px) so the window fits.
/// `dpr` is the page's devicePixelRatio, logged to check the text-size zoom.
pub fn set_menu_height(app: &AppHandle, height: f64, dpr: Option<f64>) {
    let height = height.clamp(120.0, 900.0);
    *MENU_HEIGHT.lock() = height;
    if let Some(w) = app.get_webview_window(LABEL) {
        let scale = w.scale_factor().unwrap_or(1.0);
        let new_h = platform::web_px(height, scale);
        let new_w = platform::web_px(MENU_W, scale);
        if w.is_visible().unwrap_or(false) {
            // Keep the edge nearest the taskbar fixed while resizing, and the
            // whole menu inside the work area (never under the taskbar).
            if let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) {
                let cursor = platform::cursor_pos();
                let below_cursor = pos.y > cursor.1;
                let mut y = if below_cursor { pos.y } else { pos.y + size.height as i32 - new_h };
                if let Some(m) = platform::monitor_at(pos.x + new_w / 2, pos.y + size.height as i32 / 2) {
                    y = y.min(m.work.y + m.work.h - new_h).max(m.work.y);
                }
                log::debug!(
                    "tray: height {height} css → {new_w}x{new_h} at y {y} (scale {scale}, text {}, page dpr {dpr:?})",
                    platform::text_scale()
                );
                platform::set_window_rect(&w, Rect::new(pos.x, y, new_w, new_h));
            }
        } else {
            let _ = w.set_size(tauri::PhysicalSize::new(new_w as u32, new_h as u32));
        }
    }
}

/// Status changed → update the mark and tooltip.
pub fn on_status(_app: &AppHandle, s: &Status) {
    let Some(tray) = TRAY.get() else { return };
    let (look, tip) = status_look(s.label, hotkeys::is_paused());
    let _ = tray.set_icon(Some(tray_icon(look)));
    let _ = tray.set_tooltip(Some(tip));
}

/// Mark look and tooltip for a status label. While idle, the tooltip also
/// tells the hotkeys are paused (S11).
fn status_look(label: &str, hotkeys_paused: bool) -> (Option<Look>, &'static str) {
    const REC: [u8; 3] = [255, 77, 61];
    match label {
        "recording" => (Some(Look::Light(REC)), "Lightsper — Grabando"),
        "paused" => (Some(Look::Dim), "Lightsper — En pausa"),
        "transcribing" => (Some(Look::Light([127, 198, 230])), "Lightsper — Transcribiendo"),
        "video" => (Some(Look::Light(REC)), "Lightsper — Video en curso"),
        _ if hotkeys_paused => (None, "Lightsper — Atajos en pausa"),
        _ => (None, "Lightsper — Listo"),
    }
}

// ------------------------------------------- optional: delayed capture (S9) --

/// A countdown is running: another request is ignored until it ends.
static COUNTING: AtomicBool = AtomicBool::new(false);

/// The countdown steps (seconds left) for the delayed capture, `None` while
/// it is off.
fn delay_steps(c: &CaptureSettings) -> Option<Vec<u32>> {
    c.delayed_capture.then(|| (1..=c.delay_secs.clamp(1, 10)).rev().collect())
}

fn countdown_text(left: u32) -> String {
    format!("Captura en {left}…")
}

/// "Captura con espera": a toast counts the seconds down, then the capture
/// opens as from its hotkey. Ok(false) when a countdown is already running.
pub fn start_delayed_capture(app: &AppHandle) -> AppResult<bool> {
    let Some(steps) = delay_steps(&settings::get(app).capture) else {
        return Err(AppError::new("feature_off", "Activá «Captura con espera» en Configuración › Funciones opcionales."));
    };
    hide_menu(app);
    if COUNTING.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Ultra ahorro lets the toast page go while hidden: build it before
        // the first step, or the countdown would not show at all.
        toast::ensure_ready(&app, Duration::from_millis(1500));
        let mut toast_id = None;
        let mut turned_off = false;
        for left in steps {
            // Turned off during the wait: stop without capturing.
            if !settings::get(&app).capture.delayed_capture {
                turned_off = true;
                break;
            }
            toast_id = toast::countdown(&app, toast_id, &countdown_text(left));
            std::thread::sleep(Duration::from_secs(1));
        }
        if let Some(id) = toast_id {
            toast::clear(&app, id);
        }
        COUNTING.store(false, Ordering::SeqCst);
        if !turned_off {
            crate::capture::start(&app, crate::capture::CaptureMode::Image);
        }
    });
    Ok(true)
}

// --------------------------------------------- optional: pause hotkeys (S11) --

pub const EVENT_HOTKEYS_PAUSED: &str = "hotkeys:paused";
/// Bumped on every pause, so only the latest pause's watcher acts.
static PAUSE_GEN: AtomicU64 = AtomicU64::new(0);

/// "Pausar atajos" / "Reanudar atajos": every hotkey off (PrintScreen
/// included) or back on. Pausing needs the entry turned on; resuming always
/// works. Returns whether the hotkeys are paused now.
pub fn set_hotkeys_paused(app: &AppHandle, paused: bool) -> AppResult<bool> {
    if paused && !settings::get(app).app.pause_hotkeys_menu {
        return Err(AppError::new("feature_off", "Activá «Pausar los atajos» en Configuración › Funciones opcionales."));
    }
    hide_menu(app);
    if paused == hotkeys::is_paused() {
        // Already so: only bring a stale menu up to date.
        let _ = app.emit(EVENT_HOTKEYS_PAUSED, paused);
        return Ok(paused);
    }
    if paused {
        hotkeys::pause(app);
        resume_when_turned_off(app);
        toast::show(app, "Atajos en pausa. Reanudalos desde la bandeja.", toast::Kind::Info);
    } else {
        let errors = hotkeys::unpause(app);
        match hotkeys::startup_notice(&errors) {
            Some(msg) => toast::error(app, &msg),
            None => toast::success(app, "Atajos activos de nuevo"),
        }
    }
    on_status(app, &crate::status::get(app));
    let _ = app.emit(EVENT_HOTKEYS_PAUSED, paused);
    Ok(paused)
}

/// Turning the entry off while paused brings the hotkeys back, or they would
/// stay off with no way to resume them. Lives only while this pause does.
fn resume_when_turned_off(app: &AppHandle) {
    let gen = PAUSE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let mut rx = settings::subscribe(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        while rx.changed().await.is_ok() {
            if !hotkeys::is_paused() || PAUSE_GEN.load(Ordering::SeqCst) != gen {
                break;
            }
            if !rx.borrow().app.pause_hotkeys_menu {
                if let Err(e) = set_hotkeys_paused(&app, false) {
                    log::warn!("hotkeys: resume after the pause entry was turned off: {e}");
                }
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn the_second_click_of_a_double_click_is_ignored() {
        let t0 = Instant::now();
        let w = Duration::from_millis(500);
        assert!(!is_second_click(None, t0, w));
        assert!(is_second_click(Some(t0), t0 + Duration::from_millis(120), w));
        assert!(!is_second_click(Some(t0), t0 + Duration::from_millis(600), w));
    }

    /// The state shows on the mark itself, never as a dot: a running task
    /// lights the L in its colour, a pause greys it out (no amber).
    #[test]
    fn the_status_look_lights_the_mark() {
        assert_eq!(status_look("recording", false), (Some(Look::Light([255, 77, 61])), "Lightsper — Grabando"));
        assert_eq!(status_look("paused", false), (Some(Look::Dim), "Lightsper — En pausa"));
        assert_eq!(status_look("transcribing", false), (Some(Look::Light([127, 198, 230])), "Lightsper — Transcribiendo"));
        assert_eq!(status_look("video", false), (Some(Look::Light([255, 77, 61])), "Lightsper — Video en curso"));
        assert_eq!(status_look("ready", false), (None, "Lightsper — Listo"));
    }

    /// S11: the tooltip says the hotkeys are paused; a running task still wins.
    #[test]
    fn the_tooltip_tells_the_hotkeys_are_paused() {
        assert_eq!(status_look("ready", true), (None, "Lightsper — Atajos en pausa"));
        assert_eq!(status_look("recording", true), status_look("recording", false));
    }

    #[test]
    fn only_the_bright_mark_takes_the_state_colour() {
        let tile = [20, 20, 22, 255];
        let mark = [80, 230, 205, 255];
        let clear = [0, 0, 0, 0];
        let px: Vec<u8> = [tile, mark, clear].concat();
        let lit = paint(&px, Some(Look::Light([255, 77, 61])));
        assert_eq!(&lit[0..4], &tile);
        assert_eq!(&lit[4..8], &[255, 77, 61, 255]);
        assert_eq!(&lit[8..12], &clear);
        let dim = paint(&px, Some(Look::Dim));
        assert_eq!(&dim[0..4], &tile);
        assert_eq!(&dim[4..8], &[128, 128, 134, 255]);
        assert_eq!(paint(&px, None), px);
    }

    #[test]
    fn the_mark_has_no_dot_any_more() {
        // A lit icon differs from the plain one only where the L is bright:
        // nothing is drawn on the dark tile or the transparent corners.
        let (_, _, base) = base_icon();
        let lit = paint(base, Some(Look::Light([255, 77, 61])));
        for (a, b) in base.chunks(4).zip(lit.chunks(4)) {
            if a != b {
                assert!(a[0].max(a[1]).max(a[2]) > 60, "changed a dark pixel {a:?}");
                assert_eq!(a[3], b[3]);
            }
        }
    }

    /// S0: the delayed capture does nothing while it is off (the default).
    #[test]
    fn the_delayed_capture_is_off_by_default() {
        assert_eq!(delay_steps(&crate::settings::CaptureSettings::default()), None);
    }

    /// S9: it counts down from the chosen wait (1 ..= 10 s), one step a second.
    #[test]
    fn the_delayed_capture_counts_down_from_the_chosen_wait() {
        let mut c = crate::settings::CaptureSettings { delayed_capture: true, ..Default::default() };
        assert_eq!(delay_steps(&c), Some(vec![3, 2, 1]));
        c.delay_secs = 0;
        assert_eq!(delay_steps(&c), Some(vec![1]));
        c.delay_secs = 60;
        assert_eq!(delay_steps(&c).map(|s| (s.len(), s[0])), Some((10, 10)));
        assert_eq!(countdown_text(3), "Captura en 3…");
    }
}
