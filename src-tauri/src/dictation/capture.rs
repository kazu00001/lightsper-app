//! Microphone capture on its own thread (cpal streams are not `Send`).
//!
//! Two modes (setting `keep_mic_ready`):
//! - **Ready** (default): the stream stays open while the app runs, so the
//!   hotkey starts capturing instantly. Wireless headsets otherwise need
//!   ~0.8 s to wake up after the stream opens and deliver silence meanwhile,
//!   which cut the first words. While idle the callback keeps only the last
//!   `PRE_ROLL_MS` in memory (never written anywhere); a new session starts
//!   with them, so speech that began with the key press is kept.
//! - **On demand**: the stream opens on the hotkey and closes when the session
//!   ends, so the microphone is never live outside a dictation.
//!
//! The audio callback only copies samples; processing happens on the session
//! thread.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use once_cell::sync::Lazy;
use parking_lot::Mutex;

/// Audio kept from just before the hotkey (ready mode).
const PRE_ROLL_MS: u32 = 300;
/// A ready stream with no callback for this long is considered dead
/// (e.g. after the PC slept) and is reopened.
const STALE_AFTER: Duration = Duration::from_millis(500);

/// Last `cap` samples seen while idle (ready mode pre-roll).
#[derive(Default)]
pub struct PreRoll {
    samples: VecDeque<f32>,
    last_push: Option<Instant>,
}

impl PreRoll {
    pub fn push(&mut self, mono: &[f32], cap: usize, now: Instant) {
        self.samples.extend(mono.iter().copied());
        let extra = self.samples.len().saturating_sub(cap);
        self.samples.drain(..extra);
        self.last_push = Some(now);
    }

    /// The buffered audio when it is fresh (pushed within `max_age`), else
    /// nothing. Always empties the buffer.
    pub fn take(&mut self, now: Instant, max_age: Duration) -> Vec<f32> {
        let fresh = self.last_push.is_some_and(|t| now.saturating_duration_since(t) <= max_age);
        let out: Vec<f32> = self.samples.drain(..).collect();
        self.last_push = None;
        if fresh {
            out
        } else {
            Vec::new()
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.last_push = None;
    }
}

/// Session audio and idle pre-roll share one lock, so the switch from idle to
/// capturing (in `begin`) never drops or duplicates a callback.
#[derive(Default)]
struct Audio {
    buf: Vec<f32>,
    pre: PreRoll,
}

pub struct Shared {
    capturing: AtomicBool,
    muted: AtomicBool,
    got_first: AtomicBool,
    peak_bits: AtomicU32,
    rate: AtomicU32,
    audio: Mutex<Audio>,
    first_sample: Mutex<Option<Instant>>,
    /// First sample that is not digital silence (a waking or noise-gated
    /// headset delivers exact zeros before real audio).
    first_signal: Mutex<Option<Instant>>,
    last_callback: Mutex<Option<Instant>>,
    error: Mutex<Option<String>>,
}

static SHARED: Lazy<Arc<Shared>> = Lazy::new(|| {
    Arc::new(Shared {
        capturing: AtomicBool::new(false),
        muted: AtomicBool::new(false),
        got_first: AtomicBool::new(false),
        peak_bits: AtomicU32::new(0),
        rate: AtomicU32::new(48_000),
        audio: Mutex::new(Audio::default()),
        first_sample: Mutex::new(None),
        first_signal: Mutex::new(None),
        last_callback: Mutex::new(None),
        error: Mutex::new(None),
    })
});

static KEEP_READY: AtomicBool = AtomicBool::new(false);

enum Msg {
    /// Resolve the device and query its config (no stream) to warm WASAPI.
    Prewarm(Option<String>),
    /// Ready mode: make sure the stream is open.
    Warm(Option<String>),
    Open {
        device: Option<String>,
        reply: mpsc::Sender<Result<u32, String>>,
    },
    /// Session ended: close the stream unless the microphone is kept ready.
    Release,
    /// Device setting changed: drop the cached device and stream.
    Reset,
}

static TX: Lazy<Mutex<mpsc::Sender<Msg>>> = Lazy::new(|| {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("ct-audio".into())
        .spawn(move || audio_thread(rx))
        .expect("audio thread");
    Mutex::new(tx)
});

fn send(m: Msg) {
    let _ = TX.lock().send(m);
}

fn pre_roll_cap(rate: u32) -> usize {
    (rate as u64 * PRE_ROLL_MS as u64 / 1000) as usize
}

fn on_samples(sh: &Shared, mono: &[f32]) {
    if mono.is_empty() {
        return;
    }
    let now = Instant::now();
    *sh.last_callback.lock() = Some(now);
    let mut audio = sh.audio.lock();
    // Idle (or paused): only the ready-mode pre-roll keeps anything.
    if !sh.capturing.load(Ordering::Acquire) {
        if KEEP_READY.load(Ordering::Relaxed) {
            let cap = pre_roll_cap(sh.rate.load(Ordering::Relaxed));
            audio.pre.push(mono, cap, now);
        }
        return;
    }
    if !sh.got_first.swap(true, Ordering::AcqRel) {
        *sh.first_sample.lock() = Some(now);
    }
    if sh.muted.load(Ordering::Relaxed) {
        audio.buf.extend(std::iter::repeat(0.0).take(mono.len()));
        return;
    }
    let peak = super::dsp::peak(mono);
    if peak > 0.0 {
        let mut fs = sh.first_signal.lock();
        if fs.is_none() {
            *fs = Some(now);
        }
    }
    sh.peak_bits.fetch_max(peak.to_bits(), Ordering::Relaxed);
    audio.buf.extend_from_slice(mono);
}

fn build_typed<T>(device: &cpal::Device, cfg: &cpal::StreamConfig, sh: Arc<Shared>) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = cfg.channels.max(1) as usize;
    let err_sh = sh.clone();
    let mut mono: Vec<f32> = Vec::with_capacity(4096);
    device.build_input_stream(
        cfg,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            mono.clear();
            let inv = 1.0 / channels as f32;
            mono.extend(data.chunks_exact(channels).map(|f| f.iter().map(|&x| x.to_sample::<f32>()).sum::<f32>() * inv));
            on_samples(&sh, &mono);
        },
        move |err| {
            log::warn!("mic stream error: {err}");
            *err_sh.error.lock() = Some(err.to_string());
        },
        None,
    )
}

