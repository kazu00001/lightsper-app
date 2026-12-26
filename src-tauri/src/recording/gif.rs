//! Optional "Copiar como GIF" (`capture.videoGifExport`, off by default): the
//! trimmer's chosen span as a light animated GIF, saved next to the video and
//! copied as a file, ready to paste. While the option is off the RPC refuses
//! and the trimmer shows no button.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::proc::{self, Priority};
use super::{finish, tools, trim, trim_plan};
use crate::error::{AppError, AppResult};

/// Frame width cap and rate of the GIF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub max_width: u32,
    pub fps: u32,
}

/// Longer spans get smaller, slower frames so the file stays light: a GIF
/// keeps every frame as a picture.
pub fn look(secs: f64) -> Look {
    if secs <= 10.0 {
        Look { max_width: 640, fps: 15 }
    } else if secs <= 30.0 {
        Look { max_width: 480, fps: 12 }
    } else {
        Look { max_width: 360, fps: 10 }
    }
}

/// ffmpeg arguments for `[start, end)` of `input` → `out`: one 128-colour
/// palette tuned to what moves, looped forever, never upscaled, no audio.
pub fn gif_args(input: &Path, out: &Path, start: f64, end: f64, src_width: u32) -> Vec<String> {
    let l = look(end - start);
    let width = if src_width > 0 { src_width.min(l.max_width) } else { l.max_width };
    let filter = [
        format!("fps={},scale={width}:-1:flags=lanczos,split[a][b]", l.fps),
        "[a]palettegen=max_colors=128:stats_mode=diff[p]".to_string(),
        "[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle".to_string(),
    ]
    .join(";");
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error"].map(String::from).to_vec();
    a.extend([
        "-ss".into(),
        format!("{start:.3}"),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-t".into(),
        format!("{:.3}", end - start),
        "-filter_complex".into(),
        filter,
    ]);
    a.extend(["-an", "-loop", "0"].map(String::from));
    a.push(out.to_string_lossy().to_string());
    a
}

/// Make the GIF, copy it and say so. Refuses while the option is off.
pub async fn copy(app: &AppHandle, path: PathBuf, start: f64, end: f64) -> AppResult<PathBuf> {
    if !crate::settings::get(app).capture.video_gif_export {
        return Err(AppError::new(
            "disabled",
            "Activá «Copiar como GIF» en Configuración › Funciones opcionales.",
        ));
    }
    let tools = tools::get().ok_or_else(trim::not_ready)?;
    crate::busy::ensure_not_installing()?;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> AppResult<PathBuf> {
        let _export = crate::busy::export_guard();
        let t0 = Instant::now();
        let info = trim::probe_path(&tools.ffprobe, &path)
            .ok_or_else(|| AppError::new("probe_failed", "No se pudo leer el video."))?;
        let duration = info.duration_ms as f64 / 1000.0;
        let (s, e) = trim_plan::plan(duration, start, end)
            .ok_or_else(|| AppError::new("bad_range", "Elegí un tramo de al menos medio segundo."))?
            .span(duration);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Video".into());
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| crate::paths::videos_dir(&app));
        let out = finish::unique(&dir.join(format!("{stem}.gif")));
        if let Err(err) = proc::run(
            &tools.ffmpeg,
            &gif_args(&path, &out, s, e, info.width),
            Priority::Normal,
            Duration::from_secs(900),
        ) {
            let _ = std::fs::remove_file(&out);
            return Err(AppError::new("gif_failed", "No se pudo crear el GIF.").with_detail(err));
        }
        if let Err(err) = crate::platform::clipboard_set_files(&[out.clone()], None, false) {
            log::warn!("clipboard gif: {err:#}");
            return Err(AppError::new(
                "clipboard_failed",
                "El GIF quedó junto al video, pero no se pudo copiar.",
            ));
        }
        crate::toast::success(&app, "GIF copiado para pegar");
        log::info!(
            "latency: gif ({:.1} s of video) → clipboard {} ms",
            e - s,
            t0.elapsed().as_millis()
        );
        Ok(out)
    })
    .await
    .map_err(AppError::internal)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_spans_get_lighter_frames() {
        assert_eq!(look(4.0), Look { max_width: 640, fps: 15 });
        assert_eq!(look(10.0), Look { max_width: 640, fps: 15 });
        assert_eq!(look(25.0), Look { max_width: 480, fps: 12 });
        assert_eq!(look(90.0), Look { max_width: 360, fps: 10 });
    }

    #[test]
    fn args_cut_the_span_and_build_a_light_looping_gif() {
        let a = gif_args(Path::new("in.mp4"), Path::new("out.gif"), 2.0, 7.25, 1920).join(" ");
        assert_eq!(
            a,
            "-y -hide_banner -loglevel error -ss 2.000 -i in.mp4 -t 5.250 \
             -filter_complex fps=15,scale=640:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle \
             -an -loop 0 out.gif"
        );
    }

    #[test]
    fn small_videos_are_never_upscaled() {
        let a = gif_args(Path::new("in.mp4"), Path::new("out.gif"), 0.0, 3.0, 400).join(" ");
        assert!(a.contains("scale=400:-1:"), "{a}");
        // Unknown width: the cap alone.
        let a = gif_args(Path::new("in.mp4"), Path::new("out.gif"), 0.0, 3.0, 0).join(" ");
        assert!(a.contains("scale=640:-1:"), "{a}");
    }

    #[test]
    fn the_span_is_the_same_one_the_trim_would_keep() {
        let d = 10.0;
        let span = |s: f64, e: f64| trim_plan::plan(d, s, e).map(|p| p.span(d));
        assert_eq!(span(0.0, 10.0), Some((0.0, 10.0)));
        assert_eq!(span(0.0, 4.5), Some((0.0, 4.5)));
        assert_eq!(span(2.0, 12.0), Some((2.0, 10.0)));
        assert_eq!(span(5.0, 5.1), None);
    }
}
