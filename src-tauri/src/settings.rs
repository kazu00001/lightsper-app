//! Settings store: one JSON file, typed schema with defaults for every field,
//! JSON merge-patch updates, live broadcast to Rust subscribers and to every
//! window (`settings:changed`).
//!
//! Forward/backward compatible by construction: unknown fields are ignored and
//! missing fields take their defaults, so upgrading never loses configuration.

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::error::{AppError, AppResult};

pub const SETTINGS_VERSION: u32 = 5;
pub const EVENT_CHANGED: &str = "settings:changed";

// ---------------------------------------------------------------- schema ----

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub version: u32,
    /// "es" | "en" — onboarding language.
    pub ui_language: String,
    pub onboarding_done: bool,
    pub transcription: Transcription,
    pub appearance: Appearance,
    pub hotkeys: Hotkeys,
    pub capture: CaptureSettings,
    pub replay: ReplaySettings,
    pub sounds: Sounds,
    pub clipboard: ClipboardSettings,
    pub app: AppSettings,
    pub updates: Updates,
    pub dev: Dev,
    pub ui_state: UiState,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            ui_language: "es".into(),
            onboarding_done: false,
            transcription: Default::default(),
            appearance: Default::default(),
            hotkeys: Default::default(),
            capture: Default::default(),
            replay: Default::default(),
            sounds: Default::default(),
            clipboard: Default::default(),
            app: Default::default(),
            updates: Default::default(),
            dev: Default::default(),
            ui_state: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Transcription {
    /// "groq" | "local"
    pub engine: String,
    /// "whisper-large-v3-turbo" | "whisper-large-v3"
    pub groq_model: String,
    /// "es" | "en" | "pt" | "auto"
    pub language: String,
    /// `None` = system default input device. Otherwise the device name.
    pub mic_device: Option<String>,
    /// Keep the microphone stream open while the app runs so dictation
    /// starts instantly (wireless headsets otherwise wake up mid-word).
    pub keep_mic_ready: bool,
    pub auto_copy: bool,
    pub auto_paste: bool,
    /// Transcribe in background chunks while recording.
    pub stream_chunks: bool,
    /// Shorten long silences before upload.
    pub trim_silence: bool,
    /// The local model id: only "lightsper" (Lightsper Model); the ids of
    /// the whisper.cpp models of older versions map to it.
    pub local_model: String,
    /// Optional: hold the dictation hotkey to talk, release to transcribe.
    pub hold_to_talk: bool,
    /// Optional: spoken commands ("nueva línea", "punto y aparte", "borrar eso").
    pub voice_commands: bool,
    /// Optional: a second hotkey that pastes the dictation and presses Enter.
    pub dictate_and_send: bool,
    /// Optional: a hotkey dictation ends and pastes by itself once the user
    /// has been quiet this many seconds. 0 = off; only 0, 1.5, 2, 3 and 5.
    pub auto_stop_secs: f64,
    /// Optional: a hotkey dictation is rewritten by Groq's text model before
    /// it is pasted. The dictated text is sent to Groq.
    pub ai_polish: bool,
    /// "clean" (default) | "message" | "mail".
    pub ai_polish_style: String,
    /// Optional ("Editar con la voz"): a hotkey rewrites the selected text
    /// as a spoken instruction says. Sends the selection to Groq.
    pub voice_edit: bool,
    /// Optional ("Sonidos en el dictado"): a held hotkey turns part of a
    /// dictation into an audio attachment. Its hotkey registers only while on.
    pub sound_effects: bool,
    /// How long transcripts are kept: "48h" (default) | "7d" | "30d" | "never".
    /// Audio is always deleted after 48 h.
    pub transcript_retention: String,
}

