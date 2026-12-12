//! A screen recording: segments (pause/resume and move/resize start a new
//! one), controls, double Escape, and the fast stop → "Video copiado para
//! pegar" path.

use parking_lot::Mutex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use super::args::Profile;
use super::audio::{self, Kind, WavTee};
use super::logic::{clamp_area, EscDetector, EscOutcome, ESC_WINDOW_MS};
use super::manifest::{segment_name, Manifest};
use super::proc::Priority;
use super::segment::{self, Event, Out, Outcome, Segment, Spec};
use super::{dxgi, finish, tools, ui, StartTarget};
use crate::platform::{self, MonitorInfo, Rect};

pub const EVENT_STATE: &str = "recording:state";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Idle,
    Starting,
    Recording,
    Paused,
    Finishing,
}

/// `RecordingState` (src/shared/types.ts) plus `ticking`: the clock runs
/// (a segment is producing frames).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub phase: Phase,
    pub elapsed_ms: u64,
    pub draw_mode: bool,
    pub rect: Option<Rect>,
    pub monitor_id: Option<String>,
    pub esc_armed: bool,
    pub ticking: bool,
    pub full_screen: bool,
}

pub(super) struct Session {
    pub app: AppHandle,
    pub id: String,
    pub dir: PathBuf,
    pub monitor: MonitorInfo,
    pub full_screen: bool,
    pub rect: Rect,
    pub out_size: (u32, u32),
    pub fps: u32,
    pub cursor: bool,
    pub audio: Vec<(Kind, Option<String>)>,
    pub phase: Phase,
    pub accumulated_ms: u64,
    pub seg_started: Option<Instant>,
    pub seg_index: u32,
    pub manifest: Manifest,
    pub current: Option<Segment>,
    pub closing: Vec<JoinHandle<Outcome>>,
    pub draw_mode: bool,
    pub esc: EscDetector,
    pub dda: Option<(u32, u32, Rect)>,
    /// Hardware encoder of the GPU that drives the monitor (pairs with DXGI).
    pub native: Option<super::encoder::Encoder>,
    pub prefer_gdi: bool,
    pub mic_tee: Option<WavTee>,
    pub mic_wav: Option<PathBuf>,
    pub requested_at: Instant,
    pub first_frame_logged: bool,
    /// Segment indexes that produced at least one frame.
    pub started: Vec<u32>,
    /// Encoder for the next segments: the probed one until it fails in this
    /// session; later segments then keep the one that worked.
    pub encoder: super::encoder::Encoder,
    /// Segments before the encoder switch used another encoder.
    pub mixed_encoders: bool,
    pub audio_warned: Arc<std::sync::atomic::AtomicBool>,
}

pub(super) static REC: Mutex<Option<Session>> = Mutex::new(None);

pub fn is_busy() -> bool {
    REC.lock()
        .as_ref()
        .map(|s| s.phase != Phase::Idle)
        .unwrap_or(false)
}

pub fn active_id() -> Option<String> {
    REC.lock().as_ref().map(|s| s.id.clone())
}

fn now_ms() -> u64 {
    crate::db::now_ms() as u64
}

impl Session {
    fn elapsed_ms(&self) -> u64 {
        self.accumulated_ms
            + self
                .seg_started
                .map(|t| t.elapsed().as_millis() as u64)
                .unwrap_or(0)
    }

    fn state(&self) -> State {
        State {
            phase: self.phase,
            elapsed_ms: self.elapsed_ms(),
            draw_mode: self.draw_mode,
            rect: Some(self.rect),
            monitor_id: Some(self.monitor.id.clone()),
            esc_armed: self.esc.armed(now_ms()),
            ticking: self.seg_started.is_some() && self.phase == Phase::Recording,
            full_screen: self.full_screen,
        }
    }

    fn emit(&self) {
        let _ = self.app.emit(EVENT_STATE, self.state());
    }

    /// Bank the running segment's time.
    fn bank_time(&mut self) {
        if let Some(t) = self.seg_started.take() {
            self.accumulated_ms += t.elapsed().as_millis() as u64;
        }
    }

