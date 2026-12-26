//! Capture module (writer A): Lightshot-style screenshots, the image editor
//! and the "¿Qué querés grabar?" picker for screen recordings.
//!
//! Hotkey path (S0, ≤ 120 ms): wake and size every prewarmed overlay while it
//! is still hidden → one BitBlt of the whole virtual desktop → each view
//! starts encoding → `capture:begin` + show, the monitor under the cursor
//! first. Each page loads its monitor's crop from
//! `ct://capture/frame/<i>?gen=<n>` (PNG: raw BMP was slower to reach the
//! page) and reports `overlayReady`. Showing before the frame arrives is
//! invisible: until it paints, the transparent overlay shows the live screen,
//! which is the frozen frame.
//!
//! Close path: park the overlays off-screen (synchronous, instant), tell the
//! pages to clear (`capture:end`), hide once they painted the empty state or
//! after 100 ms. A cleared page means the next show never flashes the last
//! capture. Copy/save/print hide first and do the work afterwards.
//!
//! Module events (Rust → overlay pages):
//! - `capture:begin` `Begin` — a session starts on this overlay;
//! - `capture:end` `{ gen }` — clear and stay idle;
//! - `capture:claim` `{ gen, monitor }` — another monitor took the selection.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, WebviewWindow};

use crate::error::{args, ok, AppError, AppResult};
use crate::platform::{self, Bitmap, MonitorInfo, Rect};
use crate::rpc::ProtoResponse;

pub(crate) mod files;
mod frame;
#[cfg(all(test, windows))]
mod grabbench;
mod ocr;
mod output;
mod overlay;
mod textindex;
mod winpick;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureMode {
    /// Screenshot → editor (or copy on release).
    Image,
    /// Pick an area / screen for a screen recording → `recording::start_with`.
    Video,
}

const EV_BEGIN: &str = "capture:begin";
const EV_END: &str = "capture:end";
const EV_CLAIM: &str = "capture:claim";
const EV_AIM: &str = "capture:aim";
const HIDE_FALLBACK: Duration = Duration::from_millis(100);
const ALREADY_OPEN: &str = "Cerrá la captura actual y probá de nuevo.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Image,
    Video,
    Editor,
}

struct View {
    monitor: MonitorInfo,
    /// Source rect of this view inside the session bitmap.
    src: Rect,
    frame: FrameSlot,
}

/// A view's frame as PNG (`None`: it could not be encoded), made once: by the
/// thread started right after the grab, or by the page's request if that gets
/// there first. Whoever comes second waits for it.
type FrameSlot = Arc<OnceLock<Option<Vec<u8>>>>;

fn encoded<'a>(slot: &'a FrameSlot, bitmap: &Bitmap, index: usize, src: Rect) -> Option<&'a [u8]> {
    slot.get_or_init(|| {
        let t = Instant::now();
        match frame::frame_png(bitmap, src) {
            Ok(png) => {
                log::info!("latency: capture frame {index} encoded {:.1}ms", t.elapsed().as_secs_f64() * 1000.0);
                Some(png)
            }
            Err(e) => {
                log::warn!("capture: frame {index} not encoded ({e})");
                None
            }
        }
    })
    .as_deref()
}

/// Encode every view now, side by side with showing the overlays.
fn start_encoding(s: &Session) {
    let Some(bitmap) = &s.bitmap else { return };
    for v in &s.views {
        let (slot, bitmap, index, src) = (v.frame.clone(), bitmap.clone(), v.monitor.index, v.src);
        std::thread::spawn(move || {
            encoded(&slot, &bitmap, index, src);
        });
    }
}

struct Session {
    gen: u64,
    kind: Kind,
    bitmap: Option<Arc<Bitmap>>,
    views: Vec<View>,
    /// Monitor index whose overlay takes keyboard focus.
    focus: usize,
    started: Instant,
    prev_focus: isize,
    /// Editor mode: the file being edited.
    source: Option<PathBuf>,
    visible_logged: bool,
    /// Optional window detection (S4): top-level windows at the freeze,
    /// front to back, physical px. Empty while the setting is off.
    windows: Vec<Rect>,
}

