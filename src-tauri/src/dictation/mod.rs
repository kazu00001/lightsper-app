//! Dictation (S6): floating folder, global toggle hotkey, smart paste,
//! recorder window, file transcription, dictionary, history.
//!
//! Public API = `src/stubs/dictation.rs` (signatures unchanged).
//!
//! Module-internal events (besides the contract `dictation:state`,
//! `dictation:level`, `dictation:local-model`):
//! - `dictation:delivery` `{ outcome: "pasted" | "copied" | "none" }`, with
//!   `note: "admin"` only when the copy stands for a paste that a window of
//!   an administrator would have dropped → folder
//! - `dictation:recorder-state` (DictationState), `dictation:recorder-level`
//!   (0..1), `dictation:recorder-tab` ("record" | "file" | "pending") → recorder
//!
//! Module-internal RPC methods (src/dictation/api.ts): `hold`, `release`,
//! `retryLast`, `recorderStatus`, `recorderTab`, `islandPace`.

mod autostop;
mod capture;
mod chat;
mod decode;
mod dict;
pub(crate) mod dsp;
mod edit;
mod groq;
mod local;
mod lsmodel;
mod paste;
mod polish;
mod learn;
mod resident;
mod rioplatense;
mod session;
mod soundfix;
mod sounds;
mod state;
mod store;
mod voice;
mod window;

use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, WebviewWindow};

use crate::error::{args, ok, AppError, AppResult};
use session::Kind;

/// A crash or a power cut left recordings half-way. They are safe, and
/// nothing else says where: a notice once the app has settled in.
fn tell_recovered(app: &AppHandle, n: usize) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        crate::toast::show(&app, &recovered_message(n), crate::toast::Kind::Info);
    });
}

fn recovered_message(n: usize) -> String {
    if n == 1 {
        "Recuperamos un dictado que quedó cortado. Está en la Grabadora, en Pendientes.".into()
    } else {
        format!("Recuperamos {n} dictados que quedaron cortados. Están en la Grabadora, en Pendientes.")
    }
}

/// A window is gone for good (not hidden): its recording ends with it.
pub fn on_window_destroyed(app: &AppHandle, label: &str) {
    session::on_window_destroyed(app, label);
}

pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    {
        let c = crate::db::conn(app);
        store::create_tables(&c)?;
        store::mark_interrupted(&c)?;
        match store::recover_recordings(&c) {
            Ok(n) if n > 0 => {
                log::info!("dictation: recovered {n} interrupted recording(s)");
                tell_recovered(app, n as usize);
            }
            Ok(_) => {}
            Err(e) => log::warn!("dictation: recover recordings: {e}"),
        }
    }
    // Warm the audio stack (device + WASAPI) off the main thread, and keep
    // the microphone ready when the setting is on.
    {
        let t = crate::settings::get(app).transcription;
        session::set_hold_to_talk(t.hold_to_talk);
        capture::prewarm(t.mic_device.clone());
        capture::set_keep_ready(t.keep_mic_ready, t.mic_device);
    }
    paste::warm();
    local::on_start(app);
    let left = local::cleanup_temp(&crate::paths::temp_dir(app));
    if left > 0 {
        log::info!("dictation: removed {left} temp file(s) from an interrupted transcription");
    }
    // Ready mode: reopen the stream if it died (sleep, default device change).
    let a = app.clone();
    std::thread::Builder::new().name("ct-mic-ready".into()).spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(3));
        // Off by default: skip the settings copy unless the mic is kept ready.
        if capture::keep_ready() {
            capture::keep_alive(crate::settings::get(&a).transcription.mic_device);
        }
    })?;
    // 48 h retention: shortly after startup, then every hour.
    let a = app.clone();
    std::thread::Builder::new().name("ct-dictation-cleanup".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        loop {
            match store::cleanup(&a) {
                Ok(n) if n > 0 => log::info!("dictation cleanup: {n} expired items"),
                Ok(_) => {}
                Err(e) => log::warn!("dictation cleanup: {e}"),
            }
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    })?;
    // Microphone or "siempre listo" changed in settings: drop the cached
    // device/stream and apply the new mode. The optional hotkey features
    // follow their toggles here too.
    let mut rx = crate::settings::subscribe(app);
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        let pick = |t: &crate::settings::Transcription| (t.mic_device.clone(), t.keep_mic_ready);
        let mut cur = pick(&rx.borrow().transcription);
        let mut send_on = rx.borrow().transcription.dictate_and_send;
        let mut edit_on = rx.borrow().transcription.voice_edit;
        let mut sound_on = rx.borrow().transcription.sound_effects;
        while rx.changed().await.is_ok() {
            let (next, hold, send, edit, sound) = {
                let t = &rx.borrow().transcription;
                (pick(t), t.hold_to_talk, t.dictate_and_send, t.voice_edit, t.sound_effects)
            };
            session::set_hold_to_talk(hold);
            if send != send_on || edit != edit_on || sound != sound_on {
                // "Dictar y enviar", "Editar con la voz" and "Efectos de
                // sonido" register their hotkeys only while they are on.
                let turned_on = crate::hotkeys::turned_on((send_on, send), (edit_on, edit), (sound_on, sound));
                send_on = send;
                edit_on = edit;
                sound_on = sound;
                let errors = crate::hotkeys::register_all(&a);
                let hk = rx.borrow().hotkeys.clone();
                for action in turned_on {
                    if let Some(msg) = crate::hotkeys::optional_notice(action, &errors, &hk) {
                        crate::toast::error(&a, &msg);
                    }
                }
            }
            if next != cur {
                if next.0 != cur.0 {
                    capture::reset();
                    capture::prewarm(next.0.clone());
                }
                capture::set_keep_ready(next.1, next.0.clone());
                cur = next;
            }
        }
    });
    Ok(())
}

