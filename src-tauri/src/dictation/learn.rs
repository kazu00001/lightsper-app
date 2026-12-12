//! The dictionary learns from you. Two sources, both suggestions only:
//! - corrections: when you fix the same words the same way twice (in the
//!   History or the recorder's editor), it offers a rule for them;
//! - your words: names, brands and terms you say often that are not common
//!   Spanish, offered as vocabulary so the model spells them right.
//! Nothing is added without you; "Ignorar" hides a suggestion for good.

use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Times the same correction has to happen before it is suggested.
pub const SEEN_TO_SUGGEST: i64 = 2;

/// Words changed for other words between two versions of a text: each
/// replaced run of 1 to 3 words, punctuation aside. Added or removed words
/// alone are not corrections of the transcription.
pub fn word_swaps(before: &str, after: &str) -> Vec<(String, String)> {
    let words = |s: &str| -> Vec<String> {
        s.split_whitespace()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
            .filter(|w| !w.is_empty())
            .collect()
    };
    let (a, b) = (words(before), words(after));
    // Long texts rewritten wholesale are not word fixes; keep the table small.
    if a.is_empty() || b.is_empty() || a.len() > 400 || b.len() > 400 {
        return Vec::new();
    }
    // Longest common subsequence, then walk it to find replaced runs.
    let (n, m) = (a.len(), b.len());
    let mut lcs = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut del, mut ins): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    let mut flush = |del: &mut Vec<&str>, ins: &mut Vec<&str>| {
        if (1..=3).contains(&del.len()) && (1..=3).contains(&ins.len()) {
            out.push((del.join(" "), ins.join(" ")));
        }
        del.clear();
        ins.clear();
    };
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            flush(&mut del, &mut ins);
            i += 1;
            j += 1;
        } else if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            ins.push(&b[j]);
            j += 1;
        } else {
            del.push(&a[i]);
            i += 1;
        }
    }
    flush(&mut del, &mut ins);
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    pub from: String,
    pub to: String,
    pub seen: i64,
}

pub fn create_table(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS dictation_learn (
            from_key TEXT NOT NULL,
            to_text TEXT NOT NULL,
            seen INTEGER NOT NULL DEFAULT 0,
            dismissed INTEGER NOT NULL DEFAULT 0,
            last_at INTEGER NOT NULL,
            PRIMARY KEY (from_key, to_text)
         );",
    )
}

/// Count each correction once more.
pub fn record(c: &Connection, swaps: &[(String, String)], now: i64) -> rusqlite::Result<()> {
    for (from, to) in swaps {
        c.execute(
            "INSERT INTO dictation_learn (from_key, to_text, seen, last_at) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(from_key, to_text) DO UPDATE SET seen = seen + 1, last_at = excluded.last_at",
            params![from.to_lowercase(), to, now],
        )?;
    }
    Ok(())
}

/// Lowercased words already covered by the dictionary (heard or written).
fn known(c: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut st = c.prepare("SELECT from_text, to_text FROM dictation_dict")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashSet::new();
    for r in rows {
        let (f, t) = r?;
        out.insert(f.trim().to_lowercase());
        out.insert(t.trim().to_lowercase());
    }
    Ok(out)
}

/// Corrections seen often enough, not ignored and not already a rule.
pub fn suggestions(c: &Connection) -> rusqlite::Result<Vec<Correction>> {
    let known = known(c)?;
    let mut st = c.prepare(
        "SELECT from_key, to_text, seen FROM dictation_learn
         WHERE seen >= ?1 AND dismissed = 0 AND to_text <> '' ORDER BY seen DESC, last_at DESC LIMIT 40",
    )?;
    let rows = st.query_map([SEEN_TO_SUGGEST], |r| Ok(Correction { from: r.get(0)?, to: r.get(1)?, seen: r.get(2)? }))?;
    let mut out = Vec::new();
    for r in rows {
        let r = r?;
        if !known.contains(&r.from) {
            out.push(r);
        }
    }
    out.truncate(10);
    Ok(out)
}

/// Never suggest this correction (or this word, when `to` is empty) again.
pub fn dismiss(c: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO dictation_learn (from_key, to_text, seen, dismissed, last_at) VALUES (?1, ?2, 0, 1, 0)
         ON CONFLICT(from_key, to_text) DO UPDATE SET dismissed = 1",
        params![from.trim().to_lowercase(), to.trim()],
    )?;
    Ok(())
}

/// A word you say often that common Spanish does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YourWord {
    pub word: String,
    pub seen: i64,
}

