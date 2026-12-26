//! "Grabación hacia atrás": a background ffmpeg keeps the last N seconds of
//! the primary monitor in rolling 2 s MPEG-TS segments; the hotkey joins the
//! newest ones (stream copy) and opens the trimmer.
//!
//! Light on the machine: below-normal process priority, ≤ 30 fps, ≤ 1920 px
//! wide, fastest encoder preset (GPU when available), segments overwrite
//! themselves in a fixed ring on disk.

use parking_lot::Mutex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::args::Profile;
use super::audio;
use super::proc::Priority;
use super::ring::{self, SegFile};
use super::segment::{self, Event, Out, Route, Segment, Spec};
use super::{dxgi, finish, tools};
use crate::settings::Settings;

const SEG_SECS: u32 = 2;
const MAX_WIDTH: u32 = 1920;

/// The parts of the settings that require a restart when they change.
#[derive(Debug, Clone, PartialEq)]
struct Config {
    enabled: bool,
    duration_secs: u32,
    audio: String,
    mic: Option<String>,
    system: Option<String>,
    fps: u32,
    cursor: bool,
}

impl Config {
    fn from(s: &Settings) -> Config {
        Config {
            enabled: s.replay.enabled,
            duration_secs: s.replay.duration_secs.clamp(5, 600),
            audio: s.replay.audio.clone(),
            mic: s.capture.video_mic_device.clone(),
            system: s.capture.video_system_device.clone(),
            fps: s.capture.video_fps.min(30),
            cursor: s.capture.video_show_cursor,
        }
    }
}

struct Run {
    gen: u64,
    seg: Segment,
    config: Config,
    first_frame: Option<Instant>,
}

struct State {
    run: Option<Run>,
    gen: u64,
    error: Option<String>,
    failures: u32,
    /// Ticket of the retry planned last: an older one that wakes up does nothing.
    retry: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    run: None,
    gen: 0,
    error: None,
    failures: 0,
    retry: 0,
});

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayState {
    pub running: bool,
    pub buffered_secs: f64,
    pub error: Option<String>,
}

pub fn state() -> ReplayState {
    let st = STATE.lock();
    let (running, buffered) = match &st.run {
        Some(r) => (
            r.first_frame.is_some(),
            r.first_frame
                .map(|t| t.elapsed().as_secs_f64().min(r.config.duration_secs as f64))
                .unwrap_or(0.0),
        ),
        None => (false, 0.0),
    };
    ReplayState {
        running,
        buffered_secs: buffered,
        error: st.error.clone(),
    }
}

fn ring_dir(app: &AppHandle) -> PathBuf {
    crate::paths::replay_work_dir(app)
}

