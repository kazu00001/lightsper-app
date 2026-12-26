//! Personal dictionary ("palabra detectada → corrección"): pure rule
//! application and Whisper prompt building. Storage lives in `store.rs`.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::voice::ends_sentence;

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

/// The dictionary's words for Lightsper Model to push and fix by sound:
/// the corrected spellings, once each. Long phrases (a signature, an
/// address) are not words anyone says as one name.
pub fn rules_words(rules: &[DictRule]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    rules
        .iter()
        .filter(|r| r.enabled)
        .map(|r| r.to.trim())
        .filter(|w| !w.is_empty() && w.split_whitespace().count() <= 3 && w.chars().count() <= 40)
        .filter(|w| seen.insert(w.to_lowercase()))
        .map(str::to_string)
        .collect()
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

/// Phrases Whisper is known to invent on silence or noise. They are dropped
/// only as a whole chunk, or as the whole last sentence of a dictation, so
/// real speech containing them is kept.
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

/// What Whisper answers when a piece holds only air, a hum or a chair. All of
/// them can be said too, so they are only a reason to listen again.
const CLOSERS: [&str; 10] = [
    "gracias",
    "muchas gracias",
    "suscribete al canal",
    "un saludo",
    "amen",
    "oh",
    "thank you",
    "obrigado",
    "obrigada",
    "muito obrigado",
];

/// The last word of `text` when the whole of it is one of `CLOSERS`.
pub fn lone_closer(text: &str) -> Option<String> {
    let words: Vec<String> = text.split_whitespace().map(word_key).filter(|w| !w.is_empty()).collect();
    CLOSERS.contains(&words.join(" ").as_str()).then(|| words.last().cloned()).flatten()
}

/// How many times in a row `text` ends in `word` (as `lone_closer` gives it).
pub fn times_at_end(text: &str, word: &str) -> usize {
    text.split_whitespace().rev().map(word_key).filter(|w| !w.is_empty()).take_while(|w| w == word).count()
}

/// A run at the end of a dictation counts as a loop from this many repeats,
/// of one word and of a group of two or more words. Under them it can be
/// something that was said. The two go together: one word eight times is
/// also a pair of them four times.
const LOOP_WORD_REPEATS: usize = 8;
const LOOP_GROUP_REPEATS: usize = 4;
/// The longest group that is looked for, in words.
const LOOP_GROUP_MAX: usize = 40;

/// A whole dictation without what the model invents on the silence that
/// closes it: a known phrase standing as its own last sentence goes, and a
/// loop at the end is cut down to its first occurrence. Any other text comes
/// back byte for byte.
pub fn strip_trailing_hallucination(text: &str) -> String {
    let words: Vec<Range<usize>> = text
        .split_whitespace()
        .map(|w| {
            let start = w.as_ptr() as usize - text.as_ptr() as usize;
            start..start + w.len()
        })
        .collect();
    let keys: Vec<String> = words.iter().map(|w| word_key(&text[w.clone()])).collect();
    // The words and the bytes of the text that stay.
    let (mut n, mut end) = (words.len(), text.len());
    loop {
        if let Some(keep) = without_loop(&keys[..n]) {
            n = keep;
            // The pause mark between two repeats goes with the repeats.
            end = text[..words[n - 1].end].trim_end_matches([',', ';', ':']).len();
        } else if let Some(keep) = without_known_sentence(text, &words[..n], &keys[..n]) {
            n = keep;
            end = if n == 0 { 0 } else { words[n - 1].end };
        } else {
            break;
        }
    }
    // Marks alone ("...") left by a cut are not something that was said.
    if n < words.len() && keys[..n].iter().all(String::is_empty) {
        return String::new();
    }
    text[..end].to_string()
}

/// How many words stay when the end is a loop: what comes before it and its
/// first occurrence. The smallest group is tried first.
fn without_loop(keys: &[String]) -> Option<usize> {
    let n = keys.len();
    (1..=LOOP_GROUP_MAX.min(n / LOOP_GROUP_REPEATS)).find_map(|group| {
        let repeats = if group == 1 { LOOP_WORD_REPEATS } else { LOOP_GROUP_REPEATS };
        // How many words back the end keeps repeating itself every `group`.
        let mut run = group;
        while run < n && keys[n - 1 - run] == keys[n - 1 - run + group] {
            run += 1;
        }
        (run >= repeats * group).then(|| n - run + group)
    })
}

/// How many words stay when the last sentence is one of the known phrases
/// and nothing else. A sentence starts after a word that ends one, or after
/// a line break.
fn without_known_sentence(text: &str, words: &[Range<usize>], keys: &[String]) -> Option<usize> {
    let start = (1..words.len())
        .rev()
        .find(|&i| {
            let before = &words[i - 1];
            text[before.clone()].ends_with(ends_sentence) || text[before.end..words[i].start].contains('\n')
        })
        .unwrap_or(0);
    // A mark standing alone ("-", "¡") is not a word of the sentence.
    let said = || keys[start..].iter().filter(|k| !k.is_empty()).map(String::as_str);
    HALLUCINATIONS
        .iter()
        .any(|phrase| phrase.split_whitespace().map(word_key).eq(said()))
        .then_some(start)
}

/// A word as the two checks above compare it: lowercase, without accents and
/// without the marks around it, so "¡Vídeo!" is "video".
fn word_key(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            other => other,
        })
        .collect()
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

    #[test]
    fn a_known_phrase_standing_as_the_last_sentence_goes() {
        assert_eq!(
            strip_trailing_hallucination("Mañana te mando el informe. Gracias por ver el video."),
            "Mañana te mando el informe."
        );
        // A line break closes a sentence too.
        assert_eq!(strip_trailing_hallucination("Nos vemos el lunes\nThank you for watching."), "Nos vemos el lunes");
        assert_eq!(strip_trailing_hallucination("Hola.\r\nGracias por ver el video.\r\n"), "Hola.");
        // The short phrase, with no mark closing it.
        assert_eq!(strip_trailing_hallucination("Hola, cómo estás. Gracias por ver"), "Hola, cómo estás.");
        // One after the other, each as its own sentence.
        assert_eq!(
            strip_trailing_hallucination("Listo. Subtítulos realizados por la comunidad de Amara.org. ¡Gracias por ver el video!"),
            "Listo."
        );
    }

    #[test]
    fn accents_and_case_do_not_hide_a_known_phrase() {
        assert_eq!(strip_trailing_hallucination("Listo. Gracias por ver el vídeo."), "Listo.");
        assert_eq!(strip_trailing_hallucination("Listo. GRACIAS POR VER EL VIDEO"), "Listo.");
        // The whole text can be one: nothing is left, and marks alone are
        // not something that was said.
        assert_eq!(strip_trailing_hallucination("Gracias por ver el vídeo."), "");
        assert_eq!(strip_trailing_hallucination("... Gracias por ver el vídeo."), "");
    }

    #[test]
    fn a_loop_at_the_end_is_cut_down_to_one_occurrence() {
        // Four repeats of a group of two or more words.
        assert_eq!(
            strip_trailing_hallucination("Eso es todo. Nos vemos pronto. Nos vemos pronto. Nos vemos pronto. Nos vemos pronto."),
            "Eso es todo. Nos vemos pronto."
        );
        // Eight repeats of one word.
        assert_eq!(
            strip_trailing_hallucination("Dale. Gracias. Gracias. Gracias. Gracias. Gracias. Gracias. Gracias. Gracias."),
            "Dale. Gracias."
        );
        // A loop the model's limit cut mid-group: the pause mark between
        // repeats does not stay dangling.
        assert_eq!(strip_trailing_hallucination("Bueno, no sé, no sé, no sé, no sé, no"), "Bueno, no sé");
        // A known phrase in a loop leaves nothing of it.
        assert_eq!(
            strip_trailing_hallucination("Listo. Gracias por ver. Gracias por ver. Gracias por ver. Gracias por ver."),
            "Listo."
        );
        // A known phrase after the loop goes first, then the loop is cut.
        assert_eq!(
            strip_trailing_hallucination("Hola. Nos vemos pronto. Nos vemos pronto. Nos vemos pronto. Nos vemos pronto. Gracias por ver el video."),
            "Hola. Nos vemos pronto."
        );
        // The limits, from the side that is a loop.
        assert_eq!(strip_trailing_hallucination("Hola amigo nos vemos nos vemos nos vemos nos vemos"), "Hola amigo nos vemos");
        assert_eq!(strip_trailing_hallucination("Hola no no no no no no no no"), "Hola no");
        assert_eq!(strip_trailing_hallucination("Bueno nos vemos nos vemos nos vemos nos vemos nos"), "Bueno nos vemos");
    }

    #[test]
    fn any_other_text_comes_back_byte_for_byte() {
        for said in [
            // A known phrase that is not the last sentence, or not a whole one.
            "Gracias por ver el video. Te escribo mañana.",
            "Te quería decir gracias por ver el video.",
            "Te lo dejo, gracias por ver el video",
            "Gracias por ver el video que te mandé",
            // Repeats under the limits can be something said.
            "No, no, no, no.",
            "Ja ja ja ja ja ja ja",
            "Hola no no no no no no no",
            "Te quiero, te quiero, te quiero.",
            "Hola amigo nos vemos nos vemos nos vemos",
            "Bueno nos vemos nos vemos nos vemos nos",
            "1, 2, 3, 1, 2, 3, 1, 2, 3",
            // A loop that is not at the end.
            "Sí sí sí sí sí sí sí sí. Y eso fue todo.",
            // Spacing and line ends are not touched.
            "  Hola,   mundo \r\n",
            "",
        ] {
            assert_eq!(strip_trailing_hallucination(said), said);
        }
    }

    #[test]
    fn a_text_that_is_only_a_closer_is_told_apart() {
        assert_eq!(lone_closer("¡Gracias!").as_deref(), Some("gracias"));
        assert_eq!(lone_closer(" Muchas gracias. ").as_deref(), Some("gracias"));
        assert_eq!(lone_closer("¡Suscríbete al canal!").as_deref(), Some("canal"));
        assert_eq!(lone_closer("Amén.").as_deref(), Some("amen"));
        for said in ["Gracias, nos vemos.", "Dale, gracias.", "Listo.", "Chau.", "...", ""] {
            assert_eq!(lone_closer(said), None, "{said}");
        }
    }

    #[test]
    fn a_closer_is_counted_only_at_the_end() {
        assert_eq!(times_at_end("Mandame las fotos.", "gracias"), 0);
        assert_eq!(times_at_end("Gracias por las fotos.", "gracias"), 0);
        assert_eq!(times_at_end("Mandame las fotos. ¡Gracias!", "gracias"), 1);
        assert_eq!(times_at_end("Las fotos, gracias. Gracias.", "gracias"), 2);
        assert_eq!(times_at_end("", "gracias"), 0);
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
    fn the_dictionary_words_are_the_spellings_once_each_without_long_phrases() {
        let mut off = rule("grok", "Grok");
        off.enabled = false;
        let rules = vec![
            rule("kastubsky", "Kaszubski"),
            rule("grop", "Groq"),
            rule("grock", "groq"),
            off,
            rule("serpa uns", "sherpa onnx"),
            rule("mi firma", "Francisco, desarrollador de Lightsper desde Buenos Aires"),
            rule("arroba", " "),
        ];
        assert_eq!(rules_words(&rules), vec!["Kaszubski", "Groq", "sherpa onnx"]);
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
