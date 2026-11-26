//! ffmpeg manager: find or download ffmpeg in the background at startup,
//! verify it, and probe the H.264 encoder once so the first recording starts
//! without any of that work on its path.

use parking_lot::Mutex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use super::args;
use super::encoder::{self, Encoder};
use super::proc::{self, Priority};

pub const EVENT_TOOLS: &str = "recording:tools";

/// Pinned build: Gyan's "essentials" ffmpeg 9.1 (GitHub mirror of
/// https://www.gyan.dev/ffmpeg/builds/). Includes ddagrab, gdigrab, libx264,
/// nvenc, qsv (libvpl) and amf. SHA-256 from the GitHub release asset digest.
const PINNED_URL: &str =
    "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const PINNED_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
/// Fallback: the always-current release build, checked against its published `.sha256`.
const FALLBACK_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub ready: bool,
    pub downloading: bool,
    pub progress: Option<f64>,
    pub error: Option<String>,
    pub encoder: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub encoder: Encoder,
}

struct State {
    status: ToolStatus,
    tools: Option<Tools>,
    busy: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    status: ToolStatus {
        ready: false,
        downloading: false,
        progress: None,
        error: None,
        encoder: None,
    },
    tools: None,
    busy: false,
});

pub fn status() -> ToolStatus {
    STATE.lock().status.clone()
}

/// Ready tools, or `None` while downloading/probing.
pub fn get() -> Option<Tools> {
    STATE.lock().tools.clone()
}

fn set(app: &AppHandle, f: impl FnOnce(&mut ToolStatus)) {
    let s = {
        let mut st = STATE.lock();
        f(&mut st.status);
        st.status.clone()
    };
    let _ = app.emit(EVENT_TOOLS, &s);
}

fn dir(app: &AppHandle) -> PathBuf {
    let d = crate::paths::tools_dir(app).join("ffmpeg");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// An `ffmpeg.exe` next to our executable (bundled installs) wins over the
/// downloaded one.
fn locate(app: &AppHandle) -> Option<(PathBuf, PathBuf)> {
    let exe = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let probe = if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };
    let mut dirs = Vec::new();
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(d);
    }
    dirs.push(dir(app));
    dirs.into_iter()
        .map(|d| (d.join(exe), d.join(probe)))
        .find(|(f, p)| f.is_file() && p.is_file())
}

/// Start in the background: locate or download, then probe. Never blocks.
pub fn ensure(app: &AppHandle) {
    {
        let mut st = STATE.lock();
        if st.busy || st.tools.is_some() {
            return;
        }
        st.busy = true;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let res = ensure_inner(&app).await;
        STATE.lock().busy = false;
        if let Err(e) = res {
            log::error!("recording tools: {e}");
            set(&app, |s| {
                s.downloading = false;
                s.progress = None;
                s.error = Some(e);
            });
        }
    });
}

async fn ensure_inner(app: &AppHandle) -> Result<(), String> {
    let found = match locate(app) {
        Some(f) => f,
        None => {
            set(app, |s| {
                s.downloading = true;
                s.progress = Some(0.0);
                s.error = None;
            });
            download(app).await?;
            locate(app).ok_or("No se encontró ffmpeg en el archivo descargado.")?
        }
    };
    let (ffmpeg, ffprobe) = found;
    let cache = dir(app).join("encoder.json");
    let enc = tauri::async_runtime::spawn_blocking({
        let ffmpeg = ffmpeg.clone();
        move || probe_encoder(&ffmpeg, &cache)
    })
    .await
    .map_err(|e| e.to_string())?;
    STATE.lock().tools = Some(Tools {
        ffmpeg,
        ffprobe,
        encoder: enc,
    });
    set(app, |s| {
        s.ready = true;
        s.downloading = false;
        s.progress = None;
        s.error = None;
        s.encoder = Some(enc.name().into());
    });
    log::info!("recording tools ready, encoder {}", enc.name());
    super::on_tools_ready(app);
    Ok(())
}

/// Cache key: ffmpeg size + mtime (a new ffmpeg re-probes).
fn fingerprint(ffmpeg: &Path) -> String {
    let m = std::fs::metadata(ffmpeg).ok();
    let size = m.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = m
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{size}-{mtime}")
}

