//! Screen recording (S7), video trimming and the replay buffer (S8).
//!
//! Layout:
//! - `tools`    ffmpeg download/verify + encoder probe (background, at init)
//! - `session`  one recording: segments, controls, double Escape, stop
//! - `segment`  one ffmpeg capture process + audio feeds + fallbacks
//! - `audio`    cpal → named pipe → ffmpeg, A/V gate and silence padding
//! - `finish`   concat → clipboard → history → transcript; recovery
//! - `replay`   "Grabación hacia atrás" ring buffer
//! - `trim`     trimmer window and cuts
//! - `ui`       `recbar` / `recframe` windows
//! - `clicks`   optional click rings in the video (off by default)
//! - `gif`      optional "Copiar como GIF" from the trimmer (off by default)
//! - pure, unit-tested rules: `args`, `encoder`, `dxgi`, `logic`, `manifest`, `ring`, `trim_plan`

mod args;
mod audio;
mod clicks;
mod dxgi;
mod encoder;
mod finish;
mod gif;
mod logic;
mod manifest;
mod pipe;
mod proc;
mod replay;
mod ring;
mod segment;
mod session;
pub(crate) mod tools;
mod transcript;
mod trim;
mod trim_plan;
mod ui;

/// Files to copy for a video: the video, plus its transcript (`.md` next to
/// it) when "incluir al copiar" is on and the file exists.
pub fn video_clipboard_files(app: &tauri::AppHandle, video: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = vec![video.to_path_buf()];
    let md = transcript::md_path(video);
    if crate::settings::get(app).clipboard.include_transcript_on_copy && md.is_file() {
        files.push(md);
    }
    files
}

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::{AppHandle, WebviewWindow};

use crate::error::{args as parse_args, ok, AppError, AppResult};
use crate::platform::Rect;

/// What to record, chosen in the capture overlay (video mode).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartTarget {
    /// `MonitorInfo.id` of the monitor that contains the area.
    pub monitor_id: String,
    /// Physical px, virtual-desktop coordinates. Full monitor = monitor rect.
    pub rect: Rect,
    pub full_screen: bool,
}

// ------------------------------------------------------------ DXGI cache ----

static DXGI: Mutex<Option<Vec<dxgi::DxgiOutput>>> = Mutex::new(None);

/// DXGI outputs, enumerated at prewarm and refreshed when a monitor is missing
/// or was moved/resized (rearranged displays).
fn dxgi_outputs() -> Vec<dxgi::DxgiOutput> {
    if let Some(v) = DXGI.lock().clone() {
        let monitors: Vec<(String, crate::platform::Rect)> = crate::platform::monitors()
            .into_iter()
            .map(|m| (m.id, m.rect))
            .collect();
        if dxgi::cache_is_current(&v, &monitors) {
            return v;
        }
    }
    let v = dxgi::enumerate();
    *DXGI.lock() = Some(v.clone());
    v
}

/// The encoders a recording may start with: one per GPU that drives a screen.
fn screen_encoders() -> Vec<encoder::Encoder> {
    let mut v = Vec::new();
    for e in dxgi_outputs().iter().filter_map(|o| encoder::for_vendor(o.vendor)) {
        if !v.contains(&e) {
            v.push(e);
        }
    }
    v
}

/// Leaves the capture overlay its first moments alone.
const WARM_AFTER: std::time::Duration = std::time::Duration::from_millis(300);

// -------------------------------------------------------------- lifecycle ----

pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    tools::ensure(app);
    watch_settings(app);
    // A crash mid-recording leaves its segments behind: tell the user once.
    let app = app.clone();
    std::thread::Builder::new()
        .name("rec-pending".into())
        .spawn(move || {
            let n = manifest::pending(&crate::paths::recordings_work_dir(&app), None).len();
            if n > 0 {
                std::thread::sleep(std::time::Duration::from_secs(3));
                crate::toast::show(
                    &app,
                    "Quedó un video sin guardar. Recuperalo en Configuración › Historial › Capturas y videos.",
                    crate::toast::Kind::Info,
                );
            }
        })
        .ok();
    Ok(())
}

/// Create hidden recording bar/frame windows; start the replay buffer if enabled.
pub fn prewarm(app: &AppHandle) {
    prewarm_windows(app);
    warm_devices(app);
    std::thread::Builder::new()
        .name("rec-dxgi-warm".into())
        .spawn(|| {
            let v = dxgi::enumerate();
            *DXGI.lock() = Some(v);
        })
        .ok();
    // The replay buffer starts when ffmpeg is ready (see `on_tools_ready`).
    if tools::get().is_some() {
        replay::sync(app);
    }
}

