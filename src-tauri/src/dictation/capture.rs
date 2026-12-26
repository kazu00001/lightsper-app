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
/// A stream opened this recently is alive even before its first callback
/// (slow Windows audio calls otherwise made queued checks reopen it again).
const OPEN_GRACE: Duration = Duration::from_millis(500);
/// After a failed ready check, wait this long before trying again.
const WARM_RETRY_AFTER_FAILURE: Duration = Duration::from_secs(30);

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
/// capturing (in `claim`) never drops or duplicates a callback.
#[derive(Default)]
struct Audio {
    buf: Vec<f32>,
    pre: PreRoll,
    /// The dictation (its generation) the microphone was last given to. One
    /// that was cancelled while its stream opened ends late: it must not turn
    /// off, or empty, the one that started after it.
    owner: u64,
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

fn shared() -> Arc<Shared> {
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
}

static SHARED: Lazy<Arc<Shared>> = Lazy::new(shared);

static KEEP_READY: AtomicBool = AtomicBool::new(false);
/// A ready check is already queued: `keep_alive` adds no more behind it.
static WARM_PENDING: AtomicBool = AtomicBool::new(false);
/// Set from `begin` to `end`, paused or not (`capturing` drops on pause).
static IN_SESSION: AtomicBool = AtomicBool::new(false);
/// The chosen mic that is missing while the default one is in use.
static FALLBACK: Mutex<Option<String>> = Mutex::new(None);
static FALLBACK_NOTIFIED: Mutex<Option<String>> = Mutex::new(None);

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

impl Msg {
    fn kind(&self) -> &'static str {
        match self {
            Msg::Prewarm(_) => "prewarm",
            Msg::Warm(_) => "warm",
            Msg::Open { .. } => "open",
            Msg::Release => "release",
            Msg::Reset => "reset",
        }
    }
}

/// Messages that piled up behind a slow audio call: drop the ones a later
/// message makes pointless (a ready check followed by another check, a hotkey
/// open or a reset; a prewarm followed by another or a reset).
fn coalesce(batch: Vec<Msg>) -> Vec<Msg> {
    let kinds: Vec<&'static str> = batch.iter().map(Msg::kind).collect();
    batch
        .into_iter()
        .enumerate()
        .filter(|(i, m)| {
            let later = &kinds[i + 1..];
            match m {
                Msg::Warm(_) => !later.iter().any(|k| matches!(*k, "warm" | "open" | "reset")),
                Msg::Prewarm(_) => !later.iter().any(|k| matches!(*k, "prewarm" | "reset")),
                _ => true,
            }
        })
        .map(|(_, m)| m)
        .collect()
}

/// Failed ready checks: logged when the failure changes, retried slowly.
#[derive(Default)]
struct WarmBackoff {
    last: Option<String>,
    retry_at: Option<Instant>,
}

impl WarmBackoff {
    fn blocked(&self, now: Instant) -> bool {
        self.retry_at.is_some_and(|t| now < t)
    }

    /// Records a failure; true when it is worth a log line.
    fn failed(&mut self, msg: &str, now: Instant) -> bool {
        self.retry_at = Some(now + WARM_RETRY_AFTER_FAILURE);
        let news = self.last.as_deref() != Some(msg);
        self.last = Some(msg.to_string());
        news
    }

    /// True when this success follows a failure.
    fn recovered(&mut self) -> bool {
        self.retry_at = None;
        self.last.take().is_some()
    }

    fn clear(&mut self) {
        self.retry_at = None;
        self.last = None;
    }
}

