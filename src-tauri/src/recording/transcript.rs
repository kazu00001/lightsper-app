//! Timestamped transcript of a recording, as a Markdown file next to the
//! video. It is written for an AI to read: one line per sentence with the
//! moment it was said, so the model can match speech to the video.

use std::path::{Path, PathBuf};

use crate::dictation::Segment;

/// `m:ss`, or `h:mm:ss` from one hour on.
fn clock(ms: u64, pad_minutes: bool) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    match (h, pad_minutes) {
        (0, true) => format!("{m:02}:{s:02}"),
        (0, false) => format!("{m}:{s:02}"),
        _ => format!("{h}:{m:02}:{s:02}"),
    }
}

/// The transcript file for `video`: same folder and name, `.md`.
pub fn md_path(video: &Path) -> PathBuf {
    video.with_extension("md")
}

pub fn to_markdown(video_name: &str, duration_ms: u64, segments: &[Segment]) -> String {
    let mut md = format!("# Transcripción — {video_name} ({})\n\n", clock(duration_ms, false));
    for s in segments {
        md.push_str(&format!("[{}] {}\n", clock(s.start_ms, true), s.text.trim()));
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictation::Segment;
    use std::path::Path;

    #[test]
    fn markdown_has_a_title_and_one_timed_line_per_segment() {
        let segs = vec![Segment::new(0, "Bueno, acá abro el menú."), Segment::new(7_400, "Fijate que se corta abajo.")];
        let md = to_markdown("Grabación 2026-11-26 2243.mp4", 40_000, &segs);
        assert_eq!(
            md,
            "# Transcripción — Grabación 2026-11-26 2243.mp4 (0:40)\n\n[00:00] Bueno, acá abro el menú.\n[00:07] Fijate que se corta abajo.\n"
        );
    }

    #[test]
    fn long_videos_use_hours() {
        let md = to_markdown("v.mp4", 3_725_000, &[Segment::new(3_661_000, "Tarde.")]);
        assert!(md.starts_with("# Transcripción — v.mp4 (1:02:05)\n"), "{md}");
        assert!(md.contains("[1:01:01] Tarde."), "{md}");
    }

    #[test]
    fn transcript_lives_next_to_the_video() {
        assert_eq!(md_path(Path::new("C:/V/Grabación 1.mp4")), Path::new("C:/V/Grabación 1.md"));
    }
}
