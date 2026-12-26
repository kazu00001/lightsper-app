//! Dictation sessions: one at a time, either from the floating folder
//! (hotkey, smart paste) or from the recorder window (no paste).
//!
//! Hotkey path (S0): read the foreground window → ask the audio thread to
//! open/resume the stream → emit state → show the prewarmed folder → wait for
//! the stream. No disk or network before the folder is visible; Groq
//! prewarm, UIA focus capture and everything else happen after.
//!
//! While recording, a session thread drains the mic every 50 ms, resamples
//! to 16 kHz, emits the level (20 Hz) and, with "Transcribir mientras
//! grabás", sends 20–45 s chunks cut at pauses to the engine in the
//! background. Stopping only uploads the tail.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter};

use super::dict::{self, DictRule};
use super::autostop::AutoStop;
use super::dsp::{self, ChunkCfg, Resampler, RATE};
use super::state::{self, Clock, Cmd, Phase};
use super::{capture, decode, edit, groq, local, paste, polish, store, voice, window};
use crate::error::{AppError, AppResult};
use crate::settings::Transcription;
use crate::status;

/// Longest dictation; it stops and transcribes by itself after this.
const MAX_SECS: usize = 60 * 60;
const PROMPT_MAX: usize = groq::PROMPT_MAX_CHARS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Recorder,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationState {
    pub phase: Phase,
    pub elapsed_ms: u64,
    pub muted: bool,
    /// The microphone is delivering: from here on nothing said is lost.
    pub mic_open: bool,
    pub text: Option<String>,
    pub error: Option<AppError>,
    pub session_id: Option<String>,
}

enum Ctl {
    Stop { transcribe: bool },
    /// `keep`: a long recording was discarded; save its audio so it can be
    /// brought back ("Deshacer").
    Cancel { keep: bool },
    /// The sound-effect hotkey went down (`true`) or up.
    Sound { down: bool },
}

/// Recordings at least this long keep their audio when discarded.
const KEEP_DISCARDED_AFTER: Duration = Duration::from_secs(10);
/// A recording this long that carries no sound at all means a dead mic.
const SILENT_MIN_SECS: f32 = 1.5;
const SILENT_PEAK: f32 = 0.001;
/// How often the audio recorded so far is appended to disk.
const DISK_FLUSH_EVERY: Duration = Duration::from_secs(1);

/// Sessions whose audio is still being saved after a discard.
static SAVING: Lazy<Mutex<std::collections::HashSet<String>>> = Lazy::new(|| Mutex::new(std::collections::HashSet::new()));

fn keeps_discarded(elapsed: Duration) -> bool {
    elapsed >= KEEP_DISCARDED_AFTER
}

/// Whether a cancelled session keeps its audio and offers to undo: a long
/// hotkey dictation, never the instruction of a voice edit (undoing it would
/// paste the instruction over the selection).
fn keeps_cancelled(kind: Kind, editing: bool, elapsed: Duration) -> bool {
    kind == Kind::Folder && !editing && keeps_discarded(elapsed)
}

/// Whether a session that failed shows the folder's error with its retry: a
/// voice edit never does, its end is a toast.
fn fails_in_the_folder(editing: bool) -> bool {
    !editing
}

fn discarded_message(secs: u64) -> String {
    format!("Descartaste la grabación de {}:{:02}.", secs / 60, secs % 60)
}

/// The whole recording is (almost) digital silence: muted or dead microphone.
fn is_silent_recording(pcm: &[f32]) -> bool {
    pcm.len() as f32 >= SILENT_MIN_SECS * RATE as f32 && dsp::peak(pcm) < SILENT_PEAK
}

fn mic_silent_error() -> AppError {
    AppError::new("mic_silent", "Tu micrófono no envió sonido. ¿Está silenciado?")
}

/// The silence that ends a dictation by itself ("Cortar solo al dejar de
/// hablar"), in seconds; `None` when this dictation never does. Only the two
/// hotkey dictations (the folder) use it, and never while hold to talk is on,
/// where releasing the key is the way to end.
fn auto_stop_after(kind: Kind, hold_to_talk: bool, secs: f64) -> Option<f64> {
    (kind == Kind::Folder && !hold_to_talk && secs > 0.0).then_some(secs)
}

/// Audio is being taken for session `gen`: not paused, not muted (a muted
/// stream reads as silence, which is not the user having stopped), not over.
fn takes_audio(gen: u64) -> bool {
    let s = S.lock();
    s.gen == gen && s.phase == Phase::Recording && !s.muted
}

type Waiter = tokio::sync::oneshot::Sender<AppResult<Option<String>>>;

struct Inner {
    phase: Phase,
    kind: Kind,
    /// The window a recorder session was started from.
    owner: Option<String>,
    clock: Clock,
    muted: bool,
    mic_open: bool,
    /// When the hotkey started this session, until the page says it painted.
    unpainted: Option<Instant>,
    session_id: Option<String>,
    text: Option<String>,
    error: Option<AppError>,
    gen: u64,
    ctl: Option<mpsc::Sender<Ctl>>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    target: Option<paste::Target>,
    waiter: Option<Waiter>,
    /// The user is reading the bubble: do not auto-hide.
    held: bool,
    /// Counts the auto-hide timers: only the latest one closes the folder.
    hide_seq: u64,
    /// "Dictar y enviar": press Enter after the paste.
    send: bool,
    /// "Editar con la voz": what this session's dictation rewrites.
    editing: Option<Editing>,
    /// Sound-effect clips of the dictation being delivered, pasted before
    /// its text.
    sound_files: Vec<std::path::PathBuf>,
}

/// The selection a voice edit rewrites, and the window it was copied from.
struct Editing {
    selection: String,
    hwnd: isize,
}

static S: Lazy<Mutex<Inner>> = Lazy::new(|| {
    Mutex::new(Inner {
        phase: Phase::Idle,
        kind: Kind::Folder,
        owner: None,
        clock: Clock::default(),
        muted: false,
        mic_open: false,
        unpainted: None,
        session_id: None,
        text: None,
        error: None,
        gen: 0,
        ctl: None,
        task: None,
        target: None,
        waiter: None,
        held: false,
        hide_seq: 0,
        send: false,
        editing: None,
        sound_files: Vec::new(),
    })
});

static DICT: Mutex<Option<Vec<DictRule>>> = Mutex::new(None);

fn snapshot(s: &Inner) -> DictationState {
    DictationState {
        phase: s.phase,
        elapsed_ms: s.clock.elapsed(Instant::now()).as_millis() as u64,
        muted: s.muted,
        mic_open: s.mic_open,
        text: s.text.clone(),
        error: s.error.clone(),
        session_id: s.session_id.clone(),
    }
}

pub fn current() -> DictationState {
    snapshot(&S.lock())
}

pub fn current_kind() -> Kind {
    S.lock().kind
}

pub fn is_busy() -> bool {
    S.lock().phase.busy()
}

fn publish(app: &AppHandle) {
    emit_state(app);
    sync_status(app);
}

/// Send the session state to its window.
fn emit_state(app: &AppHandle) {
    let (st, kind) = {
        let s = S.lock();
        (snapshot(&s), s.kind)
    };
    match kind {
        Kind::Folder => {
            let _ = app.emit("dictation:state", &st);
        }
        Kind::Recorder => {
            let _ = app.emit_to(window::RECORDER, "dictation:recorder-state", &st);
        }
    }
}

/// Bring the app status (tray icon and tooltip) in line with the current
/// phase. The tray update blocks on a main-thread round trip, so the hot
/// paths run it after showing the folder or delivering the text.
fn sync_status(app: &AppHandle) {
    let phase = S.lock().phase;
    status::set_dictation(
        app,
        match phase {
            Phase::Recording => status::Dictation::Recording,
            Phase::Paused => status::Dictation::Paused,
            Phase::Transcribing => status::Dictation::Transcribing,
            _ => status::Dictation::Idle,
        },
    );
}

// --------------------------------------------------------- dictionary ----

pub fn dict_rules(app: &AppHandle) -> Vec<DictRule> {
    if let Some(r) = DICT.lock().clone() {
        return r;
    }
    let r = store::dict_list(&crate::db::conn(app), "").unwrap_or_default();
    *DICT.lock() = Some(r.clone());
    r
}

pub fn dict_changed() {
    *DICT.lock() = None;
}

fn vocab(app: &AppHandle) -> Option<String> {
    dict::rules_prompt(&dict_rules(app), 300)
}

fn no_speech() -> AppError {
    AppError::new("no_speech", "No escuchamos nada. Revisá el micrófono y probá de nuevo.")
}

fn finish_text(app: &AppHandle, raw: &str) -> AppResult<String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err(no_speech());
    }
    Ok(dict::apply_rules(t, &dict_rules(app)))
}

/// "Comandos de voz" shape one dictation in the folder: a recorder
/// transcript keeps "borrar eso" or "nueva línea" as words that were said.
fn voice_commands_for(kind: Kind, voice_commands: bool) -> bool {
    voice_commands && kind == Kind::Folder
}

/// "Pulido con IA" rewrites one dictation in the folder, with the stored
/// style. A recorder transcript, a file and the pending list never use it.
fn ai_polish_for(folder: bool, cfg: &Transcription) -> Option<polish::Style> {
    (folder && cfg.ai_polish).then(|| polish::Style::from_setting(&cfg.ai_polish_style))
}

/// The last step of a dictation's text, after the dictionary, the end
/// cleanup and "Comandos de voz": the AI polish, when it applies. It never
/// fails: without a reply the text goes on as it was.
async fn polished(text: String, style: Option<polish::Style>) -> String {
    match style {
        Some(s) => polish::polish(text, s).await,
        None => text,
    }
}

/// A dictation's text after the dictionary: with "Comandos de voz" on, the
/// spoken commands are applied. Nothing left (everything was deleted with
/// "borrar eso") is like nothing heard.
fn dictation_text(text: String, voice_commands: bool) -> AppResult<String> {
    if !voice_commands {
        return Ok(text);
    }
    let t = voice::apply(&text);
    if t.trim().is_empty() {
        Err(no_speech())
    } else {
        Ok(t)
    }
}

/// The end of one dictation in the folder, whose text is pasted, without
/// what the model invents on the silence that closes it. A recorder
/// transcript keeps the words as they came. Nothing left of a text that had
/// something (the dictation was only an invented phrase) is like nothing
/// heard.
fn clean_end(text: String, folder: bool) -> AppResult<String> {
    if !folder {
        return Ok(text);
    }
    let t = dict::strip_trailing_hallucination(&text);
    if t.is_empty() && !text.is_empty() {
        Err(no_speech())
    } else {
        Ok(t)
    }
}

// -------------------------------------------------------------- engine ----

fn engine_ready(app: &AppHandle, cfg: &Transcription) -> AppResult<()> {
    if cfg.engine == "local" {
        local::ensure_ready(app, &cfg.local_model)?;
    } else if crate::secrets::groq_key().is_none() {
        return Err(groq::missing_key());
    }
    Ok(())
}

/// One chunk: optional silence trimming, skip when there is no speech.
/// `before`: the audio just before this chunk in the same dictation (empty
/// for the first chunk), used only to keep a very short chunk in its language.
async fn transcribe_chunk(app: &AppHandle, samples: Vec<f32>, before: &[f32], cfg: &Transcription, prompt: Option<String>) -> AppResult<String> {
    let trim = cfg.trim_silence;
    // `source`: the untrimmed audio and the frames kept of it.
    let (audio, source) = tokio::task::spawn_blocking(move || {
        if trim {
            let keep = dsp::kept_frames(&samples);
            (dsp::pick(&samples, 0, &keep), Some((samples, keep)))
        } else if dsp::has_speech(&samples) {
            (samples, None)
        } else {
            (Vec::new(), None)
        }
    })
    .await
    .map_err(AppError::internal)?;
    if audio.is_empty() {
        return Ok(String::new());
    }
    let text = if cfg.engine == "local" {
        if !before.is_empty() && audio.len() <= super::lsmodel::SHORT_PIECE {
            local::transcribe_after(app, before, &audio, &cfg.language, prompt.as_deref()).await?
        } else {
            local::transcribe(app, &audio, &cfg.language, prompt.as_deref()).await?
        }
    } else {
        let source = source.as_ref().map(|(raw, keep)| (&raw[..], &keep[..]));
        groq::transcribe(&audio, source, &cfg.groq_model, &cfg.language, prompt.as_deref()).await?
    };
    let text = dict::strip_hallucination(&text);
    Ok(if invented(&text, &audio) { String::new() } else { text })
}

