//! Clipboard history (S9): a listener that records what you copy in any app,
//! a prewarmed popup panel to search/paste/pin/drag items, and the shelf.
//!
//! Latency (S0): the hotkey path only reads the foreground window and moves
//! an already-rendered window — no DB, disk or IPC work. The page keeps its
//! list fresh in the background on `clipboard:changed`.

mod actions;
pub(crate) mod classify;
mod history;
mod panel;
mod reader;
mod shelf;
mod store;
#[cfg(windows)]
mod win;
#[cfg(not(windows))]
#[path = "fallback.rs"]
mod win;

use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, WebviewWindow};

use crate::error::{args, ok, AppError, AppResult};
use crate::rpc::ProtoResponse;

pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    history::init(app)
}

/// Stop (or go back to) recording what is copied: for a copy the app itself
/// asks another app to make and then undoes.
pub fn pause_history(on: bool) {
    history::pause(on);
}

/// Create the hidden panel window and start the clipboard listener.
pub fn prewarm(app: &AppHandle) {
    prewarm_panel(app);
    history::start(app);
}

/// Build the panel unless it exists or the level builds it on use.
pub fn prewarm_panel(app: &AppHandle) {
    use tauri::Manager as _;
    if app.get_webview_window(panel::LABEL).is_none() && crate::power::preloads(crate::power::level(), panel::LABEL) {
        panel::prewarm(app);
    }
}

/// Hotkey / tray: show the panel near the cursor, or hide it.
pub fn toggle_panel(app: &AppHandle) {
    panel::toggle(app);
}

/// Open the shelf window.
pub fn open_shelf(app: &AppHandle) {
    shelf::open(app);
}

#[derive(Deserialize)]
struct IdArg {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListArgs {
    #[serde(default = "all")]
    filter: String,
    #[serde(default)]
    query: String,
    #[serde(default)]
    offset: u32,
    #[serde(default = "sixty")]
    limit: u32,
}

fn all() -> String {
    "all".into()
}
fn sixty() -> u32 {
    60
}

#[derive(Deserialize)]
struct PinArgs {
    id: String,
    pinned: bool,
}

#[derive(Deserialize)]
struct UpdateArgs {
    id: String,
    text: String,
}

#[derive(Deserialize)]
struct PathsArg {
    paths: Vec<String>,
}

#[derive(Deserialize)]
struct TextArg {
    text: String,
}

const FILTERS: [&str; 6] = ["all", "text", "link", "image", "video", "file"];

pub async fn rpc(
    app: &AppHandle,
    window: &WebviewWindow,
    method: &str,
    a: Value,
) -> AppResult<Value> {
    match method {
        "togglePanel" => {
            panel::toggle(app);
            ok(panel::is_visible(app))
        }
        "hidePanel" => {
            panel::hide(app);
            ok(true)
        }
        // Module-internal: the page painted after `popup:opened`.
        "panelPainted" => {
            panel::painted();
            ok(true)
        }
        "list" => {
            let a: ListArgs = args(a)?;
            if !FILTERS.contains(&a.filter.as_str()) {
                return Err(AppError::bad_args(format!("filter {}", a.filter)));
            }
            let (items, total) = history::list(app, &a.filter, &a.query, a.offset, a.limit)?;
            ok(json!({ "items": items, "total": total }))
        }
        // Module-internal: one item with its full text (drag of long texts).
        "get" => {
            let a: IdArg = args(a)?;
            ok(history::get(app, &a.id)?)
        }
        "copy" => {
            let a: IdArg = args(a)?;
            actions::copy(app, &a.id).map(|_| json!(true))
        }
        "paste" => {
            let a: IdArg = args(a)?;
            actions::paste(app, &a.id).map(|_| json!(true))
        }
        "pin" => {
            let a: PinArgs = args(a)?;
            actions::pin(app, &a.id, a.pinned).map(|_| json!(true))
        }
        "remove" => {
            let a: IdArg = args(a)?;
            actions::remove(app, &a.id).map(|_| json!(true))
        }
        "update" => {
            let a: UpdateArgs = args(a)?;
            actions::update_text(app, &a.id, &a.text).map(|_| json!(true))
        }
        "clearAll" => ok(history::clear_all(app)?),
        "startDrag" => {
            let a: IdArg = args(a)?;
            actions::start_drag(app, window, &a.id).map(Value::Bool)
        }
        "editImage" => {
            let a: IdArg = args(a)?;
            actions::edit_image(app, &a.id).map(|_| json!(true))
        }
        "trimVideo" => {
            let a: IdArg = args(a)?;
            actions::trim_video(app, &a.id).map(|_| json!(true))
        }
        "reveal" => {
            let a: IdArg = args(a)?;
            actions::reveal(app, &a.id).map(|_| json!(true))
        }
        // Module-internal: open the file with its default app.
        "open" => {
            let a: IdArg = args(a)?;
            actions::open(app, &a.id).map(|_| json!(true))
        }
        "pruneCount" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct A {
                retention: String,
                max_items: u32,
            }
            let a: A = args(a)?;
            ok(history::prunable_count(app, &a.retention, a.max_items)?)
        }
        "stats" => {
            let (count, pinned, size) = history::stats(app)?;
            ok(json!({ "count": count, "pinned": pinned, "sizeBytes": size }))
        }
        "shelfOpen" => {
            shelf::open(app);
            ok(true)
        }
        "shelfList" => ok(shelf::list(app)?),
        "shelfAddPaths" => {
            let a: PathsArg = args(a)?;
            ok(shelf::add_paths(app, &a.paths)?)
        }
        "shelfAddText" => {
            let a: TextArg = args(a)?;
            ok(shelf::add_text(app, &a.text)?)
        }
        // Module-internal: add whatever is on the clipboard now.
        "shelfPaste" => ok(shelf::paste_from_clipboard(app)?),
        "shelfRemove" => {
            let a: IdArg = args(a)?;
            ok(shelf::remove(app, &a.id)?)
        }
        "shelfClear" => ok(shelf::clear(app)?),
        "shelfDrag" => {
            let a: IdArg = args(a)?;
            shelf::start_drag(app, window, &a.id).map(Value::Bool)
        }
        "shelfCopy" => {
            let a: IdArg = args(a)?;
            shelf::copy(app, &a.id).map(|_| json!(true))
        }
        _ => Err(AppError::unknown_method("clipboard", method)),
    }
}

/// `http://ct.localhost/clipboard/<path>`:
/// `thumb/<id>`, `image/<id>` (history) and `shelf/<id>` (shelf image).
pub fn protocol(app: &AppHandle, path: &str) -> Option<ProtoResponse> {
    let path = path.split('?').next().unwrap_or("");
    let (kind, id) = path.split_once('/')?;
    let file = match kind {
        "thumb" => history::thumb_path(app, id)?,
        "image" => history::image_path(app, id)?,
        "shelf" => shelf::served_path(app, id)?,
        _ => return None,
    };
    let body = std::fs::read(&file).ok()?;
    let res = ProtoResponse::new(body, mime_for(&file));
    // Thumbnail URLs carry a version (`?v=`) that changes with the file.
    Some(if kind == "thumb" { res.immutable() } else { res })
}

fn mime_for(p: &std::path::Path) -> &'static str {
    match p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Base URL of the `ct` protocol (Windows serves custom schemes over http).
fn ct_base() -> &'static str {
    if cfg!(windows) {
        "http://ct.localhost/"
    } else {
        "ct://localhost/"
    }
}