/// Times a word has to appear, in at least two transcripts, to be yours.
pub const WORD_SEEN: usize = 3;

/// Words in `texts` that are not in `common` (lowercase), said at least
/// `WORD_SEEN` times across two transcripts or more and written with a
/// capital most of the time (names, brands, terms: Whisper writes ordinary
/// words in lowercase, so this needs no big word list), minus `skip`
/// (lowercase: already in the dictionary or ignored). Spelled the way you
/// most often had it written; most frequent first.
pub fn your_words(texts: &[String], common: &HashSet<String>, skip: &HashSet<String>) -> Vec<YourWord> {
    struct Tally {
        seen: usize,
        capitalized: usize,
        texts: usize,
        last_text: usize,
        spellings: HashMap<String, usize>,
    }
    let mut tally: HashMap<String, Tally> = HashMap::new();
    for (n, text) in texts.iter().enumerate() {
        // A capital right after a full stop says nothing about the word.
        let mut sentence_start = true;
        for raw in text.split_whitespace() {
            let at_start = sentence_start;
            sentence_start = raw.ends_with(['.', '!', '?', '…']);
            let w = raw.trim_matches(|c: char| !c.is_alphanumeric());
            if w.chars().count() < 3 || !w.chars().any(char::is_alphabetic) {
                continue;
            }
            let key = w.to_lowercase();
            if common.contains(&key) || skip.contains(&key) {
                continue;
            }
            let t = tally.entry(key).or_insert(Tally { seen: 0, capitalized: 0, texts: 0, last_text: usize::MAX, spellings: HashMap::new() });
            t.seen += 1;
            if !at_start && w.chars().any(char::is_uppercase) {
                t.capitalized += 1;
            }
            if t.last_text != n {
                t.texts += 1;
                t.last_text = n;
            }
            *t.spellings.entry(w.to_string()).or_default() += 1;
        }
    }
    let mut out: Vec<YourWord> = tally
        .into_values()
        .filter(|t| t.seen >= WORD_SEEN && t.texts >= 2 && t.capitalized * 2 > t.seen)
        .map(|t| {
            let word = t.spellings.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|(w, _)| w).unwrap_or_default();
            YourWord { word, seen: t.seen as i64 }
        })
        .collect();
    out.sort_by(|a, b| b.seen.cmp(&a.seen).then_with(|| a.word.to_lowercase().cmp(&b.word.to_lowercase())));
    out.truncate(10);
    out
}

/// Everything the Dictionary offers: fixes you repeat and your words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestions {
    pub corrections: Vec<Correction>,
    pub words: Vec<YourWord>,
}

