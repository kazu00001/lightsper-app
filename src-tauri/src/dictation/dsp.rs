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

/// Streaming resampler: moving-average low-pass (anti-alias for downsampling)
/// followed by linear interpolation. Phase is continuous across `process`
/// calls, so audio can be fed in blocks of any size. Plenty for speech
/// recognition, and cheap enough to run on every 50 ms block.
pub struct Resampler {
    ratio: f64,
    passthrough: bool,
    ring: Vec<f64>,
    ring_pos: usize,
    filled: usize,
    sum: f64,
    prev: Option<f32>,
    k: u64,
    next_pos: f64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let ratio = from as f64 / to.max(1) as f64;
        let box_n = if ratio >= 1.5 { ratio.round() as usize } else { 1 };
        Self {
            ratio,
            passthrough: from == to,
            ring: vec![0.0; box_n.max(1)],
            ring_pos: 0,
            filled: 0,
            sum: 0.0,
            prev: None,
            k: 0,
            next_pos: 0.0,
        }
    }

    fn filter(&mut self, x: f32) -> f32 {
        let n = self.ring.len();
        if n == 1 {
            return x;
        }
        let x = x as f64;
        self.sum += x - self.ring[self.ring_pos];
        self.ring[self.ring_pos] = x;
        self.ring_pos = (self.ring_pos + 1) % n;
        self.filled = (self.filled + 1).min(n);
        (self.sum / self.filled as f64) as f32
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        for &x in input {
            let y = self.filter(x);
            let k = self.k as f64;
            match self.prev {
                None => {
                    while self.next_pos <= k {
                        out.push(y);
                        self.next_pos += self.ratio;
                    }
                }
                Some(p) => {
                    while self.next_pos <= k {
                        let frac = (self.next_pos - (k - 1.0)) as f32;
                        out.push(p + (y - p) * frac);
                        self.next_pos += self.ratio;
                    }
                }
            }
            self.prev = Some(y);
            self.k += 1;
        }
    }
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

/// Quietest frame energy that can count as speech.
const MIN_THRESHOLD: f32 = 0.002;

/// Speech threshold from the frame energies: a multiple of the noise floor
/// (10th percentile), clamped to a sane range for desktop microphones. The
/// lower bound is low on purpose: a soft last word after a pause is judged
/// on a tail of a few hundred milliseconds, and a higher floor threw it away.
pub fn speech_threshold(rms: &[f32]) -> f32 {
    if rms.is_empty() {
        return MIN_THRESHOLD;
    }
    let mut sorted = rms.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let floor = sorted[sorted.len() / 10];
    (floor * 3.0).clamp(MIN_THRESHOLD, 0.02)
}

/// At least ~160 ms of frames above the speech threshold.
pub fn has_speech(samples16k: &[f32]) -> bool {
    let rms = frame_rms(samples16k, FRAME);
    let thr = speech_threshold(&rms);
    rms.iter().filter(|&&r| r > thr).count() >= 8
}

