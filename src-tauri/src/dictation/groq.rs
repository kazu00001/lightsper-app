//! Groq Whisper transcription (OpenAI-compatible endpoint).
//! Request building and error mapping are pure and unit-tested; the network
//! call uses the shared pooled client (warm TLS, see `net::prewarm`).

use std::time::Duration;

use crate::error::{AppError, AppResult};

pub const ENDPOINT: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
pub const PREWARM_URL: &str = "https://api.groq.com/";
/// Groq caps `prompt` at 224 tokens; stay well under it in characters.
pub const PROMPT_MAX_CHARS: usize = 600;

/// Text fields of the multipart request (the audio goes in `file`).
pub fn form_fields(model: &str, language: &str, prompt: Option<&str>) -> Vec<(&'static str, String)> {
    let model = match model {
        "whisper-large-v3" | "whisper-large-v3-turbo" => model,
        _ => "whisper-large-v3-turbo",
    };
    let mut f = vec![
        ("model", model.to_string()),
        ("response_format", "json".to_string()),
        ("temperature", "0".to_string()),
    ];
    if matches!(language, "es" | "en" | "pt") {
        f.push(("language", language.to_string()));
    }
    if let Some(p) = prompt.map(str::trim).filter(|p| !p.is_empty()) {
        f.push(("prompt", p.chars().take(PROMPT_MAX_CHARS).collect()));
    }
    f
}

/// Audio ready to upload.
#[derive(Clone)]
pub struct Upload {
    pub bytes: Vec<u8>,
    pub name: &'static str,
    pub mime: &'static str,
}

impl Upload {
    fn wav(bytes: Vec<u8>) -> Self {
        Self { bytes, name: "audio.wav", mime: "audio/wav" }
    }
}

/// Opus bitrate for uploads. Speech stays clear for Whisper at this rate and
/// the file is ~16x smaller than 16-bit WAV, which is what the request time
/// mostly depends on (it is bound by the user's upload speed).
const OPUS_BITRATE: &str = "32k";

/// Encode for upload: Ogg/Opus through ffmpeg when it is available, WAV
/// otherwise (or if encoding fails). Blocking, ~0.1 s.
pub fn encode_upload(samples16k: &[f32]) -> Upload {
    let wav = super::dsp::wav_bytes(samples16k);
    match crate::recording::tools::get().map(|t| t.ffmpeg) {
        Some(ffmpeg) => match to_opus(&ffmpeg, &wav) {
            Ok(ogg) if !ogg.is_empty() => Upload { bytes: ogg, name: "audio.ogg", mime: "audio/ogg" },
            Ok(_) => Upload::wav(wav),
            Err(e) => {
                log::warn!("groq: opus encoding failed, sending wav: {e}");
                Upload::wav(wav)
            }
        },
        None => Upload::wav(wav),
    }
}

/// ffmpeg normally encodes in ~0.1 s; a stuck one must not hold the
/// dictation forever (the WAV is sent instead).
pub fn encode_timeout(audio_secs: f32) -> Duration {
    Duration::from_secs_f32(5.0 + audio_secs / 60.0)
}

/// One-line failure summary for the log: code plus technical detail.
pub fn describe_failure(e: &AppError) -> String {
    match e.detail.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("{} ({})", e.code, d.chars().take(200).collect::<String>()),
        None => e.code.clone(),
    }
}

fn to_opus(ffmpeg: &std::path::Path, wav: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::process::Command;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-f", "wav", "-i", "pipe:0", "-c:a", "libopus", "-b:a", OPUS_BITRATE, "-application", "voip", "-f", "ogg", "pipe:1"]);
    let secs = wav.len() as f32 / (2.0 * super::dsp::RATE as f32);
    run_bounded(cmd, wav.to_vec(), encode_timeout(secs))
}

/// Run `cmd` feeding `input` to its stdin and return its stdout; kill it and
/// fail with `TimedOut` when it takes longer than `limit`.
fn run_bounded(mut cmd: std::process::Command, input: Vec<u8>, limit: Duration) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn()?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let mut stdout = child.stdout.take().expect("piped stdout");
    // Both pipes on their own threads so a full pipe can't deadlock us.
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.read_to_end(&mut buf).map(|_| buf)
    });
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("ffmpeg did not finish in {} s", limit.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let _ = writer.join();
    let out = reader.join().map_err(|_| std::io::Error::other("stdout reader panicked"))??;
    if !status.success() {
        return Err(std::io::Error::other(format!("ffmpeg exited with {status}")));
    }
    Ok(out)
}

