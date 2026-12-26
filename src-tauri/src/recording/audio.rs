//! Audio capture for recordings: cpal (WASAPI; an output device opened as an
//! input is loopback = "sonido del sistema") → f32le → named pipe → ffmpeg.
//!
//! A/V sync: ffmpeg timestamps raw PCM by sample count, starting when it
//! reads the first byte, while the video's time zero is the moment its first
//! frame was grabbed. ffmpeg opens the pipes (inputs) before it starts
//! grabbing, so writing at once would put the audio ~100–300 ms early. Each
//! feed therefore writes a 2 ms primer (so ffmpeg can finish opening the
//! input), then holds what it captures until the [`Gate`] says when that zero
//! was. From there each buffer is placed by the moment it was captured (see
//! `logic::Timeline`), so the track follows the clock and never drifts.

use cpal::traits::{DeviceTrait, StreamTrait};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::args::AudioInput;
use super::logic::{chunk_frames, Timeline, PAD_CHUNK_MS};
use super::pipe::{self, PipeServer};
use crate::dictation::dsp;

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

/// The sound of these sources is the user's voice and nothing else.
pub fn voice_only(sources: &[(Kind, Option<String>)]) -> bool {
    !sources.is_empty() && sources.iter().all(|(k, _)| *k == Kind::Mic)
}

/// When the video's time zero was, once known.
#[derive(Clone, Default)]
pub struct Gate(Arc<OnceLock<Instant>>);

impl Gate {
    pub fn open(&self, at: Instant) {
        let _ = self.0.set(at);
    }

    pub fn opened(&self) -> Option<Instant> {
        self.0.get().copied()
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
/// transcript ("Voz de los videos") so system sound never reaches Groq. Written
/// as the transcriber wants it (16 kHz mono), so it needs no conversion later.
pub struct MicWav {
    writer: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    from: Format,
    resampler: dsp::Resampler,
    mono: Vec<f32>,
    out: Vec<f32>,
}

pub type WavTee = Arc<Mutex<Option<MicWav>>>;

impl MicWav {
    fn create(path: &std::path::Path, from: Format) -> Option<MicWav> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: dsp::RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        Some(MicWav {
            writer: hound::WavWriter::create(path, spec).ok()?,
            from,
            resampler: dsp::Resampler::new(from.rate, dsp::RATE),
            mono: Vec::new(),
            out: Vec::new(),
        })
    }

    /// Samples of a segment captured as `from` (it can change between segments).
    fn write(&mut self, samples: &[f32], from: Format) {
        if self.from != from {
            self.from = from;
            self.resampler = dsp::Resampler::new(from.rate, dsp::RATE);
        }
        self.mono.clear();
        self.out.clear();
        dsp::downmix(samples, from.channels as usize, &mut self.mono);
        self.resampler.process(&self.mono, &mut self.out);
        for s in &self.out {
            let _ = self.writer.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16);
        }
    }
}

pub fn wav_tee(path: &std::path::Path, f: Format) -> Option<WavTee> {
    MicWav::create(path, f).map(|w| Arc::new(Mutex::new(Some(w))))
}

pub fn close_tee(t: &WavTee) {
    if let Some(w) = t.lock().take() {
        let _ = w.writer.finalize();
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
    /// Audio duration minus wall-clock duration since the video's zero (ms).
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

    /// Write what was captured so far and finish; ffmpeg sees EOF on this input.
    pub fn signal_stop(&self) {
        self.stop.store(true, Ordering::Release);
        pipe::unblock(&self.input.pipe);
    }

    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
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

/// Sound as the device delivered it, with the moment its first sample was
/// captured.
struct Chunk {
    at: Instant,
    samples: Vec<f32>,
}

/// When a buffer that plays for `length` was captured: `age` is what the device
/// says about it. Never later than its own length allows, and a device that
/// talks nonsense is not believed.
fn captured_at(now: Instant, age: Option<Duration>, length: Duration) -> Instant {
    let age = age.filter(|a| *a <= Duration::from_secs(1)).unwrap_or(length).max(length);
    now.checked_sub(age).unwrap_or(now)
}

fn build<T>(
    d: &cpal::Device,
    cfg: &cpal::StreamConfig,
    tx: SyncSender<Chunk>,
    lost: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let per_second = (cfg.sample_rate.0 * cfg.channels as u32).max(1) as f64;
    d.build_input_stream(
        cfg,
        move |data: &[T], info: &cpal::InputCallbackInfo| {
            let stamp = info.timestamp();
            let length = Duration::from_secs_f64(data.len() as f64 / per_second);
            let at = captured_at(Instant::now(), stamp.callback.duration_since(&stamp.capture), length);
            let samples = data
                .iter()
                .map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s))
                .collect();
            // Never block the audio callback; a full queue drops one buffer
            // and its place on the track becomes silence.
            let _ = tx.try_send(Chunk { at, samples });
        },
        move |e| {
            log::warn!("recording audio: {e}");
            lost.store(true, Ordering::Relaxed);
        },
        None,
    )
    .map_err(|e| e.to_string())
}

