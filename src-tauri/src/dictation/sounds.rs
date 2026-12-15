//! Sound effects in a dictation: while the sound-effect hotkey is held, the
//! raw microphone audio goes to a clip instead of the transcript, and a
//! marker takes its place in the text.

use std::time::Duration;

/// A press shorter than this is an accidental tap: dropped with its marker.
pub const MIN_CLIP: Duration = Duration::from_millis(150);

/// The sounds of one dictation: where each goes in the speech audio and its
/// raw audio at the microphone's rate.
#[derive(Debug, Default)]
pub struct SoundTake {
    pub rate: u32,
    /// Position in the 16 kHz speech audio where each sound goes.
    pub marks: Vec<usize>,
    /// Mono audio of each sound at `rate`, in order.
    pub clips: Vec<Vec<f32>>,
    current: Option<(usize, Vec<f32>)>,
}

impl SoundTake {
    pub fn new(rate: u32) -> Self {
        Self { rate, ..Default::default() }
    }

    /// The key went down with `speech_len` samples of speech so far.
    pub fn begin(&mut self, speech_len: usize) {
        if self.current.is_none() {
            self.current = Some((speech_len, Vec::new()));
        }
    }

    /// Raw microphone audio; kept only while the key is held.
    pub fn feed(&mut self, raw: &[f32]) {
        if let Some((_, clip)) = self.current.as_mut() {
            clip.extend_from_slice(raw);
        }
    }

    /// The key went up: keep the sound unless it was a tap.
    pub fn end(&mut self) {
        if let Some((at, clip)) = self.current.take() {
            let min = (self.rate as u128 * MIN_CLIP.as_millis() / 1000) as usize;
            if clip.len() >= min {
                self.marks.push(at);
                self.clips.push(clip);
            }
        }
    }

    pub fn holding(&self) -> bool {
        self.current.is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
}

fn word(lang: &str) -> &'static str {
    if lang == "en" {
        "sound"
    } else {
        "sonido"
    }
}

/// File name of the `n`-th sound (from 1).
pub fn clip_name(lang: &str, n: usize) -> String {
    format!("{}-{n}.wav", word(lang))
}

/// Text that takes the place of the `n`-th sound (from 1).
pub fn marker(lang: &str, n: usize) -> String {
    format!("[{} {n}]", word(lang))
}

/// The speech pieces around the sounds: `marks.len() + 1` ranges covering
/// `0..speech_len` in order (a piece may be empty).
pub fn pieces(speech_len: usize, marks: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::with_capacity(marks.len() + 1);
    let mut from = 0;
    for &m in marks {
        let m = m.clamp(from, speech_len);
        out.push(from..m);
        from = m;
    }
    out.push(from..speech_len);
    out
}

/// The text of each piece (none when nothing was said) with a marker after
/// every piece but the last.
pub fn join(texts: &[Option<String>], lang: &str) -> String {
    let mut parts = Vec::new();
    for (i, t) in texts.iter().enumerate() {
        if let Some(t) = t.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            parts.push(t.to_string());
        }
        if i + 1 < texts.len() {
            parts.push(marker(lang, i + 1));
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_key_keeps_the_raw_audio_and_marks_where_it_was() {
        let mut t = SoundTake::new(48_000);
        t.begin(16_000);
        assert!(t.holding());
        t.feed(&vec![0.1; 9_600]); // 200 ms at 48 kHz
        t.end();
        assert!(!t.holding());
        assert_eq!(t.marks, vec![16_000]);
        assert_eq!(t.clips.len(), 1);
        assert_eq!(t.clips[0].len(), 9_600);
    }

    #[test]
    fn a_tap_shorter_than_150_ms_is_dropped_with_its_mark() {
        let mut t = SoundTake::new(48_000);
        t.begin(0);
        t.feed(&vec![0.1; 4_800]); // 100 ms
        t.end();
        assert!(t.is_empty());
        assert!(t.marks.is_empty());
    }

    #[test]
    fn audio_outside_a_hold_is_not_kept() {
        let mut t = SoundTake::new(16_000);
        t.feed(&vec![0.1; 16_000]);
        t.end();
        assert!(t.is_empty());
    }

    #[test]
    fn speech_is_split_at_each_mark() {
        assert_eq!(pieces(100, &[30, 60]), vec![0..30, 30..60, 60..100]);
        assert_eq!(pieces(100, &[]), vec![0..100]);
        assert_eq!(pieces(50, &[50]), vec![0..50, 50..50]);
    }

    #[test]
    fn markers_sit_between_the_spoken_pieces() {
        let t = [Some("Cuando bloqueás,".to_string()), Some("cuando pegás,".to_string()), None];
        assert_eq!(join(&t, "es"), "Cuando bloqueás, [sonido 1] cuando pegás, [sonido 2]");
    }

    #[test]
    fn only_sounds_gives_only_markers() {
        assert_eq!(join(&[None, None], "es"), "[sonido 1]");
        assert_eq!(join(&[None, None, None], "en"), "[sound 1] [sound 2]");
    }

    #[test]
    fn names_follow_the_ui_language() {
        assert_eq!(clip_name("es", 1), "sonido-1.wav");
        assert_eq!(marker("es", 2), "[sonido 2]");
        assert_eq!(clip_name("en", 1), "sound-1.wav");
        assert_eq!(marker("en", 3), "[sound 3]");
    }
}