/// Whether `text` is one of the closers Whisper invents, heard in audio where
/// nobody spoke (no vowel in it).
fn invented(text: &str, audio: &[f32]) -> bool {
    dict::lone_closer(text).is_some() && dsp::voiced_frames(audio) < 3
}

/// How much of the phrase before goes with a piece that is heard again.
const HEARD_AGAIN: usize = 6 * RATE as usize;

/// The end of what was said in `previous`, without its silences: a pause
/// before a piece tells the model nothing.
fn end_of_speech(previous: &[f32]) -> Vec<f32> {
    let mut said = dsp::pick(previous, 0, &dsp::kept_frames(previous));
    if said.is_empty() {
        said = previous.to_vec();
    }
    said.split_off(said.len().saturating_sub(HEARD_AGAIN))
}

/// Whole buffer, split into ≤10 min pieces at pauses (files, retries).
pub async fn transcribe_all(app: &AppHandle, pcm: &[f32], cfg: &Transcription) -> AppResult<String> {
    let vocab = vocab(app);
    let mut texts: Vec<String> = Vec::new();
    for r in dsp::split_all(pcm, ChunkCfg::FILE) {
        let prompt = dict::build_prompt(vocab.as_deref(), &texts.join(" "), PROMPT_MAX);
        let t = transcribe_chunk(app, pcm[r].to_vec(), &[], cfg, prompt).await?;
        if !t.is_empty() {
            texts.push(t);
        }
    }
    Ok(texts.join(" "))
}

/// The pieces of a dictation in the order they were said, until each one has
/// its text. A piece that fails stays in front with the ones after it, so a
/// short network cut costs another try and not the whole dictation.
struct Backlog {
    waiting: VecDeque<Vec<f32>>,
    texts: Vec<String>,
    /// Lightsper Model's short pieces, joined with `lsmodel::join`.
    pieces: bool,
    /// The end of the previous piece, in memory only while this dictation lasts.
    before: Vec<f32>,
    /// The previous piece with words, for the other engines: see `drain`.
    previous: Vec<f32>,
}

impl Backlog {
    fn new(pieces: bool) -> Self {
        Self { waiting: VecDeque::new(), texts: Vec::new(), pieces, before: Vec::new(), previous: Vec::new() }
    }

    /// Transcribe what is waiting, in order, up to the first failure.
    /// `hear(audio, before, said)`: `said` is the text so far.
    ///
    /// The rest left at the stop can be a moment of air, where Whisper hears
    /// "¡Gracias!". It does not when the phrase before is there too, so a
    /// piece that is only such a closer is heard again with it, and dropped
    /// unless the closer is still there.
    async fn drain<F, R>(&mut self, mut hear: F) -> AppResult<()>
    where
        F: FnMut(Vec<f32>, Vec<f32>, String) -> R,
        R: std::future::Future<Output = AppResult<String>>,
    {
        while let Some(audio) = self.waiting.front() {
            let said = self.texts.join(" ");
            let mut text = hear(audio.clone(), self.before.clone(), said.clone()).await?;
            if let Some(word) = dict::lone_closer(&text).filter(|_| !self.previous.is_empty()) {
                let both = [end_of_speech(&self.previous), audio.clone()].concat();
                if let Ok(again) = hear(both, Vec::new(), String::new()).await {
                    if dict::times_at_end(&again, &word) <= dict::times_at_end(&said, &word) {
                        log::info!("dictation: a closer nobody said was dropped");
                        text.clear();
                    }
                }
            }
            let audio = self.waiting.pop_front().unwrap_or_default();
            if self.pieces {
                self.before = audio[audio.len().saturating_sub(super::lsmodel::CONTEXT)..].to_vec();
            }
            if !text.is_empty() {
                self.texts.push(text);
                if !self.pieces {
                    self.previous = audio;
                }
            }
        }
        Ok(())
    }

    fn text(&self) -> String {
        if self.pieces {
            super::lsmodel::join(&self.texts, &super::learn::is_common)
        } else {
            self.texts.join(" ")
        }
    }
}

/// Sequential background transcriber for streamed chunks.
struct Uploader {
    tx: tokio::sync::mpsc::UnboundedSender<Up>,
    handle: tauri::async_runtime::JoinHandle<()>,
}

enum Up {
    Chunk(Vec<f32>),
    Finish(Vec<f32>, tokio::sync::oneshot::Sender<AppResult<String>>),
}

/// Transcribes each chunk as it comes and answers the `Finish` with the whole
/// text. What failed is tried again with the next chunk and at the end.
async fn run_uploader<F, R>(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Up>, mut backlog: Backlog, mut hear: F)
where
    F: FnMut(Vec<f32>, Vec<f32>, String) -> R,
    R: std::future::Future<Output = AppResult<String>>,
{
    while let Some(m) = rx.recv().await {
        let reply = match m {
            Up::Chunk(c) => {
                backlog.waiting.push_back(c);
                None
            }
            Up::Finish(c, r) => {
                backlog.waiting.push_back(c);
                Some(r)
            }
        };
        let res = backlog.drain(&mut hear).await;
        if let Some(r) = reply {
            let _ = r.send(res.map(|()| backlog.text()));
            return;
        }
        let Err(e) = res else { continue };
        log::warn!("dictation: a piece failed ({}), {} waiting for another try", e.code, backlog.waiting.len());
        // The user stopped while that try was failing: say so now instead of
        // making them wait for one more.
        while let Ok(m) = rx.try_recv() {
            match m {
                Up::Chunk(c) => backlog.waiting.push_back(c),
                Up::Finish(_, r) => {
                    let _ = r.send(Err(e));
                    return;
                }
            }
        }
    }
}

impl Uploader {
    /// `pieces`: Lightsper Model's short pieces, joined with `lsmodel::join`.
    fn spawn(app: AppHandle, cfg: Transcription, pieces: bool) -> Self {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Up>();
        let handle = tauri::async_runtime::spawn(async move {
            let vocab = vocab(&app);
            let hear = |audio: Vec<f32>, before: Vec<f32>, said: String| {
                let (app, cfg) = (&app, &cfg);
                let prompt = dict::build_prompt(vocab.as_deref(), &said, PROMPT_MAX);
                async move { transcribe_chunk(app, audio, &before, cfg, prompt).await }
            };
            run_uploader(&mut rx, Backlog::new(pieces), hear).await;
        });
        Self { tx, handle }
    }

    fn push(&self, chunk: Vec<f32>) {
        let _ = self.tx.send(Up::Chunk(chunk));
    }

    async fn finish(self, tail: Vec<f32>) -> AppResult<String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.tx.send(Up::Finish(tail, tx));
        rx.await.unwrap_or_else(|_| Err(AppError::internal("uploader stopped")))
    }

    fn abort(self) {
        self.handle.abort();
    }
}

/// Dropping the uploader stops its task. A dropped JoinHandle only detaches
/// it, so a discarded dictation (its finalize task cancelled) would keep
/// sending the queued audio and hold the local model. `finish` keeps `self`
/// until the reply arrives, and the task returns right after sending it.
impl Drop for Uploader {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

// ------------------------------------------------------------ lifecycle ----

fn mic_error(detail: impl std::fmt::Display) -> AppError {
    AppError::new(
        "mic_unavailable",
        "No se pudo usar el micrófono. Conectá uno o elegí otro en Configuración › Transcripción.",
    )
    .with_detail(detail.to_string())
}

fn busy_error(phase: Phase) -> AppError {
    match phase {
        Phase::Transcribing => AppError::new("busy_transcribing", "Esperá a que termine la transcripción."),
        _ => AppError::new("busy_recording", "Ya hay una grabación en curso."),
    }
}

/// Start a session. Blocking (waits for the mic stream): call from a
/// worker thread, never the main thread.
/// `owner`: the window that asked, for a recording that ends with it.
pub fn start(app: &AppHandle, kind: Kind, owner: &str) -> AppResult<()> {
    let gen = start_with(app, kind, false, None, Some(owner.to_string()))?;
    let s = S.lock();
    if s.gen != gen {
        return Ok(());
    }
    start_reply(kind, s.phase, s.error.as_ref())
}

/// What `start` answers once the session began. A recorder start that ended
/// in an error (the microphone did not open) says why: the recorder window
/// and the microphone test show it. The folder answers Ok, its bubble
/// already shows the error.
fn start_reply(kind: Kind, phase: Phase, error: Option<&AppError>) -> AppResult<()> {
    match (kind, phase, error) {
        (Kind::Recorder, Phase::Error, Some(e)) => Err(e.clone()),
        _ => Ok(()),
    }
}

/// `start`, returning the new session's generation. `send`: "Dictar y
/// enviar" (press Enter after the paste). `editing`: "Editar con la voz"
/// (the dictation is the instruction for that selection).
fn start_with(app: &AppHandle, kind: Kind, send: bool, editing: Option<Editing>, owner: Option<String>) -> AppResult<u64> {
    // An update is replacing the app: starting now would be cut off mid-way.
    crate::busy::ensure_not_installing()?;
    let t0 = Instant::now();
    let cfg = crate::settings::get(app).transcription;
    let sid = uuid::Uuid::new_v4().to_string();
    let (gen, target, ctl_rx) = {
        let mut s = S.lock();
        let next = state::next(s.phase, Cmd::Start).ok_or_else(|| busy_error(s.phase))?;
        if let Some(t) = s.target.take() {
            paste::forget(&t);
        }
        s.gen += 1;
        s.phase = next;
        s.kind = kind;
        s.owner = owner;
        s.clock = Clock::started(t0);
        s.muted = false;
        s.mic_open = capture::is_live();
        s.unpainted = Some(t0);
        s.session_id = Some(sid.clone());
        s.text = None;
        s.error = None;
        s.held = false;
        s.send = send && kind == Kind::Folder;
        s.editing = editing.filter(|_| kind == Kind::Folder);
        s.waiter = None;
        s.task = None;
        s.target = if kind == Kind::Folder { paste::Target::foreground(s.gen) } else { None };
        let (tx, rx) = mpsc::channel();
        s.ctl = Some(tx);
        (s.gen, s.target.clone(), rx)
    };
    // The recorder can record without an engine ("Guardar sin transcribir").
    let preflight = if kind == Kind::Folder { engine_ready(app, &cfg) } else { Ok(()) };
    let open = preflight.is_ok().then(|| capture::begin(gen, cfg.mic_device.clone()));
    emit_state(app);
    if kind == Kind::Folder {
        window::show_folder(app);
        log::info!("latency: dictation hotkey->folder visible {}ms", t0.elapsed().as_millis());
    }
    sync_status(app);
    if let Err(e) = preflight {
        fail(app, gen, e);
        return Ok(gen);
    }
    let rate = match open.expect("begin").recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(rate)) => rate,
        Ok(Err(e)) => {
            capture::end(gen);
            fail(app, gen, mic_error(e));
            return Ok(gen);
        }
        Err(_) => {
            capture::end(gen);
            fail(app, gen, mic_error("el micrófono no respondió"));
            return Ok(gen);
        }
    };
    log::info!("latency: dictation hotkey->stream open {}ms", t0.elapsed().as_millis());
    let opened = {
        let mut s = S.lock();
        s.gen == gen && !std::mem::replace(&mut s.mic_open, true)
    };
    if opened {
        // The page waited for this to play its "talk now" sound.
        emit_state(app);
    }
    if let Some(missing) = capture::take_fallback_notice() {
        log::warn!("dictation: chosen mic '{missing}' not found, using the default");
        crate::toast::show(app, "No encontramos el micrófono elegido: usamos el predeterminado.", crate::toast::Kind::Info);
    }
    let app2 = app.clone();
    let cfg2 = cfg.clone();
    let spawned = std::thread::Builder::new()
        .name("ct-dictation".into())
        .spawn(move || session_thread(app2, gen, sid, kind, rate, t0, cfg2, ctl_rx));
    if let Err(e) = spawned {
        capture::end(gen);
        fail(app, gen, AppError::internal(e));
        return Ok(gen);
    }
    if cfg.engine != "local" {
        crate::net::prewarm(groq::PREWARM_URL);
        groq::prewarm_encoder();
    } else {
        local::prewarm_model(app);
    }
    if let Some(t) = target {
        paste::remember_focus(&t);
    }
    Ok(gen)
}

