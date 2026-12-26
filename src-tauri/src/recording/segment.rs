//! One ffmpeg capture process (a recording segment or the replay ring), with
//! its audio feeds, start-up fallbacks and graceful stop.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::args::{self, Grabber, Output, Profile, VideoSpec};
use super::audio::{self, Feed, FeedStats, Gate, Kind, WavTee};
use super::encoder::Encoder;
use super::proc::{self, Priority};
use crate::platform::Rect;

/// Seconds to wait for the first frame before trying the next attempt.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(8);
/// Seconds to wait for ffmpeg to finalize after `q`.
const STOP_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a recording stopped right after it began waits for its sound.
const EARLY_AUDIO: Duration = Duration::from_millis(150);
/// A capture that breaks this soon was never going to work.
const EARLY_END: Duration = Duration::from_secs(10);

/// Keeping frames on the GPU failed on this machine: the CPU path is used until
/// the app restarts, so no later recording waits for the same failure.
static GPU_FAILED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone)]
pub enum Out {
    Fmp4(PathBuf),
    Ring {
        pattern: PathBuf,
        seg_secs: u32,
        wrap: u32,
    },
}

#[derive(Debug, Clone)]
pub struct Attempt {
    pub video: VideoSpec,
    pub encoder: Encoder,
}

pub struct Spec {
    pub ffmpeg: PathBuf,
    pub attempts: Vec<Attempt>,
    pub audio: Vec<(Kind, Option<String>)>,
    pub profile: Profile,
    pub priority: Priority,
    pub out: Out,
    pub mic_tee: Option<WavTee>,
    /// A device failed and its track is silence (toast for the user).
    pub on_audio_error: Option<audio::ErrorCb>,
}

/// Format for a source whose device could not be resolved: the feed then
/// writes silence, so every segment of a recording keeps its audio track.
const SILENT_FORMAT: audio::Format = audio::Format {
    rate: 48_000,
    channels: 2,
};

#[derive(Debug, Clone)]
pub enum Event {
    /// First video frame reached the encoder (after `attempt` succeeded).
    FirstFrame { at: Instant, attempt: usize },
    /// ffmpeg ended; `requested` = we asked it to stop.
    Ended(Outcome),
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub started: bool,
    pub requested: bool,
    pub error: Option<String>,
    pub audio: Vec<FeedStats>,
}

/// Handle to a running segment.
pub struct Segment {
    stop: Arc<AtomicBool>,
    done: Receiver<Outcome>,
}

/// The same grab worked with its frames going through memory, so keeping them
/// on the GPU is what failed (and not, say, the whole capture API).
fn gpu_to_blame(first: &Attempt, worked: &Attempt) -> bool {
    first.video.gpu && !worked.video.gpu && first.video.grabber == worked.video.grabber
}

/// What earlier segments showed about this machine, so the next one starts
/// with what worked instead of failing again.
#[derive(Debug, Clone)]
pub struct Route {
    /// The probed encoder until it fails; then the one that worked.
    pub encoder: Encoder,
    /// Hardware encoder of the GPU that drives the monitor. A D3D11 device on
    /// one GPU cannot feed another GPU's encoder (hybrid laptops: Intel screen
    /// and NVIDIA probe), so DXGI capture is paired with this one and the
    /// probed encoder is tried with GDI only.
    pub native: Option<Encoder>,
    pub prefer_gdi: bool,
    /// Frames go through memory: keeping them on the GPU failed here.
    pub no_gpu: bool,
    /// Encoder of the last segment that produced frames, and whether it got
    /// them on the GPU when that shows in the file (see `worked`).
    last: Option<(Encoder, bool)>,
    /// Segments do not match: a plain join could break.
    pub mixed: bool,
}

impl Route {
    pub fn new(encoder: Encoder, native: Option<Encoder>) -> Route {
        Route {
            encoder,
            native,
            prefer_gdi: false,
            no_gpu: GPU_FAILED.load(Ordering::Relaxed),
            last: None,
            mixed: false,
        }
    }

