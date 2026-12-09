//! Turning segments into a finished video: concat (stream copy), clipboard
//! first, then thumbnail, history and the optional voice transcript.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::args;
use super::audio;
use super::manifest::Manifest;
use super::proc::{self, Priority};
use super::session::Finished;
use super::tools;
use crate::media_history::{self, MediaItem, MediaKind};

/// `name.mp4`, or `name (2).mp4`… when taken.
pub fn unique(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..)
        .map(|i| dir.join(format!("{stem} ({i}){ext}")))
        .find(|c| !c.exists())
        .unwrap_or_else(|| p.to_path_buf())
}

/// Join `segments` into `out` without re-encoding.
pub fn concat(ffmpeg: &Path, work: &Path, segments: &[PathBuf], out: &Path) -> Result<(), String> {
    concat_with(ffmpeg, work, segments, out, false)
}

/// [`concat`], re-encoding when the segments do not share one encoder.
pub fn concat_with(
    ffmpeg: &Path,
    work: &Path,
    segments: &[PathBuf],
    out: &Path,
    reencode: bool,
) -> Result<(), String> {
    let list = work.join(format!("concat-{}.ffconcat", uuid::Uuid::new_v4().simple()));
    std::fs::write(&list, args::concat_list(segments)).map_err(|e| e.to_string())?;
    let r = proc::run(
        ffmpeg,
        &args::concat_args_with(&list, out, reencode),
        Priority::Normal,
        Duration::from_secs(600),
    );
    let _ = std::fs::remove_file(&list);
    if r.is_err() {
        // A failed join can leave a truncated MP4 in the user's Videos.
        let _ = std::fs::remove_file(out);
    }
    r.map(|_| ())
}

fn thumbnail(app: &AppHandle, ffmpeg: &Path, video: &Path, id: &str) -> String {
    let tp = crate::paths::thumbs_dir(app).join(format!("{id}.png"));
    match proc::run(
        ffmpeg,
        &args::thumbnail_args(video, &tp, 320),
        Priority::Low,
        Duration::from_secs(20),
    ) {
        Ok(_) if tp.is_file() => tp.to_string_lossy().to_string(),
        Ok(_) => String::new(),
        Err(e) => {
            log::warn!("thumbnail: {e}");
            String::new()
        }
    }
}

/// Register a finished video in the history (thumbnail generated here).
pub fn add_to_history(
    app: &AppHandle,
    ffmpeg: &Path,
    path: &Path,
    size: (u32, u32),
    duration_ms: u64,
    has_audio: bool,
) -> MediaItem {
    let mut item = MediaItem::new(MediaKind::Video, path);
    item.width = size.0;
    item.height = size.1;
    item.duration_ms = duration_ms;
    item.has_audio = has_audio;
    item.thumb = thumbnail(app, ffmpeg, path, &item.id);
    if let Err(e) = media_history::add(app, &item) {
        log::warn!("media history: {e}");
    }
    item
}

/// Transcribe `wav` (any format ffmpeg reads) and attach the text to the
/// history item; with "incluir al copiar", re-copy the video with the text
/// when the clipboard still holds our copy.
pub fn transcript(
    app: &AppHandle,
    ffmpeg: &Path,
    source: &Path,
    item_id: &str,
    video: &Path,
    clip_seq: Option<u32>,
) {
    let wav =
        crate::paths::temp_dir(app).join(format!("voice-{}.wav", uuid::Uuid::new_v4().simple()));
    if let Err(e) = proc::run(
        ffmpeg,
        &args::wav16k_args(source, &wav),
        Priority::Low,
        Duration::from_secs(300),
    ) {
        log::warn!("transcript audio: {e}");
        return;
    }
    let r = tauri::async_runtime::block_on(crate::dictation::transcribe_path(app, &wav));
    let _ = std::fs::remove_file(&wav);
    let text = match r {
        Ok(t) if !t.trim().is_empty() => t,
        Ok(_) => return,
        Err(e) => {
            log::warn!("video transcript: {e}");
            crate::toast::error(app, "No se pudo transcribir la voz del video.");
            return;
        }
    };
    let _ = media_history::set_transcript(app, item_id, &text);
    let s = crate::settings::get(app);
    if s.clipboard.include_transcript_on_copy {
        let still_ours = clip_seq
            .map(|q| crate::platform::clipboard_sequence() == q)
            .unwrap_or(false);
        if still_ours {
            if crate::platform::clipboard_set_files(&[video.to_path_buf()], Some(&text), false)
                .is_ok()
            {
                crate::toast::success(app, "Transcripción agregada al video");
            }
        }
    }
}