#[allow(clippy::too_many_arguments)]
fn session_thread(app: AppHandle, gen: u64, sid: String, kind: Kind, rate: u32, t0: Instant, cfg: Transcription, rx: mpsc::Receiver<Ctl>) {
    let mut rs = Resampler::new(rate, RATE);
    let mut pcm: Vec<f32> = Vec::with_capacity(RATE as usize * 60);
    let mut cut = 0usize;
    // Lightsper Model cuts at every pause (see ChunkCfg::LOCAL_STREAM), so
    // stopping leaves only the last phrase to transcribe; Groq keeps 20–45 s.
    let pieces = cfg.engine == "local" && super::lsmodel::is_usable(&app);
    let (plan_every, chunk_cfg) = if pieces {
        (Duration::from_millis(300), ChunkCfg::LOCAL_STREAM)
    } else {
        (Duration::from_secs(1), ChunkCfg::STREAM)
    };
    let mut uploader = cfg.stream_chunks.then(|| Uploader::spawn(app.clone(), cfg.clone(), pieces));
    groq::forget_stream();
    let mut prep = Streamer::new(cfg.engine != "local" && cfg.trim_silence);
    let mut logged = false;
    let mut logged_signal = false;
    let mut auto_stopped = false;
    let mut last_plan = Instant::now();
    let mut last_level = -1.0f32;
    // Liviano: the indicator draws no live level, so none is sent.
    let quiet = kind == Kind::Folder && crate::settings::get(&app).appearance.is_light();
    let mut auto_stop = auto_stop_after(kind, cfg.hold_to_talk, cfg.auto_stop_secs).map(AutoStop::new);
    let mut last_reading = Instant::now();
    let mut stall = capture::StallWatch::default();
    let mut disk = DiskCopy::new(&app, &sid);
    let (label, event) = match kind {
        Kind::Folder => (window::FOLDER, "dictation:level"),
        Kind::Recorder => (window::RECORDER, "dictation:recorder-level"),
    };
    // "Mantener apretado para hablar": double Escape discards, while recording.
    let _esc = (kind == Kind::Folder && cfg.hold_to_talk).then(|| EscGuard::install(&app, gen));
    let mut sounds = super::sounds::SoundTake::new(rate);
    loop {
        let msg = rx.recv_timeout(Duration::from_millis(50));
        if take_block(gen, &mut sounds, &mut rs, &mut pcm) {
            let _ = app.emit_to(label, "dictation:sound", false);
        }
        match msg {
            Ok(Ctl::Stop { transcribe }) => {
                groq::stream_seal();
                capture::end(gen);
                take_block(gen, &mut sounds, &mut rs, &mut pcm);
                if sounds.holding() {
                    if let Some(tap) = sounds.end() {
                        rs.process(&tap, &mut pcm);
                    }
                    let _ = app.emit_to(label, "dictation:sound", false);
                }
                let _ = app.emit_to(label, event, 0.0f32);
                disk.close();
                let up = uploader.take();
                let app2 = app.clone();
                let handle = tauri::async_runtime::spawn(async move { finalize(app2, gen, sid, kind, pcm, cut, up, cfg, transcribe, sounds).await });
                let mut s = S.lock();
                if s.gen == gen {
                    s.task = Some(handle);
                }
                return;
            }
            Ok(Ctl::Cancel { keep }) => {
                if sounds.holding() {
                    let _ = app.emit_to(label, "dictation:sound", false);
                }
                capture::end(gen);
                rs.process(&capture::drain(gen), &mut pcm);
                if let Some(u) = uploader.take() {
                    u.abort();
                }
                groq::forget_stream();
                disk.close();
                if keep {
                    if let Err(e) = save_session(&app, &sid, &pcm, "saved") {
                        log::warn!("dictation: could not keep the discarded audio: {e}");
                    }
                    SAVING.lock().remove(&sid);
                } else {
                    disk.discard();
                }
                let _ = app.emit_to(label, event, 0.0f32);
                return;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if sounds.holding() {
                    let _ = app.emit_to(label, "dictation:sound", false);
                }
                capture::end(gen);
                let _ = capture::drain(gen);
                if let Some(u) = uploader.take() {
                    u.abort();
                }
                groq::forget_stream();
                disk.close();
                disk.discard();
                let _ = app.emit_to(label, event, 0.0f32);
                return;
            }
            Ok(Ctl::Sound { down: true }) => {
                sounds.begin(pcm.len());
                let _ = app.emit_to(label, "dictation:sound", true);
            }
            Ok(Ctl::Sound { down: false }) => {
                if let Some(tap) = sounds.end() {
                    rs.process(&tap, &mut pcm);
                }
                let _ = app.emit_to(label, "dictation:sound", false);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        disk.flush(&pcm);
        if !logged {
            if let Some(t) = capture::first_sample_at() {
                log::info!("latency: dictation hotkey->listening {}ms", t.saturating_duration_since(t0).as_millis());
                logged = true;
            }
        }
        if !logged_signal {
            if let Some(t) = capture::first_signal_at() {
                log::info!("latency: dictation hotkey->first non-zero audio {}ms", t.saturating_duration_since(t0).as_millis());
                logged_signal = true;
            }
        }
        let lvl = dsp::level_from_peak(capture::take_peak());
        let since_reading = last_reading.elapsed().as_secs_f64();
        last_reading = Instant::now();
        if !quiet && ((lvl - last_level).abs() > 0.015 || (lvl == 0.0 && last_level != 0.0)) {
            let _ = app.emit_to(label, event, lvl);
            last_level = lvl;
        }
        if !auto_stopped {
            if let Some(err) = capture::stream_error().or_else(|| stall.feed(capture::last_callback_at(), Duration::from_secs_f64(since_reading))) {
                auto_stopped = true;
                log::warn!("dictation: mic lost ({err}), transcribing what was recorded");
                crate::toast::error(&app, "Se desconectó el micrófono. Transcribimos lo grabado.");
                stop(&app, true);
            } else if pcm.len() >= MAX_SECS * RATE as usize {
                auto_stopped = true;
                crate::toast::show(&app, "Llegaste a 60 minutos: transcribiendo.", crate::toast::Kind::Info);
                stop(&app, true);
            } else if let Some(det) = auto_stop.as_mut() {
                // The user stopped talking: end exactly as a second press of
                // the hotkey does (the text is pasted, and "Dictar y enviar"
                // presses Enter), with no toast.
                if !takes_audio(gen) {
                    det.pause();
                } else if det.feed(lvl, since_reading) {
                    auto_stopped = true;
                    stop(&app, true);
                }
            }
        }
        if let Some(up) = &uploader {
            if last_plan.elapsed() >= plan_every {
                last_plan = Instant::now();
                if let Some(c) = dsp::plan_pause_cut(&pcm, cut, chunk_cfg) {
                    up.push(pcm[cut..c].to_vec());
                    cut = c;
                }
            }
        }
        prep.tick(&pcm, cut);
    }
}

/// The mic audio captured since the last look: into the sound being held,
/// or resampled into the speech. True when a sound just ended by itself
/// (it reached its longest length).
fn take_block(gen: u64, sounds: &mut super::sounds::SoundTake, rs: &mut Resampler, pcm: &mut Vec<f32>) -> bool {
    let holding = sounds.holding();
    let speech = sounds.feed(&capture::drain(gen));
    rs.process(&speech, pcm);
    holding && !sounds.holding()
}

/// Encodes the audio to be sent while the user speaks (see
/// `groq::stream_feed`), a few times a second and off the dictation loop, so
/// the stop only encodes its last few hundred milliseconds. Only for Groq
/// with silence trimming on: the stop sends the trim of the same audio.
struct Streamer {
    on: bool,
    ticket: u64,
    last: Instant,
    busy: Arc<AtomicBool>,
}

impl Streamer {
    const EVERY: Duration = Duration::from_millis(250);
    /// No streaming past this much audio since the last chunk: without
    /// chunk uploads a long dictation would trim and copy it all each tick.
    const MAX_TAIL: usize = 60 * RATE as usize;

    fn new(on: bool) -> Self {
        Self { on, ticket: groq::stream_begin(), last: Instant::now(), busy: Arc::new(AtomicBool::new(false)) }
    }

    fn tick(&mut self, pcm: &[f32], cut: usize) {
        if !self.on || self.last.elapsed() < Self::EVERY || self.busy.load(Ordering::SeqCst) {
            return;
        }
        self.last = Instant::now();
        if pcm.len().saturating_sub(cut) > Self::MAX_TAIL {
            // Encoded at the stop, as before streaming.
            self.on = false;
            groq::forget_stream();
            log::info!("groq: over a minute without a chunk, the upload is encoded at the stop");
            return;
        }
        self.busy.store(true, Ordering::SeqCst);
        let (tail, busy, ticket) = (pcm[cut.min(pcm.len())..].to_vec(), self.busy.clone(), self.ticket);
        let _ = std::thread::Builder::new().name("ct-groq-stream".into()).spawn(move || {
            groq::stream_feed(ticket, &tail);
            busy.store(false, Ordering::SeqCst);
        });
    }
}

/// The recording so far, appended to `sessions/<id>.wav` once a second, so a
/// crash or a power cut keeps what was said (recovered at startup).
struct DiskCopy {
    app: AppHandle,
    sid: String,
    sink: Option<dsp::WavSink>,
    written: usize,
    last: Instant,
    failed: bool,
}

impl DiskCopy {
    fn new(app: &AppHandle, sid: &str) -> Self {
        Self { app: app.clone(), sid: sid.to_string(), sink: None, written: 0, last: Instant::now(), failed: false }
    }

    fn flush(&mut self, pcm: &[f32]) {
        if self.failed || self.last.elapsed() < DISK_FLUSH_EVERY || pcm.len() <= self.written {
            return;
        }
        self.last = Instant::now();
        if let Err(e) = self.write(pcm) {
            log::warn!("dictation: could not write the recording to disk: {e}");
            self.failed = true;
            self.sink = None;
        }
    }

    fn write(&mut self, pcm: &[f32]) -> AppResult<()> {
        if self.sink.is_none() {
            let path = crate::paths::sessions_dir(&self.app).join(format!("{}.wav", self.sid));
            self.sink = Some(dsp::WavSink::create(&path)?);
            store::session_upsert(&crate::db::conn(&self.app), &self.sid, &path, 0, "recording", None)?;
        }
        let sink = self.sink.as_mut().expect("sink");
        sink.append(&pcm[self.written..])?;
        sink.sync_header()?;
        self.written = pcm.len();
        Ok(())
    }

    /// Stop writing (the final save replaces the file).
    fn close(&mut self) {
        self.sink = None;
    }

    /// Forget a recording that was thrown away: its file and row.
    fn discard(&mut self) {
        if self.written == 0 && !self.failed {
            return;
        }
        let path = store::session_delete(&crate::db::conn(&self.app), &self.sid).ok().flatten();
        if let Some(p) = path {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn save_session(app: &AppHandle, sid: &str, pcm: &[f32], status_: &str) -> AppResult<()> {
    if pcm.is_empty() {
        return Ok(());
    }
    let path = crate::paths::sessions_dir(app).join(format!("{sid}.wav"));
    std::fs::write(&path, dsp::wav_bytes(pcm))?;
    let ms = (pcm.len() as u64 * 1000 / RATE as u64) as i64;
    store::session_upsert(&crate::db::conn(app), sid, &path, ms, status_, None)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn finalize(app: AppHandle, gen: u64, sid: String, kind: Kind, pcm: Vec<f32>, cut: usize, uploader: Option<Uploader>, cfg: Transcription, transcribe: bool, sounds: super::sounds::SoundTake) {
    let t0 = Instant::now();
    let duration_ms = (pcm.len() as u64 * 1000 / RATE as u64) as i64;
    let pcm = Arc::new(pcm);
    let mut sound_files = Vec::new();
    // "Editar con la voz": this dictation is the instruction for a selection.
    let selection = {
        let s = S.lock();
        (s.gen == gen).then(|| s.editing.as_ref().map(|e| e.selection.clone())).flatten()
    };
    // Keep the audio (retry on failure) in parallel with the transcription.
    let save = {
        let (app, sid, pcm) = (app.clone(), sid.clone(), pcm.clone());
        let st = if transcribe { "pending" } else { "saved" };
        tokio::task::spawn_blocking(move || save_session(&app, &sid, &pcm, st))
    };
    let result: AppResult<Option<String>> = if !transcribe {
        groq::forget_stream();
        match save.await {
            Ok(Ok(())) => Ok(None),
            Ok(Err(e)) => Err(e),
            Err(e) => Err(AppError::internal(e)),
        }
    } else if !sounds.is_empty() {
        if let Some(u) = uploader {
            u.abort();
        }
        groq::forget_stream();
        let res = around_sounds(&app, &sid, kind, &pcm, &sounds, &cfg).await.map(|(text, files)| {
            sound_files = files;
            Some(text)
        });
        if let Err(e) = save.await.map_err(AppError::internal).and_then(|r| r) {
            log::warn!("dictation: could not keep audio: {e}");
        }
        res
    } else if is_silent_recording(&pcm) {
        if let Some(u) = uploader {
            u.abort();
        }
        groq::forget_stream();
        if let Err(e) = save.await.map_err(AppError::internal).and_then(|r| r) {
            log::warn!("dictation: could not keep audio: {e}");
        }
        Err(mic_silent_error())
    } else {
        let raw = match uploader {
            Some(u) => u.finish(pcm[cut.min(pcm.len())..].to_vec()).await,
            None => transcribe_all(&app, &pcm, &cfg).await,
        };
        groq::forget_stream();
        let voice = voice_commands_for(kind, cfg.voice_commands);
        let res = raw
            .and_then(|t| finish_text(&app, &t))
            .and_then(|t| clean_end(t, kind == Kind::Folder))
            .and_then(|t| dictation_text(t, voice));
        let res = match res {
            Ok(t) => Ok(Some(polished(t, ai_polish_for(pastes_dictation(kind, selection.is_some()), &cfg)).await)),
            Err(e) => Err(e),
        };
        if let Err(e) = save.await.map_err(AppError::internal).and_then(|r| r) {
            log::warn!("dictation: could not keep audio: {e}");
        }
        res
    };
    // Persist the outcome.
    {
        let c = crate::db::conn(&app);
        match &result {
            Ok(Some(text)) => {
                let engine = if cfg.engine == "local" { "local" } else { "groq" };
                let _ = store::history_add(&c, &sid, text, duration_ms, engine, Some(&sid));
                let _ = store::session_set_status(&c, &sid, "done", None);
            }
            Ok(None) => {}
            Err(e) if e.code == "no_speech" => {
                let _ = store::session_set_status(&c, &sid, "done", None);
            }
            Err(e) => {
                let _ = store::session_set_status(&c, &sid, "error", Some(&e.message));
            }
        }
    }
    if transcribe {
        log::info!("latency: dictation stop->text {}ms ({}s audio)", t0.elapsed().as_millis(), duration_ms / 1000);
    }
    // A voice edit: the text model rewrites the selection as the dictated
    // instruction says, still in "Transcribiendo". The history above kept
    // the instruction; the selection and the reply are never stored.
    let result = match (selection, result) {
        (Some(selection), Ok(Some(instruction))) => edit::rewrite(&selection, Some(instruction)).await.map(Some),
        (_, result) => result,
    };
    {
        let mut s = S.lock();
        if s.gen == gen {
            s.sound_files = sound_files;
        }
    }
    complete(&app, gen, result).await;
}

/// A dictation with sound effects: each spoken piece between the sounds is
/// transcribed on its own (in parallel) and the sounds become markers in the
/// text and WAV files. AI polish is skipped: it could rewrite the markers.
async fn around_sounds(app: &AppHandle, sid: &str, kind: Kind, pcm: &Arc<Vec<f32>>, sounds: &super::sounds::SoundTake, cfg: &Transcription) -> AppResult<(String, Vec<std::path::PathBuf>)> {
    let voice = voice_commands_for(kind, cfg.voice_commands);
    let ranges = super::sounds::pieces(pcm.len(), &sounds.marks);
    let last = ranges.len() - 1;
    let jobs = ranges.into_iter().enumerate().map(|(i, r)| {
        let (app, pcm, cfg) = (app.clone(), pcm.clone(), cfg.clone());
        // Only the end of the dictation can carry the "Gracias." Whisper
        // invents after the last word; a piece before a sound is kept whole.
        let end = kind == Kind::Folder && i == last;
        async move {
            if r.is_empty() {
                return Ok(None);
            }
            let text = transcribe_all(&app, &pcm[r], &cfg)
                .await
                .and_then(|t| finish_text(&app, &t))
                .and_then(|t| clean_end(t, end))
                .and_then(|t| dictation_text(t, voice));
            match text {
                Ok(t) => Ok(Some(t)),
                Err(e) if e.code == "no_speech" => Ok(None),
                Err(e) => Err(e),
            }
        }
    });
    let texts = futures_util::future::join_all(jobs).await.into_iter().collect::<AppResult<Vec<_>>>()?;
    let lang = crate::settings::get(app).ui_language;
    let text = super::sounds::join(&texts, &lang);
    let dir = crate::paths::temp_dir(app).join(format!("sounds-{sid}"));
    std::fs::create_dir_all(&dir).map_err(AppError::internal)?;
    let mut files = Vec::with_capacity(sounds.clips.len());
    for (i, clip) in sounds.clips.iter().enumerate() {
        let path = dir.join(super::sounds::clip_name(&lang, i + 1));
        std::fs::write(&path, dsp::wav_bytes_at(clip, sounds.rate)).map_err(AppError::internal)?;
        files.push(path);
    }
    log::info!("dictation: {} sound effect(s) around {} piece(s)", files.len(), texts.len());
    Ok((text, files))
}

/// Apply a transcription result to the session (and paste for the folder).
async fn complete(app: &AppHandle, gen: u64, result: AppResult<Option<String>>) {
    let files;
    let (kind, target, send, editing) = {
        let mut s = S.lock();
        if s.gen != gen || s.phase != Phase::Transcribing {
            return; // cancelled meanwhile
        }
        if let Some(w) = s.waiter.take() {
            let _ = w.send(result.clone());
        }
        let editing = s.editing.take();
        // Taken on every path, so clips never wait for a later delivery.
        files = std::mem::take(&mut s.sound_files);
        s.phase = state::next(s.phase, Cmd::Finish(result.is_ok())).expect("transcribing finishes");
        // The reply of a voice edit is pasted and never kept, and its end is
        // a toast, not a state of the folder.
        if editing.is_none() {
            match &result {
                Ok(text) => s.text = text.clone(),
                Err(e) => s.error = Some(with_audio_note(e.clone())),
            }
        }
        s.task = None;
        (s.kind, s.target.clone(), s.send, editing)
    };
    if let Err(e) = &result {
        log_failure("transcription", e);
    }
    if let Some(editing) = editing {
        finish_edit(app, gen, result, editing, target).await;
        return;
    }
    emit_state(app);
    if kind != Kind::Folder {
        sync_status(app);
        return;
    }
    let mut hide_after = 12_000;
    if let Err(e) = &result {
        if closes_silently(e) {
            hide_after = 0;
        }
    }
    if let Ok(Some(text)) = result {
        let cfg = crate::settings::get(app).transcription;
        let t0 = Instant::now();
        // The folder closes shortly after Ctrl+V is sent; checking that the
        // paste landed (and resending it) goes on, on the worker. "Dictar y
        // enviar" stays up until its Enter is pressed.
        let sent = Arc::new(AtomicBool::new(false));
        let early = closes_on_paste(send);
        let on_sent = {
            let (app, sent) = (app.clone(), sent.clone());
            move || {
                if early {
                    sent.store(true, Ordering::SeqCst);
                    emit_delivery(&app, paste::Outcome::Pasted, None);
                    // Let "Pegado" play, then leave (a new dictation cancels it).
                    schedule_hide(&app, gen, PASTED_HOLD_MS);
                }
            }
        };
        let delivered = tokio::task::spawn_blocking(move || {
            let delivered = if files.is_empty() {
                paste::deliver(&text, target.as_ref(), cfg.auto_copy, pastes(cfg.auto_paste, send), on_sent)
            } else {
                paste::deliver_with_files(&text, &files, target.as_ref(), cfg.auto_copy, pastes(cfg.auto_paste, send), on_sent)
            };
            if presses_enter(send, delivered.outcome) {
                paste::send_enter();
            }
            delivered
        })
        .await
        .unwrap_or(paste::Delivery { outcome: paste::Outcome::None, admin_blocked: false });
        let outcome = delivered.outcome;
        log::info!("dictation: delivery {:?} in {} ms", outcome, t0.elapsed().as_millis());
        if sent.load(Ordering::SeqCst) {
            return; // already closing (state and status) since the paste was sent
        }
        emit_delivery(app, outcome, delivery_note(outcome, delivered.admin_blocked));
        hide_after = done_hide_after(outcome);
    }
    // After the delivery: the text doesn't wait for the tray to redraw.
    sync_status(app);
    if hide_after == 0 {
        to_idle(app, gen);
    } else {
        schedule_hide(app, gen, hide_after);
    }
}

/// The end of a voice edit: the reply is pasted over the selection, or a
/// toast says why nothing changed. The folder closes either way. A dictation
/// that was discarded ends without a word.
async fn finish_edit(app: &AppHandle, gen: u64, result: AppResult<Option<String>>, editing: Editing, target: Option<paste::Target>) {
    let outcome = match result {
        // Only into the window the selection was copied from.
        Ok(Some(reply)) => match target.filter(|t| t.hwnd == editing.hwnd) {
            Some(t) => {
                let pasted = tokio::task::spawn_blocking(move || paste::replace(&reply, &t)).await.unwrap_or(false);
                if pasted { Ok(true) } else { Err(edit::failed()) }
            }
            None => Err(edit::failed()),
        },
        Ok(None) => Ok(false),
        Err(e) => Err(e),
    };
    match outcome {
        Ok(true) => crate::toast::success(app, edit::MSG_DONE),
        Ok(false) => {}
        Err(e) if edit::quiet(&e) => crate::toast::show(app, &edit::toast_for(&e), crate::toast::Kind::Info),
        Err(e) => crate::toast::error(app, &edit::toast_for(&e)),
    }
    sync_status(app);
    to_idle(app, gen);
}

/// Whether the folder closes right when Ctrl+V is sent. Not for "Dictar y
/// enviar": its Enter comes after the paste check, and a session that already
/// looked finished would let the user switch windows or press the hotkey
/// again, so Enter (and its modifier key-ups) would land somewhere else.
fn closes_on_paste(send: bool) -> bool {
    !send
}

/// "Dictar y enviar" pastes even with "Pegar automáticamente" off: pasting
/// and sending is what its hotkey is for.
fn pastes(auto_paste: bool, send: bool) -> bool {
    auto_paste || send
}

/// Enter goes only after a paste that was sent: text left on the clipboard
/// is never "sent" to whatever has the focus.
fn presses_enter(send: bool, outcome: paste::Outcome) -> bool {
    send && outcome == paste::Outcome::Pasted
}

/// The note that travels with a delivery: only a paste that was refused
/// because the target window is an administrator's has one.
fn delivery_note(outcome: paste::Outcome, admin_blocked: bool) -> Option<&'static str> {
    (admin_blocked && outcome == paste::Outcome::Copied).then_some("admin")
}

/// The `dictation:delivery` payload: the `note` field exists only with a note.
fn delivery_payload(outcome: paste::Outcome, note: Option<&str>) -> serde_json::Value {
    let name = match outcome {
        paste::Outcome::Pasted => "pasted",
        paste::Outcome::Copied => "copied",
        paste::Outcome::None => "none",
    };
    match note {
        Some(note) => json!({ "outcome": name, "note": note }),
        None => json!({ "outcome": name }),
    }
}

fn emit_delivery(app: &AppHandle, outcome: paste::Outcome, note: Option<&str>) {
    let _ = app.emit_to(window::FOLDER, "dictation:delivery", delivery_payload(outcome, note));
}

/// A transcription that failed keeps its audio ("Pendientes", 48 h): the
/// error says so, or the dictation looks lost.
fn with_audio_note(mut e: AppError) -> AppError {
    let failed_to_transcribe = e.code.starts_with("groq_") || matches!(e.code.as_str(), "offline" | "timeout" | "local_failed");
    if failed_to_transcribe {
        e.message.push_str(" El audio quedó guardado.");
    }
    e
}

/// Nothing was heard: the folder just closes, with no error bubble.
fn closes_silently(e: &AppError) -> bool {
    e.code == "no_speech"
}

/// How long "Pegado" (the green lap and check) stays on screen once the
/// paste went out, before the island or folder leaves.
const PASTED_HOLD_MS: u64 = 1_400;

/// How long the folder stays up after a successful dictation. Pasted text
/// needs no bubble: only its short "Pegado" moment. Otherwise the bubble
/// stays so the user can paste with Ctrl+V or copy the transcription.
fn done_hide_after(outcome: paste::Outcome) -> u64 {
    if outcome == paste::Outcome::Pasted {
        PASTED_HOLD_MS
    } else {
        9_000
    }
}

/// Why a dictation failed, in the log (nothing was recorded there before).
fn log_failure(stage: &str, e: &AppError) {
    let line = groq::describe_failure(e);
    if closes_silently(e) {
        log::info!("dictation: {stage}: {line}");
    } else {
        log::warn!("dictation: {stage} failed: {line}");
    }
}

fn fail(app: &AppHandle, gen: u64, e: AppError) {
    log_failure("recording", &e);
    let (kind, edit_error) = {
        let mut s = S.lock();
        if s.gen != gen {
            return;
        }
        let editing = s.editing.take().is_some();
        s.phase = state::next(s.phase, Cmd::Fail).unwrap_or(Phase::Error);
        s.error = Some(e);
        s.ctl = None;
        if let Some(w) = s.waiter.take() {
            let _ = w.send(Err(s.error.clone().expect("error")));
        }
        (s.kind, if fails_in_the_folder(editing) { None } else { s.error.clone() })
    };
    if let Some(e) = edit_error {
        // The folder's "Reintentar" would paste the instruction: a toast
        // says what happened and the folder closes.
        crate::toast::error(app, &edit::toast_for(&e));
        to_idle(app, gen);
        return;
    }
    publish(app);
    if kind == Kind::Folder {
        schedule_hide(app, gen, 12_000);
    }
}

/// Close the folder in `ms`, unless something newer happens in it. It
/// replaces the timer that was running: a retry's result stays up its own
/// time, not what was left of the error before it.
fn schedule_hide(app: &AppHandle, gen: u64, ms: u64) {
    let app = app.clone();
    let seq = {
        let mut s = S.lock();
        s.hide_seq += 1;
        s.hide_seq
    };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        let go = {
            let s = S.lock();
            s.gen == gen && hides(s.phase, s.held, s.hide_seq == seq)
        };
        if go {
            to_idle(&app, gen);
        }
    });
}

/// Whether an auto-hide timer that ran out closes the folder. `latest`: no
/// other timer was set after it.
fn hides(phase: Phase, held: bool, latest: bool) -> bool {
    latest && !held && matches!(phase, Phase::Done | Phase::Error)
}

/// Done/Error/cancel → Idle: let the page play its exit, then hide.
fn to_idle(app: &AppHandle, gen: u64) {
    let kind = {
        let mut s = S.lock();
        if s.gen != gen {
            return;
        }
        s.phase = Phase::Idle;
        s.editing = None;
        s.kind
    };
    publish(app);
    if kind == Kind::Folder {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(220)).await;
            let idle = {
                let s = S.lock();
                s.gen == gen && s.phase == Phase::Idle
            };
            if idle {
                window::hide_folder(&app);
            }
        });
    }
}