fn open_stream(device: &cpal::Device) -> Result<(cpal::Stream, u32), String> {
    let t0 = Instant::now();
    let sc = device.default_input_config().map_err(|e| e.to_string())?;
    let rate = sc.sample_rate().0;
    let cfg: cpal::StreamConfig = sc.config();
    SHARED.rate.store(rate, Ordering::Relaxed);
    SHARED.audio.lock().pre.clear();
    let sh = SHARED.clone();
    use cpal::SampleFormat as F;
    let stream = match sc.sample_format() {
        F::F32 => build_typed::<f32>(device, &cfg, sh),
        F::I16 => build_typed::<i16>(device, &cfg, sh),
        F::U16 => build_typed::<u16>(device, &cfg, sh),
        F::I32 => build_typed::<i32>(device, &cfg, sh),
        F::U8 => build_typed::<u8>(device, &cfg, sh),
        F::I8 => build_typed::<i8>(device, &cfg, sh),
        F::F64 => build_typed::<f64>(device, &cfg, sh),
        other => return Err(format!("unsupported sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    log::info!(
        "mic open: '{}' {} Hz {}ch in {} ms",
        device.name().unwrap_or_default(),
        rate,
        cfg.channels,
        t0.elapsed().as_millis()
    );
    Ok((stream, rate))
}

fn resolve(name: Option<&str>, cache: &mut Option<(String, cpal::Device)>) -> Option<cpal::Device> {
    match name {
        // Default endpoint lookup is a single cheap call; always fresh so a
        // newly plugged headset is used.
        None => crate::platform::audio::input_device(None),
        Some(n) => {
            if let Some((cn, d)) = cache.as_ref() {
                if cn == n {
                    return Some(d.clone());
                }
            }
            let d = crate::platform::audio::input_device(Some(n))?;
            *cache = Some((n.to_string(), d.clone()));
            Some(d)
        }
    }
}

struct Open {
    /// Held only to keep the stream alive (dropping it closes the mic).
    _stream: cpal::Stream,
    /// The setting it was opened for (`None` = system default).
    key: Option<String>,
    /// The device it actually uses.
    name: String,
    rate: u32,
}

/// The open stream can serve a session for `device`: same setting, no error,
/// still delivering audio, and (for the system default) still the default.
fn reusable(o: &Open, device: &Option<String>) -> bool {
    if o.key != *device || SHARED.error.lock().is_some() {
        return false;
    }
    let alive = SHARED
        .last_callback
        .lock()
        .is_some_and(|t| t.elapsed() <= STALE_AFTER);
    if !alive {
        return false;
    }
    if device.is_none() {
        let default = crate::platform::audio::input_device(None).and_then(|d| d.name().ok());
        if default.as_deref() != Some(o.name.as_str()) {
            return false;
        }
    }
    true
}

fn open_for(device: &Option<String>, cache: &mut Option<(String, cpal::Device)>) -> Result<Open, String> {
    *SHARED.error.lock() = None;
    *SHARED.last_callback.lock() = None;
    let first = resolve(device.as_deref(), cache).ok_or_else(|| "no input device".to_string())?;
    let (d, res) = match open_stream(&first) {
        Ok(r) => (first, Ok(r)),
        Err(e) => {
            // Cached device may be stale (unplugged/replugged): resolve again once.
            *cache = None;
            match resolve(device.as_deref(), cache) {
                Some(d2) => {
                    let r = open_stream(&d2);
                    (d2, r)
                }
                None => (first, Err(e)),
            }
        }
    };
    let (stream, rate) = res?;
    Ok(Open { _stream: stream, key: device.clone(), name: d.name().unwrap_or_default(), rate })
}

fn audio_thread(rx: mpsc::Receiver<Msg>) {
    let mut stream: Option<Open> = None;
    let mut cache: Option<(String, cpal::Device)> = None;
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Prewarm(name) => {
                let t0 = Instant::now();
                if let Some(d) = resolve(name.as_deref(), &mut cache) {
                    let _ = d.default_input_config();
                }
                log::info!("mic prewarm in {} ms", t0.elapsed().as_millis());
            }
            Msg::Warm(device) => {
                if !KEEP_READY.load(Ordering::Relaxed) || stream.as_ref().is_some_and(|o| reusable(o, &device)) {
                    continue;
                }
                stream = None;
                match open_for(&device, &mut cache) {
                    Ok(o) => stream = Some(o),
                    Err(e) => log::warn!("mic ready: {e}"),
                }
            }
            Msg::Open { device, reply } => {
                if let Some(o) = stream.as_ref().filter(|o| reusable(o, &device)) {
                    let _ = reply.send(Ok(o.rate));
                    continue;
                }
                stream = None;
                match open_for(&device, &mut cache) {
                    Ok(o) => {
                        let _ = reply.send(Ok(o.rate));
                        stream = Some(o);
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Msg::Release => {
                // A new session may already be capturing (its Open is queued
                // right behind this Release): close only when idle.
                if !KEEP_READY.load(Ordering::Relaxed) && !SHARED.capturing.load(Ordering::Acquire) {
                    stream = None;
                }
            }
            Msg::Reset => {
                stream = None;
                cache = None;
                SHARED.audio.lock().pre.clear();
            }
        }
    }
}

// ------------------------------------------------------------- public ----

pub fn prewarm(device: Option<String>) {
    send(Msg::Prewarm(device));
}

/// Apply the "micrófono siempre listo" setting for `device`.
pub fn set_keep_ready(on: bool, device: Option<String>) {
    let was = KEEP_READY.swap(on, Ordering::Relaxed);
    if on {
        send(Msg::Warm(device));
    } else if was {
        // Close the idle stream; a running session keeps its own until it ends.
        if !SHARED.capturing.load(Ordering::Acquire) {
            send(Msg::Release);
        }
    }
}

/// Re-open the ready stream if it died (device change, sleep). Cheap when it
/// is healthy; called periodically.
pub fn keep_alive(device: Option<String>) {
    if KEEP_READY.load(Ordering::Relaxed) && !SHARED.capturing.load(Ordering::Acquire) {
        send(Msg::Warm(device));
    }
}

pub fn reset() {
    send(Msg::Reset);
}

/// Start capturing. Returns a receiver for the stream-open result (device
/// sample rate) so the caller can show feedback while the stream opens.
pub fn begin(device: Option<String>) -> mpsc::Receiver<Result<u32, String>> {
    let sh = &*SHARED;
    sh.muted.store(false, Ordering::Relaxed);
    sh.peak_bits.store(0, Ordering::Relaxed);
    sh.got_first.store(false, Ordering::Relaxed);
    *sh.first_sample.lock() = None;
    *sh.first_signal.lock() = None;
    {
        let mut audio = sh.audio.lock();
        let pre = audio.pre.take(Instant::now(), Duration::from_millis(100));
        if !pre.is_empty() {
            let peak = super::dsp::peak(&pre);
            sh.peak_bits.fetch_max(peak.to_bits(), Ordering::Relaxed);
            log::info!("mic: started with {} ms of pre-roll", pre.len() as u64 * 1000 / sh.rate.load(Ordering::Relaxed).max(1) as u64);
        }
        audio.buf = pre;
        sh.capturing.store(true, Ordering::Release);
    }
    let (tx, rx) = mpsc::channel();
    send(Msg::Open { device, reply: tx });
    rx
}

pub fn set_paused(paused: bool) {
    SHARED.capturing.store(!paused, Ordering::Release);
}

pub fn set_muted(m: bool) {
    SHARED.muted.store(m, Ordering::Relaxed);
}

/// Stop capturing; the stream closes unless the microphone is kept ready.
pub fn end() {
    SHARED.capturing.store(false, Ordering::Release);
    send(Msg::Release);
}

/// Take everything captured since the last call (mono, device rate).
pub fn drain() -> Vec<f32> {
    std::mem::take(&mut SHARED.audio.lock().buf)
}

/// Peak since the last call.
pub fn take_peak() -> f32 {
    f32::from_bits(SHARED.peak_bits.swap(0, Ordering::Relaxed))
}

pub fn first_sample_at() -> Option<Instant> {
    *SHARED.first_sample.lock()
}

/// When the first non-zero sample arrived (latency log).
pub fn first_signal_at() -> Option<Instant> {
    *SHARED.first_signal.lock()
}

pub fn stream_error() -> Option<String> {
    SHARED.error.lock().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_roll_keeps_only_the_last_samples() {
        let now = Instant::now();
        let mut p = PreRoll::default();
        p.push(&[1.0, 2.0, 3.0], 4, now);
        p.push(&[4.0, 5.0, 6.0], 4, now);
        assert_eq!(p.take(now, Duration::from_millis(100)), vec![3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn take_empties_the_pre_roll() {
        let now = Instant::now();
        let mut p = PreRoll::default();
        p.push(&[1.0, 2.0], 4, now);
        let _ = p.take(now, Duration::from_millis(100));
        assert!(p.take(now, Duration::from_millis(100)).is_empty());
    }

    #[test]
    fn stale_pre_roll_is_dropped() {
        // Audio from a stream that stopped long ago (e.g. the previous
        // session's tail) must never be prepended to a new one.
        let then = Instant::now();
        let mut p = PreRoll::default();
        p.push(&[1.0, 2.0], 4, then);
        let later = then + Duration::from_secs(2);
        assert!(p.take(later, Duration::from_millis(100)).is_empty());
    }

    #[test]
    fn pre_roll_cap_is_300_ms_of_the_device_rate() {
        assert_eq!(pre_roll_cap(16_000), 4_800);
        assert_eq!(pre_roll_cap(48_000), 14_400);
    }
}