/// The bar, the frame and the optional click rings, unless the level builds
/// them on use (a recording builds whichever is missing when it starts).
pub fn prewarm_windows(app: &AppHandle) {
    if !crate::power::preloads(crate::power::level(), ui::BAR) {
        return;
    }
    ui::prewarm(app);
    // Optional click rings: their overlay exists only while the option is on.
    clicks::sync(app);
}

fn warm_devices(app: &AppHandle) {
    let s = crate::settings::get(app);
    let mut list = audio::sources(
        "both",
        s.capture.video_mic_device.clone(),
        s.capture.video_system_device.clone(),
    );
    if s.capture.video_mic_device.is_some() || s.capture.video_system_device.is_some() {
        list.extend(audio::sources("both", None, None));
    }
    audio::warm(list);
}

fn on_tools_ready(app: &AppHandle) {
    replay::sync(app);
}

fn watch_settings(app: &AppHandle) {
    let mut rx = crate::settings::subscribe(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut prev = rx.borrow().clone();
        while rx.changed().await.is_ok() {
            let next = rx.borrow().clone();
            if next.replay != prev.replay || next.capture != prev.capture {
                if next.capture.video_mic_device != prev.capture.video_mic_device
                    || next.capture.video_system_device != prev.capture.video_system_device
                {
                    warm_devices(&app);
                }
                if next.capture.video_click_highlight != prev.capture.video_click_highlight {
                    // Building the overlay waits on the main thread: not here.
                    let app = app.clone();
                    std::thread::spawn(move || clicks::sync(&app));
                }
                replay::sync(&app);
            }
            prev = next;
        }
    });
}

fn tools_not_ready_toast(app: &AppHandle) {
    let st = tools::status();
    let text = match (st.downloading, st.progress, &st.error) {
        (true, Some(p), _) => format!("Preparando el grabador de video… {} %", (p * 100.0).round()),
        (_, _, Some(_)) => "No se pudo preparar el grabador de video. Reintentá desde Configuración › Capturas y video.".to_string(),
        _ => "Preparando el grabador de video… probá en unos segundos.".to_string(),
    };
    if st.error.is_some() {
        crate::toast::error(app, &text);
        tools::install(app);
    } else {
        crate::toast::show(app, &text, crate::toast::Kind::Info);
    }
}

// ------------------------------------------------------------- public API ----

/// Global hotkey: stop and save when recording, otherwise open the area picker.
pub fn toggle(app: &AppHandle) {
    let st = session::state();
    match st.phase {
        session::Phase::Recording | session::Phase::Paused | session::Phase::Starting => {
            session::stop(app)
        }
        session::Phase::Finishing => {
            crate::toast::show(app, "Terminando de guardar el video…", crate::toast::Kind::Info)
        }
        session::Phase::Idle => {
            if tools::get().is_none() {
                tools_not_ready_toast(app);
                return;
            }
            crate::capture::start(app, crate::capture::CaptureMode::Video);
            // The bar and frame are built on use: start loading them while the
            // area is being chosen, after the overlay is on screen. ffmpeg too.
            let h = app.clone();
            std::thread::spawn(move || {
                ui::prewarm(&h);
                std::thread::sleep(WARM_AFTER);
                tools::warm(&screen_encoders());
            });
        }
    }
}

/// Called by the capture overlay when the user released the selection.
pub fn start_with(app: &AppHandle, target: StartTarget) {
    session::start_with(app, target);
}

/// App exit: stop the replay buffer and delete its ring from disk.
pub fn on_exit(app: &AppHandle) {
    replay::on_exit(app);
}

/// Replay-buffer hotkey: save the last N seconds and open the trimmer.
pub fn replay_save(app: &AppHandle) {
    replay::save(app);
}

/// Open the trimmer for a video file.
pub fn open_trimmer(app: &AppHandle, path: PathBuf) {
    trim::open(app, path);
}

/// A screen recording is running (including paused/finishing).
pub fn is_busy(_app: &AppHandle) -> bool {
    running()
}

/// The same, for callers without an app handle.
pub fn running() -> bool {
    session::is_busy()
}

// -------------------------------------------------------------------- RPC ----

#[derive(Deserialize)]
struct PathArg {
    path: PathBuf,
}

#[derive(Deserialize)]
struct IdArg {
    id: String,
}

