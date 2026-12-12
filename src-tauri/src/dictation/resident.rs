//! Resident local engine: `whisper-server` keeps the model loaded between
//! dictations, so a transcription no longer reloads it from disk.
//!
//! The least that makes it useful: started when a local dictation begins
//! (the model loads while you speak), stopped after a few idle minutes
//! (fewer in the lighter power levels), on model removal or change, and by
//! Windows with the app (a job object), so it never outlives it. Any
//! failure falls back to the one-shot `whisper-cli` run.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tauri::AppHandle;

use crate::error::{AppError, AppResult};
use crate::power::Level;

/// Idle time before the loaded model is let go.
pub fn idle_after(level: Level) -> Duration {
    match level {
        Level::Normal => Duration::from_secs(300),
        Level::Light => Duration::from_secs(120),
        Level::Saver => Duration::from_secs(60),
    }
}

/// Server command line: loopback only, greedy decoding.
pub fn server_args(model: &str, port: u16, threads: usize) -> Vec<String> {
    [
        "-m", model, "-t", &threads.clamp(1, 16).to_string(), "--host", "127.0.0.1", "--port", &port.to_string(), "-bs", "1",
        "-bo", "1", "-nt", "-sns",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Form fields of one request (the audio goes as `file`).
pub fn request_fields(language: &str, prompt: Option<&str>, audio_ctx: Option<u32>) -> Vec<(&'static str, String)> {
    let lang = if matches!(language, "es" | "en" | "pt") { language } else { "auto" };
    let mut f = vec![
        ("response_format", "text".to_string()),
        ("language", lang.to_string()),
        ("temperature", "0".to_string()),
        ("no_timestamps", "true".to_string()),
    ];
    if let Some(p) = prompt.map(str::trim).filter(|p| !p.is_empty()) {
        f.push(("prompt", p.to_string()));
    }
    if let Some(ac) = audio_ctx {
        f.push(("audio_ctx", ac.to_string()));
    }
    f
}

/// `/health` answer: 200 is ready; 503 is still loading the model; any
/// other answer is a server without that route, up once it answers.
pub fn ready(status: u16) -> bool {
    status != 503
}

// ------------------------------------------------------------ process ----

struct Running {
    child: tokio::process::Child,
    port: u16,
    model: PathBuf,
    ready: bool,
}

static SERVER: tokio::sync::Mutex<Option<Running>> = tokio::sync::Mutex::const_new(None);
/// Bumped on every use: an idle timer only stops the server it was set for.
static USES: AtomicU64 = AtomicU64::new(0);
/// Loading a large model from a slow disk; past this, the CLI takes over.
const LOAD_WAIT: Duration = Duration::from_secs(60);

fn client() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    // Loopback: never through a system proxy.
    C.get_or_init(|| reqwest::Client::builder().no_proxy().build().unwrap_or_default())
}

fn free_port() -> Option<u16> {
    std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map(|a| a.port()).ok()
}

/// Start loading the model now, if the local engine is ready to use it.
pub fn warm(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = ensure(&app).await;
    });
}