/// Delete every `replay_*` segment in `dir` (the ring holds screen content;
/// it must not outlive the feature being on).
fn clear_dir(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("replay_") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn clear_ring(app: &AppHandle) {
    clear_dir(&ring_dir(app));
}

/// App exit: stop the background capture and wipe the ring so no screen
/// content stays on disk after Lightsper is closed.
pub fn on_exit(app: &AppHandle) {
    let _g = CTL.lock();
    let taken = STATE.lock().run.take();
    if let Some(r) = taken {
        let _ = r.seg.stop_and_wait();
    }
    clear_ring(app);
}

/// Segment files of the ring with their current size and mtime. Uses
/// `fs::metadata(path)`: on Windows `DirEntry::metadata` returns the size
/// cached by the directory listing, which lags behind a file ffmpeg is still
/// writing (the newest segment would look shorter than it is).
fn scan_ring(dir: &Path) -> Vec<SegFile> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("replay_"))
                .filter_map(|e| {
                    let m = std::fs::metadata(e.path()).ok()?;
                    let mtime = m
                        .modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_millis() as i64;
                    Some(SegFile {
                        name: e.file_name().to_string_lossy().to_string(),
                        mtime_ms: mtime,
                        size: m.len(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Copy the ring segments `names` into `dst`; any failure aborts, because a
/// silently dropped segment leaves a hole in the middle of the saved video.
fn copy_segments(src: &Path, dst: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    names
        .iter()
        .map(|n| {
            let to = dst.join(n);
            std::fs::copy(src.join(n), &to)
                .map(|_| to)
                .map_err(|e| format!("{n}: {e}"))
        })
        .collect()
}

/// What the save hotkey says while the buffer is not producing frames: the
/// stored error when there is one, else the "still starting" hint.
fn not_running_message(error: Option<&str>) -> String {
    error.map(str::to_string).unwrap_or_else(|| {
        "La grabación hacia atrás todavía está arrancando. Probá en unos segundos.".into()
    })
}

/// Serializes start/stop so two quick settings changes never run two buffers.
static CTL: Mutex<()> = Mutex::new(());

/// Start, stop or restart to match the current settings (in the background).
pub fn sync(app: &AppHandle) {
    let app = app.clone();
    std::thread::Builder::new()
        .name("rec-replay-ctl".into())
        .spawn(move || {
            let _g = CTL.lock();
            // Read the settings now, not when the change was queued.
            let want = Config::from(&crate::settings::get(&app));
            let current = STATE.lock().run.as_ref().map(|r| r.config.clone());
            if current.is_none() && !want.enabled {
                // Off: leftovers of an earlier run must not stay on disk.
                clear_ring(&app);
                return;
            }
            if current.as_ref() == Some(&want) {
                return;
            }
            let taken = STATE.lock().run.take();
            if let Some(r) = taken {
                let _ = r.seg.stop_and_wait();
                crate::status::set_replay(&app, false);
            }
            if want.enabled {
                start(&app, want);
            } else {
                clear_ring(&app);
            }
        })
        .ok();
}

/// Why the buffer cannot start, shown in Settings instead of a silent wait.
fn start_blocker(tools_ready: bool, has_monitor: bool) -> Option<&'static str> {
    if !tools_ready {
        Some("Falta preparar el video: tocá «Preparar video» en Codificación, más arriba.")
    } else if !has_monitor {
        Some("No se encontró el monitor principal.")
    } else {
        None
    }
}

fn start(app: &AppHandle, cfg: Config) {
    let tools = tools::get();
    let mon = crate::platform::primary_monitor();
    if let Some(why) = start_blocker(tools.is_some(), mon.is_some()) {
        if retried_by_time(tools.is_some(), mon.is_some()) {
            // No monitor, as after a display change: count it and keep trying.
            let (wait, ticket) = note_failure(&mut STATE.lock(), Some(why));
            retry_later(app, wait, ticket);
        } else {
            STATE.lock().error = Some(why.into());
        }
        return;
    }
    let (Some(tools), Some(mon)) = (tools, mon) else { return };
    clear_ring(app);
    let rect = mon.rect.even();
    let (w, h) = (rect.w as u32, rect.h as u32);
    let out = if w > MAX_WIDTH {
        (
            MAX_WIDTH,
            ((h as u64 * MAX_WIDTH as u64 / w as u64) as u32) & !1,
        )
    } else {
        (w, h)
    };
    let outputs = super::dxgi_outputs();
    let found = dxgi::find_output(&outputs, &mon.id);
    let dda = found.map(|o| (o.adapter, o.output, o.rect));
    let native = found.and_then(|o| super::encoder::for_vendor(o.vendor));
    let attempts = segment::attempts(dda, rect, out, cfg.fps, cfg.cursor, &Route::new(tools.encoder, native));
    let wrap = ring::wrap_for(cfg.duration_secs, SEG_SECS);
    let spec = Spec {
        ffmpeg: tools.ffmpeg.clone(),
        attempts,
        audio: audio::sources(&cfg.audio, cfg.mic.clone(), cfg.system.clone()),
        profile: Profile::Replay,
        priority: Priority::Low,
        out: Out::Ring {
            pattern: ring_dir(app).join("replay_%03d.ts"),
            seg_secs: SEG_SECS,
            wrap,
        },
        mic_tee: None,
        on_audio_error: None,
    };
    let mut st = STATE.lock();
    st.gen += 1;
    let gen = st.gen;
    let app2 = app.clone();
    let seg = Segment::start(spec, move |ev| on_event(&app2, gen, ev));
    st.run = Some(Run {
        gen,
        seg,
        config: cfg,
        first_frame: None,
    });
    log::info!(
        "replay buffer starting ({} s, {}x{})",
        wrap.saturating_sub(2) * SEG_SECS,
        out.0,
        out.1
    );
}

/// How long to wait before the next start, from the failures in a row: quick
/// at first, as it always was, then slow. It never gives up: sleep, a locked
/// session or a display change can keep the buffer down for a long time.
fn retry_wait(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0..=3 => 5 * failures as u64,
        4 => 60,
        5 => 5 * 60,
        _ => 15 * 60,
    })
}

/// What Settings and the save hotkey say after that many failures in a row.
/// The last one stays true while the slow retries go on.
fn failure_message(failures: u32) -> &'static str {
    match failures {
        0..=3 => "La grabación hacia atrás se detuvo. Reintentando…",
        4 | 5 => "La grabación hacia atrás se detuvo. Vuelve a intentar sola en unos minutos.",
        _ => "No se pudo mantener la grabación hacia atrás. Revisá la configuración de video.",
    }
}

/// Whether a start that could not begin is tried again by time: a missing
/// monitor comes back by itself (a display change), the video tools wait for
/// the user.
fn retried_by_time(tools_ready: bool, has_monitor: bool) -> bool {
    tools_ready && !has_monitor
}

/// One more failure in a row: store what to show and plan the retry. Returns
/// the wait and the ticket of this retry, which replaces the one planned
/// before it. `own` is a message that says more than the usual one.
fn note_failure(st: &mut State, own: Option<&str>) -> (Duration, u64) {
    st.failures = st.failures.saturating_add(1);
    st.retry += 1;
    st.error = Some(own.unwrap_or(failure_message(st.failures)).to_string());
    (retry_wait(st.failures), st.retry)
}

/// Only the retry planned last may act: an older one that wakes up finds a
/// newer ticket and does nothing, so two chains of retries never run at once.
fn retry_is_current(st: &State, ticket: u64) -> bool {
    st.retry == ticket
}

/// Try again after `wait`, unless a later failure planned its own retry. A
/// retry is a `sync`: it reads the settings then, so it does nothing with the
/// option off or with a buffer already running.
fn retry_later(app: &AppHandle, wait: Duration, ticket: u64) {
    log::info!("replay buffer: next try in {} s", wait.as_secs());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        if retry_is_current(&STATE.lock(), ticket) {
            sync(&app);
        }
    });
}