impl Session {
    fn view(&self, monitor: usize) -> AppResult<&View> {
        self.views
            .iter()
            .find(|v| v.monitor.index == monitor)
            .ok_or_else(|| AppError::bad_args(format!("no view for monitor {monitor}")))
    }
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Overlays parked off screen while the session lives on (save dialog, flatten).
static DISMISSED: AtomicBool = AtomicBool::new(false);
const ESC_GUARD: &str = "capture-esc";
static GEN: AtomicU64 = AtomicU64::new(0);
/// Serializes `start` (double hotkey presses arrive on separate threads).
static STARTING: Mutex<()> = Mutex::new(());
/// Overlay label → generation it last showed. A delayed hide only runs if
/// no newer session showed the window meanwhile.
static SHOWN: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
/// Cached monitor list + the virtual-screen rect it was read for.
static MONITORS: Mutex<Option<(Rect, Vec<MonitorInfo>)>> = Mutex::new(None);

fn closed() -> AppError {
    AppError::new("capture_closed", "La captura ya se cerró.")
}

fn with_session<T>(gen: u64, f: impl FnOnce(&mut Session) -> AppResult<T>) -> AppResult<T> {
    let mut g = SESSION.lock();
    match g.as_mut() {
        Some(s) if s.gen == gen => f(s),
        _ => Err(closed()),
    }
}

/// Monitors, compared by their actual rects/DPI on every call (C6): a total
/// desktop rect that stays the same can still hide a swapped or re-arranged
/// monitor. Overlays of monitors that are gone are destroyed. The comparison
/// uses the geometry-only list (no friendly-name query); the full list is read
/// only when the geometry changed or nothing is stored yet.
fn monitors_cached(app: &AppHandle) -> Vec<MonitorInfo> {
    let geometry = platform::monitors_geometry();
    if let Some((_, old)) = MONITORS.lock().as_ref() {
        if !old.is_empty() && !frame::monitors_changed(old, &geometry) {
            return old.clone();
        }
    }
    let fresh = platform::monitors();
    store_monitors(app, fresh.clone());
    fresh
}

/// Remember `fresh` and destroy the overlays of monitors that disappeared.
/// Nothing changes while a session is on screen (it still uses them).
fn store_monitors(app: &AppHandle, fresh: Vec<MonitorInfo>) {
    if ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let gone = {
        let mut g = MONITORS.lock();
        let gone = g.as_ref().map(|(_, old)| frame::gone_monitors(old, &fresh)).unwrap_or_default();
        *g = Some((platform::virtual_screen(), fresh));
        gone
    };
    for i in gone {
        if let Some(w) = overlay::get(app, i) {
            log::info!("capture: monitor {i} is gone, destroying its overlay");
            let _ = w.destroy();
        }
        if let Some(shown) = SHOWN.lock().as_mut() {
            shown.remove(&overlay::label(i));
        }
    }
}

/// After a session: refresh names/DPI in the background and prewarm
/// overlays for monitors that appeared.
/// Put a freshly built overlay to wait tiny on its monitor, unless a session
/// has meanwhile claimed it: that session grows it to the monitor, and this
/// must not land after it. Holding SHOWN orders the two (a session marks its
/// overlays there before placing them).
pub(crate) fn place_waiting(w: &tauri::WebviewWindow, m: &MonitorInfo) {
    let shown = SHOWN.lock();
    if shown.as_ref().is_some_and(|s| s.contains_key(&overlay::label(m.index))) {
        return;
    }
    overlay::place(w, overlay::waiting_rect(m.rect));
    drop(shown);
}

pub(crate) fn refresh_monitors_soon(app: &AppHandle) {
    refresh_monitors_after(app, Duration::from_millis(400));
}

/// A capture overlay was closed to give back its memory: build it again
/// tiny at once, so a capture right after finds it ready.
pub(crate) fn rebuild_overlays_now(app: &AppHandle) {
    refresh_monitors_after(app, Duration::ZERO);
}

fn refresh_monitors_after(app: &AppHandle, delay: Duration) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let m = platform::monitors();
        if ACTIVE.load(Ordering::SeqCst) {
            return;
        }
        store_monitors(&app, m.clone());
        for mon in &m {
            if overlay::get(&app, mon.index).is_none() {
                overlay::ensure(&app, mon);
            }
        }
    });
}

// ------------------------------------------------------------ public API ----

/// "Buscar dentro de las capturas": a capture entered the history. Does
/// nothing while the setting is off.
pub fn read_new_captures(app: &AppHandle) {
    textindex::kick(app);
}

/// "Buscar dentro de las capturas" was just turned on.
pub fn search_text_turned_on(app: &AppHandle) {
    textindex::turned_on(app);
}

/// Create tables, load state. Called once in setup.
pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    // Housekeeping off the startup path: leftover print files (C3), copied
    // captures past their retention and orphan files (C2).
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        let n = files::sweep_print_temp(&crate::paths::temp_dir(&app), std::time::SystemTime::now(), files::PRINT_TEMP_MAX_AGE);
        let (expired, orphans) = crate::media_history::enforce_retention(&app);
        log::info!("capture housekeeping: {n} print files, {expired} expired captures, {orphans} orphan files removed");
        textindex::kick(&app);
    });
    Ok(())
}

/// Create the hidden overlay windows (one per monitor) so the first capture is instant.
pub fn prewarm(app: &AppHandle) {
    let t = Instant::now();
    let mons = monitors_cached(app);
    for m in &mons {
        overlay::ensure(app, m);
    }
    log::info!("capture: {} overlays prewarmed in {} ms", mons.len(), t.elapsed().as_millis());
}

/// Freeze every monitor and show the selection overlay.
pub fn start(app: &AppHandle, mode: CaptureMode) {
    let Some(_guard) = STARTING.try_lock() else { return };
    if ACTIVE.load(Ordering::SeqCst) {
        let session = SESSION.lock().as_ref().map(|s| (s.gen, s.views.iter().map(|v| v.monitor.index).collect::<Vec<_>>()));
        let Some((gen, views)) = session else { return };
        let left = views.iter().any(|i| overlay::get(app, *i).is_some());
        match while_running(DISMISSED.load(Ordering::SeqCst), left) {
            Running::Refocus => return refocus(app),
            Running::Busy => return crate::toast::error(app, ALREADY_OPEN),
            // Nothing on screen to close it with: end it and capture anew.
            Running::Stale => end(app, gen, false),
        }
    }
    let t0 = Instant::now();
    let prev = platform::foreground_window();
    let mons = monitors_cached(app);
    if mons.is_empty() {
        crate::toast::error(app, "No se encontró ninguna pantalla. Probá de nuevo.");
        return;
    }
    let t_mon = t0.elapsed().as_secs_f64() * 1000.0;
    match mode {
        CaptureMode::Image => {
            let gen = next_gen();
            let woken = wake_overlays(app, &mons, gen);
            let t_wake = t0.elapsed().as_secs_f64() * 1000.0 - t_mon;
            let (origin, bmp) = match platform::capture_virtual_screen() {
                Ok(v) => v,
                Err(e) => {
                    log::error!("capture: {e:#}");
                    // Back to how they were hidden.
                    for w in &woken {
                        hide_if_due(app, w.index, w.back, gen);
                    }
                    crate::toast::error(app, "No se pudo capturar la pantalla. Probá de nuevo.");
                    return;
                }
            };
            log::info!(
                "latency: capture bitblt {}x{} {:.1}ms (monitors {:.1}ms, wake {:.1}ms)",
                bmp.w,
                bmp.h,
                t0.elapsed().as_secs_f64() * 1000.0,
                t_mon,
                t_wake
            );
            // Read after the freeze, before any overlay is on screen.
            let windows =
                if crate::settings::get(app).capture.window_detect { winpick::list() } else { Vec::new() };
            let views = mons
                .into_iter()
                .map(|m| View { src: frame::relative_to(m.rect, origin), monitor: m, frame: Default::default() })
                .collect();
            open_session(app, gen, Kind::Image, Some(Arc::new(bmp)), views, prev, t0, None, windows, woken);
        }
        CaptureMode::Video => {
            let views =
                mons.into_iter().map(|m| View { src: m.rect, monitor: m, frame: Default::default() }).collect();
            open_session(app, next_gen(), Kind::Video, None, views, prev, t0, None, Vec::new(), Vec::new());
        }
    }
}