// -------------------------------------------------------------- controls ----

/// Hotkey: start when idle, stop + transcribe when recording or paused.
pub fn toggle(app: &AppHandle) {
    toggle_as(app, false);
}

/// "Editar con la voz" hotkey: with nothing recording, copy the selection of
/// the app in front and record the instruction for it; while recording, end
/// the dictation like its own hotkey does.
pub fn voice_edit(app: &AppHandle) {
    let (phase, kind) = {
        let s = S.lock();
        (s.phase, s.kind)
    };
    if kind == Kind::Recorder && phase.busy() {
        crate::toast::show(app, "La grabadora está en uso. Terminá esa grabación primero.", crate::toast::Kind::Info);
        return;
    }
    match state::toggle_cmd(phase) {
        Some(Cmd::Start) => start_edit(app),
        Some(Cmd::Stop) => {
            stop(app, true);
        }
        _ => crate::toast::show(app, "Todavía se está transcribiendo el dictado anterior.", crate::toast::Kind::Info),
    }
}

/// One voice edit reads the selection at a time: a second press while the
/// first still copies would save the half-copied clipboard as the user's.
static EDIT_STARTING: AtomicBool = AtomicBool::new(false);

/// Check that an edit can happen at all, copy the selection and start the
/// dictation of its instruction. Every refusal is a toast; nothing is
/// recorded and nothing in the app in front changes.
fn start_edit(app: &AppHandle) {
    if EDIT_STARTING.swap(true, Ordering::SeqCst) {
        return;
    }
    // Lowered on every way out, a panic included.
    struct Starting;
    impl Drop for Starting {
        fn drop(&mut self) {
            EDIT_STARTING.store(false, Ordering::SeqCst);
        }
    }
    let _starting = Starting;
    if let Err(message) = begin_edit(app) {
        match message {
            EditRefusal::Note(text) => crate::toast::show(app, text, crate::toast::Kind::Info),
            EditRefusal::Error(text) => crate::toast::error(app, &text),
        }
    }
}

