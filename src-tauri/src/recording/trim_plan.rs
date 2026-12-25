//! Pure parts of "Recortar video": the cut plan and ffprobe parsing.

use serde::Serialize;
use std::path::Path;

use super::args::{encoder_args, Profile};
use super::encoder::Encoder;

/// Cut points closer than this to the ends count as "the end".
const EDGE_SECS: f64 = 0.05;
/// Shortest clip we produce.
pub const MIN_SECS: f64 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Nothing to cut: the whole file is the clip.
    Whole,
    /// Starts at 0: stream copy up to `end` (no quality loss, instant).
    CopyHead { end: f64 },
    /// Starts mid-GOP: frame-accurate re-encode of `[start, end)`.
    Reencode { start: f64, end: f64 },
}

impl Plan {
    /// The `[start, end)` seconds this plan keeps from a file of `duration`.
    pub fn span(&self, duration: f64) -> (f64, f64) {
        match *self {
            Plan::Whole => (0.0, duration),
            Plan::CopyHead { end } => (0.0, end),
            Plan::Reencode { start, end } => (start, end),
        }
    }
}

/// Decide how to cut `[start, end)` from a file of `duration` seconds.
/// Returns `None` when the range is empty or too short.
pub fn plan(duration: f64, start: f64, end: f64) -> Option<Plan> {
    if !(duration.is_finite() && start.is_finite() && end.is_finite()) || duration <= 0.0 {
        return None;
    }
    let start = start.clamp(0.0, duration);
    let end = end.clamp(0.0, duration);
    if end - start < MIN_SECS {
        return None;
    }
    let from_start = start <= EDGE_SECS;
    let to_end = end >= duration - EDGE_SECS;
    Some(match (from_start, to_end) {
        (true, true) => Plan::Whole,
        (true, false) => Plan::CopyHead { end },
        _ => Plan::Reencode { start, end },
    })
}

/// What the new file's name says was done: `Video (<suffix>).mp4`.
pub fn suffix(p: &Plan, mute: bool) -> &'static str {
    match (p, mute) {
        (_, false) => "recorte",
        (Plan::Whole, true) => "sin sonido",
        (_, true) => "recorte sin sonido",
    }
}

/// ffmpeg arguments for a plan. `mute` leaves every sound track out. Empty
/// for `Whole` with its sound: that needs no ffmpeg, the file is copied.
pub fn plan_args(p: &Plan, input: &Path, out: &Path, enc: Encoder, fps: u32, mute: bool) -> Vec<String> {
    let input = input.to_string_lossy().to_string();
    let out = out.to_string_lossy().to_string();
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error"]
        .map(String::from)
        .to_vec();
    match *p {
        Plan::Whole if !mute => return Vec::new(),
        Plan::Whole => {
            a.extend(["-i".into(), input]);
            a.extend(["-map", "0:v:0", "-c", "copy"].map(String::from));
        }
        Plan::CopyHead { end } => {
            a.extend(["-i".into(), input, "-t".into(), format!("{end:.3}")]);
            a.extend(["-map", if mute { "0:v:0" } else { "0" }, "-c", "copy"].map(String::from));
        }
        Plan::Reencode { start, end } => {
            a.extend([
                "-ss".into(),
                format!("{start:.3}"),
                "-i".into(),
                input,
                "-t".into(),
                format!("{:.3}", end - start),
            ]);
            a.extend(["-map", "0:v:0"].map(String::from));
            if !mute {
                a.extend(["-map", "0:a?"].map(String::from));
            }
            a.extend(["-vf", "format=nv12"].map(String::from));
            a.extend(encoder_args(enc, Profile::Record, fps));
            if !mute {
                a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
            }
        }
    }
    a.extend(["-movflags".into(), "+faststart".into(), out]);
    a
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeInfo {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    /// Average frame rate (rounded), 30 when unknown.
    #[serde(skip)]
    pub fps: u32,
}

/// Parse `ffprobe -show_entries format=duration:stream=codec_type,width,height,avg_frame_rate -of json`.
pub fn parse_probe(json: &str) -> Option<ProbeInfo> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let duration: f64 = v["format"]["duration"].as_str()?.parse().ok()?;
    let streams = v["streams"].as_array()?;
    let video = streams.iter().find(|s| s["codec_type"] == "video")?;
    let fps = video["avg_frame_rate"]
        .as_str()
        .and_then(|r| r.split_once('/'))
        .and_then(|(n, d)| Some((n.parse::<f64>().ok()?, d.parse::<f64>().ok()?)))
        .filter(|(_, d)| *d > 0.0)
        .map(|(n, d)| (n / d).round() as u32)
        .filter(|f| *f > 0)
        .unwrap_or(30);
    Some(ProbeInfo {
        duration_ms: (duration * 1000.0).round().max(0.0) as u64,
        width: video["width"].as_u64().unwrap_or(0) as u32,
        height: video["height"].as_u64().unwrap_or(0) as u32,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
        fps,
    })
}