fn next_gen() -> u64 {
    GEN.fetch_add(1, Ordering::SeqCst) + 1
}

/// What the capture hotkey does while a session is on.
#[derive(Debug, PartialEq)]
enum Running {
    Refocus,
    /// The overlays are parked behind a Save dialog: say so.
    Busy,
    /// No overlay is left to show or to close it with.
    Stale,
}

fn while_running(dismissed: bool, overlays_left: bool) -> Running {
    match (dismissed, overlays_left) {
        (true, _) => Running::Busy,
        (false, true) => Running::Refocus,
        (false, false) => Running::Stale,
    }
}

/// Must a close of this window (Alt+F4) be stopped? Only an overlay of a live
/// session: destroying it would leave the session on with nothing to close it.
fn guards_close(label: &str, active: bool) -> bool {
    active && label.starts_with(overlay::PREFIX)
}

/// Window event hook: `true` = prevent the close. Closing an overlay cancels
/// the capture instead (not under a Save dialog, which owns the session).
pub fn on_close_requested(app: &AppHandle, label: &str) -> bool {
    if !guards_close(label, ACTIVE.load(Ordering::SeqCst)) {
        return false;
    }
    let gen = SESSION.lock().as_ref().map(|s| s.gen);
    if let Some(gen) = gen.filter(|_| !DISMISSED.load(Ordering::SeqCst)) {
        end(app, gen, true);
    }
    true
}

/// An overlay woken ahead of the grab, still hidden.
struct Woken {
    index: usize,
    wake: platform::PageWake,
    /// Where it was hidden, to put it back if the grab fails.
    back: Rect,
}

/// Before the grab: wake the pages of the overlays that exist and grow them to
/// their monitors, so that work overlaps the grab instead of following it.
/// Nothing is shown. A window still on screen (parked by a capture that just
/// ended) is not moved, so it cannot end up in the picture.
fn wake_overlays(app: &AppHandle, mons: &[MonitorInfo], gen: u64) -> Vec<Woken> {
    let found: Vec<(&MonitorInfo, WebviewWindow)> =
        mons.iter().filter_map(|m| overlay::get(app, m.index).map(|w| (m, w))).collect();
    // First: it cancels a pending hide, and `place_waiting` leaves these alone.
    mark_shown(found.iter().map(|(m, _)| m.index), gen);
    found
        .into_iter()
        .map(|(m, w)| {
            let t = Instant::now();
            let on_screen = restorable(platform::hwnd_of(&w));
            let back = if on_screen { None } else { overlay::current_rect(&w) };
            let wake = platform::wake_page(&w);
            if !on_screen {
                overlay::place(&w, m.rect);
            }
            log::info!("latency: capture monitor {} woke {:.1}ms", m.index, t.elapsed().as_secs_f64() * 1000.0);
            Woken { index: m.index, wake, back: back.unwrap_or(m.rect) }
        })
        .collect()
}

/// These overlays belong to session `gen` from now on.
fn mark_shown(monitors: impl Iterator<Item = usize>, gen: u64) {
    let mut shown = SHOWN.lock();
    let shown = shown.get_or_insert_with(HashMap::new);
    for i in monitors {
        shown.insert(overlay::label(i), gen);
    }
}

/// RGBA → BGRA in place, so an owned buffer becomes the bitmap without a
/// full-size copy. Same pixels as `Bitmap::from_rgba` (alpha untouched).
fn bitmap_from_rgba_owned(w: u32, h: u32, mut px: Vec<u8>) -> Bitmap {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Bitmap { w, h, bgra: px }
}

/// Open an existing image file in the capture editor (clipboard panel "Editar").
pub fn open_image_editor(app: &AppHandle, path: PathBuf) {
    if ACTIVE.load(Ordering::SeqCst) {
        crate::toast::error(app, ALREADY_OPEN);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let prev = platform::foreground_window();
        // Refuse huge images before decoding them: a 50 MP photo needs ~1 GB (C7).
        if let Ok((w, h)) = image::ImageReader::open(&path)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| e.to_string())
            .and_then(|r| r.into_dimensions().map_err(|e| e.to_string()))
        {
            if let Some(msg) = frame::editor_size_error(w, h) {
                log::warn!("capture editor: {} is {w}x{h}, over the limit", path.display());
                crate::toast::error(&app, &msg);
                return;
            }
        }
        let img = match image::open(&path) {
            Ok(i) => i.into_rgba8(),
            Err(e) => {
                log::warn!("capture editor: {}: {e}", path.display());
                crate::toast::error(&app, "No se pudo abrir la imagen. Revisá que el archivo exista.");
                return;
            }
        };
        let (w, h) = img.dimensions();
        let bmp = bitmap_from_rgba_owned(w, h, img.into_raw());
        let (cx, cy) = platform::cursor_pos();
        let mons = monitors_cached(&app);
        let Some(m) = mons.iter().find(|m| m.rect.contains(cx, cy)).or_else(|| mons.first()).cloned() else {
            return;
        };
        let src = Rect::new(0, 0, bmp.w as i32, bmp.h as i32);
        let _guard = STARTING.lock();
        if ACTIVE.load(Ordering::SeqCst) {
            return;
        }
        open_session(
            &app,
            next_gen(),
            Kind::Editor,
            Some(Arc::new(bmp)),
            vec![View { monitor: m, src, frame: Default::default() }],
            prev,
            t0,
            Some(path),
            Vec::new(),
            Vec::new(),
        );
    });
}