/// Clipboard + toast, as fast as possible. Returns the clipboard sequence
/// number right after our write.
pub fn copy_video(app: &AppHandle, path: &Path) -> Option<u32> {
    match crate::platform::clipboard_set_files(&[path.to_path_buf()], None, false) {
        Ok(()) => {
            crate::toast::success(app, "Video copiado para pegar");
            Some(crate::platform::clipboard_sequence())
        }
        Err(e) => {
            log::warn!("clipboard video: {e:#}");
            crate::toast::success(app, "Video guardado en Videos");
            None
        }
    }
}

/// `release` frees the session (hotkey, Quit and Update work again); it runs
/// as soon as the video is on the clipboard, before thumbnail and transcript.
pub fn finalize_recording(app: &AppHandle, f: Finished, t0: Instant, release: &mut dyn FnMut()) {
    if let Some(t) = &f.mic_tee {
        audio::close_tee(t);
    }
    let Some(tools) = tools::get() else {
        crate::toast::error(
            app,
            "No se pudo guardar el video. Quedó en Videos pendientes de recuperación.",
        );
        return;
    };
    let existing = f.manifest.existing_segments(&f.dir);
    let segments: Vec<PathBuf> = f
        .segments
        .iter()
        .filter(|p| existing.contains(p))
        .cloned()
        .collect();
    if segments.is_empty() || f.duration_ms < 250 {
        crate::toast::show(app, "No se grabó nada", crate::toast::Kind::Info);
        let _ = std::fs::remove_dir_all(&f.dir);
        return;
    }
    let out = unique(
        &crate::paths::videos_dir(app)
            .join(format!("Grabación {}.mp4", crate::paths::file_stamp())),
    );
    if let Err(e) = concat_with(&tools.ffmpeg, &f.dir, &segments, &out, f.reencode) {
        log::error!("recording concat: {e}");
        crate::toast::error(
            app,
            "No se pudo guardar el video. Quedó en Videos pendientes de recuperación.",
        );
        return;
    }
    // Keep the mic copy for the transcript, drop the work folder (it is no
    // longer a pending recovery).
    let mic = f.mic_wav.as_ref().filter(|p| p.is_file()).map(|p| {
        let keep = crate::paths::temp_dir(app).join(format!("mic-{}.wav", f.id));
        if std::fs::rename(p, &keep).is_ok() {
            keep
        } else {
            p.clone()
        }
    });
    let _ = std::fs::remove_dir_all(&f.dir);

    // With "incluir al copiar", the video and its transcript reach the
    // clipboard together, once the transcript is ready.
    let attach = mic.is_some() && crate::settings::get(app).clipboard.include_transcript_on_copy;
    let written = mic.as_ref().filter(|_| attach).and_then(|m| {
        crate::toast::show(app, "Transcribiendo la voz del video…", crate::toast::Kind::Info);
        write_transcript(app, &tools.ffmpeg, m, &out, f.duration_ms)
    });
    match &written {
        Some((md, _)) => copy_video_with(app, &out, md),
        None => copy_video(app, &out),
    };
    release();
    log::info!(
        "latency: recording stop (request → clipboard ready) {} ms, {} segment(s), transcript {}",
        t0.elapsed().as_millis(),
        segments.len(),
        written.is_some()
    );

    let item = add_to_history(
        app,
        &tools.ffmpeg,
        &out,
        f.out_size,
        f.duration_ms,
        f.has_audio,
    );
    match (&written, &mic) {
        (Some((_, text)), _) => {
            let _ = media_history::set_transcript(app, &item.id, text);
        }
        // Not attached: transcribe in the background of this thread, as before.
        (None, Some(m)) if !attach => {
            if let Some((_, text)) = write_transcript(app, &tools.ffmpeg, m, &out, f.duration_ms) {
                let _ = media_history::set_transcript(app, &item.id, &text);
            }
        }
        _ => {}
    }
    if let Some(m) = mic {
        let _ = std::fs::remove_file(&m);
    }
}

