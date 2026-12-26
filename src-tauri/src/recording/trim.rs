//! "Recortar video": the trimmer window and the cut itself.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use super::encoder::Encoder;
use super::finish;
use super::proc::{self, Priority};
use super::tools;
use super::trim_plan::{self, Plan, ProbeInfo};
use crate::error::{AppError, AppResult};
use crate::winmgr::{self, WinOpts};

/// Probe results of the last files, so one file is probed once however many
/// steps of a flow ask (history, trimmer page, trim, GIF copy).
static PROBES: parking_lot::Mutex<trim_plan::ProbeCache> = parking_lot::Mutex::new(trim_plan::ProbeCache::new());

/// ffprobe result of `path`; a repeat call for the same path, length and
/// modified time (read before ffprobe starts) is answered from the cache.
/// Failures are never cached.
pub fn probe_path(ffprobe: &Path, path: &Path) -> Option<ProbeInfo> {
    trim_plan::probe_cached(&PROBES, trim_plan::ProbeKey::of(path), || run_ffprobe(ffprobe, path))
}

fn run_ffprobe(ffprobe: &Path, path: &Path) -> Option<ProbeInfo> {
    let a: Vec<String> = [
        "-v",
        "error",
        "-show_entries",
        "format=duration:stream=codec_type,width,height,avg_frame_rate",
        "-of",
        "json",
    ]
    .map(String::from)
    .into_iter()
    .chain([path.to_string_lossy().to_string()])
    .collect();
    let out = proc::run(ffprobe, &a, Priority::Normal, Duration::from_secs(20)).ok()?;
    trim_plan::parse_probe(&out)
}

pub(super) fn not_ready() -> AppError {
    AppError::new(
        "tools_missing",
        "El grabador de video todavía se está preparando. Probá en unos segundos.",
    )
}

pub async fn probe(path: PathBuf) -> AppResult<ProbeInfo> {
    let tools = tools::get().ok_or_else(not_ready)?;
    if !path.is_file() {
        return Err(AppError::new(
            "not_found",
            "No se encontró el video. Puede que se haya movido o borrado.",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || probe_path(&tools.ffprobe, &path))
        .await
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("probe_failed", "No se pudo leer el video."))
}

/// Cut `[start, end)` seconds, copy the clip and add it to the history.
/// `mute` leaves its sound out; the original file is never touched.
pub async fn trim(app: &AppHandle, path: PathBuf, start: f64, end: f64, mute: bool) -> AppResult<PathBuf> {
    let tools = tools::get().ok_or_else(not_ready)?;
    crate::busy::ensure_not_installing()?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> AppResult<PathBuf> {
        let _export = crate::busy::export_guard();
        let t0 = Instant::now();
        let info = probe_path(&tools.ffprobe, &path)
            .ok_or_else(|| AppError::new("probe_failed", "No se pudo leer el video."))?;
        let duration = info.duration_ms as f64 / 1000.0;
        let plan = trim_plan::plan(duration, start, end).ok_or_else(|| {
            AppError::new("bad_range", "Elegí un tramo de al menos medio segundo.")
        })?;
        let mute = mute && info.has_audio;
        let has_audio = info.has_audio && !mute;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Video".into());
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| crate::paths::videos_dir(&app));
        let out = finish::unique(&dir.join(format!("{stem} ({}).mp4", trim_plan::suffix(&plan, mute))));
        match &plan {
            Plan::Whole if !mute => {
                std::fs::copy(&path, &out)?;
            }
            p => {
                let reencode = matches!(p, Plan::Reencode { .. });
                cut_with_fallback(&out, tools.encoder, reencode, |encoder| {
                    let argv = trim_plan::plan_args(p, &path, &out, encoder, info.fps, mute);
                    proc::run(
                        &tools.ffmpeg,
                        &argv,
                        Priority::Normal,
                        Duration::from_secs(1800),
                    )
                })?;
            }
        }
        let seq = finish::copy_video(&app, &out);
        log::info!(
            "latency: trim ({:?}) → clipboard {} ms",
            plan,
            t0.elapsed().as_millis()
        );
        let (s, e) = match plan {
            Plan::Whole => (0.0, duration),
            Plan::CopyHead { end } => (0.0, end),
            Plan::Reencode { start, end } => (start, end),
        };
        // The history entry renders a thumbnail (an ffmpeg run): do it, and the
        // transcript that needs its id, in the background, so the page shows
        // the result as the "Video copiado" toast appears.
        let (ffmpeg, out2) = (tools.ffmpeg.clone(), out.clone());
        let voice_only = has_audio && crate::media_history::is_voice_only(&app, &path);
        std::thread::spawn(move || {
            let item = finish::add_to_history(
                &app,
                &ffmpeg,
                &out2,
                (info.width, info.height),
                ((e - s) * 1000.0) as u64,
                has_audio,
                voice_only,
            );
            // "Guardar: guarda solo ese tramo, con su transcripción si tiene audio".
            // Only when "Voz de los videos" is on, since it sends the audio to
            // Groq, and never what the computer played: that audio must be
            // known to be the microphone alone.
            if voice_only && crate::settings::get(&app).clipboard.transcribe_video_voice {
                finish::transcript(&app, &ffmpeg, &out2, &item.id, &out2, seq);
            }
        });
        Ok(out)
    })
    .await
    .map_err(AppError::internal)?
}

