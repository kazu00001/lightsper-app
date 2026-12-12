//! Accuracy harness for the local model: word error rate on a list of
//! recordings (`path<TAB>reference`), one run per decoder setting.
//! Ignored tests, they need the model on disk.

use std::path::PathBuf;
use std::time::Instant;

use super::*;

/// Lowercase, no punctuation, accents kept (or folded), single spaces.
pub(super) fn normalize(s: &str, keep_accents: bool) -> Vec<String> {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let c = if keep_accents {
            c
        } else {
            match c {
                'á' => 'a',
                'é' => 'e',
                'í' => 'i',
                'ó' => 'o',
                'ú' | 'ü' => 'u',
                c => c,
            }
        };
        out.push(if c.is_alphanumeric() { c } else { ' ' });
    }
    out.split_whitespace().map(String::from).collect()
}

/// Word-level edit distance.
pub(super) fn edits(a: &[String], b: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let here = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(prev + usize::from(a[i - 1] != b[j - 1]));
            prev = here;
        }
    }
    row[b.len()]
}

/// Samples of a 16-bit mono WAV, found by walking its chunks.
pub(super) fn read_wav(path: &str) -> (u32, Vec<f32>) {
    let b = std::fs::read(path).unwrap();
    let mut rate = 16_000;
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &b[i + 8..(i + 8 + n).min(b.len())];
        if id == b"fmt " {
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
        } else if id == b"data" {
            return (rate, body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect());
        }
        i += 8 + n + (n & 1);
    }
    panic!("no data chunk in {path}");
}

/// One clip: its reference and what was heard.
pub(super) struct Row {
    pub id: String,
    pub reference: String,
    pub heard: String,
    pub ms: u128,
}

/// (WER, accent-insensitive WER, clips used) over rows; clips whose
/// hypothesis carries digits are left out (references spell numbers).
pub(super) fn score(rows: &[Row]) -> (f64, f64, usize, Vec<usize>) {
    let (mut e1, mut e2, mut n1, mut n2, mut used) = (0, 0, 0, 0, 0);
    let mut per = Vec::new();
    for r in rows {
        let hyp = &r.heard;
        if hyp.chars().any(|c| c.is_ascii_digit()) {
            per.push(0);
            continue;
        }
        used += 1;
        let (a, b) = (normalize(&r.reference, true), normalize(hyp, true));
        let e = edits(&a, &b);
        e1 += e;
        n1 += a.len();
        per.push(e);
        let (a, b) = (normalize(&r.reference, false), normalize(hyp, false));
        e2 += edits(&a, &b);
        n2 += a.len();
    }
    (e1 as f64 * 100.0 / n1 as f64, e2 as f64 * 100.0 / n2 as f64, used, per)
}

fn tune_from(spec: &str) -> (Tune, Option<PathBuf>) {
    let mut t = Tune::default();
    let mut hot = None;
    for kv in spec.split(',').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        match k {
            "m" => t.method = if v == "g" { "greedy_search" } else { "modified_beam_search" },
            "p" => t.paths = v.parse().unwrap(),
            "b" => t.blank_penalty = v.parse().unwrap(),
            "hs" => t.hotword_score = v.parse().unwrap(),
            "hot" => hot = Some(PathBuf::from(v)),
            _ => panic!("unknown key {k}"),
        }
    }
    (t, hot)
}

/// Windowed-sinc resampler (the reference the app's cheap one is judged by).
pub(super) fn sinc_resample(x: &[f32], from: u32, to: u32, half: i64) -> Vec<f32> {
    let ratio = from as f64 / to as f64;
    let cut = (1.0 / ratio.max(1.0)).min(1.0);
    let n_out = (x.len() as f64 / ratio) as usize;
    let span = (half as f64 * ratio.max(1.0)) as i64;
    (0..n_out)
        .map(|n| {
            let pos = n as f64 * ratio;
            let c = pos.floor() as i64;
            let mut acc = 0.0f64;
            let mut wsum = 0.0f64;
            for i in c - span + 1..=c + span {
                if i < 0 || i as usize >= x.len() {
                    continue;
                }
                let t = pos - i as f64;
                let u = t / span as f64;
                let w = 0.5 + 0.5 * (std::f64::consts::PI * u).cos();
                let a = std::f64::consts::PI * t * cut;
                let h = if a.abs() < 1e-9 { cut } else { a.sin() / (std::f64::consts::PI * t) };
                acc += x[i as usize] as f64 * h * w;
                wsum += h * w;
            }
            (acc / wsum.max(1e-9)) as f32
        })
        .collect()
}