    /// Attempt `i` of `tried` produced the first frame of a segment.
    pub fn worked(&mut self, tried: &[Attempt], i: usize) {
        let Some(a) = tried.get(i) else { return };
        if i > 0 {
            self.prefer_gdi = a.video.grabber == Grabber::Gdi;
            if gpu_to_blame(&tried[0], a) {
                self.no_gpu = true;
            }
            if a.encoder != self.encoder && !a.encoder.is_hardware() {
                // Per session: a transient GPU failure must not move every
                // future recording to the CPU encoder.
                log::warn!("encoder {} failed; using {}", self.encoder.name(), a.encoder.name());
                self.encoder = a.encoder;
            }
        }
        // Intel codes some sizes in bigger blocks when frames come from the GPU
        // (720 lines as 736, cropped), so its two paths do not join plainly.
        let kind = (a.encoder, a.encoder == Encoder::Qsv && a.video.gpu);
        self.mixed |= self.last.is_some_and(|l| l != kind);
        self.last = Some(kind);
    }
}

/// Grab + encode attempts, best first. A failure before the first frame moves
/// to the next one: DXGI with frames that never leave the GPU, DXGI through
/// memory, GDI, then the CPU encoder with each grabber.
pub fn attempts(
    dda: Option<(u32, u32, Rect)>,
    area: Rect,
    out: (u32, u32),
    fps: u32,
    cursor: bool,
    route: &Route,
) -> Vec<Attempt> {
    let area = area.even();
    let base = |grabber: Grabber, x: i32, y: i32| VideoSpec {
        grabber,
        x,
        y,
        w: area.w as u32,
        h: area.h as u32,
        out_w: out.0,
        out_h: out.1,
        fps,
        cursor,
        gpu: false,
    };
    let mut grabbers = Vec::new();
    if let Some((adapter, output, orect)) = dda.filter(|_| !route.prefer_gdi) {
        grabbers.push(base(Grabber::Dda { adapter, output }, area.x - orect.x, area.y - orect.y));
    }
    grabbers.push(base(Grabber::Gdi, area.x, area.y));
    let mut encs = vec![route.encoder];
    if route.encoder != Encoder::X264 {
        encs.push(Encoder::X264);
    }
    let mut v: Vec<Attempt> = Vec::new();
    if let Some(n) = route.native.filter(|n| route.encoder.is_hardware() && !route.no_gpu && args::stays_on_gpu(&grabbers[0], *n)) {
        v.push(Attempt { video: VideoSpec { gpu: true, ..grabbers[0].clone() }, encoder: n });
    }
    for e in encs {
        for g in &grabbers {
            let encoder = match (g.grabber, route.native) {
                // DXGI + hardware encoder: only the monitor GPU's own encoder.
                (Grabber::Dda { .. }, Some(n)) if e.is_hardware() => n,
                _ => e,
            };
            if !v.iter().any(|a| a.video == *g && a.encoder == encoder) {
                v.push(Attempt { video: g.clone(), encoder });
            }
        }
    }
    v
}

impl Drop for Segment {
    /// A handle that goes away (failed start, duplicate session) must not
    /// leave ffmpeg capturing forever: the supervisor sees the flag and ends it.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Segment {
    /// Start in the background. `on_event` runs on the supervisor thread.
    pub fn start(spec: Spec, on_event: impl Fn(Event) + Send + 'static) -> Segment {
        let stop = Arc::new(AtomicBool::new(false));
        let (done_tx, done) = channel();
        let stop2 = stop.clone();
        std::thread::Builder::new()
            .name("rec-ffmpeg".into())
            .spawn(move || {
                let o = supervise(spec, &stop2, &on_event);
                on_event(Event::Ended(o.clone()));
                let _ = done_tx.send(o);
            })
            .expect("spawn rec-ffmpeg");
        Segment { stop, done }
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Stop and wait for ffmpeg to finish writing (dedicated threads only).
    pub fn stop_and_wait(self) -> Outcome {
        self.request_stop();
        self.done
            .recv_timeout(STOP_TIMEOUT + Duration::from_secs(5))
            .unwrap_or_else(|_| Outcome {
                error: Some("ffmpeg no terminó a tiempo".into()),
                ..Default::default()
            })
    }
}

/// `encoder <- type:video … frame_pts_time:1.234 …`: when a frame belongs in the
/// video, in seconds. `None` for the lines of other stages.
fn frame_time(line: &str) -> Option<f64> {
    if !line.trim_start().starts_with("encoder <-") {
        return None;
    }
    let t = line.split_once("frame_pts_time:")?.1;
    t.split_whitespace().next()?.parse().ok()
}

/// Works out when the video's time zero was. The first frame cannot tell: it
/// waits for the encoder to start (up to 800 ms) while the grab goes on, so
/// audio started with it ran ahead of the picture. The next frames flow, and
/// each says it: the moment it arrived minus its place in the video.
#[derive(Default)]
struct Origin {
    first: Option<Instant>,
    starts: Vec<Instant>,
}

impl Origin {
    /// Frames that settle it, and how long to wait for them after the first
    /// (few frames per second).
    const FRAMES: usize = 6;
    const WAIT: Duration = Duration::from_millis(400);