/// How long ffmpeg stays warm enough to skip another warm-up run.
pub const ENCODER_WARM_EVERY: Duration = Duration::from_secs(60);

/// An encode slower than this means ffmpeg started cold; it is logged so a
/// regression shows up in the logs instead of only as "dictation feels slow".
const SLOW_ENCODE_MS: u128 = 400;

static ENCODER_WARMED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

pub fn encoder_needs_warm(last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    last.is_none_or(|t| now.duration_since(t) >= ENCODER_WARM_EVERY)
}

/// Run `ffmpeg -version` in the background so the encode at the end of the
/// dictation starts warm. After some idle time Windows drops the 100 MB
/// executable from memory and the first launch takes ~1 s instead of ~30 ms.
/// Call when a dictation starts: the user's speech hides the cost.
pub fn prewarm_encoder() {
    {
        let mut last = ENCODER_WARMED.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        if !encoder_needs_warm(*last, now) {
            return;
        }
        *last = Some(now);
    }
    let Some(ffmpeg) = crate::recording::tools::get().map(|t| t.ffmpeg) else { return };
    let _ = std::thread::Builder::new().name("ct-ffmpeg-warm".into()).spawn(move || {
        use std::process::{Command, Stdio};
        let t0 = std::time::Instant::now();
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-hide_banner", "-version"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match cmd.status() {
            Ok(_) => log::debug!("groq: encoder warmed in {} ms", t0.elapsed().as_millis()),
            Err(e) => log::warn!("groq: encoder warm-up failed: {e}"),
        }
    });
}

/// The current dictation's audio encoded at its last pause, with the samples
/// it was made from. One at a time; dropped when its dictation ends.
static PREPARED: parking_lot::Mutex<Option<(Vec<f32>, Upload)>> = parking_lot::Mutex::new(None);

/// The prepared encoding when `samples` is the audio it was made from, or
/// that audio followed only by sound without a voice (the click of the key
/// that stops the dictation). Any voiced sound after it, a soft word too,
/// means the audio is encoded again. Used once.
fn reuse(slot: &mut Option<(Vec<f32>, Upload)>, samples: &[f32]) -> Option<Upload> {
    let fits = slot.as_ref().is_some_and(|(s, _)| {
        samples.starts_with(s) && (samples.len() == s.len() || super::dsp::voiced_frames(&samples[s.len()..]) == 0)
    });
    if fits {
        slot.take().map(|(_, u)| u)
    } else {
        None
    }
}

/// Encode `samples` now (blocking, off the stop path) so the upload at the
/// stop can skip it when the audio is still the same.
pub fn prepare(samples: Vec<f32>) {
    let upload = encode_upload(&samples);
    *PREPARED.lock() = Some((samples, upload));
}

/// Drop the prepared encoding (its dictation ended).
pub fn forget_prepared() {
    PREPARED.lock().take();
}

async fn encode_upload_async(samples16k: &[f32]) -> Upload {
    let samples = samples16k.to_vec();
    tokio::task::spawn_blocking(move || encode_upload(&samples))
        .await
        .unwrap_or_else(|_| Upload::wav(super::dsp::wav_bytes(samples16k)))
}