/// The toast to show when the chosen mic is missing: once per missing mic.
fn fallback_notice(notified: &mut Option<String>, current: Option<&str>) -> Option<String> {
    match current {
        None => {
            *notified = None;
            None
        }
        Some(c) if notified.as_deref() == Some(c) => None,
        Some(c) => {
            *notified = Some(c.to_string());
            Some(c.to_string())
        }
    }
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

/// The device for `name` and whether it is the chosen one (`false` = the
/// chosen mic is missing and the default stands in; never cached).
fn resolve(name: Option<&str>, cache: &mut Option<(String, cpal::Device)>) -> Option<(cpal::Device, bool)> {
    match name {
        // Default endpoint lookup is a single cheap call; always fresh so a
        // newly plugged headset is used.
        None => crate::platform::audio::input_device(None).map(|d| (d, true)),
        Some(n) => {
            if let Some((cn, d)) = cache.as_ref() {
                if cn == n {
                    return Some((d.clone(), true));
                }
            }
            if let Some(d) = crate::platform::audio::input_device_exact(n) {
                *cache = Some((n.to_string(), d.clone()));
                return Some((d, true));
            }
            crate::platform::audio::input_device(None).map(|d| (d, false))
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
    /// The chosen mic that was missing when this stream opened.
    fallback: Option<String>,
    opened_at: Instant,
    rate: u32,
}

/// What decides whether an open stream can serve the next session.
struct ReuseFacts {
    same_key: bool,
    errored: bool,
    since_callback: Option<Duration>,
    since_open: Duration,
    /// Opened for the system default, which is now another device.
    default_changed: bool,
    /// Opened as a fallback, and the chosen mic is available again.
    named_available: bool,
}

fn reuse_decision(f: &ReuseFacts) -> bool {
    if !f.same_key || f.errored || f.default_changed || f.named_available {
        return false;
    }
    f.since_open < OPEN_GRACE || f.since_callback.is_some_and(|d| d <= STALE_AFTER)
}

/// The open stream can serve a session for `device`. `check_named` also looks
/// for the chosen mic when a fallback is in use (an enumeration: skipped on
/// the hotkey path).
fn reusable(o: &Open, device: &Option<String>, check_named: bool) -> bool {
    let default_changed = device.is_none() && {
        let default = crate::platform::audio::input_device(None).and_then(|d| d.name().ok());
        default.as_deref() != Some(o.name.as_str())
    };
    let named_available = check_named && o.fallback.as_deref().is_some_and(|n| crate::platform::audio::input_device_exact(n).is_some());
    reuse_decision(&ReuseFacts {
        same_key: o.key == *device,
        errored: SHARED.error.lock().is_some(),
        since_callback: SHARED.last_callback.lock().map(|t| t.elapsed()),
        since_open: o.opened_at.elapsed(),
        default_changed,
        named_available,
    })
}

fn open_for(device: &Option<String>, cache: &mut Option<(String, cpal::Device)>) -> Result<Open, String> {
    *SHARED.error.lock() = None;
    *SHARED.last_callback.lock() = None;
    let (first, mut exact) = resolve(device.as_deref(), cache).ok_or_else(|| "no input device".to_string())?;
    let (d, res) = match open_stream(&first) {
        Ok(r) => (first, Ok(r)),
        Err(e) => {
            // Cached device may be stale (unplugged/replugged): resolve again once.
            *cache = None;
            match resolve(device.as_deref(), cache) {
                Some((d2, ex2)) => {
                    exact = ex2;
                    let r = open_stream(&d2);
                    (d2, r)
                }
                None => (first, Err(e)),
            }
        }
    };
    let (stream, rate) = res?;
    let fallback = if exact { None } else { device.clone() };
    if let Some(n) = &fallback {
        log::warn!("mic: '{n}' not found, using the default microphone");
    }
    Ok(Open { _stream: stream, key: device.clone(), name: d.name().unwrap_or_default(), fallback, opened_at: Instant::now(), rate })
}

/// What can close or replace the open stream outside `Open`.
#[derive(Clone, Copy, Debug)]
enum StreamEvent {
    Warm,
    Release,
    Reset,
}

/// Whether `event` may close or replace the open stream.
/// A running session (paused included) keeps the stream it opened: its
/// resampler was built for that device's rate, so a swap would garble the rest
/// of the recording, and a close would lose it.
fn may_drop_stream(event: StreamEvent, keep_ready: bool, in_session: bool) -> bool {
    match event {
        StreamEvent::Warm => keep_ready && !in_session,
        StreamEvent::Release => !keep_ready && !in_session,
        StreamEvent::Reset => !in_session,
    }
}

fn audio_thread(rx: mpsc::Receiver<Msg>) {
    let mut stream: Option<Open> = None;
    let mut cache: Option<(String, cpal::Device)> = None;
    let mut backoff = WarmBackoff::default();
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        while let Ok(m) = rx.try_recv() {
            batch.push(m);
        }
        if batch.iter().any(|m| matches!(m, Msg::Warm(_))) {
            WARM_PENDING.store(false, Ordering::Release);
        }
        for msg in coalesce(batch) {
            match msg {
                Msg::Prewarm(name) => {
                    let t0 = Instant::now();
                    if let Some((d, _)) = resolve(name.as_deref(), &mut cache) {
                        let _ = d.default_input_config();
                    }
                    log::info!("mic prewarm in {} ms", t0.elapsed().as_millis());
                }
                Msg::Warm(device) => {
                    if !may_drop_stream(StreamEvent::Warm, KEEP_READY.load(Ordering::Relaxed), IN_SESSION.load(Ordering::Acquire)) || backoff.blocked(Instant::now()) {
                        continue;
                    }
                    if stream.as_ref().is_some_and(|o| reusable(o, &device, true)) {
                        continue;
                    }
                    stream = None;
                    match open_for(&device, &mut cache) {
                        Ok(o) => {
                            if backoff.recovered() {
                                log::info!("mic ready: back");
                            }
                            *FALLBACK.lock() = o.fallback.clone();
                            stream = Some(o);
                        }
                        Err(e) => {
                            if backoff.failed(&e, Instant::now()) {
                                log::warn!("mic ready: {e}");
                            }
                        }
                    }
                }
                Msg::Open { device, reply } => {
                    if let Some(o) = stream.as_ref().filter(|o| reusable(o, &device, false)) {
                        let _ = reply.send(Ok(o.rate));
                        continue;
                    }
                    stream = None;
                    match open_for(&device, &mut cache) {
                        Ok(o) => {
                            backoff.clear();
                            *FALLBACK.lock() = o.fallback.clone();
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
                    if may_drop_stream(StreamEvent::Release, KEEP_READY.load(Ordering::Relaxed), IN_SESSION.load(Ordering::Acquire)) {
                        stream = None;
                    }
                }
                Msg::Reset => {
                    // A session keeps its stream; the next Open sees the new
                    // mic through `reusable` and reopens.
                    if may_drop_stream(StreamEvent::Reset, KEEP_READY.load(Ordering::Relaxed), IN_SESSION.load(Ordering::Acquire)) {
                        stream = None;
                    }
                    cache = None;
                    backoff.clear();
                    *FALLBACK.lock() = None;
                    SHARED.audio.lock().pre.clear();
                }
            }
        }
    }
}

// ------------------------------------------------------------- public ----

pub fn prewarm(device: Option<String>) {
    send(Msg::Prewarm(device));
}

/// The ready stream is open and delivering: a dictation that starts now
/// hears from its first instant.
pub fn is_live() -> bool {
    keep_ready() && SHARED.error.lock().is_none() && SHARED.last_callback.lock().is_some_and(|t| t.elapsed() <= STALE_AFTER)
}

/// Whether "Micrófono siempre listo" is on.
pub fn keep_ready() -> bool {
    KEEP_READY.load(Ordering::Relaxed)
}

/// Apply the "Micrófono siempre listo" setting for `device`.
pub fn set_keep_ready(on: bool, device: Option<String>) {
    let was = KEEP_READY.swap(on, Ordering::Relaxed);
    if on {
        send(Msg::Warm(device));
    } else if was {
        // Close the idle stream; a running session keeps its own until it ends.
        if !IN_SESSION.load(Ordering::Acquire) {
            send(Msg::Release);
        }
    }
}

/// Re-open the ready stream if it died (device change, sleep). Cheap when it
/// is healthy; called periodically.
pub fn keep_alive(device: Option<String>) {
    if KEEP_READY.load(Ordering::Relaxed) && !IN_SESSION.load(Ordering::Acquire) && !WARM_PENDING.swap(true, Ordering::AcqRel) {
        send(Msg::Warm(device));
    }
}

/// The name of the chosen mic when it is missing and the default is in use,
/// once per missing mic (for a toast).
pub fn take_fallback_notice() -> Option<String> {
    let current = FALLBACK.lock().clone();
    fallback_notice(&mut FALLBACK_NOTIFIED.lock(), current.as_deref())
}

pub fn reset() {
    send(Msg::Reset);
}

/// Give the microphone to the dictation `gen`, starting with the pre-roll.
fn claim(sh: &Shared, gen: u64) {
    sh.muted.store(false, Ordering::Relaxed);
    sh.peak_bits.store(0, Ordering::Relaxed);
    sh.got_first.store(false, Ordering::Relaxed);
    *sh.first_sample.lock() = None;
    *sh.first_signal.lock() = None;
    let mut audio = sh.audio.lock();
    let pre = audio.pre.take(Instant::now(), Duration::from_millis(100));
    if !pre.is_empty() {
        let peak = super::dsp::peak(&pre);
        sh.peak_bits.fetch_max(peak.to_bits(), Ordering::Relaxed);
        log::info!("mic: started with {} ms of pre-roll", pre.len() as u64 * 1000 / sh.rate.load(Ordering::Relaxed).max(1) as u64);
    }
    audio.buf = pre;
    audio.owner = gen;
    IN_SESSION.store(true, Ordering::Release);
    sh.capturing.store(true, Ordering::Release);
}

/// Take the microphone back from `gen`; false when a newer dictation has it.
fn let_go(sh: &Shared, gen: u64) -> bool {
    // The lock of `claim`: a start cannot land between the check and the
    // switch-off.
    let audio = sh.audio.lock();
    if audio.owner != gen {
        return false;
    }
    sh.capturing.store(false, Ordering::Release);
    IN_SESSION.store(false, Ordering::Release);
    true
}

fn take_audio(sh: &Shared, gen: u64) -> Vec<f32> {
    let mut audio = sh.audio.lock();
    if audio.owner == gen { std::mem::take(&mut audio.buf) } else { Vec::new() }
}

/// Start capturing for the dictation `gen`. Returns a receiver for the
/// stream-open result (device sample rate) so the caller can show feedback
/// while the stream opens.
pub fn begin(gen: u64, device: Option<String>) -> mpsc::Receiver<Result<u32, String>> {
    claim(&SHARED, gen);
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

/// Stop capturing for `gen`; the stream closes unless the microphone is kept
/// ready. Nothing happens when a newer dictation has the microphone.
pub fn end(gen: u64) {
    if let_go(&SHARED, gen) {
        send(Msg::Release);
    }
}

/// Take everything captured for `gen` since the last call (mono, device rate).
pub fn drain(gen: u64) -> Vec<f32> {
    take_audio(&SHARED, gen)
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

/// When the open stream last delivered audio; `None` before its first time.
pub fn last_callback_at() -> Option<Instant> {
    *SHARED.last_callback.lock()
}

/// A stream can stop delivering audio without reporting an error (after the
/// PC slept, or when a headset changes profile). The callbacks go on while a
/// dictation is muted or paused, so a silence of them is a lost microphone.
#[derive(Default)]
pub struct StallWatch {
    seen: Option<Instant>,
    quiet: Duration,
}

impl StallWatch {
    /// Longer than any headset takes to switch profiles.
    const LIMIT: Duration = Duration::from_secs(3);
    /// One look never adds more than this: the loop itself can stop for hours
    /// while the PC sleeps, and the stream deserves its time to come back.
    const STEP_MAX: Duration = Duration::from_millis(200);

    /// `last`: the latest callback; `dt`: time since the previous look. Says
    /// what is wrong once the stream has been quiet for too long.
    pub fn feed(&mut self, last: Option<Instant>, dt: Duration) -> Option<String> {
        if last != self.seen {
            self.seen = last;
            self.quiet = Duration::ZERO;
            return None;
        }
        self.quiet += dt.min(Self::STEP_MAX);
        (self.quiet >= Self::LIMIT).then(|| "the stream stopped delivering audio".to_string())
    }
}

pub fn stream_error() -> Option<String> {
    SHARED.error.lock().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    // After the PC slept, a stream can stay open and deliver nothing: the
    // timer went on and everything said was missing, with no warning.
    #[test]
    fn a_stream_that_stops_delivering_is_a_lost_microphone() {
        let tick = Duration::from_millis(50);
        let mut w = StallWatch::default();
        let t = Instant::now();
        assert_eq!(w.feed(Some(t), tick), None);
        let mut looks = 0;
        while w.feed(Some(t), tick).is_none() {
            looks += 1;
            assert!(looks < 100, "never noticed");
        }
        assert_eq!(looks + 1, 60, "3 s of 50 ms looks");
    }

    #[test]
    fn a_stream_that_keeps_delivering_is_never_stalled() {
        let mut w = StallWatch::default();
        let t = Instant::now();
        for i in 0..400u32 {
            // A slow device: a callback every fourth look.
            assert_eq!(w.feed(Some(t + Duration::from_millis(200 * (i / 4) as u64)), Duration::from_millis(50)), None);
        }
    }

    #[test]
    fn a_long_sleep_of_the_pc_counts_as_one_look() {
        let mut w = StallWatch::default();
        let t = Instant::now();
        w.feed(Some(t), Duration::from_millis(50));
        assert_eq!(w.feed(Some(t), Duration::from_secs(3600)), None);
        assert_eq!(w.feed(Some(t + Duration::from_secs(3600)), Duration::from_millis(50)), None);
    }

    #[test]
    fn a_dictation_that_ends_late_leaves_the_newer_one_alone() {
        let sh = shared();
        claim(&sh, 1);
        claim(&sh, 2);
        sh.audio.lock().buf = vec![0.5; 4];
        assert!(!let_go(&sh, 1));
        assert!(sh.capturing.load(Ordering::Acquire), "still recording");
        assert!(take_audio(&sh, 1).is_empty());
        assert_eq!(take_audio(&sh, 2).len(), 4);
        assert!(let_go(&sh, 2));
        assert!(!sh.capturing.load(Ordering::Acquire));
    }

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

    // ---- D1: fallback notice ----

    #[test]
    fn fallback_is_announced_once_per_missing_mic() {
        let mut notified = None;
        assert_eq!(fallback_notice(&mut notified, Some("Headset")), Some("Headset".to_string()));
        assert_eq!(fallback_notice(&mut notified, Some("Headset")), None);
        // The chosen mic came back, then went missing again: announce again.
        assert_eq!(fallback_notice(&mut notified, None), None);
        assert_eq!(fallback_notice(&mut notified, Some("Headset")), Some("Headset".to_string()));
    }

    // ---- D1/D2: reuse decision ----

    fn healthy() -> ReuseFacts {
        ReuseFacts {
            same_key: true,
            errored: false,
            since_callback: Some(Duration::from_millis(20)),
            since_open: Duration::from_secs(30),
            default_changed: false,
            named_available: false,
        }
    }

    #[test]
    fn a_healthy_stream_is_reused() {
        assert!(reuse_decision(&healthy()));
    }

    #[test]
    fn a_stream_opened_for_another_setting_or_with_an_error_is_not_reused() {
        assert!(!reuse_decision(&ReuseFacts { same_key: false, ..healthy() }));
        assert!(!reuse_decision(&ReuseFacts { errored: true, ..healthy() }));
    }

    #[test]
    fn the_default_mic_changing_closes_the_stream() {
        assert!(!reuse_decision(&ReuseFacts { default_changed: true, ..healthy() }));
    }

    #[test]
    fn a_fallback_stream_is_dropped_when_the_chosen_mic_appears() {
        assert!(!reuse_decision(&ReuseFacts { named_available: true, ..healthy() }));
    }

    #[test]
    fn a_stream_with_no_audio_for_a_while_is_dead() {
        assert!(!reuse_decision(&ReuseFacts { since_callback: Some(Duration::from_secs(2)), ..healthy() }));
        assert!(!reuse_decision(&ReuseFacts { since_callback: None, ..healthy() }));
    }

    #[test]
    fn a_stream_opened_a_moment_ago_counts_as_alive_before_its_first_callback() {
        let fresh = ReuseFacts { since_callback: None, since_open: Duration::from_millis(100), ..healthy() };
        assert!(reuse_decision(&fresh));
    }

    // ---- D2: queued messages ----

    fn kinds(batch: Vec<Msg>) -> Vec<&'static str> {
        coalesce(batch).iter().map(Msg::kind).collect()
    }

    fn open_msg() -> Msg {
        Msg::Open { device: None, reply: mpsc::channel().0 }
    }

    #[test]
    fn a_burst_of_ready_checks_becomes_one() {
        let batch = vec![Msg::Warm(None), Msg::Warm(None), Msg::Warm(None)];
        assert_eq!(kinds(batch), vec!["warm"]);
    }

    #[test]
    fn the_hotkey_open_makes_earlier_ready_checks_pointless() {
        let batch = vec![Msg::Warm(None), Msg::Warm(None), open_msg(), Msg::Release];
        assert_eq!(kinds(batch), vec!["open", "release"]);
    }

    #[test]
    fn a_ready_check_after_a_reset_is_kept_but_one_before_it_is_not() {
        let batch = vec![Msg::Warm(None), Msg::Reset, Msg::Prewarm(None), Msg::Warm(Some("A".into()))];
        assert_eq!(kinds(batch), vec!["reset", "prewarm", "warm"]);
    }

    // ---- D10: failing ready check ----

    #[test]
    fn a_repeating_failure_is_logged_once_and_retried_slowly() {
        let t0 = Instant::now();
        let mut b = WarmBackoff::default();
        assert!(!b.blocked(t0));
        assert!(b.failed("no input device", t0), "first failure is logged");
        assert!(b.blocked(t0 + Duration::from_secs(10)));
        assert!(!b.blocked(t0 + Duration::from_secs(31)));
        assert!(!b.failed("no input device", t0 + Duration::from_secs(31)), "same failure is not logged again");
        assert!(b.failed("another error", t0 + Duration::from_secs(62)), "a different failure is logged");
    }

    #[test]
    fn success_or_reset_clears_the_backoff() {
        let t0 = Instant::now();
        let mut b = WarmBackoff::default();
        b.failed("x", t0);
        assert!(b.recovered(), "recovery after a failure is reported");
        assert!(!b.blocked(t0));
        assert!(!b.recovered());
        b.failed("x", t0);
        b.clear();
        assert!(!b.blocked(t0));
        assert!(b.failed("x", t0), "after a reset the failure is news again");
    }
}

#[cfg(test)]
mod session_stream_tests {
    use super::*;

    /// A running session keeps the device it started with, paused included:
    /// a mic change, "siempre listo" or the 3 s keep-alive never swap or close
    /// its stream. The new mic takes effect from the next session.
    #[test]
    fn a_session_keeps_its_stream() {
        for keep_ready in [false, true] {
            for event in [StreamEvent::Warm, StreamEvent::Release, StreamEvent::Reset] {
                assert!(!may_drop_stream(event, keep_ready, true), "{event:?} with keep_ready={keep_ready} dropped a session's stream");
            }
        }
    }

    /// Outside a session nothing changes: a mic change resets the stream,
    /// "siempre listo" reopens it, and turning it off closes it.
    #[test]
    fn idle_streams_follow_the_settings() {
        assert!(may_drop_stream(StreamEvent::Reset, true, false));
        assert!(may_drop_stream(StreamEvent::Reset, false, false));
        assert!(may_drop_stream(StreamEvent::Warm, true, false));
        assert!(!may_drop_stream(StreamEvent::Warm, false, false));
        assert!(may_drop_stream(StreamEvent::Release, false, false));
        assert!(!may_drop_stream(StreamEvent::Release, true, false));
    }
}
