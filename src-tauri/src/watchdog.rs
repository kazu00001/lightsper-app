//! UI watchdog (S12 "Vigilancia"): every window answers a ping; a visible
//! window that stops answering for 15 s is reloaded automatically.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

static LAST_PONG: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static RELOADED_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

const INTERVAL: Duration = Duration::from_secs(5);
const HUNG_AFTER: Duration = Duration::from_secs(15);

pub fn pong(label: &str) {
    LAST_PONG.lock().get_or_insert_with(HashMap::new).insert(label.to_string(), Instant::now());
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(INTERVAL).await;
            for (label, w) in app.webview_windows() {
                if !w.is_visible().unwrap_or(false) || !crate::winmgr::is_ready(&label) {
                    // Hidden pages may be throttled; only judge visible ones.
                    pong(&label);
                    continue;
                }
                let last = LAST_PONG.lock().get_or_insert_with(HashMap::new).get(&label).copied();
                let hung = last.map(|t| t.elapsed() > HUNG_AFTER).unwrap_or(false);
                let recently = RELOADED_AT
                    .lock()
                    .get_or_insert_with(HashMap::new)
                    .get(&label)
                    .map(|t| t.elapsed() < Duration::from_secs(30))
                    .unwrap_or(false);
                // Only visible, ready pages are judged, so only they are woken.
                let _ = app.emit_to(label.as_str(), "watchdog:ping", ());
                if hung && !recently {
                    log::error!("watchdog: window '{label}' stopped responding — reloading");
                    RELOADED_AT.lock().get_or_insert_with(HashMap::new).insert(label.clone(), Instant::now());
                    pong(&label);
                    let _ = w.reload();
                }
            }
        }
    });
}