/// How often a device that went away is tried again.
const REOPEN_EVERY: Duration = Duration::from_secs(2);

/// The device behind a feed: opened, watched, and opened again when it goes
/// away (a headset unplugged or reconnected mid-recording).
struct Source {
    kind: Kind,
    name: Option<String>,
    /// What ffmpeg was told to expect.
    want: Format,
    tx: SyncSender<Chunk>,
    on_error: Option<ErrorCb>,
    stream: Option<cpal::Stream>,
    lost: Arc<AtomicBool>,
    from: Format,
    resampler: Resampler,
    retry_at: Instant,
    told: bool,
}

impl Source {
    fn new(kind: Kind, name: Option<String>, want: Format, tx: SyncSender<Chunk>, on_error: Option<ErrorCb>) -> Source {
        Source {
            kind,
            name,
            want,
            tx,
            on_error,
            stream: None,
            lost: Default::default(),
            from: want,
            resampler: Resampler::new(want.rate, want.rate, want.channels as usize),
            retry_at: Instant::now(),
            told: false,
        }
    }

    fn open(&mut self, name: Option<&str>) -> Result<(), String> {
        let d = device(self.kind, name).ok_or("sin dispositivo")?;
        let c = config(self.kind, &d).ok_or("sin configuración")?;
        let from = Format { rate: c.sample_rate().0, channels: c.channels() };
        let cfg: cpal::StreamConfig = c.config();
        let lost = Arc::new(AtomicBool::new(false));
        let (tx, flag) = (self.tx.clone(), lost.clone());
        use cpal::SampleFormat as F;
        let s = match c.sample_format() {
            F::F32 => build::<f32>(&d, &cfg, tx, flag),
            F::F64 => build::<f64>(&d, &cfg, tx, flag),
            F::I16 => build::<i16>(&d, &cfg, tx, flag),
            F::I32 => build::<i32>(&d, &cfg, tx, flag),
            F::U16 => build::<u16>(&d, &cfg, tx, flag),
            F::U8 => build::<u8>(&d, &cfg, tx, flag),
            F::I8 => build::<i8>(&d, &cfg, tx, flag),
            other => Err(format!("formato no soportado {other:?}")),
        }?;
        s.play().map_err(|e| e.to_string())?;
        if from.rate != self.want.rate {
            // The cached format was stale: resample to the rate ffmpeg expects
            // and refresh the cache for the next recording.
            log::warn!("recording audio {:?}: device rate {} != {}; resampling", self.kind, from.rate, self.want.rate);
            self.forget_format();
        }
        self.stream = Some(s);
        self.lost = lost;
        self.from = from;
        self.resampler = Resampler::new(from.rate, self.want.rate, self.want.channels as usize);
        Ok(())
    }

    fn forget_format(&self) {
        FORMATS.lock().get_or_insert_with(HashMap::new).remove(&(self.kind, self.name.clone()));
    }

    /// First open. A device that fails still feeds silence, so the recording
    /// keeps its audio track and its timing.
    fn start(&mut self) -> Option<String> {
        let e = self.open(self.name.clone().as_deref()).err()?;
        log::warn!("recording audio {:?}: {e}; writing silence", self.kind);
        self.forget_format();
        self.tell(&e);
        self.retry_at = Instant::now() + REOPEN_EVERY;
        Some(e)
    }

    fn tell(&mut self, why: &str) {
        if !std::mem::replace(&mut self.told, true) {
            if let Some(cb) = &self.on_error {
                cb(self.kind, why);
            }
        }
    }

    /// Bring a lost device back: the same one, else the default. The user hears
    /// about it only when the first try finds nothing.
    fn keep_open(&mut self) {
        if self.stream.is_some() && !self.lost.load(Ordering::Relaxed) {
            return;
        }
        let now = Instant::now();
        if self.stream.take().is_some() {
            log::warn!("recording audio {:?}: the device went away", self.kind);
            self.retry_at = now;
        }
        if now < self.retry_at {
            return;
        }
        let name = self.name.clone();
        let r = match &name {
            Some(n) => self.open(Some(n.as_str())).or_else(|_| self.open(None)),
            None => self.open(None),
        };
        match r {
            Ok(()) => log::info!("recording audio {:?}: capturing again", self.kind),
            Err(e) => {
                self.tell(&e);
                self.retry_at = Instant::now() + REOPEN_EVERY;
            }
        }
    }