/// A capture session is on (same as `is_active`, for code without an app handle).
pub(crate) fn session_on() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// An overlay is currently on screen (or a save dialog of a capture is open).
pub fn is_active(_app: &AppHandle) -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

// --------------------------------------------------------------- session ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MonitorChoice<'a> {
    index: usize,
    name: &'a str,
    primary: bool,
    /// Place on the virtual desktop, so the picker can say on which side it is.
    x: i32,
    y: i32,
    /// Physical size, so the picker can draw each screen's shape.
    width: i32,
    height: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Begin<'a> {
    gen: u64,
    mode: Kind,
    monitor: usize,
    monitor_name: &'a str,
    monitor_count: usize,
    /// Every monitor of the session, so any overlay can offer each one.
    monitors: Vec<MonitorChoice<'a>>,
    primary: bool,
    scale: f64,
    /// Physical size of this view's image (none in video mode).
    image: Option<(u32, u32)>,
    /// `ct` path of the frame, e.g. `capture/frame/0?gen=3`.
    frame_path: Option<String>,
    focused: bool,
    /// Cursor in physical px relative to the monitor.
    cursor: (i32, i32),
    /// Editor mode: file name shown in the UI.
    source_name: Option<String>,
    /// Window detection (S4): windows on this monitor, image px, front to
    /// back. Left out entirely while the setting is off.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    windows: Vec<Rect>,
}

fn begin_payload(s: &Session, v: &View, cursor: (i32, i32)) -> Value {
    let has_image = s.bitmap.is_some();
    let b = Begin {
        gen: s.gen,
        mode: s.kind,
        monitor: v.monitor.index,
        monitor_name: &v.monitor.name,
        monitor_count: s.views.len(),
        monitors: s.views.iter().map(|w| MonitorChoice { index: w.monitor.index, name: &w.monitor.name, primary: w.monitor.primary, x: w.monitor.rect.x, y: w.monitor.rect.y, width: w.monitor.rect.w, height: w.monitor.rect.h }).collect(),
        primary: v.monitor.primary,
        scale: v.monitor.scale,
        image: has_image.then_some((v.src.w as u32, v.src.h as u32)),
        frame_path: has_image.then(|| format!("capture/frame/{}?gen={}", v.monitor.index, s.gen)),
        focused: v.monitor.index == s.focus,
        cursor: (cursor.0 - v.monitor.rect.x, cursor.1 - v.monitor.rect.y),
        source_name: s.source.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()),
        windows: winpick::for_monitor(&s.windows, v.monitor.rect),
    };
    serde_json::to_value(b).unwrap_or(Value::Null)
}

#[allow(clippy::too_many_arguments)]
fn open_session(
    app: &AppHandle,
    gen: u64,
    kind: Kind,
    bitmap: Option<Arc<Bitmap>>,
    views: Vec<View>,
    prev_focus: isize,
    started: Instant,
    source: Option<PathBuf>,
    windows: Vec<Rect>,
    mut woken: Vec<Woken>,
) {
    let cursor = platform::cursor_pos();
    let focus = views
        .iter()
        .find(|v| v.monitor.rect.contains(cursor.0, cursor.1))
        .or(views.first())
        .map(|v| v.monitor.index)
        .unwrap_or(0);
    let session =
        Session { gen, kind, bitmap, views, focus, started, prev_focus, source, visible_logged: false, windows };
    start_encoding(&session);
    let mut targets: Vec<(MonitorInfo, Value)> =
        session.views.iter().map(|v| (v.monitor.clone(), begin_payload(&session, v, cursor))).collect();
    focus_first(&mut targets, focus);
    *SESSION.lock() = Some(session);
    ACTIVE.store(true, Ordering::SeqCst);
    mark_shown(targets.iter().map(|(m, _)| m.index), gen);
    DISMISSED.store(false, Ordering::SeqCst);
    let mut focus_window = None;
    let mut hwnds = Vec::new();
    let (mut t_ensure, mut t_emit, mut t_place, mut t_show) = (0.0, 0.0, 0.0, 0.0);
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t_loop = Instant::now();
    for (m, payload) in targets {
        // Closed while the loop was still going (a page that failed): what is
        // left stays hidden, the close already scheduled that.
        if !still_on(gen) {
            break;
        }
        let t = Instant::now();
        let Some(w) = overlay::ensure(app, &m) else { continue };
        t_ensure += ms(t);
        // Grown to its monitor before the session is sent: the page lays out
        // for the monitor either way (see sessionViewport in CaptureApp).
        let t = Instant::now();
        overlay::place(&w, m.rect);
        let place = ms(t);
        let t = Instant::now();
        let _ = app.emit_to(overlay::label(m.index).as_str(), EV_BEGIN, payload);
        let emit = ms(t);
        let t = Instant::now();
        if let Some(i) = woken.iter().position(|w| w.index == m.index) {
            woken.swap_remove(i).wake.wait();
        }
        platform::show_no_activate(&w);
        let show = ms(t);
        log::info!("latency: capture monitor {} place {place:.1} emit {emit:.1} show {show:.1}", m.index);
        (t_place, t_emit, t_show) = (t_place + place, t_emit + emit, t_show + show);
        hwnds.push(platform::hwnd_of(&w));
        if m.index == focus {
            focus_window = Some(w);
        }
    }
    let t = Instant::now();
    if let Some(w) = focus_window.filter(|_| still_on(gen)) {
        platform::show_and_focus(&w);
    }
    log::info!(
        "latency: capture overlays ensure {t_ensure:.1} emit {t_emit:.1} place {t_place:.1} show {t_show:.1} focus {:.1} (loop {:.1}ms)",
        ms(t),
        ms(t_loop)
    );
    log::info!("latency: capture hotkey->shown {:.1}ms ({kind:?})", started.elapsed().as_secs_f64() * 1000.0);
    // A guard installed for a closed session would swallow every Escape.
    if still_on(gen) {
        install_escape_guard(app, gen, hwnds);
    }
}

