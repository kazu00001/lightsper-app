//! Pure audio helpers: downmix, streaming resampler, levels, speech
//! detection, silence trimming, chunk planning and WAV encoding.
//! No I/O and no globals, so everything here is unit-tested.

use std::ops::Range;

/// Sample rate sent to Whisper (Groq and whisper.cpp).
pub const RATE: u32 = 16_000;
/// Analysis frame: 20 ms at 16 kHz.
pub const FRAME: usize = 320;

/// Append the mono mix of an interleaved buffer to `out`.
pub fn downmix(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels <= 1 {
        out.extend_from_slice(interleaved);
        return;
    }
    let inv = 1.0 / channels as f32;
    out.extend(interleaved.chunks_exact(channels).map(|f| f.iter().sum::<f32>() * inv));
}

/// Streaming resampler: a windowed-sinc low-pass read at each output sample.
/// What the output rate cannot hold is taken out (60 dB down) instead of
/// folding back over the voice: the highs of an "s" or an "f", around 10 kHz,
/// would otherwise be heard as a sound at 6 kHz that nobody made. Phase is
/// continuous across `process` calls, so audio can be fed in blocks of any
/// size. The output runs 1 ms behind the input.
pub struct Resampler {
    passthrough: bool,
    /// Input samples per output sample, as the fraction `down / up`.
    up: usize,
    down: usize,
    /// One row of `taps` weights per position between two input samples.
    phases: usize,
    taps: usize,
    kernel: Vec<f32>,
    /// The input still needed, led by `taps - 1` older samples.
    hist: Vec<f32>,
    /// The next output reads up to `hist[at]`, plus `frac / up` of a sample.
    at: usize,
    frac: usize,
}

impl Resampler {
    /// Reach of the filter to each side, in samples of the lower rate.
    const REACH: f64 = 18.0;
    /// Kaiser window: 60 dB of rejection.
    const BETA: f64 = 5.65;
    /// The middle of the roll-off, as a share of the lower rate.
    const CUTOFF: f64 = 0.48;
    /// Rates with more positions than this share the nearest row.
    const MAX_PHASES: usize = 640;

    pub fn new(from: u32, to: u32) -> Self {
        let (from, to) = (from.max(1) as usize, to.max(1) as usize);
        let gcd = {
            let (mut a, mut b) = (from, to);
            while b != 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let (up, down) = (to / gcd, from / gcd);
        let mut r = Self { passthrough: from == to, up, down, phases: 0, taps: 0, kernel: Vec::new(), hist: Vec::new(), at: 0, frac: 0 };
        if r.passthrough {
            return r;
        }
        let shrink = (from as f64 / to as f64).max(1.0);
        let half = (Self::REACH * shrink).ceil();
        let cutoff = Self::CUTOFF / shrink;
        r.taps = 2 * half as usize;
        r.phases = up.min(Self::MAX_PHASES);
        r.kernel.reserve_exact(r.phases * r.taps);
        for phase in 0..r.phases {
            let shift = phase as f64 / r.phases as f64;
            let row: Vec<f64> = (0..r.taps)
                .map(|i| {
                    // Distance from the middle of the filter, in input samples.
                    let t = shift + half - 1.0 - i as f64;
                    let x = std::f64::consts::TAU * cutoff * t;
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                    sinc * bessel_i0(Self::BETA * (1.0 - (t / half).powi(2)).max(0.0).sqrt())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            r.kernel.extend(row.iter().map(|w| (w / sum) as f32));
        }
        r
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        let Some(&first) = input.first() else { return };
        if self.hist.is_empty() {
            // As if the first sample had been there all along: no click.
            self.at = self.taps - 1;
            self.hist.resize(self.at, first);
        }
        self.hist.extend_from_slice(input);
        while self.at < self.hist.len() {
            let row = self.frac * self.phases / self.up * self.taps;
            out.push(dot(&self.hist[self.at + 1 - self.taps..=self.at], &self.kernel[row..row + self.taps]));
            self.frac += self.down;
            self.at += self.frac / self.up;
            self.frac %= self.up;
        }
        let used = self.at + 1 - self.taps;
        self.hist.drain(..used);
        self.at -= used;
    }
}

/// Modified Bessel function of order 0, for the Kaiser window.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..32 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}

/// Sum of products, eight at a time so the compiler can vectorize it.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    let mut lanes = [0.0f32; 8];
    for (x, y) in ca.zip(cb) {
        for (lane, (p, q)) in lanes.iter_mut().zip(x.iter().zip(y)) {
            *lane += p * q;
        }
    }
    lanes.iter().sum::<f32>() + rest
}

/// Whole-buffer convenience over [`Resampler`].
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    let mut r = Resampler::new(from, to);
    let mut out = Vec::with_capacity((input.len() as f64 * to as f64 / from.max(1) as f64) as usize + 4);
    r.process(input, &mut out);
    out
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, &x| m.max(x.abs()))
}

/// Map a peak amplitude to a 0..1 meter value (-50 dBFS → 0, -6 dBFS → 1).
pub fn level_from_peak(peak: f32) -> f32 {
    if peak <= 1e-6 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 50.0) / 44.0).clamp(0.0, 1.0)
}

/// RMS of each full `frame`-sized block (a trailing partial block counts too).
pub fn frame_rms(samples: &[f32], frame: usize) -> Vec<f32> {
    samples
        .chunks(frame.max(1))
        .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
        .collect()
}

/// Frames louder than this (or than the room, see `Levels`) count
/// as speech on their energy alone.
const MIN_THRESHOLD: f32 = 0.006;
/// Softer frames, down to this, count as speech only when they are voiced:
/// a soft last word after a pause has a pitch, a breath or a rustle does not
/// (and the model hears "Yeah" in those).
const SOFT_THRESHOLD: f32 = 0.002;
/// When the voice itself comes in low (a desk microphone, someone who speaks
/// softly) its soft words are lower still: voiced frames then count down to
/// this share of how loud the voice is, but never under `SOFTEST`.
const SOFT_SHARE: f32 = 0.06;
const SOFTEST: f32 = 0.0001;
/// A voice under this is one far away, not the user talking.
const QUIETEST_VOICE: f32 = 0.0015;
/// Frames under this share of a low voice can be a pause between phrases.
const PAUSE_SHARE: f32 = 0.25;
/// How periodic a frame must be to be voiced (normalized autocorrelation).
const VOICED: f32 = 0.6;

fn noise_floor(rms: &[f32]) -> f32 {
    let mut sorted = rms.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sorted[sorted.len() / 10]
}