    /// Device samples → what ffmpeg expects.
    fn convert(&mut self, samples: &[f32]) -> Vec<f32> {
        self.resampler.process(&remap(samples, self.from.channels, self.want.channels))
    }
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

/// How long a source may deliver nothing before its place is filled with
/// silence. Loopback is quiet whenever no app plays sound. A microphone that
/// stalls usually delivers what it missed, but ffmpeg holds the video back
/// while the audio is behind, so not for long either.
fn idle_slack_ms(kind: Kind) -> u64 {
    match kind {
        Kind::System => 60,
        Kind::Mic => 250,
    }
}

/// Sound held while waiting for the video's time zero, which is in the past by
/// the time it is known.
const HOLD: Duration = Duration::from_secs(10);

/// The end of the pipe ffmpeg reads, with the copy for the transcript.
struct Sink {
    pipe: PipeServer,
    tee: Option<WavTee>,
    fmt: Format,
    bytes: Vec<u8>,
    frames: u64,
}

impl Sink {
    fn write(&mut self, samples: &[f32]) -> bool {
        if let Some(t) = &self.tee {
            if let Some(w) = t.lock().as_mut() {
                w.write(samples, self.fmt);
            }
        }
        self.frames += (samples.len() / self.fmt.channels.max(1) as usize) as u64;
        self.bytes.clear();
        self.bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        self.pipe.write_all(&self.bytes).is_ok()
    }

    /// `frames` of silence, in pieces, so a stop is noticed in between when
    /// there is more than a second of it.
    fn silence(&mut self, frames: u64, stop: &AtomicBool) -> bool {
        let short = frames <= self.fmt.rate as u64;
        chunk_frames(frames, self.fmt.rate, PAD_CHUNK_MS)
            .into_iter()
            .all(|n| (short || !stop.load(Ordering::Relaxed)) && self.write(&vec![0.0; n as usize * self.fmt.channels as usize]))
    }
}

#[allow(clippy::too_many_arguments)]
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
    let mut st = FeedStats {
        kind: Some(kind),
        rate: fmt.rate,
        ..Default::default()
    };
    let (tx, rx) = sync_channel::<Chunk>(512);
    let mut source = Source::new(kind, name, fmt, tx, on_error);
    st.error = source.start();

    let t_wait = Instant::now();
    if pipe.connect().is_err() || stop.load(Ordering::Relaxed) {
        return st;
    }
    log::debug!("recording audio {kind:?}: pipe connected after {} ms", t_wait.elapsed().as_millis());
    pump(&mut source, &rx, Sink { pipe, tee, fmt, bytes: Vec::new(), frames: 0 }, &gate, &stop, &mut st);
    st
}

