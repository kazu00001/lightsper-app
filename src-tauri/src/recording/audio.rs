//! Audio capture for recordings: cpal (WASAPI; an output device opened as an
//! input is loopback = "sonido del sistema") → f32le → named pipe → ffmpeg.
//!
//! A/V sync: ffmpeg timestamps raw PCM by sample count, starting when it
//! reads the first byte, while `ddagrab` stamps video from its first frame.
//! ffmpeg opens the pipes (inputs) before it starts grabbing, so writing at
//! once would put the audio ~100–300 ms early. Each feed therefore writes a
//! 2 ms primer (so ffmpeg can finish opening the input), then waits for the
//! [`Gate`], which the segment opens when the first video frame reaches the
//! encoder (`-debug_ts` line). Samples captured before that are dropped.
//! After the gate, silence is padded whenever the device falls behind the
//! clock (loopback delivers nothing while no app plays sound), so the audio
//! track always tracks wall-clock time and never drifts from the video.

use cpal::traits::{DeviceTrait, StreamTrait};
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::args::AudioInput;
use super::logic::{chunk_frames, plan_padding, Pad, MAX_PAD_GAP_MS, PAD_CHUNK_MS};
use super::pipe::{self, PipeServer};

/// Latest microphone level (0..1, stored as f32 bits) for the recording
/// bar's meter. 0 while no microphone feed is running.
static MIC_LEVEL: AtomicU32 = AtomicU32::new(0);

pub fn mic_level() -> f32 {
    f32::from_bits(MIC_LEVEL.load(Ordering::Relaxed))
}

/// Peak of a chunk, shaped (square root) so normal speech fills the meter.
pub fn chunk_level(buf: &[f32]) -> f32 {
    buf.iter().fold(0f32, |m, s| m.max(s.abs())).min(1.0).sqrt()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Mic,
    System,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::Mic => "mic",
            Kind::System => "sys",
        }
    }
}

/// Which sources a setting ("none" | "mic" | "system" | "both") asks for.
pub fn sources(
    setting: &str,
    mic: Option<String>,
    system: Option<String>,
) -> Vec<(Kind, Option<String>)> {
    match setting {
        "mic" => vec![(Kind::Mic, mic)],
        "system" => vec![(Kind::System, system)],
        "both" => vec![(Kind::Mic, mic), (Kind::System, system)],
        _ => Vec::new(),
    }
}

// ------------------------------------------------------------------ gate ----

#[derive(Clone, Default)]
pub struct Gate(Arc<(Mutex<Option<Instant>>, Condvar)>);

impl Gate {
    pub fn open(&self, at: Instant) {
        let (m, c) = &*self.0;
        let mut g = m.lock();
        if g.is_none() {
            *g = Some(at);
        }
        c.notify_all();
    }

    #[cfg(test)]
    pub fn opened_at(&self) -> Option<Instant> {
        *self.0 .0.lock()
    }

    /// Wait until opened (or `timeout`, then treat "now" as the start).
    fn wait(&self, timeout: Duration, stop: &AtomicBool) -> Instant {
        let (m, c) = &*self.0;
        let deadline = Instant::now() + timeout;
        let mut g = m.lock();
        while g.is_none() && !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
            c.wait_for(&mut g, Duration::from_millis(20));
        }
        g.unwrap_or_else(Instant::now)
    }
}

// --------------------------------------------------------- device format ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
}

type Key = (Kind, Option<String>);
static FORMATS: Mutex<Option<HashMap<Key, Format>>> = Mutex::new(None);

fn device(kind: Kind, name: Option<&str>) -> Option<cpal::Device> {
    match kind {
        Kind::Mic => crate::platform::audio::input_device(name),
        Kind::System => crate::platform::audio::output_device(name),
    }
}

fn config(kind: Kind, d: &cpal::Device) -> Option<cpal::SupportedStreamConfig> {
    match kind {
        Kind::Mic => d.default_input_config().ok(),
        Kind::System => d.default_output_config().ok(),
    }
}

fn resolve(kind: Kind, name: Option<&str>) -> Option<Format> {
    let d = device(kind, name)?;
    let c = config(kind, &d)?;
    Some(Format {
        rate: c.sample_rate().0,
        channels: c.channels(),
    })
}

/// Resolve device formats in the background so starting a recording never
/// waits for WASAPI device enumeration.
pub fn warm(list: Vec<Key>) {
    std::thread::Builder::new()
        .name("rec-audio-warm".into())
        .spawn(move || {
            for (kind, name) in list {
                if let Some(f) = resolve(kind, name.as_deref()) {
                    FORMATS
                        .lock()
                        .get_or_insert_with(HashMap::new)
                        .insert((kind, name), f);
                }
            }
        })
        .ok();
}

