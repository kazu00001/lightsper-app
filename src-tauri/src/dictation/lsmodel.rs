//! Lightsper Model, the local engine: NVIDIA Parakeet TDT 0.6B v3 (int8,
//! CC BY 4.0) run by sherpa-onnx inside the app, with Lightsper's own
//! decoding: the personal dictionary is pushed into the search (hotwords)
//! and fixed by sound afterwards (`soundfix`).
//!
//! It is installed part by part from a manifest (`PARTS`): a new model
//! version downloads only the parts whose hash changed, and the parts in
//! use keep dictating until the new ones are complete.
//!
//! The engine libraries come with the model, not with the app: the app
//! loads them on first use (delay-loaded, see build.rs), so the installer
//! does not grow and an app without the model never touches them.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use super::dsp::{ChunkCfg, RATE};
use super::local::Asset;
use super::Segment;
use crate::error::{AppError, AppResult};

/// The model version this app installs ("Lightsper Model v1").
pub const VERSION: &str = "v1";

pub struct Part {
    pub name: &'static str,
    pub asset: Asset,
}

/// The part that carries the engine libraries (an archive).
pub const ENGINE: &str = "engine";

/// Lightsper Model v1. A later version changes the parts it changes; the
/// others keep their hash and are not downloaded again.
pub const PARTS: [Part; 5] = [
    Part {
        name: ENGINE,
        asset: Asset {
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-lib.tar.bz2",
            sha256: "895a0160132486804490370626028fc97eac9c2fa3fcf6284b838ebbe4d15050",
            size: 8_720_908,
        },
    },
    Part {
        name: "encoder.int8.onnx",
        asset: Asset {
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/encoder.int8.onnx",
            sha256: "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479",
            size: 652_282_294,
        },
    },
    Part {
        name: "decoder.int8.onnx",
        asset: Asset {
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/decoder.int8.onnx",
            sha256: "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
            size: 11_845_274,
        },
    },
    Part {
        name: "joiner.int8.onnx",
        asset: Asset {
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/joiner.int8.onnx",
            sha256: "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
            size: 6_355_277,
        },
    },
    Part {
        name: "tokens.txt",
        asset: Asset {
            url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8/tokens.txt",
            sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
            size: 93_939,
        },
    },
];

/// The libraries taken from the engine part.
const ENGINE_FILES: [&str; 3] = ["onnxruntime.dll", "onnxruntime_providers_shared.dll", "sherpa-onnx-c-api.dll"];

/// How hard dictionary words are pushed into the search. Measured: 3 helps
/// names without inventing words in silences; 7 wrote "Slack" dozens of
/// times over silence.
const HOTWORD_SCORE: f32 = 3.0;

/// The model reads at most this much audio at once (longer audio is cut at
/// a pause): memory stays flat however long the file.
const PIECE: ChunkCfg = ChunkCfg {
    min: 15 * RATE as usize,
    max: 30 * RATE as usize,
    search: 8 * RATE as usize,
};

/// What is installed: the version and the hash of each part on disk.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    pub parts: BTreeMap<String, String>,
}

/// Parts to download: not on disk, or on disk with another hash.
pub fn plan<'a>(record: &Record, parts: &'a [Part], present: &dyn Fn(&Part) -> bool) -> Vec<&'a Part> {
    parts
        .iter()
        .filter(|p| !present(p) || record.parts.get(p.name).map(String::as_str) != Some(p.asset.sha256))
        .collect()
}

/// A complete model to dictate with: every part recorded and on disk, an
/// older version of a part included.
pub fn usable(record: &Record, parts: &[Part], present: &dyn Fn(&Part) -> bool) -> bool {
    parts.iter().all(|p| record.parts.contains_key(p.name) && present(p))
}

/// The engine library an archive entry carries, if it is one we use.
pub fn engine_file(entry: &str) -> Option<&'static str> {
    let name = entry.rsplit(['/', '\\']).next()?;
    ENGINE_FILES.iter().copied().find(|f| *f == name)
}

/// Dictionary words in the model's own pieces ("▁Li g hts per"), one per
/// word, separated by "/". Words the pieces cannot spell are left out.
pub fn hotwords(words: &[String], pieces: &HashSet<String>) -> String {
    words.iter().filter_map(|w| spell(w.trim(), pieces)).collect::<Vec<_>>().join("/")
}