/// Mic audio → timestamped `<video>.md` next to the video. Returns its path
/// and the plain text (for the history); `None` without speech or on error
/// (the error is shown as a toast).
fn write_transcript(app: &AppHandle, ffmpeg: &Path, mic: &Path, video: &Path, duration_ms: u64) -> Option<(PathBuf, String)> {
    let t0 = Instant::now();
    let wav = crate::paths::temp_dir(app).join(format!("voice-{}.wav", uuid::Uuid::new_v4().simple()));
    if let Err(e) = proc::run(ffmpeg, &args::wav16k_args(mic, &wav), Priority::Normal, Duration::from_secs(300)) {
        log::warn!("transcript audio: {e}");
        return None;
    }
    let r = tauri::async_runtime::block_on(crate::dictation::transcribe_path_timed(app, &wav));
    let _ = std::fs::remove_file(&wav);
    let segments = match r {
        Ok(s) if !s.is_empty() => s,
        Ok(_) => return None,
        Err(e) => {
            log::warn!("video transcript: {} ({:?})", e.message, e.detail);
            crate::toast::error(app, &format!("No se pudo transcribir el video: {}", e.message));
            return None;
        }
    };
    let name = video.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let md = super::transcript::md_path(video);
    if let Err(e) = std::fs::write(&md, super::transcript::to_markdown(&name, duration_ms, &segments)) {
        log::warn!("transcript file: {e}");
        return None;
    }
    log::info!("latency: video transcript {} segment(s) in {} ms", segments.len(), t0.elapsed().as_millis());
    let text = segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
    Some((md, text))
}

/// Video + its transcript on the clipboard in one write.
fn copy_video_with(app: &AppHandle, video: &Path, md: &Path) -> Option<u32> {
    match crate::platform::clipboard_set_files(&[video.to_path_buf(), md.to_path_buf()], None, false) {
        Ok(()) => {
            crate::toast::success(app, "Video y transcripción copiados para pegar");
            Some(crate::platform::clipboard_sequence())
        }
        Err(e) => {
            log::warn!("clipboard video+transcript: {e:#}");
            copy_video(app, video)
        }
    }
}

/// "Videos pendientes de recuperación" → rebuild the video from its segments.
pub fn recover(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    let tools = tools::get().ok_or("El grabador de video todavía no está listo.")?;
    let dir = crate::paths::recordings_work_dir(app).join(id);
    let m = Manifest::load(&dir).ok_or("No se encontró ese video.")?;
    let segs = m.existing_segments(&dir);
    if segs.is_empty() {
        return Err("Ese video no tiene partes recuperables.".into());
    }
    let out = unique(&crate::paths::videos_dir(app).join(format!(
        "Grabación recuperada {}.mp4",
        crate::paths::file_stamp()
    )));
    concat(&tools.ffmpeg, &dir, &segs, &out).map_err(|e| {
        log::error!("recover concat: {e}");
        "No se pudo recuperar el video.".to_string()
    })?;
    let info = super::trim::probe_path(&tools.ffprobe, &out).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    add_to_history(
        app,
        &tools.ffmpeg,
        &out,
        (m.width, m.height),
        info.duration_ms,
        info.has_audio,
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_adds_a_number() {
        let d = std::env::temp_dir().join(format!("ct-unique-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("Grabación.mp4");
        assert_eq!(unique(&p), p);
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(unique(&p), d.join("Grabación (2).mp4"));
    }
}