enum EditRefusal {
    Note(&'static str),
    Error(String),
}

fn begin_edit(app: &AppHandle) -> Result<(), EditRefusal> {
    if !crate::settings::get(app).transcription.voice_edit {
        return Ok(());
    }
    crate::busy::ensure_not_installing().map_err(|e| EditRefusal::Error(e.message))?;
    if crate::secrets::groq_key().is_none() {
        return Err(EditRefusal::Error(groq::missing_key().message));
    }
    let hwnd = crate::platform::foreground_window();
    if crate::platform::input_blocked(hwnd) {
        return Err(EditRefusal::Error(edit::MSG_ADMIN.into()));
    }
    if edit::is_terminal(&crate::platform::window_class(hwnd)) {
        return Err(EditRefusal::Note(edit::MSG_TERMINAL));
    }
    // The desktop, the taskbar or one of this app's own windows.
    if !crate::platform::window_info(hwnd).is_some_and(|w| w.app) {
        return Err(EditRefusal::Note(edit::MSG_NO_SELECTION));
    }
    let selection = edit::selection(edit::grab()).map_err(EditRefusal::Note)?;
    start_with(app, Kind::Folder, false, Some(Editing { selection, hwnd }), None).map(|_| ()).map_err(|e| EditRefusal::Error(e.message))
}

/// Whether a session's text is a dictation to paste, which the AI polish may
/// rewrite: a hotkey dictation that is not the instruction of a voice edit.
fn pastes_dictation(kind: Kind, editing: bool) -> bool {
    kind == Kind::Folder && !editing
}

/// "Dictar y enviar" hotkey: like `toggle`, and the dictation it starts or
/// stops presses Enter after its paste.
pub fn toggle_send(app: &AppHandle) {
    toggle_as(app, true);
}

/// The generation of the session this press started, if it started one.
fn toggle_as(app: &AppHandle, send: bool) -> Option<u64> {
    let (phase, kind) = {
        let s = S.lock();
        (s.phase, s.kind)
    };
    if kind == Kind::Recorder && phase.busy() {
        crate::toast::show(app, "La grabadora está en uso. Terminá esa grabación primero.", crate::toast::Kind::Info);
        return None;
    }
    match state::toggle_cmd(phase) {
        Some(Cmd::Start) => match start_with(app, Kind::Folder, send, None, None) {
            Ok(gen) => return Some(gen),
            Err(e) => crate::toast::error(app, &e.message),
        },
        Some(Cmd::Stop) => {
            if send {
                S.lock().send = true;
            }
            stop(app, true);
        }
        _ => {
            // Transcribing: the folder shows it; say why the key did nothing.
            crate::toast::show(app, "Todavía se está transcribiendo el dictado anterior.", crate::toast::Kind::Info);
        }
    }
    None
}

// -------------------------------------------------------- hold to talk ----

/// "Mantener apretado para hablar" (S1), kept in step with the setting.
static HOLD_TO_TALK: AtomicBool = AtomicBool::new(false);
/// A press held at least this long is a hold: releasing the key stops and
/// transcribes. A shorter one is a tap and works like the plain hotkey.
/// Whether a sound can start now: only while the mic is being recorded for
/// a dictation that gets pasted (not the recorder, not a voice edit, whose
/// text is an instruction).
fn takes_sound(phase: Phase, kind: Kind, editing: bool) -> bool {
    phase == Phase::Recording && kind == Kind::Folder && !editing
}

/// The sound-effect hotkey went down or up. A press outside a recording
/// does nothing; a release always reaches the session so a sound held
/// across a pause still ends.
pub fn sound_key(_app: &AppHandle, down: bool) {
    let s = S.lock();
    if down && !takes_sound(s.phase, s.kind, s.editing.is_some()) {
        return;
    }
    if let Some(tx) = s.ctl.as_ref() {
        let _ = tx.send(Ctl::Sound { down });
    }
}

const HOLD_MIN: Duration = Duration::from_millis(400);
/// The press that started the current dictation: when, and its generation.
static HOLD_PRESS: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
/// A press may wait for the microphone; its release waits for it.
static HOLD_SEQ: Mutex<()> = Mutex::new(());

pub fn set_hold_to_talk(on: bool) {
    HOLD_TO_TALK.store(on, Ordering::SeqCst);
}

pub fn holds_to_talk() -> bool {
    HOLD_TO_TALK.load(Ordering::SeqCst)
}

fn is_hold(pressed: Instant, released: Instant) -> bool {
    released.saturating_duration_since(pressed) >= HOLD_MIN
}

/// A dictation hotkey went down (`down`) or up at `at`, with hold to talk
/// on. Down works like `toggle` (`toggle_send` for "Dictar y enviar"); up after a hold stops the dictation that
/// press started and transcribes it.
pub fn hold_key(app: &AppHandle, down: bool, at: Instant, send: bool) {
    let _seq = HOLD_SEQ.lock();
    if down {
        let started = toggle_as(app, send);
        *HOLD_PRESS.lock() = started.map(|gen| (at, gen));
        return;
    }
    let press = HOLD_PRESS.lock().take();
    if let Some((pressed, gen)) = press {
        if is_hold(pressed, at) && S.lock().gen == gen {
            stop(app, true);
        }
    }
}

// ------------------------------------------------------- double escape ----

/// Two Escape presses this close discard a hold-to-talk dictation.
const ESC_WINDOW: Duration = Duration::from_millis(700);
const VK_ESCAPE: u16 = 0x1B;
const ESC_HOOK: &str = "dictation-esc";
/// The session whose Escape handler is installed.
static ESC_GEN: AtomicU64 = AtomicU64::new(0);

/// Double Escape: a held key (auto-repeat) is one press; a second press
/// needs a release in between.
#[derive(Debug, Default)]
struct EscPresses {
    held: bool,
    last: Option<Instant>,
}

impl EscPresses {
    /// True on the second press within `ESC_WINDOW`.
    fn key(&mut self, down: bool, at: Instant) -> bool {
        if !down {
            self.held = false;
            return false;
        }
        if self.held {
            return false;
        }
        self.held = true;
        match self.last.take() {
            Some(prev) if at.saturating_duration_since(prev) <= ESC_WINDOW => true,
            _ => {
                self.last = Some(at);
                false
            }
        }
    }
}

/// Watches Escape (never swallowing it) while one session records.
struct EscGuard {
    gen: u64,
}

impl EscGuard {
    fn install(app: &AppHandle, gen: u64) -> Self {
        ESC_GEN.store(gen, Ordering::SeqCst);
        let app = app.clone();
        let presses = Mutex::new(EscPresses::default());
        crate::platform::kbhook::set_handler(
            ESC_HOOK,
            Some(Arc::new(move |ev: crate::platform::kbhook::KeyEvent| {
                if ev.vk == VK_ESCAPE && presses.lock().key(ev.down, Instant::now()) {
                    // Never wait inside the keyboard hook.
                    let app = app.clone();
                    std::thread::spawn(move || {
                        if S.lock().gen == gen {
                            cancel(&app);
                        }
                    });
                }
                false
            })),
        );
        Self { gen }
    }
}

impl Drop for EscGuard {
    fn drop(&mut self) {
        let gen = self.gen;
        // A newer session may already watch Escape: leave its handler.
        crate::platform::kbhook::remove_handler_unless(ESC_HOOK, move || ESC_GEN.load(Ordering::SeqCst) != gen);
    }
}

pub fn stop(app: &AppHandle, transcribe: bool) -> bool {
    {
        let mut s = S.lock();
        let Some(next) = state::next(s.phase, Cmd::Stop) else { return false };
        s.phase = next;
        s.clock.pause(Instant::now());
        match s.ctl.take() {
            Some(tx) => {
                let _ = tx.send(Ctl::Stop { transcribe });
            }
            None => return false,
        }
    }
    publish(app);
    true
}

pub fn pause(app: &AppHandle) -> bool {
    {
        let mut s = S.lock();
        let Some(next) = state::next(s.phase, Cmd::Pause) else { return false };
        s.phase = next;
        s.clock.pause(Instant::now());
        capture::set_paused(true);
    }
    publish(app);
    true
}

pub fn resume(app: &AppHandle) -> bool {
    {
        let mut s = S.lock();
        let Some(next) = state::next(s.phase, Cmd::Resume) else { return false };
        s.phase = next;
        s.clock.resume(Instant::now());
        capture::set_paused(false);
    }
    publish(app);
    true
}

pub fn set_muted(app: &AppHandle, muted: bool) -> bool {
    {
        let mut s = S.lock();
        if !s.phase.capturing() {
            return false;
        }
        s.muted = muted;
        capture::set_muted(muted);
    }
    publish(app);
    true
}

pub fn cancel(app: &AppHandle) -> bool {
    let (gen, sid, was_transcribing, keep) = {
        let mut s = S.lock();
        let Some(_) = state::next(s.phase, Cmd::Cancel) else { return false };
        groq::forget_stream();
        let was_transcribing = s.phase == Phase::Transcribing;
        let elapsed = s.clock.elapsed(Instant::now());
        // A long recording is not thrown away: the bubble offers "Deshacer".
        let keep = keeps_cancelled(s.kind, s.editing.is_some(), elapsed);
        s.editing = None;
        if keep {
            s.phase = Phase::Error;
            s.error = Some(AppError::new("discarded", discarded_message(elapsed.as_secs())));
            s.held = false;
            if let Some(sid) = &s.session_id {
                SAVING.lock().insert(sid.clone());
            }
        } else {
            s.phase = Phase::Idle;
        }
        if let Some(tx) = s.ctl.take() {
            let _ = tx.send(Ctl::Cancel { keep });
        } else if keep {
            // Already past capture: nothing is being saved by a session thread.
            if let Some(sid) = &s.session_id {
                SAVING.lock().remove(sid);
            }
        }
        if let Some(t) = s.task.take() {
            t.abort();
        }
        if let Some(w) = s.waiter.take() {
            let _ = w.send(Err(AppError::new("cancelled", "Grabación descartada.")));
        }
        if !keep {
            if let Some(t) = s.target.take() {
                paste::forget(&t);
            }
        }
        s.clock.pause(Instant::now());
        (s.gen, s.session_id.clone(), was_transcribing, keep)
    };
    if keep {
        publish(app);
        schedule_hide(app, gen, 12_000);
    } else {
        to_idle(app, gen);
    }
    if was_transcribing {
        // The audio was being kept for this session (after its write ends):
        // drop it, or leave it retryable when the recording was long.
        if let Some(sid) = sid {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                if keep {
                    let _ = store::session_set_status(&crate::db::conn(&app), &sid, "saved", None);
                } else {
                    let path = store::session_delete(&crate::db::conn(&app), &sid).ok().flatten();
                    if let Some(p) = path {
                        let _ = std::fs::remove_file(p);
                    }
                }
            });
        }
    }
    true
}

