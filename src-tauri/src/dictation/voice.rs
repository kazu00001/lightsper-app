//! Voice commands (optional, `transcription.voiceCommands`): spoken
//! formatting inside one dictation (S8).
//!
//! - "nueva línea": a line break instead of the words.
//! - "punto y aparte": a period (when the sentence has none) and a line break.
//! - "borrar eso": removes the last sentence said before it, in the same
//!   dictation (never text that was pasted earlier).
//!
//! Whisper writes the commands with its own case and punctuation ("Nueva
//! línea.", "borrar eso,"), so both are ignored around the words. Line breaks
//! are Windows line breaks (`\r\n`): classic Win32 fields only break lines on
//! them, and the other apps take them as well.

use once_cell::sync::Lazy;
use regex::Regex;

const BREAK: &str = "\r\n";

static COMMAND: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:nueva\s+l[ií]nea|punto\s+y\s+aparte|borrar\s+eso)\b[.,;:!?…]*").expect("voice command regex"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    NewLine,
    Paragraph,
    DeleteLast,
}

fn command(words: &str) -> Command {
    let w = words.to_lowercase();
    if w.starts_with("nueva") {
        Command::NewLine
    } else if w.starts_with("punto") {
        Command::Paragraph
    } else {
        Command::DeleteLast
    }
}

pub(super) fn ends_sentence(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

/// Apply the voice commands of one dictation's text.
pub fn apply(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut after_command = false;
    for m in COMMAND.find_iter(text) {
        push_text(&mut out, &text[last..m.start()], after_command);
        last = m.end();
        after_command = true;
        match command(m.as_str()) {
            Command::NewLine => {
                trim_end(&mut out, &['¡', '¿']);
                out.push_str(BREAK);
            }
            Command::Paragraph => {
                // The period replaces a pause mark said right before it.
                trim_end(&mut out, &['¡', '¿', ',', ';', ':']);
                if out.chars().last().is_some_and(|c| !ends_sentence(c) && c != '\n') {
                    out.push('.');
                }
                out.push_str(BREAK);
            }
            Command::DeleteLast => delete_last_sentence(&mut out),
        }
    }
    push_text(&mut out, &text[last..], after_command);
    out.trim_matches(|c| c == ' ' || c == '\t').to_string()
}

/// Drop trailing spaces and the given marks.
fn trim_end(out: &mut String, marks: &[char]) {
    let keep = out.trim_end_matches(|c: char| c == ' ' || c == '\t' || marks.contains(&c)).len();
    out.truncate(keep);
}

/// Remove the last sentence written so far: back to the end of the sentence
/// (or line) before it, which stays. Line breaks said after that sentence go
/// with it.
fn delete_last_sentence(out: &mut String) {
    let said = out.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '¡' | '¿' | ',' | ';' | ':')).len();
    out.truncate(said);
    let open = out.trim_end_matches(ends_sentence);
    let cut = open
        .char_indices()
        .rev()
        .find(|&(_, c)| ends_sentence(c) || c == '\n')
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    out.truncate(cut);
}

/// Append the words between commands. After a command, the next words start
/// a new sentence or line when the text so far ends one.
fn push_text(out: &mut String, seg: &str, after_command: bool) {
    let seg = if after_command { seg.trim_start() } else { seg };
    if seg.is_empty() {
        return;
    }
    if !after_command {
        out.push_str(seg);
        return;
    }
    let starts_fresh = out.chars().last().is_none_or(|c| ends_sentence(c) || c == '\n');
    if !out.is_empty() && !out.ends_with('\n') {
        out.push(' ');
    }
    if starts_fresh {
        out.push_str(&capitalize(seg));
    } else {
        out.push_str(seg);
    }
}

/// Uppercase the first letter (after an opening ¿ or ¡).
fn capitalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut done = false;
    for c in s.chars() {
        if !done && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            done = true;
        } else {
            if !done && !matches!(c, '¿' | '¡' | '"' | '«' | '(') {
                done = true;
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nueva_linea_inserts_a_line_break_instead_of_the_words() {
        assert_eq!(
            apply("Hola, ¿cómo estás? Nueva línea. Te escribo por lo de mañana."),
            "Hola, ¿cómo estás?\r\nTe escribo por lo de mañana."
        );
        assert_eq!(apply("Lista: nueva linea leche, nueva línea, pan"), "Lista:\r\nLeche,\r\nPan");
    }

    #[test]
    fn punto_y_aparte_ends_the_sentence_and_breaks_the_line() {
        assert_eq!(apply("Llegué bien punto y aparte mañana te llamo"), "Llegué bien.\r\nMañana te llamo");
        // Whisper often punctuates it already: no double period.
        assert_eq!(apply("Llegué bien. Punto y aparte. Mañana te llamo."), "Llegué bien.\r\nMañana te llamo.");
        assert_eq!(apply("¿Venís? Punto y aparte. Avisame."), "¿Venís?\r\nAvisame.");
    }

    #[test]
    fn borrar_eso_removes_the_last_sentence_of_the_same_dictation() {
        assert_eq!(
            apply("Te mando el informe. Mañana no puedo. Borrar eso. El martes no puedo."),
            "Te mando el informe. El martes no puedo."
        );
        assert_eq!(apply("Hola. ¿Cómo estás? ¡Borrar eso! Chau."), "Hola. Chau.");
        // A clause after a comma is the sentence still being said.
        assert_eq!(apply("Hola. Esto está mal, borrar eso, esto está bien."), "Hola. Esto está bien.");
        // Only what was said before it, line breaks included.
        assert_eq!(apply("Primera línea. Nueva línea. Segunda. Borrar eso."), "Primera línea.\r\n");
    }

    #[test]
    fn borrar_eso_right_after_a_line_break_removes_the_sentence_before_it() {
        assert_eq!(apply("Uno. Nueva línea. Dos. Nueva línea. Borrar eso. Tres."), "Uno.\r\nTres.");
        assert_eq!(apply("Hola. Punto y aparte. Borrar eso."), "");
    }

    #[test]
    fn borrar_eso_with_nothing_before_it_leaves_nothing() {
        assert_eq!(apply("Borrar eso."), "");
        assert_eq!(apply("Hola. Borrar eso. Borrar eso."), "");
    }

    #[test]
    fn text_without_commands_is_left_alone() {
        let t = "Mañana nos vemos en la línea de llegada, eso sí, sin borrar nada.";
        assert_eq!(apply(t), t);
        assert_eq!(apply("Me borraron esos archivos."), "Me borraron esos archivos.");
    }
}
