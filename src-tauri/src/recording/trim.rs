//! "Recortar video": the trimmer window and the cut itself.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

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
pub async fn trim(app: &AppHandle, path: PathBuf, start: f64, end: f64) -> AppResult<PathBuf> {
    let tools = tools::get().ok_or_else(not_ready)?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> AppResult<PathBuf> {
        let t0 = Instant::now();
        let info = probe_path(&tools.ffprobe, &path)
            .ok_or_else(|| AppError::new("probe_failed", "No se pudo leer el video."))?;
        let duration = info.duration_ms as f64 / 1000.0;
        let plan = trim_plan::plan(duration, start, end).ok_or_else(|| {
            AppError::new("bad_range", "Elegí un tramo de al menos medio segundo.")
        })?;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Video".into());
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| crate::paths::videos_dir(&app));
        let out = finish::unique(&dir.join(format!("{stem} (recorte).mp4")));
        match &plan {
            Plan::Whole => {
                std::fs::copy(&path, &out)?;
            }
            p => {
                let argv = trim_plan::plan_args(p, &path, &out, tools.encoder, info.fps);
                if let Err(e) = proc::run(
                    &tools.ffmpeg,
                    &argv,
                    Priority::Normal,
                    Duration::from_secs(1800),
                ) {
                    let _ = std::fs::remove_file(&out);
                    // A GPU encoder may refuse odd sizes: retry on the CPU once.
                    if matches!(p, Plan::Reencode { .. }) && tools.encoder.is_hardware() {
                        log::warn!(
                            "trim with {} failed ({e}); retrying with libx264",
                            tools.encoder.name()
                        );
                        let argv = trim_plan::plan_args(
                            p,
                            &path,
                            &out,
                            super::encoder::Encoder::X264,
                            info.fps,
                        );
                        proc::run(
                            &tools.ffmpeg,
                            &argv,
                            Priority::Normal,
                            Duration::from_secs(1800),
                        )
                        .map_err(|e| {
                            AppError::new("trim_failed", "No se pudo recortar el video.")
                                .with_detail(e)
                        })?;
                    } else {
                        return Err(
                            AppError::new("trim_failed", "No se pudo recortar el video.")
                                .with_detail(e),
                        );
                    }
                }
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
        std::thread::spawn(move || {
            let item = finish::add_to_history(
                &app,
                &ffmpeg,
                &out2,
                (info.width, info.height),
                ((e - s) * 1000.0) as u64,
                info.has_audio,
            );
            // "Guardar: guarda solo ese tramo, con su transcripción si tiene audio".
            // Only when "Voz de los videos" is on: it sends the audio to Groq.
            if info.has_audio && crate::settings::get(&app).clipboard.transcribe_video_voice {
                finish::transcript(&app, &ffmpeg, &out2, &item.id, &out2, seq);
            }
        });
        Ok(out)
    })
    .await
    .map_err(AppError::internal)?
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
}