pub fn dismiss(app: &AppHandle) -> bool {
    let (gen, phase) = {
        let s = S.lock();
        (s.gen, s.phase)
    };
    match state::next(phase, Cmd::Dismiss) {
        Some(_) => {
            to_idle(app, gen);
            true
        }
        None => {
            if phase == Phase::Idle {
                window::hide_folder(app);
            }
            false
        }
    }
}

/// The page drew its first frame of this dictation: how long the user waited
/// to see it (latency log, once per dictation).
pub fn painted() {
    if let Some(t0) = S.lock().unpainted.take() {
        log::info!("latency: dictation hotkey->painted {}ms", t0.elapsed().as_millis());
    }
}

/// A window was closed for good. A recording that belongs to it (the
/// microphone test of the settings) has nobody left to stop it: it would go
/// on for an hour and then be transcribed. It is thrown away.
pub fn on_window_destroyed(app: &AppHandle, label: &str) {
    let orphan = {
        let s = S.lock();
        is_orphan(s.kind, s.phase, s.owner.as_deref(), label)
    };
    if orphan {
        log::info!("dictation: '{label}' was closed, its recording is discarded");
        cancel(app);
    }
}

fn is_orphan(kind: Kind, phase: Phase, owner: Option<&str>, closed: &str) -> bool {
    kind == Kind::Recorder && phase.capturing() && owner == Some(closed)
}

pub fn hold(held: bool) {
    S.lock().held = held;
}

pub fn release_hold(app: &AppHandle) {
    let gen = {
        let mut s = S.lock();
        s.held = false;
        s.gen
    };
    schedule_hide(app, gen, 2_500);
}

pub fn last_text(app: &AppHandle) -> Option<String> {
    S.lock().text.clone().or_else(|| store::history_last(&crate::db::conn(app)).ok().flatten())
}

// --------------------------------------------------------------- recorder ----

pub async fn recorder_stop(app: &AppHandle, transcribe: bool) -> AppResult<serde_json::Value> {
    let (rx, sid) = {
        let mut s = S.lock();
        if s.kind != Kind::Recorder || !s.phase.capturing() {
            return Err(AppError::new("not_recording", "No hay una grabación en curso."));
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        s.waiter = Some(tx);
        (rx, s.session_id.clone().unwrap_or_default())
    };
    if !stop(app, transcribe) {
        return Err(AppError::new("not_recording", "No hay una grabación en curso."));
    }
    let text = rx.await.map_err(|_| AppError::new("cancelled", "Grabación descartada."))??;
    Ok(json!({ "sessionId": sid, "historyId": text.as_ref().map(|_| sid.clone()), "text": text }))
}

/// Transcribe a kept session again (recorder "Reintentar", pending list).
/// `folder`: one dictation retried in the folder, which loses what the model
/// invents at its end and gets "Comandos de voz"; the recorder and the
/// pending list keep the words as they came.
pub async fn retry_session(app: &AppHandle, sid: &str, folder: bool) -> AppResult<String> {
    let (path, duration_ms) = store::session_get(&crate::db::conn(app), sid)?.ok_or_else(|| AppError::new("not_found", "Ese audio ya no está disponible."))?;
    let p = path.clone();
    let pcm = tokio::task::spawn_blocking(move || dsp::read_wav(&p))
        .await
        .map_err(AppError::internal)?
        .map_err(|e| AppError::new("not_found", "Ese audio ya no está disponible.").with_detail(e.to_string()))?;
    let _ = store::session_set_status(&crate::db::conn(app), sid, "pending", None);
    let cfg = crate::settings::get(app).transcription;
    let res = match engine_ready(app, &cfg) {
        Ok(()) => transcribe_all(app, &pcm, &cfg)
            .await
            .and_then(|t| finish_text(app, &t))
            .and_then(|t| clean_end(t, folder))
            .and_then(|t| dictation_text(t, folder && cfg.voice_commands)),
        Err(e) => Err(e),
    };
    let res = match res {
        Ok(t) => Ok(polished(t, ai_polish_for(folder, &cfg)).await),
        Err(e) => Err(e),
    };
    let c = crate::db::conn(app);
    match &res {
        Ok(text) => {
            let engine = if cfg.engine == "local" { "local" } else { "groq" };
            store::history_add(&c, sid, text, duration_ms, engine, Some(sid))?;
            store::session_set_status(&c, sid, "done", None)?;
        }
        Err(e) => {
            let _ = store::session_set_status(&c, sid, "error", Some(&e.message));
        }
    }
    res
}

/// Folder error bubble "Reintentar": transcribe the kept audio and paste.
pub fn retry_folder(app: &AppHandle) -> bool {
    let (gen, sid) = {
        let mut s = S.lock();
        // Never for a voice edit: this pastes what was dictated.
        if s.kind != Kind::Folder || s.phase != Phase::Error || s.editing.is_some() {
            return false;
        }
        let Some(sid) = s.session_id.clone() else { return false };
        s.phase = Phase::Transcribing;
        s.error = None;
        s.held = false;
        (s.gen, sid)
    };
    publish(app);
    let app2 = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        // "Deshacer" right after a discard: wait until the audio is on disk.
        for _ in 0..200 {
            if !SAVING.lock().contains(&sid) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let res = retry_session(&app2, &sid, true).await.map(Some);
        complete(&app2, gen, res).await;
    });
    let mut s = S.lock();
    if s.gen == gen {
        s.task = Some(handle);
    }
    true
}

