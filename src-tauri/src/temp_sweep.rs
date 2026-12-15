//! Start-up sweep of the leftovers that interrupted jobs leave in the app's
//! temp folder (`paths::temp_dir`). Four name shapes are swept, each written
//! by exactly one creator and read only by the job that made it:
//!
//! - `replay-<32 hex>` folder: the segment copies of a replay save
//!   (`recording/replay.rs`), removed by that save on every exit path.
//! - `mic-<32 hex>.wav`: the mic copy kept for the video transcript
//!   (`recording/finish.rs`), removed when that transcript is done.
//! - `voice-<32 hex>.wav`: the 16 kHz audio sent to the transcriber
//!   (`recording/finish.rs`), removed right after the call.
//! - `conv-<uuid>.wav`: the converted audio of a media transcription
//!   (`dictation/session.rs`), removed right after it is read.
//!
//! Pending video recoveries live in `paths::recordings_work_dir`, not here, and
//! the print files (`Captura *.png`) and `whisper-*` files have their own
//! housekeeping, so none of them is a candidate. The decision is pure (tested);
//! the sweep is a thin walk over the direct children of one folder.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// A leftover must be older than this before it is removed. Every job that
/// writes one of these entries ends within minutes (its longest step has a
/// ten-minute timeout), so a day is far beyond any live one.
pub const LEFTOVER_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// How long start-up settles before the sweep runs.
const START_DELAY: Duration = Duration::from_secs(20);

/// What a directory entry is, without following links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    /// A link or anything else: never swept.
    Other,
}

/// `uuid::Uuid::simple()` form: 32 lowercase hex digits.
fn is_simple_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `uuid::Uuid` display form: 8-4-4-4-12 lowercase hex digits.
fn is_hyphenated_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// Does `name` have exactly the shape one of the four creators writes, for
/// this kind of entry?
fn is_leftover_shape(name: &str, kind: EntryKind) -> bool {
    match kind {
        EntryKind::Dir => name.strip_prefix("replay-").is_some_and(is_simple_id) || name.strip_prefix("sounds-").is_some_and(is_hyphenated_id),
        EntryKind::File => {
            let wav_id = |prefix: &str| name.strip_prefix(prefix).and_then(|r| r.strip_suffix(".wav"));
            wav_id("mic-").is_some_and(is_simple_id)
                || wav_id("voice-").is_some_and(is_simple_id)
                || wav_id("conv-").is_some_and(is_hyphenated_id)
        }
        EntryKind::Other => false,
    }
}

/// Is this entry a stale leftover? Its whole name shape must match and it must
/// be strictly older than `max_age` (an entry exactly at the limit stays). A
/// modified time that is unknown or ahead of `now` never counts as stale.
pub fn is_stale_leftover(name: &str, kind: EntryKind, modified: Option<SystemTime>, now: SystemTime, max_age: Duration) -> bool {
    if !is_leftover_shape(name, kind) {
        return false;
    }
    let Some(age) = modified.and_then(|m| now.duration_since(m).ok()) else { return false };
    age > max_age
}

/// Remove the stale leftovers among the direct children of `dir`. Returns how
/// many were removed. Links are never followed and a failed delete is skipped.
pub fn sweep(dir: &Path, now: SystemTime, max_age: Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_owned) else { continue };
        let Ok(ft) = e.file_type() else { continue };
        let kind = if ft.is_symlink() {
            EntryKind::Other
        } else if ft.is_dir() {
            EntryKind::Dir
        } else if ft.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };
        let modified = e.metadata().and_then(|m| m.modified()).ok();
        if !is_stale_leftover(&name, kind, modified, now, max_age) {
            continue;
        }
        let removed = match kind {
            EntryKind::Dir => std::fs::remove_dir_all(e.path()).is_ok(),
            _ => std::fs::remove_file(e.path()).is_ok(),
        };
        if removed {
            n += 1;
        }
    }
    n
}

/// The clock reading that ages are judged against: the earlier of the one
/// taken when the app started and the one taken when the sweep runs. Whatever
/// this process created in between is then never old, even if the clock was
/// changed or the PC slept during the start-up delay.
fn sweep_reference(started: SystemTime, now: SystemTime) -> SystemTime {
    started.min(now)
}

