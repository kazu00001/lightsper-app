//! Local engine: whisper.cpp CLI (`whisper-cli`) as a subprocess.
//!
//! Sources (verified 2026-11-26):
//! - Binary: GitHub release `b5907` of ggml-org/whisper.cpp, asset
//!   `whisper-bin-x64.zip` (CPU build, sha256 from the GitHub release API).
//!   Version tags (v1.9.x) ship no assets; the `bNNNN` build tags do.
//! - CLI flags: examples/cli/README.md at tag b5907 (`-m -f -l -t -nt -np
//!   -otxt -of --prompt -sns`; supported inputs: flac, mp3, ogg, wav).
//! - Models: huggingface.co/ggerganov/whisper.cpp (sha256 = LFS oid from the
//!   Hugging Face tree API).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::error::{AppError, AppResult};

pub struct Asset {
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

pub struct ModelSpec {
    pub id: &'static str,
    pub file: &'static str,
    pub asset: Asset,
}

pub const BIN: Asset = Asset {
    url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip",
    sha256: "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b",
    size: 9_168_428,
};

/// "Lightsper Model": the one local model. Large v3 Turbo, quantized (about
/// a third of the full download, near-identical accuracy), run with
/// Lightsper's own decoding: the chosen language framed first, a retry when
/// it answers in another one, the audio window sized to the dictation and
/// the personal dictionary as context. The id stays the model's own name
/// so existing installs keep their file.
pub const MODELS: [ModelSpec; 1] = [
    ModelSpec {
        id: "large-v3-turbo",
        file: "ggml-large-v3-turbo-q5_0.bin",
        asset: Asset {
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
            sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            size: 574_041_195,
        },
    },
];

pub fn model_spec(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.id == id)
}

/// Models the app offered before Lightsper Model, best first. One already on
/// disk keeps dictating until Lightsper Model is installed, then it is
/// deleted (it can always be downloaded again).
const LEGACY_FILES: [&str; 2] = ["ggml-small.bin", "ggml-base.bin"];

/// The model file a transcription should load, and whether it is one of the
/// older models: Lightsper Model when complete (`own_size` bytes), else
/// the best older model left on disk.
fn usable_model_in(models: &Path, own_size: u64) -> Option<(PathBuf, bool)> {
    let own = models.join(MODELS[0].file);
    if std::fs::metadata(&own).map(|m| m.len() == own_size).unwrap_or(false) {
        return Some((own, false));
    }
    LEGACY_FILES
        .iter()
        .map(|f| models.join(f))
        .find(|p| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false))
        .map(|p| (p, true))
}

/// Delete the older models; what is already gone is fine.
fn remove_legacy_in(models: &Path) {
    for f in LEGACY_FILES {
        if let Err(e) = remove_model_in(models, f) {
            log::warn!("could not delete the older model {f}: {e}");
        }
    }
}

#[cfg(windows)]
const CLI: &str = "whisper-cli.exe";
#[cfg(not(windows))]
const CLI: &str = "whisper-cli";

/// Arguments for one transcription. Output goes to `<out_base>.txt`.
pub fn cli_args(model: &Path, wav: &Path, out_base: &Path, language: &str, prompt: Option<&str>, threads: usize) -> Vec<String> {
    let lang = if matches!(language, "es" | "en" | "pt") { language } else { "auto" };
    let mut a: Vec<String> = vec![
        "-m".into(),
        model.to_string_lossy().into_owned(),
        "-f".into(),
        wav.to_string_lossy().into_owned(),
        "-l".into(),
        lang.into(),
        "-t".into(),
        threads.clamp(1, 16).to_string(),
        // One decoding path (greedy) instead of the default 5-wide beam
        // search, and flash attention: the same text, a fraction of the work.
        "-bs".into(),
        "1".into(),
        "-bo".into(),
        "1".into(),
        "-fa".into(),
        "-nt".into(),
        "-np".into(),
        "-sns".into(),
        "-otxt".into(),
        "-of".into(),
        out_base.to_string_lossy().into_owned(),
    ];
    if let Some(p) = prompt.map(str::trim).filter(|p| !p.is_empty()) {
        a.push("--prompt".into());
        a.push(p.to_string());
    }
    a
}

/// The encoder window for `secs` of audio, in frames (50 per second): the
/// audio plus about 4 s of margin, never under 384 (smaller windows cost
/// accuracy). None past what a full 30 s window (1500) holds. whisper
/// otherwise encodes 30 s whatever the length, which is most of the time a
/// short dictation takes on the CPU.
pub fn audio_ctx(secs: f32) -> Option<u32> {
    let frames = (secs * 50.0).ceil() as u32 + 192;
    (frames < 1500).then_some(frames.max(384))
}

