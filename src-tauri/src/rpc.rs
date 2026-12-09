//! The IPC seam between every page and every module.
//!
//! - `rpc(module, method, args)` — JSON in, JSON out.
//! - `rpc_bin` — raw bytes body (e.g. edited screenshot pixels) with
//!   `x-module`, `x-method` and URI-encoded JSON `x-args` headers.
//! - `ct://` protocol — `http://ct.localhost/<module>/<path>` binary responses
//!   (frozen screen frames, thumbnails) without base64 overhead.

use serde::Deserialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::path::PathBuf;
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, UriSchemeContext, UriSchemeResponder, WebviewWindow};

use crate::error::{args, ok, AppError, AppResult};
use crate::{
    capture, clipboard, dictation, hotkeys, media_history, platform, recording, secrets, settings, status, toast, tray,
    updater, watchdog, winmgr,
};

/// Binary response for the `ct` protocol.
pub struct ProtoResponse {
    pub body: Vec<u8>,
    pub mime: Cow<'static, str>,
    /// `Cache-Control` value; responses are `no-store` unless a module opts in.
    pub cache_control: &'static str,
}

impl ProtoResponse {
    pub fn new(body: Vec<u8>, mime: &'static str) -> Self {
        Self { body, mime: Cow::Borrowed(mime), cache_control: "no-store" }
    }

    /// For content addressed by a versioned URL: the browser may keep it.
    pub fn immutable(mut self) -> Self {
        self.cache_control = "public, max-age=31536000, immutable";
        self
    }
}

#[tauri::command]
pub async fn rpc(app: AppHandle, window: WebviewWindow, module: String, method: String, args: Value) -> Result<Value, AppError> {
    let res = dispatch(&app, &window, &module, &method, args).await;
    if let Err(e) = &res {
        if e.code == "internal" || e.code == "unknown_method" {
            log::error!("rpc {module}.{method} from '{}': {e}", window.label());
        }
    }
    res
}

async fn dispatch(app: &AppHandle, window: &WebviewWindow, module: &str, method: &str, a: Value) -> AppResult<Value> {
    match module {
        "app" => app_rpc(app, window, method, a).await,
        "settings" => settings::rpc(app, method, a).await,
        "secrets" => secrets::rpc(app, method, a).await,
        "hotkeys" => hotkeys::rpc(app, method, a).await,
        "media" => media_history::rpc(app, method, a).await,
        "updates" => updater::rpc(app, method, a).await,
        "capture" => capture::rpc(app, window, method, a).await,
        "dictation" => dictation::rpc(app, window, method, a).await,
        "recording" => recording::rpc(app, window, method, a).await,
        "clipboard" => clipboard::rpc(app, window, method, a).await,
        _ => Err(AppError::unknown_method(module, method)),
    }
}

#[tauri::command]
pub async fn rpc_bin(app: AppHandle, window: WebviewWindow, request: Request<'_>) -> Result<Value, AppError> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let module = header("x-module").ok_or_else(|| AppError::bad_args("missing x-module"))?;
    let method = header("x-method").ok_or_else(|| AppError::bad_args("missing x-method"))?;
    let raw_args = header("x-args").unwrap_or_default();
    let decoded = percent_decode(&raw_args);
    let a: Value = if decoded.is_empty() { Value::Null } else { serde_json::from_str(&decoded)? };
    let body = match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        InvokeBody::Json(v) => serde_json::to_vec(v).unwrap_or_default(),
    };
    match module.as_str() {
        "capture" => capture::rpc_bin(&app, &window, &method, a, body).await,
        _ => Err(AppError::unknown_method(&module, &method)),
    }
}