/// The monitor under the cursor goes first: it is the one being looked at.
fn focus_first(targets: &mut [(MonitorInfo, Value)], focus: usize) {
    targets.sort_by_key(|(m, _)| m.index != focus);
}

fn still_on(gen: u64) -> bool {
    SESSION.lock().as_ref().is_some_and(|s| s.gen == gen)
}

/// Escape must always close the overlay, even when Windows refused to give it
/// the keyboard focus. When an overlay is focused the page handles Escape
/// itself (first Escape may only drop the tool), so the key passes through.
fn install_escape_guard(app: &AppHandle, gen: u64, overlays: Vec<isize>) {
    const VK_ESCAPE: u16 = 0x1B;
    let app = app.clone();
    platform::kbhook::set_handler(
        ESC_GUARD,
        Some(Arc::new(move |ev: platform::kbhook::KeyEvent| {
            if ev.vk != VK_ESCAPE || !ev.down || DISMISSED.load(Ordering::SeqCst) {
                return false;
            }
            if overlays.contains(&platform::foreground_window()) {
                return false;
            }
            let app = app.clone();
            std::thread::spawn(move || end(&app, gen, true));
            true
        })),
    );
}

/// A selection started on `monitor`: from now on its overlay is the one that
/// takes the keyboard (`refocus`, `restore` after a cancelled Save). Returns
/// the other monitors, which drop their selection.
fn claim(s: &mut Session, monitor: usize) -> Vec<usize> {
    if s.views.iter().any(|v| v.monitor.index == monitor) {
        s.focus = monitor;
    }
    s.views.iter().map(|v| v.monitor.index).filter(|i| *i != monitor).collect()
}

fn refocus(app: &AppHandle) {
    if DISMISSED.load(Ordering::SeqCst) {
        return; // a save dialog owns the focus
    }
    let focus = SESSION.lock().as_ref().map(|s| s.focus);
    if let Some(w) = focus.and_then(|i| overlay::get(app, i)) {
        platform::show_and_focus(&w);
    }
}

/// Is `hwnd` a visible window worth giving the focus back to?
fn restorable(hwnd: isize) -> bool {
    if !platform::window_exists(hwnd) {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        return IsWindowVisible(HWND(hwnd as *mut std::ffi::c_void)).as_bool();
    }
    #[allow(unreachable_code)]
    true
}

fn restore_focus(hwnd: isize) {
    if restorable(hwnd) {
        platform::focus_window(hwnd);
    }
}

/// Take every overlay of the session off screen (state kept).
fn dismiss(app: &AppHandle, gen: u64, give_back_focus: bool) -> AppResult<()> {
    let (rects, prev) = with_session(gen, |s| {
        Ok((s.views.iter().map(|v| (v.monitor.index, v.monitor.rect)).collect::<Vec<_>>(), s.prev_focus))
    })?;
    DISMISSED.store(true, Ordering::SeqCst);
    for (i, r) in rects {
        if let Some(w) = overlay::get(app, i) {
            overlay::park(&w, r);
        }
    }
    if give_back_focus {
        restore_focus(prev);
    }
    Ok(())
}

/// Bring dismissed overlays back (save dialog cancelled, copy failed).
fn restore(app: &AppHandle, gen: u64) {
    let Ok((rects, focus)) = with_session(gen, |s| {
        Ok((s.views.iter().map(|v| (v.monitor.index, v.monitor.rect)).collect::<Vec<_>>(), s.focus))
    }) else {
        return;
    };
    DISMISSED.store(false, Ordering::SeqCst);
    for (i, r) in rects {
        if let Some(w) = overlay::get(app, i) {
            overlay::place(&w, r);
            platform::show_no_activate(&w);
            if i == focus {
                platform::show_and_focus(&w);
            }
        }
    }
}

/// End the session: park, clear, then hide (on confirmation or after 100 ms).
fn end(app: &AppHandle, gen: u64, give_back_focus: bool) {
    let session = {
        let mut g = SESSION.lock();
        match g.as_ref() {
            Some(s) if s.gen == gen => g.take(),
            _ => None,
        }
    };
    let Some(s) = session else { return };
    ACTIVE.store(false, Ordering::SeqCst);
    platform::kbhook::set_handler(ESC_GUARD, None);
    for v in &s.views {
        if let Some(w) = overlay::get(app, v.monitor.index) {
            overlay::park(&w, v.monitor.rect);
            let _ = app.emit_to(overlay::label(v.monitor.index).as_str(), EV_END, json!({ "gen": gen }));
        }
    }
    if give_back_focus {
        restore_focus(s.prev_focus);
    }
    let pending: Vec<(usize, Rect)> = s.views.iter().map(|v| (v.monitor.index, v.monitor.rect)).collect();
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HIDE_FALLBACK);
        for (i, r) in pending {
            hide_if_due(&app2, i, r, gen);
        }
    });
    refresh_monitors_soon(app);
}

/// Hide overlay `index` unless a newer session showed it meanwhile.
fn hide_if_due(app: &AppHandle, index: usize, monitor: Rect, gen: u64) {
    let Some(w) = overlay::get(app, index) else { return };
    let label = overlay::label(index);
    let _ = app.run_on_main_thread(move || {
        let mut shown = SHOWN.lock();
        let shown = shown.get_or_insert_with(HashMap::new);
        if shown.get(&label) == Some(&gen) {
            shown.remove(&label);
            overlay::hide_and_rehome(&w, monitor);
        }
    });
}

fn monitor_rect_of(index: usize) -> Option<Rect> {
    MONITORS.lock().as_ref().and_then(|(_, m)| m.iter().find(|m| m.index == index).map(|m| m.rect))
}