impl Default for Transcription {
    fn default() -> Self {
        Self {
            engine: "groq".into(),
            groq_model: "whisper-large-v3-turbo".into(),
            language: "es".into(),
            mic_device: None,
            keep_mic_ready: true,
            auto_copy: true,
            auto_paste: true,
            stream_chunks: true,
            trim_silence: true,
            local_model: "lightsper".into(),
            hold_to_talk: false,
            voice_commands: false,
            dictate_and_send: false,
            auto_stop_secs: 0.0,
            ai_polish: false,
            ai_polish_style: "clean".into(),
            voice_edit: false,
            sound_effects: false,
            transcript_retention: "48h".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    /// "plum" (Ciruela) | "sand" (Arena) | "night" (Azul noche) | "forest" (Bosque)
    /// | "graphite" (Grafito) | "slate" (Pizarra)
    pub theme: String,
    /// Absolute path of a custom background image.
    pub custom_background: Option<String>,
    /// "island" (default: the island at the top of the screen) | "animated"
    /// | "metallic" | "realistic" | "pill" (the dictation folder models)
    pub folder_model: String,
    /// HEX tint, `None` = model original color.
    pub folder_color: Option<String>,
    /// 0.6 ..= 1.25
    pub folder_scale: f64,
    /// Size of the dictation island, 0.85 ..= 1.3. Its own range: below
    /// 85 % its text and keys stop being legible.
    pub island_scale: f64,
    /// "right" | "left" | "top" | "bottom"
    pub controls_position: String,
    /// "wave" | "stairs"
    pub papers_motion: String,
    /// Optional colour mode: "dark" (default, the original look) | "light"
    /// | "system" (follows Windows).
    pub mode: String,
    /// Consumo: "normal" (Completo) | "light" (Liviano: no frame loops, live
    /// meters, looping animations or blur; hidden pages rest sooner and
    /// the local model is let go sooner). "saver", the former Ultra ahorro,
    /// is read as "light". See `crate::power`.
    pub power: String,
}

impl Appearance {
    /// Liviano: the costly motion is off.
    pub fn is_light(&self) -> bool {
        crate::power::Level::from_setting(&self.power) != crate::power::Level::Normal
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "plum".into(),
            custom_background: None,
            folder_model: "island".into(),
            folder_color: None,
            folder_scale: 1.0,
            island_scale: 1.0,
            controls_position: "right".into(),
            papers_motion: "wave".into(),
            mode: "dark".into(),
            power: "normal".into(),
        }
    }
}

/// Accelerators use `Mod+Mod+Code` with KeyboardEvent.code names, e.g.
/// `Alt+Shift+Space`, `Ctrl+Alt+KeyD`, `F9`, `PrintScreen`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Hotkeys {
    pub dictation: String,
    pub capture: String,
    pub record: String,
    pub clipboard: String,
    pub replay: String,
    /// Dictate-and-send hotkey; registered only when
    /// `transcription.dictate_and_send` is on.
    pub dictate_send: String,
    /// Voice-edit hotkey; registered only when `transcription.voice_edit`
    /// is on.
    pub voice_edit: String,
    /// Sound-effect hotkey: held during a dictation, the audio becomes an
    /// attachment instead of text. Empty by default; the user sets it.
    pub sound_effect: String,
    /// Plain PrintScreen opens CaptionTool capture (Windows snip stays on Win+Shift+S).
    pub print_screen_takeover: bool,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            dictation: "Alt+Shift+Space".into(),
            capture: "Alt+Shift+KeyS".into(),
            record: "Alt+Shift+KeyR".into(),
            clipboard: "Alt+Shift+KeyV".into(),
            replay: "Alt+Shift+KeyB".into(),
            dictate_send: "Alt+Shift+KeyE".into(),
            voice_edit: "Alt+Shift+KeyM".into(),
            sound_effect: String::new(),
            print_screen_takeover: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CaptureSettings {
    pub copy_on_release: bool,
    pub selection_color: String,
    /// "none" | "mic" | "system" | "both"
    pub video_audio: String,
    pub video_mic_device: Option<String>,
    pub video_system_device: Option<String>,
    /// 24 | 30 | 60
    pub video_fps: u32,
    pub video_show_cursor: bool,
    /// Last folder used by "Guardar".
    pub last_save_dir: Option<String>,
    /// Keep a PNG of every copied capture in the history (C2).
    pub keep_copied_captures: bool,
    /// Copied captures older than this many days are deleted (0 = never).
    pub copied_captures_days: u32,
    /// Keep at most this many copied captures (0 = unlimited).
    pub copied_captures_max: u32,
    /// Optional: highlight the window under the cursor; a click captures it.
    pub window_detect: bool,
    /// Optional: "Copiar texto" reads the text inside the selection (offline OCR).
    pub ocr: bool,
    /// Optional: read the text of the captures in the history (offline OCR)
    /// so they can be searched. The text stays on this PC.
    pub search_text: bool,
    /// Optional: numbered-steps tool in the capture editor.
    pub step_tool: bool,
    /// Optional: tray entry that captures after a countdown.
    pub delayed_capture: bool,
    /// Countdown for the delayed capture, 1 ..= 10 seconds.
    pub delay_secs: u32,
    /// Optional: show clicks as fading rings in recordings.
    pub video_click_highlight: bool,
    /// Optional: "Copiar como GIF" in the trimmer.
    pub video_gif_export: bool,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            copy_on_release: false,
            selection_color: "#ffffff".into(),
            video_audio: "mic".into(),
            video_mic_device: None,
            video_system_device: None,
            video_fps: 30,
            video_show_cursor: true,
            last_save_dir: None,
            keep_copied_captures: true,
            copied_captures_days: 30,
            copied_captures_max: 200,
            window_detect: false,
            ocr: false,
            search_text: false,
            step_tool: false,
            delayed_capture: false,
            delay_secs: 3,
            video_click_highlight: false,
            video_gif_export: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ReplaySettings {
    pub enabled: bool,
    /// `None` = Videos/CaptionTool/Repeticiones
    pub folder: Option<String>,
    /// 5 ..= 600
    pub duration_secs: u32,
    /// "none" | "system" | "mic" | "both"
    pub audio: String,
}

impl Default for ReplaySettings {
    fn default() -> Self {
        Self { enabled: false, folder: None, duration_secs: 30, audio: "system".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Sounds {
    pub enabled: bool,
    /// Sound pair id from `src/shared/sounds.ts`.
    pub pair: String,
    /// 0.0 ..= 1.0
    pub volume: f64,
}

impl Default for Sounds {
    fn default() -> Self {
        Self { enabled: true, pair: "original".into(), volume: 0.6 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ClipboardSettings {
    pub incognito: bool,
    /// "never" | "24h" | "48h" | "7d" | "30d"
    pub retention: String,
    pub clear_on_restart: bool,
    /// 50 ..= 5000
    pub max_items: u32,
    /// HEX, `None` = theme surface.
    pub panel_color: Option<String>,
    pub transcribe_video_voice: bool,
    pub include_transcript_on_copy: bool,
    /// Executable names (`1password.exe`) whose copies never reach the
    /// history. Matched against the clipboard owner and the foreground app.
    pub excluded_apps: Vec<String>,
    /// Optional: Ctrl+1..9 pastes the matching row of the panel.
    pub quick_paste_numbers: bool,
}

/// Password managers whose desktop apps copy secrets: excluded by default.
/// Process names (lowercase). A browser extension copies from the browser
/// process, so those copies cannot be told apart by executable.
pub const DEFAULT_EXCLUDED_APPS: &[&str] = &[
    "1password.exe",
    "bitwarden.exe",
    "keepass.exe",
    "keepassxc.exe",
    "lastpass.exe",
    "dashlane.exe",
    "keeper.exe",
    "keeperpasswordmanager.exe",
    "nordpass.exe",
    "enpass.exe",
    "roboform.exe",
    "proton pass.exe",
    "protonpass.exe",
];

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            incognito: false,
            retention: "7d".into(),
            clear_on_restart: false,
            max_items: 500,
            panel_color: None,
            transcribe_video_voice: true,
            include_transcript_on_copy: true,
            excluded_apps: DEFAULT_EXCLUDED_APPS.iter().map(|s| s.to_string()).collect(),
            quick_paste_numbers: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub autostart: bool,
    /// "Pausar atajos" entry in the tray menu: on by default, can be turned off.
    pub pause_hotkeys_menu: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { autostart: true, pause_hotkeys_menu: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Updates {
    pub auto_check: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { auto_check: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Dev {
    /// Hidden prototypes mode (Apariencia).
    pub prototypes: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct UiState {
    pub sidebar_collapsed: bool,
    /// Floating dictation folder position (physical px, virtual desktop).
    pub folder_pos: Option<(i32, i32)>,
    /// Dictation island position the user dragged it to: its top-center
    /// (physical px, virtual desktop). None: hangs from the top of the screen.
    pub island_pos: Option<(i32, i32)>,
    /// Capture tools bar orientation: "vertical" | "horizontal".
    pub capture_toolbar_orientation: Option<String>,
    pub capture_color: Option<String>,
    pub capture_stroke: Option<f64>,
    /// Last version whose "what's new" card was offered ("" = none yet).
    pub last_seen_version: String,
}

// ------------------------------------------------------------ validation ----

fn one_of(v: &mut String, allowed: &[&str], default: &str) {
    if !allowed.contains(&v.as_str()) {
        *v = default.to_string();
    }
}

/// The silences "Cortar solo al dejar de hablar" accepts, in seconds; 0 is off.
/// A NaN or an infinity is in none of them, so it counts as off too.
const AUTO_STOP_CHOICES: [f64; 5] = [0.0, 1.5, 2.0, 3.0, 5.0];
const AI_POLISH_STYLES: [&str; 3] = ["clean", "message", "mail"];

fn hex_or_none(v: &mut Option<String>) {
    if let Some(s) = v {
        if !is_hex_color(s) {
            *v = None;
        }
    }
}

/// Lowercase, trimmed, unique, bounded executable names, in the user's order.
fn normalize_app_list(list: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(list.len().min(200));
    for name in list.drain(..) {
        let name = name.trim().to_lowercase();
        if name.is_empty() || name.chars().count() > 120 || !seen.insert(name.clone()) {
            continue;
        }
        out.push(name);
        if out.len() == 200 {
            break;
        }
    }
    *list = out;
}

pub fn is_hex_color(s: &str) -> bool {
    let s = s.strip_prefix('#').unwrap_or("");
    (s.len() == 6 || s.len() == 8) && s.chars().all(|c| c.is_ascii_hexdigit())
}

impl Settings {
    /// Clamp every field into its valid domain. Idempotent.
    pub fn normalized(mut self) -> Self {
        let d = Settings::default();
        self.version = SETTINGS_VERSION;
        one_of(&mut self.ui_language, &["es", "en"], "es");
        // "Ultra ahorro" was merged into Liviano.
        if self.appearance.power == "saver" {
            self.appearance.power = "light".into();
        }

        let t = &mut self.transcription;
        one_of(&mut t.engine, &["groq", "local"], "groq");
        one_of(&mut t.groq_model, &["whisper-large-v3-turbo", "whisper-large-v3"], "whisper-large-v3-turbo");
        one_of(&mut t.language, &["es", "en", "pt", "auto"], "es");
        one_of(&mut t.local_model, &["lightsper"], "lightsper");
        one_of(&mut t.transcript_retention, &["48h", "7d", "30d", "never"], "48h");

        if !AUTO_STOP_CHOICES.contains(&t.auto_stop_secs) {
            t.auto_stop_secs = 0.0;
        }
        if !AI_POLISH_STYLES.contains(&t.ai_polish_style.as_str()) {
            t.ai_polish_style = "clean".into();
        }

        let a = &mut self.appearance;
        one_of(&mut a.theme, &["plum", "sand", "night", "forest", "graphite", "slate"], "plum");
        one_of(&mut a.mode, &["dark", "light", "system"], "dark");
        // The island, the realistic folder, the three light folders (edge,
        // glass, line) and the two studio folders (bellows, grille) are
        // offered; the retired models (animated, metallic, pill) open as the
        // island.
        one_of(&mut a.folder_model, &["island", "realistic", "edge", "glass", "line", "bellows", "grille"], "island");
        one_of(&mut a.controls_position, &["right", "left", "top", "bottom"], "right");
        one_of(&mut a.papers_motion, &["wave", "stairs"], "wave");
        hex_or_none(&mut a.folder_color);
        if !a.folder_scale.is_finite() {
            a.folder_scale = 1.0;
        }
        a.folder_scale = a.folder_scale.clamp(0.6, 1.25);
        if !a.island_scale.is_finite() {
            a.island_scale = 1.0;
        }
        a.island_scale = a.island_scale.clamp(0.85, 1.3);

        let c = &mut self.capture;
        if !is_hex_color(&c.selection_color) {
            c.selection_color = d.capture.selection_color.clone();
        }
        one_of(&mut c.video_audio, &["none", "mic", "system", "both"], "mic");
        if ![24, 30, 60].contains(&c.video_fps) {
            c.video_fps = 30;
        }
        c.delay_secs = c.delay_secs.clamp(1, 10);

        let r = &mut self.replay;
        r.duration_secs = r.duration_secs.clamp(5, 600);
        one_of(&mut r.audio, &["none", "system", "mic", "both"], "system");

        let s = &mut self.sounds;
        if !s.volume.is_finite() {
            s.volume = 0.6;
        }
        s.volume = s.volume.clamp(0.0, 1.0);

        let cb = &mut self.clipboard;
        one_of(&mut cb.retention, &["never", "24h", "48h", "7d", "30d"], "7d");
        cb.max_items = cb.max_items.clamp(50, 5000);
        hex_or_none(&mut cb.panel_color);
        normalize_app_list(&mut cb.excluded_apps);

        if let Some(o) = &mut self.ui_state.capture_toolbar_orientation {
            if o != "vertical" && o != "horizontal" {
                *o = "vertical".into();
            }
        }
        self
    }
}

// --------------------------------------------------------------- merging ----

/// RFC 7386 JSON merge patch: objects merge recursively, `null` clears.
pub fn merge_patch(target: &mut Value, patch: &Value) {
    match patch {
        Value::Object(p) => {
            if !target.is_object() {
                *target = Value::Object(Default::default());
            }
            let t = target.as_object_mut().expect("object");
            for (k, v) in p {
                if v.is_null() {
                    // Clearing an Option field: keep the key with null so serde
                    // sets None instead of falling back to a non-None default.
                    t.insert(k.clone(), Value::Null);
                } else {
                    merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        _ => *target = patch.clone(),
    }
}

/// Apply a patch to settings and return the normalized result.
pub fn apply_patch(current: &Settings, patch: &Value) -> AppResult<Settings> {
    if !patch.is_object() {
        return Err(AppError::bad_args("settings patch must be an object"));
    }
    let mut v = serde_json::to_value(current).map_err(AppError::internal)?;
    merge_patch(&mut v, patch);
    let next: Settings = serde_json::from_value(v).map_err(AppError::bad_args)?;
    Ok(next.normalized())
}

/// Parse a settings file body, tolerating older/newer versions.
pub fn parse(body: &str) -> anyhow::Result<Settings> {
    let raw: Value = serde_json::from_str(body)?;
    let migrated = migrate(raw);
    Ok(serde_json::from_value::<Settings>(migrated)?.normalized())
}

/// Version migrations, keyed on raw["version"].
/// - v0 (no version) → v1: structural identity.
/// - v1 → v2: the video transcript (.md attached to recordings) becomes on by
///   default, so turn it on once for files saved before it existed.
/// - v2 → v3: the island replaces the dictation folder, so move every file
///   saved before it to the island once (the folder models stay selectable).
/// - v3 → v4: sound effects become optional; a shortcut chosen before keeps them on.
/// - v4 → v5: the tray's "Pausar atajos" entry becomes on by default, so turn
///   it on once for files saved while it was off by default.
fn migrate(mut raw: Value) -> Value {
    let version = raw.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version < 2 {
        if let Some(c) = raw.get_mut("clipboard").and_then(Value::as_object_mut) {
            c.insert("transcribeVideoVoice".into(), Value::Bool(true));
            c.insert("includeTranscriptOnCopy".into(), Value::Bool(true));
        }
    }
    if version < 3 {
        if let Some(a) = raw.get_mut("appearance").and_then(Value::as_object_mut) {
            a.insert("folderModel".into(), Value::String("island".into()));
        }
    }
    if version < 4 {
        // Sound effects became an optional feature: a shortcut chosen
        // before keeps working.
        let chosen = raw.pointer("/hotkeys/soundEffect").and_then(Value::as_str).is_some_and(|k| !k.is_empty());
        if chosen {
            if let Some(o) = raw.as_object_mut() {
                let t = o.entry("transcription").or_insert_with(|| Value::Object(Default::default()));
                if let Some(t) = t.as_object_mut() {
                    t.insert("soundEffects".into(), Value::Bool(true));
                }
            }
        }
    }
    if version < 5 {
        if let Some(a) = raw.get_mut("app").and_then(Value::as_object_mut) {
            a.insert("pauseHotkeysMenu".into(), Value::Bool(true));
        }
    }
    raw
}

// ----------------------------------------------------------------- store ----

pub struct SettingsState {
    inner: RwLock<Settings>,
    tx: watch::Sender<Settings>,
    /// The settings file existed but could not be read at startup, so the app
    /// runs on in-memory defaults. The first write backs the file up first.
    unreadable: Mutex<bool>,
}

impl SettingsState {
    fn new(settings: Settings, unreadable: bool) -> Self {
        let (tx, _rx) = watch::channel(settings.clone());
        Self { inner: RwLock::new(settings), tx, unreadable: Mutex::new(unreadable) }
    }
}

fn write_atomic(path: &Path, s: &Settings) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_vec_pretty(s).map_err(std::io::Error::other)?;
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&body)?;
        // Flush to disk before the rename so a crash can't leave an empty file.
        f.sync_all()?;
        drop(f);
        // Kept short: the settings write lock is held meanwhile.
        retry_passing(3, std::time::Duration::from_millis(30), || std::fs::rename(&tmp, path))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Run `f` again, up to `retries` times, while it fails with an error that
/// passes by itself: access denied (5) or sharing violation (32), what an
/// antivirus or a sync client holding the file gives. The last error stands.
fn retry_passing(retries: u32, delay: std::time::Duration, mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..retries {
        match f() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => std::thread::sleep(delay),
            r => return r,
        }
    }
    f()
}

/// Read the settings file. Defaults are used only when the file is missing or
/// holds invalid JSON (which is backed up first). Any other read error (locked
/// by an antivirus/sync client, invalid UTF-8, ...) is retried briefly and then
/// the app runs on in-memory defaults WITHOUT touching the file; the returned
/// flag is `true` in that case.
fn load_from(path: &Path, attempts: u32, delay: std::time::Duration) -> (Settings, bool) {
    let mut last_err = None;
    for attempt in 0..attempts.max(1) {
        match std::fs::read_to_string(path) {
            Ok(body) => match parse(&body) {
                Ok(s) => return (s, false),
                Err(e) => {
                    let backup = path.with_file_name(format!("settings.corrupt-{}.json", chrono::Local::now().format("%Y%m%d%H%M%S")));
                    if let Err(re) = std::fs::rename(path, &backup) {
                        // Could not move it aside: treat it as unreadable so the
                        // first write copies it away before overwriting it.
                        log::error!("settings file invalid ({e}) and could not be backed up ({re})");
                        return (Settings::default(), true);
                    }
                    log::error!("settings file unreadable ({e}); backed up to {}", backup.display());
                    return (Settings::default(), false);
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), false),
            Err(e) => {
                last_err = Some(e);
                if attempt + 1 < attempts.max(1) {
                    std::thread::sleep(delay);
                }
            }
        }
    }
    log::error!(
        "settings file could not be read ({}); running with defaults in memory, the file is left untouched",
        last_err.map(|e| e.to_string()).unwrap_or_default()
    );
    (Settings::default(), true)
}

/// Copy a settings file we could not read aside before it is overwritten.
fn backup_unreadable(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let backup = path.with_file_name(format!("settings.unreadable-{}.json", chrono::Local::now().format("%Y%m%d%H%M%S")));
    std::fs::copy(path, &backup)?;
    log::warn!("settings file was unreadable at startup; copied to {} before overwriting", backup.display());
    Ok(())
}

/// Load from disk (or defaults) and register the store. Call once at startup.
pub fn init(app: &AppHandle) -> Settings {
    let path = crate::paths::settings_file(app);
    let (settings, unreadable) = load_from(&path, 4, std::time::Duration::from_millis(250));
    if !unreadable {
        if let Err(e) = write_atomic(&path, &settings) {
            log::warn!("could not write settings: {e}");
        }
    }
    app.manage(SettingsState::new(settings.clone(), unreadable));
    settings
}

/// Current settings snapshot.
pub fn get(app: &AppHandle) -> Settings {
    app.state::<SettingsState>().inner.read().clone()
}

/// Subscribe to changes (Rust side). The receiver yields full snapshots.
pub fn subscribe(app: &AppHandle) -> watch::Receiver<Settings> {
    app.state::<SettingsState>().tx.subscribe()
}

/// Compute, persist and publish the next settings while holding the write
/// lock, so concurrent writers can't lose updates and broadcasts keep order.
fn commit(
    state: &SettingsState,
    path: &Path,
    compute: impl FnOnce(&Settings) -> AppResult<Settings>,
    publish: impl FnOnce(&Settings),
) -> AppResult<Settings> {
    let mut guard = state.inner.write();
    let next = compute(&guard)?;
    if next == *guard {
        return Ok(next);
    }
    {
        let mut unreadable = state.unreadable.lock();
        if *unreadable {
            backup_unreadable(path)?;
            *unreadable = false;
        }
    }
    write_atomic(path, &next)?;
    *guard = next.clone();
    let _ = state.tx.send(next.clone());
    publish(&next);
    Ok(next)
}

/// Apply a merge patch, persist, broadcast. Returns the new settings.
pub fn update(app: &AppHandle, patch: &Value) -> AppResult<Settings> {
    let state = app.state::<SettingsState>();
    commit(&state, &crate::paths::settings_file(app), |cur| apply_patch(cur, patch), |next| {
        let _ = app.emit(EVENT_CHANGED, next);
    })
}

/// Convenience: mutate with a closure (Rust callers). The closure runs under
/// the write lock, so it must not call back into `get`/`update`.
pub fn mutate(app: &AppHandle, f: impl FnOnce(&mut Settings)) -> AppResult<Settings> {
    let state = app.state::<SettingsState>();
    commit(
        &state,
        &crate::paths::settings_file(app),
        |cur| {
            let mut s = cur.clone();
            f(&mut s);
            Ok(s.normalized())
        },
        |next| {
            let _ = app.emit(EVENT_CHANGED, next);
        },
    )
}

// ---------------------------------------------------------------- backup ----

/// Largest settings file an import will read (a real one is a few KB).
const MAX_IMPORT_BYTES: u64 = 1024 * 1024;

fn bad_import(message: &str) -> AppError {
    AppError::new("bad_import", message)
}

/// Drop every key that looks like a credential, at any depth. Settings never
/// hold the Groq key (it lives in the OS credential store); this is the
/// belt-and-braces so a future field can't leak into a shared file.
pub fn strip_secrets(v: &mut Value) {
    const NEEDLES: [&str; 5] = ["apikey", "secret", "token", "password", "credential"];
    match v {
        Value::Object(m) => {
            m.retain(|k, _| {
                let k = k.to_lowercase().replace('_', "");
                !NEEDLES.iter().any(|n| k.contains(n))
            });
            m.values_mut().for_each(strip_secrets);
        }
        Value::Array(a) => a.iter_mut().for_each(strip_secrets),
        _ => {}
    }
}

/// The settings as a portable JSON file body, without secrets.
pub fn export_body(s: &Settings) -> AppResult<String> {
    let mut v = serde_json::to_value(s).map_err(AppError::internal)?;
    strip_secrets(&mut v);
    serde_json::to_string_pretty(&v).map_err(AppError::internal)
}

/// Validate an imported file through the same parse and normalize path the
/// settings file uses. State that belongs to this install (the guide having
/// been completed) is kept, so importing never brings the onboarding back.
pub fn import_body(body: &str, current: &Settings) -> AppResult<Settings> {
    let raw: Value = serde_json::from_str(body).map_err(|_| bad_import("El archivo no es una configuración válida: no es un JSON."))?;
    if !raw.as_object().is_some_and(|o| o.contains_key("version")) {
        return Err(bad_import("El archivo no tiene el formato de una configuración de Lightsper."));
    }
    let mut next = parse(body).map_err(|e| bad_import("La configuración del archivo tiene valores que Lightsper no entiende.").with_detail(e.to_string()))?;
    next.onboarding_done = current.onboarding_done;
    Ok(next)
}

/// Defaults for everything except what belongs to this install: the guide
/// having been completed and its language.
pub fn reset_settings(current: &Settings) -> Settings {
    Settings { onboarding_done: current.onboarding_done, ui_language: current.ui_language.clone(), ..Settings::default() }
}

/// Swap the whole settings object through the same commit path as an update
/// (persist, broadcast, so hotkeys, theme and the rest re-apply), then bring
/// the OS autostart entry in line with the new value.
fn replace(app: &AppHandle, compute: impl FnOnce(&Settings) -> AppResult<Settings>) -> AppResult<Settings> {
    let state = app.state::<SettingsState>();
    let before = get(app).app.autostart;
    let next = commit(&state, &crate::paths::settings_file(app), compute, |next| {
        let _ = app.emit(EVENT_CHANGED, next);
    })?;
    if next.app.autostart != before {
        if let Err(e) = crate::apply_autostart(app, next.app.autostart) {
            log::warn!("settings: could not sync autostart after a restore: {}", e.message);
        }
    }
    Ok(next)
}

#[derive(Deserialize)]
struct PathArg {
    path: std::path::PathBuf,
}

pub async fn rpc(app: &AppHandle, method: &str, args: Value) -> AppResult<Value> {
    match method {
        "get" => crate::error::ok(get(app)),
        "update" => crate::error::ok(update(app, &args)?),
        "defaults" => crate::error::ok(Settings::default()),
        "reset" => crate::error::ok(replace(app, |cur| Ok(reset_settings(cur)))?),
        "export" => {
            let a: PathArg = crate::error::args(args)?;
            let body = export_body(&get(app))?;
            std::fs::write(&a.path, body).map_err(|e| AppError::new("export_failed", "No se pudo guardar el archivo.").with_detail(e.to_string()))?;
            crate::error::ok(true)
        }
        "import" => {
            let a: PathArg = crate::error::args(args)?;
            let read_err = |e: std::io::Error| AppError::new("bad_import", "No se pudo leer el archivo.").with_detail(e.to_string());
            let len = std::fs::metadata(&a.path).map_err(read_err)?.len();
            if len > MAX_IMPORT_BYTES {
                return Err(bad_import("El archivo es demasiado grande para ser una configuración de Lightsper."));
            }
            let body = std::fs::read_to_string(&a.path).map_err(|_| bad_import("No se pudo leer el archivo. Tiene que ser un JSON de texto."))?;
            crate::error::ok(replace(app, |cur| import_body(&body, cur))?)
        }
        _ => Err(AppError::unknown_method("settings", method)),
    }
}

// ----------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_local_model_choice_becomes_lightsper_model() {
        assert_eq!(Settings::default().transcription.local_model, "lightsper");
        for old in ["base", "small", "large-v3-turbo", "lightsper", "nope"] {
            let mut s = Settings::default();
            s.transcription.local_model = old.into();
            assert_eq!(s.normalized().transcription.local_model, "lightsper", "{old}");
        }
    }

    #[test]
    fn power_level_is_complete_by_default_and_kept_when_chosen() {
        let d = Settings::default().appearance;
        assert_eq!(d.power, "normal");
        assert!(!d.is_light());
        for (level, light) in [("light", true), ("normal", false)] {
            let s = parse(&format!(r#"{{"version":3,"appearance":{{"power":"{level}"}}}}"#)).unwrap();
            assert_eq!(s.appearance.power, level);
            assert_eq!(s.appearance.is_light(), light, "{level}");
            assert_eq!(serde_json::to_value(&s).unwrap()["appearance"]["power"], json!(level));
        }
        // An unknown level behaves as Completo; older files have none.
        let odd = parse(r#"{"version":3,"appearance":{"power":"turbo"}}"#).unwrap();
        assert!(!odd.appearance.is_light());
        let old = parse(r#"{"version":3,"appearance":{"theme":"slate"}}"#).unwrap();
        assert_eq!(old.appearance.power, "normal");
    }

    #[test]
    fn ultra_ahorro_chosen_before_becomes_liviano() {
        // The two levels were merged: a file or an import that still says
        // "saver" keeps the light look and is saved as Liviano.
        let s = parse(r#"{"version":4,"appearance":{"power":"saver"}}"#).unwrap();
        assert_eq!(s.appearance.power, "light");
        assert!(s.appearance.is_light());
        assert_eq!(serde_json::to_value(&s).unwrap()["appearance"]["power"], json!("light"));
    }

    // ---- backup: reset / export / import ----

    #[test]
    fn export_is_valid_settings_json_without_secrets() {
        let mut s = Settings::default();
        s.transcription.engine = "local".into();
        let body = export_body(&s).unwrap();
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["transcription"]["engine"], "local");
        // Keys only: values such as the password-manager app list are data.
        fn keys(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::Object(m) => m.iter().for_each(|(k, v)| (out.push(k.to_lowercase()), keys(v, out)).1),
                Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        keys(&v, &mut all);
        for banned in ["apikey", "secret", "password", "token"] {
            assert!(!all.iter().any(|k| k.contains(banned)), "export has a {banned} key");
        }
        assert!(!body.contains("gsk_"));
        // The file round-trips through the normal parser.
        assert_eq!(parse(&body).unwrap(), s);
    }

    #[test]
    fn strip_secrets_removes_secret_looking_keys_at_any_depth() {
        let mut v = json!({"a": {"groqApiKey": "gsk_x", "token": "t", "ok": 1}, "password": "p", "list": [{"clientSecret": "s", "keep": true}]});
        strip_secrets(&mut v);
        assert_eq!(v, json!({"a": {"ok": 1}, "list": [{"keep": true}]}));
    }

    #[test]
    fn import_rejects_files_that_are_not_settings_with_a_spanish_message() {
        let cur = Settings::default();
        for bad in ["", "not json", "[1,2]", "42", "{}", r#"{"hello":"world"}"#] {
            let e = import_body(bad, &cur).unwrap_err();
            assert_eq!(e.code, "bad_import", "{bad}");
            assert!(e.message.contains("configuración"), "{}", e.message);
        }
        let e = import_body(r#"{"version":2,"transcription":{"engine":5}}"#, &cur).unwrap_err();
        assert_eq!(e.code, "bad_import");
    }

    #[test]
    fn import_normalizes_values_and_keeps_this_install_state() {
        let mut cur = Settings::default();
        cur.onboarding_done = true;
        let body = r#"{"version":2,"onboardingDone":false,"appearance":{"theme":"neon","folderScale":4.0},"transcription":{"engine":"local"},"groqApiKey":"gsk_leak"}"#;
        let s = import_body(body, &cur).unwrap();
        assert_eq!(s.appearance.theme, "plum");
        assert_eq!(s.appearance.folder_scale, 1.25);
        assert_eq!(s.transcription.engine, "local");
        assert!(s.onboarding_done, "importing must not bring the guide back");
        assert_eq!(s.version, SETTINGS_VERSION);
    }

    #[test]
    fn reset_restores_defaults_but_keeps_onboarding_and_language() {
        let mut cur = Settings::default();
        cur.onboarding_done = true;
        cur.ui_language = "en".into();
        cur.appearance.theme = "slate".into();
        cur.transcription.engine = "local".into();
        let s = reset_settings(&cur);
        assert_eq!(s.appearance.theme, Settings::default().appearance.theme);
        assert_eq!(s.transcription.engine, "groq");
        assert!(s.onboarding_done);
        assert_eq!(s.ui_language, "en");
    }

    #[test]
    fn video_transcript_is_attached_by_default() {
        let s = Settings::default();
        assert!(s.clipboard.transcribe_video_voice);
        assert!(s.clipboard.include_transcript_on_copy);
    }

    #[test]
    fn v1_files_get_the_video_transcript_turned_on_once() {
        let s = parse(r#"{"version":1,"clipboard":{"transcribeVideoVoice":false,"includeTranscriptOnCopy":false}}"#).unwrap();
        assert!(s.clipboard.transcribe_video_voice);
        assert!(s.clipboard.include_transcript_on_copy);
        let s = parse(r#"{"version":2,"clipboard":{"transcribeVideoVoice":false,"includeTranscriptOnCopy":false}}"#).unwrap();
        assert!(!s.clipboard.transcribe_video_voice);
        assert!(!s.clipboard.include_transcript_on_copy);
    }

    #[test]
    fn a_sound_shortcut_chosen_before_the_switch_keeps_working() {
        assert!(!Settings::default().transcription.sound_effects, "off by default");
        let chosen = parse(r#"{"version":3,"hotkeys":{"soundEffect":"F9"}}"#).unwrap();
        assert!(chosen.transcription.sound_effects);
        assert_eq!(chosen.hotkeys.sound_effect, "F9");
        let unset = parse(r#"{"version":3,"hotkeys":{"soundEffect":""}}"#).unwrap();
        assert!(!unset.transcription.sound_effects);
        // Turned off after the switch: stays off.
        let off = parse(r#"{"version":4,"hotkeys":{"soundEffect":"F9"},"transcription":{"soundEffects":false}}"#).unwrap();
        assert!(!off.transcription.sound_effects);
    }

    #[test]
    fn the_island_is_the_default_dictation_indicator() {
        assert_eq!(Settings::default().appearance.folder_model, "island");
        let s = parse(r#"{"version":3,"appearance":{"folderModel":"island"}}"#).unwrap();
        assert_eq!(s.appearance.folder_model, "island");
    }

    #[test]
    fn v2_files_move_to_the_island_once() {
        let s = parse(r#"{"version":2,"appearance":{"folderModel":"metallic","folderScale":1.1}}"#).unwrap();
        assert_eq!(s.appearance.folder_model, "island");
        assert_eq!(s.appearance.folder_scale, 1.1);
        let s = parse(r#"{"version":3,"appearance":{"folderModel":"realistic"}}"#).unwrap();
        assert_eq!(s.appearance.folder_model, "realistic");
    }

    #[test]
    fn retired_indicator_models_open_as_the_island() {
        for retired in ["animated", "metallic", "pill"] {
            let s = parse(&format!(r#"{{"version":3,"appearance":{{"folderModel":"{retired}"}}}}"#)).unwrap();
            assert_eq!(s.appearance.folder_model, "island", "{retired}");
        }
    }

    #[test]
    fn the_light_folders_are_kept() {
        for model in ["edge", "glass", "line", "bellows", "grille"] {
            let s = parse(&format!(r#"{{"version":3,"appearance":{{"folderModel":"{model}"}}}}"#)).unwrap();
            assert_eq!(s.appearance.folder_model, model, "{model}");
        }
    }

    #[test]
    fn password_managers_are_excluded_by_default() {
        let s = parse(r#"{"clipboard":{"retention":"7d"}}"#).unwrap();
        assert!(s.clipboard.excluded_apps.iter().any(|a| a == "1password.exe"));
        assert!(s.clipboard.excluded_apps.iter().any(|a| a == "keepassxc.exe"));
        // An explicit empty list is the user's choice and stays empty.
        let s = parse(r#"{"clipboard":{"excludedApps":[]}}"#).unwrap();
        assert!(s.clipboard.excluded_apps.is_empty());
    }

    #[test]
    fn a_settings_file_without_the_auto_stop_field_loads_with_it_off() {
        let s = parse(r#"{"transcription":{"holdToTalk":true,"language":"en"}}"#).unwrap();
        assert_eq!(s.transcription.auto_stop_secs, 0.0);
        assert!(s.transcription.hold_to_talk);
        assert_eq!(Transcription::default().auto_stop_secs, 0.0);
    }

    #[test]
    fn the_five_auto_stop_values_survive_normalization() {
        for v in ["0", "1.5", "2", "3", "5"] {
            let s = parse(&format!(r#"{{"transcription":{{"autoStopSecs":{v}}}}}"#)).unwrap();
            assert_eq!(s.transcription.auto_stop_secs, v.parse::<f64>().unwrap());
        }
    }

    #[test]
    fn any_other_auto_stop_value_becomes_off() {
        for v in ["4", "-2", "-1.5", "0.5", "1.4999", "10", "60", "1e308"] {
            let s = parse(&format!(r#"{{"transcription":{{"autoStopSecs":{v}}}}}"#)).unwrap();
            assert_eq!(s.transcription.auto_stop_secs, 0.0, "{v}");
        }
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut s = Settings::default();
            s.transcription.auto_stop_secs = v;
            assert_eq!(s.normalized().transcription.auto_stop_secs, 0.0);
        }
    }

    #[test]
    fn the_sound_effect_hotkey_starts_empty() {
        assert_eq!(Settings::default().hotkeys.sound_effect, "");
        let s = parse(r#"{"hotkeys":{"soundEffect":"F9"}}"#).unwrap();
        assert_eq!(s.hotkeys.sound_effect, "F9");
    }

    #[test]
    fn the_voice_edit_is_off_with_its_own_hotkey_until_the_user_says_otherwise() {
        let s = parse(r#"{"transcription":{"aiPolish":true}}"#).unwrap();
        assert!(!s.transcription.voice_edit);
        assert_eq!(s.hotkeys.voice_edit, "Alt+Shift+KeyM");
        assert!(!Transcription::default().voice_edit);
        let s = parse(r#"{"transcription":{"voiceEdit":true},"hotkeys":{"voiceEdit":"F8"}}"#).unwrap();
        assert!(s.transcription.voice_edit);
        assert_eq!(s.hotkeys.voice_edit, "F8");
    }

    #[test]
    fn the_ai_polish_is_off_and_plain_until_the_user_says_otherwise() {
        let s = parse(r#"{"transcription":{"holdToTalk":true}}"#).unwrap();
        assert!(!s.transcription.ai_polish);
        assert_eq!(s.transcription.ai_polish_style, "clean");
        assert!(!Transcription::default().ai_polish);
        assert_eq!(Transcription::default().ai_polish_style, "clean");
    }

    #[test]
    fn the_three_ai_polish_styles_survive_and_any_other_becomes_the_plain_one() {
        for v in ["clean", "message", "mail"] {
            let s = parse(&format!(r#"{{"transcription":{{"aiPolish":true,"aiPolishStyle":"{v}"}}}}"#)).unwrap();
            assert!(s.transcription.ai_polish);
            assert_eq!(s.transcription.ai_polish_style, v);
        }
        for v in ["", "Mail", "formal", "clean "] {
            let s = parse(&format!(r#"{{"transcription":{{"aiPolishStyle":"{v}"}}}}"#)).unwrap();
            assert_eq!(s.transcription.ai_polish_style, "clean", "{v:?}");
        }
    }

    #[test]
    fn excluded_apps_are_cleaned_up() {
        let s = parse(r#"{"clipboard":{"excludedApps":["  KeePass.EXE ","","keepass.exe","Mi App.exe"]}}"#).unwrap();
        assert_eq!(s.clipboard.excluded_apps, vec!["keepass.exe", "mi app.exe"]);
    }

    #[test]
    fn optional_extras_are_off_by_default() {
        let s = parse("{}").unwrap();
        assert!(!s.transcription.hold_to_talk);
        assert!(!s.transcription.voice_commands);
        assert!(!s.transcription.dictate_and_send);
        assert!(!s.transcription.voice_edit);
        assert_eq!(s.transcription.auto_stop_secs, 0.0);
        assert_eq!(s.transcription.transcript_retention, "48h");
        assert!(!s.capture.window_detect);
        assert!(!s.capture.ocr);
        assert!(!s.capture.search_text);
        assert!(!s.capture.step_tool);
        assert!(!s.capture.delayed_capture);
        assert_eq!(s.capture.delay_secs, 3);
        assert!(!s.capture.video_click_highlight);
        assert!(!s.capture.video_gif_export);
        assert!(!s.clipboard.quick_paste_numbers);
    }

    #[test]
    fn the_hotkeys_pause_entry_is_on_by_default_and_turned_on_once_for_older_files() {
        assert!(Settings::default().app.pause_hotkeys_menu, "on by default");
        assert!(parse("{}").unwrap().app.pause_hotkeys_menu);
        // Saved off by an older version, when the entry was off by default: on once.
        let older = parse(r#"{"version":4,"app":{"autostart":false,"pauseHotkeysMenu":false}}"#).unwrap();
        assert!(older.app.pause_hotkeys_menu);
        assert!(!older.app.autostart, "the other app settings stay as saved");
        // Turned off after the switch: stays off.
        let off = parse(r#"{"version":5,"app":{"pauseHotkeysMenu":false}}"#).unwrap();
        assert!(!off.app.pause_hotkeys_menu);
    }

    #[test]
    fn the_colour_mode_is_dark_unless_chosen_and_normalized() {
        assert_eq!(parse("{}").unwrap().appearance.mode, "dark");
        assert_eq!(parse(r#"{"appearance":{"mode":"system"}}"#).unwrap().appearance.mode, "system");
        assert_eq!(parse(r#"{"appearance":{"mode":"neon"}}"#).unwrap().appearance.mode, "dark");
    }

    #[test]
    fn optional_extras_values_are_normalized() {
        let s = parse(r#"{"transcription":{"transcriptRetention":"1y"},"capture":{"delaySecs":99}}"#).unwrap();
        assert_eq!(s.transcription.transcript_retention, "48h");
        assert_eq!(s.capture.delay_secs, 10);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s = parse(r#"{"transcription":{"language":"en"}}"#).unwrap();
        assert_eq!(s.transcription.language, "en");
        assert_eq!(s.transcription.engine, "groq");
        assert_eq!(s.hotkeys, Hotkeys::default());
        assert_eq!(s.version, SETTINGS_VERSION);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let s = parse(r#"{"someFutureThing":true,"appearance":{"theme":"forest","x":1}}"#).unwrap();
        assert_eq!(s.appearance.theme, "forest");
    }

    /// The island has its own size: smaller still reads as an island (text
    /// and keys legible), larger stays a pill at the top of the screen.
    #[test]
    fn the_island_size_defaults_to_full_and_stays_legible() {
        assert_eq!(Settings::default().appearance.island_scale, 1.0);
        assert_eq!(parse("{}").unwrap().appearance.island_scale, 1.0);
        let at = |v: &str| parse(&format!(r#"{{"appearance":{{"islandScale":{v}}}}}"#)).unwrap().appearance.island_scale;
        assert_eq!(at("1.15"), 1.15);
        assert_eq!(at("0.3"), 0.85);
        assert_eq!(at("4"), 1.3);
        // The folders keep their own size.
        let s = parse(r#"{"appearance":{"islandScale":0.9,"folderScale":0.6}}"#).unwrap();
        assert_eq!((s.appearance.island_scale, s.appearance.folder_scale), (0.9, 0.6));
    }

    #[test]
    fn invalid_values_are_normalized() {
        let s = parse(r#"{"appearance":{"theme":"neon","folderScale":4.0,"folderColor":"red"},"replay":{"durationSecs":1},"sounds":{"volume":-3}}"#).unwrap();
        assert_eq!(s.appearance.theme, "plum");
        assert_eq!(s.appearance.folder_scale, 1.25);
        assert_eq!(s.appearance.folder_color, None);
        assert_eq!(s.replay.duration_secs, 5);
        assert_eq!(s.sounds.volume, 0.0);
    }

    #[test]
    fn patch_merges_nested_and_clears_with_null() {
        let mut base = Settings::default();
        base.appearance.folder_color = Some("#aa00ff".into());
        let next = apply_patch(&base, &json!({"appearance":{"folderColor":null,"theme":"night"}})).unwrap();
        assert_eq!(next.appearance.folder_color, None);
        assert_eq!(next.appearance.theme, "night");
        assert_eq!(next.appearance.folder_model, base.appearance.folder_model);
        assert_eq!(next.transcription, base.transcription);
    }

    #[test]
    fn patch_rejects_wrong_types() {
        let base = Settings::default();
        assert!(apply_patch(&base, &json!({"replay":{"durationSecs":"long"}})).is_err());
        assert!(apply_patch(&base, &json!([1, 2])).is_err());
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lightsper-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const NO_WAIT: std::time::Duration = std::time::Duration::from_millis(0);

    #[test]
    fn missing_file_loads_defaults_and_is_writable() {
        let d = scratch("missing");
        let (s, unreadable) = load_from(&d.join("settings.json"), 2, NO_WAIT);
        assert_eq!(s, Settings::default());
        assert!(!unreadable);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn valid_file_loads_without_flag() {
        let d = scratch("valid");
        let p = d.join("settings.json");
        std::fs::write(&p, r#"{"appearance":{"theme":"night"}}"#).unwrap();
        let (s, unreadable) = load_from(&p, 2, NO_WAIT);
        assert_eq!(s.appearance.theme, "night");
        assert!(!unreadable);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn invalid_json_is_backed_up_and_defaults_used() {
        let d = scratch("badjson");
        let p = d.join("settings.json");
        std::fs::write(&p, "{ not json").unwrap();
        let (s, unreadable) = load_from(&p, 2, NO_WAIT);
        assert_eq!(s, Settings::default());
        assert!(!unreadable);
        assert!(!p.exists());
        let backups: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("settings.corrupt-")).collect();
        assert_eq!(backups.len(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn unreadable_file_keeps_defaults_in_memory_and_is_not_touched() {
        let d = scratch("badutf8");
        let p = d.join("settings.json");
        let bytes = [0xffu8, 0xfe, 0xfd];
        std::fs::write(&p, bytes).unwrap();
        let (s, unreadable) = load_from(&p, 3, NO_WAIT);
        assert_eq!(s, Settings::default());
        assert!(unreadable);
        assert_eq!(std::fs::read(&p).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn non_notfound_io_error_is_not_treated_as_missing() {
        let d = scratch("dirpath");
        let p = d.join("settings.json");
        std::fs::create_dir(&p).unwrap();
        let (_, unreadable) = load_from(&p, 2, NO_WAIT);
        assert!(unreadable);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn write_atomic_round_trips_and_leaves_no_tmp() {
        let d = scratch("atomic");
        let p = d.join("settings.json");
        let mut s = Settings::default();
        s.appearance.theme = "night".into();
        write_atomic(&p, &s).unwrap();
        assert_eq!(parse(&std::fs::read_to_string(&p).unwrap()).unwrap().appearance.theme, "night");
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_write_that_is_briefly_refused_is_tried_again() {
        use std::io::Error;
        let run = |errors: Vec<i32>| {
            let mut left = errors.into_iter();
            let mut calls = 0;
            let r = retry_passing(3, NO_WAIT, || {
                calls += 1;
                match left.next() {
                    Some(code) => Err(Error::from_raw_os_error(code)),
                    None => Ok(()),
                }
            });
            (r.map_err(|e| e.raw_os_error()), calls)
        };
        // Access denied and sharing violation: an antivirus or sync client.
        assert_eq!(run(vec![5, 32]), (Ok(()), 3));
        assert_eq!(run(vec![32, 32, 32]), (Ok(()), 4));
        assert_eq!(run(vec![5, 5, 5, 32]), (Err(Some(32)), 4), "the last error");
        // Disk full does not pass.
        assert_eq!(run(vec![112]), (Err(Some(112)), 1));
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let d = scratch("atomic-fail");
        let p = d.join("settings.json");
        std::fs::create_dir(&p).unwrap();
        assert!(write_atomic(&p, &Settings::default()).is_err());
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn first_write_after_unreadable_start_backs_the_file_up() {
        let d = scratch("backup");
        let p = d.join("settings.json");
        let bytes = [0xffu8, 0xfe];
        std::fs::write(&p, bytes).unwrap();
        let state = SettingsState::new(Settings::default(), true);
        let r = commit(&state, &p, |cur| apply_patch(cur, &json!({"appearance":{"theme":"night"}})), |_| {}).unwrap();
        assert_eq!(r.appearance.theme, "night");
        let backups: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("settings.unreadable-")).collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read(backups[0].path()).unwrap(), bytes);
        assert_eq!(parse(&std::fs::read_to_string(&p).unwrap()).unwrap().appearance.theme, "night");
        // The flag is cleared: a second write makes no further backup.
        commit(&state, &p, |cur| apply_patch(cur, &json!({"appearance":{"theme":"plum"}})), |_| {}).unwrap();
        let n = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("settings.unreadable-")).count();
        assert_eq!(n, 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn unchanged_settings_are_not_written_or_published() {
        let d = scratch("noop");
        let p = d.join("settings.json");
        let state = SettingsState::new(Settings::default(), false);
        let mut published = 0;
        commit(&state, &p, |cur| Ok(cur.clone()), |_| published += 1).unwrap();
        assert_eq!(published, 0);
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn concurrent_commits_lose_nothing_and_publish_in_order() {
        let d = scratch("concurrent");
        let p = d.join("settings.json");
        let state = SettingsState::new(Settings::default(), false);
        let seen = Mutex::new(Vec::<u32>::new());
        let base = state.inner.read().replay.duration_secs;
        std::thread::scope(|sc| {
            for _ in 0..16 {
                sc.spawn(|| {
                    for _ in 0..5 {
                        commit(
                            &state,
                            &p,
                            |cur| {
                                let mut s = cur.clone();
                                s.replay.duration_secs += 1;
                                Ok(s.normalized())
                            },
                            |next| seen.lock().push(next.replay.duration_secs),
                        )
                        .unwrap();
                    }
                });
            }
        });
        assert_eq!(state.inner.read().replay.duration_secs, base + 80);
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 80);
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "broadcasts out of order: {seen:?}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn hex_color_check() {
        assert!(is_hex_color("#ffffff"));
        assert!(is_hex_color("#FFAA0080"));
        assert!(!is_hex_color("ffffff"));
        assert!(!is_hex_color("#fff"));
        assert!(!is_hex_color("#gggggg"));
    }
}

/// Settings are written synchronously on every update; nothing is buffered.
/// Kept as an explicit call site before exit/restart/update.
pub fn flush(_app: &AppHandle) {}