/// Create the hidden floating folder window.
pub fn prewarm(app: &AppHandle) {
    window::prewarm(app);
}

/// Global hotkey: start when idle, stop + transcribe when recording/paused.
pub fn toggle(app: &AppHandle) {
    session::toggle(app);
}

/// "Dictar y enviar" hotkey (optional): like `toggle`, and Enter is pressed
/// after the paste.
pub fn toggle_send(app: &AppHandle) {
    session::toggle_send(app);
}

/// "Editar con la voz" hotkey (optional): rewrite the selected text of the
/// app in front as a spoken instruction says.
pub fn voice_edit(app: &AppHandle) {
    session::voice_edit(app);
}

/// "Mantener apretado para hablar" is on: the dictation hotkey reports its
/// release too (`hold_key`).
pub fn holds_to_talk() -> bool {
    session::holds_to_talk()
}

/// A dictation hotkey down or up at `at`, with hold to talk on; `send` for
/// the "Dictar y enviar" one.
/// The sound-effect hotkey went down or up (see `session::sound_key`).
pub fn sound_key(app: &AppHandle, down: bool) {
    session::sound_key(app, down);
}

pub fn hold_key(app: &AppHandle, down: bool, at: std::time::Instant, send: bool) {
    session::hold_key(app, down, at, send);
}

/// Recording, paused or transcribing (blocks hotkey edits).
pub fn is_busy(_app: &AppHandle) -> bool {
    session::is_busy()
}

/// Open the full recorder window.
pub fn open_recorder(app: &AppHandle) {
    window::open_recorder(app, None);
}

/// Open the recorder window on its "Transcribir archivo" tab.
pub fn open_transcribe_file(app: &AppHandle) {
    window::open_recorder(app, Some("file"));
}

/// One transcribed sentence and when it starts (ms from the audio start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub start_ms: u64,
    pub text: String,
}

impl Segment {
    pub fn new(start_ms: u64, text: impl Into<String>) -> Self {
        Self { start_ms, text: text.into() }
    }
}

/// Like `transcribe_path`, with the start time of each sentence (recording
/// transcripts). Empty when there is no speech.
pub async fn transcribe_path_timed(app: &AppHandle, path: &std::path::Path) -> AppResult<Vec<Segment>> {
    session::transcribe_media_timed(app, path).await
}