    /// Stop the current segment in the background (pause / move).
    fn retire_current(&mut self) {
        self.bank_time();
        if let Some(seg) = self.current.take() {
            seg.request_stop();
            if let Ok(h) = std::thread::Builder::new()
                .name("rec-seg-stop".into())
                .spawn(move || seg.stop_and_wait())
            {
                self.closing.push(h);
            }
        }
    }

    /// Start the next segment with the current area.
    fn begin_segment(&mut self) -> Result<(), String> {
        let tools = tools::get().ok_or("El grabador de video todavía no está listo.")?;
        let path = self.dir.join(segment_name(self.seg_index));
        let rect = self.rect.even();
        let attempts = segment::attempts_with(
            self.dda,
            self.native,
            rect,
            self.out_size,
            self.fps,
            self.cursor,
            self.encoder,
            self.prefer_gdi,
        );
        let app_err = self.app.clone();
        let warned = self.audio_warned.clone();
        let spec = Spec {
            ffmpeg: tools.ffmpeg.clone(),
            attempts: attempts.clone(),
            audio: self.audio.clone(),
            profile: Profile::Record,
            priority: Priority::Normal,
            out: Out::Fmp4(path),
            mic_tee: self.mic_tee.clone(),
            on_audio_error: Some(Arc::new(move |kind, why| {
                log::warn!("recording audio {kind:?} unavailable: {why}");
                if !warned.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    crate::toast::error(
                        &app_err,
                        "No se pudo usar el micrófono o el sonido del sistema. El video queda sin ese audio.",
                    );
                }
            })),
        };
        let id = self.id.clone();
        let index = self.seg_index;
        let app = self.app.clone();
        let probed = self.encoder;
        self.current = Some(Segment::start(spec, move |ev| {
            on_segment_event(&app, &id, index, &attempts, probed, ev)
        }));
        self.seg_index += 1;
        Ok(())
    }
}

fn on_segment_event(
    app: &AppHandle,
    id: &str,
    index: u32,
    attempts: &[segment::Attempt],
    probed: super::encoder::Encoder,
    ev: Event,
) {
    let mut g = REC.lock();
    let Some(s) = g.as_mut().filter(|s| s.id == id) else {
        return;
    };
    let is_current = s.seg_index == index + 1 && s.current.is_some();
    match ev {
        Event::FirstFrame { at, attempt } => {
            if !is_current {
                return;
            }
            if let Some(a) = attempts.get(attempt) {
                if attempt > 0 {
                    s.prefer_gdi = matches!(a.video.grabber, super::args::Grabber::Gdi);
                    if a.encoder != probed && !a.encoder.is_hardware() {
                        // Per session: a transient GPU failure must not move
                        // every future recording to the CPU encoder.
                        log::warn!(
                            "encoder {} failed in this recording; using {}",
                            probed.name(),
                            a.encoder.name()
                        );
                        s.mixed_encoders |= !s.started.is_empty();
                        s.encoder = a.encoder;
                    }
                }
            }
            s.seg_started = Some(at);
            s.started.push(index);
            // Only now does the segment count for crash recovery.
            if s.manifest.note_started(segment_name(index)) {
                let _ = s.manifest.save(&s.dir);
            }
            if s.phase == Phase::Starting {
                s.phase = Phase::Recording;
            }
            if !s.first_frame_logged {
                s.first_frame_logged = true;
                log::info!(
                    "latency: recording start (target → first frame encoded) {} ms [{:?}, {}]",
                    at.saturating_duration_since(s.requested_at).as_millis(),
                    attempts.get(attempt).map(|a| a.video.grabber),
                    attempts
                        .get(attempt)
                        .map(|a| a.encoder.name())
                        .unwrap_or("?")
                );
            }
            s.emit();
        }
        Event::Ended(o) => {
            for st in &o.audio {
                log::info!(
                    "avsync: segment {index} {:?} gate_wait={} ms padded={} ms drift={} ms{}",
                    st.kind,
                    st.gate_wait_ms,
                    st.padded_frames * 1000 / st.rate.max(1) as u64,
                    st.drift_ms,
                    st.error
                        .as_ref()
                        .map(|e| format!(" error={e}"))
                        .unwrap_or_default()
                );
            }
            if !is_current || o.requested {
                return;
            }
            // ffmpeg ended on its own: save what we have, or give up cleanly.
            let started = o.started || !s.started.is_empty();
            let err = o.error.clone().unwrap_or_default();
            log::error!("recording ended unexpectedly: {err}");
            s.current = None;
            drop(g);
            let app = app.clone();
            std::thread::spawn(move || {
                if started {
                    crate::toast::error(&app, "La grabación se cortó. Guardamos lo grabado.");
                    stop(&app);
                } else {
                    crate::toast::error(
                        &app,
                        "No se pudo empezar a grabar. Probá de nuevo o elegí otra pantalla.",
                    );
                    cancel_inner(&app, false);
                }
            });
        }
    }
}

