//! Updates (S12): check at startup and every 5 minutes, the user decides when
//! to install. Visible phases: checking → upToDate | available → downloading
//! (progress, app stays usable) → verifying (signature) → installing → restart.

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

use crate::error::{ok, AppError, AppResult};

pub const EVENT_STATE: &str = "update:state";

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// "idle" | "unconfigured" | "checking" | "upToDate" | "available" |
    /// "downloading" | "verifying" | "installing" | "error"
    pub phase: &'static str,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub date: Option<String>,
    /// 0..1 while downloading.
    pub progress: Option<f64>,
    pub error: Option<String>,
    pub checked_at: Option<i64>,
}

static STATE: Mutex<Option<UpdateState>> = Mutex::new(None);
static BUSY: Mutex<bool> = Mutex::new(false);
/// The last version the background check told the user about.
static ANNOUNCED: Mutex<Option<String>> = Mutex::new(None);

/// Tell the user about a version only the first time it is found.
fn should_announce(announced: Option<&str>, found: &str) -> bool {
    announced != Some(found)
}

/// A failed check (often just no network) must not hide a known update.
/// A background failure never changes what the user sees: it only gets logged.
fn failed_phase(prev: &str, background: bool) -> &'static str {
    if background {
        // Phases are `&'static str`; map the previous one back.
        return match prev {
            "unconfigured" => "unconfigured",
            "checking" => "checking",
            "upToDate" => "upToDate",
            "available" => "available",
            "downloading" => "downloading",
            "verifying" => "verifying",
            "installing" => "installing",
            "error" => "error",
            _ => "idle",
        };
    }
    if prev == "available" {
        "available"
    } else {
        "error"
    }
}

/// Update checks give up after this long instead of hanging "Buscando…".
const CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
/// Hard cap on a whole check (connect + manifest) in case the plugin timeout misses a phase.
const CHECK_HARD_CAP: std::time::Duration = std::time::Duration::from_secs(30);
/// A download that receives no bytes for this long is abandoned.
const STALL_LIMIT_MS: u64 = 30_000;

/// True when no download data arrived for `limit_ms`.
fn is_stalled(idle_ms: u64, limit_ms: u64) -> bool {
    idle_ms >= limit_ms
}

/// Limits progress events to one per 1 % or per 100 ms, whichever comes first.
struct ProgressThrottle {
    last_p: f64,
    last_ms: Option<u64>,
}

impl ProgressThrottle {
    fn new() -> Self {
        Self { last_p: 0.0, last_ms: None }
    }

    /// Whether to emit `p` (0..1, `None` when the total is unknown) at `now_ms`.
    fn should_emit(&mut self, p: Option<f64>, now_ms: u64) -> bool {
        let emit = match self.last_ms {
            None => true,
            Some(last) => {
                let by_time = now_ms.saturating_sub(last) >= 100;
                let by_step = p.map(|p| p - self.last_p >= 0.01 || (p >= 1.0 && self.last_p < 1.0)).unwrap_or(false);
                by_time || by_step
            }
        };
        if emit {
            self.last_ms = Some(now_ms);
            if let Some(p) = p {
                self.last_p = p;
            }
        }
        emit
    }
}

fn build_updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    let h = app.clone();
    app.updater_builder()
        .timeout(CHECK_TIMEOUT)
        // On Windows the plugin launches the installer and ends the process
        // with `std::process::exit`, so `RunEvent::Exit` never runs. Do its
        // work here: stop the replay buffer and wipe its ring (no screen
        // footage left on disk), keep the last log lines, then the plugin's
        // own cleanup (this hook replaces it), which removes the tray icon
        // instead of leaving a dead one next to the clock.
        .on_before_exit(move || {
            crate::recording::on_exit(&h);
            // The plugin ends the process without RunEvent::Exit: close the
            // session here so the next start does not report a crash.
            crate::session::clean_exit(&h);
            log::info!("update: handing over to the installer");
            log::logger().flush();
            h.cleanup_before_exit();
        })
        .build()
        .map_err(|e| e.to_string())
}

/// One update check that cannot hang: plugin timeout plus a hard cap.
async fn fetch_update(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let updater = build_updater(app)?;
    match tokio::time::timeout(CHECK_HARD_CAP, updater.check()).await {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(_) => Err("update check timed out".to_string()),
    }
}

fn set(app: &AppHandle, f: impl FnOnce(&mut UpdateState)) {
    let snapshot = {
        let mut g = STATE.lock();
        let s = g.get_or_insert_with(|| UpdateState {
            phase: "idle",
            current_version: app.package_info().version.to_string(),
            ..Default::default()
        });
        f(s);
        s.clone()
    };
    let _ = app.emit(EVENT_STATE, &snapshot);
}

pub fn state(app: &AppHandle) -> UpdateState {
    let mut s = STATE.lock().clone().unwrap_or_default();
    s.current_version = app.package_info().version.to_string();
    if s.phase.is_empty() {
        s.phase = "idle";
    }
    s
}