/// Same run, JSON output with per-segment offsets (`<out_base>.json`).
pub fn cli_args_timed(model: &Path, wav: &Path, out_base: &Path, language: &str, prompt: Option<&str>, threads: usize) -> Vec<String> {
    cli_args(model, wav, out_base, language, prompt, threads)
        .into_iter()
        .filter(|a| a != "-nt")
        .map(|a| if a == "-otxt" { "-oj".to_string() } else { a })
        .collect()
}

/// whisper.cpp `-oj` output → sentences with their start time, without
/// non-speech markers.
pub fn parse_json_segments(body: &str) -> AppResult<Vec<super::Segment>> {
    let bad = || AppError::new("local_failed", "El motor local devolvió algo inesperado. Reintentá.");
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| bad().with_detail(e.to_string()))?;
    let items = v.get("transcription").and_then(|t| t.as_array()).ok_or_else(bad)?;
    Ok(items
        .iter()
        .filter_map(|it| {
            let from = it.get("offsets")?.get("from")?.as_u64()?;
            let text = parse_output(it.get("text")?.as_str()?);
            (!text.is_empty()).then(|| super::Segment::new(from, text))
        })
        .collect())
}

/// whisper.cpp text output → one paragraph, without non-speech markers.
pub fn parse_output(txt: &str) -> String {
    let re = regex::Regex::new(r"\[(?:BLANK_AUDIO|MUSIC|NO_SPEECH|SILENCE)\]|\((?:música|music|silencio)\)").expect("regex");
    let joined = txt.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    re.replace_all(&joined, "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Flatten a zip entry to a bare file name (also blocks `..` traversal).
pub fn zip_entry_name(entry: &str) -> Option<String> {
    if entry.ends_with('/') || entry.ends_with('\\') {
        return None;
    }
    let name = entry.rsplit(['/', '\\']).next()?.trim();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    Some(name.to_string())
}

// ------------------------------------------------------------ install ----

fn root(app: &AppHandle) -> PathBuf {
    crate::paths::tools_dir(app).join("whisper")
}

fn bin_dir(app: &AppHandle) -> PathBuf {
    root(app).join("bin")
}

fn models_dir(app: &AppHandle) -> PathBuf {
    root(app).join("models")
}

pub fn cli_path(app: &AppHandle) -> PathBuf {
    bin_dir(app).join(CLI)
}

/// The resident engine (super::resident), shipped in the same package.
pub fn server_path(app: &AppHandle) -> PathBuf {
    bin_dir(app).join(if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" })
}

pub fn model_path(app: &AppHandle, id: &str) -> Option<PathBuf> {
    model_spec(id).map(|m| models_dir(app).join(m.file))
}

fn model_ready(app: &AppHandle, id: &str) -> bool {
    match (model_spec(id), model_path(app, id)) {
        (Some(spec), Some(p)) => std::fs::metadata(p).map(|m| m.len() == spec.asset.size).unwrap_or(false),
        _ => false,
    }
}

pub fn is_installed(app: &AppHandle, id: &str) -> bool {
    cli_path(app).exists() && model_ready(app, id)
}

/// The model file transcriptions load: Lightsper Model, or an older one
/// still on disk until it is installed. None when nothing can transcribe.
pub fn usable_model(app: &AppHandle) -> Option<PathBuf> {
    if !cli_path(app).exists() {
        return None;
    }
    usable_model_in(&models_dir(app), MODELS[0].asset.size).map(|(p, _)| p)
}

static INSTALLING: AtomicBool = AtomicBool::new(false);
static LAST: parking_lot::Mutex<(Option<String>, Option<f64>, Option<String>)> = parking_lot::Mutex::new((None, None, None));

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelStatus {
    pub installed: bool,
    /// Lightsper Model is not in, but an older model still dictates.
    pub legacy: bool,
    pub model: String,
    pub size_bytes: u64,
    pub installing: bool,
    pub progress: Option<f64>,
    pub error: Option<String>,
}

pub fn status(app: &AppHandle) -> LocalModelStatus {
    status_for(app, None)
}

/// Status of `wanted` (or the selected model): Settings asks for the model
/// on screen, which may not be saved yet.
pub fn status_for(app: &AppHandle, wanted: Option<&str>) -> LocalModelStatus {
    let installing = INSTALLING.load(Ordering::SeqCst);
    let (busy_model, progress, error) = LAST.lock().clone();
    let model = if installing {
        busy_model.unwrap_or_default()
    } else {
        wanted
            .filter(|id| model_spec(id).is_some())
            .map(str::to_string)
            .unwrap_or_else(|| crate::settings::get(app).transcription.local_model)
    };
    let size_bytes = model_spec(&model).map(|m| m.asset.size).unwrap_or(0);
    let installed = is_installed(app, &model);
    let legacy = !installed
        && cli_path(app).exists()
        && usable_model_in(&models_dir(app), MODELS[0].asset.size).is_some_and(|(_, old)| old);
    LocalModelStatus {
        installed,
        legacy,
        model,
        size_bytes,
        installing,
        progress: if installing { progress } else { None },
        error,
    }
}

fn emit(app: &AppHandle) {
    let _ = app.emit("dictation:local-model", status(app));
}

async fn download(app: &AppHandle, asset: &Asset, dest: &Path, done_before: u64, total: u64) -> AppResult<()> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let part = dest.with_extension("part");
    let net_err =
        |e: reqwest::Error| AppError::new("download_failed", "No se pudo descargar el modelo. Revisá internet y reintentá.").with_detail(e.to_string());
    let resp = crate::net::client()
        .get(asset.url)
        .timeout(Duration::from_secs(3600))
        .send()
        .await
        .map_err(net_err)?;
    if !resp.status().is_success() {
        return Err(
            AppError::new("download_failed", "No se pudo descargar el modelo. Reintentá más tarde.").with_detail(format!(
                "HTTP {} {}",
                resp.status(),
                asset.url
            )),
        );
    }
    let mut file = tokio::fs::File::create(&part).await?;
    let mut hasher = Sha256::new();
    let mut got: u64 = 0;
    let mut last_emit = Instant::now();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(net_err)?;
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        got += chunk.len() as u64;
        if last_emit.elapsed() > Duration::from_millis(120) {
            last_emit = Instant::now();
            LAST.lock().1 = Some(((done_before + got) as f64 / total.max(1) as f64).min(1.0));
            emit(app);
        }
    }
    file.flush().await?;
    drop(file);
    let digest = format!("{:x}", hasher.finalize());
    if digest != asset.sha256 || got != asset.size {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(AppError::new("checksum", "La descarga llegó dañada. Reintentá la instalación.").with_detail(format!("sha256 {digest}, {got} bytes")));
    }
    tokio::fs::rename(&part, dest).await?;
    Ok(())
}

fn extract_zip(zip_path: &Path, dir: &Path) -> AppResult<()> {
    let f = std::fs::File::open(zip_path)?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| AppError::new("unzip", "No se pudo abrir el motor descargado. Reintentá.").with_detail(e.to_string()))?;
    std::fs::create_dir_all(dir)?;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| AppError::internal(e))?;
        let Some(name) = zip_entry_name(entry.name()) else { continue };
        let mut out = std::fs::File::create(dir.join(name))?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