// --------------------------------------------------------------- start ----

pub fn start_with(app: &AppHandle, target: StartTarget) {
    let t0 = Instant::now();
    if is_busy() {
        return;
    }
    // An update is replacing the app: a recording started now would be cut off.
    if let Err(e) = crate::busy::ensure_not_installing() {
        crate::toast::show(app, &e.message, crate::toast::Kind::Error);
        return;
    }
    if tools::get().is_none() {
        super::tools_not_ready_toast(app);
        return;
    }
    let monitors = platform::monitors_geometry();
    let monitor = monitors
        .iter()
        .find(|m| m.id == target.monitor_id)
        .cloned()
        .or_else(|| {
            platform::monitor_at(
                target.rect.x + target.rect.w / 2,
                target.rect.y + target.rect.h / 2,
            )
        });
    let Some(monitor) = monitor else {
        crate::toast::error(app, "No encontramos esa pantalla. Probá de nuevo.");
        return;
    };
    let rect = if target.full_screen {
        monitor.rect.even()
    } else {
        clamp_area(target.rect, monitor.rect)
    };
    let s = crate::settings::get(app);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = crate::paths::recordings_work_dir(app).join(&id);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        crate::toast::error(
            app,
            "No se pudo preparar la grabación. Revisá el espacio en disco.",
        );
        log::error!("recording dir: {e}");
        return;
    }
    let audio_sources = audio::sources(
        &s.capture.video_audio,
        s.capture.video_mic_device.clone(),
        s.capture.video_system_device.clone(),
    );
    let (mic_tee, mic_wav) = if s.clipboard.transcribe_video_voice {
        audio_sources
            .iter()
            .find(|(k, _)| *k == Kind::Mic)
            .and_then(|(_, n)| audio::format_for(Kind::Mic, n.as_deref()))
            .map(|f| {
                let p = dir.join("mic.wav");
                (audio::wav_tee(&p, f), Some(p))
            })
            .unwrap_or((None, None))
    } else {
        (None, None)
    };
    let fps = s.capture.video_fps.clamp(10, 60);
    let manifest = Manifest {
        id: id.clone(),
        created_at: crate::db::now_ms(),
        width: rect.w as u32,
        height: rect.h as u32,
        fps,
        segments: Vec::new(),
    };
    let outputs = super::dxgi_outputs();
    let found = dxgi::find_output(&outputs, &monitor.id);
    let dda = found.map(|o| (o.adapter, o.output, o.rect));
    let native = found.and_then(|o| super::encoder::for_vendor(o.vendor));
    if dda.is_none() {
        log::info!("recording: {} has no DXGI output; using GDI", monitor.id);
    }
    let mut sess = Session {
        app: app.clone(),
        id: id.clone(),
        dir,
        monitor: monitor.clone(),
        full_screen: target.full_screen,
        rect,
        out_size: (rect.w as u32, rect.h as u32),
        fps,
        cursor: s.capture.video_show_cursor,
        audio: audio_sources,
        phase: Phase::Starting,
        accumulated_ms: 0,
        seg_started: None,
        seg_index: 0,
        manifest,
        current: None,
        closing: Vec::new(),
        draw_mode: false,
        esc: EscDetector::default(),
        dda,
        native,
        prefer_gdi: false,
        mic_tee,
        mic_wav,
        requested_at: t0,
        first_frame_logged: false,
        started: Vec::new(),
        encoder: tools::get().map(|t| t.encoder).unwrap_or(super::encoder::Encoder::X264),
        mixed_encoders: false,
        audio_warned: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    };
    if let Err(e) = sess.begin_segment() {
        crate::toast::error(app, &e);
        let _ = std::fs::remove_dir_all(&sess.dir);
        return;
    }
    let state = sess.state();
    {
        // Reserve the slot under the lock: two concurrent starts must not
        // both keep a capturing ffmpeg.
        let mut g = REC.lock();
        if g.is_some() {
            drop(g);
            log::warn!("recording: another session started first; discarding this one");
            let dir = sess.dir.clone();
            drop(sess); // Segment::drop stops its ffmpeg
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        *g = Some(sess);
    }
    let _ = app.emit(EVENT_STATE, state);
    ui::show(app, &monitor, rect, target.full_screen);
    crate::status::set_video(app, true);
    install_escape(app);
    log::info!(
        "latency: recording start (target → controls visible) {} ms",
        t0.elapsed().as_millis()
    );
}