/// One word in pieces, longest piece first; None when a letter has none.
fn spell(word: &str, pieces: &HashSet<String>) -> Option<String> {
    if word.is_empty() {
        return None;
    }
    let s: Vec<char> = format!("▁{}", word.split_whitespace().collect::<Vec<_>>().join("▁")).chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let piece = (i + 1..=s.len()).rev().map(|j| s[i..j].iter().collect::<String>()).find(|p| pieces.contains(p))?;
        i += piece.chars().count();
        out.push(piece);
    }
    Some(out.join(" "))
}

/// Sentences with their start (ms from `offset_ms`), from the model's
/// tokens (" Hola" opens a word) and their times in seconds.
pub fn sentences(tokens: &[String], times: &[f32], offset_ms: u64) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut start: Option<f32> = None;
    let mut flush = |text: &mut String, start: &mut Option<f32>| {
        let t = text.trim();
        if t.chars().any(char::is_alphanumeric) {
            let at = start.unwrap_or(0.0).max(0.0);
            out.push(Segment::new(offset_ms + (at * 1000.0).round() as u64, t));
        }
        text.clear();
        *start = None;
    };
    for (i, tok) in tokens.iter().enumerate() {
        if start.is_none() && !tok.trim().is_empty() {
            start = times.get(i).copied();
        }
        text.push_str(tok);
        if tok.trim_end().ends_with(['.', '?', '!', '…']) {
            flush(&mut text, &mut start);
        }
    }
    flush(&mut text, &mut start);
    out
}

/// Bytes the whole model takes on disk.
pub fn size() -> u64 {
    PARTS.iter().map(|p| p.asset.size).sum()
}

// -------------------------------------------------------------- disk ----

fn root(app: &AppHandle) -> PathBuf {
    crate::paths::tools_dir(app).join("lightsper-model")
}

fn record_path(root: &Path) -> PathBuf {
    root.join("installed.json")
}

/// Each engine version has its own folder: a loaded library cannot be
/// replaced, so a new one goes next to it and is used from the next start.
fn engine_dir(root: &Path, sha256: &str) -> PathBuf {
    root.join(format!("engine-{}", &sha256[..sha256.len().min(12)]))
}

fn read_record(root: &Path) -> Record {
    std::fs::read(record_path(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_record(root: &Path, record: &Record) -> AppResult<()> {
    let tmp = root.join("installed.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(record).map_err(AppError::internal)?)?;
    std::fs::rename(&tmp, record_path(root))?;
    Ok(())
}

fn present(root: &Path, record: &Record, part: &Part) -> bool {
    if part.name == ENGINE {
        return record.parts.get(ENGINE).is_some_and(|h| ENGINE_FILES.iter().all(|f| engine_dir(root, h).join(f).is_file()));
    }
    std::fs::metadata(root.join(part.name)).is_ok_and(|m| m.len() > 0)
}

/// A complete model is on disk (it may be an older version).
pub fn is_usable(app: &AppHandle) -> bool {
    let root = root(app);
    let record = read_record(&root);
    usable(&record, &PARTS, &|p| present(&root, &record, p))
}

/// The version on disk ("v1"), or None when there is no complete model.
pub fn installed_version(app: &AppHandle) -> Option<String> {
    let root = root(app);
    let record = read_record(&root);
    if !usable(&record, &PARTS, &|p| present(&root, &record, p)) {
        return None;
    }
    Some(if record.version.is_empty() { VERSION.to_string() } else { record.version })
}

/// Bytes a complete model still has to download to be this version.
pub fn pending_bytes(app: &AppHandle) -> u64 {
    let root = root(app);
    let record = read_record(&root);
    plan(&record, &PARTS, &|p| present(&root, &record, p)).iter().map(|p| p.asset.size).sum()
}

/// Download the parts this version needs, then put them in place. A
/// model already in use keeps dictating while the new parts download.
pub async fn install(app: &AppHandle) -> AppResult<()> {
    let root = root(app);
    std::fs::create_dir_all(&root)?;
    let mut record = read_record(&root);
    let todo: Vec<&'static Part> = plan(&record, &PARTS, &|p| present(&root, &record, p));
    let total: u64 = todo.iter().map(|p| p.asset.size).sum();
    let mut done = 0;
    let mut staged = Vec::new();
    for p in todo {
        let tmp = root.join(format!("{}.download", p.name));
        super::local::download(app, &p.asset, &tmp, done, total).await?;
        done += p.asset.size;
        staged.push((p, tmp));
    }
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        // A loaded model is let go first, and no transcription starts
        // until every part is in place.
        let mut engine = LOADED.lock();
        *engine = None;
        for (p, tmp) in staged {
            if p.name == ENGINE {
                extract_engine(&tmp, &engine_dir(&root, p.asset.sha256))?;
                let _ = std::fs::remove_file(&tmp);
            } else {
                let dest = root.join(p.name);
                let _ = std::fs::remove_file(&dest);
                std::fs::rename(&tmp, &dest)?;
            }
            record.parts.insert(p.name.to_string(), p.asset.sha256.to_string());
            write_record(&root, &record)?;
        }
        record.version = VERSION.to_string();
        write_record(&root, &record)?;
        drop(engine);
        remove_old_engines(&root, &record);
        Ok(())
    })
    .await
    .map_err(AppError::internal)??;
    Ok(())
}

fn extract_engine(archive: &Path, dir: &Path) -> AppResult<()> {
    let broken = |e: std::io::Error| AppError::new("unzip", "No se pudo abrir el motor descargado. Reintentá.").with_detail(e.to_string());
    std::fs::create_dir_all(dir)?;
    let file = std::io::BufReader::new(std::fs::File::open(archive)?);
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(file));
    for entry in tar.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        let path = entry.path().map_err(broken)?.to_string_lossy().into_owned();
        if let Some(name) = engine_file(&path) {
            let mut out = std::fs::File::create(dir.join(name))?;
            std::io::copy(&mut entry, &mut out).map_err(broken)?;
        }
    }
    if ENGINE_FILES.iter().all(|f| dir.join(f).is_file()) {
        Ok(())
    } else {
        Err(AppError::new("local_bin_missing", "El paquete descargado no trae el motor. Reintentá más tarde."))
    }
}