    /// A video line arrived `at`, for a frame `secs` into the video if it said.
    fn frame(&mut self, at: Instant, secs: Option<f64>) {
        self.first.get_or_insert(at);
        let start = secs.filter(|s| *s > 0.0).and_then(|s| at.checked_sub(Duration::from_secs_f64(s)));
        self.starts.extend(start);
    }

    fn settled(&self, now: Instant) -> Option<Instant> {
        let first = self.first?;
        if self.starts.len() < Self::FRAMES && now.saturating_duration_since(first) < Self::WAIT {
            return None;
        }
        self.guess()
    }

    /// The best answer so far; none before the first frame.
    fn guess(&self) -> Option<Instant> {
        let first = self.first?;
        let mut s = self.starts.clone();
        s.sort();
        Some(s.get(s.len() / 2).copied().unwrap_or(first))
    }
}

enum Line {
    /// One of the first video lines, with the frame's place in the video.
    Video(Instant, Option<f64>),
    /// "Press [q] to stop": the transcode loop started (fallback start signal).
    Loop(Instant),
    Text(String),
}

fn supervise(spec: Spec, stop: &AtomicBool, on_event: &dyn Fn(Event)) -> Outcome {
    let mut last_error = None;
    for (i, at) in spec.attempts.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Outcome {
                requested: true,
                ..Default::default()
            };
        }
        match run_attempt(&spec, at, i, stop, on_event) {
            Ok(o) => return o,
            Err(e) => {
                log::warn!(
                    "recording attempt {i} ({:?}, {}) failed: {e}",
                    at.video.grabber,
                    at.encoder.name()
                );
                last_error = Some(e);
            }
        }
    }
    Outcome {
        error: last_error.or(Some("sin intentos".into())),
        ..Default::default()
    }
}