// ------------------------------------------------------------- controls ----

pub fn pause(app: &AppHandle) {
    let mut g = REC.lock();
    let Some(s) = g.as_mut() else { return };
    if s.phase != Phase::Recording {
        return;
    }
    s.retire_current();
    s.phase = Phase::Paused;
    s.emit();
    drop(g);
    crate::status::set_video(app, true);
}

pub fn resume(app: &AppHandle) {
    let mut g = REC.lock();
    let Some(s) = g.as_mut() else { return };
    if s.phase != Phase::Paused {
        return;
    }
    s.phase = Phase::Recording;
    if let Err(e) = s.begin_segment() {
        s.phase = Phase::Paused;
        drop(g);
        crate::toast::error(app, &e);
        return;
    }
    s.emit();
}

pub fn move_area(app: &AppHandle, rect: Rect) {
    let mut g = REC.lock();
    let Some(s) = g.as_mut() else { return };
    if s.full_screen || !matches!(s.phase, Phase::Recording | Phase::Paused | Phase::Starting) {
        return;
    }
    let next = clamp_area(rect, s.monitor.rect);
    if next == s.rect {
        // A grip drag that ends on the same area (jitter, back to the start,
        // clamped at the edge): the page still waits for a frame event to
        // leave its dragging state.
        drop(g);
        ui::refresh_frame(app);
        return;
    }
    s.rect = next;
    let restart = s.phase != Phase::Paused;
    if restart {
        s.retire_current();
        if let Err(e) = s.begin_segment() {
            log::error!("move area: {e}");
        }
    }
    s.emit();
    let (m, fs) = (s.monitor.clone(), s.full_screen);
    drop(g);
    ui::show(app, &m, next, fs);
}

pub fn set_draw(app: &AppHandle, on: bool) {
    let mut g = REC.lock();
    let Some(s) = g.as_mut() else { return };
    s.draw_mode = on;
    s.emit();
    drop(g);
    ui::set_draw(app, on);
}

pub fn state() -> State {
    REC.lock().as_ref().map(|s| s.state()).unwrap_or(State {
        phase: Phase::Idle,
        elapsed_ms: 0,
        draw_mode: false,
        rect: None,
        monitor_id: None,
        esc_armed: false,
        ticking: false,
        full_screen: false,
    })
}

/// The toast after a snapshot: "Foto copiada" only when the photo reached
/// the clipboard (another app may hold it open); the PNG is saved either way.
fn snapshot_toast(copied: bool) -> (crate::toast::Kind, &'static str) {
    if copied {
        (crate::toast::Kind::Success, "Foto copiada")
    } else {
        (crate::toast::Kind::Error, "No se pudo copiar la foto. Probá de nuevo.")
    }
}

