//! Sound-based correction of dictionary words after a transcription: a word
//! the engine wrote the way it heard it ("Kastubsky", "Grop") becomes the
//! dictionary's spelling ("Kaszubski", "Groq") when both sound nearly the
//! same. Common words and words already spelled right are never touched.

/// Rough sound key, leaning on Spanish: letters that sound alike map to one.
pub fn sound_key(s: &str) -> String {
    let plain: String = s.to_lowercase().chars().filter_map(fold).collect();
    let mut k = plain;
    for (from, to) in [
        ("ph", "f"),
        ("gh", ""),
        ("sh", "s"),
        ("sz", "s"),
        ("zs", "s"),
        ("qu", "k"),
        ("ce", "se"),
        ("ci", "si"),
        ("c", "k"),
        ("q", "k"),
        ("z", "s"),
        ("x", "ks"),
        ("v", "b"),
        ("w", "b"),
        ("ll", "i"),
        ("y", "i"),
        ("h", ""),
        ("j", "g"),
        ("ee", "i"),
        ("ea", "i"),
    ] {
        k = k.replace(from, to);
    }
    let mut out = String::with_capacity(k.len());
    for c in k.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// A lowercase letter without its accent (ñ stays), or None for anything else.
fn fold(c: char) -> Option<char> {
    let base = match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        c => c,
    };
    (base.is_ascii_lowercase() || base == 'ñ').then_some(base)
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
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

struct Target<'a> {
    text: &'a str,
    key: String,
    letters: String,
}

/// The letters of a word, without the punctuation around it.
fn core(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

/// The dictionary entry that sounds like `heard` (closest first), if any.
fn sounds_like<'a>(targets: &'a [Target<'a>], heard: &str) -> Option<&'a Target<'a>> {
    let key = sound_key(heard);
    targets
        .iter()
        .map(|t| (distance(&key, &t.key), t))
        .filter(|(d, t)| *d <= t.key.chars().count() / 4)
        .min_by_key(|(d, _)| *d)
        .map(|(_, t)| t)
}

/// `text` with every word (or pair of words) that sounds like one of
/// `words` replaced by that word's spelling.
pub fn correct(text: &str, words: &[String], is_common: &dyn Fn(&str) -> bool) -> String {
    let targets: Vec<Target> = words
        .iter()
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .map(|w| Target { text: w, key: sound_key(w), letters: w.to_lowercase().split_whitespace().collect() })
        .filter(|t| t.key.chars().count() >= 4)
        .collect();
    if targets.is_empty() {
        return text.to_string();
    }
    // Words and the exact spacing after each one.
    let mut tokens: Vec<(&str, &str)> = Vec::new();
    let lead_len = text.len() - text.trim_start().len();
    let mut rest = &text[lead_len..];
    while !rest.is_empty() {
        let w_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let after = &rest[w_end..];
        let s_end = after.find(|c: char| !c.is_whitespace()).unwrap_or(after.len());
        tokens.push((&rest[..w_end], &after[..s_end]));
        rest = &after[s_end..];
    }
    let known = |w: &str| targets.iter().any(|t| t.letters == w.to_lowercase());
    // A word that may be a misheard dictionary word.
    let open = |w: &str, min: usize| w.chars().count() >= min && !is_common(&w.to_lowercase()) && !known(w);
    let mut out = String::from(&text[..lead_len]);
    let mut i = 0;
    while i < tokens.len() {
        let (word, space) = tokens[i];
        if i + 1 < tokens.len() {
            let (next, next_space) = tokens[i + 1];
            let (a, b) = (core(word), core(next));
            // Punctuation between the two means they are not one name.
            let joined = word.ends_with(char::is_alphanumeric) && next.starts_with(char::is_alphanumeric);
            if joined && open(a, 3) && open(b, 3) {
                if let Some(t) = sounds_like(&targets, &format!("{a}{b}")) {
                    out.push_str(&word[..word.find(a).unwrap_or(0)]);
                    out.push_str(t.text);
                    out.push_str(&next[b.len()..]);
                    out.push_str(next_space);
                    i += 2;
                    continue;
                }
            }
        }
        let a = core(word);
        if open(a, 4) {
            if let Some(t) = sounds_like(&targets, a) {
                let at = word.find(a).unwrap_or(0);
                out.push_str(&word[..at]);
                out.push_str(t.text);
                out.push_str(&word[at + a.len()..]);
                out.push_str(space);
                i += 1;
                continue;
            }
        }
        out.push_str(word);
        out.push_str(space);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn common(w: &str) -> bool {
        ["el", "la", "a", "de", "por", "con", "en", "como", "esta", "nueva", "fue", "que", "corre", "modelo"].contains(&w)
    }

    fn fix(text: &str, words: &[&str]) -> String {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        correct(text, &words, &common)
    }

    #[test]
    fn a_name_written_as_it_sounds_gets_the_dictionary_spelling() {
        assert_eq!(fix("Mandéle el informe a Kastubsky por Slack.", &["Kaszubski", "Slack"]), "Mandéle el informe a Kaszubski por Slack.");
        assert_eq!(fix("Configure Grop como respaldo en la nube.", &["Groq"]), "Configure Groq como respaldo en la nube.");
    }

    #[test]
    fn two_heard_words_can_become_one_dictionary_entry() {
        assert_eq!(
            fix("El modelo Perakit corre con Serpa Uns en la computadora.", &["Parakeet", "sherpa onnx"]),
            "El modelo Parakeet corre con sherpa onnx en la computadora."
        );
    }

    #[test]
    fn a_word_already_right_keeps_its_neighbours() {
        assert_eq!(fix("Subimos la versión nueva a Vercel esta mañana.", &["Vercel"]), "Subimos la versión nueva a Vercel esta mañana.");
    }

    #[test]
    fn ordinary_speech_is_left_alone() {
        let text = "Aún intentan establecer cuán importante fue el impacto y de qué modo afectará al planeta.";
        assert_eq!(fix(text, &["Lightsper", "Tauri", "Vercel", "Zustand", "Kubernetes", "Kaszubski", "Slack", "Groq", "Parakeet"]), text);
    }

    #[test]
    fn punctuation_around_the_word_stays() {
        assert_eq!(fix("¿Usás Grop?", &["Groq"]), "¿Usás Groq?");
        assert_eq!(fix("«Perakit», dijo.", &["Parakeet"]), "«Parakeet», dijo.");
    }

    #[test]
    fn short_words_and_an_empty_dictionary_change_nothing() {
        assert_eq!(fix("Get the code.", &["Git"]), "Get the code.");
        assert_eq!(fix("Configure Grop.", &[]), "Configure Grop.");
    }

    #[test]
    fn line_breaks_and_spacing_are_kept() {
        assert_eq!(fix("Hola Grop\nchau  Grop", &["Groq"]), "Hola Groq\nchau  Groq");
    }

    #[test]
    fn letters_that_sound_alike_share_a_key() {
        assert_eq!(sound_key("Parakeet"), sound_key("Parakit"));
        assert_eq!(sound_key("Vercel"), sound_key("Bercel"));
        assert_eq!(sound_key("Zustand"), sound_key("Sustand"));
    }
}
