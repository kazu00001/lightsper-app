//! Global hotkeys (S11): five actions, validation rules, suspension while the
//! user edits a hotkey, and the PrintScreen takeover. Optional features add
//! behaviour only while their setting is on: "Dictar y enviar" registers a
//! sixth hotkey, and "Mantener apretado para hablar" listens to the release
//! of the dictation hotkey.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::error::{args, ok, AppError, AppResult};
use crate::platform;
use crate::settings::{self, Hotkeys, Settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Dictation,
    Capture,
    Record,
    Clipboard,
    Replay,
    /// Optional ("Dictar y enviar"): registered only while it is on.
    DictateSend,
    /// Optional ("Editar con la voz"): registered only while it is on.
    VoiceEdit,
    /// Optional ("Sonidos en el dictado"): held during a dictation, that audio
    /// becomes an attachment. Registered only while on and once a shortcut
    /// is set (it ships with none).
    SoundEffect,
}

impl Action {
    /// The base actions, always registered.
    pub const ALL: [Action; 5] = [Action::Dictation, Action::Capture, Action::Record, Action::Clipboard, Action::Replay];

    /// The base actions plus the optional ones whose feature is on.
    pub fn active(s: &Settings) -> Vec<Action> {
        let mut all = Self::ALL.to_vec();
        if s.transcription.dictate_and_send {
            all.push(Action::DictateSend);
        }
        if s.transcription.voice_edit {
            all.push(Action::VoiceEdit);
        }
        if s.transcription.sound_effects {
            all.push(Action::SoundEffect);
        }
        all
    }

    pub fn label(&self) -> &'static str {
        match self {
            Action::Dictation => "dictado",
            Action::Capture => "captura de imagen",
            Action::Record => "grabación de pantalla",
            Action::Clipboard => "portapapeles",
            Action::Replay => "grabación hacia atrás",
            Action::DictateSend => "dictar y enviar",
            Action::VoiceEdit => "editar con la voz",
            Action::SoundEffect => "sonido en el dictado",
        }
    }

    fn get(&self, h: &Hotkeys) -> String {
        match self {
            Action::Dictation => h.dictation.clone(),
            Action::Capture => h.capture.clone(),
            Action::Record => h.record.clone(),
            Action::Clipboard => h.clipboard.clone(),
            Action::Replay => h.replay.clone(),
            Action::DictateSend => h.dictate_send.clone(),
            Action::VoiceEdit => h.voice_edit.clone(),
            Action::SoundEffect => h.sound_effect.clone(),
        }
    }

    fn patch_key(&self) -> &'static str {
        match self {
            Action::Dictation => "dictation",
            Action::Capture => "capture",
            Action::Record => "record",
            Action::Clipboard => "clipboard",
            Action::Replay => "replay",
            Action::DictateSend => "dictateSend",
            Action::VoiceEdit => "voiceEdit",
            Action::SoundEffect => "soundEffect",
        }
    }
}

/// The optional hotkeys a settings change just turned on, each given as
/// (before, now): the ones to speak for when they could not be registered.
pub fn turned_on(send: (bool, bool), edit: (bool, bool), sound: (bool, bool)) -> Vec<Action> {
    [(send, Action::DictateSend), (edit, Action::VoiceEdit), (sound, Action::SoundEffect)].into_iter().filter(|((before, now), _)| !before && *now).map(|(_, action)| action).collect()
}

/// The shortcuts we hold in Windows, by id, each with the action a press runs.
/// Kept so each can be released on its own: the plugin's `unregister_all`
/// keeps its lock while it waits for the main thread, and a `WM_HOTKEY`
/// dispatched there takes the same lock, which freezes the whole app.
#[derive(Default)]
struct Registry(HashMap<u32, (Shortcut, Option<Action>)>);

impl Registry {
    fn action(&self, id: u32) -> Option<Action> {
        self.0.get(&id).and_then(|(_, a)| *a)
    }

    /// The actions whose hotkey answers.
    fn actions(&self) -> Vec<Action> {
        self.0.values().filter_map(|(_, a)| *a).collect()
    }

    fn add(&mut self, sc: Shortcut, action: Action) {
        self.0.insert(sc.id(), (sc, Some(action)));
    }

    /// Stop answering every press and give back what has to be released.
    fn retire(&mut self) -> Vec<Shortcut> {
        self.0
            .values_mut()
            .map(|(sc, a)| {
                *a = None;
                *sc
            })
            .collect()
    }

    /// Windows let go of it. One that could not be released stays, so it is
    /// tried again instead of being held for good.
    fn released(&mut self, id: u32) {
        self.0.remove(&id);
    }

    /// Kept but answering nothing (its release failed): ours to release later.
    fn keep(&mut self, sc: Shortcut) {
        self.0.entry(sc.id()).or_insert((sc, None));
    }

    /// Give a left-over shortcut to `action` without registering it again,
    /// which Windows would refuse. False when it is not a left-over.
    fn reclaim(&mut self, sc: Shortcut, action: Action) -> bool {
        match self.0.get_mut(&sc.id()) {
            Some((_, a @ None)) => {
                *a = Some(action);
                true
            }
            _ => false,
        }
    }
}

/// Taken on the main thread by the hotkey handler: never held across a call
/// into the shortcut plugin (those wait for the main thread).
static REGISTERED: Mutex<Option<Registry>> = Mutex::new(None);
static SUSPENDED: Mutex<bool> = Mutex::new(false);
/// Serializes (re)registration: the settings watcher, the RPC and startup can
/// all ask for it, and two runs interleaving would unregister each other's work.
/// Held while the plugin waits for the main thread, so after start-up the main
/// thread (the hotkey handler included) must never take it.
static REGISTER_LOCK: Mutex<()> = Mutex::new(());
/// Hotkeys that failed in the last registration, for the `status` RPC.
static FAILED: Mutex<Vec<FailedHotkey>> = Mutex::new(Vec::new());
/// Optional (S11): every hotkey off from the tray, PrintScreen included.
/// Separate from `SUSPENDED`, which the hotkey editor drives, so finishing an
/// edit never ends a pause. Not saved: a restart brings the hotkeys back.
static PAUSED: AtomicBool = AtomicBool::new(false);

// ------------------------------------------------------------ validation ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invalid {
    pub code: &'static str,
    pub message: String,
}

fn invalid(code: &'static str, message: impl Into<String>) -> Invalid {
    Invalid { code, message: message.into() }
}

/// Canonical text form: `Ctrl+Alt+Shift+Super+Code`.
pub fn canonical(s: &Shortcut) -> String {
    let mut parts: Vec<String> = Vec::new();
    if s.mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".into());
    }
    if s.mods.contains(Modifiers::ALT) {
        parts.push("Alt".into());
    }
    if s.mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".into());
    }
    if s.mods.contains(Modifiers::SUPER) {
        parts.push("Super".into());
    }
    parts.push(format!("{:?}", s.key));
    parts.join("+")
}

pub fn parse(accel: &str) -> Result<Shortcut, Invalid> {
    // Ctrl, Alt or Shift alone (one side): the plugin does not read these.
    let lone = match accel {
        "ControlLeft" => Some(Code::ControlLeft),
        "ControlRight" => Some(Code::ControlRight),
        "AltLeft" => Some(Code::AltLeft),
        "AltRight" => Some(Code::AltRight),
        "ShiftLeft" => Some(Code::ShiftLeft),
        "ShiftRight" => Some(Code::ShiftRight),
        _ => None,
    };
    if let Some(code) = lone {
        return Ok(Shortcut::new(None, code));
    }
    accel
        .parse::<Shortcut>()
        .map_err(|_| invalid("invalid", "Esa combinación no es válida."))
}

/// Pure checks (no OS registration): format, Escape, duplicates. A single key
/// is fine, even one that types: the settings warn before saving it.
pub fn check(action: Action, accel: &str, current: &Hotkeys) -> Result<Shortcut, Invalid> {
    check_among(action, accel, current, &Action::ALL)
}