/// "Sacar una foto del área grabada": PNG to clipboard + history.
pub fn snapshot(app: &AppHandle) {
    let Some(rect) = REC.lock().as_ref().map(|s| s.rect) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let bmp = match platform::capture_rect(rect) {
            Ok(b) => b,
            Err(e) => {
                log::error!("snapshot: {e:#}");
                crate::toast::error(&app, "No se pudo sacar la foto. Probá de nuevo.");
                return;
            }
        };
        let copied = match platform::clipboard_set_image(&bmp, false) {
            Ok(_) => true,
            Err(e) => {
                log::warn!("snapshot clipboard: {e:#}");
                false
            }
        };
        let (kind, text) = snapshot_toast(copied);
        crate::toast::show(&app, text, kind);
        log::info!(
            "latency: snapshot → clipboard {} ms",
            t0.elapsed().as_millis()
        );
        let path = crate::paths::pictures_dir(&app)
            .join(format!("Foto {}.png", crate::paths::file_stamp()));
        let path = finish::unique(&path);
        match bmp.encode_png() {
            Ok(png) => {
                if std::fs::write(&path, png).is_ok() {
                    let mut item = crate::media_history::MediaItem::new(
                        crate::media_history::MediaKind::Image,
                        &path,
                    );
                    item.width = bmp.w;
                    item.height = bmp.h;
                    if let Ok(t) = bmp.thumbnail_png(320) {
                        let tp = crate::paths::thumbs_dir(&app).join(format!("{}.png", item.id));
                        if std::fs::write(&tp, t).is_ok() {
                            item.thumb = tp.to_string_lossy().to_string();
                        }
                    }
                    let _ = crate::media_history::add(&app, &item);
                }
            }
            Err(e) => log::warn!("snapshot png: {e:#}"),
        }
    });
}

// --------------------------------------------------------------- escape ----

fn install_escape(app: &AppHandle) {
    let app = app.clone();
    crate::platform::kbhook::set_handler(
        "recording-esc",
        Some(Arc::new(move |ev: crate::platform::kbhook::KeyEvent| {
            if ev.vk != 0x1B {
                return false;
            }
            // Never wait on the recording lock inside the keyboard hook: a
            // slow hook makes Windows drop it silently. Busy lock → handle
            // the key on a worker instead.
            let (down, at) = (ev.down, now_ms());
            match REC.try_lock() {
                Some(mut g) => dispatch_esc(&app, esc_outcome(g.as_mut(), down, at)),
                None => {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        let o = esc_outcome(REC.lock().as_mut(), down, at);
                        dispatch_esc(&app, o);
                    });
                }
            }
            // Never swallow Escape: other apps still get it.
            false
        })),
    );
}

fn esc_outcome(s: Option<&mut Session>, down: bool, at: u64) -> EscOutcome {
    match s {
        Some(s) if matches!(s.phase, Phase::Recording | Phase::Paused | Phase::Starting) => {
            s.esc.key(down, at)
        }
        _ => EscOutcome::Ignored,
    }
}

fn dispatch_esc(app: &AppHandle, outcome: EscOutcome) {
    match outcome {
        EscOutcome::Stop => {
            let app = app.clone();
            std::thread::spawn(move || stop(&app));
        }
        EscOutcome::Armed => {
            let app = app.clone();
            std::thread::spawn(move || {
                emit_now(&app);
                std::thread::sleep(Duration::from_millis(ESC_WINDOW_MS + 20));
                emit_now(&app);
            });
        }
        EscOutcome::Ignored => {}
    }
}

fn remove_escape() {
    crate::platform::kbhook::set_handler("recording-esc", None);
}

fn emit_now(app: &AppHandle) {
    if let Some(s) = REC.lock().as_ref() {
        s.emit();
    } else {
        let _ = app.emit(EVENT_STATE, state());
    }
}

// ----------------------------------------------------------------- stop ----

/// Taken out of the session for the finishing thread.
pub(super) struct Finished {
    pub id: String,
    pub dir: PathBuf,
    pub manifest: Manifest,
    /// Segments that produced frames (a segment stopped before its first
    /// frame holds only an MP4 header and would break the join).
    pub segments: Vec<PathBuf>,
    /// Segments were encoded by different encoders: join with a re-encode.
    pub reencode: bool,
    pub out_size: (u32, u32),
    pub duration_ms: u64,
    pub has_audio: bool,
    pub mic_tee: Option<WavTee>,
    pub mic_wav: Option<PathBuf>,
}