// ------------------------------------------------------------------- rpc ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenArg {
    gen: u64,
    #[serde(default)]
    monitor: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DismissArgs {
    gen: u64,
    #[serde(default)]
    key_ms: f64,
    #[serde(default)]
    restore_focus: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutputArgs {
    gen: u64,
    monitor: usize,
    action: output::Action,
    /// Selection in image px relative to the view.
    rect: Rect,
    #[serde(default)]
    key_ms: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PixelsArgs {
    gen: u64,
    action: output::Action,
    w: u32,
    h: u32,
    #[serde(default)]
    key_ms: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OcrArgs {
    gen: u64,
    monitor: usize,
    /// Selection in image px relative to the view.
    rect: Rect,
    /// Areas hidden with Difuminar (same space as `rect`): left out of the read.
    #[serde(default)]
    masks: Vec<Rect>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoArgs {
    gen: u64,
    monitor: usize,
    /// Physical px relative to the monitor; ignored for full screen.
    rect: Option<Rect>,
    full_screen: bool,
}

pub async fn rpc(app: &AppHandle, window: &WebviewWindow, method: &str, a: Value) -> AppResult<Value> {
    match method {
        "start" => {
            #[derive(Deserialize)]
            struct A {
                #[serde(default = "image_mode")]
                mode: CaptureMode,
            }
            fn image_mode() -> CaptureMode {
                CaptureMode::Image
            }
            let a: A = args(a)?;
            if window.label() == "tray" {
                crate::tray::hide_menu(app);
            }
            let app = app.clone();
            std::thread::spawn(move || start(&app, a.mode));
            ok(true)
        }
        // Optional (S9): the tray's "Captura con espera" counts down, then
        // calls `start` above.
        "startDelayed" => ok(crate::tray::start_delayed_capture(app)?),
        // Page (re)loaded: catch up with a session that began before it listened.
        "current" => {
            let a: GenArg = args(a)?;
            let cursor = platform::cursor_pos();
            let g = SESSION.lock();
            let payload = g.as_ref().and_then(|s| s.view(a.monitor).ok().map(|v| begin_payload(s, v, cursor)));
            ok(payload)
        }
        "overlayReady" => {
            let a: GenArg = args(a)?;
            let _ = with_session(a.gen, |s| {
                let ms = s.started.elapsed().as_secs_f64() * 1000.0;
                if a.monitor == s.focus && !s.visible_logged {
                    s.visible_logged = true;
                    log::info!("latency: capture hotkey->visible {ms:.0}ms (frame painted, monitor {})", a.monitor);
                } else {
                    log::info!("latency: capture monitor {} painted at {ms:.0}ms", a.monitor);
                }
                Ok(())
            });
            ok(true)
        }
        "overlayCleared" => {
            let a: GenArg = args(a)?;
            if let Some(r) = monitor_rect_of(a.monitor) {
                hide_if_due(app, a.monitor, r, a.gen);
            }
            ok(true)
        }
        "claim" => {
            let a: GenArg = args(a)?;
            let others = with_session(a.gen, |s| Ok(claim(s, a.monitor)))?;
            for i in others {
                let _ =
                    app.emit_to(overlay::label(i).as_str(), EV_CLAIM, json!({ "gen": a.gen, "monitor": a.monitor }));
            }
            ok(true)
        }
        // The "record a whole screen" panel points at a screen (or at none):
        // every overlay hears it, and the one named lights its edge.
        "aim" => {
            #[derive(Deserialize)]
            struct A {
                gen: u64,
                monitor: Option<usize>,
            }
            let a: A = args(a)?;
            let all = with_session(a.gen, |s| Ok(s.views.iter().map(|v| v.monitor.index).collect::<Vec<_>>()))?;
            for i in all {
                let _ = app.emit_to(overlay::label(i).as_str(), EV_AIM, json!({ "gen": a.gen, "monitor": a.monitor }));
            }
            ok(true)
        }
        // Failures seen by the overlay page, so they reach the log file (C9).
        "pageError" => {
            #[derive(Deserialize)]
            struct A {
                context: String,
                message: String,
            }
            let a: A = args(a)?;
            log::warn!("capture page [{}]: {}", a.context.chars().take(40).collect::<String>(), a.message.chars().take(500).collect::<String>());
            ok(true)
        }
        "cancel" => {
            let a: GenArg = args(a)?;
            end(app, a.gen, true);
            ok(true)
        }
        "dismiss" => {
            let a: DismissArgs = args(a)?;
            let t = Instant::now();
            dismiss(app, a.gen, a.restore_focus)?;
            log::info!("latency: capture key->overlay gone {:.0}ms", a.key_ms + t.elapsed().as_secs_f64() * 1000.0);
            ok(true)
        }
        "restore" => {
            let a: GenArg = args(a)?;
            restore(app, a.gen);
            ok(true)
        }
        // Rect-only fast path: crop the frozen bitmap in Rust.
        "output" => {
            let a: OutputArgs = args(a)?;
            let t = Instant::now();
            let (bitmap, src) = with_session(a.gen, |s| Ok((s.bitmap.clone(), s.view(a.monitor)?.src)))?;
            let bitmap = bitmap.ok_or_else(|| AppError::bad_args("no frame in this session"))?;
            let crop = frame::sel_to_src(src, a.rect)
                .ok_or_else(|| AppError::new("empty_selection", "Elegí un área antes de continuar."))?;
            dismiss(app, a.gen, a.action == output::Action::Copy)?;
            log::info!("latency: capture key->overlay gone {:.0}ms", a.key_ms + t.elapsed().as_secs_f64() * 1000.0);
            let bmp = tauri::async_runtime::spawn_blocking(move || bitmap.crop(crop.x, crop.y, crop.w, crop.h))
                .await
                .map_err(AppError::internal)?;
            output::deliver(app, a.gen, a.action, Arc::new(bmp), output::Timing { since: t, key_ms: a.key_ms }).await
        }
        // Optional "Copiar texto" (S5): read the selection's text offline and
        // copy it. The overlay stays up (busy) while the engine reads.
        "ocr" => {
            let a: OcrArgs = args(a)?;
            if !crate::settings::get(app).capture.ocr {
                return Err(AppError::new("ocr_off", "Activá «Copiar el texto de la captura» en Configuración."));
            }
            let (bitmap, src) = with_session(a.gen, |s| Ok((s.bitmap.clone(), s.view(a.monitor)?.src)))?;
            let bitmap = bitmap.ok_or_else(|| AppError::bad_args("no frame in this session"))?;
            let crop = frame::sel_to_src(src, a.rect)
                .ok_or_else(|| AppError::new("empty_selection", "Elegí un área antes de continuar."))?;
            // Pixelated text must not reach the clipboard: blank it before reading.
            let masks: Vec<Rect> = a
                .masks
                .iter()
                .filter_map(|m| frame::sel_to_src(src, *m))
                .map(|m| frame::relative_to(m, crop))
                .collect();
            let t = Instant::now();
            let read = tauri::async_runtime::spawn_blocking(move || {
                let mut part = bitmap.crop(crop.x, crop.y, crop.w, crop.h);
                frame::blank_rects(&mut part, &masks);
                ocr::recognize(&part)
            })
            .await
            .map_err(AppError::internal)?;
            let text = match read {
                Ok(text) => text,
                Err(ocr::OcrError::Unavailable) => {
                    return Err(AppError::new(
                        "ocr_unavailable",
                        "Windows no tiene un idioma para leer texto. Sumalo en Configuración de Windows › Hora e idioma.",
                    ))
                }
                Err(ocr::OcrError::Failed(e)) => {
                    log::warn!("capture ocr: {e}");
                    return Err(AppError::new("ocr_failed", "No se pudo leer el texto. Probá de nuevo."));
                }
            };
            log::info!(
                "capture ocr: {} chars from {}x{} in {} ms",
                text.chars().count(),
                crop.w,
                crop.h,
                t.elapsed().as_millis()
            );
            // Closed while reading (Escape): nothing to copy, nothing to say.
            with_session(a.gen, |_| Ok(()))?;
            if text.is_empty() {
                return ok(json!({ "status": "empty" }));
            }
            platform::clipboard_set_text(&text, false).map_err(|e| {
                log::error!("capture ocr copy: {e:#}");
                AppError::new("copy_failed", "No se pudo copiar el texto. Probá de nuevo.")
            })?;
            crate::toast::success(app, "Texto copiado");
            end(app, a.gen, true);
            ok(json!({ "status": "done" }))
        }
        "pickVideo" => {
            let a: VideoArgs = args(a)?;
            let m = with_session(a.gen, |s| Ok(s.view(a.monitor)?.monitor.clone()))?;
            let rect = if a.full_screen {
                m.rect
            } else {
                let r = a.rect.ok_or_else(|| AppError::bad_args("rect"))?;
                Rect::new(m.rect.x + r.x, m.rect.y + r.y, r.w, r.h)
                    .intersect(&m.rect)
                    .map(|r| r.even())
                    .filter(|r| r.w >= 16 && r.h >= 16)
                    .ok_or_else(|| {
                        AppError::new("area_too_small", "El área es muy chica. Arrastrá un recuadro más grande.")
                    })?
            };
            end(app, a.gen, true);
            let target = crate::recording::StartTarget { monitor_id: m.id.clone(), rect, full_screen: a.full_screen };
            log::info!("capture: recording target {:?} on {}", target.rect, m.name);
            let app = app.clone();
            std::thread::spawn(move || crate::recording::start_with(&app, target));
            ok(true)
        }
        _ => Err(AppError::unknown_method("capture", method)),
    }
}

/// `outputPixels`: the page flattened annotations into RGBA (`w`×`h`×4).
pub async fn rpc_bin(
    app: &AppHandle,
    _window: &WebviewWindow,
    method: &str,
    a: Value,
    body: Vec<u8>,
) -> AppResult<Value> {
    match method {
        "outputPixels" => {
            let t = Instant::now();
            let a: PixelsArgs = args(a)?;
            if a.w == 0 || a.h == 0 || body.len() != (a.w as usize) * (a.h as usize) * 4 {
                return Err(AppError::bad_args(format!("{} bytes for {}x{}", body.len(), a.w, a.h)));
            }
            with_session(a.gen, |_| Ok(()))?;
            let bmp = tauri::async_runtime::spawn_blocking(move || bitmap_from_rgba_owned(a.w, a.h, body))
                .await
                .map_err(AppError::internal)?;
            output::deliver(app, a.gen, a.action, Arc::new(bmp), output::Timing { since: t, key_ms: a.key_ms }).await
        }
        _ => Err(AppError::unknown_method("capture", method)),
    }
}

/// `http://ct.localhost/capture/frame/<index>?gen=<n>` → that view as PNG.
pub fn protocol(_app: &AppHandle, path: &str) -> Option<ProtoResponse> {
    let (index, gen) = frame::parse_frame_path(path)?;
    let (bitmap, src, slot, started) = {
        let g = SESSION.lock();
        let s = g.as_ref().filter(|s| s.gen == gen)?;
        let v = s.view(index).ok()?;
        (s.bitmap.clone()?, v.src, v.frame.clone(), s.started)
    };
    let t = Instant::now();
    let body = encoded(&slot, &bitmap, index, src)?.to_vec();
    log::info!(
        "latency: capture frame {index} waited {:.1}ms, served at {:.0}ms ({} KB)",
        t.elapsed().as_secs_f64() * 1000.0,
        started.elapsed().as_secs_f64() * 1000.0,
        body.len() / 1024
    );
    Some(ProtoResponse::new(body, "image/png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(windows: Vec<Rect>) -> Session {
        let mon = |index: usize, rect: Rect| MonitorInfo {
            id: format!("DISPLAY{}", index + 1),
            name: format!("Pantalla {}", index + 1),
            rect,
            work: rect,
            scale: 1.0,
            primary: index == 0,
            index,
        };
        let mons = vec![mon(0, Rect::new(0, 0, 1920, 1080)), mon(1, Rect::new(1920, 0, 2560, 1440))];
        let views = vec![
            View { src: Rect::new(0, 0, 1920, 1080), monitor: mons[0].clone(), frame: Default::default() },
            View { src: Rect::new(1920, 0, 2560, 1440), monitor: mons[1].clone(), frame: Default::default() },
        ];
        Session {
            gen: 7,
            kind: Kind::Image,
            bitmap: Some(Arc::new(Bitmap { w: 4480, h: 1440, bgra: Vec::new() })),
            views,
            focus: 0,
            started: Instant::now(),
            prev_focus: 0,
            source: None,
            visible_logged: false,
            windows,
        }
    }

    /// The `capture:begin` keys before window detection existed (47c24e8).
    const BEGIN_KEYS: [&str; 13] = [
        "cursor",
        "focused",
        "framePath",
        "gen",
        "image",
        "mode",
        "monitor",
        "monitorCount",
        "monitorName",
        "monitors",
        "primary",
        "scale",
        "sourceName",
    ];

    #[test]
    fn begin_payload_is_unchanged_while_window_detection_is_off() {
        let s = session(Vec::new());
        for v in &s.views {
            let p = begin_payload(&s, v, (100, 100));
            let mut keys: Vec<&str> = p.as_object().unwrap().keys().map(|k| k.as_str()).collect();
            keys.sort_unstable();
            assert_eq!(keys, BEGIN_KEYS);
        }
    }

    #[test]
    fn begin_payload_gives_each_monitor_its_windows_in_its_own_pixels() {
        let s = session(vec![Rect::new(1800, 200, 400, 300), Rect::new(100, 100, 400, 300)]);
        let left = begin_payload(&s, &s.views[0], (0, 0));
        let right = begin_payload(&s, &s.views[1], (0, 0));
        assert_eq!(
            left["windows"],
            json!([{ "x": 1800, "y": 200, "w": 120, "h": 300 }, { "x": 100, "y": 100, "w": 400, "h": 300 }])
        );
        assert_eq!(right["windows"], json!([{ "x": 0, "y": 200, "w": 280, "h": 300 }]));
    }

    #[test]
    fn owned_rgba_becomes_the_same_bitmap_as_a_copied_one() {
        let rgba: Vec<u8> = vec![10, 20, 30, 40, 50, 60, 70, 255, 1, 2, 3, 0, 200, 100, 0, 128];
        let copied = Bitmap::from_rgba(2, 2, &rgba);
        let owned = bitmap_from_rgba_owned(2, 2, rgba);
        assert_eq!((owned.w, owned.h), (2, 2));
        assert_eq!(owned.bgra, copied.bgra);
        assert_eq!(&owned.bgra[..4], &[30, 20, 10, 40]);
    }

    // The picker says on which side each screen is, so it needs their places.
    #[test]
    fn begin_payload_says_where_each_monitor_is() {
        let s = session(Vec::new());
        let p = begin_payload(&s, &s.views[0], (0, 0));
        assert_eq!(p["monitors"][1]["x"], 1920);
        assert_eq!(p["monitors"][1]["y"], 0);
    }

    // Hotkey with the cursor on screen 1, selection on screen 2, Save
    // cancelled: the keyboard went back to screen 1's empty overlay, so
    // Ctrl+C/S/P did nothing until the user clicked screen 2.
    #[test]
    fn claiming_a_monitor_gives_its_overlay_the_keyboard() {
        let mut s = session(Vec::new());
        assert_eq!(claim(&mut s, 1), vec![0]);
        assert_eq!(s.focus, 1);
    }

    #[test]
    fn a_claim_for_a_monitor_the_session_lacks_tells_every_view_and_keeps_the_focus() {
        let mut s = session(Vec::new());
        assert_eq!(claim(&mut s, 5), vec![0, 1]);
        assert_eq!(s.focus, 0);
    }

    #[test]
    fn the_monitor_under_the_cursor_goes_first_and_the_rest_keep_their_order() {
        let mut s = session(Vec::new());
        let third = MonitorInfo { index: 2, ..s.views[0].monitor.clone() };
        s.views.push(View { src: s.views[0].src, monitor: third, frame: Default::default() });
        let mut targets: Vec<(MonitorInfo, Value)> = s.views.iter().map(|v| (v.monitor.clone(), Value::Null)).collect();
        focus_first(&mut targets, 1);
        assert_eq!(targets.iter().map(|(m, _)| m.index).collect::<Vec<_>>(), vec![1, 0, 2]);
    }

    #[test]
    fn a_frame_is_encoded_once_and_served_from_its_slot() {
        let mut s = session(Vec::new());
        s.bitmap = Some(Arc::new(Bitmap { w: 4, h: 2, bgra: (0..32).collect() }));
        s.views[0].src = Rect::new(0, 0, 2, 2);
        s.views[1].src = Rect::new(2, 0, 2, 2);
        start_encoding(&s);
        let bitmap = s.bitmap.clone().unwrap();
        for v in &s.views {
            let first = encoded(&v.frame, &bitmap, v.monitor.index, v.src).unwrap();
            assert_eq!(first, frame::frame_png(&bitmap, v.src).unwrap());
            let again = encoded(&v.frame, &bitmap, v.monitor.index, v.src).unwrap();
            assert!(std::ptr::eq(first, again));
        }
    }

    #[test]
    fn the_hotkey_during_a_session_refocuses_says_it_is_busy_or_starts_over() {
        assert_eq!(while_running(false, true), Running::Refocus);
        assert_eq!(while_running(true, true), Running::Busy);
        assert_eq!(while_running(true, false), Running::Busy, "a Save dialog is open");
        assert_eq!(while_running(false, false), Running::Stale);
    }

    #[test]
    fn only_an_overlay_of_a_live_session_refuses_to_close() {
        assert!(guards_close("capture-1", true));
        assert!(!guards_close("capture-1", false), "idle: it closes and is built again");
        assert!(!guards_close("settings", true));
    }
}