/// `check`, with duplicates looked for among `actions` (the active ones).
pub fn check_among(action: Action, accel: &str, current: &Hotkeys, actions: &[Action]) -> Result<Shortcut, Invalid> {
    let sc = parse(accel)?;
    if sc.key == Code::Escape {
        return Err(invalid("reserved_escape", "Escape queda reservado para salir."));
    }
    let wanted = canonical(&sc);
    for &other in actions {
        if other == action {
            continue;
        }
        if let Ok(o) = parse(&other.get(current)) {
            if canonical(&o) == wanted {
                return Err(invalid("duplicate", format!("Ya lo usa el atajo de {}.", other.label())));
            }
        }
    }
    if current.print_screen_takeover && sc.key == Code::PrintScreen && sc.mods.is_empty() {
        return Err(invalid("duplicate", "Impr Pant ya abre la captura."));
    }
    Ok(sc)
}

/// A blank combination turns the hotkey off.
pub fn is_cleared(accel: &str) -> bool {
    accel.trim().is_empty()
}

/// The action whose hotkey is plain PrintScreen, which the takeover would shadow.
pub fn print_screen_owner(h: &Hotkeys) -> Option<Action> {
    print_screen_owner_among(h, &Action::ALL)
}

/// `print_screen_owner` among `actions` (the active ones).
pub fn print_screen_owner_among(h: &Hotkeys, actions: &[Action]) -> Option<Action> {
    actions.iter().copied().find(|a| parse(&a.get(h)).map(|sc| sc.key == Code::PrintScreen && sc.mods.is_empty()).unwrap_or(false))
}

/// Why a hotkey did not register: another app holds it, or the stored
/// combination itself is not usable.
pub fn failure_reason(e: &Invalid) -> &'static str {
    if e.code == "in_use" {
        "taken"
    } else {
        "invalid"
    }
}

/// One toast for the hotkeys that failed to register at startup.
pub fn startup_notice(errors: &[(Action, Invalid)]) -> Option<String> {
    let taken = errors.iter().filter(|(_, e)| failure_reason(e) == "taken").count();
    match errors {
        [] => None,
        [(a, e)] if failure_reason(e) == "taken" => {
            Some(format!("El atajo de {} no se activó: otra app ya lo usa. Cambialo en Configuración.", a.label()))
        }
        [(a, _)] => Some(format!("El atajo de {} no es válido y no se activó. Revisalo en Configuración.", a.label())),
        many if taken == many.len() => Some(format!("{} atajos no se activaron: otra app ya los usa. Cambialos en Configuración.", many.len())),
        many if taken == 0 => Some(format!("{} atajos guardados no son válidos y no se activaron. Revisalos en Configuración.", many.len())),
        many => Some(format!("{} atajos no se activaron. Revisalos en Configuración.", many.len())),
    }
}

/// Toast for an optional hotkey that did not register when its feature was
/// turned on. Its combination is only checked against the base hotkeys while
/// it is on, so a base hotkey may already have it: say so instead of blaming
/// another app.
pub fn optional_notice(action: Action, errors: &[(Action, Invalid)], h: &Hotkeys) -> Option<String> {
    let (_, e) = errors.iter().find(|(a, _)| *a == action)?;
    let wanted = parse(&action.get(h)).ok().map(|sc| canonical(&sc));
    let base = Action::ALL
        .iter()
        .copied()
        .filter(|&o| o != action)
        .find(|o| wanted.is_some() && parse(&o.get(h)).ok().map(|sc| canonical(&sc)) == wanted);
    Some(match (base, failure_reason(e)) {
        (Some(o), _) => format!("El atajo de {} no se activó: ya lo usa el atajo de {}. Cambialo en Configuración › Atajos.", action.label(), o.label()),
        (None, "taken") => format!("El atajo de {} no se activó: otra app ya lo usa. Cambialo en Configuración › Atajos.", action.label()),
        (None, _) => format!("El atajo de {} no es válido y no se activó. Revisalo en Configuración › Atajos.", action.label()),
    })
}

/// One entry of the `failed` list returned by the `status` RPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedHotkey {
    pub action: Action,
    pub reason: &'static str,
}

pub fn failed_list(errors: &[(Action, Invalid)]) -> Vec<FailedHotkey> {
    errors.iter().map(|(a, e)| FailedHotkey { action: *a, reason: failure_reason(e) }).collect()
}

// ------------------------------------------------------ start-up retries ----

/// Seconds after start-up at which a hotkey another app held is tried again.
const RETRY_AT_SECS: [u64; 3] = [3, 15, 60];
/// Event sent (no payload) to every window after a retry registered something.
pub const EVENT_STATUS: &str = "hotkeys:status";

/// The wait before each retry, counted from the previous one.
fn retry_gaps() -> Vec<Duration> {
    let mut before = 0;
    RETRY_AT_SECS
        .iter()
        .map(|&at| {
            let gap = Duration::from_secs(at - before);
            before = at;
            gap
        })
        .collect()
}

fn has_taken(errors: &[(Action, Invalid)]) -> bool {
    errors.iter().any(|(_, e)| failure_reason(e) == "taken")
}

/// Whether start-up retries the failures: only when another app holds one.
/// An invalid combination does not fix itself.
pub fn retries_startup_failures(errors: &[(Action, Invalid)]) -> bool {
    has_taken(errors)
}

/// Whether anything still failed as "taken", so a later retry can help.
fn keeps_retrying(errors: &[(Action, Invalid)]) -> bool {
    has_taken(errors)
}

/// What a retry registers: failed as "taken", still wanted by the settings
/// as they are now, and not registered. `wanted` is what `to_register` gives.
fn retry_candidates(failed: &[FailedHotkey], wanted: &[(Action, String)], registered: &[Action]) -> Vec<(Action, String)> {
    wanted
        .iter()
        .filter(|(a, _)| failed.iter().any(|f| f.action == *a && f.reason == "taken") && !registered.contains(a))
        .cloned()
        .collect()
}

/// The failed list as the start-up notice reads it.
fn errors_from_failed(failed: &[FailedHotkey]) -> Vec<(Action, Invalid)> {
    failed
        .iter()
        .map(|f| match f.reason {
            "taken" => (f.action, invalid("in_use", "Otra app ya usa ese atajo.")),
            _ => (f.action, invalid("invalid", "Esa combinación no es válida.")),
        })
        .collect()
}

