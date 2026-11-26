//! Personal dictionary ("palabra detectada → corrección"): pure rule
//! application and Whisper prompt building. Storage lives in `store.rs`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictRule {
    pub id: String,
    pub from: String,
    pub to: String,
    pub enabled: bool,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Regex for one rule: case-insensitive, whole words (when the rule starts or
/// ends with a letter/digit), flexible whitespace between words.
fn rule_pattern(from: &str) -> Option<String> {
    let words: Vec<String> = from.split_whitespace().map(regex::escape).collect();
    if words.is_empty() {
        return None;
    }
    let trimmed = from.trim();
    let first = trimmed.chars().next()?;
    let last = trimmed.chars().last()?;
    let pre = if is_word_char(first) { r"\b" } else { "" };
    let post = if is_word_char(last) { r"\b" } else { "" };
    Some(format!("{pre}{}{post}", words.join(r"\s+")))
}

/// Apply every enabled rule in a single pass (longest rule first, no
/// chaining: a replacement is never matched again by another rule).
pub fn apply_rules(text: &str, rules: &[DictRule]) -> String {
    let mut active: Vec<&DictRule> = rules.iter().filter(|r| r.enabled && !r.from.trim().is_empty()).collect();
    if active.is_empty() {
        return text.to_string();
    }
    active.sort_by_key(|r| std::cmp::Reverse(r.from.trim().chars().count()));
    let mut parts = Vec::new();
    let mut targets = Vec::new();
    for r in active {
        if let Some(p) = rule_pattern(&r.from) {
            parts.push(format!("({p})"));
            targets.push(r.to.as_str());
        }
    }
    let Ok(re) = regex::Regex::new(&format!("(?i){}", parts.join("|"))) else {
        return text.to_string();
    };
    re.replace_all(text, |caps: &regex::Captures| {
        (1..caps.len())
            .find(|&i| caps.get(i).is_some())
            .map(|i| targets[i - 1])
            .unwrap_or("")
            .to_string()
    })
    .into_owned()
}

/// Vocabulary hint for Whisper: the corrected spellings, comma-separated.
pub fn rules_prompt(rules: &[DictRule], max_chars: usize) -> Option<String> {
    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    for r in rules.iter().filter(|r| r.enabled) {
        let word = r.to.trim();
        if word.is_empty() || !seen.insert(word.to_lowercase()) {
            continue;
        }
        let extra = if out.is_empty() { word.chars().count() } else { word.chars().count() + 2 };
        if out.chars().count() + extra > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(word);
    }
    (!out.is_empty()).then_some(out)
}

/// Prompt for one chunk: dictionary vocabulary plus the tail of the text
/// already transcribed (keeps style and context across chunks).
pub fn build_prompt(vocab: Option<&str>, previous: &str, max_chars: usize) -> Option<String> {
    let vocab = vocab.map(str::trim).filter(|v| !v.is_empty());
    let mut out = String::new();
    if let Some(v) = vocab {
        out.push_str(&v.chars().take(max_chars).collect::<String>());
    }
    let prev = previous.trim();
    let room = max_chars.saturating_sub(out.chars().count() + if out.is_empty() { 0 } else { 2 });
    if !prev.is_empty() && room >= 16 {
        let chars: Vec<char> = prev.chars().collect();
        let mut tail: String = chars[chars.len().saturating_sub(room)..].iter().collect();
        if chars.len() > room {
            // Start at a word boundary.
            if let Some(i) = tail.find(' ') {
                tail = tail[i + 1..].to_string();
            }
        }
        if !out.is_empty() {
            out.push_str(". ");
        }
        out.push_str(&tail);
    }
    (!out.is_empty()).then_some(out)
}

/// Phrases Whisper is known to invent on silence or noise. Only whole-chunk
/// matches are dropped, so real dictation containing them is kept.
const HALLUCINATIONS: [&str; 8] = [
    "gracias por ver el video",
    "gracias por ver",
    "subtítulos realizados por la comunidad de amara.org",
    "subtítulos por la comunidad de amara.org",
    "thank you for watching",
    "thanks for watching",
    "obrigado por assistir",
    "legendas pela comunidade amara.org",
];

/// Empty string when the whole chunk is a known hallucination.
pub fn strip_hallucination(text: &str) -> String {
    let norm: String = text
        .trim()
        .trim_matches(|c: char| c.is_ascii_punctuation() || c == '¡' || c == '¿')
        .trim()
        .to_lowercase();
    if HALLUCINATIONS.contains(&norm.as_str()) {
        String::new()
    } else {
        text.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_whole_chunk_hallucinations_only() {
        assert_eq!(strip_hallucination(" ¡Gracias por ver el video! "), "");
        assert_eq!(strip_hallucination("Thank you for watching."), "");
        assert_eq!(
            strip_hallucination("Gracias por ver el video que te mandé"),
            "Gracias por ver el video que te mandé"
        );
        assert_eq!(strip_hallucination(" hola "), "hola");
    }

    fn rule(from: &str, to: &str) -> DictRule {
        DictRule {
            id: from.into(),
            from: from.into(),
            to: to.into(),
            enabled: true,
        }
    }

    #[test]
    fn replaces_whole_word_case_insensitive() {
        let r = [rule("guisper", "Whisper")];
        assert_eq!(apply_rules("hola guisper como estas", &r), "hola Whisper como estas");
        assert_eq!(apply_rules("Guisper.", &r), "Whisper.");
        assert_eq!(apply_rules("GUISPER, guisper", &r), "Whisper, Whisper");
    }

    #[test]
    fn does_not_touch_parts_of_words() {
        assert_eq!(apply_rules("guispers y aguisper", &[rule("guisper", "Whisper")]), "guispers y aguisper");
    }

    #[test]
    fn disabled_and_empty_rules_are_ignored() {
        let mut off = rule("hola", "chau");
        off.enabled = false;
        assert_eq!(apply_rules("hola", &[off, rule("  ", "x")]), "hola");
    }

    #[test]
    fn multi_word_rules_match_flexible_spaces() {
        assert_eq!(apply_rules("uso chat  gpt hoy", &[rule("chat gpt", "ChatGPT")]), "uso ChatGPT hoy");
    }

    #[test]
    fn longest_rule_wins_and_no_chaining() {
        let r = [rule("york", "YORK"), rule("nueva york", "Nueva York")];
        assert_eq!(apply_rules("nueva york y york", &r), "Nueva York y YORK");
        let r = [rule("a", "b"), rule("b", "c")];
        assert_eq!(apply_rules("a b", &r), "b c");
    }

    #[test]
    fn accents_and_symbols() {
        assert_eq!(apply_rules("la accion.", &[rule("accion", "acción")]), "la acción.");
        assert_eq!(apply_rules("la acción.", &[rule("acción", "ACCIÓN")]), "la ACCIÓN.");
        assert_eq!(apply_rules("uso c++ hoy", &[rule("c++", "C++ moderno")]), "uso C++ moderno hoy");
        assert_eq!(apply_rules("costo $5", &[rule("$5", "cinco dólares")]), "costo cinco dólares");
    }

    #[test]
    fn replacement_is_literal() {
        assert_eq!(apply_rules("precio", &[rule("precio", "$1 y $0")]), "$1 y $0");
    }

    #[test]
    fn prompt_lists_unique_enabled_targets_within_limit() {
        let mut off = rule("x", "Oculto");
        off.enabled = false;
        let r = [rule("guisper", "Whisper"), rule("wisper", "whisper"), rule("chat gpt", "ChatGPT"), off];
        assert_eq!(rules_prompt(&r, 100).as_deref(), Some("Whisper, ChatGPT"));
        assert_eq!(rules_prompt(&r, 10).as_deref(), Some("Whisper"));
        assert_eq!(rules_prompt(&[], 100), None);
    }

    #[test]
    fn build_prompt_combines_vocab_and_previous_tail() {
        assert_eq!(build_prompt(None, "", 100), None);
        assert_eq!(build_prompt(Some("Whisper"), "", 100).as_deref(), Some("Whisper"));
        let prev = "uno dos tres cuatro cinco seis siete ocho nueve diez";
        let p = build_prompt(Some("Whisper"), prev, 40).unwrap();
        assert!(p.starts_with("Whisper. "), "{p}");
        assert!(p.ends_with("nueve diez"), "{p}");
        assert!(p.chars().count() <= 40, "{p}");
        assert!(!p.contains("uno"), "{p}");
    }
}
