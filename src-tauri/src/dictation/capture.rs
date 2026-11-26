//! Microphone capture on its own thread (cpal streams are not `Send`).
//!
//! Latency (S0): the audio thread resolves the device and warms WASAPI at
//! startup, so opening a stream on the hotkey costs one `build_input_stream`
//! (~20–50 ms). After a session the stream stays open for `WARM_GRACE` so
//! back-to-back dictations start instantly, with a 200 ms pre-roll so words
//! spoken together with the hotkey are kept. The audio callback only copies
//! samples; all processing happens on the session thread.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use once_cell::sync::Lazy;
use parking_lot::Mutex;

/// Keep the stream open this long after a session (instant restart).
const WARM_GRACE: Duration = Duration::from_secs(20);
const PREROLL_SECS: f32 = 0.2;

pub struct Shared {
    capturing: AtomicBool,
    muted: AtomicBool,
    got_first: AtomicBool,
    peak_bits: AtomicU32,
    rate: AtomicU32,
    buf: Mutex<Vec<f32>>,
    preroll: Mutex<VecDeque<f32>>,
    first_sample: Mutex<Option<Instant>>,
    error: Mutex<Option<String>>,
}

static SHARED: Lazy<Arc<Shared>> = Lazy::new(|| {
    Arc::new(Shared {
        capturing: AtomicBool::new(false),
        muted: AtomicBool::new(false),
        got_first: AtomicBool::new(false),
        peak_bits: AtomicU32::new(0),
        rate: AtomicU32::new(48_000),
        buf: Mutex::new(Vec::new()),
        preroll: Mutex::new(VecDeque::new()),
        first_sample: Mutex::new(None),
        error: Mutex::new(None),
    })
});

enum Msg {
    /// Resolve the device and query its config (no stream) to warm WASAPI.
    Prewarm(Option<String>),
    Open {
        device: Option<String>,
        reply: mpsc::Sender<Result<u32, String>>,
    },
    /// Session ended: keep the stream warm for a while.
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

fn on_samples(sh: &Shared, mono: &[f32]) {
    if mono.is_empty() {
        return;
    }
    if !sh.capturing.load(Ordering::Acquire) {
        let mut p = sh.preroll.lock();
        if !sh.capturing.load(Ordering::Acquire) {
            let cap = (sh.rate.load(Ordering::Relaxed) as f32 * PREROLL_SECS) as usize;
            p.extend(mono.iter().copied());
            let extra = p.len().saturating_sub(cap);
            p.drain(..extra);
            return;
        }
    }
    if !sh.got_first.swap(true, Ordering::AcqRel) {
        *sh.first_sample.lock() = Some(Instant::now());
    }
    if sh.muted.load(Ordering::Relaxed) {
        sh.buf.lock().extend(std::iter::repeat(0.0).take(mono.len()));
        return;
    }
    let peak = super::dsp::peak(mono);
    sh.peak_bits.fetch_max(peak.to_bits(), Ordering::Relaxed);
    sh.buf.lock().extend_from_slice(mono);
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
    let sc = device.default_input_config().map_err(|e| e.to_string())?;
    let rate = sc.sample_rate().0;
    let cfg: cpal::StreamConfig = sc.config();
    SHARED.rate.store(rate, Ordering::Relaxed);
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

fn audio_thread(rx: mpsc::Receiver<Msg>) {
    let mut stream: Option<(cpal::Stream, Option<String>, u32)> = None;
    let mut cache: Option<(String, cpal::Device)> = None;
    let mut idle_since: Option<Instant> = None;
    loop {
        let wait = match (&stream, idle_since) {
            (Some(_), Some(t)) => WARM_GRACE.saturating_sub(t.elapsed()),
            _ => Duration::from_secs(3600),
        };
        match rx.recv_timeout(wait) {
            Ok(Msg::Prewarm(name)) => {
                let t0 = Instant::now();
                if let Some(d) = resolve(name.as_deref(), &mut cache) {
                    let _ = d.default_input_config();
                }
                log::info!("mic prewarm in {} ms", t0.elapsed().as_millis());
            }
            Ok(Msg::Open { device, reply }) => {
                idle_since = None;
                let healthy = SHARED.error.lock().is_none();
                if let Some((_, key, rate)) = &stream {
                    if *key == device && healthy {
                        let _ = reply.send(Ok(*rate));
                        continue;
                    }
                }
                stream = None;
                *SHARED.error.lock() = None;
                let res = match resolve(device.as_deref(), &mut cache) {
                    None => Err("no input device".to_string()),
                    Some(d) => open_stream(&d).or_else(|e| {
                        // Cached device may be stale (unplugged/replugged): resolve again once.
                        cache = None;
                        match resolve(device.as_deref(), &mut cache) {
                            Some(d2) => open_stream(&d2),
                            None => Err(e),
                        }
                    }),
                };
                match res {
                    Ok((s, rate)) => {
                        stream = Some((s, device, rate));
                        let _ = reply.send(Ok(rate));
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Ok(Msg::Release) => idle_since = Some(Instant::now()),
            Ok(Msg::Reset) => {
                stream = None;
                cache = None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !SHARED.capturing.load(Ordering::Acquire) && idle_since.map(|t| t.elapsed() >= WARM_GRACE).unwrap_or(false) {
                    stream = None;
                    idle_since = None;
                    SHARED.preroll.lock().clear();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

// ------------------------------------------------------------- public ----

pub fn prewarm(device: Option<String>) {
    send(Msg::Prewarm(device));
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
    {
        let mut buf = sh.buf.lock();
        buf.clear();
        let mut pre = sh.preroll.lock();
        buf.extend(pre.drain(..));
        sh.capturing.store(true, Ordering::Release);
    }
    let (tx, rx) = mpsc::channel();
    send(Msg::Open { device, reply: tx });
    rx
}

pub fn set_paused(paused: bool) {
    let sh = &*SHARED;
    if paused {
        sh.capturing.store(false, Ordering::Release);
    } else {
        let _g = sh.buf.lock();
        sh.preroll.lock().clear();
        sh.capturing.store(true, Ordering::Release);
    }
}

pub fn set_muted(m: bool) {
    SHARED.muted.store(m, Ordering::Relaxed);
}

/// Stop capturing (stream stays warm for `WARM_GRACE`).
pub fn end() {
    SHARED.capturing.store(false, Ordering::Release);
    send(Msg::Release);
}

/// Take everything captured since the last call (mono, device rate).
pub fn drain() -> Vec<f32> {
    std::mem::take(&mut *SHARED.buf.lock())
}

/// Peak since the last call.
pub fn take_peak() -> f32 {
    f32::from_bits(SHARED.peak_bits.swap(0, Ordering::Relaxed))
}

pub fn first_sample_at() -> Option<Instant> {
    *SHARED.first_sample.lock()
}

pub fn stream_error() -> Option<String> {
    SHARED.error.lock().clone()
}