/// Remove leading/trailing silence (keeping 200 ms of padding) and shorten
/// internal pauses to at most 400 ms. Returns an empty buffer when nothing
/// sounds like speech.
pub fn trim_silence(samples16k: &[f32]) -> Vec<f32> {
    const PAD: usize = 10; // frames (200 ms)
    let rms = frame_rms(samples16k, FRAME);
    let thr = speech_threshold(&rms);
    let voiced: Vec<bool> = rms.iter().map(|&r| r > thr).collect();
    if voiced.iter().filter(|&&v| v).count() < 8 {
        return Vec::new();
    }
    let n = voiced.len();
    let mut keep = vec![false; n];
    for (i, _) in voiced.iter().enumerate().filter(|(_, v)| **v) {
        let a = i.saturating_sub(PAD);
        let b = (i + PAD + 1).min(n);
        keep[a..b].iter_mut().for_each(|k| *k = true);
    }
    let mut out = Vec::with_capacity(samples16k.len());
    for (i, chunk) in samples16k.chunks(FRAME).enumerate() {
        if keep[i] {
            out.extend_from_slice(chunk);
        }
    }
    out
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
    /// While dictating: cut every 20–45 s at a pause, so the final upload is short.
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

/// Where to cut `samples[from..]`: at the quietest frame near the end of the
/// window, but only if it is a real pause — unless the window reached `max`,
/// where the cut is forced. `None` = keep accumulating.
pub fn plan_cut(samples: &[f32], from: usize, cfg: ChunkCfg) -> Option<usize> {
    let len = samples.len();
    if from >= len || len - from < cfg.min {
        return None;
    }
    let forced = len - from >= cfg.max;
    let end = len.min(from + cfg.max);
    let start = (from + cfg.min).max(end.saturating_sub(cfg.search)).min(end);
    let thr = speech_threshold(&frame_rms(&samples[from..end], FRAME));
    let window = &samples[start..end];
    let rms = frame_rms(window, FRAME);
    let (best, best_rms) = rms
        .iter()
        .enumerate()
        .filter(|(i, _)| (i + 1) * FRAME <= window.len())
        .fold((None, f32::MAX), |(bi, br), (i, &r)| if r <= br { (Some(i), r) } else { (bi, br) });
    let best = best?;
    if !forced && best_rms > thr {
        return None;
    }
    Some(start + best * FRAME + FRAME / 2)
}

/// Shortest silence that counts as a pause between phrases (300 ms).
pub const PAUSE_FRAMES: usize = 15;

/// Where to cut `samples[from..]` at a real pause: the middle of the latest
/// silence of at least `PAUSE_FRAMES` past `cfg.min`. With no such pause,
/// wait — unless the window reached `cfg.max`, where `plan_cut` forces one.
pub fn plan_pause_cut(samples: &[f32], from: usize, cfg: ChunkCfg) -> Option<usize> {
    let len = samples.len();
    if from >= len || len - from < cfg.min {
        return None;
    }
    let rms = frame_rms(&samples[from..], FRAME);
    let thr = speech_threshold(&rms);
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
        None if len - from >= cfg.max => plan_cut(samples, from, cfg),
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
        let cut = plan_cut(samples, from, cfg).unwrap_or(from + cfg.max).max(from + 1);
        out.push(from..cut);
        from = cut;
    }
    out
}

/// 16-bit PCM mono WAV at 16 kHz.
pub fn wav_bytes(samples16k: &[f32]) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cur = std::io::Cursor::new(Vec::with_capacity(44 + samples16k.len() * 2));
    {
        let mut w = hound::WavWriter::new(&mut cur, spec).expect("wav header");
        for &s in samples16k {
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

    #[test]
    fn plan_cut_waits_for_min_length() {
        let x = tone(3.0, 0.1, 200.0, RATE);
        assert_eq!(plan_cut(&x, 0, SMALL), None);
    }

    #[test]
    fn plan_cut_cuts_inside_a_pause() {
        let mut x = tone(5.0, 0.1, 200.0, RATE);
        x.extend(silence(0.4, RATE));
        x.extend(tone(0.8, 0.1, 200.0, RATE));
        let cut = plan_cut(&x, 0, SMALL).expect("cut");
        let at = cut as f32 / RATE as f32;
        assert!(at > 5.0 && at < 5.4, "cut at {at}s");
    }

    #[test]
    fn plan_cut_waits_when_no_pause_and_under_max() {
        let x = tone(6.0, 0.1, 200.0, RATE);
        assert_eq!(plan_cut(&x, 0, SMALL), None);
    }

    #[test]
    fn plan_cut_forces_at_max() {
        let x = tone(9.0, 0.1, 200.0, RATE);
        let cut = plan_cut(&x, 0, SMALL).expect("forced");
        assert!(cut <= SMALL.max && cut >= SMALL.max - SMALL.search);
    }

    #[test]
    fn plan_cut_respects_offset() {
        let mut x = tone(10.0, 0.1, 200.0, RATE);
        x.extend(tone(5.0, 0.1, 200.0, RATE));
        x.extend(silence(0.4, RATE));
        x.extend(tone(0.5, 0.1, 200.0, RATE));
        let from = 10 * RATE as usize;
        let at = plan_cut(&x, from, SMALL).expect("cut") as f32 / RATE as f32;
        assert!(at > 15.0 && at < 15.4, "cut at {at}s");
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