/// The levels (frame RMS) that tell speech from the room in one recording:
/// multiples of the noise floor (10th percentile), kept in a sane range.
struct Levels {
    /// Over this a frame is speech on its energy alone.
    strong: f32,
    /// Over this it is speech when it is voiced.
    soft: f32,
    /// Over this a voiced frame is kept, once there is speech: Whisper hears
    /// words barely over the noise.
    faint: f32,
    /// Up to this it can be part of a pause.
    pause: f32,
}

impl Levels {
    fn of(samples16k: &[f32], rms: &[f32]) -> Self {
        if rms.is_empty() {
            return Self { strong: MIN_THRESHOLD, soft: SOFT_THRESHOLD, faint: SOFT_THRESHOLD, pause: MIN_THRESHOLD };
        }
        let room = noise_floor(rms);
        let strong = (room * 3.0).clamp(MIN_THRESHOLD, 0.02);
        let voice = low_voice(samples16k, rms);
        let least = voice.map_or(SOFT_THRESHOLD, |v| (v * SOFT_SHARE).clamp(SOFTEST, SOFT_THRESHOLD));
        let soft = (room * 3.0).clamp(least, 0.02);
        Self {
            strong,
            soft,
            faint: (room * 1.75).clamp(least, 0.02),
            pause: voice.map_or(strong, |v| strong.min(v * PAUSE_SHARE).max(soft)),
        }
    }
}

/// How loud the voice comes in, when it is low enough for its soft words to
/// fall under `SOFT_THRESHOLD`: the middle of the voiced frames among the
/// loudest fifth (or a few more, when all there is is a word). None for a
/// normal voice, or when nobody is heard talking.
fn low_voice(samples16k: &[f32], rms: &[f32]) -> Option<f32> {
    if rms.is_empty() {
        return None;
    }
    let mut loudest: Vec<usize> = (0..rms.len()).collect();
    loudest.sort_by(|a, b| rms[*b].total_cmp(&rms[*a]));
    loudest.truncate(rms.len().div_ceil(5).max(MIN_SPEECH + 2));
    // Most recordings stop here, with no pitch to look for.
    if rms[loudest[loudest.len() / 2]] * SOFT_SHARE >= SOFT_THRESHOLD {
        return None;
    }
    let voiced: Vec<f32> = loudest
        .into_iter()
        .filter(|&i| rms[i] >= QUIETEST_VOICE && voiced_at(samples16k, i * FRAME))
        .map(|i| rms[i])
        .collect();
    (voiced.len() >= MIN_SPEECH).then(|| voiced[voiced.len() / 2])
}

/// Whether the 40 ms from `start` carry a pitch between 60 and 400 Hz: the
/// best normalized autocorrelation over those periods, at 8 kHz.
fn voiced_at(samples16k: &[f32], start: usize) -> bool {
    let end = samples16k.len().min(start + 2 * FRAME);
    if end <= start + FRAME / 2 {
        return false;
    }
    let mut y: Vec<f32> = samples16k[start..end].chunks_exact(2).map(|p| (p[0] + p[1]) * 0.5).collect();
    let mean = y.iter().sum::<f32>() / y.len() as f32;
    y.iter_mut().for_each(|v| *v -= mean);
    const MIN_LAG: usize = 20; // 400 Hz at 8 kHz
    const MAX_LAG: usize = 133; // 60 Hz
    const OVERLAP: usize = 60;
    let max_lag = MAX_LAG.min(y.len().saturating_sub(OVERLAP));
    (MIN_LAG..=max_lag).any(|lag| {
        let (a, b) = (&y[..y.len() - lag], &y[lag..]);
        let (mut ab, mut aa, mut bb) = (0.0f32, 0.0f32, 0.0f32);
        for (x, z) in a.iter().zip(b) {
            ab += x * z;
            aa += x * x;
            bb += z * z;
        }
        ab > VOICED * (aa * bb).sqrt().max(f32::MIN_POSITIVE)
    })
}

/// How many 20 ms frames above the room's noise carry a pitch. Vowels do;
/// a breath, a hiss or a rustle does not.
pub fn voiced_frames(samples16k: &[f32]) -> usize {
    let rms = frame_rms(samples16k, FRAME);
    let soft = Levels::of(samples16k, &rms).soft;
    rms.iter()
        .enumerate()
        .filter(|&(i, &r)| r > soft && voiced_at(samples16k, i * FRAME))
        .count()
}

/// How much to raise a voice that comes in low before Whisper hears it: it
/// goes by the absolute level, and leaves words out of a phrase recorded at a
/// low one. 1 for a normal voice, and when nobody is heard talking.
pub fn lift(samples16k: &[f32]) -> f32 {
    let normal = SOFT_THRESHOLD / SOFT_SHARE;
    low_voice(samples16k, &frame_rms(samples16k, FRAME)).map_or(1.0, |voice| (normal / voice).max(1.0))
}

/// How much a 20 ms frame sounds like speech.
#[derive(Clone, Copy, PartialEq)]
enum Heard {
    Nothing,
    /// A pitch barely over the noise: part of a word, or nothing at all.
    Faint,
    Speech,
}

/// What each 20 ms frame sounds like: speech is loud enough on its own, or
/// softer but voiced. The pitch check only runs on the softer frames.
fn speech_frames(samples16k: &[f32]) -> Vec<Heard> {
    let rms = frame_rms(samples16k, FRAME);
    let Levels { strong, soft, faint, .. } = Levels::of(samples16k, &rms);
    rms.iter()
        .enumerate()
        .map(|(i, &r)| match r {
            _ if r > strong => Heard::Speech,
            _ if r <= faint || !voiced_at(samples16k, i * FRAME) => Heard::Nothing,
            _ if r > soft => Heard::Speech,
            _ => Heard::Faint,
        })
        .collect()
}

/// Frames of speech in a row the shortest syllable has (100 ms). The click
/// of a key and its ringing last 20 to 60 ms, scattered, and are not speech.
const MIN_RUN: usize = 5;
/// Frames of speech there must be in all (160 ms).
const MIN_SPEECH: usize = 8;

/// Whether the frames hold speech: at least ~160 ms in all, and 100 ms of it
/// in a row.
fn enough_speech(frames: &[Heard]) -> bool {
    let (mut total, mut run, mut longest) = (0usize, 0usize, 0usize);
    for &f in frames {
        let v = f == Heard::Speech;
        run = if v { run + 1 } else { 0 };
        total += usize::from(v);
        longest = longest.max(run);
    }
    total >= MIN_SPEECH && longest >= MIN_RUN
}

/// Whether the audio holds speech (see `enough_speech`).
pub fn has_speech(samples16k: &[f32]) -> bool {
    enough_speech(&speech_frames(samples16k))
}