/// Identity of a file version for the probe cache: the path as given, its byte
/// length and its modified time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeKey {
    path: std::path::PathBuf,
    len: u64,
    modified: std::time::SystemTime,
}

impl ProbeKey {
    /// `None` when the file's metadata cannot be read (nothing is cached then).
    pub fn of(path: &Path) -> Option<ProbeKey> {
        let meta = std::fs::metadata(path).ok()?;
        Some(ProbeKey { path: path.to_path_buf(), len: meta.len(), modified: meta.modified().ok()? })
    }
}

/// Most recent probe results, newest first. No process and no clock in here.
pub struct ProbeCache {
    entries: Vec<(ProbeKey, ProbeInfo)>,
}

impl ProbeCache {
    const CAPACITY: usize = 8;

    pub const fn new() -> ProbeCache {
        ProbeCache { entries: Vec::new() }
    }

    /// The stored result for `key`; a hit makes the entry the most recent.
    pub fn get(&mut self, key: &ProbeKey) -> Option<ProbeInfo> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        let hit = self.entries.remove(at);
        let info = hit.1.clone();
        self.entries.insert(0, hit);
        Some(info)
    }

    /// Store a result as the most recent one, evicting the least recent beyond 8.
    pub fn insert(&mut self, key: ProbeKey, info: ProbeInfo) {
        self.entries.retain(|(k, _)| *k != key);
        self.entries.insert(0, (key, info));
        self.entries.truncate(Self::CAPACITY);
    }
}

/// Cache lookup, else `probe`, storing only a successful result. The lock is
/// held around the lookup and around the insert, never while `probe` runs.
/// Without a key (metadata unreadable) it just probes.
pub fn probe_cached(
    cache: &parking_lot::Mutex<ProbeCache>,
    key: Option<ProbeKey>,
    probe: impl FnOnce() -> Option<ProbeInfo>,
) -> Option<ProbeInfo> {
    let Some(key) = key else {
        return probe();
    };
    if let Some(hit) = cache.lock().get(&key) {
        return Some(hit);
    }
    let info = probe()?;
    cache.lock().insert(key, info.clone());
    Some(info)
}

#[cfg(test)]
mod tests {
    use super::*;


    fn info(duration_ms: u64) -> ProbeInfo {
        ProbeInfo { duration_ms, width: 1920, height: 1080, has_audio: true, fps: 30 }
    }