/// Transcribe a media file with the configured engine (used by the
/// recording module for "Voz de los videos"). Returns the corrected text.
///
/// Accepts what `decode.rs` documents (wav, mp3, flac, ogg/Vorbis, m4a/mp4/mov
/// with AAC, …). Opus/WebM falls back to ffmpeg when the video tools are
/// installed, or to a raw Groq upload (≤ 25 MB). Pass an extracted .wav/.m4a
/// when in doubt.
pub async fn transcribe_path(app: &AppHandle, path: &std::path::Path) -> AppResult<String> {
    session::transcribe_media(app, path).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct A {
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    transcribe: bool,
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    query: String,
    #[serde(default)]
    offset: i64,
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    width: f64,
    #[serde(default)]
    height: f64,
    #[serde(default)]
    held: bool,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(AppError::internal)
}

fn copy_text(app: &AppHandle, text: &str) -> AppResult<bool> {
    if text.trim().is_empty() {
        return Err(AppError::new("empty", "No hay texto para copiar."));
    }
    crate::platform::clipboard_set_text(text, false)
        .map_err(|e| AppError::new("clipboard", "No se pudo copiar. Probá de nuevo.").with_detail(e.to_string()))?;
    crate::toast::success(app, "Copiado");
    Ok(true)
}

pub async fn rpc(app: &AppHandle, window: &WebviewWindow, method: &str, a: Value) -> AppResult<Value> {
    let app = app.clone();
    let from = window.label().to_string();
    match method {
        "toggle" => {
            let a2 = app.clone();
            blocking(move || session::toggle(&a2)).await?;
            ok(true)
        }
        "start" => {
            let a2 = app.clone();
            blocking(move || session::start(&a2, Kind::Folder, &from)).await??;
            ok(true)
        }
        "stop" => ok(session::stop(&app, true)),
        "pause" => ok(session::pause(&app)),
        "resume" => ok(session::resume(&app)),
        "setMuted" => ok(session::set_muted(&app, args::<A>(a)?.muted)),
        "cancel" => ok(session::cancel(&app)),
        "state" => ok(session::current()),
        "copyLast" => {
            let text = session::last_text(&app).ok_or_else(|| AppError::new("empty", "Todavía no hay transcripciones."))?;
            ok(copy_text(&app, &text)?)
        }
        "dismiss" => ok(session::dismiss(&app)),
        "hold" => {
            let held = args::<A>(a)?.held;
            if held {
                session::hold(true);
            } else {
                session::release_hold(&app);
            }
            ok(true)
        }
        "retryLast" => ok(session::retry_folder(&app)),
        "islandPace" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Pace {
                frames: u32,
                late: u32,
                worst_ms: u32,
                #[serde(default)]
                p95: f64,
            }
            let p = args::<Pace>(a)?;
            log::info!("latency: dictation island {} frames, {} late, p95 {:.0}ms, longest wait {}ms", p.frames, p.late, p.p95, p.worst_ms);
            ok(true)
        }
        "islandPainted" => {
            session::painted();
            ok(true)
        }
        "openRecorder" => {
            open_recorder(&app);
            ok(true)
        }
        "openTranscribeFile" => {
            open_transcribe_file(&app);
            ok(true)
        }
        "recorderTab" => ok(window::take_pending_tab()),
        "recorderStatus" => ok(json!({ "state": session::current(), "active": session::current_kind() == Kind::Recorder })),
        "recorderStart" => {
            let a2 = app.clone();
            blocking(move || session::start(&a2, Kind::Recorder, &from)).await??;
            ok(true)
        }
        "recorderStop" => session::recorder_stop(&app, args::<A>(a)?.transcribe).await,
        "retry" => {
            let sid = args::<A>(a)?.session_id;
            // Recorder and pending list: voice commands are for one dictation.
            let text = session::retry_session(&app, &sid, false).await?;
            ok(json!({ "text": text, "historyId": sid }))
        }
        "transcribeFile" => {
            let path = std::path::PathBuf::from(args::<A>(a)?.path);
            let (text, length_ms) = session::transcribe_media_measured(&app, &path).await?;
            let id = uuid::Uuid::new_v4().to_string();
            let engine = if crate::settings::get(&app).transcription.engine == "local" {
                "local"
            } else {
                "groq"
            };
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            store::history_add_file(&crate::db::conn(&app), &id, &text, length_ms, engine, &name)?;
            ok(json!({ "text": text, "historyId": id, "durationMs": length_ms, "name": name }))
        }
        "recentFiles" => ok(store::recent_files(&crate::db::conn(&app), 6)?),
        "pendingList" => ok(store::pending_list(&crate::db::conn(&app))?),
        "deletePending" => {
            let sid = args::<A>(a)?.session_id;
            let path = store::session_delete(&crate::db::conn(&app), &sid)?;
            if let Some(p) = path {
                let _ = std::fs::remove_file(p);
            }
            ok(true)
        }
        "openSessionsFolder" => {
            crate::platform::open_path(&crate::paths::sessions_dir(&app))
                .map_err(|e| AppError::new("open", "No se pudo abrir la carpeta.").with_detail(e.to_string()))?;
            ok(true)
        }
        "history" => {
            let a: A = args(a)?;
            let (items, total) = store::history_list(&crate::db::conn(&app), &a.query, a.offset, a.limit.unwrap_or(50))?;
            ok(json!({ "items": items, "total": total }))
        }
        "historyUpdate" => {
            let a: A = args(a)?;
            ok(store::history_update(&crate::db::conn(&app), &a.id, a.text.trim())?)
        }
        "historyDelete" => ok(store::history_delete(&crate::db::conn(&app), &args::<A>(a)?.id)?),
        "copyText" => ok(copy_text(&app, &args::<A>(a)?.text)?),
        "dictList" => ok(store::dict_list(&crate::db::conn(&app), &args::<A>(a)?.query)?),
        "dictAdd" => {
            let a: A = args(a)?;
            if a.from.trim().is_empty() || a.to.trim().is_empty() {
                return Err(AppError::new("bad_rule", "Completá la palabra detectada y su corrección."));
            }
            let r = store::dict_add(&crate::db::conn(&app), &a.from, &a.to)?;
            session::dict_changed();
            ok(r)
        }
        "dictUpdate" => {
            let r: dict::DictRule = args(a)?;
            if r.from.trim().is_empty() || r.to.trim().is_empty() {
                return Err(AppError::new("bad_rule", "Completá la palabra detectada y su corrección."));
            }
            let changed = store::dict_update(&crate::db::conn(&app), &r)?;
            session::dict_changed();
            ok(changed)
        }
        "dictDelete" => {
            let changed = store::dict_delete(&crate::db::conn(&app), &args::<A>(a)?.id)?;
            session::dict_changed();
            ok(changed)
        }
        "learnSuggestions" => ok(learn::all(&crate::db::conn(&app))?),
        "learnDismiss" => {
            let a: A = args(a)?;
            ok(learn::dismiss(&crate::db::conn(&app), &a.from, &a.to).map(|_| true)?)
        }
        "localModelStatus" => {
            let m = args::<A>(a)?.model;
            ok(local::status_for(&app, (!m.is_empty()).then_some(m.as_str())))
        }
        "localModelInstall" => {
            let model = args::<A>(a)?.model;
            // Long download: run in the background, progress via events.
            if !local::known_model(&model) {
                return Err(AppError::bad_args(format!("modelo desconocido: {model}")));
            }
            let a2 = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = local::install(&a2, &model).await;
            });
            ok(true)
        }
        "localModelRemove" => ok(local::remove(&app)?),
        "setFolderPosition" => {
            let a: A = args(a)?;
            window::save_position(&app, a.x.round() as i32, a.y.round() as i32);
            ok(true)
        }
        "setFolderSize" => {
            let a: A = args(a)?;
            window::set_size(&app, a.width, a.height);
            ok(true)
        }
        _ => Err(AppError::unknown_method("dictation", method)),
    }
}