/// Run the sweep once on a background thread, so start-up is not delayed.
pub fn start(app: &tauri::AppHandle) {
    let app = app.clone();
    let started = SystemTime::now();
    let spawned = std::thread::Builder::new().name("ct-temp-sweep".into()).spawn(move || {
        std::thread::sleep(START_DELAY);
        let now = sweep_reference(started, SystemTime::now());
        let n = sweep(&crate::paths::temp_dir(&app), now, LEFTOVER_MAX_AGE);
        log::info!("temp housekeeping: {n} stale leftover(s) removed");
    });
    if let Err(e) = spawned {
        log::warn!("temp housekeeping: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const HEX: &str = "0123456789abcdef0123456789abcdef";
    const UUID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const DAY: Duration = LEFTOVER_MAX_AGE;

    fn now() -> SystemTime {
        SystemTime::now()
    }

    fn stale(name: &str, kind: EntryKind, age: Duration) -> bool {
        let n = now();
        is_stale_leftover(name, kind, Some(n - age), n, DAY)
    }

    fn swept_patterns() -> Vec<(String, EntryKind)> {
        vec![
            (format!("replay-{HEX}"), EntryKind::Dir),
            (format!("sounds-{UUID}"), EntryKind::Dir),
            (format!("mic-{HEX}.wav"), EntryKind::File),
            (format!("voice-{HEX}.wav"), EntryKind::File),
            (format!("conv-{UUID}.wav"), EntryKind::File),
        ]
    }

    #[test]
    fn each_pattern_is_stale_after_a_day() {
        let old = DAY + Duration::from_secs(1);
        for (name, kind) in swept_patterns() {
            assert!(stale(&name, kind, old), "{name}");
        }
    }

    #[test]
    fn each_pattern_is_kept_while_fresh() {
        for (name, kind) in swept_patterns() {
            assert!(!stale(&name, kind, Duration::from_secs(60)), "{name}");
            assert!(!stale(&name, kind, Duration::ZERO), "{name}");
        }
    }

    #[test]
    fn an_entry_exactly_at_the_limit_is_kept() {
        for (name, kind) in swept_patterns() {
            assert!(!stale(&name, kind, DAY), "{name}");
        }
    }

    #[test]
    fn print_files_and_other_temp_names_are_never_stale() {
        let old = DAY * 30;
        for name in ["Captura 2026-12-09 10.00.00.png", "whisper-0123.wav", "whisper-0123.txt", "voice-1.wav", "notes.txt", "mic.wav", "tmp"] {
            assert!(!stale(name, EntryKind::File, old), "{name}");
            assert!(!stale(name, EntryKind::Dir, old), "{name}");
        }
    }

    #[test]
    fn a_name_that_only_shares_a_prefix_is_never_stale() {
        let old = DAY * 30;
        let files = [
            format!("mic-{HEX}.wav.bak"),
            format!("mic-{HEX}.WAV"),
            format!("mic-{HEX}"),
            format!("mic-{}.wav", &HEX[..31]),
            format!("mic-{HEX}0.wav"),
            format!("mic-{}.wav", HEX.to_uppercase()),
            format!("mic-{UUID}.wav"),
            "mic-.wav".to_string(),
            format!("voice-{HEX}.mp3"),
            format!("voice-{UUID}.wav"),
            format!("conv-{HEX}.wav"),
            format!("conv-{UUID}.wav.tmp"),
            format!("conv-{}.wav", UUID.replace('-', "_")),
            format!("conv-{}.wav", UUID.replace('a', "g")),
            format!("x-voice-{HEX}.wav"),
        ];
        for name in files {
            assert!(!stale(&name, EntryKind::File, old), "{name}");
        }
        let dirs = [
            format!("replay-{HEX}.old"),
            format!("replay-{UUID}"),
            format!("replay-{}", &HEX[..31]),
            "replay-".to_string(),
            "replay".to_string(),
            format!("replays-{HEX}"),
        ];
        for name in dirs {
            assert!(!stale(&name, EntryKind::Dir, old), "{name}");
        }
    }

    #[test]
    fn a_file_where_a_folder_is_expected_and_the_reverse_are_never_stale() {
        let old = DAY * 30;
        assert!(!stale(&format!("replay-{HEX}"), EntryKind::File, old));
        for (name, kind) in swept_patterns() {
            if kind == EntryKind::File {
                assert!(!stale(&name, EntryKind::Dir, old), "{name}");
            }
        }
    }

    #[test]
    fn a_link_or_other_entry_is_never_stale() {
        let old = DAY * 30;
        for (name, _) in swept_patterns() {
            assert!(!stale(&name, EntryKind::Other, old), "{name}");
        }
    }

    #[test]
    fn an_unreadable_or_future_modified_time_is_never_stale() {
        let n = now();
        for (name, kind) in swept_patterns() {
            assert!(!is_stale_leftover(&name, kind, None, n, DAY), "{name}");
            assert!(!is_stale_leftover(&name, kind, Some(n + Duration::from_secs(3600)), n, DAY), "{name}");
            assert!(!is_stale_leftover(&name, kind, Some(n + DAY * 30), n, DAY), "{name}");
        }
    }

    #[test]
    fn ages_are_judged_at_the_earlier_of_the_two_clock_readings() {
        let started = now();
        let delay = Duration::from_secs(20);
        let made = Some(started + Duration::from_secs(5));
        let leftover = Some(started - DAY * 5);
        for (name, kind) in swept_patterns() {
            // The clock jumped ahead, or the PC slept, during the start-up delay:
            // an entry this process made after it started is still fresh.
            let ahead = sweep_reference(started, started + DAY * 3);
            assert!(!is_stale_leftover(&name, kind, made, ahead, DAY), "{name}");
            // The clock was set back: entries made before and after the change stay.
            let sweep_time = started - DAY * 3 + delay;
            let back = sweep_reference(started, sweep_time);
            assert!(!is_stale_leftover(&name, kind, made, back, DAY), "{name}");
            assert!(!is_stale_leftover(&name, kind, Some(sweep_time - Duration::from_secs(5)), back, DAY), "{name}");
            // A leftover from days before the start is stale in the normal case
            // and after a jump ahead.
            assert!(is_stale_leftover(&name, kind, leftover, sweep_reference(started, started + delay), DAY), "{name}");
            assert!(is_stale_leftover(&name, kind, leftover, ahead, DAY), "{name}");
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ct-sweep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_aged(path: &Path, bytes: &[u8], age: Duration) {
        std::fs::write(path, bytes).unwrap();
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(now() - age).unwrap();
    }

    #[test]
    fn the_sweep_removes_only_the_stale_leftovers() {
        let d = scratch("only-stale");
        let old = DAY * 3;
        let fresh = Duration::from_secs(3600);
        let others: Vec<(String, &[u8])> = vec![
            (format!("mic-{HEX}.wav.bak"), b"a"),
            ("Captura 2026-12-09 10.00.00.png".into(), b"b"),
            ("whisper-1.wav".into(), b"c"),
            ("voice-1.wav".into(), b"d"),
            ("notes.txt".into(), b"e"),
        ];
        write_aged(&d.join(format!("mic-{HEX}.wav")), b"old mic", old);
        write_aged(&d.join(format!("voice-{HEX}.wav")), b"old voice", old);
        write_aged(&d.join(format!("conv-{UUID}.wav")), b"old conv", old);
        write_aged(&d.join(format!("voice-{}.wav", "f".repeat(32))), b"fresh voice", fresh);
        for (name, bytes) in &others {
            write_aged(&d.join(name), bytes, old);
        }
        // An old-named folder where a file is expected stays; a replay-named file stays.
        std::fs::create_dir_all(d.join(format!("mic-{}.wav", "e".repeat(32)))).unwrap();
        write_aged(&d.join(format!("replay-{}", "d".repeat(32))), b"a file", old);
        // A replay folder with content (fresh here, so it is aged by the clock below).
        let replay = d.join(format!("replay-{HEX}"));
        std::fs::create_dir_all(&replay).unwrap();
        std::fs::write(replay.join("seg-0.mp4"), b"segment").unwrap();

        // Real clock: only the three old files go, the fresh replay folder stays.
        assert_eq!(sweep(&d, now(), DAY), 3);
        assert!(!d.join(format!("mic-{HEX}.wav")).exists());
        assert!(!d.join(format!("voice-{HEX}.wav")).exists());
        assert!(!d.join(format!("conv-{UUID}.wav")).exists());
        assert!(replay.join("seg-0.mp4").exists());
        assert_eq!(std::fs::read(d.join(format!("voice-{}.wav", "f".repeat(32)))).unwrap(), b"fresh voice");

        // Clock two days ahead: the replay folder is stale with its content,
        // the fresh voice file too; nothing else is named by the rule.
        let later = now() + DAY * 2;
        assert_eq!(sweep(&d, later, DAY), 2);
        assert!(!replay.exists());
        assert!(!d.join(format!("voice-{}.wav", "f".repeat(32))).exists());
        for (name, bytes) in &others {
            assert_eq!(&std::fs::read(d.join(name)).unwrap(), bytes, "{name}");
        }
        assert!(d.join(format!("mic-{}.wav", "e".repeat(32))).is_dir());
        assert_eq!(std::fs::read(d.join(format!("replay-{}", "d".repeat(32)))).unwrap(), b"a file");
        assert_eq!(sweep(&d, later, DAY), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_sweep_of_a_missing_folder_removes_nothing() {
        let d = std::env::temp_dir().join(format!("ct-sweep-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(sweep(&d, now(), DAY), 0);
    }

    /// A junction needs no privilege; symlinks need one (Developer Mode or an
    /// elevated shell), so the link tests check only the links they could make.
    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    // This pins what the sweep relies on in the standard library: a link is
    // removed or skipped as a link, and its target is never entered.
    #[cfg(windows)]
    #[test]
    fn links_are_never_followed_and_a_link_is_never_swept() {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let d = scratch("links");
        // Everything a link points at lives outside the swept folder.
        let keep_dir = d.join("outside").join("keep");
        std::fs::create_dir_all(&keep_dir).unwrap();
        std::fs::write(keep_dir.join("inner.bin"), b"inner").unwrap();
        let keep_file = d.join("outside").join("keep.bin");
        std::fs::write(&keep_file, b"kept").unwrap();
        let tmp = d.join("tmp");
        std::fs::create_dir_all(&tmp).unwrap();

        // A real leftover folder with links inside it.
        let replay = tmp.join(format!("replay-{HEX}"));
        std::fs::create_dir_all(&replay).unwrap();
        std::fs::write(replay.join("seg-0.mp4"), b"segment").unwrap();
        assert!(junction(&replay.join("j"), &keep_dir), "a junction needs no privilege");
        let _ = symlink_dir(&keep_dir, replay.join("sd"));
        let _ = symlink_file(&keep_file, replay.join("sf"));
        // Links whose own names have a swept shape.
        let top_junction = tmp.join(format!("replay-{}", "a".repeat(32)));
        let top_dir_link = tmp.join(format!("replay-{}", "b".repeat(32)));
        let top_file_link = tmp.join(format!("mic-{}.wav", "c".repeat(32)));
        let top_links = [
            (junction(&top_junction, &keep_dir), &top_junction),
            (symlink_dir(&keep_dir, &top_dir_link).is_ok(), &top_dir_link),
            (symlink_file(&keep_file, &top_file_link).is_ok(), &top_file_link),
        ];
        assert!(top_links[0].0, "a junction needs no privilege");

        // A month ahead every entry is old: only the real folder goes.
        assert_eq!(sweep(&tmp, now() + DAY * 30, DAY), 1);
        assert!(!replay.exists());
        for (made, link) in top_links {
            if made {
                assert!(std::fs::symlink_metadata(link).is_ok(), "{}", link.display());
            }
        }
        assert_eq!(std::fs::read(keep_dir.join("inner.bin")).unwrap(), b"inner");
        assert_eq!(std::fs::read(&keep_file).unwrap(), b"kept");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn an_entry_that_cannot_be_deleted_is_skipped_and_not_counted() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("held");
        let held = d.join(format!("voice-{HEX}.wav"));
        std::fs::write(&held, b"held").unwrap();
        let folder = d.join(format!("replay-{HEX}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("seg-0.mp4"), b"held segment").unwrap();
        let free = d.join(format!("mic-{HEX}.wav"));
        std::fs::write(&free, b"free").unwrap();
        let later = now() + DAY * 30;
        {
            // Opened without sharing, as another program may hold them: a
            // delete fails while these handles live.
            let no_sharing = |p: &Path| std::fs::File::options().read(true).share_mode(0).open(p).unwrap();
            let _file = no_sharing(&held);
            let _segment = no_sharing(&folder.join("seg-0.mp4"));
            assert_eq!(sweep(&d, later, DAY), 1);
            assert!(!free.exists());
            assert!(held.exists());
            assert!(folder.join("seg-0.mp4").exists());
        }
        // Once they are free, the next sweep finishes the job.
        assert_eq!(sweep(&d, later, DAY), 2);
        assert!(!held.exists());
        assert!(!folder.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