/// Cached format, or resolve now (slower first start).
pub fn format_for(kind: Kind, name: Option<&str>) -> Option<Format> {
    let key = (kind, name.map(str::to_string));
    if let Some(f) = FORMATS
        .lock()
        .get_or_insert_with(HashMap::new)
        .get(&key)
        .copied()
    {
        return Some(f);
    }
    let f = resolve(kind, name)?;
    FORMATS
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(key, f);
    Some(f)
}

// --------------------------------------------------------------- wav tee ----

/// Copy of the microphone written next to the segments, used for the video
/// transcript ("Voz de los videos") so system sound never reaches Groq.
pub type WavTee = Arc<Mutex<Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>>>;

pub fn wav_tee(path: &std::path::Path, f: Format) -> Option<WavTee> {
    let spec = hound::WavSpec {
        channels: f.channels,
        sample_rate: f.rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    hound::WavWriter::create(path, spec)
        .ok()
        .map(|w| Arc::new(Mutex::new(Some(w))))
}

pub fn close_tee(t: &WavTee) {
    if let Some(w) = t.lock().take() {
        let _ = w.finalize();
    }
}

// ------------------------------------------------------------------ feed ----

#[derive(Debug, Clone, Default)]
pub struct FeedStats {
    pub kind: Option<Kind>,
    pub written_frames: u64,
    pub padded_frames: u64,
    pub rate: u32,
    /// Pipe connected → gate opened.
    pub gate_wait_ms: u64,
    /// Audio duration minus wall-clock duration since the gate (ms).
    pub drift_ms: i64,
    pub error: Option<String>,
}

/// Called (once, from the feed thread) when a device cannot be captured and
/// the track falls back to silence.
pub type ErrorCb = Arc<dyn Fn(Kind, &str) + Send + Sync>;

pub struct Feed {
    pub input: AudioInput,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<FeedStats>>,
}

impl Feed {
    /// Create the pipe and start capturing. The format must be known up front
    /// because it goes on ffmpeg's command line.
    pub fn start(
        kind: Kind,
        name: Option<String>,
        fmt: Format,
        gate: Gate,
        tee: Option<WavTee>,
        on_error: Option<ErrorCb>,
    ) -> std::io::Result<Feed> {
        let pipe = PipeServer::create(kind.tag())?;
        let input = AudioInput {
            pipe: pipe.name.clone(),
            rate: fmt.rate,
            channels: fmt.channels,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let thread = std::thread::Builder::new()
            .name(format!("rec-audio-{}", kind.tag()))
            .spawn(move || run(kind, name, fmt, pipe, gate, stop2, tee, on_error))?;
        Ok(Feed {
            input,
            stop,
            thread: Some(thread),
        })
    }

    /// Stop writing; ffmpeg sees EOF on this input.
    pub fn signal_stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        pipe::unblock(&self.input.pipe);
    }

    pub fn join(mut self) -> FeedStats {
        self.signal_stop();
        self.thread
            .take()
            .and_then(|t| t.join().ok())
            .unwrap_or_default()
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn build<T>(
    d: &cpal::Device,
    cfg: &cpal::StreamConfig,
    tx: SyncSender<Vec<f32>>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    d.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let v: Vec<f32> = data
                .iter()
                .map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s))
                .collect();
            // Never block the audio callback; a full queue drops one buffer
            // and the padding keeps the timeline.
            let _ = tx.try_send(v);
        },
        |e| log::warn!("recording audio: {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}

fn open_stream(
    kind: Kind,
    name: Option<&str>,
    want: Format,
    tx: SyncSender<Vec<f32>>,
) -> Result<(cpal::Stream, u16, u32), String> {
    let d = device(kind, name).ok_or("sin dispositivo")?;
    let c = config(kind, &d).ok_or("sin configuración")?;
    let _ = want;
    let cfg: cpal::StreamConfig = c.config();
    use cpal::SampleFormat as F;
    let s = match c.sample_format() {
        F::F32 => build::<f32>(&d, &cfg, tx),
        F::F64 => build::<f64>(&d, &cfg, tx),
        F::I16 => build::<i16>(&d, &cfg, tx),
        F::I32 => build::<i32>(&d, &cfg, tx),
        F::U16 => build::<u16>(&d, &cfg, tx),
        F::U8 => build::<u8>(&d, &cfg, tx),
        F::I8 => build::<i8>(&d, &cfg, tx),
        other => Err(format!("formato no soportado {other:?}")),
    }?;
    s.play().map_err(|e| e.to_string())?;
    Ok((s, c.channels(), c.sample_rate().0))
}

/// Streaming linear resampler for interleaved f32 (device rate → the rate
/// ffmpeg was told). Keeps the fractional position between calls.
pub struct Resampler {
    ch: usize,
    step: f64,
    pos: f64,
    prev: Vec<f32>,
    same: bool,
}

impl Resampler {
    pub fn new(from: u32, to: u32, ch: usize) -> Resampler {
        Resampler {
            ch: ch.max(1),
            step: from as f64 / to.max(1) as f64,
            pos: 0.0,
            prev: vec![0.0; ch.max(1)],
            same: from == to,
        }
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.same {
            return input.to_vec();
        }
        let ch = self.ch;
        let n = input.len() / ch;
        if n == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity((n as f64 / self.step) as usize * ch + ch);
        loop {
            let i = self.pos.floor() as i64;
            if i + 1 >= n as i64 {
                break;
            }
            let frac = (self.pos - i as f64) as f32;
            for c in 0..ch {
                let a = if i < 0 { self.prev[c] } else { input[i as usize * ch + c] };
                let b = input[(i + 1) as usize * ch + c];
                out.push(a + (b - a) * frac);
            }
            self.pos += self.step;
        }
        self.pos -= n as f64;
        self.prev.copy_from_slice(&input[(n - 1) * ch..n * ch]);
        out
    }
}

/// Remap interleaved samples from `from` to `to` channels (mono ↔ stereo, or
/// keep the first channels / repeat the last).
fn remap(buf: &[f32], from: u16, to: u16) -> Vec<f32> {
    if from == to || from == 0 {
        return buf.to_vec();
    }
    let (from, to) = (from as usize, to as usize);
    let mut out = Vec::with_capacity(buf.len() / from * to);
    for frame in buf.chunks_exact(from) {
        if to == 1 {
            out.push(frame.iter().sum::<f32>() / from as f32);
        } else {
            for c in 0..to {
                out.push(frame[c.min(from - 1)]);
            }
        }
    }
    out
}

fn to_bytes(buf: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(buf.len() * 4);
    for s in buf {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn run(
    kind: Kind,
    name: Option<String>,
    fmt: Format,
    pipe: PipeServer,
    gate: Gate,
    stop: Arc<AtomicBool>,
    tee: Option<WavTee>,
    on_error: Option<ErrorCb>,
) -> FeedStats {
    let ch = fmt.channels as usize;
    let mut st = FeedStats {
        kind: Some(kind),
        rate: fmt.rate,
        ..Default::default()
    };
    let (tx, rx) = sync_channel::<Vec<f32>>(512);
    // A failing device still feeds silence so the recording keeps its audio
    // track and its timing.
    let (_stream, dev_ch, dev_rate) = match open_stream(kind, name.as_deref(), fmt, tx) {
        Ok(s) => {
            if s.2 != fmt.rate {
                // The cached format was stale: resample to the rate ffmpeg
                // expects and refresh the cache for the next recording.
                log::warn!(
                    "recording audio {kind:?}: device rate {} != {}; resampling",
                    s.2,
                    fmt.rate
                );
                FORMATS
                    .lock()
                    .get_or_insert_with(HashMap::new)
                    .remove(&(kind, name.clone()));
            }
            (Some(s.0), s.1, s.2)
        }
        Err(e) => {
            log::warn!("recording audio {kind:?}: {e}; writing silence");
            if let Some(cb) = &on_error {
                cb(kind, &e);
            }
            st.error = Some(e);
            FORMATS
                .lock()
                .get_or_insert_with(HashMap::new)
                .remove(&(kind, name.clone()));
            (None, fmt.channels, fmt.rate)
        }
    };
    let mut resampler = Resampler::new(dev_rate, fmt.rate, fmt.channels as usize);

    let t_wait = Instant::now();
    if pipe.connect().is_err() || stop.load(Ordering::Relaxed) {
        return st;
    }
    let connected = Instant::now();
    log::debug!(
        "recording audio {kind:?}: pipe connected after {} ms",
        (connected - t_wait).as_millis()
    );

    let write = |samples: &[f32], st: &mut FeedStats| -> bool {
        if let Some(t) = &tee {
            if let Some(w) = t.lock().as_mut() {
                for s in samples {
                    let _ = w.write_sample(*s);
                }
            }
        }
        st.written_frames += (samples.len() / ch.max(1)) as u64;
        pipe.write_all(&to_bytes(samples)).is_ok()
    };

    // Primer: 2 ms of silence lets ffmpeg finish probing this input.
    let primer = (fmt.rate as usize / 500).max(1) * ch;
    if !write(&vec![0.0; primer], &mut st) {
        return st;
    }
    let primer_frames = st.written_frames;

    let t0 = gate.wait(Duration::from_secs(5), &stop);
    st.gate_wait_ms = t0.saturating_duration_since(connected).as_millis() as u64;
    // Drop everything captured before the first video frame.
    while rx.try_recv().is_ok() {}

    let mut ok = true;
    let mut skipped_frames = 0u64;
    while ok && !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(buf) => {
                let buf = resampler.process(&remap(&buf, dev_ch, fmt.channels));
                if kind == Kind::Mic {
                    MIC_LEVEL.store(chunk_level(&buf).to_bits(), Ordering::Relaxed);
                }
                ok = write(&buf, &mut st);
            }
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => {}
        }
        let elapsed = t0.elapsed().as_millis() as u64;
        let behind = st.written_frames - primer_frames + skipped_frames;
        match plan_padding(behind, elapsed, fmt.rate, 60, 20, MAX_PAD_GAP_MS) {
            Pad::Fill(pad) if ok => {
                st.padded_frames += pad;
                for n in chunk_frames(pad, fmt.rate, PAD_CHUNK_MS) {
                    ok = write(&vec![0.0; n as usize * ch], &mut st);
                    if !ok || stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
            Pad::Reset(gap) => {
                log::warn!(
                    "recording audio {kind:?}: {} ms gap (sleep or device lost); skipping, not padding",
                    gap * 1000 / fmt.rate.max(1) as u64
                );
                skipped_frames += gap;
            }
            _ => {}
        }
    }
    if kind == Kind::Mic {
        MIC_LEVEL.store(0, Ordering::Relaxed);
    }
    let audio_ms =
        (st.written_frames - primer_frames + skipped_frames) as i64 * 1000 / fmt.rate.max(1) as i64;
    st.drift_ms = audio_ms - t0.elapsed().as_millis() as i64;
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_level_is_the_shaped_peak() {
        assert_eq!(chunk_level(&[]), 0.0);
        assert!((chunk_level(&[0.0, -0.25, 0.1]) - 0.5).abs() < 1e-6);
        assert_eq!(chunk_level(&[2.0, -3.0]), 1.0);
    }

    #[test]
    fn sources_from_setting() {
        assert!(sources("none", None, None).is_empty());
        assert_eq!(
            sources("mic", Some("A".into()), None),
            vec![(Kind::Mic, Some("A".into()))]
        );
        assert_eq!(
            sources("both", None, Some("S".into())),
            vec![(Kind::Mic, None), (Kind::System, Some("S".into()))]
        );
    }

    #[test]
    fn remap_channels() {
        assert_eq!(remap(&[1.0, 3.0, 5.0, 7.0], 2, 1), vec![2.0, 6.0]);
        assert_eq!(remap(&[1.0, 2.0], 1, 2), vec![1.0, 1.0, 2.0, 2.0]);
        assert_eq!(remap(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 6, 2), vec![1.0, 2.0]);
        assert_eq!(remap(&[1.0], 1, 1), vec![1.0]);
    }

    #[test]
    fn resampler_keeps_duration_and_continuity() {
        let mut r = Resampler::new(44_100, 48_000, 2);
        let mut total = 0usize;
        // 1 s of a constant signal in odd-sized chunks.
        let mut left = 44_100usize;
        while left > 0 {
            let n = left.min(441);
            let out = r.process(&vec![0.5; n * 2]);
            total += out.len() / 2;
            left -= n;
        }
        assert!((total as i64 - 48_000).abs() <= 2, "{total}");
        let mut same = Resampler::new(48_000, 48_000, 1);
        assert_eq!(same.process(&[1.0, 2.0]), vec![1.0, 2.0]);
    }

    #[test]
    fn resampler_interpolates_a_ramp() {
        let mut r = Resampler::new(1, 2, 1); // double the rate
        let out = r.process(&[0.0, 1.0, 2.0, 3.0]);
        assert_eq!(out, vec![0.0, 0.5, 1.0, 1.5, 2.0, 2.5]);
    }

    #[test]
    fn gate_opens_once() {
        let g = Gate::default();
        let t = Instant::now();
        g.open(t);
        g.open(t + Duration::from_secs(1));
        assert_eq!(g.opened_at(), Some(t));
        let stop = AtomicBool::new(false);
        assert_eq!(g.wait(Duration::from_millis(1), &stop), t);
    }
}