/// Suggestions from the stored transcripts (the latest 500).
pub fn all(c: &Connection) -> rusqlite::Result<Suggestions> {
    let corrections = suggestions(c)?;
    let texts: Vec<String> = {
        let mut st = c.prepare("SELECT text FROM dictation_history ORDER BY created_at DESC LIMIT 500")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut skip = known(c)?;
    let mut st = c.prepare("SELECT from_key FROM dictation_learn WHERE dismissed = 1 AND to_text = ''")?;
    for k in st.query_map([], |r| r.get::<_, String>(0))? {
        skip.insert(k?);
    }
    // A word already offered as the fix of a correction is not offered twice.
    for c in &corrections {
        skip.insert(c.to.to_lowercase());
    }
    Ok(Suggestions { corrections, words: your_words(&texts, common_words(), &skip) })
}

/// A common word (lowercase), never taken for a misheard name.
pub fn is_common(word: &str) -> bool {
    common_words().contains(word)
}

/// Common words that open sentences (`common_words.txt`).
fn common_words() -> &'static HashSet<String> {
    static WORDS: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| {
        include_str!("common_words.txt")
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .flat_map(str::split_whitespace)
            .map(str::to_lowercase)
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(a: &str, b: &str) -> (String, String) {
        (a.to_string(), b.to_string())
    }

    #[test]
    fn a_word_fixed_for_another_is_a_correction() {
        assert_eq!(word_swaps("hoy probé light super en la pc", "hoy probé Lightsper en la pc"), vec![s("light super", "Lightsper")]);
        assert_eq!(word_swaps("mandale a juan el link", "mandale a Juan el link"), vec![s("juan", "Juan")]);
        assert_eq!(
            word_swaps("uso cubernetis y doker todo el día", "uso Kubernetes y Docker todo el día"),
            vec![s("cubernetis", "Kubernetes"), s("doker", "Docker")]
        );
    }

    #[test]
    fn punctuation_added_or_removed_words_and_rewrites_are_not_corrections() {
        assert!(word_swaps("Anda bien, gracias.", "Anda bien gracias!").is_empty());
        assert!(word_swaps("anda bien", "anda muy bien").is_empty());
        assert!(word_swaps("anda muy bien", "anda bien").is_empty());
        assert!(word_swaps("esto no era lo que quise decir hoy", "mañana te escribo con calma algo mejor hoy").is_empty());
        assert!(word_swaps("igual", "igual").is_empty());
    }

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE dictation_dict (id TEXT PRIMARY KEY, from_text TEXT NOT NULL, to_text TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL);").unwrap();
        create_table(&c).unwrap();
        c
    }

    #[test]
    fn your_words_are_the_uncommon_ones_you_keep_saying() {
        let common: HashSet<String> = ["hoy", "el", "en", "la", "de", "que", "con", "y", "mañana", "deploy"].iter().map(|w| w.to_string()).collect();
        let texts: Vec<String> = [
            "Hoy el deploy de Kubernetes en Lightsper",
            "Mañana Kubernetes con Lightsper y kubernetes",
            "ok ok ok ok ok",
            "Lightsper 2026 2026 2026",
        ]
        .iter()
        .map(|t| t.to_string())
        .collect();
        let skip: HashSet<String> = ["ok".to_string()].into();
        let got = your_words(&texts, &common, &skip);
        assert_eq!(
            got,
            vec![YourWord { word: "Kubernetes".into(), seen: 3 }, YourWord { word: "Lightsper".into(), seen: 3 }]
        );
        // Ignored ones and numbers never show; one transcript is not enough.
        assert!(got.iter().all(|w| w.word != "ok" && w.word != "2026"));
    }

    #[test]
    fn your_words_come_from_your_transcripts_minus_ignored_and_known() {
        let c = Connection::open_in_memory().unwrap();
        super::super::store::create_tables(&c).unwrap();
        for (id, t) in [("a", "Hoy probé Lightsper con Kubernetes"), ("b", "Lightsper y Kubernetes"), ("c", "Bueno, Lightsper otra vez Kubernetes")] {
            super::super::store::history_add(&c, id, t, 0, "local", None).unwrap();
        }
        let words = |c: &Connection| all(c).unwrap().words.into_iter().map(|w| w.word).collect::<Vec<_>>();
        // "Hoy" and "Bueno" open sentences: common words, never yours.
        assert_eq!(words(&c), vec!["Kubernetes", "Lightsper"]);
        dismiss(&c, "Kubernetes", "").unwrap();
        c.execute("INSERT INTO dictation_dict VALUES ('r', 'lightsper', 'Lightsper', 1, 0)", []).unwrap();
        assert!(words(&c).is_empty());
    }

    #[test]
    fn a_capital_only_at_the_start_of_a_sentence_is_not_a_name() {
        let texts: Vec<String> = ["Probé otra cosa. Probé de nuevo", "Probé y listo"].iter().map(|t| t.to_string()).collect();
        assert!(your_words(&texts, &HashSet::new(), &HashSet::new()).is_empty());
    }

    #[test]
    fn a_word_always_written_lowercase_is_not_a_name() {
        let texts: Vec<String> = ["uso cubernetis y cubernetis", "otra vez cubernetis"].iter().map(|t| t.to_string()).collect();
        assert!(your_words(&texts, &HashSet::new(), &HashSet::new()).is_empty());
    }

    #[test]
    fn the_second_time_the_same_fix_happens_it_is_suggested() {
        let c = db();
        record(&c, &[s("light super", "Lightsper")], 1).unwrap();
        assert!(suggestions(&c).unwrap().is_empty());
        // Case of what was heard does not matter.
        record(&c, &[s("Light Super", "Lightsper")], 2).unwrap();
        assert_eq!(suggestions(&c).unwrap(), vec![Correction { from: "light super".into(), to: "Lightsper".into(), seen: 2 }]);
    }

    #[test]
    fn ignored_or_already_in_the_dictionary_is_not_suggested() {
        let c = db();
        for t in 0..2 {
            record(&c, &[s("doker", "Docker"), s("cubernetis", "Kubernetes")], t).unwrap();
        }
        dismiss(&c, "doker", "Docker").unwrap();
        c.execute("INSERT INTO dictation_dict VALUES ('r', 'Cubernetis', 'Kubernetes', 1, 0)", []).unwrap();
        assert!(suggestions(&c).unwrap().is_empty());
        // Seen again after being ignored: still quiet.
        record(&c, &[s("doker", "Docker")], 3).unwrap();
        assert!(suggestions(&c).unwrap().is_empty());
    }
}