/// Remove leading/trailing silence (keeping 200 ms of padding) and shorten
/// internal pauses to at most 400 ms. Returns an empty buffer when nothing
/// sounds like speech.
#[cfg(test)]
pub fn trim_silence(samples16k: &[f32]) -> Vec<f32> {
    pick(samples16k, 0, &kept_frames(samples16k))
}

/// The 20 ms frames `trim_silence` keeps; empty when nothing sounds like speech.
pub fn kept_frames(samples16k: &[f32]) -> Vec<bool> {
    const PAD: usize = 10; // frames (200 ms)
    let frames = speech_frames(samples16k);
    if !enough_speech(&frames) {
        return Vec::new();
    }
    let n = frames.len();
    let mut keep = vec![false; n];
    for (i, _) in frames.iter().enumerate().filter(|(_, f)| **f != Heard::Nothing) {
        let a = i.saturating_sub(PAD);
        let b = (i + PAD + 1).min(n);
        keep[a..b].iter_mut().for_each(|k| *k = true);
    }
    keep
}

/// The samples of the frames marked in `keep`, which starts at frame `from`.
pub fn pick(samples16k: &[f32], from: usize, keep: &[bool]) -> Vec<f32> {
    let mut out = Vec::new();
    for (chunk, _) in samples16k.chunks(FRAME).skip(from).zip(keep).filter(|(_, k)| **k) {
        out.extend_from_slice(chunk);
    }
    out
}

/// Frames at the end of the audio whose trimming more audio can still
/// change: a frame is kept up to 10 frames (the pad) from a voiced one, and
/// a frame's voice check reads the next frame, whose samples may be partial.
const UNSETTLED_FRAMES: usize = 12;

/// What was already taken from a recording that is still growing: a decision
/// (kept or not) for each of its first frames, and the samples kept.
#[derive(Default)]
pub struct Taken {
    frames: Vec<bool>,
    audio: Vec<f32>,
}

impl Taken {
    pub fn audio(&self) -> &[f32] {
        &self.audio
    }

    /// Whether this was taken from `raw` and holds every frame of `keep` (the
    /// trim of `raw`) it has decided on: no speech is missing. It may hold a
    /// little more silence, since the noise measured changes as the user speaks.
    fn holds(&self, raw: &[f32], keep: &[bool]) -> bool {
        let n = self.frames.len();
        !self.audio.is_empty()
            && raw.len() >= n * FRAME
            && keep.len() >= n
            && self.frames.iter().zip(keep).all(|(taken, kept)| *taken || !kept)
            && pick(raw, 0, &self.frames) == self.audio
    }

    /// Take what `raw` (the recording so far, `keep` its `kept_frames`) has
    /// settled since the last time and return it; None when what was taken no longer holds and it
    /// has to start over.
    pub fn grow(&mut self, raw: &[f32], keep: &[bool]) -> Option<Vec<f32>> {
        if !self.frames.is_empty() && !self.holds(raw, keep) {
            return None;
        }
        let from = self.frames.len();
        let settled = keep.len().saturating_sub(UNSETTLED_FRAMES);
        if settled <= from {
            return Some(Vec::new());
        }
        let new = &keep[from..settled];
        let samples = pick(raw, from, new);
        if self.audio.is_empty() && samples.is_empty() {
            return Some(samples);
        }
        self.frames.extend_from_slice(new);
        self.audio.extend_from_slice(&samples);
        Some(samples)
    }

    /// What is left to send after this at the stop, when what was taken can
    /// be sent in place of the start of the trim (`keep`) of `raw`. Not when
    /// it goes on after the last word: the model hears "Yeah" in a breath.
    pub fn rest(&self, raw: &[f32], keep: &[bool]) -> Option<Vec<f32>> {
        let ends_in_time = self.frames.iter().rposition(|t| *t) <= keep.iter().rposition(|k| *k);
        (ends_in_time && self.holds(raw, keep)).then(|| pick(raw, self.frames.len(), &keep[self.frames.len()..]))
    }
}

/// Chunking policy for streaming/long audio (sample counts at 16 kHz).
#[derive(Debug, Clone, Copy)]
pub struct ChunkCfg {
    /// Never cut before this many samples.
    pub min: usize,
    /// Always cut at or before this many samples.
    pub max: usize,
    /// Look for the quietest frame in the last `search` samples of the window.
    pub search: usize,
}

impl ChunkCfg {
    /// While dictating: cut every 20–45 s at a pause, so the final upload is
    /// short and no word is split between two uploads.
    pub const STREAM: ChunkCfg = ChunkCfg {
        min: 20 * RATE as usize,
        max: 45 * RATE as usize,
        search: 6 * RATE as usize,
    };
    /// While dictating with Lightsper Model: a piece at every real pause
    /// after 2 s (forced at 12 s), so stopping leaves only the last phrase.
    pub const LOCAL_STREAM: ChunkCfg = ChunkCfg {
        min: 2 * RATE as usize,
        max: 12 * RATE as usize,
        search: 6 * RATE as usize,
    };
    /// Long files: 5–10 min pieces (well under Groq's upload limit as WAV).
    pub const FILE: ChunkCfg = ChunkCfg {
        min: 300 * RATE as usize,
        max: 600 * RATE as usize,
        search: 20 * RATE as usize,
    };
}

/// Where to cut `samples[from..]` when it has to be cut: at the quietest
/// frame near the end of the window (`cfg.max` at most). It can land inside a
/// word, so while dictating `plan_pause_cut` waits for a pause first.
fn quietest_cut(samples: &[f32], from: usize, cfg: ChunkCfg) -> usize {
    let end = samples.len().min(from + cfg.max);
    let start = (from + cfg.min).max(end.saturating_sub(cfg.search)).min(end);
    let window = &samples[start..end];
    let quietest = frame_rms(window, FRAME)
        .iter()
        .enumerate()
        .filter(|(i, _)| (i + 1) * FRAME <= window.len())
        .fold((None, f32::MAX), |(bi, br), (i, &r)| if r <= br { (Some(i), r) } else { (bi, br) })
        .0;
    quietest.map_or(end, |i| start + i * FRAME + FRAME / 2)
}

/// Shortest silence that counts as a pause between phrases (300 ms).
pub const PAUSE_FRAMES: usize = 15;

/// Where to cut `samples[from..]` at a real pause: the middle of the latest
/// silence of at least `PAUSE_FRAMES` past `cfg.min`. With no such pause,
/// wait — unless the window reached `cfg.max`, where the cut is forced.
pub fn plan_pause_cut(samples: &[f32], from: usize, cfg: ChunkCfg) -> Option<usize> {
    let len = samples.len();
    if from >= len || len - from < cfg.min {
        return None;
    }
    let rms = frame_rms(&samples[from..], FRAME);
    let thr = Levels::of(&samples[from..], &rms).pause;
    let first = cfg.min / FRAME;
    let mut best = None;
    let mut run = 0usize;
    for (i, &r) in rms.iter().enumerate() {
        run = if r <= thr { run + 1 } else { 0 };
        let middle = i + 1 - run / 2;
        if run >= PAUSE_FRAMES && middle >= first {
            best = Some(middle);
        }
    }
    match best {
        Some(f) => Some(from + f * FRAME),
        None if len - from >= cfg.max => Some(quietest_cut(samples, from, cfg)),
        None => None,
    }
}

