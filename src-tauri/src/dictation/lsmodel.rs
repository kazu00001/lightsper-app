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

/// Added to the blank symbol's score: positive makes the search write
/// slightly more words. Measured on 880 Argentine clips (OpenSLR 61): 1.0
/// lowers the word error 4.76% -> 4.63% and 3.86% -> 3.78%; 0.5 and 2.5 gain
/// less or the same, and it costs no time.
const BLANK_PENALTY: f32 = 1.0;

/// The search knobs of the recognizer.
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Tune {
    method: &'static str,
    paths: i32,
    hotword_score: f32,
    blank_penalty: f32,
}

impl Default for Tune {
    fn default() -> Self {
        Self { method: "modified_beam_search", paths: 4, hotword_score: HOTWORD_SCORE, blank_penalty: BLANK_PENALTY }
    }
}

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
    open_at_tuned(root, &Tune::default())
}

fn open_at_tuned(root: &Path, tune: &Tune) -> AppResult<Loaded> {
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
    let rec = Recognizer::open_tuned(&engine, &root, threads(), tune)?;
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

/// The words pushed into the search: the dictionary, and in Spanish the
/// Rioplatense ones too (the model writes "puedes" for "podés").
fn push_words(dictionary: &[String], language: &str) -> Vec<String> {
    if language == "es" {
        super::rioplatense::with_dictionary(dictionary)
    } else {
        dictionary.to_vec()
    }
}

/// What the model heard in one piece of audio.
struct Heard {
    offset_ms: u64,
    text: String,
    tokens: Vec<String>,
    times: Vec<f32>,
}

async fn run(app: &AppHandle, samples16k: &[f32], words: &[String], language: &str) -> AppResult<Vec<Heard>> {
    let app2 = app.clone();
    let samples = samples16k.to_vec();
    let words = push_words(words, language);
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

/// What a piece decoded together with audio that came before it says about
/// the piece alone: the words heard inside the context (their time is before
/// `context_secs`) are dropped, the rest is the piece, starting with a
/// capital as every piece does. Times are kept relative to the piece.
pub fn after_context(tokens: &[String], times: &[f32], context_secs: f32) -> (String, Vec<String>, Vec<f32>) {
    // A word that starts at the seam belongs to the piece.
    let edge = context_secs - CONTEXT_SLACK;
    let keep: Vec<usize> = (0..tokens.len()).filter(|&i| times.get(i).is_none_or(|&t| t >= edge)).collect();
    let toks: Vec<String> = keep.iter().map(|&i| tokens[i].clone()).collect();
    let ts: Vec<f32> = keep.iter().map(|&i| times.get(i).map_or(0.0, |&t| (t - context_secs).max(0.0))).collect();
    let joined = toks.concat();
    let mut cs = joined.trim().chars();
    let text = match cs.next() {
        Some(c) => c.to_uppercase().chain(cs).collect(),
        None => String::new(),
    };
    (text, toks, ts)
}

/// The model hears a very short phrase with no language to go by, and a lone
/// "sí" can come out "Yeah". When the dictation language is Spanish and the
/// whole text is one of these words, it is the Spanish word (same ending).
pub fn fix_language(language: &str, text: &str) -> String {
    if language != "es" {
        return text.to_string();
    }
    let t = text.trim();
    let word = t.trim_end_matches(['.', '?', '!', '…', ',']);
    let spanish = match word.to_lowercase().as_str() {
        "yeah" => "Sí",
        "tchau" => "Chau",
        "olá" | "olha" => "Hola",
        _ => return text.to_string(),
    };
    format!("{spanish}{}", &t[word.len()..])
}

/// What the model hears in a breath, a sigh or air on the microphone: one
/// filler word, most often "Yeah".
const NOISE_WORDS: &[&str] = &["yeah", "okay", "ok", "mm", "mhm", "mm-hmm", "hmm", "uh", "um", "oh", "ah"];

/// A lone filler word decoded from audio with no voiced sound in it (no
/// vowel was said) is the model hearing a word in noise: drop it. Anything
/// longer is kept, so a whispered phrase still gets through. Runs before
/// `fix_language`, so a "sí" that was really said is never at stake.
pub fn drop_noise_word(text: &str, samples16k: &[f32]) -> String {
    let word = text.trim().trim_end_matches(['.', '?', '!', '…', ',']).to_lowercase();
    if NOISE_WORDS.contains(&word.as_str()) && super::dsp::voiced_frames(samples16k) < 3 {
        return String::new();
    }
    text.to_string()
}

/// How far before the seam a word may be stamped and still be the piece's.
const CONTEXT_SLACK: f32 = 0.04;

/// Text for 16 kHz audio, with the dictionary words pushed and fixed.
pub async fn transcribe(app: &AppHandle, samples16k: &[f32], words: &[String], language: &str) -> AppResult<String> {
    let heard = run(app, samples16k, words, language).await?;
    let text = heard.iter().map(|h| h.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    Ok(super::soundfix::correct(&text, words, &super::learn::is_common))
}

/// A piece this short is decoded with what came before it (see `transcribe_after`).
pub const SHORT_PIECE: usize = 3 * RATE as usize / 2;
/// How much of the earlier audio of the same dictation a short piece hears.
pub const CONTEXT: usize = 2 * RATE as usize;

/// Text for a short piece decoded together with `before`, the audio that
/// preceded it in this same dictation (kept only in memory while it lasts).
/// Alone, a word or two has no language to go by and may come out in another;
/// after a sentence it stays in that sentence's. The words heard inside
/// `before` are dropped.
pub async fn transcribe_after(app: &AppHandle, before: &[f32], samples16k: &[f32], words: &[String], language: &str) -> AppResult<String> {
    let app2 = app.clone();
    let before = before[before.len().saturating_sub(CONTEXT)..].to_vec();
    let samples = samples16k.to_vec();
    let words2 = push_words(words, language);
    let t0 = Instant::now();
    let _busy = Busy::start();
    let text = tokio::task::spawn_blocking(move || -> AppResult<String> {
        let mut g = LOADED.lock();
        if g.is_none() {
            *g = Some(open(&app2)?);
        }
        let l = g.as_ref().expect("loaded above");
        let hot = hotwords(&words2, &l.pieces);
        let mut x = before.clone();
        x.extend_from_slice(&samples);
        let (_, tokens, times) = l.rec.decode(&x, &hot);
        Ok(after_context(&tokens, &times, before.len() as f32 / RATE as f32).0)
    })
    .await
    .map_err(AppError::internal)??;
    log::info!("lightsper-model: short piece after context in {} ms", t0.elapsed().as_millis());
    used();
    Ok(super::soundfix::correct(&text, words, &super::learn::is_common))
}

/// Like `transcribe`, sentence by sentence with when each one starts.
pub async fn transcribe_timed(app: &AppHandle, samples16k: &[f32], words: &[String], language: &str) -> AppResult<Vec<Segment>> {
    let heard = run(app, samples16k, words, language).await?;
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
    fn open_tuned(engine: &Path, model: &Path, threads: i32, tune: &Tune) -> AppResult<Self> {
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
        c.decoding_method = Some(tune.method.into());
        c.max_active_paths = tune.paths;
        c.hotwords_score = tune.hotword_score;
        c.blank_penalty = tune.blank_penalty;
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
    fn open_tuned(_engine: &Path, _model: &Path, _threads: i32, _tune: &Tune) -> AppResult<Self> {
        Err(AppError::new("local_unsupported", "El motor local todavía no está disponible en este sistema."))
    }

    fn decode(&self, _samples: &[f32], _hot: &str) -> (String, Vec<String>, Vec<f32>) {
        (String::new(), Vec::new(), Vec::new())
    }
}

#[cfg(all(test, windows))]
mod eval;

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

    #[test]
    fn spanish_pushes_the_voseo_words_and_other_languages_do_not() {
        let dict = vec!["Groq".to_string()];
        let es = push_words(&dict, "es");
        assert_eq!(es[0], "Groq");
        assert!(es.contains(&"podés".to_string()));
        assert_eq!(push_words(&dict, "en"), dict);
        assert_eq!(push_words(&dict, "auto"), dict);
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
    /// The words the app pushes into a Spanish dictation with no personal
    /// dictionary, so these checks hear what the app hears.
    fn spanish_hot(l: &Loaded) -> String {
        hotwords(&push_words(&[], "es"), &l.pieces)
    }

    fn dictate(l: &Recognizer, s: &[f32], hot: &str) -> String {
        use crate::dictation::dsp::{self, ChunkCfg};
        let (mut cut, mut fed) = (0usize, 0usize);
        let mut texts = Vec::new();
        let piece = |audio: &[f32], texts: &mut Vec<String>| {
            let audio = dsp::trim_silence(audio);
            if audio.is_empty() {
                return;
            }
            let (t, _, _) = l.decode(&audio, hot);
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
                let text = dictate(&l.rec, &s, &spanish_hot(&l)).to_lowercase();
                let ok = text.split(|c: char| !c.is_alphanumeric()).any(|w| w == key);
                eprintln!("{} {word} gain {gain} tail {tail_ms}ms -> {text}", if ok { "ok  " } else { "LOST" });
                if !ok {
                    fails.push(format!("{word} gain {gain} tail {tail_ms}"));
                }
            }
        }
        assert!(fails.is_empty(), "last word lost: {fails:?}");
    }

    /// Pitchless noise with a rise and fall, at the given RMS: white (a
    /// breath, smooth 1.0), softened (a hiss) or smoothed into a low rumble
    /// (air on the microphone). Deterministic per seed.
    fn breath(secs: f32, rms: f32, smooth: f32, seed: u32) -> Vec<f32> {
        let n = (secs * RATE as f32) as usize;
        let mut state = seed.wrapping_mul(2_654_435_761).max(1);
        let mut lp = 0.0f32;
        let mut x: Vec<f32> = (0..n)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let white = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
                lp += smooth * (white - lp);
                let env = (std::f32::consts::PI * i as f32 / n as f32).sin();
                lp * env
            })
            .collect();
        let now = (x.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
        x.iter_mut().for_each(|v| *v *= rms / now.max(1e-9));
        x
    }

    /// A vowel: a steady pitch with a few harmonics.
    fn vowel(secs: f32, amp: f32, pitch: f32) -> Vec<f32> {
        let n = (secs * RATE as f32) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let w = 2.0 * std::f32::consts::PI * pitch * t;
                amp * (w.sin() + 0.5 * (2.0 * w).sin() + 0.25 * (3.0 * w).sin()) / 1.75
            })
            .collect()
    }

    #[test]
    fn a_lone_filler_heard_in_a_breath_is_dropped() {
        for (smooth, seed) in [(1.0f32, 7u32), (0.5, 8), (0.08, 9)] {
            let sigh = breath(0.7, 0.01, smooth, seed);
            for heard in ["Yeah.", "Mm.", "Okay", "Hmm?"] {
                assert_eq!(drop_noise_word(heard, &sigh), "", "{heard} from noise (smooth {smooth})");
            }
        }
    }

    #[test]
    fn a_lone_filler_said_aloud_is_kept() {
        let said = vowel(0.4, 0.05, 180.0);
        assert_eq!(drop_noise_word("Yeah.", &said), "Yeah.");
        assert_eq!(drop_noise_word("Mm.", &said), "Mm.");
    }

    #[test]
    fn longer_texts_are_kept_even_without_a_voice() {
        // A whisper has no pitch either: only a lone filler word is dropped.
        let whisper = breath(1.2, 0.01, 1.0, 10);
        assert_eq!(drop_noise_word("Ya está.", &whisper), "Ya está.");
        assert_eq!(drop_noise_word("Gracias.", &whisper), "Gracias.");
        assert_eq!(drop_noise_word("Sí.", &whisper), "Sí.");
    }

    /// The lower speech floor keeps a soft last word; it must not turn a
    /// breath, a hiss or air on the microphone after the last word into text,
    /// soft (under the old floor) or loud. Each tail is judged like a session
    /// piece: trimmed, decoded alone, hallucinations stripped, then the same
    /// fixes `local::transcribe` applies.
    #[test]
    #[ignore = "needs the model on disk (about 680 MB)"]
    fn the_real_model_adds_nothing_for_a_noise_tail() {
        use crate::dictation::dsp;
        let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
        let l = open_at(&root).unwrap();
        let mut heard = Vec::new();
        let cases = [
            ("breath", 1.0f32, 0.003f32, 0.4f32),
            ("breath", 1.0, 0.005, 0.5),
            ("hiss", 0.5, 0.004, 0.5),
            ("rumble", 0.08, 0.0025, 1.2),
            ("rumble", 0.08, 0.004, 0.8),
            ("sigh", 1.0, 0.008, 0.7),
            ("sigh", 0.5, 0.012, 0.7),
            ("air", 0.08, 0.01, 0.6),
        ];
        for (name, smooth, rms, secs) in cases {
            for seed in 1..=4u32 {
                let mut tail = breath(0.3, 0.0004, 1.0, seed + 10);
                tail.extend(breath(secs, rms, smooth, seed));
                tail.extend(breath(0.3, 0.0004, 1.0, seed + 20));
                let kept = dsp::trim_silence(&tail);
                let text = if kept.is_empty() {
                    String::new()
                } else {
                    let (t, _, _) = l.rec.decode(&kept, &spanish_hot(&l));
                    let t = crate::dictation::dict::strip_hallucination(&t);
                    fix_language("es", &drop_noise_word(&t, &kept))
                };
                eprintln!("{name} rms {rms} {secs}s seed {seed}: decoded {} -> {text:?}", !kept.is_empty());
                if !text.is_empty() {
                    heard.push(format!("{name} {rms} seed {seed}: {text}"));
                }
            }
        }
        assert!(heard.is_empty(), "noise became text: {heard:?}");
    }

    // ---- short-phrase language experiments (real model, public/synthetic audio) ----

    fn wav16(path: &Path) -> Vec<f32> {
        let b = std::fs::read(path).unwrap();
        let rate = u32::from_le_bytes(b[24..28].try_into().unwrap()) as usize;
        let mut i = 12;
        while &b[i..i + 4] != b"data" {
            i += 8 + u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        }
        let pcm: Vec<f32> = b[i + 8..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let k = (rate / RATE as usize).max(1);
        pcm.chunks(k).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect()
    }

    fn norm(s: &str) -> String {
        let plain: String = s
            .to_lowercase()
            .chars()
            .map(|c| match c {
                'á' | 'à' | 'ã' | 'â' => 'a',
                'é' | 'ê' => 'e',
                'í' => 'i',
                'ó' | 'õ' | 'ô' => 'o',
                'ú' | 'ü' => 'u',
                c => c,
            })
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect();
        plain.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Looks like Portuguese or English, not Spanish.
    fn foreign(text: &str) -> bool {
        const W: [&str; 24] = [
            "ola", "olha", "yeah", "the", "to", "nao", "you", "yes", "hello", "hi", "ok", "oh", "uh", "okay", "thank", "obrigado", "tchau",
            "papa", "bye", "so", "well", "no", "right", "um",
        ];
        let low = text.to_lowercase();
        low.contains(['ã', 'õ', 'ç', 'ô', 'ê'])
            || norm(&low).split(' ').any(|w| ["ola", "olha", "yeah", "the", "to", "nao", "you", "yes", "hello", "hi", "okay", "thank", "obrigado", "tchau", "bye", "well", "right", "um", "uh"].contains(&w) && W.contains(&w))
    }

    fn wer(reference: &str, hyp: &str) -> (usize, usize) {
        let (r, h): (Vec<String>, Vec<String>) = (norm(reference).split(' ').map(String::from).collect(), norm(hyp).split(' ').map(String::from).collect());
        let mut d: Vec<usize> = (0..=h.len()).collect();
        for i in 1..=r.len() {
            let mut prev = d[0];
            d[0] = i;
            for j in 1..=h.len() {
                let cur = d[j];
                d[j] = (prev + (r[i - 1] != h[j - 1]) as usize).min(d[j] + 1).min(d[j - 1] + 1);
                prev = cur;
            }
        }
        (d[h.len()], r.len())
    }

    fn zeros(secs: f32) -> Vec<f32> {
        vec![0.0; (secs * RATE as f32) as usize]
    }

    /// The piece after `ctx` seconds of what came before it in the dictation.
    fn after(l: &Loaded, before: &[f32], piece: &[f32], secs: f32, hot: &str) -> String {
        let n = ((secs * RATE as f32) as usize).min(before.len());
        if n == 0 {
            return l.rec.decode(piece, hot).0;
        }
        let mut x = before[before.len() - n..].to_vec();
        x.extend_from_slice(piece);
        let (_, t, ts) = l.rec.decode(&x, hot);
        after_context(&t, &ts, n as f32 / RATE as f32).0
    }

    const HOT_WORDS: [&str; 14] = ["hola", "sí", "dale", "gracias", "che", "vos", "papá", "mamá", "callate", "chau", "bueno", "mirá", "tu papá", "nos vemos"];

    #[derive(Default)]
    struct Score {
        ok: usize,
        foreign: usize,
        other: usize,
        ms: u128,
    }
    impl Score {
        fn add(&mut self, expected: &str, got: &str, ms: u128) {
            self.ms += ms;
            if norm(expected) == norm(got) {
                self.ok += 1;
            } else if foreign(got) {
                self.foreign += 1;
            } else {
                self.other += 1;
            }
        }
        fn show(&self, name: &str, n: usize) {
            eprintln!("{name:<22} exact {:>2}/{n}  foreign {:>2}  other {:>2}  avg {} ms", self.ok, self.foreign, self.other, self.ms / n.max(1) as u128);
        }
    }

    #[test]
    #[ignore = "needs the model on disk (about 680 MB)"]
    fn the_real_model_keeps_short_phrases_in_spanish() {
        let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
        let dir = PathBuf::from(std::env::var("LIGHTSPER_LANG_DIR").unwrap());
        let eval = PathBuf::from(std::env::var("LIGHTSPER_EVAL_DIR").unwrap());
        let l = open_at(&root).unwrap();
        let words: Vec<String> = HOT_WORDS.iter().map(|s| s.to_string()).collect();
        let hot = hotwords(&push_words(&words, "es"), &l.pieces);
        let t = |f: &mut dyn FnMut() -> String| {
            let t0 = Instant::now();
            let r = f();
            (r, t0.elapsed().as_millis())
        };
        // (expected text, alone audio, a longer earlier sentence in the same dictation)
        let tts: Vec<(String, Vec<f32>)> = [
            ("p01", "Hola."), ("p02", "Tu papá."), ("p03", "Sí."), ("p04", "Dale."), ("p05", "Callate."), ("p06", "Gracias."), ("p07", "Nos vemos."),
            ("p08", "Che, vení."), ("p09", "Mi mamá."), ("p10", "Buen día."), ("p11", "Vos sabés."), ("p12", "No sé."), ("p13", "Está bien."),
            ("p14", "Perfecto."), ("p15", "Bueno."), ("p16", "Chau."), ("p17", "Hola, che."), ("p18", "Gracias, nos vemos."), ("p19", "Tu mamá."),
            ("p20", "Qué lindo."),
        ]
        .iter()
        .map(|(f, e)| (e.to_string(), wav16(&dir.join(format!("{f}.wav")))))
        .collect();
        let pres = [wav16(&dir.join("pre1.wav")), wav16(&dir.join("pre2.wav"))];
        // real Argentine short lines and a longer line of the same speaker
        let idx = std::fs::read_to_string(eval.join("line_index_male.tsv")).unwrap();
        let rows: Vec<(String, String)> = idx.lines().filter_map(|r| r.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let spk = |id: &str| id.split('_').nth(1).unwrap_or("").to_string();
        let real: Vec<(String, Vec<f32>, Vec<f32>)> = rows
            .iter()
            .filter(|(_, e)| e.split_whitespace().count() <= 3)
            .filter_map(|(id, e)| {
                let long = rows.iter().find(|(i2, e2)| spk(i2) == spk(id) && e2.split_whitespace().count() >= 6)?;
                Some((e.clone(), wav16(&eval.join("male").join(format!("{id}.wav"))), wav16(&eval.join("male").join(format!("{}.wav", long.0)))))
            })
            .collect();
        eprintln!("tts phrases {}, real short {}", tts.len(), real.len());

        for (label, cases) in [
            ("TTS", tts.iter().map(|(e, a)| (e.clone(), a.clone(), pres.to_vec())).collect::<Vec<_>>()),
            ("REAL", real.iter().map(|(e, a, p)| (e.clone(), a.clone(), vec![p.clone()])).collect::<Vec<_>>()),
        ] {
            let pause = zeros(0.6);
            let mut alone: Vec<(&str, Score)> = ["base", "hot", "pad 0.3/0.4"].iter().map(|n| (*n, Score::default())).collect();
            let mut aft: Vec<(&str, Score)> = ["base(tail)", "ctx1s", "ctx2s", "ctx3s", "hot(tail)", "hot+ctx2s", "retry-ctx2s"].iter().map(|n| (*n, Score::default())).collect();
            let (mut n_alone, mut n_after, mut retries) = (0, 0, 0);
            for (exp, audio, prefixes) in &cases {
                n_alone += 1;
                let (g, ms) = t(&mut || l.rec.decode(audio, "").0);
                alone[0].1.add(exp, &g, ms);
                if label == "TTS" && alone[0].1.ok + alone[0].1.foreign + alone[0].1.other == n_alone && norm(exp) != norm(&g) {
                    eprintln!("  alone miss: {exp:?} -> {g:?}");
                }
                let (g, ms) = t(&mut || l.rec.decode(audio, &hot).0);
                alone[1].1.add(exp, &g, ms);
                let mut padded = zeros(0.3);
                padded.extend_from_slice(audio);
                padded.extend(zeros(0.4));
                let (g, ms) = t(&mut || l.rec.decode(&padded, "").0);
                alone[2].1.add(exp, &g, ms);
                for pre in prefixes {
                    n_after += 1;
                    // cut in the middle of the pause: the piece before ends there, the tail starts there
                    let mut before = pre.clone();
                    before.extend_from_slice(&pause[..pause.len() / 2]);
                    let mut tail = pause[pause.len() / 2..].to_vec();
                    tail.extend_from_slice(audio);
                    let (g, ms) = t(&mut || l.rec.decode(&tail, "").0);
                    aft[0].1.add(exp, &g, ms);
                    if label == "TTS" && norm(exp) != norm(&g) {
                        eprintln!("  tail miss: {exp:?} -> {g:?}");
                    }
                    let mut c2 = String::new();
                    for (k, secs) in [1.0f32, 2.0, 3.0].iter().enumerate() {
                        let (g, ms) = t(&mut || after(&l, &before, &tail, *secs, ""));
                        if k == 1 {
                            c2 = g.clone();
                        }
                        aft[1 + k].1.add(exp, &g, ms);
                    }
                    let (g, ms) = t(&mut || l.rec.decode(&tail, &hot).0);
                    aft[4].1.add(exp, &g, ms);
                    let (g, ms) = t(&mut || after(&l, &before, &tail, 2.0, &hot));
                    aft[5].1.add(exp, &g, ms);
                    // retry: base first, once more with context only when it looks foreign
                    let first = l.rec.decode(&tail, "").0;
                    let (g, ms) = if foreign(&first) {
                        retries += 1;
                        let (g, ms) = t(&mut || c2.clone());
                        (g, ms)
                    } else {
                        (first, 0)
                    };
                    aft[6].1.add(exp, &g, ms);
                }
            }
            eprintln!("===== {label}: {n_alone} phrases alone");
            for (n, s) in &alone {
                s.show(n, n_alone);
            }
            eprintln!("===== {label}: {n_after} after a sentence + pause (tail decode)");
            for (n, s) in &aft {
                s.show(n, n_after);
            }
            eprintln!("retries triggered: {retries} of {n_after}");
        }
    }

    /// Long Argentine speech: dictations of three same-speaker lines with
    /// pauses, cut at the pauses; word error rate and false hotword insertions
    /// with and without context / hotwords.
    #[test]
    #[ignore = "needs the model on disk (about 680 MB)"]
    fn the_real_model_long_speech_with_context_and_hotwords() {
        let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
        let eval = PathBuf::from(std::env::var("LIGHTSPER_EVAL_DIR").unwrap());
        let max_groups: usize = std::env::var("LIGHTSPER_GROUPS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
        let l = open_at(&root).unwrap();
        let words: Vec<String> = HOT_WORDS.iter().map(|s| s.to_string()).collect();
        let hot = hotwords(&push_words(&words, "es"), &l.pieces);
        let idx = std::fs::read_to_string(eval.join("line_index_male.tsv")).unwrap();
        let mut by: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for r in idx.lines().filter_map(|r| r.split_once('\t')) {
            if r.1.split_whitespace().count() >= 5 {
                by.entry(r.0.split('_').nth(1).unwrap_or("").to_string()).or_default().push((r.0.to_string(), r.1.to_string()));
            }
        }
        let pause = zeros(0.6);
        let names = ["base", "ctx2s", "hot", "hot+ctx2s"];
        let mut errs = [(0usize, 0usize, 0usize, 0u128); 4]; // wrong words, ref words, hotword insertions, ms
        let mut groups = 0;
        'outer: for lines in by.values() {
            for g in lines.chunks_exact(3) {
                if groups >= max_groups {
                    break 'outer;
                }
                groups += 1;
                let clips: Vec<Vec<f32>> = g.iter().map(|(id, _)| wav16(&eval.join("male").join(format!("{id}.wav")))).collect();
                let mut full = Vec::new();
                let mut cuts = vec![0usize];
                for (i, c) in clips.iter().enumerate() {
                    full.extend_from_slice(c);
                    if i + 1 < clips.len() {
                        full.extend_from_slice(&pause[..pause.len() / 2]);
                        cuts.push(full.len());
                        full.extend_from_slice(&pause[pause.len() / 2..]);
                    }
                }
                cuts.push(full.len());
                let reference = g.iter().map(|(_, e)| e.as_str()).collect::<Vec<_>>().join(" ");
                for (v, (use_ctx, use_hot)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate() {
                    let t0 = Instant::now();
                    let texts: Vec<String> = (0..cuts.len() - 1)
                        .map(|i| {
                            let piece = &full[cuts[i]..cuts[i + 1]];
                            let h = if use_hot { hot.as_str() } else { "" };
                            if use_ctx && i > 0 { after(&l, &full[..cuts[i]], piece, 2.0, h) } else { l.rec.decode(piece, h).0 }
                        })
                        .collect();
                    errs[v].3 += t0.elapsed().as_millis();
                    let text = join(&texts, &crate::dictation::learn::is_common);
                    let (e, n) = wer(&reference, &text);
                    errs[v].0 += e;
                    errs[v].1 += n;
                    let (hyp, rf) = (norm(&text), norm(&reference));
                    for w in HOT_WORDS.iter().filter(|w| !w.contains(' ')).map(|w| norm(w)) {
                        let c = |s: &str| s.split(' ').filter(|x| *x == w).count();
                        errs[v].2 += c(&hyp).saturating_sub(c(&rf));
                    }
                }
            }
        }
        eprintln!("long speech: {groups} dictations of 3 lines");
        for (n, e) in names.iter().zip(errs) {
            eprintln!("{n:<10} WER {:.2}%  false hotword insertions {}  decode {} ms total", e.0 as f64 * 100.0 / e.1 as f64, e.2, e.3);
        }
    }

    fn toks_at(list: &[(&str, f32)]) -> (Vec<String>, Vec<f32>) {
        (list.iter().map(|(t, _)| t.to_string()).collect(), list.iter().map(|(_, t)| *t).collect())
    }

    #[test]
    fn words_heard_inside_the_context_are_not_the_pieces() {
        let (t, ts) = toks_at(&[(" fechas", 0.2), (",", 0.5), (" me", 2.1), (" escribe", 2.4)]);
        let (text, toks, times) = after_context(&t, &ts, 2.0);
        assert_eq!(text, "Me escribe");
        assert_eq!(toks, [" me", " escribe"]);
        assert!((times[0] - 0.1).abs() < 1e-4, "{times:?}");
    }

    #[test]
    fn a_word_stamped_just_before_the_seam_is_the_pieces() {
        let (t, ts) = toks_at(&[(" hola", 1.98)]);
        assert_eq!(after_context(&t, &ts, 2.0).0, "Hola");
    }

    #[test]
    fn a_piece_that_said_nothing_after_the_context_is_empty() {
        let (t, ts) = toks_at(&[(" fechas", 0.2)]);
        assert_eq!(after_context(&t, &ts, 2.0).0, "");
    }

    #[test]
    fn a_lone_english_or_portuguese_word_is_the_spanish_one_when_dictating_spanish() {
        assert_eq!(fix_language("es", "Yeah."), "Sí.");
        assert_eq!(fix_language("es", "Tchau."), "Chau.");
        assert_eq!(fix_language("es", "Olá."), "Hola.");
        assert_eq!(fix_language("es", "Olha"), "Hola");
        assert_eq!(fix_language("es", "Olha?"), "Hola?");
    }

    #[test]
    fn other_languages_and_longer_texts_are_left_alone() {
        assert_eq!(fix_language("en", "Yeah."), "Yeah.");
        assert_eq!(fix_language("auto", "Yeah."), "Yeah.");
        assert_eq!(fix_language("es", "Yeah, it works."), "Yeah, it works.");
        assert_eq!(fix_language("es", "Hola."), "Hola.");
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
