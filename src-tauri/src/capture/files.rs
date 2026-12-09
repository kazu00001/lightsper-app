//! File housekeeping of the capture module: which files a history item owns,
//! retention of copied captures, orphan detection, print temp files and the
//! safe overwrite used by "Guardar". The decisions are pure (tested); the few
//! functions that touch the disk are thin.
//!
//! Deletion rule: only files that are direct children of the app's own
//! captures/thumbs folders are ever candidates. A capture the user saved
//! somewhere else is never deleted by this module.

use std::collections::HashSet;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Printed screenshots left in the temp folder are removed after this long.
pub const PRINT_TEMP_MAX_AGE: Duration = Duration::from_secs(60 * 60);
/// Files younger than this are never treated as orphans (a capture being
/// persisted writes the file a moment before its row).
pub const ORPHAN_MIN_AGE_MS: i64 = 10 * 60 * 1000;

fn key(p: &Path) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for c in p.components() {
        match c {
            Component::ParentDir | Component::CurDir => return None,
            other => out.push(other.as_os_str().to_string_lossy().to_lowercase()),
        }
    }
    Some(out)
}

/// Normalized (case-insensitive, lexical) form used to compare paths.
pub fn path_key(p: &Path) -> String {
    key(p).map(|k| k.join("\\")).unwrap_or_default()
}

/// `path` is a direct child of `dir` (lexically; `..` is never accepted).
pub fn is_direct_child(dir: &Path, path: &Path) -> bool {
    let (Some(d), Some(p)) = (key(dir), key(path)) else { return false };
    !d.is_empty() && p.len() == d.len() + 1 && p[..d.len()] == d[..]
}

/// Files that go away together with a history item: the image only when the
/// app owns it (inside `captures`), the thumbnail only inside `thumbs`.
pub fn files_to_delete(is_image: bool, path: &str, thumb: &str, captures: &Path, thumbs: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if is_image && !path.is_empty() && is_direct_child(captures, Path::new(path)) {
        out.push(PathBuf::from(path));
    }
    if !thumb.is_empty() && is_direct_child(thumbs, Path::new(thumb)) {
        out.push(PathBuf::from(thumb));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub created_at: i64,
}

/// Ids to delete: older than `max_age_days`, or beyond the newest `max_count`.
/// `0` disables the corresponding limit.
pub fn select_expired(items: &[Candidate], now_ms: i64, max_age_days: u32, max_count: u32) -> Vec<String> {
    let mut sorted: Vec<&Candidate> = items.iter().collect();
    sorted.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| a.id.cmp(&b.id)));
    let mut out = Vec::new();
    for (i, c) in sorted.iter().enumerate() {
        let too_old = max_age_days > 0 && now_ms - c.created_at > max_age_days as i64 * DAY_MS;
        let too_many = max_count > 0 && i >= max_count as usize;
        if too_old || too_many {
            out.push(c.id.clone());
        }
    }
    out
}

/// Files in `entries` (path, modified ms) that no history row references and
/// that are old enough not to be a capture in flight.
pub fn select_orphans(
    entries: &[(PathBuf, i64)],
    referenced: &HashSet<String>,
    now_ms: i64,
    min_age_ms: i64,
) -> Vec<PathBuf> {
    entries
        .iter()
        .filter(|(p, m)| now_ms - *m >= min_age_ms && !referenced.contains(&path_key(p)))
        .map(|(p, _)| p.clone())
        .collect()
}

/// `Captura <stamp>.png` older than `max_age` — what "Imprimir" leaves behind.
pub fn is_stale_print_file(name: &str, age: Duration, max_age: Duration) -> bool {
    name.starts_with("Captura ") && name.to_ascii_lowercase().ends_with(".png") && age > max_age
}

/// Remove stale print files from `dir`. Returns how many were deleted.
pub fn sweep_print_temp(dir: &Path, now: SystemTime, max_age: Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let age = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .unwrap_or_default();
        if e.path().is_file() && is_stale_print_file(&name, age, max_age) && std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// Sibling temp path used while writing `target` (same folder, so the final
/// rename never crosses volumes).
pub fn temp_sibling(target: &Path, token: &str) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    target.with_file_name(format!(".{name}.{token}.tmp"))
}

/// Write `bytes` to `target` without ever truncating an existing file: the
/// data goes to a temp sibling first and replaces `target` only once fully
/// written. On any error the previous file is untouched and the temp removed.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let token = format!("{}-{}", std::process::id(), uuid::Uuid::new_v4().simple());
    let tmp = temp_sibling(target, &token);
    let res = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, target));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Modified time of a file in ms since the epoch (0 when unknown).