fn on_event(app: &AppHandle, gen: u64, ev: Event) {
    match ev {
        Event::FirstFrame { at, .. } => {
            let mut st = STATE.lock();
            if let Some(r) = st.run.as_mut().filter(|r| r.gen == gen) {
                r.first_frame = Some(at);
                st.error = None;
                st.failures = 0;
                drop(st);
                crate::status::set_replay(app, true);
            }
        }
        Event::Ended(o) => {
            let mut st = STATE.lock();
            if st.run.as_ref().map(|r| r.gen) != Some(gen) || o.requested {
                return;
            }
            st.run = None;
            let (wait, ticket) = note_failure(&mut st, None);
            drop(st);
            log::error!("replay buffer ended: {}", o.error.unwrap_or_default());
            crate::status::set_replay(app, false);
            // Quick retries first, then slow ones for as long as the option is on.
            retry_later(app, wait, ticket);
        }
    }
}

/// Hotkey: save the last N seconds and open the trimmer.
pub fn save(app: &AppHandle) {
    let t0 = Instant::now();
    let s = crate::settings::get(app);
    if !s.replay.enabled {
        crate::toast::error(
            app,
            "Activá la grabación hacia atrás en Configuración › Capturas y video.",
        );
        return;
    }
    let Some(tools) = tools::get() else {
        super::tools_not_ready_toast(app);
        return;
    };
    // The buffer keeps the sound it was started with, whatever the settings
    // say by now.
    let (sound, stored_error) = {
        let st = STATE.lock();
        let run = st.run.as_ref().filter(|r| r.first_frame.is_some());
        (run.map(|r| r.config.audio.clone()), st.error.clone())
    };
    let Some(sound) = sound else {
        crate::toast::error(app, &not_running_message(stored_error.as_deref()));
        return;
    };
    if let Err(e) = crate::busy::ensure_not_installing() {
        crate::toast::error(app, &e.message);
        return;
    }
    crate::toast::show(app, "Guardando lo último…", crate::toast::Kind::Info);
    let voice_only = audio::voice_only(&audio::sources(&sound, None, None));
    let export = crate::busy::export_guard();
    let app = app.clone();
    let want_ms = s.replay.duration_secs.clamp(5, 600) as i64 * 1000;
    std::thread::Builder::new()
        .name("rec-replay-save".into())
        .spawn(move || {
            let dir = ring_dir(&app);
            let files = scan_ring(&dir);
            let names = ring::select(&files, crate::db::now_ms(), SEG_SECS as i64 * 1000, want_ms);
            if names.is_empty() {
                crate::toast::error(&app, "Todavía no hay nada grabado para guardar.");
                return;
            }
            // Copy first: ffmpeg keeps overwriting the ring while we join.
            let snap = crate::paths::temp_dir(&app)
                .join(format!("replay-{}", uuid::Uuid::new_v4().simple()));
            let _ = std::fs::create_dir_all(&snap);
            let copies = match copy_segments(&dir, &snap, &names) {
                Ok(c) => c,
                Err(e) => {
                    log::error!("replay save: could not copy a ring segment: {e}");
                    let _ = std::fs::remove_dir_all(&snap);
                    crate::toast::error(&app, "No se pudo guardar la repetición. Probá de nuevo.");
                    return;
                }
            };
            let folder = s
                .replay
                .folder
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| crate::paths::videos_dir(&app).join("Repeticiones"));
            let _ = std::fs::create_dir_all(&folder);
            let out = finish::unique(
                &folder.join(format!("Repetición {}.mp4", crate::paths::file_stamp())),
            );
            let r = finish::concat(&tools.ffmpeg, &snap, &copies, &out);
            let _ = std::fs::remove_dir_all(&snap);
            if let Err(e) = r {
                log::error!("replay save: {e}");
                crate::toast::error(&app, "No se pudo guardar la repetición. Probá de nuevo.");
                return;
            }
            log::info!(
                "latency: replay save (hotkey → file ready) {} ms, {} segment(s)",
                t0.elapsed().as_millis(),
                copies.len()
            );
            drop(export);
            super::trim::open(&app, out.clone());
            let info = super::trim::probe_path(&tools.ffprobe, &out).unwrap_or_default();
            finish::add_to_history(
                &app,
                &tools.ffmpeg,
                &out,
                (info.width, info.height),
                info.duration_ms,
                info.has_audio,
                voice_only,
            );
        })
        .ok();
}

