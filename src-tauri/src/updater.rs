//! Updates (S12): check at startup and every 30 minutes, the user decides when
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
fn failed_phase(prev: &str) -> &'static str {
    if prev == "available" {
        "available"
    } else {
        "error"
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

pub async fn check(app: &AppHandle) -> UpdateState {
    if !configured(app) {
        set(app, |s| s.phase = "unconfigured");
        return state(app);
    }
    if *BUSY.lock() {
        return state(app);
    }
    let prev = state(app).phase;
    set(app, |s| {
        s.phase = "checking";
        s.error = None;
    });
    let result = match app.updater() {
        Ok(u) => u.check().await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    match result {
        Ok(Some(update)) => set(app, |s| {
            s.phase = "available";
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
            log::warn!("update check failed: {e}");
            set(app, |s| {
                s.phase = failed_phase(prev);
                if s.phase == "error" {
                    s.error = Some("No se pudo buscar actualizaciones. Revisá tu conexión.".into());
                }
            })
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

/// After the silent installer reopens the app, say the update is done.
pub fn announce_if_updated(app: &AppHandle) {
    let path = marker_path(app);
    let Ok(marker) = std::fs::read_to_string(&path) else { return };
    let _ = std::fs::remove_file(&path);
    let current = app.package_info().version.to_string();
    if just_updated(Some(&marker), &current) {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            crate::toast::success(&app, &format!("Lightsper se actualizó a la versión {current}."));
        });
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
        let update = app
            .updater()
            .map_err(|e| e.to_string())?
            .check()
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No hay una versión nueva.".to_string())?;
        set(app, |s| {
            s.phase = "downloading";
            s.progress = Some(0.0);
        });
        let mut received: u64 = 0;
        let app2 = app.clone();
        let app3 = app.clone();
        // The plugin verifies the minisign signature before returning bytes.
        let bytes = update
            .download(
                move |chunk, total| {
                    received += chunk as u64;
                    let p = total.map(|t| (received as f64 / t.max(1) as f64).min(1.0));
                    set(&app2, |s| s.progress = p);
                },
                move || set(&app3, |s| s.phase = "verifying"),
            )
            .await
            .map_err(|e| e.to_string())?;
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
            log::error!("update install failed: {e}");
            set(app, |s| {
                s.phase = "error";
                s.error = Some("La actualización falló. Tu configuración y tu historial siguen intactos.".into());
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
                let s = check(&app).await;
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
    fn a_failed_check_keeps_a_known_update() {
        assert_eq!(failed_phase("available"), "available");
        assert_eq!(failed_phase("upToDate"), "error");
        assert_eq!(failed_phase("idle"), "error");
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