async fn install_inner(app: &AppHandle, id: &str) -> AppResult<()> {
    if cfg!(not(windows)) {
        return Err(AppError::new("local_unsupported", "El motor local todavía no está disponible en este sistema."));
    }
    let spec = model_spec(id).ok_or_else(|| AppError::bad_args(format!("modelo desconocido: {id}")))?;
    let need_bin = !cli_path(app).exists();
    let need_model = !model_ready(app, id);
    let total = if need_bin { BIN.size } else { 0 } + if need_model { spec.asset.size } else { 0 };
    let mut done = 0;
    if need_bin {
        let zip_path = root(app).join("whisper-bin.zip");
        std::fs::create_dir_all(root(app))?;
        download(app, &BIN, &zip_path, 0, total).await?;
        let (zp, bd) = (zip_path.clone(), bin_dir(app));
        tokio::task::spawn_blocking(move || extract_zip(&zp, &bd)).await.map_err(AppError::internal)??;
        let _ = std::fs::remove_file(&zip_path);
        if !cli_path(app).exists() {
            return Err(AppError::new(
                "local_bin_missing",
                "El paquete descargado no trae whisper-cli. Reintentá más tarde.",
            ));
        }
        done += BIN.size;
    }
    if need_model {
        std::fs::create_dir_all(models_dir(app))?;
        let dest = model_path(app, id).expect("known model");
        download(app, &spec.asset, &dest, done, total).await?;
    }
    Ok(())
}

pub async fn install(app: &AppHandle, id: &str) -> AppResult<bool> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err(AppError::new("busy", "Ya se está instalando un modelo."));
    }
    *LAST.lock() = (Some(id.to_string()), Some(0.0), None);
    emit(app);
    let res = install_inner(app, id).await;
    INSTALLING.store(false, Ordering::SeqCst);
    match &res {
        Ok(()) => {
            LAST.lock().2 = None;
            // The server may hold an older model; it starts again with this one.
            super::resident::stop().await;
            remove_legacy_in(&models_dir(app));
            if crate::settings::get(app).transcription.local_model != id {
                let id = id.to_string();
                let _ = crate::settings::mutate(app, |s| s.transcription.local_model = id);
            }
            log::info!("local whisper model '{id}' installed");
        }
        Err(e) => {
            LAST.lock().2 = Some(e.message.clone());
            log::warn!("local model install: {e}");
        }
    }
    emit(app);
    // The one place a download ends (a second start was refused above), so
    // the toast fires once per download, whether or not a guide is open.
    match &res {
        Ok(()) => crate::toast::success(app, ready_toast()),
        Err(e) => crate::toast::error(app, &failed_toast(&e.message)),
    }
    res.map(|_| true)
}