/// Toast for hotkeys a later retry brought back, after the start-up notice
/// said they failed.
fn recovered_notice(recovered: &[Action]) -> Option<String> {
    match recovered {
        [] => None,
        [one] => Some(format!("El atajo de {} ya funciona.", one.label())),
        many => Some(format!("{} atajos ya funcionan.", many.len())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RetryToast {
    Error(String),
    Success(String),
}

/// What to say after retry number `attempt` (0 is the first). The first one
/// carries the start-up notice, naming only what still fails; a later one
/// announces what came back.
fn retry_toast(attempt: usize, still_failing: &[(Action, Invalid)], recovered: &[Action]) -> Option<RetryToast> {
    if attempt == 0 {
        startup_notice(still_failing).map(RetryToast::Error)
    } else {
        recovered_notice(recovered).map(RetryToast::Success)
    }
}

/// Try the "taken" hotkeys again, once. Runs under `REGISTER_LOCK` like
/// `register_all`, but never unregisters anything: a working hotkey is left
/// alone. Each state lock is taken alone and never held across a call into
/// the shortcut plugin. Returns what came back.
fn retry_failed(app: &AppHandle) -> Vec<Action> {
    let _serial = REGISTER_LOCK.lock();
    if *SUSPENDED.lock() {
        return Vec::new();
    }
    let s = settings::get(app);
    let wanted = to_register(&Action::active(&s), &s.hotkeys, is_paused());
    let failed = FAILED.lock().clone();
    let registered = registry(|r| r.actions());
    let mut recovered = Vec::new();
    for (action, accel) in retry_candidates(&failed, &wanted, &registered) {
        let Ok(sc) = parse(&accel) else { continue };
        if register_one(app, sc, action).is_err() {
            continue;
        }
        FAILED.lock().retain(|f| f.action != action);
        log::info!("hotkey {action:?} {accel}: registered on a retry");
        recovered.push(action);
    }
    recovered
}

/// Start-up (S8): try the hotkeys another app held again at 3 s, 15 s and
/// 60 s, then stop, earlier when nothing "taken" is left. The first retry
/// also shows the start-up notice for what still fails; a later one
/// announces a hotkey that came back.
pub fn retry_startup_failures(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        for (attempt, gap) in retry_gaps().into_iter().enumerate() {
            std::thread::sleep(gap);
            let recovered = retry_failed(&app);
            if !recovered.is_empty() {
                let _ = app.emit(EVENT_STATUS, ());
            }
            let still_failing = errors_from_failed(&FAILED.lock());
            match retry_toast(attempt, &still_failing, &recovered) {
                Some(RetryToast::Error(text)) => crate::toast::error(&app, &text),
                Some(RetryToast::Success(text)) => crate::toast::success(&app, &text),
                None => {}
            }
            if !keeps_retrying(&still_failing) {
                break;
            }
        }
    });
}

fn busy(app: &AppHandle) -> bool {
    crate::dictation::is_busy(app) || crate::recording::is_busy(app)
}

// ---------------------------------------------------------- held hotkeys ----

/// Hotkeys that are down: reported pressed and not yet released.
///
/// Windows registers them without repeat, but that only skips repeats that
/// follow each other: after any other key event, a key that is still held is
/// reported as pressed again (measured with a spare key: press 1, repeats 0,
/// repeat after another key 1). Our own menu mask key is such an event, sent
/// on every press while Alt or Win is down. So holding Alt+Z turned each key
/// repeat into a new press, and "Mantener apretado para hablar" started and
/// stopped the dictation in a loop.
#[derive(Default)]
struct Held(std::collections::HashSet<u32>);

impl Held {
    /// A press was reported. False when the hotkey never went up since its
    /// last press: the same hold, not a new press.
    fn press(&mut self, id: u32) -> bool {
        self.0.insert(id)
    }

    fn release(&mut self, id: u32) {
        self.0.remove(&id);
    }

    /// Registration changed: releases of the old set may never be reported.
    fn forget(&mut self) {
        self.0.clear();
    }
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held<T>(f: impl FnOnce(&mut Held) -> T) -> T {
    f(HELD.lock().get_or_insert_with(Default::default))
}

// ---------------------------------------------------------- registration ----

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app: &AppHandle, shortcut, event| {
            let id = shortcut.id();
            if event.state != ShortcutState::Pressed {
                held(|h| h.release(id));
                released(app, shortcut);
                return;
            }
            if !held(|h| h.press(id)) {
                // Still held since its press: a key repeat, not a new press.
                return;
            }
            // Right away, while the modifier is still held.
            crate::platform::mask_menu_key();
            crate::platform::arm_menu_mask_on_release();
            if let Some(action) = registered_action(shortcut) {
                let app = app.clone();
                let at = Instant::now();
                if action == Action::SoundEffect {
                    // In order with its release: a lock and a send, no wait.
                    pressed(&app, action, at);
                    return;
                }
                std::thread::spawn(move || pressed(&app, action, at));
            }
        })
        .build()
}

fn registry<T>(f: impl FnOnce(&mut Registry) -> T) -> T {
    f(REGISTERED.lock().get_or_insert_with(Default::default))
}

fn registered_action(shortcut: &Shortcut) -> Option<Action> {
    registry(|r| r.action(shortcut.id()))
}

/// Register `sc` for `action`. Callers hold `REGISTER_LOCK`.
fn register_one(app: &AppHandle, sc: Shortcut, action: Action) -> Result<(), tauri_plugin_global_shortcut::Error> {
    if registry(|r| r.reclaim(sc, action)) {
        return Ok(());
    }
    app.global_shortcut().register(sc)?;
    registry(|r| r.add(sc, action));
    Ok(())
}

/// Release every hotkey, one by one (see `Registry`). Callers hold
/// `REGISTER_LOCK`.
fn release_all(app: &AppHandle) {
    let gs = app.global_shortcut();
    for sc in registry(Registry::retire) {
        match gs.unregister(sc) {
            Ok(()) => registry(|r| r.released(sc.id())),
            Err(e) => log::warn!("hotkey {}: not released: {e}", canonical(&sc)),
        }
    }
}

/// Whether a hotkey goes through "Mantener apretado para hablar" (its press
/// and release are timed) instead of running its action on the press. Both
/// dictation hotkeys do: "Dictar y enviar" works like the dictation.
#[cfg_attr(not(feature = "dictation"), allow(dead_code))]
fn times_hold(hold_to_talk: bool, action: Action) -> bool {
    hold_to_talk && matches!(action, Action::Dictation | Action::DictateSend)
}

/// A hotkey went down at `at`. With "Mantener apretado para hablar" on, the
/// dictation hotkeys also time the press; everything else runs its action.
fn pressed(app: &AppHandle, action: Action, at: Instant) {
    if action == Action::SoundEffect {
        log::info!("hotkey: {action:?} down");
        #[cfg(feature = "dictation")]
        crate::dictation::sound_key(app, true);
        return;
    }
    #[cfg(feature = "dictation")]
    if times_hold(crate::dictation::holds_to_talk(), action) {
        log::info!("hotkey: {action:?} (hold to talk)");
        crate::dictation::hold_key(app, true, at, action == Action::DictateSend);
        return;
    }
    let _ = at;
    run(app, action);
}

/// A hotkey went up. Only "Mantener apretado para hablar" listens: releasing
/// a dictation hotkey after a hold stops and transcribes.
fn released(app: &AppHandle, shortcut: &Shortcut) {
    if let Some(action) = registered_action(shortcut) {
        if action == Action::SoundEffect {
            released_action(app, action);
            return;
        }
        let app = app.clone();
        std::thread::spawn(move || released_action(&app, action));
    }
}

/// The hotkey of `action` went up (from a worker thread).
fn released_action(app: &AppHandle, action: Action) {
    if action == Action::SoundEffect {
        #[cfg(feature = "dictation")]
        crate::dictation::sound_key(app, false);
        return;
    }
    #[cfg(feature = "dictation")]
    if times_hold(crate::dictation::holds_to_talk(), action) {
        crate::dictation::hold_key(app, false, Instant::now(), action == Action::DictateSend);
    }
    #[cfg(not(feature = "dictation"))]
    let _ = (app, action);
}

/// Execute a hotkey action.
pub fn run(app: &AppHandle, action: Action) {
    log::info!("hotkey: {action:?}");
    match action {
        Action::Dictation => crate::dictation::toggle(app),
        Action::Capture => crate::capture::start(app, crate::capture::CaptureMode::Image),
        Action::Record => crate::recording::toggle(app),
        Action::Clipboard => crate::clipboard::toggle_panel(app),
        Action::Replay => crate::recording::replay_save(app),
        Action::DictateSend => dictate_send(app),
        Action::VoiceEdit => voice_edit(app),
        // Works on press and release (see `pressed`), never as a one-shot.
        Action::SoundEffect => {}
    }
}

fn voice_edit(app: &AppHandle) {
    #[cfg(feature = "dictation")]
    crate::dictation::voice_edit(app);
    #[cfg(not(feature = "dictation"))]
    crate::dictation::toggle(app);
}

fn dictate_send(app: &AppHandle) {
    #[cfg(feature = "dictation")]
    crate::dictation::toggle_send(app);
    #[cfg(not(feature = "dictation"))]
    crate::dictation::toggle(app);
}

/// (Re)register every hotkey from settings. Returns per-action errors.
pub fn register_all(app: &AppHandle) -> Vec<(Action, Invalid)> {
    let _serial = REGISTER_LOCK.lock();
    let errors = register_all_locked(app);
    *FAILED.lock() = failed_list(&errors);
    errors
}

fn register_all_locked(app: &AppHandle) -> Vec<(Action, Invalid)> {
    release_all(app);
    held(Held::forget);
    let mut errors = Vec::new();
    if *SUSPENDED.lock() {
        apply_print_screen(app, false);
        apply_lone(app, Vec::new());
        return errors;
    }
    let s = settings::get(app);
    let hk = &s.hotkeys;
    let paused = is_paused();
    let (regular, lone) = split_lone(to_register(&Action::active(&s), hk, paused));
    for (action, accel) in regular {
        match parse(&accel) {
            Ok(sc) => {
                if let Err(e) = register_one(app, sc, action) {
                    log::warn!("hotkey {action:?} {accel}: {e}");
                    errors.push((action, invalid("in_use", "Otra app ya usa ese atajo.")));
                }
            }
            Err(e) => errors.push((action, e)),
        }
    }
    apply_print_screen(app, print_screen_wanted(hk, paused));
    apply_lone(app, lone);
    errors
}

