//! Rioplatense (Argentine) Spanish for the local model. It was trained on
//! Spanish that is mostly not voseo, so it writes "puedes" for "podés" and
//! "crees" for "querés". These words are always pushed into its search, next
//! to the personal dictionary.

/// Voseo forms and Rioplatense words, with their accents.
pub const WORDS: [&str; 21] = [
    "vos", "sos", "tenés", "querés", "podés", "decime", "callate", "che", "dale", "laburo", "papá", "mamá", "ayudás", "hacés", "sabés",
    "mirá", "fijate", "acá", "venís", "decís", "subte",
];

/// The dictionary words and then the Rioplatense ones, none twice (the
/// case a user wrote a word in wins). Each Rioplatense word goes in
/// lowercase and capitalized: with the lowercase form alone the search
/// followed it even at the start of a sentence (7 of 909 clips; 1 with both).
pub fn with_dictionary(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = words.to_vec();
    for w in WORDS {
        if !words.iter().any(|x| x.trim().to_lowercase() == w) {
            out.push(w.to_string());
            out.push(capitalized(w));
        }
    }
    out
}

fn capitalized(word: &str) -> String {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The search can still follow a lowercase Rioplatense word from the first
/// sound, and then it also leaves out the final stop ("mirá qué linda foto").
/// The model starts every other dictation with a capital and ends it with a
/// stop, so a text that starts on one of these words in lowercase gets both.
pub fn sentence_start(text: &str) -> String {
    let rest = text.trim_start_matches(['¿', '¡']);
    let lead = &text[..text.len() - rest.len()];
    let word: String = rest.chars().take_while(|c| c.is_alphabetic()).collect();
    if !WORDS.contains(&word.as_str()) {
        return text.to_string();
    }
    let mut out = format!("{lead}{}{}", capitalized(&word), &rest[word.len()..]);
    if !out.trim_end().ends_with(['.', '?', '!', '…']) {
        out = format!("{}.", out.trim_end());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dictionary_comes_first_and_the_voseo_words_follow() {
        let d = vec!["Groq".to_string(), "Kaszubski".to_string()];
        let all = with_dictionary(&d);
        assert_eq!(&all[..2], &d[..]);
        assert!(all.contains(&"podés".to_string()) && all.contains(&"che".to_string()));
        assert_eq!(all.len(), 2 + 2 * WORDS.len());
    }

    #[test]
    fn a_word_the_user_already_has_is_not_added_twice() {
        let all = with_dictionary(&["Che".to_string(), " podés ".to_string()]);
        assert_eq!(all.iter().filter(|w| w.trim().to_lowercase() == "che").count(), 1);
        assert_eq!(all.iter().filter(|w| w.trim().to_lowercase() == "podés").count(), 1);
        assert_eq!(all.len(), 2 + 2 * (WORDS.len() - 2));
    }

    #[test]
    fn no_dictionary_still_has_the_voseo_words() {
        assert_eq!(with_dictionary(&[]).len(), 2 * WORDS.len());
    }

    #[test]
    fn each_word_is_pushed_lowercase_and_capitalized() {
        let all = with_dictionary(&[]);
        assert!(all.contains(&"podés".to_string()) && all.contains(&"Podés".to_string()));
        assert!(all.contains(&"acá".to_string()) && all.contains(&"Acá".to_string()));
    }

    #[test]
    fn a_dictation_that_starts_on_a_lowercase_voseo_word_gets_its_capital_and_stop() {
        assert_eq!(sentence_start("mirá qué linda foto"), "Mirá qué linda foto.");
        assert_eq!(sentence_start("tenés que encargarte de todo eso."), "Tenés que encargarte de todo eso.");
        assert_eq!(sentence_start("¿podés venir mañana?"), "¿Podés venir mañana?");
        assert_eq!(sentence_start("acá, entre nos, está buena"), "Acá, entre nos, está buena.");
    }

    #[test]
    fn any_other_dictation_is_left_as_heard() {
        for t in ["Tenés agua.", "iPhone nuevo", "vosotros sabéis", "y después mirá esto", "", "Hola"] {
            assert_eq!(sentence_start(t), t);
        }
    }
}
