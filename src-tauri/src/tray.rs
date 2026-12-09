//! Tray icon + custom (non-native) tray menu window.
//!
//! The menu window is prewarmed so the first click is instant (S3/S0); a
//! second click on the icon closes it; clicking anywhere else closes it.

use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult};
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

/// Icon with a colored status dot in the bottom-right corner.
fn icon_with_dot(color: Option<[u8; 3]>) -> Image<'static> {
    let (w, h, base) = base_icon();
    let mut px = base.clone();
    if let Some([r, g, b]) = color {
        let (w, h) = (*w as i32, *h as i32);
        let radius = (w as f32 * 0.22).max(3.0);
        let cx = w as f32 - radius - 0.5;
        let cy = h as f32 - radius - 0.5;
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                let i = ((y * w + x) * 4) as usize;
                if d <= radius + 1.2 && d > radius {
                    // Dark ring keeps the dot visible on any taskbar color.
                    px[i..i + 4].copy_from_slice(&[29, 24, 20, 255]);
                } else if d <= radius {
                    px[i..i + 4].copy_from_slice(&[r, g, b, 255]);
                }
            }
        }
    }
    Image::new_owned(px, *w, *h)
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
        .icon(icon_with_dot(None))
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

/// Status changed → update the icon dot and tooltip.
pub fn on_status(_app: &AppHandle, s: &Status) {
    let Some(tray) = TRAY.get() else { return };
    let (dot, tip) = match s.label {
        "recording" => (Some([255, 77, 61]), "Lightsper — Grabando"),
        "paused" => (Some([242, 193, 78]), "Lightsper — En pausa"),
        "transcribing" => (Some([127, 198, 230]), "Lightsper — Transcribiendo"),
        "video" => (Some([255, 122, 69]), "Lightsper — Video en curso"),
        _ => (None, "Lightsper — Listo"),
    };
    let _ = tray.set_icon(Some(icon_with_dot(dot)));
    let _ = tray.set_tooltip(Some(tip));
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