/// The window that may have been editing a hotkey died or reloaded without its
/// page running `resume`: bring the hotkeys back. Safe on the main thread,
/// which must not wait for `REGISTER_LOCK`.
pub fn editor_gone(app: &AppHandle, label: &str) {
    if take_suspension(&mut SUSPENDED.lock(), label) {
        let app = app.clone();
        std::thread::spawn(move || register_all(&app));
    }
}

/// Only Settings and the guide have hotkey fields. True (once) when the
/// hotkeys were suspended and `label` is one of them.
fn take_suspension(suspended: &mut bool, label: &str) -> bool {
    matches!(label, "settings" | "onboarding") && std::mem::take(suspended)
}

/// Lone modifiers (Ctrl, Alt or Shift alone) cannot be registered with
/// Windows: they go to the keyboard observer, the rest register as usual.
fn split_lone(list: Vec<(Action, String)>) -> (Vec<(Action, String)>, Vec<(u16, Action)>) {
    let mut regular = Vec::new();
    let mut lone = Vec::new();
    for (action, accel) in list {
        match crate::lone_key::vk_of(&accel) {
            Some(vk) => lone.push((vk, action)),
            None => regular.push((action, accel)),
        }
    }
    (regular, lone)
}

/// The hotkeys a registration takes: none while paused, else every active
/// action that has a shortcut set.
fn to_register(actions: &[Action], h: &Hotkeys, paused: bool) -> Vec<(Action, String)> {
    if paused {
        return Vec::new();
    }
    actions.iter().map(|&a| (a, a.get(h))).filter(|(_, accel)| !accel.trim().is_empty()).collect()
}

/// Plain PrintScreen opens the capture with the takeover on, unless paused.
fn print_screen_wanted(h: &Hotkeys, paused: bool) -> bool {
    h.print_screen_takeover && !paused
}

pub fn is_paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

/// Turn every hotkey off, PrintScreen included, until `unpause`.
pub fn pause(app: &AppHandle) {
    PAUSED.store(true, Ordering::SeqCst);
    register_all(app);
}

/// Turn the hotkeys back on. Returns the ones that failed to register.
pub fn unpause(app: &AppHandle) -> Vec<(Action, Invalid)> {
    PAUSED.store(false, Ordering::SeqCst);
    register_all(app)
}

/// Plain PrintScreen → CaptionTool capture through the keyboard observer.
/// Windows' own screenshot stays reachable with Win+Shift+S.
fn apply_print_screen(app: &AppHandle, on: bool) {
    const VK_SNAPSHOT: u16 = 0x2C;
    if !on || *SUSPENDED.lock() {
        platform::kbhook::set_handler("printscreen", None);
        return;
    }
    let app = app.clone();
    platform::kbhook::set_handler(
        "printscreen",
        Some(Arc::new(move |ev: platform::kbhook::KeyEvent| {
            if ev.vk != VK_SNAPSHOT {
                return false;
            }
            // Ctrl/Alt/Win + PrtSc keep their Windows meaning.
            let modded = [0x11u16, 0x12, 0x5B, 0x5C].iter().any(|vk| platform::key_down(*vk));
            if modded {
                return false;
            }
            if ev.down {
                let app = app.clone();
                std::thread::spawn(move || run(&app, Action::Capture));
            }
            true
        })),
    );
}

/// The lone-modifier hotkeys being watched: key and action.
static LONE_ACTIONS: parking_lot::Mutex<Vec<(u16, Action)>> = parking_lot::Mutex::new(Vec::new());

/// The state of the lone modifier being watched (see `lone_key`).
static LONE: parking_lot::Mutex<crate::lone_key::Machine> = parking_lot::Mutex::new(crate::lone_key::Machine::new());

/// Watch the lone-modifier hotkeys through the keyboard observer. The key
/// is never blocked: Ctrl, Alt and Shift keep working in every app.
fn apply_lone(app: &AppHandle, lone: Vec<(u16, Action)>) {
    use crate::lone_key::{Fire, HOLD_AFTER, VK_LCONTROL, VK_LMENU, VK_RMENU};
    // A key held to talk while the hotkeys change: stop that dictation as
    // its release would have, with the action it was set to before.
    let before = std::mem::replace(&mut *LONE_ACTIONS.lock(), lone.clone());
    if let Some(Fire::Release(vk)) = LONE.lock().reset() {
        if let Some(&(_, action)) = before.iter().find(|(v, _)| *v == vk) {
            let app = app.clone();
            std::thread::spawn(move || released_action(&app, action));
        }
    }
    if lone.is_empty() {
        platform::kbhook::set_handler("lone-modifier", None);
        return;
    }
    let app = app.clone();
    let action_of = move |vk: u16| lone.iter().find(|(v, _)| *v == vk).map(|(_, a)| *a);
    let fire = {
        let app = app.clone();
        let action_of = action_of.clone();
        move |f: Fire| {
            let (vk, at) = match f {
                Fire::Press(vk, at) => (vk, at),
                Fire::Tap(vk) | Fire::Release(vk) => (vk, Instant::now()),
            };
            let Some(action) = action_of(vk) else { return };
            if action == Action::SoundEffect {
                // Held as a sound: press and release, in order; a tap is
                // too short to keep anything.
                match f {
                    Fire::Press(..) => pressed(&app, action, at),
                    Fire::Release(_) => released_action(&app, action),
                    Fire::Tap(_) => {}
                }
                return;
            }
            let app = app.clone();
            std::thread::spawn(move || match f {
                Fire::Release(_) => released_action(&app, action),
                _ => pressed(&app, action, at),
            });
        }
    };
    platform::kbhook::set_handler(
        "lone-modifier",
        Some(Arc::new(move |ev: platform::kbhook::KeyEvent| {
            let now = Instant::now();
            if !ev.down {
                if let Some(f) = LONE.lock().up(ev.vk, now) {
                    fire(f);
                }
                return false;
            }
            let action = action_of(ev.vk);
            let watched = action.is_some();
            let holds = action.is_some_and(|a| times_hold(holds_to_talk(), a));
            // Another modifier already down makes it a combination. AltGr
            // arrives as left Ctrl then right Alt: that Ctrl does not count.
            // Only asked for a watched key: this runs on every keystroke.
            let others = watched
                && [0xA0u16, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C]
                    .iter()
                    .filter(|&&vk| vk != ev.vk && !(ev.vk == VK_RMENU && vk == VK_LCONTROL))
                    .any(|&vk| platform::key_down(vk));
            if watched && matches!(ev.vk, VK_LMENU | VK_RMENU) && !LONE.lock().is_down(ev.vk) {
                // Alt alone would open the menu of the app in front on
                // release. Once per press, not on every key repeat.
                std::thread::spawn(crate::platform::mask_menu_key);
            }
            if let Some(gen) = LONE.lock().down(ev.vk, now, watched, holds, others) {
                let fire = fire.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(HOLD_AFTER);
                    let f = LONE.lock().tick(gen);
                    if let Some(f) = f {
                        fire(f);
                    }
                });
            }
            false
        })),
    );
}

fn holds_to_talk() -> bool {
    #[cfg(feature = "dictation")]
    return crate::dictation::holds_to_talk();
    #[cfg(not(feature = "dictation"))]
    false
}

/// Try registering a shortcut that is not ours to see whether another app
/// holds it. Leaves registrations as they were.
fn in_use_by_other_app(app: &AppHandle, sc: Shortcut) -> bool {
    // A registration running meanwhile would find the probe's copy taken.
    let _serial = REGISTER_LOCK.lock();
    let gs = app.global_shortcut();
    if gs.is_registered(sc) {
        return false; // ours
    }
    match gs.register(sc) {
        Ok(()) => {
            if gs.unregister(sc).is_err() {
                registry(|r| r.keep(sc));
            }
            false
        }
        Err(_) => true,
    }
}