/// Split a whole buffer into ranges following `cfg`.
pub fn split_all(samples: &[f32], cfg: ChunkCfg) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < samples.len() {
        if samples.len() - from <= cfg.max {
            out.push(from..samples.len());
            break;
        }
        let cut = quietest_cut(samples, from, cfg).max(from + 1);
        out.push(from..cut);
        from = cut;
    }
    out
}

/// 16-bit PCM mono WAV at 16 kHz.
pub fn wav_bytes(samples16k: &[f32]) -> Vec<u8> {
    wav_bytes_at(samples16k, RATE)
}

/// A 16-bit mono WAV of `samples` at `rate` Hz.
pub fn wav_bytes_at(samples: &[f32], rate: u32) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cur = std::io::Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    {
        let mut w = hound::WavWriter::new(&mut cur, spec).expect("wav header");
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            let _ = w.write_sample(v);
        }
        let _ = w.finalize();
    }
    cur.into_inner()
}

/// 44-byte header of a 16-bit mono 16 kHz PCM WAV with `data_len` bytes of audio.
fn wav_header(data_len: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

/// A WAV file written while recording. `sync_header` keeps the sizes in the
/// header true, so whatever was written survives a crash or a power cut.
pub struct WavSink {
    file: std::fs::File,
    bytes: u32,
}

impl WavSink {
    pub fn create(path: &std::path::Path) -> std::io::Result<Self> {
        use std::io::Write;
        let mut file = std::fs::File::create(path)?;
        file.write_all(&wav_header(0))?;
        Ok(Self { file, bytes: 0 })
    }

    pub fn append(&mut self, samples16k: &[f32]) -> std::io::Result<()> {
        use std::io::Write;
        let mut buf = Vec::with_capacity(samples16k.len() * 2);
        for &s in samples16k {
            buf.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16).to_le_bytes());
        }
        self.file.write_all(&buf)?;
        self.bytes = self.bytes.saturating_add(buf.len() as u32);
        Ok(())
    }

    /// Rewrite the sizes in the header, then go back to the end of the audio.
    pub fn sync_header(&mut self) -> std::io::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&wav_header(self.bytes))?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.flush()
    }
}

/// Length in ms of the audio in a WAV file of `file_len` bytes.
pub fn wav_duration_ms(file_len: u64) -> i64 {
    (file_len.saturating_sub(44) / 2 * 1000 / RATE as u64) as i64
}

/// `wav_bytes` for Whisper: a voice that came in low is raised (see `lift`).
pub fn whisper_wav(samples16k: &[f32]) -> Vec<u8> {
    let lift = lift(samples16k);
    if lift == 1.0 {
        return wav_bytes(samples16k);
    }
    wav_bytes(&samples16k.iter().map(|s| s * lift).collect::<Vec<_>>())
}

