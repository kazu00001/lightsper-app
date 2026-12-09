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

/// ffmpeg arguments for a plan (`Whole` needs no ffmpeg: copy the file).
pub fn plan_args(p: &Plan, input: &Path, out: &Path, enc: Encoder, fps: u32) -> Vec<String> {
    let input = input.to_string_lossy().to_string();
    let out = out.to_string_lossy().to_string();
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error"]
        .map(String::from)
        .to_vec();
    match *p {
        Plan::Whole => return Vec::new(),
        Plan::CopyHead { end } => {
            a.extend(["-i".into(), input, "-t".into(), format!("{end:.3}")]);
            a.extend(["-map", "0", "-c", "copy"].map(String::from));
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
            a.extend(["-map", "0:v:0", "-map", "0:a?", "-vf", "format=nv12"].map(String::from));
            a.extend(encoder_args(enc, Profile::Record, fps));
            a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let head = plan_args(&Plan::CopyHead { end: 4.5 }, i, o, Encoder::Nvenc, 30).join(" ");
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
        )
        .join(" ");
        assert!(re.starts_with("-y -hide_banner -loglevel error -ss 2.000 -i in.mp4 -t 5.250 -map 0:v:0 -map 0:a? -vf format=nv12 -c:v h264_nvenc"));
        assert!(re.ends_with("-c:a aac -b:a 160k -movflags +faststart out.mp4"));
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