/// Sound from the device to ffmpeg, from the moment it opened the pipe.
fn pump(source: &mut Source, rx: &Receiver<Chunk>, mut sink: Sink, gate: &Gate, stop: &AtomicBool, st: &mut FeedStats) {
    let (kind, fmt, connected) = (source.kind, sink.fmt, Instant::now());
    let ch = (fmt.channels as usize).max(1);

    // Primer: 2 ms of silence lets ffmpeg finish probing this input.
    if !sink.write(&vec![0.0; (fmt.rate as usize / 500).max(1) * ch]) {
        return;
    }

    let mut held: VecDeque<Chunk> = VecDeque::new();
    let zero = loop {
        // Read before the gate: a stop opens it first when there is a picture.
        let stopping = stop.load(Ordering::Acquire);
        if let Some(t) = gate.opened() {
            break t;
        }
        if stopping {
            return;
        }
        if let Ok(c) = rx.recv_timeout(Duration::from_millis(20)) {
            held.push_back(c);
            while held.front().is_some_and(|c| c.at.elapsed() > HOLD) {
                held.pop_front();
            }
        }
    };
    st.gate_wait_ms = connected.elapsed().as_millis() as u64;

    let mut track = Timeline::new(zero, fmt.rate);
    let mut ok = true;
    let mut end: Option<Instant> = None;
    while ok {
        if end.is_none() && stop.load(Ordering::Acquire) {
            end = Some(Instant::now());
        }
        let next = held.pop_front().or_else(|| match end {
            // What was captured before the stop still belongs to the video.
            Some(_) => rx.try_recv().ok(),
            None => rx.recv_timeout(Duration::from_millis(20)).ok(),
        });
        if end.is_some_and(|e| next.as_ref().is_none_or(|c| c.at >= e)) {
            break;
        }
        let silence = match next {
            Some(c) => {
                let buf = source.convert(&c.samples);
                if kind == Kind::Mic {
                    MIC_LEVEL.store(chunk_level(&buf).to_bits(), Ordering::Relaxed);
                }
                let p = track.place(c.at, (buf.len() / ch) as u64);
                ok = sink.silence(p.silence, stop) && sink.write(&buf[p.skip as usize * ch..]);
                p.silence
            }
            None => {
                let n = track.idle(Instant::now(), idle_slack_ms(kind));
                ok = sink.silence(n, stop);
                n
            }
        };
        st.padded_frames += silence;
        if end.is_none() {
            source.keep_open();
        }
    }
    if kind == Kind::Mic {
        MIC_LEVEL.store(0, Ordering::Relaxed);
    }
    st.written_frames = sink.frames;
    st.drift_ms = track.drift_ms(Instant::now());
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
    fn only_the_microphone_alone_is_voice() {
        assert!(voice_only(&sources("mic", None, None)));
        assert!(!voice_only(&sources("both", None, None)));
        assert!(!voice_only(&sources("system", None, None)));
        assert!(!voice_only(&sources("none", None, None)));
    }

    #[test]
    fn gate_opens_once() {
        let g = Gate::default();
        assert_eq!(g.opened(), None);
        let t = Instant::now();
        g.open(t);
        g.open(t + Duration::from_secs(1));
        assert_eq!(g.opened(), Some(t));
    }

    /// Runs a feed that is told to stop before it reads anything, with sound
    /// already waiting. Returns the samples ffmpeg would get after the primer.
    #[cfg(windows)]
    fn stopped_at_once(zero: Option<Instant>, sound: Vec<Chunk>) -> Vec<f32> {
        let fmt = Format { rate: 1000, channels: 1 };
        let pipe = PipeServer::create("test").unwrap();
        let name = pipe.name.clone();
        let reader = std::thread::spawn(move || std::fs::read(name).unwrap());
        pipe.connect().unwrap();
        let (tx, rx) = sync_channel(16);
        sound.into_iter().for_each(|c| tx.send(c).unwrap());
        let gate = Gate::default();
        zero.into_iter().for_each(|t| gate.open(t));
        let sink = Sink { pipe, tee: None, fmt, bytes: Vec::new(), frames: 0 };
        let mut source = Source::new(Kind::System, None, fmt, tx, None);
        pump(&mut source, &rx, sink, &gate, &AtomicBool::new(true), &mut FeedStats::default());
        let bytes = reader.join().unwrap();
        bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).skip(2).collect()
    }

    /// A recording stopped right after it began keeps its sound, in its place.
    #[test]
    #[cfg(windows)]
    fn sound_captured_before_the_stop_is_written() {
        let zero = Instant::now().checked_sub(Duration::from_millis(100)).unwrap();
        let chunk = |ms, v| Chunk { at: zero + Duration::from_millis(ms), samples: vec![v; 10] };
        let got = stopped_at_once(Some(zero), vec![chunk(30, 0.5), chunk(40, 0.25)]);
        assert_eq!(got, [vec![0.0; 30], vec![0.5; 10], vec![0.25; 10]].concat());
        // Without a picture there is nothing to put it next to.
        assert!(stopped_at_once(None, vec![chunk(30, 0.5)]).is_empty());
    }

    #[test]
    fn a_buffer_is_as_old_as_the_device_says_within_reason() {
        let now = Instant::now() + Duration::from_secs(60);
        let ms = Duration::from_millis;
        assert_eq!(captured_at(now, Some(ms(35)), ms(10)), now - ms(35));
        // It cannot be newer than its own first sample.
        assert_eq!(captured_at(now, Some(ms(0)), ms(10)), now - ms(10));
        assert_eq!(captured_at(now, None, ms(10)), now - ms(10));
        assert_eq!(captured_at(now, Some(Duration::from_secs(9000)), ms(10)), now - ms(10));
    }

    /// The copy for the transcript needs no conversion afterwards, and a
    /// segment captured in another format still plays at the right speed.
    #[test]
    fn the_voice_copy_is_16_khz_mono_whatever_the_device_delivers() {
        let p = std::env::temp_dir().join(format!("ls-mic-{}.wav", uuid::Uuid::new_v4().simple()));
        let a = Format { rate: 48_000, channels: 2 };
        let b = Format { rate: 44_100, channels: 1 };
        let t = wav_tee(&p, a).unwrap();
        t.lock().as_mut().unwrap().write(&vec![0.5; 48_000 * 2], a);
        t.lock().as_mut().unwrap().write(&vec![0.5; 44_100], b);
        close_tee(&t);
        let mut r = hound::WavReader::open(&p).unwrap();
        let spec = r.spec();
        assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (1, 16_000, 16));
        let s: Vec<i16> = r.samples::<i16>().map(Result::unwrap).collect();
        assert!((s.len() as i64 - 32_000).abs() <= 4, "{}", s.len());
        assert!(s[100..].iter().all(|v| (v - 16_383).abs() <= 2));
        let _ = std::fs::remove_file(p);
    }
}