pub fn modified_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Regular files directly inside `dir` with their modified time.
pub fn list_files(dir: &Path) -> Vec<(PathBuf, i64)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten().filter(|e| e.path().is_file()).map(|e| (e.path(), modified_ms(&e.path()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: &str, age_days: i64, now: i64) -> Candidate {
        Candidate { id: id.into(), created_at: now - age_days * DAY_MS }
    }

    #[test]
    fn only_direct_children_are_owned() {
        let caps = Path::new("C:/Users/x/AppData/Roaming/app/captures");
        assert!(is_direct_child(caps, Path::new("C:\\Users\\X\\AppData\\Roaming\\app\\CAPTURES\\a.png")));
        assert!(!is_direct_child(caps, Path::new("C:/Users/x/Pictures/a.png")));
        assert!(!is_direct_child(caps, Path::new("C:/Users/x/AppData/Roaming/app/captures/sub/a.png")));
        assert!(!is_direct_child(caps, Path::new("C:/Users/x/AppData/Roaming/app/captures/../../a.png")));
        assert!(!is_direct_child(caps, caps));
    }

    #[test]
    fn deleting_an_item_never_touches_user_saved_files() {
        let caps = Path::new("C:/data/captures");
        let thumbs = Path::new("C:/local/thumbs");
        let owned = files_to_delete(true, "C:/data/captures/a.png", "C:/local/thumbs/1.png", caps, thumbs);
        assert_eq!(owned, vec![PathBuf::from("C:/data/captures/a.png"), PathBuf::from("C:/local/thumbs/1.png")]);
        // Saved by the user elsewhere: only the thumbnail goes.
        let saved = files_to_delete(true, "C:/Users/x/Pictures/a.png", "C:/local/thumbs/2.png", caps, thumbs);
        assert_eq!(saved, vec![PathBuf::from("C:/local/thumbs/2.png")]);
        // Videos are never deleted, whatever their path; a thumbnail outside the thumbs folder is kept.
        let video = files_to_delete(false, "C:/data/captures/v.mp4", "C:/Users/x/thumb.png", caps, thumbs);
        assert!(video.is_empty());
        assert!(files_to_delete(true, "", "", caps, thumbs).is_empty());
    }

    #[test]
    fn retention_by_age_and_count() {
        let now = 100 * DAY_MS;
        let items = vec![cand("new", 1, now), cand("mid", 10, now), cand("old", 40, now), cand("older", 90, now)];
        assert_eq!(select_expired(&items, now, 30, 0), vec!["old", "older"]);
        assert_eq!(select_expired(&items, now, 0, 2), vec!["old", "older"]);
        assert_eq!(select_expired(&items, now, 30, 1), vec!["mid", "old", "older"]);
        assert!(select_expired(&items, now, 0, 0).is_empty());
        assert!(select_expired(&[], now, 30, 5).is_empty());
    }

    #[test]
    fn orphans_are_old_unreferenced_files() {
        let now = 10 * DAY_MS;
        let kept = PathBuf::from("C:/data/captures/kept.png");
        let referenced: HashSet<String> = [path_key(&kept)].into();
        let entries = vec![
            (PathBuf::from("C:/DATA/captures/KEPT.png"), 0),
            (PathBuf::from("C:/data/captures/orphan.png"), 0),
            (PathBuf::from("C:/data/captures/in-flight.png"), now - 1000),
        ];
        assert_eq!(
            select_orphans(&entries, &referenced, now, ORPHAN_MIN_AGE_MS),
            vec![PathBuf::from("C:/data/captures/orphan.png")]
        );
    }

    #[test]
    fn print_temp_files_expire_after_an_hour() {
        let hour = PRINT_TEMP_MAX_AGE;
        let old = Duration::from_secs(2 * 3600);
        assert!(is_stale_print_file("Captura 2026-12-09 10.00.00.png", old, hour));
        assert!(!is_stale_print_file("Captura 2026-12-09 10.00.00.png", Duration::from_secs(60), hour));
        assert!(!is_stale_print_file("voice-1.wav", old, hour));
        assert!(!is_stale_print_file("other.png", old, hour));
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ct-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sweeps_only_stale_print_files() {
        let d = scratch("sweep");
        std::fs::write(d.join("Captura 1.png"), b"x").unwrap();
        std::fs::write(d.join("keep.wav"), b"x").unwrap();
        // Everything is "old" relative to a clock two hours ahead.
        let later = SystemTime::now() + Duration::from_secs(2 * 3600);
        assert_eq!(sweep_print_temp(&d, later, PRINT_TEMP_MAX_AGE), 1);
        assert!(!d.join("Captura 1.png").exists());
        assert!(d.join("keep.wav").exists());
        // Fresh files stay.
        std::fs::write(d.join("Captura 2.png"), b"x").unwrap();
        assert_eq!(sweep_print_temp(&d, SystemTime::now(), PRINT_TEMP_MAX_AGE), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp() {
        let d = scratch("atomic");
        let f = d.join("shot.png");
        std::fs::write(&f, b"old").unwrap();
        write_atomic(&f, b"new").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        let names: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 1, "{names:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_atomic_write_keeps_the_previous_file() {
        let d = scratch("atomic-fail");
        // The target is a non-empty directory, so the final rename cannot succeed.
        let target = d.join("shot.png");
        std::fs::create_dir_all(target.join("inner")).unwrap();
        assert!(write_atomic(&target, b"new").is_err());
        assert!(target.join("inner").exists());
        let leftovers: Vec<_> =
            std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn temp_sibling_lives_next_to_the_target() {
        let t = temp_sibling(Path::new("C:/x/a.png"), "7");
        assert_eq!(t, PathBuf::from("C:/x/.a.png.7.tmp"));
    }
}