/// Ok = the attempt started (then it ran until the end); Err = failed before
/// the first frame, try the next one.
fn run_attempt(
    spec: &Spec,
    at: &Attempt,
    index: usize,
    stop: &AtomicBool,
    on_event: &dyn Fn(Event),
) -> Result<Outcome, String> {
    let gate = Gate::default();
    let mut feeds: Vec<Feed> = Vec::new();
    for (kind, name) in &spec.audio {
        let fmt = audio::format_for(*kind, name.as_deref()).unwrap_or_else(|| {
            log::warn!("recording audio {kind:?}: no device; recording silence");
            if let Some(cb) = &spec.on_audio_error {
                cb(*kind, "sin dispositivo");
            }
            SILENT_FORMAT
        });
        let tee = if *kind == Kind::Mic {
            spec.mic_tee.clone()
        } else {
            None
        };
        match Feed::start(*kind, name.clone(), fmt, gate.clone(), tee, spec.on_audio_error.clone()) {
            Ok(f) => feeds.push(f),
            Err(e) => log::warn!("recording audio {kind:?}: {e}"),
        }
    }
    let inputs: Vec<_> = feeds.iter().map(|f| f.input.clone()).collect();
    let out = match &spec.out {
        Out::Fmp4(p) => Output::Fmp4(p),
        Out::Ring {
            pattern,
            seg_secs,
            wrap,
        } => Output::Ring {
            pattern,
            seg_secs: *seg_secs,
            wrap: *wrap,
        },
    };
    let argv = args::capture_args(&at.video, &inputs, at.encoder, spec.profile, &out);
    let mut child = match proc::spawn(&spec.ffmpeg, &argv, spec.priority) {
        Ok(c) => c,
        Err(e) => {
            feeds.into_iter().for_each(|f| drop(f.join()));
            return Err(e.to_string());
        }
    };
    let mut stdin = child.stdin.take();
    let stderr = child.stderr.take();
    drop(child.stdout.take());

    let (tx, rx) = channel::<Line>();
    std::thread::Builder::new()
        .name("rec-ffmpeg-log".into())
        .spawn(move || {
            let Some(e) = stderr else { return };
            // The first line starts the clock and the next few frames settle
            // the sync; the rest (30 or 60 a second) wake nobody.
            let mut frames = 0;
            let mut seen_video = false;
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                if line.contains("type:video") {
                    if frames < 2 * Origin::FRAMES {
                        let now = Instant::now();
                        let secs = frame_time(&line);
                        frames += secs.is_some() as usize;
                        if !seen_video || secs.is_some() {
                            seen_video = true;
                            let _ = tx.send(Line::Video(now, secs));
                        }
                    }
                    continue;
                }
                if line.starts_with("Press [q]") {
                    let _ = tx.send(Line::Loop(Instant::now()));
                    continue;
                }
                // -debug_ts noise for audio packets.
                if line.contains("ist_index:")
                    || line.contains("type:audio")
                    || line.starts_with("demuxer")
                    || line.starts_with("muxer")
                {
                    continue;
                }
                let _ = tx.send(Line::Text(line));
            }
        })
        .ok();

    let mut tail: Vec<String> = Vec::new();
    let push_tail = |tail: &mut Vec<String>, l: String| {
        tail.push(l);
        if tail.len() > 12 {
            tail.remove(0);
        }
    };
    let t_spawn = Instant::now();
    let mut first: Option<Instant> = None;
    let mut loop_at: Option<Instant> = None;
    let mut origin = Origin::default();
    let mut requested = false;
    let mut stop_sent_at: Option<Instant> = None;

    loop {
        // Lines wake the loop at once; the timeout only paces stop/exit checks.
        let poll = if gate.opened().is_some() { 50 } else { 15 };
        match rx.recv_timeout(Duration::from_millis(poll)) {
            Ok(Line::Video(t, secs)) => {
                origin.frame(t, secs);
                if first.is_none() {
                    first = Some(t);
                    if gpu_to_blame(&spec.attempts[0], at) {
                        log::warn!("recording: frames could not stay on the GPU; the rest of this run uses the CPU path");
                        GPU_FAILED.store(true, Ordering::Relaxed);
                    }
                    on_event(Event::FirstFrame {
                        at: t,
                        attempt: index,
                    });
                }
            }
            Ok(Line::Loop(t)) => loop_at = Some(t),
            Ok(Line::Text(l)) => push_tail(&mut tail, l),
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => {}
        }

        if gate.opened().is_none() {
            if let Some(zero) = origin.settled(Instant::now()) {
                gate.open(zero);
                if let Some(t) = first {
                    log::info!(
                        "avsync: video time zero {} ms before its first frame was encoded ({} frames)",
                        t.saturating_duration_since(zero).as_millis(),
                        origin.starts.len()
                    );
                }
            }
        }

        // No per-frame log line (unexpected ffmpeg build): start from the
        // transcode-loop line so audio still flows; sync is then approximate.
        if first.is_none() {
            if let Some(t) = loop_at.filter(|t| t.elapsed() > Duration::from_millis(1500)) {
                log::warn!(
                    "avsync: no -debug_ts video line; using the transcode start as the first frame"
                );
                first = Some(t);
                gate.open(t);
                on_event(Event::FirstFrame {
                    at: t,
                    attempt: index,
                });
            }
        }

        if stop.load(Ordering::Relaxed) && stop_sent_at.is_none() {
            requested = true;
            stop_sent_at = Some(Instant::now());
            // Stopped before the sync settled: the sound takes its place with
            // what is known, and is handed over before ffmpeg stops reading.
            let early = gate.opened().is_none().then(|| origin.guess()).flatten();
            if let Some(zero) = early {
                gate.open(zero);
            }
            // Audio first (EOF), then `q` so ffmpeg flushes and closes the file.
            feeds.iter().for_each(|f| f.signal_stop());
            while early.is_some() && !feeds.iter().all(Feed::finished) && stop_sent_at.is_some_and(|t| t.elapsed() < EARLY_AUDIO) {
                std::thread::sleep(Duration::from_millis(2));
            }
            if let Some(mut s) = stdin.take() {
                let _ = s.write_all(b"q");
                let _ = s.flush();
            }
        }
        if let Some(t) = stop_sent_at {
            if t.elapsed() > STOP_TIMEOUT {
                let _ = child.kill();
            }
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                // Drain what is left of stderr.
                while let Ok(l) = rx.recv_timeout(Duration::from_millis(30)) {
                    if let Line::Text(l) = l {
                        push_tail(&mut tail, l);
                    }
                }
                let stats: Vec<FeedStats> = feeds.into_iter().map(Feed::join).collect();
                let err_text = proc::tail(&tail.join("\n"), 4);
                if first.is_none() && !requested {
                    return Err(err_text.unwrap_or_else(|| format!("ffmpeg terminó ({status})")));
                }
                if at.video.gpu && !requested && first.is_some_and(|t| t.elapsed() < EARLY_END) {
                    log::warn!("recording: frames on the GPU broke early; next ones go through the CPU");
                    GPU_FAILED.store(true, Ordering::Relaxed);
                }
                let error = (!status.success() && !requested)
                    .then(|| err_text.unwrap_or_else(|| format!("ffmpeg terminó ({status})")));
                return Ok(Outcome {
                    started: first.is_some(),
                    requested,
                    error,
                    audio: stats,
                });
            }
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }

        if first.is_none() && !requested && t_spawn.elapsed() > FIRST_FRAME_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            feeds.into_iter().for_each(|f| drop(f.join()));
            return Err("no llegó ningún cuadro".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DDA: Grabber = Grabber::Dda { adapter: 1, output: 0 };

    /// A route that no earlier failure (in another test) has touched.
    fn route(encoder: Encoder, native: Option<Encoder>) -> Route {
        Route { no_gpu: false, ..Route::new(encoder, native) }
    }

    fn kinds(a: &[Attempt]) -> Vec<(Grabber, bool, Encoder)> {
        a.iter().map(|x| (x.video.grabber, x.video.gpu, x.encoder)).collect()
    }

    fn full(r: &Route) -> Vec<Attempt> {
        let mon = Rect::new(0, 0, 1920, 1080);
        attempts(Some((1, 0, mon)), mon, (1920, 1080), 30, true, r)
    }

    #[test]
    fn attempts_go_from_the_gpu_alone_to_the_cpu_alone() {
        let mon = Rect::new(1920, 0, 2560, 1440);
        let r = route(Encoder::Nvenc, Some(Encoder::Nvenc));
        let a = attempts(Some((1, 0, mon)), Rect::new(2000, 100, 801, 600), (800, 600), 30, true, &r);
        assert_eq!(
            kinds(&a),
            [
                (DDA, true, Encoder::Nvenc),
                (DDA, false, Encoder::Nvenc),
                (Grabber::Gdi, false, Encoder::Nvenc),
                (DDA, false, Encoder::X264),
                (Grabber::Gdi, false, Encoder::X264),
            ]
        );
        // DXGI offsets are relative to the output; GDI uses desktop coords.
        assert_eq!((a[0].video.x, a[0].video.y, a[0].video.w), (80, 100, 800));
        assert_eq!((a[2].video.x, a[2].video.y), (2000, 100));
    }

    /// Hybrid laptop: the screen hangs off the Intel GPU, the probe picked
    /// NVENC. ddagrab on the Intel adapter + NVENC always fails ("no encode
    /// device"), so DXGI pairs with the adapter's own encoder (QSV) and NVENC
    /// is only tried with GDI.
    #[test]
    fn hybrid_gpu_pairs_dxgi_with_the_monitor_adapter_encoder() {
        assert_eq!(
            kinds(&full(&route(Encoder::Nvenc, Some(Encoder::Qsv)))),
            [
                (DDA, true, Encoder::Qsv),
                (DDA, false, Encoder::Qsv),
                (Grabber::Gdi, false, Encoder::Nvenc),
                (DDA, false, Encoder::X264),
                (Grabber::Gdi, false, Encoder::X264),
            ]
        );
    }

    #[test]
    fn frames_leave_the_gpu_when_its_encoder_is_unknown_or_unused() {
        assert!(full(&route(Encoder::Nvenc, None)).iter().all(|a| !a.video.gpu));
        assert!(full(&route(Encoder::X264, Some(Encoder::Qsv))).iter().all(|a| !a.video.gpu));
    }

    #[test]
    fn attempts_without_dda_or_when_gdi_preferred() {
        let r = Rect::new(0, 0, 640, 480);
        let a = attempts(None, r, (640, 480), 60, false, &route(Encoder::X264, None));
        assert_eq!(kinds(&a), [(Grabber::Gdi, false, Encoder::X264)]);
        let gdi = Route { prefer_gdi: true, ..route(Encoder::Qsv, Some(Encoder::Qsv)) };
        let b = attempts(Some((0, 0, r)), r, (640, 480), 60, false, &gdi);
        assert_eq!(kinds(&b), [(Grabber::Gdi, false, Encoder::Qsv), (Grabber::Gdi, false, Encoder::X264)]);
    }

    #[test]
    fn a_failed_gpu_path_is_not_tried_again() {
        let mut r = route(Encoder::Nvenc, Some(Encoder::Qsv));
        r.worked(&full(&r.clone()), 0);
        assert!(!r.no_gpu && !r.mixed);
        // The next segment falls back to memory with the same encoder.
        r.worked(&full(&r.clone()), 1);
        assert!(r.no_gpu && !r.prefer_gdi);
        assert_eq!(kinds(&full(&r))[0], (DDA, false, Encoder::Qsv));
        // Intel's two paths write different files; NVIDIA's do not.
        assert!(r.mixed);
        let mut n = route(Encoder::Nvenc, Some(Encoder::Nvenc));
        n.worked(&full(&n.clone()), 0);
        n.worked(&full(&n.clone()), 1);
        assert!(n.no_gpu && !n.mixed);
    }

    /// The capture API itself failed: that says nothing about the GPU path.
    #[test]
    fn the_gpu_path_is_not_blamed_for_a_failed_capture() {
        let mut r = route(Encoder::Nvenc, Some(Encoder::Qsv));
        let tried = full(&r);
        let gdi = tried.iter().position(|a| a.video.grabber == Grabber::Gdi).unwrap();
        r.worked(&tried, gdi);
        assert!(r.prefer_gdi && !r.no_gpu);
    }

    /// Two hardware encoders in one recording used to be joined as if they
    /// were one: the video broke at the change.
    #[test]
    fn segments_of_two_encoders_are_joined_by_encoding_again() {
        let mut r = route(Encoder::Nvenc, Some(Encoder::Qsv));
        r.worked(&full(&r.clone()), 1);
        let tried = full(&r);
        let gdi = tried.iter().position(|a| a.video.grabber == Grabber::Gdi).unwrap();
        r.worked(&tried, gdi);
        assert!(r.mixed && r.prefer_gdi);
        assert_eq!(r.encoder, Encoder::Nvenc, "a hardware encoder stays the choice");
    }

    #[test]
    fn a_cpu_encoder_that_worked_is_kept_for_the_session() {
        let mut r = route(Encoder::Nvenc, Some(Encoder::Nvenc));
        let tried = full(&r);
        r.worked(&tried, tried.len() - 2);
        assert_eq!((r.encoder, r.prefer_gdi, r.mixed), (Encoder::X264, false, false));
    }

    #[test]
    fn only_encoder_lines_tell_the_time_of_a_frame() {
        let l = "encoder <- type:video frame_pts:3 frame_pts_time:0.1 time_base:1/30";
        assert_eq!(frame_time(l), Some(0.1));
        assert_eq!(frame_time("demuxer -> ist_index:0:0 type:video next_dts:NOPTS pkt_pts_time:0.1"), None);
        assert_eq!(frame_time("encoder <- type:video frame_pts:NOPTS frame_pts_time:NOPTS"), None);
    }

    fn origin_of(first_ms: u64, frames: &[(u64, f64)]) -> (Origin, Instant) {
        let t0 = Instant::now() + Duration::from_secs(60);
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut o = Origin::default();
        o.frame(at(first_ms), Some(0.0));
        for (ms, secs) in frames {
            o.frame(at(*ms), Some(*secs));
        }
        (o, t0)
    }

    /// Measured with frames going through memory: the first one reached the
    /// encoder at 1000 ms, and the ones after it say the video began at 185.
    #[test]
    fn time_zero_comes_from_the_frames_that_flow_not_from_the_first() {
        let frames = [(1010, 0.8), (1020, 0.834), (1055, 0.868), (1086, 0.9), (1120, 0.934), (1153, 0.968)];
        let (o, t0) = origin_of(1000, &frames);
        let zero = o.settled(t0 + Duration::from_millis(1153)).unwrap();
        let ms = zero.duration_since(t0).as_millis();
        assert!((180..=190).contains(&ms), "{ms}");
    }

    #[test]
    fn time_zero_waits_for_frames_but_not_forever() {
        let (o, t0) = origin_of(500, &[(620, 0.1)]);
        assert_eq!(o.settled(t0 + Duration::from_millis(620)), None);
        assert_eq!(o.settled(t0 + Duration::from_millis(900)), Some(t0 + Duration::from_millis(520)));
        // Lines without a time: the first one is all there is.
        let mut bare = Origin::default();
        assert_eq!(bare.settled(t0), None);
        bare.frame(t0, None);
        assert_eq!(bare.settled(t0 + Origin::WAIT), Some(t0));
        // A stop takes the best answer there is.
        assert_eq!(o.guess(), Some(t0 + Duration::from_millis(520)));
        assert_eq!(Origin::default().guess(), None);
    }

    /// The real thing on this machine, screen and system sound, written to the
    /// null device: how long a segment takes to start and stop, and how far
    /// the sound ends from the clock.
    /// `LIGHTSPER_FFMPEG=<ffmpeg.exe> cargo test --lib real_segments -- --ignored --nocapture`
    #[test]
    #[ignore = "captures the screen and needs ffmpeg"]
    fn real_segments() {
        let ffmpeg = PathBuf::from(std::env::var("LIGHTSPER_FFMPEG").expect("LIGHTSPER_FFMPEG"));
        for o in crate::recording::dxgi::enumerate() {
            let native = crate::recording::encoder::for_vendor(o.vendor);
            for (no_gpu, hold_ms) in [(true, 3000), (false, 3000), (true, 100), (false, 100)] {
                let route = Route { no_gpu, ..Route::new(native.unwrap_or(Encoder::X264), native) };
                let size = (o.rect.w as u32 & !1, o.rect.h as u32 & !1);
                let spec = Spec {
                    ffmpeg: ffmpeg.clone(),
                    attempts: attempts(Some((o.adapter, o.output, o.rect)), o.rect, size, 30, true, &route),
                    audio: audio::sources("system", None, None),
                    profile: Profile::Record,
                    priority: Priority::Normal,
                    out: Out::Fmp4(PathBuf::from("NUL")),
                    mic_tee: None,
                    on_audio_error: None,
                };
                let (tx, rx) = channel();
                let t0 = Instant::now();
                let seg = Segment::start(spec, move |e| {
                    if let Event::FirstFrame { at, attempt } = e {
                        let _ = tx.send((at, attempt));
                    }
                });
                let (at, attempt) = rx.recv_timeout(Duration::from_secs(20)).expect("a first frame");
                std::thread::sleep(Duration::from_millis(hold_ms));
                let stop = Instant::now();
                let end = seg.stop_and_wait();
                println!(
                    "{}x{} {:?} gpu={} hold={hold_ms} ms attempt={attempt} start={} ms stop={} ms error={:?} audio={:?}",
                    size.0,
                    size.1,
                    native,
                    !no_gpu,
                    (at - t0).as_millis(),
                    stop.elapsed().as_millis(),
                    end.error,
                    end.audio.iter().map(|a| (a.gate_wait_ms, a.written_frames * 1000 / a.rate.max(1) as u64, a.padded_frames * 1000 / a.rate.max(1) as u64, a.drift_ms, a.error.clone())).collect::<Vec<_>>()
                );
            }
        }
    }
}
