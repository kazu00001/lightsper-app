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

/// Grab + encode attempts, best first. A failure before the first frame moves
/// to the next one: DXGI with the probed encoder, GDI with it, then the CPU
/// encoder with each grabber.
#[cfg(test)]
pub fn attempts(
    dda: Option<(u32, u32, Rect)>,
    area: Rect,
    out: (u32, u32),
    fps: u32,
    cursor: bool,
    enc: Encoder,
    prefer_gdi: bool,
) -> Vec<Attempt> {
    attempts_with(dda, None, area, out, fps, cursor, enc, prefer_gdi)
}

/// Like [`attempts`], with `native` = the hardware encoder of the GPU that
/// drives the monitor. A D3D11 device on one GPU cannot feed another GPU's
/// encoder (hybrid laptops: Intel screen + NVIDIA probe), so DXGI capture is
/// paired with `native` and the probed encoder is tried with GDI only.
#[allow(clippy::too_many_arguments)]
pub fn attempts_with(
    dda: Option<(u32, u32, Rect)>,
    native: Option<Encoder>,
    area: Rect,
    out: (u32, u32),
    fps: u32,
    cursor: bool,
    enc: Encoder,
    prefer_gdi: bool,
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
    };
    let mut grabbers = Vec::new();
    if let Some((adapter, output, orect)) = dda {
        if !prefer_gdi {
            grabbers.push(base(
                Grabber::Dda { adapter, output },
                area.x - orect.x,
                area.y - orect.y,
            ));
        }
    }
    grabbers.push(base(Grabber::Gdi, area.x, area.y));
    let mut encs = vec![enc];
    if enc != Encoder::X264 {
        encs.push(Encoder::X264);
    }
    let mut v: Vec<Attempt> = Vec::new();
    for e in encs {
        for g in &grabbers {
            let encoder = match (g.grabber, native) {
                // DXGI + hardware encoder: only the monitor GPU's own encoder.
                (Grabber::Dda { .. }, Some(n)) if e.is_hardware() => n,
                _ => e,
            };
            if !v.iter().any(|a| a.video.grabber == g.grabber && a.encoder == encoder) {
                v.push(Attempt {
                    video: g.clone(),
                    encoder,
                });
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

enum Line {
    FirstVideo(Instant),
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
            let mut seen_video = false;
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                if line.contains("type:video") {
                    if !seen_video {
                        seen_video = true;
                        let _ = tx.send(Line::FirstVideo(Instant::now()));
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
    let mut requested = false;
    let mut stop_sent_at: Option<Instant> = None;

    loop {
        // Lines wake the loop at once; the timeout only paces stop/exit checks.
        let poll = if first.is_some() { 50 } else { 15 };
        match rx.recv_timeout(Duration::from_millis(poll)) {
            Ok(Line::FirstVideo(t)) => {
                if first.is_none() {
                    first = Some(t);
                    gate.open(t);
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
            // Audio first (EOF), then `q` so ffmpeg flushes and closes the file.
            feeds.iter().for_each(|f| f.signal_stop());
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

    #[test]
    fn attempts_order_dda_gdi_then_cpu() {
        let mon = Rect::new(1920, 0, 2560, 1440);
        let a = attempts(
            Some((1, 0, mon)),
            Rect::new(2000, 100, 801, 600),
            (800, 600),
            30,
            true,
            Encoder::Nvenc,
            false,
        );
        let kinds: Vec<_> = a.iter().map(|x| (x.video.grabber, x.encoder)).collect();
        assert_eq!(
            kinds,
            vec![
                (
                    Grabber::Dda {
                        adapter: 1,
                        output: 0
                    },
                    Encoder::Nvenc
                ),
                (Grabber::Gdi, Encoder::Nvenc),
                (
                    Grabber::Dda {
                        adapter: 1,
                        output: 0
                    },
                    Encoder::X264
                ),
                (Grabber::Gdi, Encoder::X264),
            ]
        );
        // DXGI offsets are relative to the output; GDI uses desktop coords.
        assert_eq!((a[0].video.x, a[0].video.y, a[0].video.w), (80, 100, 800));
        assert_eq!((a[1].video.x, a[1].video.y), (2000, 100));
    }

    /// Hybrid laptop: the screen hangs off the Intel GPU, the probe picked
    /// NVENC. ddagrab on the Intel adapter + NVENC always fails ("no encode
    /// device"), so DXGI pairs with the adapter's own encoder (QSV) and NVENC
    /// is only tried with GDI.
    #[test]
    fn hybrid_gpu_pairs_dxgi_with_the_monitor_adapter_encoder() {
        let mon = Rect::new(0, 0, 1920, 1080);
        let a = attempts_with(Some((0, 0, mon)), Some(Encoder::Qsv), mon, (1920, 1080), 30, true, Encoder::Nvenc, false);
        let kinds: Vec<_> = a.iter().map(|x| (x.video.grabber, x.encoder)).collect();
        let dda = Grabber::Dda { adapter: 0, output: 0 };
        assert_eq!(
            kinds,
            vec![(dda, Encoder::Qsv), (Grabber::Gdi, Encoder::Nvenc), (dda, Encoder::X264), (Grabber::Gdi, Encoder::X264)]
        );
    }

    #[test]
    fn same_vendor_keeps_the_probed_order() {
        let mon = Rect::new(0, 0, 1920, 1080);
        let a = attempts_with(Some((0, 0, mon)), Some(Encoder::Nvenc), mon, (1920, 1080), 30, true, Encoder::Nvenc, false);
        let b = attempts(Some((0, 0, mon)), mon, (1920, 1080), 30, true, Encoder::Nvenc, false);
        let k = |v: &[Attempt]| v.iter().map(|x| (x.video.grabber, x.encoder)).collect::<Vec<_>>();
        assert_eq!(k(&a), k(&b));
    }

    #[test]
    fn attempts_without_dda_or_when_gdi_preferred() {
        let r = Rect::new(0, 0, 640, 480);
        let a = attempts(None, r, (640, 480), 60, false, Encoder::X264, false);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].video.grabber, Grabber::Gdi);
        let b = attempts(
            Some((0, 0, r)),
            r,
            (640, 480),
            60,
            false,
            Encoder::Qsv,
            true,
        );
        assert!(b.iter().all(|x| x.video.grabber == Grabber::Gdi));
        assert_eq!(b.len(), 2);
    }
}