pub fn build_form(audio: Upload, fields: Vec<(&'static str, String)>) -> AppResult<reqwest::multipart::Form> {
    let part = reqwest::multipart::Part::bytes(audio.bytes)
        .file_name(audio.name)
        .mime_str(audio.mime)
        .map_err(AppError::internal)?;
    let mut form = reqwest::multipart::Form::new().part("file", part);
    for (k, v) in fields {
        form = form.text(k, v);
    }
    Ok(form)
}

pub fn missing_key() -> AppError {
    AppError::new("groq_key_missing", "Falta la clave de Groq. Agregala en Configuración › Transcripción.")
}

/// Map an HTTP failure to a short Spanish message (body kept as detail).
pub fn map_status(status: u16, body: &str) -> AppError {
    let detail: String = body.chars().take(400).collect();
    let e = match status {
        401 | 403 => AppError::new("groq_key_invalid", "Groq rechazó la clave. Revisala en Configuración › Transcripción."),
        413 => AppError::new("audio_too_large", "El audio es demasiado grande para Groq. Probá con uno más corto."),
        429 => AppError::new("groq_rate_limit", "Groq está limitando los pedidos. Esperá un minuto y reintentá."),
        400 | 422 => AppError::new("groq_bad_request", "Groq no pudo leer el audio. Reintentá o probá con otro archivo."),
        s if s >= 500 => AppError::new("groq_unavailable", "Groq no responde ahora. Reintentá en unos segundos."),
        _ => AppError::new("groq_error", "Groq devolvió un error. Reintentá."),
    };
    e.with_detail(format!("HTTP {status}: {detail}"))
}

pub fn map_transport(e: &reqwest::Error) -> AppError {
    if e.is_timeout() {
        AppError::new("timeout", "Groq tardó demasiado en responder. Reintentá.").with_detail(e.to_string())
    } else {
        AppError::new("offline", "No hay conexión con Groq. Revisá internet y reintentá.").with_detail(e.to_string())
    }
}

/// Errors worth one quick automatic retry.
pub fn retryable(e: &AppError) -> bool {
    matches!(e.code.as_str(), "offline" | "timeout" | "groq_unavailable")
}

pub fn parse_text(body: &str) -> AppResult<String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| AppError::new("groq_bad_response", "Groq respondió algo inesperado. Reintentá.").with_detail(e.to_string()))?;
    v.get("text")
        .and_then(|t| t.as_str())
        .map(|t| t.trim().to_string())
        .ok_or_else(|| AppError::new("groq_bad_response", "Groq respondió algo inesperado. Reintentá.").with_detail(body.chars().take(200).collect::<String>()))
}

/// Same fields, asking for per-sentence timestamps.
pub fn form_fields_timed(model: &str, language: &str, prompt: Option<&str>) -> Vec<(&'static str, String)> {
    let mut f = form_fields(model, language, prompt);
    for (k, v) in f.iter_mut() {
        if *k == "response_format" {
            *v = "verbose_json".into();
        }
    }
    f
}

/// `verbose_json` body → sentences with their start time.
pub fn parse_segments(body: &str) -> AppResult<Vec<super::Segment>> {
    let bad = || AppError::new("groq_bad_response", "Groq respondió algo inesperado. Reintentá.");
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| bad().with_detail(e.to_string()))?;
    let segs = v
        .get("segments")
        .and_then(|s| s.as_array())
        .ok_or_else(|| bad().with_detail(body.chars().take(200).collect::<String>()))?;
    Ok(segs
        .iter()
        .filter_map(|s| {
            let start = s.get("start")?.as_f64()?;
            let text = s.get("text")?.as_str()?.trim();
            (!text.is_empty()).then(|| super::Segment::new((start.max(0.0) * 1000.0).round() as u64, text))
        })
        .collect())
}

/// Transcribe 16 kHz mono samples with per-sentence timestamps (ms from the
/// start of `samples16k`). One quick retry on transient failures.
pub async fn transcribe_timed(samples16k: &[f32], model: &str, language: &str, prompt: Option<&str>) -> AppResult<Vec<super::Segment>> {
    let key = crate::secrets::groq_key().ok_or_else(missing_key)?;
    let secs = samples16k.len() as f32 / super::dsp::RATE as f32;
    let audio = encode_upload_async(samples16k).await;
    let fields = form_fields_timed(model, language, prompt);
    let body = match send_body(&key, audio.clone(), fields.clone(), timeout_for(secs)).await {
        Err(e) if retryable(&e) => {
            log::warn!("groq: {} — retrying once", e.code);
            tokio::time::sleep(Duration::from_millis(400)).await;
            send_body(&key, audio, fields, timeout_for(secs)).await
        }
        r => r,
    }?;
    parse_segments(&body)
}

/// Request timeout: short for dictation clips (a stalled network must not keep
/// "Transcribiendo…" up for half a minute), growing with long audio.
pub fn timeout_for(audio_secs: f32) -> Duration {
    Duration::from_secs_f32(6.0 + audio_secs / 3.0)
}

async fn send_once(key: &str, audio: Upload, fields: Vec<(&'static str, String)>, timeout: Duration) -> AppResult<String> {
    parse_text(&send_body(key, audio, fields, timeout).await?)
}

/// POST one request; the raw 200 body.
async fn send_body(key: &str, audio: Upload, fields: Vec<(&'static str, String)>, timeout: Duration) -> AppResult<String> {
    let form = build_form(audio, fields)?;
    let resp = crate::net::client()
        .post(ENDPOINT)
        .bearer_auth(key)
        .multipart(form)
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| map_transport(&e))?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| map_transport(&e))?;
    if status != 200 {
        return Err(map_status(status, &body));
    }
    Ok(body)
}

