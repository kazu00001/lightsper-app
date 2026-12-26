//! Turning segments into a finished video: a single segment is the video as it
//! is, several are joined (stream copy). The voice is transcribed meanwhile.
//! Clipboard first, then thumbnail and history.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::args;
use super::audio;
use super::manifest::Manifest;
use super::proc::{self, Priority};
use super::session::Finished;
use super::tools;
use crate::dictation::Segment;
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

/// Whether an MP4 was closed properly. A segment is written in fragments and
/// becomes a plain MP4 when ffmpeg ends well; one cut short keeps its `moof`
/// boxes, or ends in the middle of one.
fn is_finished_mp4(p: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let walk = || -> std::io::Result<bool> {
        let mut f = std::fs::File::open(p)?;
        let len = f.metadata()?.len();
        let (mut at, mut index) = (0u64, false);
        while at < len {
            let (mut head, mut long) = ([0u8; 8], [0u8; 8]);
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut head)?;
            let size = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
                0 => len - at,
                1 => {
                    f.read_exact(&mut long)?;
                    u64::from_be_bytes(long)
                }
                n => n as u64,
            };
            if size < 8 || size > len - at || &head[4..] == b"moof" {
                return Ok(false);
            }
            index |= &head[4..] == b"moov";
            at += size;
        }
        Ok(index)
    };
    walk().unwrap_or(false)
}

/// Move a finished file to `out`, across disks too.
fn move_file(from: &Path, out: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, out).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, out).map(|_| ()).inspect_err(|_| {
        let _ = std::fs::remove_file(out);
    })
}