/// Any media file → corrected text (recorder "Transcribir archivo" and the
/// recording module's video voice).
/// A 16 kHz-readable audio file → sentences with their start time (ms from
/// the file start). Silence is not trimmed, so the times stay true.
pub async fn transcribe_media_timed(app: &AppHandle, path: &std::path::Path) -> AppResult<Vec<super::Segment>> {
    let cfg = crate::settings::get(app).transcription;
    engine_ready(app, &cfg)?;
    let p = path.to_path_buf();
    let pcm = tokio::task::spawn_blocking(move || decode::decode_file(&p)).await.map_err(AppError::internal)??;
    let vocab = vocab(app);
    let rules = dict_rules(app);
    let mut out: Vec<super::Segment> = Vec::new();
    let mut context = String::new();
    for r in dsp::split_all(&pcm, ChunkCfg::FILE) {
        let offset_ms = r.start as u64 * 1000 / RATE as u64;
        let chunk = pcm[r].to_vec();
        if !dsp::has_speech(&chunk) {
            continue;
        }
        let prompt = dict::build_prompt(vocab.as_deref(), &context, PROMPT_MAX);
        let segs = if cfg.engine == "local" {
            local::transcribe_timed(app, &chunk, &cfg.language, prompt.as_deref()).await?
        } else {
            groq::transcribe_timed(&chunk, &cfg.groq_model, &cfg.language, prompt.as_deref()).await?
        };
        for seg in segs {
            let text = dict::apply_rules(dict::strip_hallucination(&seg.text).trim(), &rules);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            context.push(' ');
            context.push_str(text);
            out.push(super::Segment::new(offset_ms + seg.start_ms, text));
        }
    }
    Ok(out)
}

/// How long `samples` of decoded 16 kHz audio play, in ms.
fn play_ms(samples: usize) -> i64 {
    (samples as u64 * 1000 / RATE as u64) as i64
}

pub async fn transcribe_media(app: &AppHandle, path: &std::path::Path) -> AppResult<String> {
    Ok(transcribe_media_measured(app, path).await?.0)
}