fn probe_encoder(ffmpeg: &Path, cache: &Path) -> Encoder {
    let fp = fingerprint(ffmpeg);
    if let Ok(v) = std::fs::read(cache).map(|b| serde_json::from_slice::<serde_json::Value>(&b)) {
        if let Ok(v) = v {
            if v["ffmpeg"] == fp.as_str() {
                if let Some(e) = v["encoder"].as_str().and_then(Encoder::from_name) {
                    return e;
                }
            }
        }
    }
    let t0 = Instant::now();
    let enc = encoder::pick(|e| {
        let ok = proc::run(
            ffmpeg,
            &args::probe_encoder_args(e),
            Priority::Low,
            Duration::from_secs(8),
        )
        .is_ok();
        log::info!(
            "encoder probe {}: {}",
            e.name(),
            if ok { "ok" } else { "unavailable" }
        );
        ok
    });
    log::info!(
        "encoder probe picked {} in {} ms",
        enc.name(),
        t0.elapsed().as_millis()
    );
    let _ = std::fs::write(
        cache,
        serde_json::json!({ "ffmpeg": fp, "encoder": enc.name() }).to_string(),
    );
    enc
}

/// A GPU encoder failed at runtime: use the CPU encoder from now on (and
/// remember it until ffmpeg changes).
pub fn demote_encoder(app: &AppHandle, failed: Encoder) {
    let next = failed
        .runtime_chain()
        .get(1)
        .copied()
        .unwrap_or(Encoder::X264);
    let mut changed = false;
    if let Some(t) = STATE.lock().tools.as_mut() {
        if t.encoder == failed {
            t.encoder = next;
            changed = true;
            let cache = dir(app).join("encoder.json");
            let _ = std::fs::write(
                cache,
                serde_json::json!({ "ffmpeg": fingerprint(&t.ffmpeg), "encoder": next.name() })
                    .to_string(),
            );
        }
    }
    if changed {
        log::warn!(
            "encoder {} failed at runtime; using {}",
            failed.name(),
            next.name()
        );
        set(app, |s| s.encoder = Some(next.name().into()));
    }
}

/// Retry from the UI ("Reintentar").
pub fn install(app: &AppHandle) {
    if get().is_none() {
        ensure(app);
    }
}

// --------------------------------------------------------------- download ----

async fn download(app: &AppHandle) -> Result<(), String> {
    let mut last_err = String::new();
    for (url, sha) in [
        (PINNED_URL, Some(PINNED_SHA256.to_string())),
        (FALLBACK_URL, None),
    ] {
        let sha = match sha {
            Some(s) => s,
            None => match fetch_sha(&format!("{url}.sha256")).await {
                Ok(s) => s,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            },
        };
        match download_one(app, url, &sha).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                log::warn!("ffmpeg download from {url} failed: {e}");
                last_err = e;
            }
        }
    }
    Err(format!("No se pudo descargar el grabador de video. Revisá tu conexión y tocá Reintentar. ({last_err})"))
}

async fn fetch_sha(url: &str) -> Result<String, String> {
    let body = crate::net::client()
        .get(url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let h = body
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(h)
    } else {
        Err("checksum inválido".into())
    }
}

async fn download_one(app: &AppHandle, url: &str, sha: &str) -> Result<(), String> {
    use futures_util::StreamExt;
    let part = dir(app).join("ffmpeg-download.zip.part");
    let resp = crate::net::client()
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut got = 0u64;
    let mut last_pct = -1i64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        got += chunk.len() as u64;
        if total > 0 {
            let pct = (got * 100 / total) as i64;
            if pct != last_pct {
                last_pct = pct;
                set(app, |s| s.progress = Some(pct as f64 / 100.0));
            }
        }
    }
    drop(file);
    let digest = format!("{:x}", hasher.finalize());
    if !digest.eq_ignore_ascii_case(sha) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("checksum no coincide ({digest})"));
    }
    let target = dir(app);
    let part2 = part.clone();
    tauri::async_runtime::spawn_blocking(move || extract(&part2, &target))
        .await
        .map_err(|e| e.to_string())??;
    let _ = std::fs::remove_file(&part);
    Ok(())
}

/// Pull `bin/ffmpeg.exe` and `bin/ffprobe.exe` out of the zip (write to a
/// temp name, then rename, so a half-extracted exe is never picked up).
fn extract(zip_path: &Path, target: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut found = 0;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        let Some(file) = ["ffmpeg.exe", "ffprobe.exe"]
            .into_iter()
            .find(|f| name.ends_with(&format!("bin/{f}")))
        else {
            continue;
        };
        let tmp = target.join(format!("{file}.tmp"));
        let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        drop(out);
        std::fs::rename(&tmp, target.join(file)).map_err(|e| e.to_string())?;
        found += 1;
    }
    if found < 2 {
        return Err("el archivo no tiene ffmpeg.exe y ffprobe.exe".into());
    }
    Ok(())
}