fn load_list(list: &str, sinc: bool) -> Vec<(String, String, Vec<f32>)> {
    std::fs::read_to_string(list)
        .unwrap()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(path, reference)| {
            let (rate, s) = read_wav(path);
            let mut out = Vec::new();
            if sinc {
                out = sinc_resample(&s, rate, RATE, 12);
            } else {
                crate::dictation::dsp::Resampler::new(rate, RATE).process(&s, &mut out);
            }
            (path.rsplit(['/', '\\']).next().unwrap().to_string(), reference.to_string(), out)
        })
        .collect()
}

/// `LS_CONFIGS="name:m=b,p=4;name2:p=8,hot=C:/x/hot.txt"`; per-clip rows go
/// to `LS_OUT/<name>.tsv` (id, reference, heard, ms).
#[test]
#[ignore = "needs the model on disk and a clip list"]
fn eval_decoder_settings() {
    let root = PathBuf::from(std::env::var("LIGHTSPER_MODEL_ROOT").unwrap());
    let clips = load_list(&std::env::var("LS_LIST").unwrap(), std::env::var("LS_SINC").is_ok());
    let out = PathBuf::from(std::env::var("LS_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let mut base: Option<Vec<usize>> = None;
    for cfg in std::env::var("LS_CONFIGS").unwrap().split(';') {
        let (name, spec) = cfg.split_once(':').unwrap_or((cfg, ""));
        let (tune, hot_file) = tune_from(spec);
        let l = open_at_tuned(&root, &tune).unwrap();
        let words: Vec<String> = hot_file
            .map(|f| std::fs::read_to_string(f).unwrap().lines().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect())
            .unwrap_or_default();
        let hot = hotwords(&words, &l.pieces);
        let _ = l.rec.decode(&clips[0].2, &hot);
        let mut rows = Vec::new();
        let t0 = Instant::now();
        for (id, reference, s) in &clips {
            let t = Instant::now();
            let (text, _, _) = l.rec.decode(s, &hot);
            rows.push(Row { id: id.clone(), reference: reference.clone(), heard: text.trim().to_string(), ms: t.elapsed().as_millis() });
        }
        let total = t0.elapsed().as_millis();
        let body: String = rows.iter().map(|r| format!("{}\t{}\t{}\t{}\n", r.id, r.reference, r.heard, r.ms)).collect();
        std::fs::write(out.join(format!("{name}.tsv")), body).unwrap();
        let (w, wa, used, per) = score(&rows);
        let (better, worse) = match &base {
            Some(b) => (
                per.iter().zip(b).filter(|(a, b)| a < b).count(),
                per.iter().zip(b).filter(|(a, b)| a > b).count(),
            ),
            None => (0, 0),
        };
        eprintln!("RESULT {name}: WER {w:.2}% accent-insensitive {wa:.2}% clips {used} better {better} worse {worse} decode {total} ms [{spec}]");
        if base.is_none() {
            base = Some(per);
        }
    }
}

#[test]
fn normalization_keeps_accents_or_folds_them() {
    assert_eq!(normalize("¿Qué hacés, Pablo?", true), vec!["qué", "hacés", "pablo"]);
    assert_eq!(normalize("¿Qué hacés, Pablo?", false), vec!["que", "haces", "pablo"]);
}

#[test]
fn edits_count_word_errors() {
    let w = |s: &str| normalize(s, true);
    assert_eq!(edits(&w("a b c"), &w("a x c")), 1);
    assert_eq!(edits(&w("a b c"), &w("a c")), 1);
    assert_eq!(edits(&w("a"), &w("a b")), 1);
}