/// Engine folders of older versions; one still loaded stays until the next start.
fn remove_old_engines(root: &Path, record: &Record) {
    let keep = record.parts.get(ENGINE).map(|h| engine_dir(root, h));
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with("engine-") && Some(&p) != keep.as_ref() {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

/// Delete the model. The engine library, if loaded, goes at the next start.
pub fn remove(app: &AppHandle) -> AppResult<()> {
    unload();
    let root = root(app);
    match std::fs::remove_file(record_path(&root)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
    Ok(())
}

/// At start: what an interrupted update or an old engine left behind.
pub fn tidy(app: &AppHandle) {
    let root = root(app);
    let record = read_record(&root);
    if !record.parts.is_empty() {
        remove_old_engines(&root, &record);
    }
}

// ------------------------------------------------------------ engine ----

struct Loaded {
    rec: Recognizer,
    pieces: HashSet<String>,
}

static LOADED: parking_lot::Mutex<Option<Loaded>> = parking_lot::Mutex::new(None);

/// Transcriptions running right now, and uses so far (the idle timer).
static BUSY: AtomicUsize = AtomicUsize::new(0);
static USES: AtomicU64 = AtomicU64::new(0);

/// Start loading the model now (a dictation started: it loads while you speak).
pub fn warm(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut g = LOADED.lock();
        if g.is_none() {
            match open(&app) {
                Ok(l) => *g = Some(l),
                Err(e) => log::warn!("lightsper-model: could not load: {e}"),
            }
        }
        drop(g);
        used();
    });
}

/// Let the model go now.
pub fn unload() {
    *LOADED.lock() = None;
}

/// A use: the model stays for the idle time of the current level after it.
fn used() {
    let n = USES.fetch_add(1, Ordering::SeqCst) + 1;
    let wait = super::resident::idle_after(crate::power::level());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(wait).await;
        if USES.load(Ordering::SeqCst) == n && BUSY.load(Ordering::SeqCst) == 0 && LOADED.lock().take().is_some() {
            log::info!("lightsper-model: idle for {} s; model let go", wait.as_secs());
        }
    });
}

fn threads() -> i32 {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8) as i32
}

fn open(app: &AppHandle) -> AppResult<Loaded> {
    open_at(&root(app))
}