/// The release endpoint is still the placeholder → updates not configured.
fn configured(app: &AppHandle) -> bool {
    let cfg = app.config();
    let raw = cfg.plugins.0.get("updater").cloned().unwrap_or(Value::Null);
    let pubkey_ok = raw.get("pubkey").and_then(|v| v.as_str()).map(|k| !k.starts_with("REPLACE")).unwrap_or(false);
    let endpoint_ok = raw
        .get("endpoints")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().any(|e| e.as_str().map(|s| !s.contains("example.invalid")).unwrap_or(false)))
        .unwrap_or(false);
    pubkey_ok && endpoint_ok
}

static CHECKING: Mutex<bool> = Mutex::new(false);

/// User-initiated check: shows "checking" and reports failures.
pub async fn check(app: &AppHandle) -> UpdateState {
    check_inner(app, false).await
}

/// `background` checks keep the visible phase until a result arrives, and a
/// failure only gets logged.
async fn check_inner(app: &AppHandle, background: bool) -> UpdateState {
    if !configured(app) {
        set(app, |s| s.phase = "unconfigured");
        return state(app);
    }
    if *BUSY.lock() {
        return state(app);
    }
    {
        let mut c = CHECKING.lock();
        if *c {
            return state(app);
        }
        *c = true;
    }
    let prev = state(app).phase;
    if !background {
        set(app, |s| {
            s.phase = "checking";
            s.error = None;
        });
    }
    let result = fetch_update(app).await;
    *CHECKING.lock() = false;
    // An install may have started while we were looking: do not overwrite it.
    if *BUSY.lock() {
        return state(app);
    }
    match result {
        Ok(Some(update)) => set(app, |s| {
            s.phase = "available";
            s.error = None;
            s.version = Some(update.version.clone());
            s.notes = update.body.clone();
            s.date = update.date.map(|d| d.to_string());
            s.checked_at = Some(crate::db::now_ms());
        }),
        Ok(None) => set(app, |s| {
            s.phase = "upToDate";
            s.checked_at = Some(crate::db::now_ms());
        }),
        Err(e) => {
            log::warn!("update check failed ({}): {e}", if background { "background" } else { "manual" });
            if !background {
                set(app, |s| {
                    s.phase = failed_phase(prev, false);
                    if s.phase == "error" {
                        s.error = Some("No se pudo buscar actualizaciones. Revisá tu conexión.".into());
                    }
                })
            }
        }
    }
    state(app)
}

fn marker_path(app: &AppHandle) -> std::path::PathBuf {
    crate::paths::data_dir(app).join("updated-to")
}

/// Whether to announce a finished update: the marker names this version.
pub(crate) fn just_updated(marker: Option<&str>, current: &str) -> bool {
    marker.map(str::trim) == Some(current)
}

/// Whether the silent installer just reopened the app on the new version.
/// Reads and removes the marker; whatsnew.rs decides what to show.
pub fn take_update_marker(app: &AppHandle) -> bool {
    let path = marker_path(app);
    let Ok(marker) = std::fs::read_to_string(&path) else { return false };
    let _ = std::fs::remove_file(&path);
    just_updated(Some(&marker), &app.package_info().version.to_string())
}