/// Transcribe 16 kHz mono samples. One quick retry on transient failures.
pub async fn transcribe(samples16k: &[f32], model: &str, language: &str, prompt: Option<&str>) -> AppResult<String> {
    let key = crate::secrets::groq_key().ok_or_else(missing_key)?;
    let secs = samples16k.len() as f32 / super::dsp::RATE as f32;
    let t0 = std::time::Instant::now();
    let ready = reuse(&mut PREPARED.lock(), samples16k);
    let prepared = ready.is_some();
    let audio = match ready {
        Some(a) => a,
        None => encode_upload_async(samples16k).await,
    };
    let (kind, kb, encoded_ms) = (audio.name, audio.bytes.len() / 1024, t0.elapsed().as_millis());
    if encoded_ms > SLOW_ENCODE_MS {
        log::warn!("groq: slow encode {encoded_ms} ms (ffmpeg started cold?)");
    }
    let fields = form_fields(model, language, prompt);
    let res = match send_once(&key, audio.clone(), fields.clone(), timeout_for(secs)).await {
        Err(e) if retryable(&e) => {
            log::warn!("groq: {} — retrying once", e.code);
            tokio::time::sleep(Duration::from_millis(400)).await;
            send_once(&key, audio, fields, timeout_for(secs)).await
        }
        r => r,
    };
    log::info!(
        "groq: {:.1}s audio ({kind}, {kb} KB, {} in {encoded_ms} ms) -> {} in {} ms",
        secs,
        if prepared { "encoded while speaking, ready" } else { "encoded" },
        match &res {
            Ok(_) => "ok".to_string(),
            Err(e) => format!("error {}", describe_failure(e)),
        },
        t0.elapsed().as_millis()
    );
    res
}