pub async fn rpc(
    app: &AppHandle,
    _window: &WebviewWindow,
    method: &str,
    a: Value,
) -> AppResult<Value> {
    match method {
        "toggle" => {
            let app = app.clone();
            std::thread::spawn(move || toggle(&app));
            ok(true)
        }
        "startWith" => {
            let t: StartTarget = parse_args(a)?;
            let app = app.clone();
            std::thread::spawn(move || start_with(&app, t));
            ok(true)
        }
        "pause" => {
            session::pause(app);
            ok(true)
        }
        "resume" => {
            session::resume(app);
            ok(true)
        }
        "stop" => {
            session::stop(app);
            ok(true)
        }
        "cancel" => {
            session::cancel(app);
            ok(true)
        }
        "snapshot" => {
            session::snapshot(app);
            ok(true)
        }
        "setDrawMode" => {
            #[derive(Deserialize)]
            struct A {
                on: bool,
            }
            let x: A = parse_args(a)?;
            session::set_draw(app, x.on);
            ok(true)
        }
        "moveArea" => {
            #[derive(Deserialize)]
            struct A {
                rect: Rect,
            }
            let x: A = parse_args(a)?;
            session::move_area(app, x.rect);
            ok(true)
        }
        "state" => ok(session::state()),
        "pendingList" => {
            let root = crate::paths::recordings_work_dir(app);
            let active = session::active_id();
            ok(tauri::async_runtime::spawn_blocking(move || {
                manifest::pending(&root, active.as_deref())
            })
            .await
            .unwrap_or_default())
        }
        "recover" => {
            let x: IdArg = parse_args(a)?;
            check_id(&x.id)?;
            let app2 = app.clone();
            let path = tauri::async_runtime::spawn_blocking(move || finish::recover(&app2, &x.id))
                .await
                .map_err(AppError::internal)?
                .map_err(|e| AppError::new("recover_failed", e))?;
            finish::copy_video(app, &path);
            ok(json!({ "path": path }))
        }
        "discard" => {
            let x: IdArg = parse_args(a)?;
            check_id(&x.id)?;
            if session::active_id().as_deref() == Some(x.id.as_str()) {
                return Err(AppError::new(
                    "busy_recording",
                    "Ese video se está grabando ahora.",
                ));
            }
            session::remove_dir(&crate::paths::recordings_work_dir(app).join(&x.id));
            ok(true)
        }
        "openTrimmer" => {
            let x: PathArg = parse_args(a)?;
            trim::open(app, x.path);
            ok(true)
        }
        "trim" => {
            #[derive(Deserialize)]
            struct A {
                path: PathBuf,
                start: f64,
                end: f64,
                #[serde(default)]
                mute: bool,
            }
            let x: A = parse_args(a)?;
            let out = trim::trim(app, x.path, x.start, x.end, x.mute).await?;
            ok(json!({ "path": out }))
        }
        "probe" => {
            let x: PathArg = parse_args(a)?;
            ok(trim::probe(x.path).await?)
        }
        // Optional "Copiar como GIF" (refused while that option is off).
        "gifCopy" => {
            #[derive(Deserialize)]
            struct A {
                path: PathBuf,
                start: f64,
                end: f64,
            }
            let x: A = parse_args(a)?;
            let out = gif::copy(app, x.path, x.start, x.end).await?;
            ok(json!({ "path": out }))
        }
        "replaySave" => {
            let app = app.clone();
            std::thread::spawn(move || replay::save(&app));
            ok(true)
        }
        "replayState" => ok(replay::state()),
        "toolStatus" => ok(tools::status()),
        "installTools" => {
            tools::install(app);
            ok(true)
        }
        // ---- module-internal (src/recbar, src/recframe) ----
        "frameInfo" => ok(ui::frame_info()),
        "micLevel" => ok(audio::mic_level()),
        "frameInteract" => {
            #[derive(Deserialize)]
            struct A {
                active: bool,
            }
            let x: A = parse_args(a)?;
            ui::set_dragging(app, x.active);
            ok(true)
        }
        "barDrag" => {
            #[derive(Deserialize)]
            struct A {
                phase: String,
            }
            let x: A = parse_args(a)?;
            ui::bar_drag(app, &x.phase);
            ok(true)
        }
        "barSize" => {
            #[derive(Deserialize)]
            struct A {
                width: f64,
                height: f64,
            }
            let x: A = parse_args(a)?;
            ui::set_bar_size(app, x.width, x.height);
            ok(true)
        }
        _ => Err(AppError::unknown_method("recording", method)),
    }
}

/// Pending-video ids are folder names: never let one escape the work dir.
fn check_id(id: &str) -> AppResult<()> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AppError::bad_args("invalid id"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_cannot_traverse() {
        assert!(super::check_id("a1b2c3").is_ok());
        assert!(super::check_id("..").is_err());
        assert!(super::check_id(r"..\x").is_err());
        assert!(super::check_id("").is_err());
    }
}