// ------------------------------------------------------------------ rpc ----

#[derive(Deserialize)]
struct SetArgs {
    action: Action,
    accel: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckResult {
    ok: bool,
    accel: Option<String>,
    error: Option<Invalid>,
}

fn full_check(app: &AppHandle, action: Action, accel: &str) -> Result<String, Invalid> {
    if busy(app) {
        return Err(invalid("busy_recording", "Terminá la grabación para cambiar los atajos."));
    }
    if is_cleared(accel) {
        return Ok(String::new());
    }
    let s = settings::get(app);
    let sc = check_among(action, accel, &s.hotkeys, &Action::active(&s))?;
    if crate::lone_key::vk_of(accel).is_some() {
        // Watched by the keyboard observer: on every keyboard, never taken.
        return Ok(canonical(&sc));
    }
    if !platform::key_exists(&format!("{:?}", sc.key)) {
        return Err(invalid("missing_key", "Esa tecla no existe en tu teclado."));
    }
    if in_use_by_other_app(app, sc) {
        return Err(invalid("in_use", "Otra app ya usa ese atajo."));
    }
    Ok(canonical(&sc))
}

pub async fn rpc(app: &AppHandle, method: &str, a: Value) -> AppResult<Value> {
    match method {
        "validate" => {
            let a: SetArgs = args(a)?;
            match full_check(app, a.action, &a.accel) {
                Ok(accel) => ok(CheckResult { ok: true, accel: Some(accel), error: None }),
                Err(e) => ok(CheckResult { ok: false, accel: None, error: Some(e) }),
            }
        }
        "set" => {
            let a: SetArgs = args(a)?;
            match full_check(app, a.action, &a.accel) {
                Ok(accel) => {
                    // The settings watcher re-registers on the change.
                    settings::update(app, &serde_json::json!({ "hotkeys": { a.action.patch_key(): accel } }))?;
                    ok(CheckResult { ok: true, accel: Some(accel), error: None })
                }
                Err(e) => ok(CheckResult { ok: false, accel: None, error: Some(e) }),
            }
        }
        // While a hotkey field is being edited, release ours so the user can
        // press the current combination.
        "suspend" => {
            if busy(app) {
                return Err(AppError::new("busy_recording", "Terminá la grabación para cambiar los atajos."));
            }
            *SUSPENDED.lock() = true;
            register_all(app);
            ok(true)
        }
        "resume" => {
            *SUSPENDED.lock() = false;
            let errors = register_all(app);
            ok(errors.into_iter().map(|(a, e)| serde_json::json!({ "action": a, "error": e })).collect::<Vec<_>>())
        }
        "setPrintScreen" => {
            #[derive(Deserialize)]
            struct A {
                enabled: bool,
            }
            let a: A = args(a)?;
            if a.enabled {
                let s = settings::get(app);
                if let Some(owner) = print_screen_owner_among(&s.hotkeys, &Action::active(&s)) {
                    return Err(AppError::new("duplicate", format!("Impr Pant ya es el atajo de {}. Cambialo primero.", owner.label())));
                }
            }
            // The settings watcher re-registers on the change.
            settings::update(app, &serde_json::json!({ "hotkeys": { "printScreenTakeover": a.enabled } }))?;
            ok(true)
        }
        // Optional (S11): the tray's "Pausar atajos" entry.
        "paused" => ok(is_paused()),
        "setPaused" => {
            #[derive(Deserialize)]
            struct A {
                paused: bool,
            }
            let a: A = args(a)?;
            ok(crate::tray::set_hotkeys_paused(app, a.paused)?)
        }
        "status" => {
            let registered = registry(|r| r.actions().len());
            ok(serde_json::json!({ "suspended": *SUSPENDED.lock(), "paused": is_paused(), "registered": registered, "failed": *FAILED.lock() }))
        }
        _ => Err(AppError::unknown_method("hotkeys", method)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(accel: &str) -> Shortcut {
        parse(accel).unwrap()
    }

    #[test]
    fn the_registry_gives_back_each_shortcut_to_release_one_by_one() {
        let mut r = Registry::default();
        r.add(sc("Alt+KeyZ"), Action::Dictation);
        r.add(sc("Alt+KeyX"), Action::Capture);
        assert_eq!(r.action(sc("Alt+KeyZ").id()), Some(Action::Dictation));
        assert_eq!(r.actions().len(), 2);
        let old = r.retire();
        assert_eq!(old.len(), 2);
        // Retired: a press that arrives while they are released does nothing.
        assert_eq!(r.action(sc("Alt+KeyZ").id()), None);
        assert!(r.actions().is_empty());
        for s in old {
            r.released(s.id());
        }
        assert!(r.retire().is_empty());
    }

    #[test]
    fn a_shortcut_that_could_not_be_released_is_not_forgotten() {
        let mut r = Registry::default();
        r.add(sc("Alt+KeyZ"), Action::Dictation);
        r.retire();
        // No `released`: Windows still holds it for us.
        assert_eq!(r.retire(), [sc("Alt+KeyZ")], "tried again next time");
        assert!(r.reclaim(sc("Alt+KeyZ"), Action::Capture), "already ours: not registered twice");
        assert_eq!(r.action(sc("Alt+KeyZ").id()), Some(Action::Capture));
    }

    #[test]
    fn only_a_left_over_shortcut_can_be_reclaimed() {
        let mut r = Registry::default();
        assert!(!r.reclaim(sc("Alt+KeyZ"), Action::Capture), "not ours");
        r.add(sc("Alt+KeyZ"), Action::Dictation);
        // Two actions over one combination: the second is refused as before.
        assert!(!r.reclaim(sc("Alt+KeyZ"), Action::Capture));
        assert_eq!(r.action(sc("Alt+KeyZ").id()), Some(Action::Dictation));
    }

    #[test]
    fn only_a_window_with_hotkey_fields_ends_their_suspension() {
        let mut suspended = true;
        assert!(!take_suspension(&mut suspended, "tray"));
        assert!(suspended);
        assert!(take_suspension(&mut suspended, "settings"));
        assert!(!suspended);
        assert!(!take_suspension(&mut suspended, "settings"), "nothing to resume");
        suspended = true;
        assert!(take_suspension(&mut suspended, "onboarding"));
    }

    /// Three lines of the toast hold about 135 characters (toast.css).
    #[test]
    fn every_hotkey_notice_fits_the_toast() {
        let taken = || invalid("in_use", "x");
        for a in [Action::Replay, Action::SoundEffect, Action::Record, Action::VoiceEdit] {
            let mut hk = Hotkeys::default();
            let mut texts = vec![startup_notice(&[(a, taken())]).unwrap(), startup_notice(&[(a, invalid("invalid", "x"))]).unwrap(), optional_notice(a, &[(a, taken())], &hk).unwrap()];
            hk.replay = "F9".into();
            hk.record = "F9".into();
            hk.voice_edit = "F9".into();
            hk.sound_effect = "F9".into();
            texts.push(optional_notice(a, &[(a, taken())], &hk).unwrap());
            for t in texts {
                assert!(t.chars().count() <= 135, "{} {t}", t.chars().count());
            }
        }
    }

    #[test]
    fn a_hotkey_still_held_is_not_pressed_again() {
        let mut h = Held::default();
        assert!(h.press(7), "the first report is the press");
        assert!(!h.press(7), "reported again while held: the same hold");
        assert!(!h.press(7));
        h.release(7);
        assert!(h.press(7), "after it went up, the next report is a new press");
    }

    #[test]
    fn each_hotkey_is_held_on_its_own() {
        let mut h = Held::default();
        assert!(h.press(1));
        assert!(h.press(2), "another hotkey pressed meanwhile is its own press");
        h.release(1);
        assert!(!h.press(2));
        assert!(h.press(1));
    }

    #[test]
    fn a_release_reported_twice_or_never_pressed_is_harmless() {
        let mut h = Held::default();
        h.release(3);
        assert!(h.press(3));
        h.release(3);
        h.release(3);
        assert!(h.press(3));
    }

    #[test]
    fn a_new_registration_forgets_what_was_held() {
        // The release of a hotkey that was unregistered while held is never
        // reported: it must not stay held forever.
        let mut h = Held::default();
        assert!(h.press(4));
        h.forget();
        assert!(h.press(4));
    }

    #[test]
    fn only_the_dictation_hotkeys_time_a_hold_and_only_when_it_is_on() {
        // Off: every hotkey runs its action on the press, releases are ignored.
        for a in [Action::ALL.as_slice(), &[Action::DictateSend]].concat() {
            assert!(!times_hold(false, a), "{a:?}");
        }
        // "Dictar y enviar" works like the dictation: hold, talk, let go.
        assert!(times_hold(true, Action::Dictation));
        assert!(times_hold(true, Action::DictateSend));
        for a in [Action::Capture, Action::Record, Action::Clipboard, Action::Replay] {
            assert!(!times_hold(true, a), "{a:?}");
        }
    }

    #[test]
    fn dictate_send_is_registered_only_while_it_is_on() {
        let mut s = Settings::default();
        assert_eq!(Action::active(&s), Action::ALL.to_vec());
        s.transcription.dictate_and_send = true;
        assert_eq!(Action::active(&s), [Action::ALL.as_slice(), &[Action::DictateSend]].concat());
    }

    #[test]
    fn sound_effects_register_their_hotkey_only_while_on() {
        let mut s = Settings::default();
        s.hotkeys.sound_effect = "F9".into();
        assert!(!Action::active(&s).contains(&Action::SoundEffect), "off by default");
        s.transcription.sound_effects = true;
        assert!(to_register(&Action::active(&s), &s.hotkeys, false).iter().any(|(a, k)| *a == Action::SoundEffect && k == "F9"));
    }

    #[test]
    fn an_empty_sound_effect_hotkey_is_not_registered() {
        let mut s = Settings::default();
        s.transcription.sound_effects = true;
        assert!(Action::active(&s).contains(&Action::SoundEffect));
        assert!(!to_register(&Action::active(&s), &s.hotkeys, false).iter().any(|(a, _)| *a == Action::SoundEffect));
        s.hotkeys.sound_effect = "F9".into();
        assert!(to_register(&Action::active(&s), &s.hotkeys, false).iter().any(|(a, k)| *a == Action::SoundEffect && k == "F9"));
    }

    #[test]
    fn the_sound_effect_key_is_never_timed_as_hold_to_talk() {
        assert!(!times_hold(true, Action::SoundEffect));
    }

    #[test]
    fn voice_edit_is_registered_only_while_it_is_on() {
        let mut s = Settings::default();
        s.transcription.voice_edit = true;
        assert_eq!(Action::active(&s), [Action::ALL.as_slice(), &[Action::VoiceEdit]].concat());
        s.transcription.dictate_and_send = true;
        s.transcription.sound_effects = true;
        assert_eq!(Action::active(&s), [Action::ALL.as_slice(), &[Action::DictateSend, Action::VoiceEdit, Action::SoundEffect]].concat());
    }

    #[test]
    fn voice_edit_takes_its_combination_only_while_it_is_on() {
        let mut s = Settings::default(); // voiceEdit = Alt+Shift+KeyM
        assert!(check_among(Action::Dictation, "Alt+Shift+M", &s.hotkeys, &Action::active(&s)).is_ok());
        s.transcription.voice_edit = true;
        s.transcription.dictate_and_send = true;
        let e = check_among(Action::Dictation, "Alt+Shift+M", &s.hotkeys, &Action::active(&s)).unwrap_err();
        assert_eq!(e.code, "duplicate");
        assert!(e.message.contains("editar con la voz"), "{}", e.message);
        // Its default clashes with no other hotkey, the optional ones included.
        assert!(check_among(Action::VoiceEdit, "Alt+Shift+KeyM", &s.hotkeys, &Action::active(&s)).is_ok());
        let e = check_among(Action::VoiceEdit, "Alt+Shift+E", &s.hotkeys, &Action::active(&s)).unwrap_err();
        assert!(e.message.contains("dictar y enviar"), "{}", e.message);
    }

    #[test]
    fn voice_edit_saves_into_its_settings_field() {
        assert_eq!(serde_json::to_value(Action::VoiceEdit).unwrap(), "voiceEdit");
        let a: SetArgs = serde_json::from_value(serde_json::json!({ "action": "voiceEdit", "accel": "F9" })).unwrap();
        assert_eq!(a.action, Action::VoiceEdit);
        let body = serde_json::json!({ "hotkeys": { Action::VoiceEdit.patch_key(): "F9" } }).to_string();
        assert_eq!(settings::parse(&body).unwrap().hotkeys.voice_edit, "F9");
    }

    #[test]
    fn voice_edit_runs_on_the_press_with_or_without_hold_to_talk() {
        assert!(!times_hold(false, Action::VoiceEdit));
        assert!(!times_hold(true, Action::VoiceEdit));
    }

    #[test]
    fn dictate_send_takes_its_combination_only_while_it_is_on() {
        let mut s = Settings::default(); // dictateSend = Alt+Shift+KeyE
        // Off: the base hotkeys may use it, as before.
        assert!(check(Action::Dictation, "Alt+Shift+E", &s.hotkeys).is_ok());
        assert!(check_among(Action::Dictation, "Alt+Shift+E", &s.hotkeys, &Action::active(&s)).is_ok());
        s.transcription.dictate_and_send = true;
        let e = check_among(Action::Dictation, "Alt+Shift+E", &s.hotkeys, &Action::active(&s)).unwrap_err();
        assert_eq!(e.code, "duplicate");
        assert!(e.message.contains("dictar y enviar"), "{}", e.message);
        let e = check_among(Action::DictateSend, "Shift+Alt+S", &s.hotkeys, &Action::active(&s)).unwrap_err();
        assert!(e.message.contains("captura"), "{}", e.message);
        assert!(check_among(Action::DictateSend, "Alt+Shift+KeyE", &s.hotkeys, &Action::active(&s)).is_ok());
    }

    #[test]
    fn dictate_send_saves_into_its_settings_field() {
        assert_eq!(serde_json::to_value(Action::DictateSend).unwrap(), "dictateSend");
        let a: SetArgs = serde_json::from_value(serde_json::json!({ "action": "dictateSend", "accel": "F9" })).unwrap();
        assert_eq!(a.action, Action::DictateSend);
        let body = serde_json::json!({ "hotkeys": { Action::DictateSend.patch_key(): "F9" } }).to_string();
        assert_eq!(settings::parse(&body).unwrap().hotkeys.dictate_send, "F9");
    }

    #[test]
    fn a_plain_printscreen_dictate_send_blocks_the_takeover_only_while_on() {
        let mut s = Settings::default();
        s.hotkeys.dictate_send = "PrintScreen".into();
        assert_eq!(print_screen_owner_among(&s.hotkeys, &Action::active(&s)), None);
        s.transcription.dictate_and_send = true;
        assert_eq!(print_screen_owner_among(&s.hotkeys, &Action::active(&s)), Some(Action::DictateSend));
    }

    #[test]
    fn empty_accel_means_cleared() {
        assert!(is_cleared(""));
        assert!(is_cleared("  "));
        assert!(!is_cleared("F9"));
    }

    #[test]
    fn takeover_finds_a_plain_printscreen_hotkey() {
        let mut hk = Hotkeys::default();
        assert_eq!(print_screen_owner(&hk), None);
        hk.replay = "PrintScreen".into();
        assert_eq!(print_screen_owner(&hk), Some(Action::Replay));
        hk.replay = "Ctrl+PrintScreen".into();
        assert_eq!(print_screen_owner(&hk), None);
    }

    #[test]
    fn startup_notice_names_one_failure_or_counts_many() {
        let e = || invalid("in_use", "Otra app ya usa ese atajo.");
        assert_eq!(startup_notice(&[]), None);
        assert_eq!(
            startup_notice(&[(Action::Dictation, e())]).as_deref(),
            Some("El atajo de dictado no se activó: otra app ya lo usa. Cambialo en Configuración.")
        );
        assert_eq!(
            startup_notice(&[(Action::Dictation, e()), (Action::Record, e())]).as_deref(),
            Some("2 atajos no se activaron: otra app ya los usa. Cambialos en Configuración.")
        );
    }

    #[test]
    fn startup_notice_does_not_blame_another_app_for_an_invalid_shortcut() {
        let bad = || invalid("invalid", "Esa combinación no es válida.");
        let taken = || invalid("in_use", "Otra app ya usa ese atajo.");
        let one = startup_notice(&[(Action::Capture, bad())]).unwrap();
        assert!(!one.contains("otra app"), "{one}");
        assert!(one.contains("captura de imagen") && one.contains("no es válido"));
        let all_bad = startup_notice(&[(Action::Capture, bad()), (Action::Record, bad())]).unwrap();
        assert!(!all_bad.contains("otra app"), "{all_bad}");
        let mixed = startup_notice(&[(Action::Capture, bad()), (Action::Record, taken())]).unwrap();
        assert!(!mixed.contains("otra app"), "{mixed}");
        assert!(mixed.starts_with("2 atajos"));
    }

    #[test]
    fn optional_notice_names_the_base_hotkey_that_already_has_the_combination() {
        let mut hk = Hotkeys::default();
        let taken = || invalid("in_use", "Otra app ya usa ese atajo.");
        // Registered fine: nothing to say.
        assert_eq!(optional_notice(Action::DictateSend, &[(Action::Capture, taken())], &hk), None);
        // A base hotkey has it: name it, never "otra app".
        hk.capture = hk.dictate_send.clone();
        assert_eq!(
            optional_notice(Action::DictateSend, &[(Action::DictateSend, taken())], &hk).as_deref(),
            Some("El atajo de dictar y enviar no se activó: ya lo usa el atajo de captura de imagen. Cambialo en Configuración › Atajos.")
        );
        // Nobody here has it: another app does.
        hk.capture = Hotkeys::default().capture;
        let other = optional_notice(Action::DictateSend, &[(Action::DictateSend, taken())], &hk).unwrap();
        assert!(other.contains("otra app ya lo usa"), "{other}");
        let bad = optional_notice(Action::DictateSend, &[(Action::DictateSend, invalid("invalid", "x"))], &hk).unwrap();
        assert!(bad.contains("no es válido") && !bad.contains("otra app"), "{bad}");
    }

    #[test]
    fn optional_notice_speaks_for_the_voice_edit_hotkey_too() {
        let mut hk = Hotkeys::default();
        let taken = || invalid("in_use", "Otra app ya usa ese atajo.");
        assert_eq!(optional_notice(Action::VoiceEdit, &[(Action::DictateSend, taken())], &hk), None);
        hk.record = hk.voice_edit.clone();
        assert_eq!(
            optional_notice(Action::VoiceEdit, &[(Action::VoiceEdit, taken())], &hk).as_deref(),
            Some("El atajo de editar con la voz no se activó: ya lo usa el atajo de grabación de pantalla. Cambialo en Configuración › Atajos.")
        );
    }

    #[test]
    fn only_an_optional_hotkey_that_was_just_turned_on_is_spoken_for() {
        let off = (false, false);
        assert_eq!(turned_on((false, true), off, off), [Action::DictateSend]);
        // "Dictar y enviar" was already on: turning the voice edit on says nothing about it.
        assert_eq!(turned_on((true, true), (false, true), off), [Action::VoiceEdit]);
        assert_eq!(turned_on((false, true), (false, true), off), [Action::DictateSend, Action::VoiceEdit]);
        assert_eq!(turned_on(off, off, (false, true)), [Action::SoundEffect]);
        // Turned off, or untouched: nothing to say.
        assert!(turned_on((true, false), (true, false), (true, false)).is_empty());
        assert!(turned_on((true, true), off, (true, true)).is_empty());
    }

    #[test]
    fn failed_list_classifies_taken_and_invalid() {
        let errs = vec![
            (Action::Dictation, invalid("in_use", "x")),
            (Action::Record, invalid("invalid", "y")),
            (Action::Replay, invalid("needs_modifier", "z")),
        ];
        let list = failed_list(&errs);
        assert_eq!(list.iter().map(|f| f.reason).collect::<Vec<_>>(), ["taken", "invalid", "invalid"]);
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json[0], serde_json::json!({ "action": "dictation", "reason": "taken" }));
        assert_eq!(json[1]["action"], "record");
    }

    #[test]
    fn escape_is_reserved() {
        let e = check(Action::Capture, "Ctrl+Escape", &Hotkeys::default()).unwrap_err();
        assert_eq!(e.code, "reserved_escape");
    }

    #[test]
    fn duplicates_are_rejected_in_any_spelling() {
        let hk = Hotkeys::default(); // capture = Alt+Shift+KeyS
        let e = check(Action::Dictation, "Shift+Alt+S", &hk).unwrap_err();
        assert_eq!(e.code, "duplicate");
        assert!(e.message.contains("captura"));
        // Same action may keep its own combination.
        assert!(check(Action::Capture, "Alt+Shift+KeyS", &hk).is_ok());
    }

    #[test]
    fn a_single_key_is_a_valid_hotkey_even_one_that_types() {
        // The settings warn before saving a key that types; the core allows it.
        let hk = Hotkeys::default();
        assert_eq!(canonical(&check(Action::Dictation, "KeyA", &hk).unwrap()), "KeyA");
        assert!(check(Action::Dictation, "Shift+Space", &hk).is_ok());
        assert!(check(Action::Dictation, "Digit5", &hk).is_ok());
        assert!(check(Action::Dictation, "F9", &hk).is_ok());
        assert!(check(Action::Dictation, "Ctrl+Space", &hk).is_ok());
    }

    #[test]
    fn ctrl_alt_or_shift_alone_is_a_valid_hotkey_left_and_right_apart() {
        let hk = Hotkeys::default();
        for accel in ["ControlRight", "ControlLeft", "AltLeft", "AltRight", "ShiftLeft", "ShiftRight"] {
            assert_eq!(canonical(&check(Action::Dictation, accel, &hk).unwrap()), accel);
        }
        // A side modifier is a key by itself only: no modifiers with it.
        for accel in ["Ctrl+ControlRight", "Shift+AltLeft", "Alt+ShiftRight"] {
            assert_eq!(check(Action::Dictation, accel, &hk).unwrap_err().code, "invalid", "{accel}");
        }
        // Left and right are different keys; the same one twice is taken.
        let mut taken = Hotkeys::default();
        taken.capture = "ControlRight".into();
        assert!(check(Action::Dictation, "ControlLeft", &taken).is_ok());
        assert_eq!(check(Action::Dictation, "ControlRight", &taken).unwrap_err().code, "duplicate");
    }

    #[test]
    fn lone_modifiers_go_to_the_keyboard_observer_and_the_rest_register() {
        let list = vec![(Action::Dictation, "ControlRight".to_string()), (Action::Capture, "Alt+Shift+KeyS".to_string()), (Action::Record, "AltLeft".to_string())];
        let (regular, lone) = split_lone(list);
        assert_eq!(regular, vec![(Action::Capture, "Alt+Shift+KeyS".to_string())]);
        assert_eq!(lone, vec![(crate::lone_key::VK_RCONTROL, Action::Dictation), (crate::lone_key::VK_LMENU, Action::Record)]);
    }

    #[test]
    fn canonical_form_is_stable() {
        let sc = parse("shift+ctrl+KeyD").unwrap();
        assert_eq!(canonical(&sc), "Ctrl+Shift+KeyD");
        assert_eq!(canonical(&parse("Alt+Shift+Space").unwrap()), "Alt+Shift+Space");
    }

    #[test]
    fn printscreen_conflicts_with_takeover() {
        let mut hk = Hotkeys::default();
        hk.print_screen_takeover = true;
        assert_eq!(check(Action::Record, "PrintScreen", &hk).unwrap_err().code, "duplicate");
        assert!(check(Action::Record, "Ctrl+PrintScreen", &hk).is_ok());
    }

    /// S0: while not paused, a registration takes every set hotkey and the
    /// PrintScreen takeover, as it always did.
    #[test]
    fn without_a_pause_every_set_hotkey_registers() {
        let mut hk = Hotkeys::default();
        hk.replay = String::new();
        hk.print_screen_takeover = true;
        let wanted: Vec<Action> = to_register(&Action::active(&crate::settings::Settings::default()), &hk, false).into_iter().map(|(a, _)| a).collect();
        assert_eq!(wanted, [Action::Dictation, Action::Capture, Action::Record, Action::Clipboard]);
        assert_eq!(to_register(&Action::active(&crate::settings::Settings::default()), &hk, false)[1].1, hk.capture);
        assert!(print_screen_wanted(&hk, false));
        hk.print_screen_takeover = false;
        assert!(!print_screen_wanted(&hk, false));
    }

    /// S11: a pause turns every hotkey off, PrintScreen included.
    #[test]
    fn a_pause_turns_every_hotkey_off_printscreen_included() {
        let mut hk = Hotkeys::default();
        hk.print_screen_takeover = true;
        assert!(to_register(&Action::active(&crate::settings::Settings::default()), &hk, true).is_empty());
        assert!(!print_screen_wanted(&hk, true));
    }

    // ----------------------------------------------------- start-up retries ----

    fn taken() -> Invalid {
        invalid("in_use", "Otra app ya usa ese atajo.")
    }

    fn bad() -> Invalid {
        invalid("invalid", "Esa combinación no es válida.")
    }

    fn failed_entry(action: Action, reason: &'static str) -> FailedHotkey {
        FailedHotkey { action, reason }
    }

    /// S8: about 3 s, 15 s and 60 s after start, counted from the start.
    #[test]
    fn the_schedule_retries_at_3_15_and_60_seconds_after_start() {
        let gaps = retry_gaps();
        assert_eq!(gaps, [Duration::from_secs(3), Duration::from_secs(12), Duration::from_secs(45)]);
        let marks: Vec<u64> = gaps.iter().scan(0, |t, g| { *t += g.as_secs(); Some(*t) }).collect();
        assert_eq!(marks, [3, 15, 60]);
    }

    #[test]
    fn only_a_taken_failure_starts_the_retries() {
        assert!(retries_startup_failures(&[(Action::Capture, taken())]));
        assert!(retries_startup_failures(&[(Action::Capture, bad()), (Action::Record, taken())]));
        assert!(!retries_startup_failures(&[(Action::Capture, bad())]));
        assert!(!retries_startup_failures(&[]));
    }

    #[test]
    fn a_retry_tries_only_taken_wanted_unregistered_hotkeys() {
        let failed = [
            failed_entry(Action::Dictation, "taken"),
            failed_entry(Action::Capture, "invalid"),
            failed_entry(Action::Record, "taken"),
            failed_entry(Action::Clipboard, "taken"),
            failed_entry(Action::Replay, "taken"),
        ];
        // Record is no longer wanted (cleared), Clipboard is already registered.
        let wanted = vec![
            (Action::Dictation, "Ctrl+Alt+KeyD".to_string()),
            (Action::Capture, "Ctrl+Alt+KeyC".to_string()),
            (Action::Clipboard, "Ctrl+Alt+KeyV".to_string()),
            (Action::Replay, "Ctrl+Alt+KeyR".to_string()),
        ];
        let got = retry_candidates(&failed, &wanted, &[Action::Clipboard]);
        assert_eq!(got, [(Action::Dictation, "Ctrl+Alt+KeyD".to_string()), (Action::Replay, "Ctrl+Alt+KeyR".to_string())]);
    }

    #[test]
    fn nothing_is_retried_when_nothing_is_wanted() {
        let failed = [failed_entry(Action::Dictation, "taken")];
        // A pause or a suspension leaves the wanted list empty.
        assert!(retry_candidates(&failed, &[], &[]).is_empty());
        assert!(retry_candidates(&[], &[(Action::Dictation, "Ctrl+Alt+KeyD".into())], &[]).is_empty());
    }

    #[test]
    fn the_failed_list_reads_back_as_the_startup_errors() {
        let errors = errors_from_failed(&[failed_entry(Action::Dictation, "taken"), failed_entry(Action::Capture, "invalid")]);
        assert_eq!(errors.iter().map(|(a, e)| (*a, failure_reason(e))).collect::<Vec<_>>(), [(Action::Dictation, "taken"), (Action::Capture, "invalid")]);
    }

    #[test]
    fn the_retries_end_early_when_nothing_taken_is_left() {
        assert!(keeps_retrying(&[(Action::Capture, taken())]));
        assert!(keeps_retrying(&[(Action::Capture, bad()), (Action::Record, taken())]));
        assert!(!keeps_retrying(&[(Action::Capture, bad())]));
        assert!(!keeps_retrying(&[]));
    }

    #[test]
    fn a_recovered_hotkey_is_announced_with_its_name_or_a_count() {
        assert_eq!(recovered_notice(&[]), None);
        assert_eq!(recovered_notice(&[Action::Dictation]).as_deref(), Some("El atajo de dictado ya funciona."));
        assert_eq!(recovered_notice(&[Action::Capture, Action::Record]).as_deref(), Some("2 atajos ya funcionan."));
        assert_eq!(recovered_notice(&[Action::Capture, Action::Record, Action::Replay]).as_deref(), Some("3 atajos ya funcionan."));
    }

    #[test]
    fn the_first_retry_shows_the_startup_notice_for_what_still_fails() {
        let still = [(Action::Record, taken())];
        // Recovered ones are not announced: the notice never named them.
        assert_eq!(retry_toast(0, &still, &[Action::Dictation]), Some(RetryToast::Error(startup_notice(&still).unwrap())));
        assert_eq!(
            retry_toast(0, &still, &[]),
            Some(RetryToast::Error("El atajo de grabación de pantalla no se activó: otra app ya lo usa. Cambialo en Configuración.".into()))
        );
    }

    #[test]
    fn the_first_retry_stays_quiet_when_it_fixed_everything() {
        assert_eq!(retry_toast(0, &[], &[Action::Dictation]), None);
        assert_eq!(retry_toast(0, &[], &[]), None);
    }

    #[test]
    fn a_later_retry_announces_only_what_came_back() {
        let still = [(Action::Record, taken())];
        assert_eq!(retry_toast(1, &still, &[]), None);
        assert_eq!(retry_toast(1, &still, &[Action::Dictation]), Some(RetryToast::Success("El atajo de dictado ya funciona.".into())));
        assert_eq!(retry_toast(2, &[], &[Action::Capture, Action::Clipboard]), Some(RetryToast::Success("2 atajos ya funcionan.".into())));
    }

    /// A toast shows two lines (about 90 characters): the new texts fit.
    #[test]
    fn the_recovered_texts_fit_a_two_line_toast() {
        for text in [recovered_notice(&[Action::Replay]).unwrap_or_default(), recovered_notice(&[Action::Capture, Action::Record]).unwrap_or_default()] {
            assert!(text.chars().count() <= 90, "{text}");
        }
    }

    /// The page listens for this exact name (`HOTKEYS_STATUS_EVENT` in
    /// `src/shared/api.ts`).
    #[test]
    fn the_status_event_keeps_the_name_the_page_listens_for() {
        assert_eq!(EVENT_STATUS, "hotkeys:status");
    }

    /// Two actions may hold one combination (an optional hotkey over a base
    /// one): each is judged on its own, the system refuses the second.
    #[test]
    fn two_actions_with_one_combination_are_each_judged_on_their_own() {
        let failed = [failed_entry(Action::Capture, "taken"), failed_entry(Action::Record, "taken")];
        let wanted = vec![(Action::Capture, "Ctrl+Alt+KeyC".to_string()), (Action::Record, "Ctrl+Alt+KeyC".to_string())];
        assert_eq!(retry_candidates(&failed, &wanted, &[Action::Capture]), [(Action::Record, "Ctrl+Alt+KeyC".to_string())]);
    }

    /// The loop reads the stored list back before it decides to go on.
    #[test]
    fn a_taken_failure_read_back_from_the_list_keeps_the_retries_going() {
        assert!(keeps_retrying(&errors_from_failed(&[failed_entry(Action::Record, "taken")])));
        assert!(!keeps_retrying(&errors_from_failed(&[failed_entry(Action::Record, "invalid")])));
    }

    #[test]
    fn garbage_is_invalid() {
        assert_eq!(check(Action::Record, "Ctrl+Nope", &Hotkeys::default()).unwrap_err().code, "invalid");
    }
}