/// Upload an already-encoded file as is (formats symphonia can't decode,
/// e.g. Opus in WebM). Groq accepts flac, mp3, mp4, mpeg, mpga, m4a, ogg, wav, webm.
pub async fn transcribe_file_raw(path: &std::path::Path, model: &str, language: &str, prompt: Option<&str>) -> AppResult<String> {
    let key = crate::secrets::groq_key().ok_or_else(missing_key)?;
    let bytes = tokio::fs::read(path).await?;
    // Groq checks the extension; .opus files are Ogg containers.
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
    let name = format!("audio.{}", if ext == "opus" { "ogg" } else { ext.as_str() });
    let part = reqwest::multipart::Part::bytes(bytes).file_name(name);
    let mut form = reqwest::multipart::Form::new().part("file", part);
    for (k, v) in form_fields(model, language, prompt) {
        form = form.text(k, v);
    }
    let resp = crate::net::client()
        .post(ENDPOINT)
        .bearer_auth(&key)
        .multipart(form)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .map_err(|e| map_transport(&e))?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| map_transport(&e))?;
    if status != 200 {
        return Err(map_status(status, &body));
    }
    parse_text(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(tag: u8) -> Upload {
        Upload { bytes: vec![tag], name: "audio.ogg", mime: "audio/ogg" }
    }

    #[test]
    fn prepared_audio_is_used_only_for_the_same_samples() {
        let mut slot = Some((vec![0.1f32, 0.2, 0.3], upload(7)));
        assert!(reuse(&mut slot, &[0.1, 0.2]).is_none(), "different audio is encoded again");
        assert!(slot.is_some(), "a miss keeps what was prepared");
        let got = reuse(&mut slot, &[0.1, 0.2, 0.3]).expect("same audio reuses the encoding");
        assert_eq!(got.bytes, vec![7]);
        assert!(slot.is_none(), "a prepared encoding is used once");
        assert!(reuse(&mut None, &[0.1]).is_none());
    }

    fn tone(secs: f32, freq: f32) -> Vec<f32> {
        let rate = crate::dictation::dsp::RATE as f32;
        (0..(secs * rate) as usize).map(|i| 0.2 * (i as f32 * freq * std::f32::consts::TAU / rate).sin()).collect()
    }

    /// 20 ms of pitchless noise, like the key that stops the dictation.
    fn click() -> Vec<f32> {
        let mut x = 12345u32;
        (0..320)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                ((x >> 16) as f32 / 32768.0 - 1.0) * 0.08
            })
            .collect()
    }

    #[test]
    fn a_key_click_after_the_pause_keeps_the_prepared_audio() {
        let prepared = tone(1.0, 200.0);
        let mut stop = prepared.clone();
        stop.extend(vec![0.0f32; 3200]);
        stop.extend(click());
        stop.extend(vec![0.0f32; 3200]);
        let mut slot = Some((prepared.clone(), upload(9)));
        assert_eq!(reuse(&mut slot, &stop).expect("only a click came after the pause").bytes, vec![9]);
    }

    #[test]
    fn a_word_after_the_pause_is_encoded_again() {
        let prepared = tone(1.0, 200.0);
        let mut stop = prepared.clone();
        stop.extend(vec![0.0f32; 3200]);
        stop.extend(tone(0.3, 180.0).iter().map(|v| v * 0.1));
        let mut slot = Some((prepared, upload(9)));
        assert!(reuse(&mut slot, &stop).is_none(), "a soft last word must reach Groq");
    }

    #[test]
    fn encoder_warms_when_never_warmed_or_idle_long_enough() {
        let now = std::time::Instant::now();
        assert!(encoder_needs_warm(None, now));
        assert!(encoder_needs_warm(Some(now - ENCODER_WARM_EVERY), now));
        assert!(!encoder_needs_warm(Some(now - Duration::from_secs(5)), now));
    }

    #[test]
    fn timed_fields_ask_for_segments() {
        let f = form_fields_timed("whisper-large-v3-turbo", "es", None);
        assert_eq!(get(&f, "response_format"), Some("verbose_json"));
        assert_eq!(get(&f, "model"), Some("whisper-large-v3-turbo"));
    }

    #[test]
    fn verbose_json_becomes_segments_in_ms() {
        let body = r#"{"text":"Hola. Chau.","segments":[{"id":0,"start":0.0,"end":2.4,"text":" Hola."},{"id":1,"start":2.4,"end":7.25,"text":" Chau. "}]}"#;
        let s = parse_segments(body).unwrap();
        assert_eq!(s, vec![super::super::Segment::new(0, "Hola."), super::super::Segment::new(2400, "Chau.")]);
    }

    #[test]
    fn verbose_json_without_segments_is_an_error() {
        assert!(parse_segments(r#"{"text":"x"}"#).is_err());
    }

    fn get<'a>(f: &'a [(&'static str, String)], k: &str) -> Option<&'a str> {
        f.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn fields_include_model_language_and_prompt() {
        let f = form_fields("whisper-large-v3", "es", Some("Whisper, ChatGPT"));
        assert_eq!(get(&f, "model"), Some("whisper-large-v3"));
        assert_eq!(get(&f, "language"), Some("es"));
        assert_eq!(get(&f, "prompt"), Some("Whisper, ChatGPT"));
        assert_eq!(get(&f, "response_format"), Some("json"));
        assert_eq!(get(&f, "temperature"), Some("0"));
    }

    #[test]
    fn auto_language_and_empty_prompt_are_omitted() {
        let f = form_fields("whisper-large-v3-turbo", "auto", Some("  "));
        assert_eq!(get(&f, "language"), None);
        assert_eq!(get(&f, "prompt"), None);
    }

    #[test]
    fn unknown_model_falls_back_to_turbo_and_prompt_is_capped() {
        let long = "a".repeat(2000);
        let f = form_fields("whatever", "pt", Some(&long));
        assert_eq!(get(&f, "model"), Some("whisper-large-v3-turbo"));
        assert_eq!(get(&f, "prompt").unwrap().len(), PROMPT_MAX_CHARS);
    }

    #[test]
    fn form_builds() {
        assert!(build_form(Upload::wav(vec![0u8; 10]), form_fields("whisper-large-v3-turbo", "es", None)).is_ok());
    }

    #[test]
    fn status_mapping() {
        assert_eq!(map_status(401, "").code, "groq_key_invalid");
        assert_eq!(map_status(413, "").code, "audio_too_large");
        assert_eq!(map_status(429, "").code, "groq_rate_limit");
        assert_eq!(map_status(503, "").code, "groq_unavailable");
        assert_eq!(map_status(418, "x").code, "groq_error");
        assert!(map_status(500, "boom").detail.unwrap().contains("boom"));
        assert!(retryable(&map_status(502, "")));
        assert!(!retryable(&map_status(401, "")));
    }

    #[test]
    fn parses_text() {
        assert_eq!(parse_text(r#"{"text":" hola mundo ","x_groq":{}}"#).unwrap(), "hola mundo");
        assert_eq!(parse_text("nope").unwrap_err().code, "groq_bad_response");
        assert_eq!(parse_text("{}").unwrap_err().code, "groq_bad_response");
    }

    #[test]
    fn opus_upload_is_much_smaller_than_wav() {
        // Uses a local ffmpeg when one is present (dev machines); skipped otherwise.
        let Some(ffmpeg) = std::env::var_os("LIGHTSPER_TEST_FFMPEG") else { return };
        let samples: Vec<f32> = (0..16_000 * 10).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let wav = super::super::dsp::wav_bytes(&samples);
        let ogg = to_opus(std::path::Path::new(&ffmpeg), &wav).unwrap();
        assert_eq!(&ogg[..4], b"OggS");
        assert!(ogg.len() * 4 < wav.len(), "ogg {} vs wav {}", ogg.len(), wav.len());
    }

    /// Real request against Groq: WAV vs Opus. Manual only:
    /// LIGHTSPER_TEST_FFMPEG=<ffmpeg> LIGHTSPER_TEST_AUDIO=<file> cargo test --lib groq_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn groq_live_wav_vs_opus() {
        let ffmpeg = std::env::var_os("LIGHTSPER_TEST_FFMPEG").expect("ffmpeg");
        let audio = std::env::var_os("LIGHTSPER_TEST_AUDIO").expect("audio");
        let samples = super::super::decode::decode_file(std::path::Path::new(&audio)).unwrap();
        let key = crate::secrets::groq_key().expect("groq key");
        let wav = super::super::dsp::wav_bytes(&samples);
        let ogg = to_opus(std::path::Path::new(&ffmpeg), &wav).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let fields = form_fields("whisper-large-v3-turbo", "es", None);
        for round in 0..3 {
            for (label, up) in [
                ("wav", Upload::wav(wav.clone())),
                ("ogg", Upload { bytes: ogg.clone(), name: "audio.ogg", mime: "audio/ogg" }),
            ] {
                let kb = up.bytes.len() / 1024;
                let t0 = std::time::Instant::now();
                let text = rt.block_on(send_once(&key, up, fields.clone(), Duration::from_secs(30))).unwrap();
                println!("round {round} {label} {kb} KB: {} ms | {text}", t0.elapsed().as_millis());
            }
        }
    }

    #[test]
    fn timeout_grows_with_audio() {
        assert!(timeout_for(600.0) > timeout_for(10.0));
        assert!(timeout_for(0.0) >= Duration::from_secs(6));
    }

    #[test]
    fn a_short_clip_gives_up_within_about_eight_seconds() {
        // Two attempts of a 5 s clip must not add up to the old ~34 s.
        assert!(timeout_for(5.0) <= Duration::from_secs(8));
        assert!(timeout_for(5.0) * 2 < Duration::from_secs(20));
    }

    #[test]
    fn encode_timeout_grows_with_audio() {
        assert_eq!(encode_timeout(0.0), Duration::from_secs(5));
        assert!(encode_timeout(600.0) > encode_timeout(10.0));
    }

    #[test]
    fn error_summary_has_code_and_detail() {
        let e = map_status(503, "overloaded");
        assert_eq!(describe_failure(&e), "groq_unavailable (HTTP 503: overloaded)");
        assert_eq!(describe_failure(&AppError::new("offline", "x")), "offline");
    }

    #[cfg(windows)]
    #[test]
    fn a_stuck_child_is_killed_at_the_deadline() {
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 20"]);
        let t0 = std::time::Instant::now();
        let r = run_bounded(cmd, Vec::new(), Duration::from_millis(1500));
        assert_eq!(r.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(t0.elapsed() < Duration::from_secs(10));
    }

    #[cfg(windows)]
    #[test]
    fn a_quick_child_returns_its_output() {
        let mut cmd = std::process::Command::new("findstr");
        cmd.arg("^");
        let out = run_bounded(cmd, b"hola\r\n".to_vec(), Duration::from_secs(10)).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("hola"));
    }
}