fn open_at(root: &Path) -> AppResult<Loaded> {
    let root = root.to_path_buf();
    let record = read_record(&root);
    if !usable(&record, &PARTS, &|p| present(&root, &record, p)) {
        return Err(super::local::missing());
    }
    let t0 = Instant::now();
    let engine = engine_dir(&root, &record.parts[ENGINE]);
    let pieces = std::fs::read_to_string(root.join("tokens.txt"))?
        .lines()
        .filter_map(|l| l.rsplit_once(' ').map(|(p, _)| p.to_string()))
        .collect();
    let rec = Recognizer::open(&engine, &root, threads())?;
    log::info!("lightsper-model: {} loaded in {} ms", record.version, t0.elapsed().as_millis());
    Ok(Loaded { rec, pieces })
}

/// Counts one running transcription for as long as it lives.
struct Busy;
impl Busy {
    fn start() -> Self {
        BUSY.fetch_add(1, Ordering::SeqCst);
        Busy
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What the model heard in one piece of audio.
struct Heard {
    offset_ms: u64,
    text: String,
    tokens: Vec<String>,
    times: Vec<f32>,
}

async fn run(app: &AppHandle, samples16k: &[f32], words: &[String]) -> AppResult<Vec<Heard>> {
    let app2 = app.clone();
    let samples = samples16k.to_vec();
    let words = words.to_vec();
    let secs = samples.len() as f32 / RATE as f32;
    let t0 = Instant::now();
    let _busy = Busy::start();
    let heard = tokio::task::spawn_blocking(move || -> AppResult<Vec<Heard>> {
        let mut g = LOADED.lock();
        if g.is_none() {
            *g = Some(open(&app2)?);
        }
        let l = g.as_ref().expect("loaded above");
        let hot = hotwords(&words, &l.pieces);
        let mut out = Vec::new();
        for r in super::dsp::split_all(&samples, PIECE) {
            let offset_ms = r.start as u64 * 1000 / RATE as u64;
            let (text, tokens, times) = l.rec.decode(&samples[r], &hot);
            out.push(Heard { offset_ms, text, tokens, times });
        }
        Ok(out)
    })
    .await
    .map_err(AppError::internal)??;
    log::info!("lightsper-model: {:.1}s audio in {} ms", secs, t0.elapsed().as_millis());
    used();
    Ok(heard)
}

/// Pieces of one dictation, cut at pauses, joined into one text. The model
/// starts every piece with a capital; after a piece that did not end a
/// sentence, a common word goes on in lowercase (names keep theirs).
pub fn join(pieces: &[String], is_common: &dyn Fn(&str) -> bool) -> String {
    let mut out = String::new();
    for p in pieces.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        if out.is_empty() {
            out.push_str(p);
            continue;
        }
        let ended = out.ends_with(['.', '?', '!', '…']);
        let first = p.split_whitespace().next().unwrap_or("");
        let word: String = first.chars().filter(|c| c.is_alphanumeric()).collect();
        out.push(' ');
        if !ended && is_common(&word.to_lowercase()) {
            let mut cs = p.chars();
            if let Some(c) = cs.next() {
                out.extend(c.to_lowercase());
                out.push_str(cs.as_str());
            }
        } else {
            out.push_str(p);
        }
    }
    out
}

/// Text for 16 kHz audio, with the dictionary words pushed and fixed.
pub async fn transcribe(app: &AppHandle, samples16k: &[f32], words: &[String]) -> AppResult<String> {
    let heard = run(app, samples16k, words).await?;
    let text = heard.iter().map(|h| h.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    Ok(super::soundfix::correct(&text, words, &super::learn::is_common))
}

/// Like `transcribe`, sentence by sentence with when each one starts.
pub async fn transcribe_timed(app: &AppHandle, samples16k: &[f32], words: &[String]) -> AppResult<Vec<Segment>> {
    let heard = run(app, samples16k, words).await?;
    Ok(heard
        .iter()
        .flat_map(|h| sentences(&h.tokens, &h.times, h.offset_ms))
        .map(|s| Segment::new(s.start_ms, super::soundfix::correct(&s.text, words, &super::learn::is_common)))
        .collect())
}

// ------------------------------------------------------------ native ----

#[cfg(windows)]
struct Recognizer(sherpa_onnx::OfflineRecognizer);

#[cfg(windows)]
impl Recognizer {
    fn open(engine: &Path, model: &Path, threads: i32) -> AppResult<Self> {
        load_libraries(engine)?;
        let file = |f: &str| Some(short_path(&model.join(f)));
        let mut c = sherpa_onnx::OfflineRecognizerConfig::default();
        c.model_config.transducer.encoder = file("encoder.int8.onnx");
        c.model_config.transducer.decoder = file("decoder.int8.onnx");
        c.model_config.transducer.joiner = file("joiner.int8.onnx");
        c.model_config.tokens = file("tokens.txt");
        c.model_config.model_type = Some("nemo_transducer".into());
        c.model_config.num_threads = threads;
        // Beam search is what lets dictionary words be pushed per dictation.
        c.decoding_method = Some("modified_beam_search".into());
        c.max_active_paths = 4;
        c.hotwords_score = HOTWORD_SCORE;
        sherpa_onnx::OfflineRecognizer::create(&c)
            .map(Recognizer)
            .ok_or_else(|| AppError::new("local_failed", "No se pudo abrir Lightsper Model. Reinstalalo en Configuración."))
    }

    fn decode(&self, samples: &[f32], hot: &str) -> (String, Vec<String>, Vec<f32>) {
        let stream = if hot.is_empty() { self.0.create_stream() } else { self.0.create_stream_with_hotwords(hot) };
        stream.accept_waveform(RATE as i32, samples);
        self.0.decode(&stream);
        match stream.get_result() {
            Some(r) => (r.text, r.tokens, r.timestamps.unwrap_or_default()),
            None => (String::new(), Vec::new(), Vec::new()),
        }
    }
}

/// The engine library is loaded from the model's folder before its first
/// use; a missing or broken one is an error, never a crash.
#[cfg(windows)]
fn load_libraries(dir: &Path) -> AppResult<()> {
    use windows::core::HSTRING;
    use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};
    static LOADED_FROM: parking_lot::Mutex<Option<PathBuf>> = parking_lot::Mutex::new(None);
    let mut from = LOADED_FROM.lock();
    if from.is_some() {
        return Ok(());
    }
    for f in ["onnxruntime.dll", "sherpa-onnx-c-api.dll"] {
        let p = dir.join(f);
        // SAFETY: a plain library load by full path; the handle is kept for
        // the life of the process.
        unsafe { LoadLibraryExW(&HSTRING::from(p.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }.map_err(|e| {
            AppError::new("local_failed", "No se pudo cargar el motor local. Reinstalá el modelo en Configuración.").with_detail(format!("{f}: {e}"))
        })?;
    }
    *from = Some(dir.to_path_buf());
    Ok(())
}

/// The engine opens files by narrow path: the short (8.3) form keeps a
/// user folder with accents ("José") readable.
#[cfg(windows)]
fn short_path(p: &Path) -> String {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let wide = HSTRING::from(p.as_os_str());
    let mut buf = vec![0u16; 1024];
    // SAFETY: the buffer outlives the call and its length is passed.
    let n = unsafe { GetShortPathNameW(&wide, Some(&mut buf)) } as usize;
    if n > 0 && n < buf.len() {
        String::from_utf16_lossy(&buf[..n])
    } else {
        p.to_string_lossy().into_owned()
    }
}

#[cfg(not(windows))]
struct Recognizer;

#[cfg(not(windows))]
impl Recognizer {
    fn open(_engine: &Path, _model: &Path, _threads: i32) -> AppResult<Self> {
        Err(AppError::new("local_unsupported", "El motor local todavía no está disponible en este sistema."))
    }

    fn decode(&self, _samples: &[f32], _hot: &str) -> (String, Vec<String>, Vec<f32>) {
        (String::new(), Vec::new(), Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: [Part; 3] = [
        Part { name: ENGINE, asset: Asset { url: "u", sha256: "e1", size: 10 } },
        Part { name: "encoder", asset: Asset { url: "u", sha256: "n1", size: 100 } },
        Part { name: "tokens", asset: Asset { url: "u", sha256: "t1", size: 1 } },
    ];

    fn rec(parts: &[(&str, &str)]) -> Record {
        Record { version: "v1".into(), parts: parts.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    }

    fn names(v: Vec<&Part>) -> Vec<&str> {
        v.iter().map(|p| p.name).collect()
    }

    #[test]
    fn a_first_install_downloads_every_part() {
        assert_eq!(names(plan(&Record::default(), &P, &|_| false)), vec![ENGINE, "encoder", "tokens"]);
    }

    #[test]
    fn a_current_install_downloads_nothing() {
        let r = rec(&[(ENGINE, "e1"), ("encoder", "n1"), ("tokens", "t1")]);
        assert!(plan(&r, &P, &|_| true).is_empty());
    }

    #[test]
    fn a_new_version_downloads_only_the_parts_that_changed() {
        let r = rec(&[(ENGINE, "e1"), ("encoder", "n0"), ("tokens", "t1")]);
        assert_eq!(names(plan(&r, &P, &|_| true)), vec!["encoder"]);
    }

    #[test]
    fn a_part_gone_from_disk_is_downloaded_again() {
        let r = rec(&[(ENGINE, "e1"), ("encoder", "n1"), ("tokens", "t1")]);
        assert_eq!(names(plan(&r, &P, &|p| p.name != "tokens")), vec!["tokens"]);
    }

    #[test]
    fn an_older_complete_model_still_dictates_until_the_new_parts_arrive() {
        let old = rec(&[(ENGINE, "e1"), ("encoder", "n0"), ("tokens", "t1")]);
        assert!(usable(&old, &P, &|_| true));
        assert!(!usable(&old, &P, &|p| p.name != "encoder"));
        assert!(!usable(&rec(&[(ENGINE, "e1"), ("encoder", "n1")]), &P, &|_| true));
        assert!(!usable(&Record::default(), &P, &|_| true));
    }

    #[test]
    fn only_the_engine_libraries_are_taken_from_the_archive() {
        assert_eq!(engine_file("sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-lib/lib/sherpa-onnx-c-api.dll"), Some("sherpa-onnx-c-api.dll"));
        assert_eq!(engine_file("x/lib/onnxruntime.dll"), Some("onnxruntime.dll"));
        assert_eq!(engine_file("x/lib/onnxruntime_providers_shared.dll"), Some("onnxruntime_providers_shared.dll"));
        assert_eq!(engine_file("x/lib/sherpa-onnx-c-api.lib"), None);
        assert_eq!(engine_file("x/lib/sherpa-onnx-cxx-api.dll"), None);
        assert_eq!(engine_file("../../evil/onnxruntime.dll.exe"), None);
    }

    fn pieces(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn dictionary_words_are_spelled_with_the_models_pieces() {
        let p = pieces(&["▁Li", "g", "hts", "per", "▁Ta", "uri", "▁sher", "pa", "▁on", "nx", "h", "t", "s", "p", "e", "r"]);
        let words = vec!["Lightsper".to_string(), "Tauri".to_string(), "sherpa onnx".to_string()];
        assert_eq!(hotwords(&words, &p), "▁Li g hts per/▁Ta uri/▁sher pa ▁on nx");
    }

    #[test]
    fn a_word_the_pieces_cannot_spell_is_left_out() {
        let p = pieces(&["▁Ta", "uri"]);
        assert_eq!(hotwords(&["Tauri".to_string(), "Zß".to_string()], &p), "▁Ta uri");
        assert_eq!(hotwords(&[], &p), "");
    }

    fn toks(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_sentence_starts_when_its_first_word_is_heard() {
        let t = toks(&[" Ho", "la", ".", " ¿", "Qué", " tal", "?", " Bien"]);
        let at = [0.0, 0.1, 0.3, 1.0, 1.1, 1.3, 1.5, 2.25];
        assert_eq!(
            sentences(&t, &at, 5000),
            vec![Segment::new(5000, "Hola."), Segment::new(6000, "¿Qué tal?"), Segment::new(7250, "Bien")]
        );
    }

    /// The real engine on real speech: `LIGHTSPER_MODEL_ROOT` is a model
    /// folder as an install leaves it (with the engine archive at
    /// `LIGHTSPER_ENGINE_ARCHIVE`, extracted here), `LIGHTSPER_DICT_WAVS`
    /// holds d06.wav (Kaszubski, Slack) and d07.wav (Groq).
    #[test]
    #[ignore = "needs the model on disk (about 680 MB)"]
    fn the_real_model_hears_the_dictionary_words() {
        let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
        let wavs = PathBuf::from(std::env::var("LIGHTSPER_DICT_WAVS").unwrap());
        let archive = PathBuf::from(std::env::var("LIGHTSPER_ENGINE_ARCHIVE").unwrap());
        let mut record = Record { version: VERSION.into(), parts: BTreeMap::new() };
        for p in &PARTS {
            record.parts.insert(p.name.into(), p.asset.sha256.into());
        }
        extract_engine(&archive, &engine_dir(&root, PARTS[0].asset.sha256)).unwrap();
        write_record(&root, &record).unwrap();
        assert!(usable(&record, &PARTS, &|p| present(&root, &record, p)));
        let l = open_at(&root).unwrap();
        let words: Vec<String> = ["Kaszubski", "Slack", "Groq"].iter().map(|s| s.to_string()).collect();
        let hot = hotwords(&words, &l.pieces);
        let wav = |n: &str| -> Vec<f32> {
            let b = std::fs::read(wavs.join(n)).unwrap();
            b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
        };
        let t0 = Instant::now();
        let (text, tokens, times) = l.rec.decode(&wav("d06.wav"), &hot);
        let fixed = crate::dictation::soundfix::correct(&text, &words, &crate::dictation::learn::is_common);
        eprintln!("d06 in {} ms: {text} -> {fixed}", t0.elapsed().as_millis());
        assert!(fixed.contains("Kaszubski") && fixed.contains("Slack"), "{fixed}");
        assert_eq!(sentences(&tokens, &times, 0).len(), 1);
        let (text, _, _) = l.rec.decode(&wav("d07.wav"), &hot);
        let fixed = crate::dictation::soundfix::correct(&text, &words, &crate::dictation::learn::is_common);
        eprintln!("d07: {text} -> {fixed}");
        assert!(fixed.contains("Groq"), "{fixed}");
    }


    /// A dictation at speaking speed through the real model: pieces are cut
    /// at pauses every 300 ms and transcribed while "you speak"; prints the
    /// time from stop to text. `LIGHTSPER_SPEECH_WAV` is 16 kHz 16-bit mono.
    #[test]
    #[ignore = "needs the model on disk (about 680 MB)"]
    fn the_real_model_keeps_up_while_you_speak() {
        use crate::dictation::dsp::{self, ChunkCfg};
        use std::sync::{mpsc, Arc};
        use std::time::Duration;
        let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
        let b = std::fs::read(std::env::var("LIGHTSPER_SPEECH_WAV").unwrap()).unwrap();
        let s: Vec<f32> = b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let l = Arc::new(open_at(&root).unwrap());
        let (tx, rx) = mpsc::channel::<Option<Vec<f32>>>();
        let worker = {
            let l = l.clone();
            std::thread::spawn(move || {
                let mut texts = Vec::new();
                while let Ok(Some(piece)) = rx.recv() {
                    let (t, _, _) = l.rec.decode(&piece, "");
                    texts.push(t);
                }
                join(&texts, &crate::dictation::learn::is_common)
            })
        };
        let t0 = Instant::now();
        let (mut cut, mut fed, mut pieces) = (0usize, 0usize, 0);
        while fed < s.len() {
            fed = (fed + RATE as usize * 3 / 10).min(s.len());
            let due = Duration::from_secs_f32(fed as f32 / RATE as f32);
            if let Some(wait) = due.checked_sub(t0.elapsed()) {
                std::thread::sleep(wait);
            }
            if let Some(c) = dsp::plan_pause_cut(&s[..fed], cut, ChunkCfg::LOCAL_STREAM) {
                tx.send(Some(s[cut..c].to_vec())).unwrap();
                cut = c;
                pieces += 1;
            }
        }
        let stop = Instant::now();
        tx.send(Some(s[cut..].to_vec())).unwrap();
        tx.send(None).unwrap();
        let text = worker.join().unwrap();
        let ms = stop.elapsed().as_millis();
        eprintln!("{:.1}s spoken, {} pieces + tail of {:.1}s; stop->text {ms} ms\n{text}", s.len() as f32 / RATE as f32, pieces, (s.len() - cut) as f32 / RATE as f32);
        assert!(!text.is_empty());
    }

    /// What `session.rs` does for one dictation, without the clock: a piece
    /// at every pause (planned every 300 ms of audio), each trimmed like
    /// `transcribe_chunk` does, then the tail, then `join`. Returns the text.
    fn dictate(l: &Recognizer, s: &[f32]) -> String {
        use crate::dictation::dsp::{self, ChunkCfg};
        let (mut cut, mut fed) = (0usize, 0usize);
        let mut texts = Vec::new();
        let mut piece = |audio: &[f32], texts: &mut Vec<String>| {
            let audio = dsp::trim_silence(audio);
            if audio.is_empty() {
                return;
            }
            let (t, _, _) = l.decode(&audio, "");
            let t = crate::dictation::dict::strip_hallucination(&t);
            if !t.is_empty() {
                texts.push(t);
            }
        };
        while fed < s.len() {
            fed = (fed + RATE as usize * 3 / 10).min(s.len());
            if let Some(c) = dsp::plan_pause_cut(&s[..fed], cut, ChunkCfg::LOCAL_STREAM) {
                piece(&s[cut..c], &mut texts);
                cut = c;
            }
        }
        piece(&s[cut..], &mut texts);
        join(&texts, &crate::dictation::learn::is_common)
    }

    fn read_wav16(path: &Path) -> Vec<f32> {
        let b = std::fs::read(path).unwrap();
        b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
    }

    /// Dictations that end on a short or soft word after a pause: the last
    /// word must reach the text. `LIGHTSPER_END_WAVS` holds p1.wav and the
    /// w_*.wav words (16 kHz mono TTS).
    #[test]
    #[ignore = "needs the model on disk (about 680 MB)"]
    fn the_real_model_keeps_the_last_word() {
        let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
        let dir = PathBuf::from(std::env::var("LIGHTSPER_END_WAVS").unwrap());
        let l = open_at(&root).unwrap();
        let sil = |ms: usize| vec![0.0f32; RATE as usize * ms / 1000];
        let trim = |mut v: Vec<f32>| {
            while v.last().is_some_and(|x| x.abs() < 0.004) {
                v.pop();
            }
            v
        };
        let p1 = trim(read_wav16(&dir.join("p1.wav")));
        let mut fails = Vec::new();
        for (word, key) in [("w_gracias", "gracias"), ("w_listo", "listo"), ("w_no", "no")] {
            let w = trim(read_wav16(&dir.join(format!("{word}.wav"))));
            for (gain, tail_ms) in [(1.0f32, 0usize), (1.0, 400), (0.25, 0), (0.25, 400), (0.1, 0), (0.1, 400)] {
                if gain < 0.2 && word == "w_no" {
                    continue; // one short syllable at 10%: below what anyone hears
                }
                let mut s = p1.clone();
                s.extend(sil(600));
                s.extend(w.iter().map(|x| x * gain));
                s.extend(sil(tail_ms));
                let text = dictate(&l.rec, &s).to_lowercase();
                let ok = text.split(|c: char| !c.is_alphanumeric()).any(|w| w == key);
                eprintln!("{} {word} gain {gain} tail {tail_ms}ms -> {text}", if ok { "ok  " } else { "LOST" });
                if !ok {
                    fails.push(format!("{word} gain {gain} tail {tail_ms}"));
                }
            }
        }
        assert!(fails.is_empty(), "last word lost: {fails:?}");
    }

    fn common(w: &str) -> bool {
        ["me", "y", "que", "de"].contains(&w)
    }

    fn joined(pieces: &[&str]) -> String {
        join(&pieces.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &common)
    }

    #[test]
    fn a_piece_after_a_comma_goes_on_in_lowercase() {
        assert_eq!(joined(&["Si alguien tiene dudas,", "Me escribe."]), "Si alguien tiene dudas, me escribe.");
        assert_eq!(joined(&["Revisamos el contrato", "Y los precios."]), "Revisamos el contrato y los precios.");
    }

    #[test]
    fn a_piece_after_a_sentence_keeps_its_capital() {
        assert_eq!(joined(&["Buenos días.", "Me escribe."]), "Buenos días. Me escribe.");
        assert_eq!(joined(&["¿Vamos?", "Que sí."]), "¿Vamos? Que sí.");
    }

    #[test]
    fn names_keep_their_capital_after_a_comma() {
        assert_eq!(joined(&["Configuramos el respaldo,", "Groq en la nube."]), "Configuramos el respaldo, Groq en la nube.");
    }

    #[test]
    fn empty_pieces_are_skipped_when_joining() {
        assert_eq!(joined(&["", "Hola,", "  ", "Me escribe."]), "Hola, me escribe.");
        assert_eq!(joined(&[]), "");
    }

    #[test]
    fn no_tokens_no_sentences() {
        assert!(sentences(&[], &[], 0).is_empty());
        assert!(sentences(&toks(&[" ", "."]), &[0.0, 0.1], 0).is_empty());
    }
}