/// Delete one model file; the engine and the other models stay.
fn remove_model_in(models: &std::path::Path, file: &str) -> std::io::Result<()> {
    match std::fs::remove_file(models.join(file)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Remove the selected local model (not the engine or other models).
pub fn remove(app: &AppHandle) -> AppResult<bool> {
    if INSTALLING.load(Ordering::SeqCst) {
        return Err(AppError::new("busy", "Esperá a que termine la instalación."));
    }
    let id = crate::settings::get(app).transcription.local_model;
    if let Some(spec) = model_spec(&id) {
        remove_model_in(&models_dir(app), spec.file)?;
    }
    remove_legacy_in(&models_dir(app));
    *LAST.lock() = (None, None, None);
    super::resident::stop_soon();
    emit(app);
    Ok(true)
}

// ---------------------------------------------------------------- run ----

pub fn missing() -> AppError {
    AppError::new("local_model_missing", "Instalá el modelo local en Configuración › Transcripción.")
}

/// What a transcription finds when it asks for the local model (the
/// dictation hotkey, the recorder's retry, a file or a video): the model is
/// there, it is still downloading (with the share done when it is known), or
/// nothing is installed and nothing is downloading.
fn gate(installed: bool, installing: bool, progress: Option<f64>) -> AppResult<()> {
    if installed {
        return Ok(());
    }
    if !installing {
        return Err(missing());
    }
    let message = match progress {
        Some(p) => format!("El modelo local todavía se está descargando ({} %). Probá de nuevo en un momento.", percent(p)),
        None => "El modelo local todavía se está descargando. Probá de nuevo en un momento.".to_string(),
    };
    Err(AppError::new("local_model_downloading", message))
}

/// The same percentage Settings shows for the download (`Math.round(p * 100)`).
fn percent(progress: f64) -> u32 {
    (progress.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Ok when the model can transcribe now; otherwise the error to show.
pub fn ensure_ready(app: &AppHandle, _id: &str) -> AppResult<()> {
    // The download state is read before the disk is checked, so a download
    // that ends between the two answers "ready" (or "downloading" once
    // more), not "missing".
    let installing = INSTALLING.load(Ordering::SeqCst);
    let progress = LAST.lock().1;
    gate(usable_model(app).is_some(), installing, progress)
}

/// Toast text when a download ends well.
fn ready_toast() -> &'static str {
    "El modelo local ya está listo."
}

/// Toast text when a download fails: what it is about, then the cause as
/// the download reported it, which is already a full sentence with its own
/// advice. Nothing else is added: a toast shows two lines at most.
fn failed_toast(cause: &str) -> String {
    let cause = cause.trim();
    let stop = if cause.ends_with(['.', '!', '?', '…']) { "" } else { "." };
    format!("Modelo local: {cause}{stop}")
}

/// Files deleted when dropped.
struct TempFiles(Vec<PathBuf>);

impl Drop for TempFiles {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Delete what an interrupted transcription left in `dir` (`whisper-*`).
pub fn cleanup_temp(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("whisper-"))
        .filter(|e| std::fs::remove_file(e.path()).is_ok())
        .count()
}

/// How long a model read stays useful before the OS may have dropped it.
pub const MODEL_WARM_EVERY: Duration = Duration::from_secs(600);

static MODEL_WARMED: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);

pub fn model_needs_warm(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|t| now.duration_since(t) >= MODEL_WARM_EVERY)
}

/// Read the model file once in the background when a dictation starts, so
/// whisper-cli (which loads the model on every run) finds it in the OS file
/// cache instead of the disk. The user's speech hides the cost. Cheaper
/// stand-in for a resident whisper process (audit D9).
pub fn prewarm_model(app: &AppHandle) {
    // The model starts loading in the resident engine while you speak.
    super::resident::warm(app);
    {
        let mut last = MODEL_WARMED.lock();
        let now = Instant::now();
        if !model_needs_warm(*last, now) {
            return;
        }
        *last = Some(now);
    }
    let Some(path) = usable_model(app) else { return };
    let _ = std::thread::Builder::new().name("ct-whisper-warm".into()).spawn(move || {
        use std::io::Read;
        let t0 = Instant::now();
        let Ok(mut f) = std::fs::File::open(&path) else { return };
        let mut buf = vec![0u8; 4 << 20];
        let mut total = 0u64;
        while let Ok(n) = f.read(&mut buf) {
            if n == 0 {
                break;
            }
            total += n as u64;
        }
        log::info!("whisper.cpp: model warmed ({} MB in {} ms)", total >> 20, t0.elapsed().as_millis());
    });
}

/// Transcribe 16 kHz samples with whisper-cli.
/// Run whisper-cli on `samples16k` with the args `make_args` builds, and
/// return the body of `<out_base>.<ext>`.
async fn run_cli(
    app: &AppHandle,
    samples16k: &[f32],
    make_args: impl FnOnce(&Path, &Path, &Path, usize) -> Vec<String>,
    ext: &str,
) -> AppResult<String> {
    let Some(model) = usable_model(app) else {
        return Err(missing());
    };
    let tmp = crate::paths::temp_dir(app);
    let stem = format!("whisper-{}", uuid::Uuid::new_v4());
    let wav = tmp.join(format!("{stem}.wav"));
    let out_base = tmp.join(&stem);
    // Removed when this future ends, also when a cancelled dictation drops it.
    let _cleanup = TempFiles(vec![wav.clone(), out_base.with_extension(ext)]);
    tokio::fs::write(&wav, super::dsp::wav_bytes(samples16k)).await?;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let mut cmd = tokio::process::Command::new(cli_path(app));
    let secs = samples16k.len() as f32 / super::dsp::RATE as f32;
    cmd.args(make_args(&model, &wav, &out_base, threads));
    if let Some(ac) = audio_ctx(secs) {
        cmd.args(["-ac".to_string(), ac.to_string()]);
    }
    cmd
        .current_dir(bin_dir(app))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let t0 = Instant::now();
    let run = cmd.output();
    let output = tokio::time::timeout(Duration::from_secs_f32(60.0 + secs * 3.0), run)
        .await
        .map_err(|_| AppError::new("timeout", "El motor local tardó demasiado. Probá con un audio más corto."))?
        .map_err(|e| AppError::new("local_failed", "No se pudo iniciar el motor local. Reinstalalo en Configuración.").with_detail(e.to_string()));
    let _ = tokio::fs::remove_file(&wav).await;
    let output = output?;
    let txt_path = out_base.with_extension(ext);
    let txt = tokio::fs::read_to_string(&txt_path).await.unwrap_or_default();
    let _ = tokio::fs::remove_file(&txt_path).await;
    if !output.status.success() {
        let err: String = String::from_utf8_lossy(&output.stderr)
            .chars()
            .rev()
            .take(400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(AppError::new("local_failed", "El motor local falló. Reintentá o reinstalá el modelo.").with_detail(err));
    }
    log::info!("whisper.cpp: {:.1}s audio in {} ms", secs, t0.elapsed().as_millis());
    Ok(txt)
}

/// The context (vocabulary, end of the last dictation) opens with a line in
/// the chosen language: a bare English word list pulls Large v3 Turbo into
/// translating Spanish speech to English.
pub fn frame_prompt(language: &str, prompt: &str) -> String {
    match language {
        "es" => format!("Transcripción en español. {prompt}"),
        "pt" => format!("Transcrição em português. {prompt}"),
        _ => prompt.to_string(),
    }
}

const EN_WORDS: [&str; 22] = [
    "the", "and", "is", "are", "to", "of", "you", "that", "we", "it", "this", "with", "for", "should", "have", "i", "my", "was",
    "not", "what", "be", "they",
];
const ES_WORDS: [&str; 24] = [
    "de", "que", "el", "la", "y", "en", "los", "las", "es", "un", "una", "por", "con", "para", "no", "lo", "se", "al", "del", "mi",
    "a", "me", "te", "hoy",
];
const PT_WORDS: [&str; 20] = [
    "de", "que", "o", "a", "e", "em", "os", "as", "é", "um", "uma", "para", "com", "não", "do", "da", "no", "na", "eu", "se",
];

/// The text came back in English when the chosen language is Spanish or
/// Portuguese: far more English function words than ones of that language.
/// Product names in English don't count (they are not function words).
pub fn wrong_language(language: &str, text: &str) -> bool {
    let own: &[&str] = match language {
        "es" => &ES_WORDS,
        "pt" => &PT_WORDS,
        _ => return false,
    };
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.len() < 5 {
        return false;
    }
    let en = words.iter().filter(|w| EN_WORDS.contains(&w.as_str())).count();
    let mine = words.iter().filter(|w| own.contains(&w.as_str())).count();
    en >= 3 && en > mine * 2
}

pub async fn transcribe(app: &AppHandle, samples16k: &[f32], language: &str, prompt: Option<&str>) -> AppResult<String> {
    let framed = prompt.map(|p| frame_prompt(language, p));
    let text = run_text(app, samples16k, language, framed.as_deref()).await?;
    if prompt.is_some() && wrong_language(language, &text) {
        // Still translated: once more without the context that pulled it.
        log::warn!("whisper.cpp: answer came back in another language; retrying without context");
        return run_text(app, samples16k, language, None).await;
    }
    Ok(text)
}

/// Plain text for `samples16k`: the resident engine when it is available,
/// else a one-shot CLI run.
async fn run_text(app: &AppHandle, samples16k: &[f32], language: &str, prompt: Option<&str>) -> AppResult<String> {
    let secs = samples16k.len() as f32 / super::dsp::RATE as f32;
    let t0 = Instant::now();
    let wav = super::dsp::wav_bytes(samples16k);
    if let Some(r) = super::resident::transcribe(app, wav, language, prompt, audio_ctx(secs), secs).await {
        match r {
            Ok(txt) => {
                log::info!("whisper-server: {:.1}s audio in {} ms", secs, t0.elapsed().as_millis());
                return Ok(parse_output(&txt));
            }
            Err(e) => log::warn!("whisper-server: {}; using the CLI", e.message),
        }
    }
    let txt = run_cli(app, samples16k, |m, w, o, t| cli_args(m, w, o, language, prompt, t), "txt").await?;
    Ok(parse_output(&txt))
}

/// Like `transcribe`, with the start time of each sentence (ms).
pub async fn transcribe_timed(app: &AppHandle, samples16k: &[f32], language: &str, prompt: Option<&str>) -> AppResult<Vec<super::Segment>> {
    let framed = prompt.map(|p| frame_prompt(language, p));
    let prompt = framed.as_deref();
    let json = run_cli(app, samples16k, |m, w, o, t| cli_args_timed(m, w, o, language, prompt, t), "json").await?;
    parse_json_segments(&json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_model_is_ready_whatever_the_download_state() {
        assert!(gate(true, false, None).is_ok());
        assert!(gate(true, true, Some(0.4)).is_ok());
        assert!(gate(true, true, None).is_ok());
    }

    #[test]
    fn a_running_download_says_so_with_the_percentage_settings_shows() {
        let e = gate(false, true, Some(0.426)).unwrap_err();
        assert_eq!(e.code, "local_model_downloading");
        assert_eq!(e.message, "El modelo local todavía se está descargando (43 %). Probá de nuevo en un momento.");
        let e = gate(false, true, Some(0.0)).unwrap_err();
        assert!(e.message.contains("(0 %)"), "{}", e.message);
        let e = gate(false, true, Some(1.0)).unwrap_err();
        assert!(e.message.contains("(100 %)"), "{}", e.message);
    }

    #[test]
    fn a_download_without_a_known_progress_makes_up_no_number() {
        let e = gate(false, true, None).unwrap_err();
        assert_eq!(e.code, "local_model_downloading");
        assert_eq!(e.message, "El modelo local todavía se está descargando. Probá de nuevo en un momento.");
        assert!(!e.message.chars().any(|c| c.is_ascii_digit()), "{}", e.message);
    }

    #[test]
    fn with_no_model_and_no_download_the_answer_is_the_old_one() {
        let e = gate(false, false, None).unwrap_err();
        let old = missing();
        assert_eq!(e.code, "local_model_missing");
        assert_eq!(e.code, old.code);
        assert_eq!(e.message, old.message);
        assert_eq!(e.message, "Instalá el modelo local en Configuración › Transcripción.");
        // A stale progress value from a finished download changes nothing.
        let e = gate(false, false, Some(0.7)).unwrap_err();
        assert_eq!(e.code, "local_model_missing");
    }

    #[test]
    fn the_toasts_say_what_happened() {
        assert_eq!(ready_toast(), "El modelo local ya está listo.");
        assert_eq!(
            failed_toast("No se pudo descargar el modelo. Revisá internet y reintentá."),
            "Modelo local: No se pudo descargar el modelo. Revisá internet y reintentá."
        );
        // A cause that comes without a final stop gets one.
        assert_eq!(failed_toast("Algo salió mal"), "Modelo local: Algo salió mal.");
        assert_eq!(failed_toast("  Algo salió mal  "), "Modelo local: Algo salió mal.");
    }

    #[test]
    fn the_failure_toast_fits_the_two_lines_a_toast_shows() {
        // toast.css clamps a toast to two lines. Measured with the app's
        // font, 91 characters of this kind of text fit and 93 do not; the
        // longest cause a download reports today is the one below.
        let longest = "El paquete descargado no trae whisper-cli. Reintentá más tarde.";
        assert!(failed_toast(longest).chars().count() <= 90, "{}", failed_toast(longest));
    }

    fn scratch_models(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ct-local-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_model_from_before_keeps_dictating_until_lightsper_model_is_in() {
        let models = scratch_models("legacy");
        assert_eq!(usable_model_in(&models, 3), None);
        std::fs::write(models.join("ggml-base.bin"), b"b").unwrap();
        assert_eq!(usable_model_in(&models, 3), Some((models.join("ggml-base.bin"), true)));
        // Small was the better of the two older models.
        std::fs::write(models.join("ggml-small.bin"), b"s").unwrap();
        assert_eq!(usable_model_in(&models, 3), Some((models.join("ggml-small.bin"), true)));
        // A half-downloaded Lightsper Model is not used yet.
        let own = models.join(MODELS[0].file);
        std::fs::write(&own, b"ab").unwrap();
        assert_eq!(usable_model_in(&models, 3), Some((models.join("ggml-small.bin"), true)));
        std::fs::write(&own, b"abc").unwrap();
        assert_eq!(usable_model_in(&models, 3), Some((own, false)));
        std::fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn older_models_go_once_lightsper_model_is_in() {
        let models = scratch_models("cleanup");
        std::fs::write(models.join("ggml-base.bin"), b"b").unwrap();
        std::fs::write(models.join("ggml-small.bin"), b"s").unwrap();
        std::fs::write(models.join(MODELS[0].file), b"abc").unwrap();
        remove_legacy_in(&models);
        assert!(!models.join("ggml-base.bin").exists());
        assert!(!models.join("ggml-small.bin").exists());
        assert!(models.join(MODELS[0].file).exists());
        remove_legacy_in(&models); // nothing left to remove is fine
        std::fs::remove_dir_all(&models).unwrap();
    }

    #[test]
    fn removing_a_model_keeps_the_engine_and_other_models() {
        let dir = std::env::temp_dir().join(format!("ct-local-rm-{}", std::process::id()));
        let models = dir.join("models");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin").join("cli.exe"), b"x").unwrap();
        std::fs::write(models.join("a.bin"), b"a").unwrap();
        std::fs::write(models.join("b.bin"), b"b").unwrap();
        remove_model_in(&models, "a.bin").unwrap();
        assert!(!models.join("a.bin").exists());
        assert!(models.join("b.bin").exists());
        assert!(dir.join("bin").join("cli.exe").exists());
        // Removing what is already gone is fine.
        remove_model_in(&models, "a.bin").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lightsper_model_is_the_only_local_model() {
        assert_eq!(MODELS.len(), 1);
        assert_eq!(model_spec("large-v3-turbo").unwrap().file, "ggml-large-v3-turbo-q5_0.bin");
        assert!(model_spec("small").is_none());
        assert!(model_spec("base").is_none());
        assert!(model_spec("tiny").is_none());
        assert!(MODELS.iter().all(|m| m.asset.sha256.len() == 64 && m.asset.url.ends_with(m.file)));
        assert_eq!(BIN.sha256.len(), 64);
    }

    #[test]
    fn a_short_dictation_is_encoded_in_a_window_its_size() {
        // whisper encodes 30 s (1500 frames) whatever the length: a 1 s
        // dictation paid the same as a 30 s one.
        assert_eq!(audio_ctx(1.2), Some(384));
        assert_eq!(audio_ctx(9.0), Some(642));
        assert_eq!(audio_ctx(20.0), Some(1192));
        assert_eq!(audio_ctx(26.5), None);
        assert_eq!(audio_ctx(45.0), None);
    }

    #[test]
    fn the_context_is_framed_in_the_chosen_language() {
        // An English word list on its own pulls Turbo into translating.
        assert_eq!(frame_prompt("es", "Lightsper, GitHub"), "Transcripción en español. Lightsper, GitHub");
        assert_eq!(frame_prompt("pt", "GitHub"), "Transcrição em português. GitHub");
        assert_eq!(frame_prompt("en", "GitHub"), "GitHub");
        assert_eq!(frame_prompt("auto", "GitHub"), "GitHub");
    }

    #[test]
    fn an_answer_in_english_for_spanish_speech_is_caught() {
        assert!(wrong_language("es", "I think that we should send the report to the team today"));
        assert!(!wrong_language("es", "Creo que tenemos que mandar el informe al equipo hoy"));
        // Spanish with English product names is still Spanish.
        assert!(!wrong_language("es", "Abrí GitHub y subí el pull request de Lightsper a la rama"));
        // Too short to tell, or no language to check.
        assert!(!wrong_language("es", "OK"));
        assert!(!wrong_language("en", "I think that we should send it"));
        assert!(!wrong_language("auto", "I think that we should send it"));
        assert!(wrong_language("pt", "I think that we should send the report to the team"));
    }

    #[test]
    fn decoding_takes_one_path_with_flash_attention() {
        // whisper-cli defaults to a 5-wide beam search: several times the
        // decoding work of greedy, for no gain a dictation can hear.
        for a in [
            cli_args(Path::new("m"), Path::new("a"), Path::new("o"), "es", None, 4),
            cli_args_timed(Path::new("m"), Path::new("a"), Path::new("o"), "es", None, 4),
        ] {
            let s = a.join(" ");
            assert!(s.contains("-bs 1 -bo 1"), "{s}");
            assert!(a.iter().any(|x| x == "-fa"), "{s}");
        }
    }

    #[test]
    fn cli_args_have_required_flags() {
        let a = cli_args(Path::new("m.bin"), Path::new("a.wav"), Path::new("out"), "es", Some("Whisper"), 6);
        let s = a.join(" ");
        assert!(s.starts_with("-m m.bin -f a.wav -l es -t 6"), "{s}");
        for flag in ["-nt", "-np", "-otxt", "-sns"] {
            assert!(a.iter().any(|x| x == flag), "missing {flag}");
        }
        let of = a.iter().position(|x| x == "-of").unwrap();
        assert_eq!(a[of + 1], "out");
        let p = a.iter().position(|x| x == "--prompt").unwrap();
        assert_eq!(a[p + 1], "Whisper");
    }

    #[test]
    fn cli_args_auto_language_and_no_prompt() {
        let a = cli_args(Path::new("m"), Path::new("a"), Path::new("o"), "auto", None, 64);
        let l = a.iter().position(|x| x == "-l").unwrap();
        assert_eq!(a[l + 1], "auto");
        assert!(!a.iter().any(|x| x == "--prompt"));
        let t = a.iter().position(|x| x == "-t").unwrap();
        assert_eq!(a[t + 1], "16");
    }

    #[test]
    fn timed_cli_args_output_json_with_timestamps() {
        let a = cli_args_timed(Path::new("m.bin"), Path::new("a.wav"), Path::new("out"), "es", None, 6);
        assert!(a.iter().any(|x| x == "-oj"), "missing -oj");
        for flag in ["-nt", "-otxt"] {
            assert!(!a.iter().any(|x| x == flag), "unexpected {flag}");
        }
        let of = a.iter().position(|x| x == "-of").unwrap();
        assert_eq!(a[of + 1], "out");
    }

    #[test]
    fn whisper_json_becomes_segments_without_markers() {
        let body = r#"{"result":{"language":"es"},"transcription":[
            {"timestamps":{"from":"00:00:00,000","to":"00:00:02,000"},"offsets":{"from":0,"to":2000},"text":" Hola."},
            {"timestamps":{"from":"00:00:02,000","to":"00:00:04,000"},"offsets":{"from":2000,"to":4000},"text":" [BLANK_AUDIO]"},
            {"timestamps":{"from":"00:00:04,000","to":"00:00:09,000"},"offsets":{"from":4000,"to":9000},"text":" Abro el menú."}]}"#;
        let s = parse_json_segments(body).unwrap();
        assert_eq!(s, vec![super::super::Segment::new(0, "Hola."), super::super::Segment::new(4000, "Abro el menú.")]);
    }

    #[test]
    fn parse_output_joins_lines_and_drops_markers() {
        assert_eq!(parse_output(" Hola mundo.\n\n [BLANK_AUDIO]\n Segunda línea. \n"), "Hola mundo. Segunda línea.");
        assert_eq!(parse_output("[BLANK_AUDIO]"), "");
    }

    #[test]
    fn zip_entries_are_flattened_safely() {
        assert_eq!(zip_entry_name("Release/whisper-cli.exe").as_deref(), Some("whisper-cli.exe"));
        assert_eq!(zip_entry_name("ggml.dll").as_deref(), Some("ggml.dll"));
        assert_eq!(zip_entry_name("../../evil.dll").as_deref(), Some("evil.dll"));
        assert_eq!(zip_entry_name("a\\b\\c.dll").as_deref(), Some("c.dll"));
        assert_eq!(zip_entry_name("Release/"), None);
        assert_eq!(zip_entry_name("x/.."), None);
    }

    #[test]
    fn dropping_the_guard_deletes_the_temp_files() {
        let dir = std::env::temp_dir().join(format!("ct-local-tmp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("whisper-1.wav"), dir.join("whisper-1.txt"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        drop(TempFiles(vec![a.clone(), b.clone(), dir.join("never-created.json")]));
        assert!(!a.exists() && !b.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn startup_cleanup_only_touches_whisper_temp_files() {
        let dir = std::env::temp_dir().join(format!("ct-local-clean-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("whisper-9.wav"), b"x").unwrap();
        std::fs::write(dir.join("whisper-9.json"), b"x").unwrap();
        std::fs::write(dir.join("other.tmp"), b"x").unwrap();
        assert_eq!(cleanup_temp(&dir), 2);
        assert!(dir.join("other.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_model_is_read_again_only_after_a_while() {
        let now = Instant::now();
        assert!(model_needs_warm(None, now));
        assert!(!model_needs_warm(Some(now - Duration::from_secs(60)), now));
        assert!(model_needs_warm(Some(now - MODEL_WARM_EVERY), now));
    }
}