/// Read a WAV written by [`wav_bytes`] (or any PCM WAV) as mono 16 kHz.
pub fn read_wav(path: &std::path::Path) -> anyhow::Result<Vec<f32>> {
    let mut r = hound::WavReader::open(path)?;
    let spec = r.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>()?
        }
    };
    let mut mono = Vec::with_capacity(raw.len() / spec.channels.max(1) as usize);
    downmix(&raw, spec.channels as usize, &mut mono);
    Ok(resample(&mono, spec.sample_rate, RATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `x` as the dictation loop does (every 250 ms), starting over
    /// when told to. Returns what was taken and how many times it restarted.
    fn take_live(x: &[f32]) -> (Taken, usize) {
        let (mut taken, mut restarts) = (Taken::default(), 0);
        for end in (4000..=x.len()).step_by(4000) {
            let keep = kept_frames(&x[..end]);
            if taken.grow(&x[..end], &keep).is_none() {
                restarts += 1;
                taken = Taken::default();
                taken.grow(&x[..end], &keep);
            }
        }
        (taken, restarts)
    }

    /// Room noise with the given RMS (a fixed pseudo-random sequence).
    fn room_noise(secs: f32, rms: f32, seed: &mut u32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize)
            .map(|_| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((*seed >> 8) as f32 / 8_388_608.0 - 1.0) * rms * 1.732
            })
            .collect()
    }

    #[test]
    fn in_a_quiet_room_what_was_taken_live_is_exactly_the_trim() {
        // Phrases, pauses and a soft voiced word, in a quiet room.
        let quiet = |secs: f32| vec![0.0005f32; (secs * RATE as f32) as usize];
        let mut x = quiet(0.4);
        x.extend(tone(1.2, 0.2, 200.0, RATE));
        x.extend(quiet(0.7));
        x.extend(tone(0.3, 0.004, 180.0, RATE));
        x.extend(quiet(0.5));
        x.extend(tone(0.8, 0.2, 220.0, RATE));
        x.extend(quiet(0.3));
        let (taken, restarts) = take_live(&x);
        assert_eq!(restarts, 0);
        let rest = taken.rest(&x, &kept_frames(&x)).expect("reusable");
        assert!(rest.len() <= 12 * FRAME + 4000, "only the end is left");
        assert_eq!([taken.audio(), &rest[..]].concat(), trim_silence(&x));
    }

    /// A dictation of about 8 s: phrases of syllables that swell and fade,
    /// with short pauses, over a room with noise.
    fn spoken(case: u32, room: f32, voice: f32) -> Vec<f32> {
        let mut seed = 1000 + case * 7919;
        let mut dice = case.wrapping_mul(2_654_435_761) | 1;
        let mut roll = move || {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 16) as f32 / 65_536.0
        };
        let mut x = room_noise(0.1 + 0.3 * roll(), room, &mut seed);
        while x.len() < 8 * RATE as usize {
            for _ in 0..(3 + (roll() * 8.0) as usize) {
                let secs = 0.12 + 0.15 * roll();
                let amp = voice * 10f32.powf(-1.3 * roll());
                let n = (secs * RATE as f32) as usize;
                let hz = 110.0 + 60.0 * roll();
                let v = tone(secs, amp, hz, RATE);
                let r = room_noise(secs, room, &mut seed);
                x.extend(v.iter().zip(r).enumerate().map(|(i, (v, r))| r + v * (std::f32::consts::PI * i as f32 / n as f32).sin()));
            }
            x.extend(room_noise(0.15 + 0.7 * roll(), room, &mut seed));
        }
        x
    }

    #[test]
    fn a_noisy_room_keeps_what_was_taken_live_with_barely_more_silence() {
        // The noise measured changes as the user speaks, so a few frames
        // taken live are not in the final trim: no speech is missing.
        let (mut changed, mut extra, mut sent) = (0, 0, 0);
        for (case, room) in (0..30).flat_map(|c| [(c, 0.0015), (c, 0.003)]) {
            let x = spoken(case, room, 0.05);
            let (taken, _) = take_live(&x);
            let keep = kept_frames(&x);
            let rest = taken.rest(&x, &keep);
            assert!(rest.is_some(), "dictation {case} in a {room} room is encoded again");
            let full = trim_silence(&x).len();
            let got = taken.audio().len() + rest.unwrap().len();
            changed += usize::from(got != full);
            extra += got - full;
            sent += full;
        }
        assert!(changed > 0, "the simulation covers trims that changed");
        assert!(extra * 200 < sent, "{extra} samples of silence more in {sent}");
    }

    #[test]
    fn a_quiet_voice_taken_live_is_reused_too() {
        // How loud the voice is changes as the user speaks; the dictation is
        // still ready at the stop, not encoded again.
        let (mut again, mut restarts, mut n) = (0, 0, 0);
        for (case, voice) in (0..30).flat_map(|c| [(c, 0.005), (c, 0.015)]) {
            let x = spoken(case, 0.0002, voice);
            let (taken, r) = take_live(&x);
            again += usize::from(taken.rest(&x, &kept_frames(&x)).is_none());
            restarts += r;
            n += 1;
        }
        assert!(again * 20 <= n, "{again} of {n} encoded again, {restarts} restarts");
    }

    #[test]
    fn audio_taken_live_is_never_reused_when_speech_is_missing_from_it() {
        // A loud room at first hides a soft word; once the room is quiet the
        // word counts as speech, so what was taken lacks it.
        let mut seed = 5;
        let mut x = tone(0.5, 0.2, 200.0, RATE);
        x.extend(room_noise(1.5, 0.004, &mut seed));
        let soft = x.len();
        x.extend(tone(0.4, 0.012, 180.0, RATE));
        x.extend(room_noise(1.0, 0.004, &mut seed));
        let mut taken = Taken::default();
        taken.grow(&x, &kept_frames(&x)).expect("first take");
        x.extend(room_noise(6.0, 0.0003, &mut seed));
        let keep = kept_frames(&x);
        assert!(keep[soft / FRAME + 5], "the soft word is speech in the end");
        assert!(taken.rest(&x, &keep).is_none(), "the word would be lost");
        assert!(taken.grow(&x, &keep).is_none(), "and the live take starts over");
    }

    #[test]
    fn what_was_taken_from_other_audio_is_not_reused() {
        let mut a = tone(2.0, 0.2, 200.0, RATE);
        a.extend(vec![0.0005; 8000]);
        let mut b = tone(2.0, 0.2, 230.0, RATE);
        b.extend(vec![0.0005; 8000]);
        let (taken, _) = take_live(&a);
        assert!(taken.rest(&a, &kept_frames(&a)).is_some());
        assert!(taken.rest(&b, &kept_frames(&b)).is_none(), "another chunk");
        assert!(taken.rest(&a[..8000], &kept_frames(&a[..8000])).is_none(), "shorter than what was taken");
        assert!(Taken::default().rest(&a, &kept_frames(&a)).is_none(), "nothing taken yet");
    }

    #[test]
    fn a_breath_taken_live_after_the_last_word_is_not_sent() {
        // The model writes "Yeah" for a breath at the end.
        let x = tone(2.0, 0.2, 200.0, RATE);
        let mut raw = x.clone();
        raw.extend(vec![0.0005; 32_000]);
        let keep = kept_frames(&raw);
        let mut frames = keep[..keep.len() - UNSETTLED_FRAMES].to_vec();
        *frames.last_mut().unwrap() = true;
        let taken = Taken { audio: pick(&raw, 0, &frames), frames };
        assert!(taken.rest(&raw, &keep).is_none());
    }

    #[test]
    fn silence_after_a_pause_trims_to_the_same_audio() {
        // What makes encoding at a pause reusable: in a quiet room, more
        // silence before the stop leaves the trimmed audio unchanged.
        let mut at_pause = vec![0.0005f32; (0.5 * RATE as f32) as usize];
        at_pause.extend(tone(1.5, 0.2, 200.0, RATE));
        at_pause.extend(vec![0.0005f32; (0.3 * RATE as f32) as usize]);
        let mut at_stop = at_pause.clone();
        at_stop.extend(vec![0.0005f32; (0.8 * RATE as f32) as usize]);
        assert!(!trim_silence(&at_pause).is_empty());
        assert_eq!(trim_silence(&at_pause), trim_silence(&at_stop));
    }

    fn tone(secs: f32, amp: f32, freq: f32, rate: u32) -> Vec<f32> {
        let n = (secs * rate as f32) as usize;
        (0..n)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    fn silence(secs: f32, rate: u32) -> Vec<f32> {
        vec![0.0; (secs * rate as f32) as usize]
    }

    fn noise(secs: f32, amp: f32) -> Vec<f32> {
        // Deterministic pseudo-noise (LCG).
        let mut s: u32 = 12345;
        (0..(secs * RATE as f32) as usize)
            .map(|_| {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
                ((s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * amp
            })
            .collect()
    }

    #[test]
    fn downmix_averages_channels() {
        let mut out = Vec::new();
        downmix(&[1.0, 0.0, 0.5, 0.5], 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5]);
        downmix(&[0.3], 1, &mut out);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn resample_same_rate_is_identity() {
        let x = tone(0.1, 0.5, 440.0, 16_000);
        assert_eq!(resample(&x, 16_000, 16_000), x);
    }

    #[test]
    fn resample_48k_to_16k_keeps_length_and_tone() {
        let x = tone(1.0, 0.5, 1000.0, 48_000);
        let y = resample(&x, 48_000, 16_000);
        assert!((y.len() as i64 - 16_000).abs() <= 2, "len {}", y.len());
        let p = peak(&y[100..]);
        assert!(p > 0.42 && p <= 0.51, "peak {p}");
    }

    #[test]
    fn resample_44k1_streaming_matches_whole_buffer() {
        let x = tone(0.5, 0.4, 300.0, 44_100);
        let whole = resample(&x, 44_100, 16_000);
        let mut r = Resampler::new(44_100, 16_000);
        let mut parts = Vec::new();
        for c in x.chunks(441) {
            r.process(c, &mut parts);
        }
        assert_eq!(whole.len(), parts.len());
        assert!(whole.iter().zip(&parts).all(|(a, b)| (a - b).abs() < 1e-5));
        assert!((whole.len() as i64 - 8_000).abs() <= 2);
    }

    /// Gain in dB of a tone of `hz` going from `from` to 16 kHz, whatever
    /// frequency it comes out at.
    fn gain_db(hz: f32, from: u32) -> f32 {
        let y = resample(&tone(0.5, 0.5, hz, from), from, 16_000);
        let mid = &y[1_000..7_000];
        let rms = (mid.iter().map(|v| v * v).sum::<f32>() / mid.len() as f32).sqrt();
        20.0 * (rms / (0.5 / 2f32.sqrt())).max(1e-9).log10()
    }

    // What 16 kHz cannot hold has to go, or it comes back as a sound that was
    // never said: the 10 kHz of an "s" used to be heard at 6 kHz.
    #[test]
    fn resample_drops_what_16k_cannot_hold() {
        for from in [44_100, 48_000, 96_000] {
            for hz in [9_000.0, 10_000.0, 12_000.0, 15_000.0, 20_000.0] {
                let db = gain_db(hz, from);
                assert!(db < -50.0, "{hz} Hz from {from}: {db:.1} dB");
            }
        }
    }

    #[test]
    fn resample_keeps_the_whole_voice_band() {
        for from in [44_100, 48_000, 96_000] {
            for hz in [100.0, 1_000.0, 3_000.0, 5_000.0, 6_500.0] {
                let db = gain_db(hz, from);
                assert!(db.abs() < 0.3, "{hz} Hz from {from}: {db:.1} dB");
            }
        }
    }

    // A headset in call mode records at 8 kHz.
    #[test]
    fn resample_up_adds_no_ghost_tone() {
        let y = resample(&tone(0.5, 0.5, 3_000.0, 8_000), 8_000, 16_000);
        let at = |hz: f32| {
            let mid = &y[1_000..7_000];
            let (s, c) = mid.iter().enumerate().fold((0.0f32, 0.0f32), |(s, c), (i, v)| {
                let a = 2.0 * std::f32::consts::PI * hz * i as f32 / 16_000.0;
                (s + v * a.sin(), c + v * a.cos())
            });
            2.0 * (s * s + c * c).sqrt() / mid.len() as f32
        };
        assert!((at(3_000.0) - 0.5).abs() < 0.02, "{}", at(3_000.0));
        assert!(at(5_000.0) < 0.002, "{}", at(5_000.0));
    }

    #[test]
    fn resample_preserves_dc() {
        let y = resample(&vec![0.25; 4800], 48_000, 16_000);
        assert!(y[10..].iter().all(|v| (v - 0.25).abs() < 1e-4));
    }

    #[test]
    fn level_maps_db_range() {
        assert_eq!(level_from_peak(0.0), 0.0);
        assert!(level_from_peak(0.002) < 0.05);
        assert!(level_from_peak(0.5) > 0.9);
        assert_eq!(level_from_peak(1.0), 1.0);
    }

    /// Pressing and releasing the hotkey with nothing said: four key sounds,
    /// each a 20 ms click and 40 ms of ringing low enough to have a pitch.
    fn keys_in_silence() -> Vec<f32> {
        let mut x = noise(0.3, 0.0003);
        for _ in 0..4 {
            x.extend(noise(0.02, 0.05));
            x.extend(tone(0.04, 0.0057, 180.0, RATE));
            x.extend(noise(0.15, 0.0003));
        }
        x
    }

    #[test]
    fn key_sounds_with_nothing_said_are_not_speech() {
        let x = keys_in_silence();
        assert!(!has_speech(&x), "key clicks are not speech");
        assert!(trim_silence(&x).is_empty(), "nothing is sent to be transcribed");
    }

    #[test]
    fn a_soft_last_word_after_a_pause_is_still_speech() {
        // The tail of a dictation: the half pause before the last word, then
        // the word said softly (rms about 0.004, under the old 0.006 floor).
        let mut x = noise(0.15, 0.0003);
        x.extend(tone(0.6, 0.0057, 220.0, RATE));
        x.extend(noise(0.1, 0.0003));
        assert!(has_speech(&x), "a soft word is speech");
        let kept = trim_silence(&x);
        assert!(kept.len() >= (0.6 * RATE as f32) as usize, "the word survives the trim: {} samples", kept.len());
    }

    /// A microphone that comes in low (a desk one, far from the mouth): a
    /// phrase at rms 0.003, a pause and `last`.
    fn on_a_quiet_mic(last: Vec<f32>) -> Vec<f32> {
        let mut x = noise(0.4, 0.0003);
        x.extend(tone(1.2, 0.0045, 180.0, RATE));
        x.extend(noise(0.8, 0.0003));
        x.extend(last);
        x.extend(noise(0.3, 0.0003));
        x
    }

    // How soft a word may be goes by how loud the voice comes in: these were
    // thrown away as silence.
    #[test]
    fn a_soft_word_on_a_quiet_mic_is_still_speech() {
        let x = on_a_quiet_mic(tone(0.4, 0.0012, 180.0, RATE));
        let kept = secs(trim_silence(&x).len());
        // 0.2 pad + 1.2 + 0.4 pause + 0.4 + 0.2 pad
        assert!((kept - 2.4).abs() < 0.08, "the last word is lost: {kept}s kept");
    }

    #[test]
    fn a_breath_on_a_quiet_mic_is_still_not_speech() {
        let x = on_a_quiet_mic(pitchless(0.5, 0.0009, 1.0, 5));
        let kept = secs(trim_silence(&x).len());
        assert!((kept - 1.6).abs() < 0.08, "the breath is kept: {kept}s");
    }

    // Whisper hears words barely over the noise of the room.
    #[test]
    fn a_word_barely_over_the_noise_is_kept() {
        for (voice, room) in [(0.0045, 0.0005), (0.05, 0.003)] {
            let mut x = noise(0.4, room);
            x.extend(tone(1.2, voice, 180.0, RATE));
            x.extend(noise(0.8, room));
            // About 5 dB over the noise, frame by frame.
            x.extend(tone(0.4, room * 1.25, 180.0, RATE).iter().zip(noise(0.4, room)).map(|(a, b)| a + b));
            x.extend(noise(0.4, room));
            let kept = secs(trim_silence(&x).len());
            assert!((kept - 2.4).abs() < 0.1, "voice {voice}: {kept}s kept");
        }
    }

    // A fan, a car outside: with nothing said, nothing is sent.
    #[test]
    fn a_rumble_that_comes_and_goes_is_not_speech() {
        for seed in 1..20 {
            let x: Vec<f32> = pitchless(4.0, 0.002, 0.05, seed)
                .iter()
                .enumerate()
                .map(|(i, v)| v * (1.0 + 0.4 * (i as f32 / RATE as f32 * 4.0).sin()))
                .collect();
            assert!(!has_speech(&x), "seed {seed}");
        }
    }

    #[test]
    fn a_voice_that_comes_in_low_is_raised_and_a_normal_one_is_not() {
        for amp in [0.003, 0.01, 0.04] {
            let raised = lift(&tone(2.0, amp, 180.0, RATE)) * amp;
            assert!(raised > 0.042 && raised < 0.052, "amp {amp} raised to {raised}");
        }
        assert_eq!(lift(&speech_then(&[(true, 1.0), (false, 0.5), (true, 1.0)])), 1.0);
        assert_eq!(lift(&noise(2.0, 0.002)), 1.0, "nobody talking");
        assert_eq!(lift(&[]), 1.0);
    }

    #[test]
    fn a_single_short_word_said_low_is_raised_too() {
        let mut x = noise(0.2, 0.0003);
        x.extend(tone(0.25, 0.0045, 180.0, RATE));
        x.extend(noise(0.2, 0.0003));
        assert!(lift(&x) > 5.0, "{}", lift(&x));
    }

    #[test]
    fn a_murmur_far_away_is_not_the_user_talking() {
        let mut x = noise(0.5, 0.0003);
        x.extend(tone(1.0, 0.0012, 180.0, RATE));
        x.extend(noise(0.5, 0.0003));
        assert!(!has_speech(&x));
    }

    #[test]
    fn next_to_a_normal_voice_a_murmur_is_not_kept() {
        let mut x = tone(1.2, 0.08, 180.0, RATE);
        x.extend(noise(0.8, 0.0003));
        x.extend(tone(0.4, 0.0012, 180.0, RATE));
        let kept = secs(trim_silence(&x).len());
        assert!((kept - 1.4).abs() < 0.08, "{kept}s");
    }

    #[test]
    fn a_quiet_voice_is_cut_at_its_pause_and_not_inside_a_word() {
        let mut x = tone(3.0, 0.0045, 180.0, RATE);
        x.extend(noise(0.5, 0.0003));
        x.extend(tone(1.0, 0.0045, 180.0, RATE));
        let at = secs(plan_pause_cut(&x, 0, ChunkCfg::LOCAL_STREAM).expect("cut"));
        assert!(at > 3.1 && at < 3.4, "cut at {at}s");
    }

    /// Pitchless noise at a given RMS: white, or smoothed into a low rumble
    /// (wind on the microphone, an exhale on it). Deterministic per seed.
    fn pitchless(secs: f32, rms: f32, smooth: f32, seed: u32) -> Vec<f32> {
        let n = (secs * RATE as f32) as usize;
        let mut s: u32 = seed.wrapping_mul(2_654_435_761) | 1;
        let mut lp = 0.0f32;
        let mut x: Vec<f32> = (0..n)
            .map(|_| {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let white = (s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
                lp += smooth * (white - lp);
                lp
            })
            .collect();
        let now = (x.iter().map(|v| v * v).sum::<f32>() / n.max(1) as f32).sqrt();
        x.iter_mut().for_each(|v| *v *= rms / now.max(1e-9));
        x
    }

    #[test]
    fn a_breath_after_the_last_word_is_not_speech() {
        // As soft as the soft last word above, but without a pitch: a breath,
        // a rustle or wind on the microphone. The model hears "Yeah" in it,
        // so it must not count as speech.
        for (what, smooth) in [("breath", 1.0f32), ("hiss", 0.5), ("rumble", 0.08)] {
            for (rms, seed) in [(0.003f32, 1u32), (0.004, 2), (0.005, 3)] {
                let mut x = noise(0.15, 0.0003);
                x.extend(pitchless(0.6, rms, smooth, seed));
                x.extend(noise(0.1, 0.0003));
                assert!(!has_speech(&x), "{what} at rms {rms} is not speech");
                assert!(trim_silence(&x).is_empty(), "{what} at rms {rms} is trimmed away");
            }
        }
    }

    #[test]
    fn vowels_have_voiced_frames_and_breath_has_none() {
        let mut x = noise(0.2, 0.0003);
        x.extend(tone(0.4, 0.05, 180.0, RATE));
        assert!(voiced_frames(&x) >= 15, "a 400 ms vowel: {}", voiced_frames(&x));
        assert_eq!(voiced_frames(&pitchless(0.6, 0.01, 1.0, 5)), 0);
        assert_eq!(voiced_frames(&silence(1.0, RATE)), 0);
    }

    #[test]
    fn soft_speech_is_judged_like_before_when_loud_enough() {
        // Above the old floor nothing changes: energy alone decides, so even
        // pitchless sound (a whisper) still counts as speech.
        let mut x = noise(0.15, 0.0003);
        x.extend(pitchless(0.6, 0.012, 1.0, 4));
        x.extend(noise(0.1, 0.0003));
        assert!(has_speech(&x), "a whisper is speech");
    }

    #[test]
    fn silence_has_no_speech_and_tone_does() {
        assert!(!has_speech(&silence(2.0, RATE)));
        assert!(!has_speech(&noise(2.0, 0.002)));
        let mut x = silence(0.5, RATE);
        x.extend(tone(0.5, 0.1, 220.0, RATE));
        assert!(has_speech(&x));
    }

    #[test]
    fn trim_removes_edges_and_shortens_pauses() {
        let mut x = silence(1.0, RATE);
        x.extend(tone(1.0, 0.1, 220.0, RATE));
        x.extend(silence(2.0, RATE));
        x.extend(tone(1.0, 0.1, 220.0, RATE));
        x.extend(silence(1.0, RATE));
        let y = trim_silence(&x);
        let secs = y.len() as f32 / RATE as f32;
        // 0.2 pad + 1 + 0.4 pause + 1 + 0.2 pad
        assert!((secs - 2.8).abs() < 0.06, "got {secs}s");
    }

    #[test]
    fn trim_keeps_speech_over_noise_floor() {
        let mut x = noise(1.0, 0.002);
        let mut t = tone(1.0, 0.08, 180.0, RATE);
        for (a, b) in t.iter_mut().zip(noise(1.0, 0.002)) {
            *a += b;
        }
        x.extend(t);
        x.extend(noise(1.0, 0.002));
        let secs = trim_silence(&x).len() as f32 / RATE as f32;
        assert!((secs - 1.4).abs() < 0.06, "got {secs}s");
    }

    #[test]
    fn trim_silence_only_is_empty() {
        assert!(trim_silence(&silence(3.0, RATE)).is_empty());
    }

    const SMALL: ChunkCfg = ChunkCfg {
        min: 4 * RATE as usize,
        max: 8 * RATE as usize,
        search: 2 * RATE as usize,
    };

    fn speech_then(parts: &[(bool, f32)]) -> Vec<f32> {
        let mut x = Vec::new();
        for &(talk, secs) in parts {
            x.extend(if talk { tone(secs, 0.1, 200.0, RATE) } else { silence(secs, RATE) });
        }
        x
    }

    fn secs(n: usize) -> f32 {
        n as f32 / RATE as f32
    }

    #[test]
    fn pause_cut_is_in_the_middle_of_a_real_pause() {
        let x = speech_then(&[(true, 2.5), (false, 0.5), (true, 1.0)]);
        let at = secs(plan_pause_cut(&x, 0, ChunkCfg::LOCAL_STREAM).expect("cut"));
        assert!(at > 2.65 && at < 2.85, "cut at {at}s");
    }

    #[test]
    fn pause_cut_ignores_a_short_dip_inside_speech() {
        let x = speech_then(&[(true, 2.5), (false, 0.15), (true, 1.0)]);
        assert_eq!(plan_pause_cut(&x, 0, ChunkCfg::LOCAL_STREAM), None);
    }

    #[test]
    fn pause_cut_never_cuts_before_the_minimum() {
        let x = speech_then(&[(true, 1.0), (false, 0.5), (true, 0.4)]);
        assert_eq!(plan_pause_cut(&x, 0, ChunkCfg::LOCAL_STREAM), None);
    }

    #[test]
    fn pause_cut_takes_the_latest_pause() {
        let x = speech_then(&[(true, 2.5), (false, 0.5), (true, 1.0), (false, 0.5), (true, 0.5)]);
        let at = secs(plan_pause_cut(&x, 0, ChunkCfg::LOCAL_STREAM).expect("cut"));
        assert!(at > 4.15 && at < 4.35, "cut at {at}s");
    }

    #[test]
    fn pause_cut_counts_from_the_last_cut() {
        let x = speech_then(&[(true, 2.5), (false, 0.5), (true, 2.5), (false, 0.5), (true, 0.5)]);
        let from = (2.75 * RATE as f32) as usize;
        let at = secs(plan_pause_cut(&x, from, ChunkCfg::LOCAL_STREAM).expect("cut"));
        assert!(at > 5.65 && at < 5.85, "cut at {at}s");
    }

    #[test]
    fn pause_cut_is_forced_at_the_maximum() {
        let x = tone(13.0, 0.1, 200.0, RATE);
        let cut = plan_pause_cut(&x, 0, ChunkCfg::LOCAL_STREAM).expect("forced");
        assert!(cut <= ChunkCfg::LOCAL_STREAM.max, "{}", secs(cut));
    }

    // A dictation sent to Groq was cut at the first quiet 20 ms past 20 s,
    // which the closure of a "p" or a "t" is: the word lost its end.
    #[test]
    fn a_streamed_dictation_is_never_cut_inside_a_word() {
        let x = speech_then(&[(true, 20.3), (false, 0.08), (true, 1.0)]);
        assert_eq!(plan_pause_cut(&x, 0, ChunkCfg::STREAM), None);
    }

    #[test]
    fn a_streamed_dictation_is_cut_at_the_first_pause_past_20_seconds() {
        let x = speech_then(&[(true, 21.0), (false, 0.4), (true, 0.5)]);
        let at = secs(plan_pause_cut(&x, 0, ChunkCfg::STREAM).expect("cut"));
        assert!(at > 21.1 && at < 21.3, "cut at {at}s");
    }

    #[test]
    fn a_forced_cut_takes_the_quietest_moment_near_the_maximum() {
        let x = speech_then(&[(true, 7.0), (false, 0.08), (true, 2.0)]);
        let at = secs(quietest_cut(&x, 0, SMALL));
        assert!(at > 7.0 && at < 7.08, "cut at {at}s");
    }

    #[test]
    fn a_forced_cut_stays_near_the_maximum_without_a_quiet_moment() {
        let x = tone(9.0, 0.1, 200.0, RATE);
        let cut = quietest_cut(&x, 0, SMALL);
        assert!(cut <= SMALL.max && cut >= SMALL.max - SMALL.search);
    }

    #[test]
    fn split_all_covers_everything_within_max() {
        let x = tone(30.0, 0.1, 200.0, RATE);
        let parts = split_all(&x, SMALL);
        assert_eq!(parts.first().unwrap().start, 0);
        assert_eq!(parts.last().unwrap().end, x.len());
        for w in parts.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
        assert!(parts.iter().all(|r| r.len() <= SMALL.max));
    }

    #[test]
    fn wav_bytes_at_writes_the_given_rate() {
        let b = wav_bytes_at(&[0.0; 480], 48_000);
        assert_eq!(&b[24..28], &48_000u32.to_le_bytes());
        assert_eq!(b.len(), 44 + 480 * 2);
    }

    #[test]
    fn wav_roundtrip() {
        let x = tone(0.25, 0.5, 440.0, RATE);
        let bytes = wav_bytes(&x);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(bytes.len(), 44 + x.len() * 2);
        let dir = std::env::temp_dir().join(format!("ct-dsp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.wav");
        std::fs::write(&p, &bytes).unwrap();
        let back = read_wav(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(back.len(), x.len());
        assert!(back.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-3));
    }

    #[test]
    fn a_wav_sink_leaves_a_readable_file_even_if_never_finished() {
        let dir = std::env::temp_dir().join(format!("ct-wavsink-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("partial.wav");
        let a = tone(0.5, 0.4, 440.0, RATE);
        let b = tone(0.25, 0.4, 220.0, RATE);
        let mut sink = WavSink::create(&path).unwrap();
        sink.append(&a).unwrap();
        sink.sync_header().unwrap();
        sink.append(&b).unwrap();
        sink.sync_header().unwrap();
        // The process "dies" here: no finalize, the handle is still open.
        let got = read_wav(&path).unwrap();
        drop(sink);
        assert_eq!(got.len(), a.len() + b.len());
        assert!((got[100] - a[100]).abs() < 1e-3);
        assert_eq!(wav_duration_ms(std::fs::metadata(&path).unwrap().len()), 750);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_synced_part_counts_after_a_crash() {
        let dir = std::env::temp_dir().join(format!("ct-wavsink2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("partial.wav");
        let mut sink = WavSink::create(&path).unwrap();
        sink.append(&tone(1.0, 0.4, 440.0, RATE)).unwrap();
        sink.sync_header().unwrap();
        sink.append(&tone(1.0, 0.4, 440.0, RATE)).unwrap(); // never synced
        assert_eq!(read_wav(&path).unwrap().len(), RATE as usize);
        drop(sink);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