    fn key(name: &str, len: u64, secs: u64) -> ProbeKey {
        ProbeKey {
            path: name.into(),
            len,
            modified: std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs),
        }
    }

    /// Run `probe_cached` and count how many times the probe ran.
    fn lookup(cache: &parking_lot::Mutex<ProbeCache>, k: &ProbeKey, result: Option<ProbeInfo>) -> (Option<ProbeInfo>, u32) {
        let mut calls = 0;
        let got = probe_cached(cache, Some(k.clone()), || {
            calls += 1;
            result
        });
        (got, calls)
    }

    #[test]
    fn the_same_file_version_is_probed_once() {
        let cache = parking_lot::Mutex::new(ProbeCache::new());
        let k = key("C:/v/a.mp4", 1000, 50);
        assert_eq!(lookup(&cache, &k, Some(info(5000))), (Some(info(5000)), 1));
        // The second call must not use its probe, even one that would answer differently.
        assert_eq!(lookup(&cache, &k, Some(info(9999))), (Some(info(5000)), 0));
    }

    #[test]
    fn a_changed_length_or_modified_time_is_probed_again() {
        let cache = parking_lot::Mutex::new(ProbeCache::new());
        let k = key("C:/v/a.mp4", 1000, 50);
        lookup(&cache, &k, Some(info(1)));
        assert_eq!(lookup(&cache, &key("C:/v/a.mp4", 1001, 50), Some(info(2))), (Some(info(2)), 1));
        assert_eq!(lookup(&cache, &key("C:/v/a.mp4", 1000, 51), Some(info(3))), (Some(info(3)), 1));
        assert_eq!(lookup(&cache, &key("C:/v/a.mp4", 1000, 49), Some(info(4))), (Some(info(4)), 1));
        assert_eq!(lookup(&cache, &key("C:/v/b.mp4", 1000, 50), Some(info(5))), (Some(info(5)), 1));
    }

    #[test]
    fn the_least_recently_used_entry_is_evicted_at_eight() {
        let cache = parking_lot::Mutex::new(ProbeCache::new());
        let keys: Vec<ProbeKey> = (0..9).map(|n| key(&format!("C:/v/{n}.mp4"), 10, 1)).collect();
        for k in &keys[..8] {
            lookup(&cache, k, Some(info(1)));
        }
        // A hit on the oldest protects it: the second one is evicted instead.
        assert_eq!(lookup(&cache, &keys[0], Some(info(2))).1, 0);
        lookup(&cache, &keys[8], Some(info(1)));
        assert_eq!(lookup(&cache, &keys[0], Some(info(2))).1, 0);
        assert_eq!(lookup(&cache, &keys[1], Some(info(2))).1, 1);
        assert_eq!(cache.lock().entries.len(), 8);
    }

    #[test]
    fn a_failed_probe_is_not_stored() {
        let cache = parking_lot::Mutex::new(ProbeCache::new());
        let k = key("C:/v/a.mp4", 1000, 50);
        assert_eq!(lookup(&cache, &k, None), (None, 1));
        assert_eq!(lookup(&cache, &k, None), (None, 1));
        assert_eq!(lookup(&cache, &k, Some(info(7))), (Some(info(7)), 1));
        assert_eq!(lookup(&cache, &k, None), (Some(info(7)), 0));
    }

    #[test]
    fn without_a_key_the_probe_runs_every_time() {
        let cache = parking_lot::Mutex::new(ProbeCache::new());
        let mut calls = 0;
        for _ in 0..2 {
            assert_eq!(
                probe_cached(&cache, None, || {
                    calls += 1;
                    Some(info(1))
                }),
                Some(info(1))
            );
        }
        assert_eq!(calls, 2);
        assert!(cache.lock().entries.is_empty());
    }

    #[test]
    fn the_key_of_a_file_follows_its_length_and_a_missing_file_has_none() {
        let dir = std::env::temp_dir().join(format!("lightsper-probe-key-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.mp4");
        std::fs::write(&f, b"12345").unwrap();
        let first = ProbeKey::of(&f).expect("key");
        assert_eq!(ProbeKey::of(&f), Some(first.clone()));
        std::fs::write(&f, b"123456").unwrap();
        let longer = ProbeKey::of(&f);
        assert_ne!(longer, Some(first));
        // Same length, another modified time (later, then earlier).
        let t = std::fs::metadata(&f).unwrap().modified().unwrap();
        let open = || std::fs::OpenOptions::new().write(true).open(&f).unwrap();
        open().set_modified(t + std::time::Duration::from_secs(10)).unwrap();
        let later = ProbeKey::of(&f);
        assert_ne!(later, longer);
        open().set_modified(t - std::time::Duration::from_secs(10)).unwrap();
        assert_ne!(ProbeKey::of(&f), later);
        assert_ne!(ProbeKey::of(&f), longer);
        assert_eq!(ProbeKey::of(&dir.join("missing.mp4")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn whole_file_needs_no_cut() {
        assert_eq!(plan(10.0, 0.0, 10.0), Some(Plan::Whole));
        assert_eq!(plan(10.0, 0.01, 9.97), Some(Plan::Whole));
    }

    #[test]
    fn head_cut_is_stream_copy() {
        assert_eq!(plan(10.0, 0.0, 4.5), Some(Plan::CopyHead { end: 4.5 }));
    }

    #[test]
    fn mid_cut_is_reencoded_and_clamped() {
        assert_eq!(
            plan(10.0, 2.0, 7.0),
            Some(Plan::Reencode {
                start: 2.0,
                end: 7.0
            })
        );
        assert_eq!(
            plan(10.0, 2.0, 12.0),
            Some(Plan::Reencode {
                start: 2.0,
                end: 10.0
            })
        );
    }

    #[test]
    fn rejects_empty_or_tiny_ranges() {
        assert_eq!(plan(10.0, 5.0, 5.1), None);
        assert_eq!(plan(10.0, 7.0, 3.0), None);
        assert_eq!(plan(0.0, 0.0, 0.0), None);
        assert_eq!(plan(10.0, f64::NAN, 3.0), None);
    }

    #[test]
    fn args_per_plan() {
        let i = Path::new("in.mp4");
        let o = Path::new("out.mp4");
        let head = plan_args(&Plan::CopyHead { end: 4.5 }, i, o, Encoder::Nvenc, 30, false).join(" ");
        assert_eq!(head, "-y -hide_banner -loglevel error -i in.mp4 -t 4.500 -map 0 -c copy -movflags +faststart out.mp4");
        let re = plan_args(
            &Plan::Reencode {
                start: 2.0,
                end: 7.25,
            },
            i,
            o,
            Encoder::Nvenc,
            30,
            false,
        )
        .join(" ");
        assert!(re.starts_with("-y -hide_banner -loglevel error -ss 2.000 -i in.mp4 -t 5.250 -map 0:v:0 -map 0:a? -vf format=nv12 -c:v h264_nvenc"));
        assert!(re.ends_with("-c:a aac -b:a 160k -movflags +faststart out.mp4"));
        assert!(plan_args(&Plan::Whole, i, o, Encoder::Nvenc, 30, false).is_empty(), "the file is copied");
    }

    #[test]
    fn without_sound_only_the_picture_is_kept_and_whole_videos_are_not_encoded_again() {
        let (i, o) = (Path::new("in.mp4"), Path::new("out.mp4"));
        let args = |p: Plan| plan_args(&p, i, o, Encoder::Nvenc, 30, true).join(" ");
        assert_eq!(args(Plan::Whole), "-y -hide_banner -loglevel error -i in.mp4 -map 0:v:0 -c copy -movflags +faststart out.mp4");
        assert_eq!(
            args(Plan::CopyHead { end: 4.5 }),
            "-y -hide_banner -loglevel error -i in.mp4 -t 4.500 -map 0:v:0 -c copy -movflags +faststart out.mp4"
        );
        let re = args(Plan::Reencode { start: 2.0, end: 7.25 });
        assert!(re.contains("-map 0:v:0 -vf format=nv12 -c:v h264_nvenc"), "{re}");
        assert!(!re.contains("0:a") && !re.contains("-c:a"), "{re}");
    }

    #[test]
    fn the_name_says_what_was_done_to_the_video() {
        let head = Plan::CopyHead { end: 4.5 };
        assert_eq!(suffix(&Plan::Whole, false), "recorte");
        assert_eq!(suffix(&head, false), "recorte");
        assert_eq!(suffix(&Plan::Whole, true), "sin sonido");
        assert_eq!(suffix(&head, true), "recorte sin sonido");
    }

    #[test]
    fn parses_ffprobe_json() {
        let j = r#"{"programs":[],"streams":[{"codec_type":"video","width":1280,"height":720,"avg_frame_rate":"30/1"},{"codec_type":"audio"}],"format":{"duration":"12.345000"}}"#;
        let p = parse_probe(j).unwrap();
        assert_eq!(
            p,
            ProbeInfo {
                duration_ms: 12345,
                width: 1280,
                height: 720,
                has_audio: true,
                fps: 30
            }
        );
        let no_audio = r#"{"streams":[{"codec_type":"video","width":2,"height":2,"avg_frame_rate":"0/0"}],"format":{"duration":"1.0"}}"#;
        let p = parse_probe(no_audio).unwrap();
        assert!(!p.has_audio);
        assert_eq!(p.fps, 30);
        assert!(parse_probe("not json").is_none());
        assert!(parse_probe(r#"{"streams":[],"format":{}}"#).is_none());
    }
}