/// The text of a media file and how long it plays in ms (0 when only a raw
/// upload could read it).
pub async fn transcribe_media_measured(app: &AppHandle, path: &std::path::Path) -> AppResult<(String, i64)> {
    let cfg = crate::settings::get(app).transcription;
    engine_ready(app, &cfg)?;
    let p = path.to_path_buf();
    let decoded = tokio::task::spawn_blocking(move || decode::decode_file(&p)).await.map_err(AppError::internal)?;
    let mut length_ms = 0;
    let raw = match decoded {
        Ok(pcm) => {
            length_ms = play_ms(pcm.len());
            transcribe_all(app, &pcm, &cfg).await?
        }
        Err(e) if e.code == "unsupported_audio" => {
            if let Some(ff) = decode::find_ffmpeg(&crate::paths::tools_dir(app)) {
                let tmp = crate::paths::temp_dir(app).join(format!("conv-{}.wav", uuid::Uuid::new_v4()));
                decode::ffmpeg_to_wav(&ff, path, &tmp).await?;
                let t2 = tmp.clone();
                let pcm = tokio::task::spawn_blocking(move || dsp::read_wav(&t2))
                    .await
                    .map_err(AppError::internal)?
                    .map_err(decode::unreadable);
                let _ = std::fs::remove_file(&tmp);
                let pcm = pcm?;
                length_ms = play_ms(pcm.len());
                transcribe_all(app, &pcm, &cfg).await?
            } else {
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
                if cfg.engine != "local" && decode::groq_accepts(path) && size <= 25 * 1024 * 1024 {
                    groq::transcribe_file_raw(path, &cfg.groq_model, &cfg.language, vocab(app).as_deref()).await?
                } else {
                    return Err(e);
                }
            }
        }
        Err(e) => return Err(e),
    };
    Ok((finish_text(app, &dict::strip_hallucination(&raw))?, length_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoded_file_plays_for_its_samples_at_16_khz() {
        assert_eq!(play_ms(0), 0);
        assert_eq!(play_ms(16_000), 1000);
        assert_eq!(play_ms(16_000 * 125 + 8), 125_000);
    }

    #[test]
    fn a_sound_starts_only_while_recording() {
        assert!(takes_sound(Phase::Recording, Kind::Folder, false));
        for p in [Phase::Idle, Phase::Paused, Phase::Transcribing, Phase::Done, Phase::Error] {
            assert!(!takes_sound(p, Kind::Folder, false), "{p:?}");
        }
    }

    #[test]
    fn a_sound_belongs_to_a_pasted_dictation_only() {
        assert!(!takes_sound(Phase::Recording, Kind::Recorder, false));
        assert!(!takes_sound(Phase::Recording, Kind::Folder, true), "a voice edit");
    }

    #[test]
    fn a_paste_refused_by_an_administrator_window_says_so() {
        assert_eq!(delivery_note(paste::Outcome::Copied, true), Some("admin"));
    }

    #[test]
    fn the_delivery_event_carries_a_note_only_when_there_is_one() {
        assert_eq!(delivery_payload(paste::Outcome::Copied, Some("admin")), json!({ "outcome": "copied", "note": "admin" }));
        assert_eq!(delivery_payload(paste::Outcome::Copied, None), json!({ "outcome": "copied" }));
        assert_eq!(delivery_payload(paste::Outcome::Pasted, None), json!({ "outcome": "pasted" }));
        assert_eq!(delivery_payload(paste::Outcome::None, None), json!({ "outcome": "none" }));
    }

    #[test]
    fn every_other_delivery_carries_no_note() {
        assert_eq!(delivery_note(paste::Outcome::Copied, false), None);
        assert_eq!(delivery_note(paste::Outcome::Pasted, false), None);
        assert_eq!(delivery_note(paste::Outcome::None, false), None);
        // A blocked paste is always a copy: any other outcome has no note.
        assert_eq!(delivery_note(paste::Outcome::Pasted, true), None);
        assert_eq!(delivery_note(paste::Outcome::None, true), None);
    }

    #[test]
    fn nothing_heard_closes_the_folder_without_an_error() {
        assert!(closes_silently(&AppError::new("no_speech", "x")));
        assert!(!closes_silently(&AppError::new("offline", "x")));
    }

    // Closing the moment Ctrl+V went out left the "Pegado" moment (green
    // lap and check) on screen for 0 ms: it never showed.
    #[test]
    fn pasted_text_shows_its_done_moment_then_closes() {
        let hold = done_hide_after(paste::Outcome::Pasted);
        assert_eq!(hold, PASTED_HOLD_MS);
        assert!((900..=1500).contains(&hold), "long enough to see, short enough not to linger");
    }

    #[test]
    fn copied_or_undelivered_text_keeps_the_bubble_up() {
        assert_eq!(done_hide_after(paste::Outcome::Copied), 9_000);
        assert_eq!(done_hide_after(paste::Outcome::None), 9_000);
    }

    #[test]
    fn only_a_recording_with_no_sound_for_a_while_is_a_dead_mic() {
        let rate = RATE as usize;
        assert!(is_silent_recording(&vec![0.0; 2 * rate]));
        assert!(is_silent_recording(&vec![0.0004; 2 * rate]));
        assert!(!is_silent_recording(&vec![0.0; rate]), "too short to say");
        let mut quiet_speech = vec![0.0; 2 * rate];
        quiet_speech[1000] = 0.05;
        assert!(!is_silent_recording(&quiet_speech));
    }

    #[test]
    fn long_recordings_keep_their_audio_when_discarded() {
        assert!(!keeps_discarded(Duration::from_secs(9)));
        assert!(keeps_discarded(Duration::from_secs(10)));
        assert_eq!(discarded_message(65), "Descartaste la grabación de 1:05.");
    }

    #[test]
    fn a_hold_stops_on_release_but_a_short_tap_keeps_recording() {
        let t0 = Instant::now();
        assert!(!is_hold(t0, t0 + Duration::from_millis(150)), "a tap works like today");
        assert!(!is_hold(t0, t0 + Duration::from_millis(399)));
        assert!(is_hold(t0, t0 + Duration::from_millis(400)));
        assert!(is_hold(t0, t0 + Duration::from_secs(20)));
        // A release reported before its press is never a hold.
        assert!(!is_hold(t0 + Duration::from_secs(1), t0));
    }

    #[test]
    fn a_cancelled_voice_edit_is_never_kept_for_an_undo() {
        let long = Duration::from_secs(60);
        assert!(keeps_cancelled(Kind::Folder, false, long));
        assert!(!keeps_cancelled(Kind::Folder, true, long));
        assert!(!keeps_cancelled(Kind::Folder, false, Duration::from_secs(1)));
        assert!(!keeps_cancelled(Kind::Recorder, false, long));
    }

    #[test]
    fn a_failed_voice_edit_does_not_offer_the_retry_of_the_folder() {
        assert!(fails_in_the_folder(false));
        assert!(!fails_in_the_folder(true));
    }

    #[test]
    fn the_instruction_of_a_voice_edit_is_not_a_dictation_to_paste() {
        assert!(pastes_dictation(Kind::Folder, false));
        assert!(!pastes_dictation(Kind::Folder, true));
        assert!(!pastes_dictation(Kind::Recorder, false));
        assert!(!pastes_dictation(Kind::Recorder, true));
    }

    #[test]
    fn the_ai_polish_applies_only_to_a_dictation_in_the_folder_with_the_option_on() {
        let mut cfg = Transcription::default();
        assert_eq!(ai_polish_for(true, &cfg), None);
        cfg.ai_polish = true;
        assert_eq!(ai_polish_for(true, &cfg), Some(polish::Style::Clean));
        assert_eq!(ai_polish_for(false, &cfg), None);
        cfg.ai_polish_style = "mail".into();
        assert_eq!(ai_polish_for(true, &cfg), Some(polish::Style::Mail));
        cfg.ai_polish = false;
        assert_eq!(ai_polish_for(true, &cfg), None);
    }

    #[test]
    fn the_silence_that_ends_a_dictation_applies_only_to_a_hotkey_dictation_without_hold_to_talk() {
        assert_eq!(auto_stop_after(Kind::Folder, false, 2.0), Some(2.0));
        assert_eq!(auto_stop_after(Kind::Folder, false, 1.5), Some(1.5));
        assert_eq!(auto_stop_after(Kind::Folder, true, 2.0), None);
        assert_eq!(auto_stop_after(Kind::Recorder, false, 2.0), None);
        assert_eq!(auto_stop_after(Kind::Recorder, true, 2.0), None);
        assert_eq!(auto_stop_after(Kind::Folder, false, 0.0), None);
    }

    #[test]
    fn hold_to_talk_is_off_until_its_setting_turns_it_on() {
        assert!(!holds_to_talk());
    }

    #[test]
    fn double_escape_discards_but_one_or_a_held_escape_does_not() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut e = EscPresses::default();
        assert!(!e.key(true, ms(0)), "one press arms");
        assert!(!e.key(true, ms(100)), "auto-repeat of a held key is the same press");
        assert!(!e.key(false, ms(150)));
        assert!(e.key(true, ms(600)), "second press within the window discards");

        let mut e = EscPresses::default();
        assert!(!e.key(true, ms(0)));
        assert!(!e.key(false, ms(50)));
        assert!(!e.key(true, ms(800)), "too late: arms again");
        assert!(!e.key(false, ms(850)));
        assert!(e.key(true, ms(1200)));
    }

    #[test]
    fn dictate_and_send_pastes_then_presses_enter_only_after_a_paste() {
        assert!(pastes(false, true), "its hotkey pastes even with auto paste off");
        assert!(presses_enter(true, paste::Outcome::Pasted));
        assert!(!presses_enter(true, paste::Outcome::Copied));
        assert!(!presses_enter(true, paste::Outcome::None));
    }

    #[test]
    fn a_plain_dictation_never_presses_enter_and_keeps_its_paste_setting() {
        assert!(!pastes(false, false));
        assert!(pastes(true, false));
        assert!(!presses_enter(false, paste::Outcome::Pasted));
    }

    #[test]
    fn voice_commands_apply_only_when_they_are_on() {
        let said = "Hola. Nueva línea. Esto no. Borrar eso. Chau.".to_string();
        assert_eq!(dictation_text(said.clone(), false).unwrap(), said);
        assert_eq!(dictation_text(said, true).unwrap(), "Hola.\r\nChau.");
    }

    #[test]
    fn voice_commands_shape_only_a_folder_dictation() {
        let said = "Hola. Borrar eso. Chau.".to_string();
        // A recorder transcript keeps what was said, even with them on.
        assert_eq!(dictation_text(said.clone(), voice_commands_for(Kind::Recorder, true)).unwrap(), said);
        assert_eq!(dictation_text(said, voice_commands_for(Kind::Folder, true)).unwrap(), "Chau.");
        assert!(!voice_commands_for(Kind::Folder, false));
    }

    #[test]
    fn only_a_plain_dictation_closes_the_folder_when_ctrl_v_is_sent() {
        assert!(closes_on_paste(false));
        // "Dictar y enviar" stays up until its Enter is pressed.
        assert!(!closes_on_paste(true));
    }

    #[test]
    fn deleting_everything_with_voice_commands_is_like_nothing_heard() {
        let e = dictation_text("Hola. Borrar eso.".into(), true).unwrap_err();
        assert_eq!(e.code, "no_speech");
        assert!(closes_silently(&e));
    }

    #[test]
    fn only_a_folder_dictation_loses_what_the_model_invents_at_its_end() {
        let said = "Te llamo mañana. Gracias por ver el video.".to_string();
        assert_eq!(clean_end(said.clone(), true).unwrap(), "Te llamo mañana.");
        // A recorder transcript keeps the words as they came.
        assert_eq!(clean_end(said.clone(), false).unwrap(), said);
    }

    #[test]
    fn a_dictation_that_was_only_an_invented_phrase_is_like_nothing_heard() {
        let e = clean_end("Gracias por ver el vídeo.".into(), true).unwrap_err();
        assert_eq!(e.code, "no_speech");
        assert!(closes_silently(&e));
    }

    #[test]
    fn a_text_that_came_empty_goes_on_as_it_came() {
        // The dictionary can leave nothing: that is not a cut made here.
        assert_eq!(clean_end(String::new(), true).unwrap(), "");
    }

    #[test]
    fn a_silent_mic_error_explains_itself_and_is_not_a_silent_close() {
        let e = mic_silent_error();
        assert_eq!(e.code, "mic_silent");
        assert!(e.message.contains("silenciado"));
        assert!(!closes_silently(&e));
    }

    // The mic test (Settings and onboarding) starts a recorder session: a
    // mic that could not open used to answer Ok, so after 5 s it only said
    // "No pudimos medir el nivel" instead of why.
    #[test]
    fn a_recorder_start_whose_mic_did_not_open_answers_with_that_error() {
        let e = start_reply(Kind::Recorder, Phase::Error, Some(&mic_error("x"))).unwrap_err();
        assert_eq!(e.code, "mic_unavailable");
        assert_eq!(
            e.message,
            "No se pudo usar el micrófono. Conectá uno o elegí otro en Configuración › Transcripción."
        );
    }

    #[test]
    fn a_folder_start_and_a_recorder_that_records_answer_ok() {
        // The folder's bubble already shows the error.
        assert!(start_reply(Kind::Folder, Phase::Error, Some(&mic_error("x"))).is_ok());
        assert!(start_reply(Kind::Recorder, Phase::Recording, None).is_ok());
    }
}

#[cfg(test)]
mod uploader_tests {
    use super::*;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Discarding while "Transcribiendo…" cancels the finalize task, which drops
    /// the uploader: its task must stop too, not keep sending the audio.
    #[test]
    fn dropping_an_uploader_stops_its_task() {
        let held = Arc::new(());
        let inside = held.clone();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<Up>();
        let handle = tauri::async_runtime::spawn(async move {
            let _inside = inside;
            std::future::pending::<()>().await;
        });
        drop(Uploader { tx, handle });
        let start = Instant::now();
        while Arc::strong_count(&held) > 1 && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(Arc::strong_count(&held), 1, "the uploader task kept running after its uploader was dropped");
    }

    /// Runs an uploader over `script` with `hear` as the engine, and answers
    /// what the stop gets.
    fn upload(chunks: &[f32], tail: f32, hear: impl Fn(f32, usize) -> AppResult<String>) -> AppResult<String> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Up>();
            let (reply, text) = tokio::sync::oneshot::channel();
            let feed = async {
                for c in chunks {
                    let _ = tx.send(Up::Chunk(vec![*c]));
                    // The uploader gets to it before the next one is said.
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                let _ = tx.send(Up::Finish(vec![tail], reply));
            };
            let calls = std::cell::Cell::new(0usize);
            let engine = |audio: Vec<f32>, _: Vec<f32>, _: String| {
                calls.set(calls.get() + 1);
                let res = hear(audio[0], calls.get());
                async move { res }
            };
            let (_, _) = tokio::join!(feed, run_uploader(&mut rx, Backlog::new(false), engine));
            text.await.unwrap()
        })
    }

    /// A phrase (1.0) and what was left at the stop (2.0), which on its own is
    /// heard as `rest`, and as `together` with the phrase before it. Answers
    /// the text and how many times the engine was asked.
    fn stop_after(phrase: &str, rest: &str, together: AppResult<&str>) -> (String, usize) {
        let calls = std::cell::Cell::new(0);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let text = rt.block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Up>();
            let (reply, text) = tokio::sync::oneshot::channel();
            let _ = tx.send(Up::Chunk(vec![1.0]));
            let _ = tx.send(Up::Finish(vec![2.0], reply));
            run_uploader(&mut rx, Backlog::new(false), |audio: Vec<f32>, _, said: String| {
                calls.set(calls.get() + 1);
                let res = match audio[..] {
                    [1.0] => Ok(phrase.to_string()),
                    [2.0] => Ok(rest.to_string()),
                    [1.0, 2.0] => {
                        assert_eq!(said, "", "the words to be heard again are not given away");
                        together.as_ref().map(|t| t.to_string()).map_err(|e| AppError::new(&e.code, "x"))
                    }
                    _ => panic!("unexpected audio {audio:?}"),
                };
                async move { res }
            })
            .await;
            text.await.unwrap()
        });
        (text.unwrap(), calls.get())
    }

    // The hotkey that ends a dictation leaves a moment of air after the last
    // phrase; sent alone, Whisper hears "¡Gracias!" in it.
    #[test]
    fn a_thanks_invented_in_the_air_before_the_stop_is_dropped() {
        assert_eq!(stop_after("Mandame las fotos.", "¡Gracias!", Ok("Mandame las fotos.")), ("Mandame las fotos.".into(), 3));
        let own = "Mandame las fotos, gracias.";
        assert_eq!(stop_after(own, "¡Gracias!", Ok(own)).0, own, "the thanks that was said stays, once");
    }

    #[test]
    fn a_thanks_that_was_said_stays() {
        assert_eq!(stop_after("Mandame las fotos.", "Gracias.", Ok("Mandame las fotos. Gracias.")).0, "Mandame las fotos. Gracias.");
        assert_eq!(stop_after("Las fotos, gracias.", "Gracias.", Ok("Las fotos, gracias. Gracias.")).0, "Las fotos, gracias. Gracias.");
        // Nothing to go by: words are never lost to a doubt.
        assert_eq!(stop_after("Las fotos.", "Gracias.", Err(AppError::new("offline", "x"))).0, "Las fotos. Gracias.");
    }

    #[test]
    fn any_other_last_phrase_is_heard_once() {
        assert_eq!(stop_after("Mandame las fotos.", "Las de ayer.", Ok("")), ("Mandame las fotos. Las de ayer.".into(), 2));
    }

    #[test]
    fn a_closer_with_no_voice_in_the_audio_was_not_said() {
        let voice: Vec<f32> = (0..RATE).map(|i| 0.1 * (i as f32 * 180.0 * std::f32::consts::TAU / RATE as f32).sin()).collect();
        assert!(!invented("Gracias.", &voice));
        assert!(invented("¡Gracias!", &vec![0.0; RATE as usize]));
        assert!(!invented("Las fotos.", &vec![0.0; RATE as usize]), "only the known closers are in doubt");
    }

    #[test]
    fn a_piece_that_failed_is_tried_again_and_keeps_its_place() {
        // The network drops for the second piece and is back for the third.
        let text = upload(&[1.0, 2.0, 3.0], 4.0, |piece, call| {
            if call == 2 { Err(AppError::new("offline", "x")) } else { Ok(format!("p{piece}")) }
        });
        assert_eq!(text.unwrap(), "p1 p2 p3 p4");
    }

    #[test]
    fn a_piece_that_failed_last_is_tried_again_at_the_stop() {
        let text = upload(&[1.0], 2.0, |piece, call| {
            if call == 1 { Err(AppError::new("timeout", "x")) } else { Ok(format!("p{piece}")) }
        });
        assert_eq!(text.unwrap(), "p1 p2");
    }

    #[test]
    fn a_dictation_whose_network_never_came_back_still_ends_in_its_error() {
        let text = upload(&[1.0, 2.0], 3.0, |_, _| Err(AppError::new("offline", "x")));
        assert_eq!(text.unwrap_err().code, "offline");
    }

    #[test]
    fn a_stop_during_a_failing_try_does_not_wait_for_another() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let tries = std::cell::Cell::new(0);
        let res = rt.block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Up>();
            let (reply, text) = tokio::sync::oneshot::channel();
            let _ = tx.send(Up::Chunk(vec![1.0]));
            let _ = tx.send(Up::Finish(vec![2.0], reply));
            run_uploader(&mut rx, Backlog::new(false), |_, _, _| {
                tries.set(tries.get() + 1);
                async { Err(AppError::new("timeout", "x")) }
            })
            .await;
            text.await.unwrap()
        });
        assert_eq!(res.unwrap_err().code, "timeout");
        assert_eq!(tries.get(), 1);
    }

    // After "Reintentar", the timer of the error it replaced closed the new
    // bubble a few seconds in.
    #[test]
    fn only_the_latest_timer_closes_the_folder() {
        assert!(hides(Phase::Done, false, true));
        assert!(hides(Phase::Error, false, true));
        assert!(!hides(Phase::Error, false, false), "a newer bubble has its own timer");
        assert!(!hides(Phase::Done, true, true), "the user is reading it");
        assert!(!hides(Phase::Transcribing, false, true));
    }

    // Closing Settings destroys its page, so the page's own cleanup never ran
    // and the microphone test went on for an hour.
    #[test]
    fn a_microphone_test_ends_with_the_window_that_started_it() {
        assert!(is_orphan(Kind::Recorder, Phase::Recording, Some("settings"), "settings"));
        assert!(is_orphan(Kind::Recorder, Phase::Paused, Some("settings"), "settings"));
        assert!(!is_orphan(Kind::Recorder, Phase::Recording, Some("recorder"), "settings"));
        assert!(!is_orphan(Kind::Folder, Phase::Recording, None, "settings"), "a hotkey dictation has no window");
        assert!(!is_orphan(Kind::Recorder, Phase::Transcribing, Some("settings"), "settings"), "already stopped");
    }

    #[test]
    fn a_failed_transcription_says_the_audio_is_safe() {
        assert_eq!(with_audio_note(AppError::new("offline", "Sin conexión.")).message, "Sin conexión. El audio quedó guardado.");
        assert_eq!(with_audio_note(AppError::new("mic_silent", "Sin sonido.")).message, "Sin sonido.");
    }
}
