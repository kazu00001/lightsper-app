//! Media file → 16 kHz mono samples.
//!
//! Accepted through symphonia: wav, mp3, flac, ogg (Vorbis), m4a/mp4/mov
//! (AAC/ALAC), mkv/webm with non-Opus audio, aiff, caf. Opus (common in
//! .webm/.ogg voice notes) is not decodable by symphonia: the caller then
//! uploads the file as is to Groq, or converts it with ffmpeg when the video
//! tools are installed.

use std::path::{Path, PathBuf};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymErr;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::dsp::{downmix, Resampler, RATE};
use crate::error::{AppError, AppResult};

/// Longest file we decode in memory (16 kHz f32 ≈ 230 MB per hour).
const MAX_SECS: u64 = 3 * 3600;

pub fn unreadable(detail: impl std::fmt::Display) -> AppError {
    AppError::new(
        "unsupported_audio",
        "No se pudo leer el audio de este archivo. Probá con wav, mp3, m4a, ogg o flac.",
    )
    .with_detail(detail.to_string())
}

pub fn decode_file(path: &Path) -> AppResult<Vec<f32>> {
    let file = std::fs::File::open(path).map_err(|e| AppError::new("file_missing", "No se encontró el archivo.").with_detail(e.to_string()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(unreadable)?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| unreadable("no audio track"))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(unreadable)?;
    let mut rs: Option<Resampler> = None;
    let mut out = Vec::new();
    let mut mono = Vec::new();
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    let (mut cap_frames, mut cap_channels) = (0u64, 0usize);
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymErr::ResetRequired) => break,
            Err(e) => {
                if out.is_empty() {
                    return Err(unreadable(e));
                }
                break;
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymErr::DecodeError(_)) => continue,
            Err(e) => {
                if out.is_empty() {
                    return Err(unreadable(e));
                }
                break;
            }
        };
        let spec = *decoded.spec();
        let need = decoded.capacity() as u64;
        if sbuf.is_none() || need > cap_frames || spec.channels.count() != cap_channels {
            sbuf = Some(SampleBuffer::<f32>::new(need, spec));
            cap_frames = need;
            cap_channels = spec.channels.count();
        }
        let b = sbuf.as_mut().expect("sample buffer");
        b.copy_interleaved_ref(decoded);
        mono.clear();
        downmix(b.samples(), spec.channels.count(), &mut mono);
        rs.get_or_insert_with(|| Resampler::new(spec.rate, RATE)).process(&mono, &mut out);
        if out.len() as u64 > MAX_SECS * RATE as u64 {
            return Err(AppError::new("audio_too_long", "El archivo dura más de 3 horas. Cortalo en partes más cortas."));
        }
    }
    if out.is_empty() {
        return Err(unreadable("no samples"));
    }
    Ok(out)
}

/// ffmpeg downloaded by the video tools (if any), searched under tools/.
pub fn find_ffmpeg(tools: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut stack = vec![(tools.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 3 {
                    stack.push((p, depth + 1));
                }
            } else if p.file_name().map(|n| n.eq_ignore_ascii_case(exe)).unwrap_or(false) {
                return Some(p);
            }
        }
    }
    None
}

/// Convert any media to a 16 kHz mono WAV with ffmpeg.
pub async fn ffmpeg_to_wav(ffmpeg: &Path, input: &Path, out: &Path) -> AppResult<()> {
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(input)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(out)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let o = cmd.output().await.map_err(unreadable)?;
    if !o.status.success() {
        return Err(unreadable(String::from_utf8_lossy(&o.stderr)));
    }
    Ok(())
}

/// Formats Groq accepts as a raw upload.
pub fn groq_accepts(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "flac" | "mp3" | "mp4" | "mpeg" | "mpga" | "m4a" | "ogg" | "opus" | "wav" | "webm")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_wav_to_16k() {
        let dir = std::env::temp_dir().join(format!("ct-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&p, spec).unwrap();
        for i in 0..48_000 {
            let v = ((i as f32 * 0.05).sin() * 8000.0) as i16;
            w.write_sample(v).unwrap();
            w.write_sample(v).unwrap();
        }
        w.finalize().unwrap();
        let s = decode_file(&p).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!((s.len() as i64 - 16_000).abs() <= 4, "len {}", s.len());
        assert!(super::super::dsp::peak(&s) > 0.2);
    }

    #[test]
    fn rejects_garbage_with_clear_error() {
        let dir = std::env::temp_dir().join(format!("ct-decode-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.mp3");
        std::fs::write(&p, b"not audio at all").unwrap();
        let e = decode_file(&p).unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(e.code, "unsupported_audio");
        assert_eq!(decode_file(Path::new("Z:/nope/none.wav")).unwrap_err().code, "file_missing");
    }

    #[test]
    fn groq_raw_formats() {
        assert!(groq_accepts(Path::new("a.WEBM")));
        assert!(groq_accepts(Path::new("a.opus")));
        assert!(!groq_accepts(Path::new("a.mkv")));
    }
}