/// The video of a recording: its only segment as it is, else all of them
/// joined.
fn assemble(ffmpeg: &Path, work: &Path, segments: &[PathBuf], out: &Path, reencode: bool) -> Result<(), String> {
    if let [only] = segments {
        if is_finished_mp4(only) {
            return move_file(only, out).map_err(|e| e.to_string());
        }
    }
    concat_with(ffmpeg, work, segments, out, reencode)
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
/// `voice_only`: its sound is known to be the microphone alone.
pub fn add_to_history(
    app: &AppHandle,
    ffmpeg: &Path,
    path: &Path,
    size: (u32, u32),
    duration_ms: u64,
    has_audio: bool,
    voice_only: bool,
) -> MediaItem {
    let mut item = MediaItem::new(MediaKind::Video, path);
    item.width = size.0;
    item.height = size.1;
    item.duration_ms = duration_ms;
    item.has_audio = has_audio;
    item.thumb = thumbnail(app, ffmpeg, path, &item.id);
    if let Err(e) = media_history::add(app, &item) {
        log::warn!("media history: {e}");
    } else if voice_only {
        if let Err(e) = media_history::set_voice_only(app, &item.id) {
            log::warn!("media history: {e}");
        }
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

/// How long after the stop the clipboard waits for the transcript that goes
/// with the video ("incluir al copiar"). After that the video is copied alone
/// and the text joins it when it arrives.
const TRANSCRIPT_WAIT: Duration = Duration::from_secs(3);

/// The voice of a recording, transcribed while its video is being finished.
struct Voice(Receiver<Result<Vec<Segment>, String>>);

impl Voice {
    /// Takes over `wav` (16 kHz mono) and deletes it when done.
    fn start(app: &AppHandle, wav: PathBuf) -> Voice {
        let (tx, rx) = channel();
        let app = app.clone();
        std::thread::spawn(move || {
            let t0 = Instant::now();
            let r = tauri::async_runtime::block_on(crate::dictation::transcribe_path_timed(&app, &wav));
            let _ = std::fs::remove_file(&wav);
            if let Ok(s) = &r {
                log::info!("latency: video transcript {} segment(s) in {} ms", s.len(), t0.elapsed().as_millis());
            }
            let _ = tx.send(r.map_err(|e| {
                log::warn!("video transcript: {} ({:?})", e.message, e.detail);
                e.message
            }));
        });
        Voice(rx)
    }

    /// The transcript if it is ready within `wait`.
    fn within(&self, wait: Duration) -> Option<Result<Vec<Segment>, String>> {
        self.0.recv_timeout(wait).ok()
    }

    fn finish(self) -> Result<Vec<Segment>, String> {
        self.0.recv().unwrap_or_else(|_| Ok(Vec::new()))
    }
}

/// `release` frees the session (hotkey, Quit and Update work again); it runs
/// as soon as the video is on the clipboard, before thumbnail and history.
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
    // The voice goes on its way first: transcribing takes longer than the file.
    // Its audio leaves the work folder, which is deleted once the video exists.
    let mut voice = f.mic_wav.as_ref().filter(|p| p.is_file()).and_then(|p| {
        let keep = crate::paths::temp_dir(app).join(format!("mic-{}.wav", f.id));
        std::fs::rename(p, &keep).ok()?;
        Some(Voice::start(app, keep))
    });
    let out = unique(
        &crate::paths::videos_dir(app)
            .join(format!("Grabación {}.mp4", crate::paths::file_stamp())),
    );
    if let Err(e) = assemble(&tools.ffmpeg, &f.dir, &segments, &out, f.reencode) {
        log::error!("recording file: {e}");
        crate::toast::error(
            app,
            "No se pudo guardar el video. Quedó en Videos pendientes de recuperación.",
        );
        return;
    }
    let _ = std::fs::remove_dir_all(&f.dir);
    let file_ms = t0.elapsed().as_millis();

    let attach = voice.is_some() && crate::settings::get(app).clipboard.include_transcript_on_copy;
    let ready = voice.as_ref().and_then(|v| {
        v.within(Duration::ZERO).or_else(|| {
            let left = TRANSCRIPT_WAIT.checked_sub(t0.elapsed()).filter(|_| attach)?;
            crate::toast::show(app, "Transcribiendo la voz del video…", crate::toast::Kind::Info);
            v.within(left)
        })
    });
    let mut text = None;
    if let Some(r) = ready {
        voice = None;
        // A failure is said before the copy: the notice of the copy then waits
        // for it, and both are read.
        text = save_transcript(app, r, &out, f.duration_ms);
    }
    let clip = match &text {
        Some((md, _)) if attach => copy_video_with(app, &out, md),
        _ => copy_video(app, &out),
    };
    release();
    log::info!(
        "latency: recording stop (request → clipboard ready) {} ms (file at {file_ms} ms), {} segment(s), transcript {}",
        t0.elapsed().as_millis(),
        segments.len(),
        text.is_some()
    );

    let item = add_to_history(
        app,
        &tools.ffmpeg,
        &out,
        f.out_size,
        f.duration_ms,
        f.has_audio,
        f.voice_only,
    );
    if let Some(v) = voice {
        text = save_transcript(app, v.finish(), &out, f.duration_ms);
        let still_ours = clip.is_some_and(|q| crate::platform::clipboard_sequence() == q);
        if let Some((md, _)) = text.as_ref().filter(|_| attach && still_ours) {
            if crate::platform::clipboard_set_files(&[out.clone(), md.clone()], None, false).is_ok() {
                crate::toast::success(app, "Transcripción agregada al video");
            }
        }
    }
    if let Some((_, t)) = &text {
        let _ = media_history::set_transcript(app, &item.id, t);
    }
}

/// Transcript → timestamped `<video>.md` next to the video. Returns its path
/// and the plain text (for the history); `None` without speech or on error
/// (the error is shown as a toast).
fn save_transcript(
    app: &AppHandle,
    voice: Result<Vec<Segment>, String>,
    video: &Path,
    duration_ms: u64,
) -> Option<(PathBuf, String)> {
    let segments = match voice {
        Ok(s) if !s.is_empty() => s,
        Ok(_) => return None,
        Err(e) => {
            crate::toast::error(app, &format!("No se pudo transcribir el video: {e}"));
            return None;
        }
    };
    let name = video.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let md = super::transcript::md_path(video);
    if let Err(e) = std::fs::write(&md, super::transcript::to_markdown(&name, duration_ms, &segments)) {
        log::warn!("transcript file: {e}");
        return None;
    }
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
        false,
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

    fn work_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ct-finish-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend(kind);
        b.extend(body);
        b
    }

    fn mp4(boxes: &[&[u8; 4]]) -> Vec<u8> {
        boxes.iter().flat_map(|k| mp4_box(k, b"0123")).collect()
    }

    #[test]
    fn only_a_segment_that_closed_well_is_a_finished_video() {
        let d = work_dir("boxes");
        let p = d.join("seg.mp4");
        let finished = |bytes: &[u8]| {
            std::fs::write(&p, bytes).unwrap();
            is_finished_mp4(&p)
        };
        assert!(finished(&mp4(&[b"ftyp", b"free", b"mdat", b"moov"])));
        // Killed while recording: still in fragments, or cut in one.
        assert!(!finished(&mp4(&[b"ftyp", b"moov", b"moof", b"mdat"])));
        let whole = mp4(&[b"ftyp", b"mdat", b"moov"]);
        assert!(!finished(&whole[..whole.len() - 2]));
        assert!(!finished(&mp4(&[b"ftyp", b"mdat"])));
        assert!(!finished(b""));
        assert!(!is_finished_mp4(&d.join("missing.mp4")));
        // Past 4 GB the sound and picture use a 64-bit size.
        let mut long = mp4(&[b"ftyp"]);
        long.extend([0, 0, 0, 1]);
        long.extend(b"mdat");
        long.extend(20u64.to_be_bytes());
        long.extend(b"0123");
        long.extend(mp4(&[b"moov"]));
        assert!(finished(&long));
        let _ = std::fs::remove_dir_all(d);
    }

    /// No ffmpeg in this test: the file must be moved, not joined.
    #[test]
    fn a_recording_of_one_segment_is_its_segment() {
        let d = work_dir("one");
        let (seg, out) = (d.join("seg_000.mp4"), d.join("Grabación.mp4"));
        let bytes = mp4(&[b"ftyp", b"mdat", b"moov"]);
        std::fs::write(&seg, &bytes).unwrap();
        assemble(Path::new("no-ffmpeg"), &d, &[seg.clone()], &out, false).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), bytes);
        assert!(!seg.exists());
        // One that was cut short needs ffmpeg, which is not there.
        std::fs::write(&seg, mp4(&[b"ftyp", b"moov", b"moof"])).unwrap();
        assert!(assemble(Path::new("no-ffmpeg"), &d, &[seg], &d.join("b.mp4"), false).is_err());
        let _ = std::fs::remove_dir_all(d);
    }
}