/// Cut into `out`: `run` is one ffmpeg pass with the encoder it is given. A
/// failed pass removes `out`: ffmpeg creates it before encoding, and an
/// empty or unplayable "(recorte).mp4" would stay next to the video.
fn cut_with_fallback(
    out: &Path,
    encoder: Encoder,
    reencode: bool,
    mut run: impl FnMut(Encoder) -> Result<String, String>,
) -> AppResult<()> {
    let mut pass = |enc: Encoder| {
        let r = run(enc);
        if r.is_err() {
            let _ = std::fs::remove_file(out);
        }
        r
    };
    let failed =
        |e: String| AppError::new("trim_failed", "No se pudo recortar el video.").with_detail(e);
    match pass(encoder) {
        Ok(_) => Ok(()),
        // A GPU encoder may refuse odd sizes: retry on the CPU once.
        Err(e) if reencode && encoder.is_hardware() => {
            log::warn!(
                "trim with {} failed ({e}); retrying with libx264",
                encoder.name()
            );
            pass(Encoder::X264).map(|_| ()).map_err(failed)
        }
        Err(e) => Err(failed(e)),
    }
}

/// How far (logical px) the `n`th open trimmer sits from the centre, down
/// and right, so a new one never hides the last; it wraps after six.
fn cascade_step(n: usize) -> i32 {
    (n % 6) as i32 * 28
}

/// Open a trimmer window for `path` (label `trimmer-<id>`).
pub fn open(app: &AppHandle, path: PathBuf) {
    if !path.is_file() {
        crate::toast::error(app, "No se encontró el video para recortar.");
        return;
    }
    let _ = app.asset_protocol_scope().allow_file(&path);
    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    let enc: String =
        url::form_urlencoded::byte_serialize(path.to_string_lossy().as_bytes()).collect();
    let mut o = WinOpts::new(
        &format!("trimmer-{id}"),
        &format!("trimmer.html?id={id}&path={enc}"),
    );
    o.title = "Recortar video · Lightsper".into();
    o.size = (920.0, 640.0);
    o.min_size = Some((640.0, 480.0));
    o.resizable = true;
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || match winmgr::build(&app2, &o) {
        Ok(w) => {
            let _ = w.center();
            winmgr::fit_to_screen(&w, o.size, o.min_size.unwrap_or(o.size));
            let others = app2.webview_windows().keys().filter(|l| l.starts_with("trimmer-")).count().saturating_sub(1);
            let step = cascade_step(others);
            if step > 0 {
                if let (Ok(p), Ok(scale)) = (w.outer_position(), w.scale_factor()) {
                    let d = (step as f64 * scale).round() as i32;
                    let _ = w.set_position(tauri::PhysicalPosition::new(p.x + d, p.y + d));
                }
            }
            winmgr::show_when_ready(&w);
        }
        Err(e) => log::error!("trimmer window: {e}"),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_new_trimmer_steps_down_and_right_from_the_last() {
        assert_eq!(cascade_step(0), 0);
        assert_eq!(cascade_step(1), 28);
        assert_eq!(cascade_step(3), 84);
        // After six it starts again at the centre instead of walking off screen.
        assert_eq!(cascade_step(6), 0);
        assert_eq!(cascade_step(7), 28);
    }

    /// `Video (recorte).mp4` in a fresh temp folder of its own.
    fn scratch_out() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lightsper-trim-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("Video (recorte).mp4")
    }

    /// Run `cut_with_fallback` with ffmpeg stood in by `outcome`: each pass
    /// creates `out` first, as ffmpeg -y does. Returns the result, the
    /// encoders tried and whether `out` is still there.
    fn cut(
        encoder: Encoder,
        reencode: bool,
        outcome: impl Fn(Encoder) -> Result<String, String>,
    ) -> (AppResult<()>, Vec<Encoder>, bool) {
        let out = scratch_out();
        let mut tried = Vec::new();
        let r = cut_with_fallback(&out, encoder, reencode, |enc| {
            tried.push(enc);
            std::fs::write(&out, b"").unwrap();
            outcome(enc)
        });
        let left = out.exists();
        let _ = std::fs::remove_dir_all(out.parent().unwrap());
        (r, tried, left)
    }

    // Both encoders failing left an unplayable "(recorte).mp4" next to the
    // video, and the next try was named "(recorte) (2).mp4".
    #[test]
    fn a_cut_that_fails_on_the_gpu_and_on_the_cpu_leaves_no_file() {
        let (r, tried, left) = cut(Encoder::Nvenc, true, |_| Err("encode failed".into()));
        let e = r.unwrap_err();
        assert_eq!(e.code, "trim_failed");
        assert_eq!(e.message, "No se pudo recortar el video.");
        assert_eq!(tried, vec![Encoder::Nvenc, Encoder::X264]);
        assert!(!left, "the failed cut left its file behind");
    }

    #[test]
    fn a_cut_the_gpu_refused_is_made_on_the_cpu() {
        let gpu_refuses = |enc: Encoder| {
            if enc.is_hardware() {
                Err("odd size".into())
            } else {
                Ok(String::new())
            }
        };
        let (r, tried, left) = cut(Encoder::Nvenc, true, gpu_refuses);
        assert!(r.is_ok());
        assert_eq!(tried, vec![Encoder::Nvenc, Encoder::X264]);
        assert!(left, "the CPU cut is the result");
    }

    #[test]
    fn a_cut_that_is_not_a_gpu_reencode_fails_at_once_and_leaves_no_file() {
        for (encoder, reencode) in [(Encoder::Nvenc, false), (Encoder::X264, true)] {
            let (r, tried, left) = cut(encoder, reencode, |_| Err("encode failed".into()));
            assert_eq!(r.unwrap_err().code, "trim_failed");
            assert_eq!(tried, vec![encoder]);
            assert!(!left);
        }
    }
}