fn take_for_finish(
    app: &AppHandle,
) -> Option<(Finished, Vec<JoinHandle<Outcome>>, Option<Segment>)> {
    let mut g = REC.lock();
    let s = g.as_mut()?;
    if matches!(s.phase, Phase::Finishing | Phase::Idle) {
        return None;
    }
    s.bank_time();
    s.phase = Phase::Finishing;
    s.draw_mode = false;
    s.emit();
    let current = s.current.take();
    if let Some(c) = &current {
        c.request_stop();
    }
    let closing = std::mem::take(&mut s.closing);
    let f = Finished {
        id: s.id.clone(),
        dir: s.dir.clone(),
        manifest: s.manifest.clone(),
        // The manifest lists exactly the segments that produced a frame.
        segments: s.manifest.segments.iter().map(|n| s.dir.join(n)).collect(),
        reencode: s.mixed_encoders,
        out_size: s.out_size,
        duration_ms: s.accumulated_ms,
        has_audio: !s.audio.is_empty(),
        mic_tee: s.mic_tee.take(),
        mic_wav: s.mic_wav.clone(),
    };
    drop(g);
    // Hide first, then do the work.
    ui::hide(app);
    remove_escape();
    Some((f, closing, current))
}

fn wait_segments(closing: Vec<JoinHandle<Outcome>>, current: Option<Segment>) {
    if let Some(c) = current {
        let _ = c.stop_and_wait();
    }
    for h in closing {
        let _ = h.join();
    }
}

fn clear(app: &AppHandle, id: &str) {
    let mut g = REC.lock();
    if g.as_ref().map(|s| s.id == id).unwrap_or(false) {
        *g = None;
    }
    drop(g);
    crate::status::set_video(app, false);
    let _ = app.emit(EVENT_STATE, state());
}

/// Stop and save. Returns immediately; the work runs on its own thread.
pub fn stop(app: &AppHandle) {
    let t0 = Instant::now();
    let Some((f, closing, current)) = take_for_finish(app) else {
        return;
    };
    let app = app.clone();
    std::thread::Builder::new()
        .name("rec-finish".into())
        .spawn(move || {
            wait_segments(closing, current);
            log::info!(
                "latency: recording stop (request → ffmpeg closed) {} ms",
                t0.elapsed().as_millis()
            );
            let id = f.id.clone();
            let mut released = false;
            let mut release = || {
                if !released {
                    released = true;
                    clear(&app, &id);
                }
            };
            finish::finalize_recording(&app, f, t0, &mut release);
            release();
        })
        .ok();
}

/// Cancel and discard.
pub fn cancel(app: &AppHandle) {
    cancel_inner(app, true);
}

fn cancel_inner(app: &AppHandle, notify: bool) {
    let Some((f, closing, current)) = take_for_finish(app) else {
        return;
    };
    let app = app.clone();
    log::info!("recording cancelled (notify={notify}); discarding {}", f.id);
    std::thread::spawn(move || {
        wait_segments(closing, current);
        if let Some(t) = &f.mic_tee {
            audio::close_tee(t);
        }
        let _ = std::fs::remove_dir_all(&f.dir);
        if notify {
            crate::toast::show(&app, "Grabación descartada", crate::toast::Kind::Info);
        }
        clear(&app, &f.id);
    });
}

/// Delete leftover partial files of a session dir (used by recover/discard).
pub fn remove_dir(dir: &Path) {
    log::info!("discarding pending recording {}", dir.display());
    if let Err(e) = std::fs::remove_dir_all(dir) {
        log::warn!("discard {}: {e}", dir.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Another app holding the clipboard still got "Foto copiada", and the
    // next paste brought back the old contents.
    #[test]
    fn a_snapshot_the_clipboard_refused_says_it_was_not_copied() {
        let (kind, text) = snapshot_toast(false);
        assert!(matches!(kind, crate::toast::Kind::Error));
        assert_eq!(text, "No se pudo copiar la foto. Probá de nuevo.");
    }

    #[test]
    fn a_snapshot_on_the_clipboard_says_it_was_copied() {
        let (kind, text) = snapshot_toast(true);
        assert!(matches!(kind, crate::toast::Kind::Success));
        assert_eq!(text, "Foto copiada");
    }
}