/// The port of a server that has the selected model loaded, starting it if
/// needed. None when it cannot be had: the caller uses the CLI instead.
async fn ensure(app: &AppHandle) -> Option<u16> {
    let model = super::local::usable_model(app)?;
    let exe = super::local::server_path(app);
    if !exe.exists() {
        return None;
    }
    let mut g = SERVER.lock().await;
    if let Some(r) = g.as_mut() {
        let alive = matches!(r.child.try_wait(), Ok(None));
        if !alive || r.model != model {
            if !alive {
                log::warn!("whisper-server: stopped on its own; starting it again");
            }
            let _ = r.child.start_kill();
            *g = None;
        } else if r.ready {
            let port = r.port;
            drop(g);
            used();
            return Some(port);
        }
    }
    if g.is_none() {
        let port = free_port()?;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
        let mut cmd = tokio::process::Command::new(&exe);
        cmd.args(server_args(&model.to_string_lossy(), port, threads))
            .current_dir(exe.parent()?)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("whisper-server: could not start: {e}");
                return None;
            }
        };
        #[cfg(windows)]
        job::adopt(&child);
        log::info!("whisper-server: loading {}", model.file_name().and_then(|n| n.to_str()).unwrap_or("?"));
        *g = Some(Running { child, port, model, ready: false });
    }
    // Wait for the model while holding the lock: a second caller waits for
    // the same load instead of starting another.
    let port = g.as_ref()?.port;
    let t0 = Instant::now();
    loop {
        let r = g.as_mut()?;
        if !matches!(r.child.try_wait(), Ok(None)) {
            log::warn!("whisper-server: exited while loading");
            *g = None;
            return None;
        }
        let health = client().get(format!("http://127.0.0.1:{port}/health")).timeout(Duration::from_secs(2)).send().await;
        if let Ok(resp) = health {
            if ready(resp.status().as_u16()) {
                r.ready = true;
                log::info!("whisper-server: model loaded in {} ms", t0.elapsed().as_millis());
                drop(g);
                used();
                return Some(port);
            }
        }
        if t0.elapsed() > LOAD_WAIT {
            log::warn!("whisper-server: still loading after {} s; using the CLI", LOAD_WAIT.as_secs());
            let _ = r.child.start_kill();
            *g = None;
            return None;
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

/// Transcriptions running on the server right now.
static BUSY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Counts one running transcription for as long as it lives.
struct Busy;
impl Busy {
    fn start() -> Self {
        BUSY.fetch_add(1, Ordering::SeqCst);
        Busy
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether an idle timer may let the model go: no use since it started and
/// no transcription running (a long one outlasts the idle time).
fn may_let_go(uses_then: u64, uses_now: u64, busy: usize) -> bool {
    uses_then == uses_now && busy == 0
}

/// A use: the model stays for the idle time of the current level after it.
fn used() {
    let n = USES.fetch_add(1, Ordering::SeqCst) + 1;
    let wait = idle_after(crate::power::level());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(wait).await;
        if may_let_go(n, USES.load(Ordering::SeqCst), BUSY.load(Ordering::SeqCst)) {
            log::info!("whisper-server: idle for {} s; model let go", wait.as_secs());
            stop().await;
        }
    });
}

/// Let the model go now.
pub async fn stop() {
    if let Some(mut r) = SERVER.lock().await.take() {
        let _ = r.child.start_kill();
    }
}

/// `stop` from sync code (model removed).
pub fn stop_soon() {
    tauri::async_runtime::spawn(stop());
}

/// Transcribe a WAV with the loaded model. None when the server is not
/// available or failed: the caller runs the CLI instead.
pub async fn transcribe(
    app: &AppHandle,
    wav: Vec<u8>,
    language: &str,
    prompt: Option<&str>,
    audio_ctx: Option<u32>,
    secs: f32,
) -> Option<AppResult<String>> {
    let port = ensure(app).await?;
    let _busy = Busy::start();
    let file = reqwest::multipart::Part::bytes(wav).file_name("audio.wav").mime_str("audio/wav").ok()?;
    let mut form = reqwest::multipart::Form::new().part("file", file);
    for (k, v) in request_fields(language, prompt, audio_ctx) {
        form = form.text(k, v);
    }
    let sent = client()
        .post(format!("http://127.0.0.1:{port}/inference"))
        .multipart(form)
        .timeout(Duration::from_secs_f32(60.0 + secs * 3.0))
        .send()
        .await;
    used();
    match sent {
        Ok(resp) if resp.status().is_success() => {
            Some(resp.text().await.map_err(|e| AppError::new("local_failed", "El motor local falló. Reintentá.").with_detail(e.to_string())))
        }
        Ok(resp) => {
            log::warn!("whisper-server: answered {}; using the CLI", resp.status());
            stop().await;
            None
        }
        Err(e) => {
            log::warn!("whisper-server: {e}; using the CLI");
            stop().await;
            None
        }
    }
}

/// The server dies with the app, even when the app is killed: it runs in a
/// job object that closes with the app's last handle.
#[cfg(windows)]
mod job {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    fn job() -> Option<HANDLE> {
        static JOB: OnceLock<Option<isize>> = OnceLock::new();
        let raw = (*JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .ok()?;
            Some(job.0 as isize)
        }))?;
        Some(HANDLE(raw as *mut std::ffi::c_void))
    }

    pub fn adopt(child: &tokio::process::Child) {
        let (Some(job), Some(h)) = (job(), child.raw_handle()) else { return };
        if let Err(e) = unsafe { AssignProcessToJobObject(job, HANDLE(h)) } {
            log::warn!("whisper-server: not tied to the app: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_is_let_go_sooner_the_lighter_the_level() {
        assert_eq!(idle_after(Level::Normal), Duration::from_secs(300));
        assert_eq!(idle_after(Level::Light), Duration::from_secs(120));
        assert_eq!(idle_after(Level::Saver), Duration::from_secs(60));
    }

    #[test]
    fn a_running_transcription_keeps_the_model_loaded() {
        assert!(may_let_go(3, 3, 0));
        assert!(!may_let_go(3, 3, 1), "busy: a long transcription outlasted the idle time");
        assert!(!may_let_go(3, 4, 0), "used again since");
    }

    #[test]
    fn the_server_listens_on_loopback_and_decodes_greedily() {
        let a = server_args("C:/m/ggml.bin", 51234, 6).join(" ");
        assert!(a.starts_with("-m C:/m/ggml.bin -t 6"), "{a}");
        for part in ["--host 127.0.0.1", "--port 51234", "-bs 1", "-bo 1", "-nt", "-sns"] {
            assert!(a.contains(part), "missing {part}: {a}");
        }
        assert_eq!(server_args("m", 1, 64).iter().position(|x| x == "-t").map(|i| server_args("m", 1, 64)[i + 1].clone()), Some("16".into()));
    }

    #[test]
    fn each_request_says_its_language_context_and_window() {
        let f = request_fields("es", Some("Transcripción en español. Lightsper"), Some(384));
        let get = |k: &str| f.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
        assert_eq!(get("response_format").as_deref(), Some("text"));
        assert_eq!(get("language").as_deref(), Some("es"));
        assert_eq!(get("prompt").as_deref(), Some("Transcripción en español. Lightsper"));
        assert_eq!(get("audio_ctx").as_deref(), Some("384"));
        assert_eq!(get("temperature").as_deref(), Some("0"));
        assert_eq!(get("no_timestamps").as_deref(), Some("true"));
        let bare = request_fields("auto", None, None);
        assert!(bare.iter().all(|(n, _)| *n != "prompt" && *n != "audio_ctx"));
        assert!(bare.iter().any(|(n, v)| *n == "language" && v == "auto"));
    }

    #[test]
    fn health_says_when_the_model_is_loaded() {
        assert!(ready(200));
        assert!(!ready(503));
        assert!(ready(404));
    }
}