/// Wait until nothing is recording or dictating, then claim the install slot.
async fn wait_until_idle(app: &AppHandle) {
    let mut told = false;
    loop {
        if crate::busy::begin_install(app).is_ok() {
            return;
        }
        if !told {
            told = true;
            crate::toast::show(
                app,
                "La actualización ya se descargó. Se instala cuando termines lo que estás haciendo.",
                crate::toast::Kind::Info,
            );
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

/// Download with progress; fails when no bytes arrive for `STALL_LIMIT_MS`.
async fn download_with_watchdog(app: &AppHandle, update: &tauri_plugin_updater::Update) -> Result<Vec<u8>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    let started = std::time::Instant::now();
    let last_data = Arc::new(AtomicU64::new(0));
    let (last2, app2, app3) = (last_data.clone(), app.clone(), app.clone());
    let mut received: u64 = 0;
    let mut throttle = ProgressThrottle::new();
    // The plugin verifies the minisign signature before returning bytes.
    let download = update.download(
        move |chunk, total| {
            let now = started.elapsed().as_millis() as u64;
            last2.store(now, Ordering::Relaxed);
            received += chunk as u64;
            let p = total.map(|t| (received as f64 / t.max(1) as f64).min(1.0));
            if throttle.should_emit(p, now) {
                set(&app2, |s| s.progress = p);
            }
        },
        move || set(&app3, |s| s.phase = "verifying"),
    );
    tokio::pin!(download);
    loop {
        tokio::select! {
            r = &mut download => return r.map_err(|e| e.to_string()),
            _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {
                let idle = (started.elapsed().as_millis() as u64).saturating_sub(last_data.load(Ordering::Relaxed));
                if is_stalled(idle, STALL_LIMIT_MS) {
                    return Err("download stalled: no data for 30 s".to_string());
                }
            }
        }
    }
}

/// Download (with progress), verify the signature, install and restart.
/// Settings and history live in the app-data folder, which updates never touch.
pub async fn install(app: &AppHandle) -> AppResult<()> {
    if !configured(app) {
        return Err(AppError::new("unconfigured", "Las actualizaciones todavía no están configuradas."));
    }
    crate::busy::ensure_idle(app, crate::busy::Action::Update)?;
    {
        let mut b = BUSY.lock();
        if *b {
            return Ok(());
        }
        *b = true;
    }
    let result: Result<(), String> = async {
        let mut update = fetch_update(app).await?.ok_or_else(|| "No hay una versión nueva.".to_string())?;
        set(app, |s| {
            s.phase = "downloading";
            s.progress = Some(0.0);
            s.error = None;
        });
        // The 20 s check timeout would cut a big download; the watchdog guards it instead.
        update.timeout = None;
        let bytes = download_with_watchdog(app, &update).await?;
        // Something may have started during the download: keep the bytes and
        // wait instead of killing it with the installer.
        wait_until_idle(app).await;
        set(app, |s| s.phase = "installing");
        crate::settings::flush(app);
        // The installer runs silently (installMode "quiet") and reopens the
        // app, so our own toasts frame the restart instead of a Windows window.
        let _ = std::fs::write(marker_path(app), &update.version);
        crate::toast::show(
            app,
            &format!("Actualizando a la versión {}. Lightsper se vuelve a abrir solo en unos segundos.", update.version),
            crate::toast::Kind::Info,
        );
        tokio::time::sleep(std::time::Duration::from_millis(1800)).await;
        update.install(bytes).map_err(|e| e.to_string())?;
        Ok(())
    }
    .await;
    *BUSY.lock() = false;
    match result {
        Ok(()) => {
            app.restart();
        }
        Err(e) => {
            crate::busy::end_install();
            log::error!("update install failed: {e}");
            // Back to "available" so the Install button stays, with the error next to it.
            set(app, |s| {
                s.phase = "available";
                s.progress = None;
                s.error = Some("La actualización falló. Tu configuración y tu historial siguen intactos. Probá de nuevo.".into());
            });
            Err(AppError::new("update_failed", "La actualización falló").with_detail(e))
        }
    }
}

/// Background schedule: one check right after the app opens, then every 5 min.
const FIRST_CHECK: std::time::Duration = std::time::Duration::from_secs(5);
const EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

pub fn schedule(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if crate::settings::get(&app).updates.auto_check {
                let s = check_inner(&app, true).await;
                if s.phase == "unconfigured" {
                    break;
                }
                if let (true, Some(v)) = (s.phase == "available", s.version.as_deref()) {
                    let mut announced = ANNOUNCED.lock();
                    if should_announce(announced.as_deref(), v) {
                        *announced = Some(v.to_string());
                        crate::toast::show(&app, &format!("Lightsper {v} está lista para instalar"), crate::toast::Kind::Info);
                    }
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

pub async fn rpc(app: &AppHandle, method: &str, _a: Value) -> AppResult<Value> {
    match method {
        "state" => ok(state(app)),
        "check" => ok(check(app).await),
        "install" => {
            install(app).await?;
            ok(true)
        }
        _ => Err(AppError::unknown_method("updates", method)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_each_new_version_once() {
        assert!(should_announce(None, "1.2.0"));
        assert!(!should_announce(Some("1.2.0"), "1.2.0"));
        assert!(should_announce(Some("1.2.0"), "1.3.0"));
    }

    #[test]
    fn a_failed_manual_check_keeps_a_known_update() {
        assert_eq!(failed_phase("available", false), "available");
        assert_eq!(failed_phase("upToDate", false), "error");
        assert_eq!(failed_phase("idle", false), "error");
    }

    #[test]
    fn a_failed_background_check_keeps_the_previous_phase() {
        for p in ["idle", "upToDate", "available", "error", "unconfigured"] {
            assert_eq!(failed_phase(p, true), p);
        }
    }

    #[test]
    fn progress_is_throttled_by_step_or_time() {
        let mut t = ProgressThrottle::new();
        assert!(t.should_emit(Some(0.0), 0), "first event goes out");
        assert!(!t.should_emit(Some(0.004), 10), "tiny step, too soon");
        assert!(t.should_emit(Some(0.02), 20), "1 % step");
        assert!(!t.should_emit(Some(0.021), 30));
        assert!(t.should_emit(Some(0.021), 125), "100 ms passed");
        assert!(t.should_emit(Some(1.0), 130), "completion always reported");
        assert!(!t.should_emit(None, 140), "unknown total, too soon");
        assert!(t.should_emit(None, 230), "unknown total, 100 ms");
    }

    #[test]
    fn a_download_stalls_after_the_limit() {
        assert!(!is_stalled(29_999, STALL_LIMIT_MS));
        assert!(is_stalled(30_000, STALL_LIMIT_MS));
    }
}

#[cfg(test)]
mod announce_tests {
    use super::just_updated;

    #[test]
    fn announces_only_the_version_we_updated_to() {
        assert!(just_updated(Some("0.1.3"), "0.1.3"));
        assert!(just_updated(Some("0.1.3
"), "0.1.3"));
        assert!(!just_updated(Some("0.1.3"), "0.1.2"));
        assert!(!just_updated(None, "0.1.3"));
    }
}