#[cfg(test)]
mod start_tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ct-replay-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clear_dir_removes_only_ring_segments() {
        let d = tmp("clear");
        std::fs::write(d.join("replay_000.ts"), b"x").unwrap();
        std::fs::write(d.join("replay_007.ts"), b"x").unwrap();
        std::fs::write(d.join("keep.txt"), b"x").unwrap();
        clear_dir(&d);
        assert!(!d.join("replay_000.ts").exists());
        assert!(!d.join("replay_007.ts").exists());
        assert!(d.join("keep.txt").exists());
        clear_dir(&d.join("missing")); // no panic
    }

    #[test]
    fn scan_ring_reports_current_sizes() {
        let d = tmp("scan");
        std::fs::write(d.join("replay_001.ts"), vec![0u8; 1234]).unwrap();
        std::fs::write(d.join("other.bin"), b"x").unwrap();
        let files = scan_ring(&d);
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].name.as_str(), files[0].size), ("replay_001.ts", 1234));
    }

    #[test]
    fn a_failed_ring_copy_aborts_the_save() {
        let (src, dst) = (tmp("src"), tmp("dst"));
        std::fs::write(src.join("replay_000.ts"), b"a").unwrap();
        let names = vec!["replay_000.ts".to_string(), "replay_001.ts".to_string()];
        let err = copy_segments(&src, &dst, &names).unwrap_err();
        assert!(err.contains("replay_001.ts"));
        std::fs::write(src.join("replay_001.ts"), b"b").unwrap();
        assert_eq!(copy_segments(&src, &dst, &names).unwrap().len(), 2);
    }

    #[test]
    fn hotkey_shows_the_stored_error_when_the_buffer_gave_up() {
        assert!(not_running_message(None).contains("arrancando"));
        assert_eq!(not_running_message(Some("No se pudo mantener")), "No se pudo mantener");
    }

    #[test]
    fn says_why_the_buffer_cannot_start() {
        assert_eq!(start_blocker(true, true), None);
        assert!(start_blocker(false, true).unwrap().contains("Preparar video"));
        assert!(start_blocker(true, false).unwrap().contains("monitor"));
    }

    fn idle() -> State {
        State { run: None, gen: 0, error: None, failures: 0, retry: 0 }
    }

    /// S5: the first three retries keep the pace they always had.
    #[test]
    fn the_quick_retries_wait_as_they_always_did() {
        assert_eq!([1, 2, 3].map(retry_wait), [5, 10, 15].map(Duration::from_secs));
    }

    /// S5: after them it slows down, and it never stops.
    #[test]
    fn after_the_quick_retries_it_slows_down_and_never_gives_up() {
        assert_eq!([4, 5, 6, 7, 500, u32::MAX].map(retry_wait), [60, 300, 900, 900, 900, 900].map(Duration::from_secs));
    }

    #[test]
    fn the_message_follows_the_failures_in_a_row() {
        for n in 1..=3 {
            assert_eq!(failure_message(n), "La grabación hacia atrás se detuvo. Reintentando…");
        }
        for n in 4..=5 {
            assert_eq!(failure_message(n), "La grabación hacia atrás se detuvo. Vuelve a intentar sola en unos minutos.");
        }
        for n in [6, 7, 1000] {
            assert_eq!(failure_message(n), "No se pudo mantener la grabación hacia atrás. Revisá la configuración de video.");
        }
    }

    #[test]
    fn each_failure_counts_says_so_and_plans_its_retry() {
        let mut st = idle();
        assert_eq!(note_failure(&mut st, None), (Duration::from_secs(5), 1));
        assert_eq!((st.failures, st.error.as_deref()), (1, Some(failure_message(1))));
        for _ in 0..3 {
            note_failure(&mut st, None);
        }
        assert_eq!((st.failures, st.error.as_deref()), (4, Some(failure_message(4))));
        assert_eq!(note_failure(&mut st, None), (Duration::from_secs(300), 5));
    }

    /// Only the retry planned last may act, so two chains never run at once.
    #[test]
    fn only_the_retry_planned_last_may_act() {
        let mut st = idle();
        let (_, first) = note_failure(&mut st, None);
        assert!(retry_is_current(&st, first));
        let (_, second) = note_failure(&mut st, Some("No se encontró el monitor principal."));
        assert!(!retry_is_current(&st, first));
        assert!(retry_is_current(&st, second));
    }

    /// A display change: the monitor comes back by itself.
    #[test]
    fn a_missing_monitor_keeps_its_own_message_and_is_retried_like_the_rest() {
        let mut st = idle();
        let why = start_blocker(true, false).unwrap();
        assert!(retried_by_time(true, false));
        assert_eq!(note_failure(&mut st, Some(why)), (Duration::from_secs(5), 1));
        assert_eq!(st.error.as_deref(), Some(why));
    }

    #[test]
    fn missing_video_tools_wait_for_the_user() {
        assert!(!retried_by_time(false, true));
        assert!(!retried_by_time(false, false));
        assert!(!retried_by_time(true, true));
    }

    /// The save hotkey shows the stored message in a toast of two lines.
    #[test]
    fn the_new_message_fits_a_toast() {
        assert!(failure_message(4).chars().count() <= 90);
    }
}