fn percent_decode(s: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// `http://ct.localhost/<module>/<path...>` → module protocol handler.
pub fn protocol_handler(ctx: UriSchemeContext<'_, tauri::Wry>, request: tauri::http::Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let path = request.uri().path().trim_start_matches('/').to_string();
    let query = request.uri().query().unwrap_or("").to_string();
    std::thread::spawn(move || {
        let (module, rest) = path.split_once('/').unwrap_or((path.as_str(), ""));
        let rest = format!("{rest}{}{query}", if query.is_empty() { "" } else { "?" });
        let res = match module {
            "capture" => capture::protocol(&app, &rest),
            "clipboard" => clipboard::protocol(&app, &rest),
            _ => None,
        };
        let response = match res {
            Some(r) => tauri::http::Response::builder()
                .status(200)
                .header("Content-Type", r.mime.as_ref())
                .header("Cache-Control", r.cache_control)
                .header("Access-Control-Allow-Origin", "*")
                .body(r.body),
            None => tauri::http::Response::builder().status(404).body(Vec::new()),
        };
        responder.respond(response.unwrap_or_else(|_| tauri::http::Response::new(Vec::new())));
    });
}

// ------------------------------------------------------------ app module ----

#[derive(Deserialize)]
struct PathArg {
    path: PathBuf,
}

async fn app_rpc(app: &AppHandle, window: &WebviewWindow, method: &str, a: Value) -> AppResult<Value> {
    match method {
        "info" => ok(json!({
            "name": "Lightsper",
            "version": app.package_info().version.to_string(),
            "platform": std::env::consts::OS,
            "debug": cfg!(debug_assertions),
        })),
        "status" => ok(status::get(app)),
        "windowReady" => {
            winmgr::mark_ready(app, window.label());
            watchdog::pong(window.label());
            ok(true)
        }
        "pong" => {
            watchdog::pong(window.label());
            ok(true)
        }
        "openSettings" => {
            #[derive(Deserialize, Default)]
            struct A {
                section: Option<String>,
            }
            let a: A = args(a)?;
            tray::hide_menu(app);
            winmgr::open_settings(app, a.section);
            ok(true)
        }
        "openOnboarding" => {
            winmgr::open_onboarding(app);
            ok(true)
        }
        "finishOnboarding" => {
            settings::update(app, &json!({ "onboardingDone": true }))?;
            if let Some(w) = app.get_webview_window("onboarding") {
                let _ = w.close();
            }
            toast::success(app, "Listo para dictar");
            ok(true)
        }
        "hideWindow" => {
            let _ = window.hide();
            ok(true)
        }
        "quit" => {
            crate::busy::ensure_idle(app, crate::busy::Action::Quit)?;
            settings::flush(app);
            app.exit(0);
            ok(true)
        }
        "restart" => {
            crate::busy::ensure_idle(app, crate::busy::Action::Restart)?;
            settings::flush(app);
            app.restart();
        }
        "logs" => ok(crate::logbuf::lines()),
        "openPath" => {
            let a: PathArg = args(a)?;
            platform::open_path(&a.path).map_err(AppError::from)?;
            ok(true)
        }
        "revealPath" => {
            let a: PathArg = args(a)?;
            platform::reveal_path(&a.path).map_err(AppError::from)?;
            ok(true)
        }
        // Errors caught in a window (error boundary, window.onerror) land in the log.
        "clientLog" => {
            #[derive(Deserialize)]
            struct A {
                level: String,
                message: String,
            }
            let a: A = args(a)?;
            let msg: String = a.message.chars().take(2000).collect();
            let level = if a.level == "warn" { log::Level::Warn } else { log::Level::Error };
            log::log!(level, "window '{}': {msg}", window.label());
            ok(true)
        }
        "setAutostart" => {
            #[derive(Deserialize)]
            struct A {
                enabled: bool,
            }
            let a: A = args(a)?;
            crate::apply_autostart(app, a.enabled)?;
            settings::update(app, &json!({ "app": { "autostart": a.enabled } }))?;
            ok(true)
        }
        "trayResize" => {
            #[derive(Deserialize)]
            struct A {
                height: f64,
                #[serde(default)]
                dpr: Option<f64>,
            }
            let a: A = args(a)?;
            tray::set_menu_height(app, a.height, a.dpr);
            ok(true)
        }
        "trayHide" => {
            tray::hide_menu(app);
            ok(true)
        }
        "toast" => {
            #[derive(Deserialize)]
            struct A {
                text: String,
                #[serde(default)]
                kind: Option<String>,
            }
            let a: A = args(a)?;
            let kind = match a.kind.as_deref() {
                Some("error") => toast::Kind::Error,
                Some("info") => toast::Kind::Info,
                _ => toast::Kind::Success,
            };
            toast::show(app, &a.text, kind);
            ok(true)
        }
        "monitors" => ok(platform::monitors()),
        "audioInputs" => ok(tauri::async_runtime::spawn_blocking(platform::audio::list_inputs).await.unwrap_or_default()),
        "audioOutputs" => ok(tauri::async_runtime::spawn_blocking(platform::audio::list_outputs).await.unwrap_or_default()),
        "dataDirs" => ok(json!({
            "data": crate::paths::data_dir(app),
            "videos": crate::paths::videos_dir(app),
            "pictures": crate::paths::pictures_dir(app),
            "sessions": crate::paths::sessions_dir(app),
            "logs": crate::paths::logs_dir(app),
        })),
        "allowAssetDir" => {
            // Let the asset protocol serve files from a user-picked folder.
            let a: PathArg = args(a)?;
            let _ = app.asset_protocol_scope().allow_directory(&a.path, true);
            ok(true)
        }
        _ => Err(AppError::unknown_method("app", method)),
    }
}

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn decodes_uri_components() {
        assert_eq!(percent_decode("%7B%22a%22%3A1%7D"), "{\"a\":1}");
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(percent_decode("%E2%9C%93"), "✓");
        assert_eq!(percent_decode("bad%zz"), "bad%zz");
        assert_eq!(percent_decode("end%4"), "end%4");
    }
}
