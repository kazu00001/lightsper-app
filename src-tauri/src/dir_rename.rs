//! The data folders were named after the app's first name: the identifier
//! folders `com.captiontool.app` (roaming and local) and `CaptionTool` in
//! Pictures and Videos. On startup, before anything opens a file, each old
//! folder is renamed to its Lightsper name and the absolute paths the app
//! stored (database rows, settings) are rewritten to match. A rename on the
//! same drive moves nothing byte by byte, so it is instant and all or
//! nothing. When a folder cannot be moved (a file in use, another drive),
//! it stays where it is and the app keeps using it; the next start tries
//! again.

use std::path::{Path, PathBuf};

pub const OLD_IDENTIFIER: &str = "com.captiontool.app";
pub const OLD_MEDIA_FOLDER: &str = "CaptionTool";
pub const MEDIA_FOLDER: &str = "Lightsper";

#[derive(Debug, PartialEq, Eq)]
pub enum Move {
    /// The old folder is now the new one.
    Moved,
    /// No old folder: nothing to do.
    NothingOld,
    /// Both had a file or folder of the same name: those stay in the old
    /// folder, never overwriting the new one; the rest moved.
    BothExist,
    /// The old folder could not be moved; it stays in use.
    Kept(String),
    /// Not a plain folder (a link, a file): never moved, never retried.
    Skipped(String),
}

/// Notes from the move: it runs before the log file is open, so they are
/// written once it is (`flush_log`).
static NOTES: parking_lot::Mutex<Vec<(log::Level, String)>> = parking_lot::Mutex::new(Vec::new());

fn note(level: log::Level, msg: String) {
    NOTES.lock().push((level, msg));
}

/// Log what the move did, now that the log file is open.
pub fn flush_log() {
    for (level, msg) in NOTES.lock().drain(..) {
        log::log!(level, "{msg}");
    }
}

pub fn move_dir(old: &Path, new: &Path) -> Move {
    let Ok(meta) = std::fs::symlink_metadata(old) else { return Move::NothingOld };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Move::Skipped("not a plain folder".into());
    }
    if new.exists() {
        let empty = std::fs::read_dir(new).map(|mut d| d.next().is_none()).unwrap_or(false);
        if !empty || std::fs::remove_dir(new).is_err() {
            return merge_into(old, new);
        }
    }
    if let Some(parent) = new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // A process that just exited (the previous version, its webview) can
    // hold a file for a moment.
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        match std::fs::rename(old, new) {
            Ok(()) => return Move::Moved,
            Err(e) => last = e.to_string(),
        }
    }
    Move::Kept(last)
}

/// The webview's cache: rebuilt by itself, so an old copy is not worth keeping.
const WEBVIEW_CACHE: &str = "EBWebView";

/// Move each entry of `old` that `new` does not have yet (the webview may
/// have made the new local folder on a start when the old one was busy).
fn merge_into(old: &Path, new: &Path) -> Move {
    let Ok(entries) = std::fs::read_dir(old) else { return Move::Kept("cannot read the old folder".into()) };
    let (mut clash, mut err) = (false, None);
    for e in entries.flatten() {
        let target = new.join(e.file_name());
        if target.exists() {
            let both_folders = e.file_type().map(|t| t.is_dir()).unwrap_or(false) && target.is_dir();
            if e.file_name() == WEBVIEW_CACHE {
                let _ = std::fs::remove_dir_all(e.path());
            } else if both_folders {
                match merge_into(&e.path(), &target) {
                    Move::Moved | Move::NothingOld => {}
                    Move::BothExist => clash = true,
                    Move::Kept(x) | Move::Skipped(x) => err = Some(x),
                }
            } else {
                clash = true;
            }
        } else if let Err(x) = std::fs::rename(e.path(), &target) {
            err = Some(x.to_string());
        }
    }
    if std::fs::remove_dir(old).is_ok() {
        return Move::Moved;
    }
    match err {
        Some(e) => Move::Kept(e),
        None if clash => Move::BothExist,
        None => Move::Kept("the old folder is not empty".into()),
    }
}

/// `s` with an old root swapped for its new one, when it starts with one.
/// Windows paths ignore case; only whole folder names match.
pub fn rebase(s: &str, moves: &[(PathBuf, PathBuf)]) -> Option<String> {
    for (old, new) in moves {
        let o = old.to_string_lossy();
        let Some(head) = s.get(..o.len()) else { continue };
        let rest = &s[o.len()..];
        if head.eq_ignore_ascii_case(&o) && (rest.is_empty() || rest.starts_with(['\\', '/'])) {
            return Some(format!("{}{rest}", new.to_string_lossy()));
        }
    }
    None
}

/// `rebase`, unless the file is still in the old folder and not in the new
/// one (a clash or a file in use kept it there).
pub fn rebase_existing(s: &str, moves: &[(PathBuf, PathBuf)]) -> Option<String> {
    let n = rebase(s, moves)?;
    if Path::new(s).exists() && !Path::new(&n).exists() {
        return None;
    }
    Some(n)
}

/// Rebase every string in a JSON value; how many changed.
pub fn rebase_json(v: &mut serde_json::Value, moves: &[(PathBuf, PathBuf)]) -> usize {
    use serde_json::Value;
    match v {
        Value::String(s) => match rebase_existing(s, moves) {
            Some(n) => {
                *s = n;
                1
            }
            None => 0,
        },
        Value::Array(a) => a.iter_mut().map(|x| rebase_json(x, moves)).sum(),
        Value::Object(o) => o.values_mut().map(|x| rebase_json(x, moves)).sum(),
        _ => 0,
    }
}

/// Columns that hold one file path.
const PATH_COLUMNS: [(&str, &str); 5] = [
    ("media_history", "path"),
    ("media_history", "thumb"),
    ("clipboard_items", "thumb"),
    ("clipboard_shelf", "path"),
    ("dictation_sessions", "path"),
];
/// Columns that hold a JSON list of file paths.
const PATH_LIST_COLUMNS: [(&str, &str); 1] = [("clipboard_items", "paths")];

fn has_column(conn: &rusqlite::Connection, table: &str, col: &str) -> rusqlite::Result<bool> {
    let mut st = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = st.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names.iter().any(|n| n == col))
}

/// Rebase the stored file paths in the database, in one transaction.
pub fn rewrite_db(conn: &mut rusqlite::Connection, moves: &[(PathBuf, PathBuf)]) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut changed = 0;
    let columns = PATH_COLUMNS.iter().map(|c| (c, false)).chain(PATH_LIST_COLUMNS.iter().map(|c| (c, true)));
    for (&(table, col), list) in columns {
        if !has_column(&tx, table, col)? {
            continue;
        }
        let rows: Vec<(i64, String)> = {
            let mut st = tx.prepare(&format!("SELECT rowid, {col} FROM {table} WHERE {col} IS NOT NULL"))?;
            let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            r
        };
        for (rowid, value) in rows {
            let new = if list {
                let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&value) else { continue };
                (rebase_json(&mut v, moves) > 0).then(|| v.to_string())
            } else {
                rebase_existing(&value, moves)
            };
            if let Some(new) = new {
                tx.execute(&format!("UPDATE {table} SET {col} = ?1 WHERE rowid = ?2"), rusqlite::params![new, rowid])?;
                changed += 1;
            }
        }
    }
    tx.commit()?;
    Ok(changed)
}

// ------------------------------------------------------------ startup ----

/// The folders in use.
#[derive(Debug, Clone, Default)]
pub struct Roots {
    pub data: Option<PathBuf>,
    pub local: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub videos: Option<PathBuf>,
}

/// The four data folders, old and new: roaming data, local data, Pictures,
/// Videos (None where the system does not say where it is).
fn pairs(app: &tauri::AppHandle) -> [Option<(PathBuf, PathBuf)>; 4] {
    use tauri::Manager;
    let p = app.path();
    let ident = |new: tauri::Result<PathBuf>| new.ok().and_then(|n| Some((n.parent()?.join(OLD_IDENTIFIER), n)));
    let media = |base: tauri::Result<PathBuf>| base.ok().map(|b| (b.join(OLD_MEDIA_FOLDER), b.join(MEDIA_FOLDER)));
    [ident(p.app_data_dir()), ident(p.app_local_data_dir()), media(p.picture_dir()), media(p.video_dir())]
}

fn roots_of(pairs: &[Option<(PathBuf, PathBuf)>; 4]) -> Roots {
    let at = |i: usize| pairs[i].as_ref().map(|(o, n)| pick(o, n));
    Roots { data: pairs[0].as_ref().map(|(o, n)| pick_data(o, n)), local: at(1), pictures: at(2), videos: at(3) }
}

/// The folders in use, without moving anything.
pub fn resolve(app: &tauri::AppHandle) -> Roots {
    roots_of(&pairs(app))
}

/// The folder in use: the new one, unless only the old one exists.
fn pick(old: &Path, new: &Path) -> PathBuf {
    if !new.exists() && old.exists() {
        old.to_path_buf()
    } else {
        new.to_path_buf()
    }
}

/// The data folder in use: the one with the settings or the history, so a
/// new folder holding only logs never hides the real data.
fn pick_data(old: &Path, new: &Path) -> PathBuf {
    let holds = |d: &Path| d.join("settings.json").exists() || d.join("captiontool.db").exists();
    if holds(old) && !holds(new) {
        old.to_path_buf()
    } else {
        pick(old, new)
    }
}

/// Backups made before the rewrite, removed after a while.
const BACKUPS: [&str; 2] = ["settings.json.before-rename", "captiontool.db.before-rename"];
const KEEP_BACKUPS: std::time::Duration = std::time::Duration::from_secs(14 * 24 * 3600);

/// Remove backups older than `max_age`, and any half-written one.
fn prune_backups(data: &Path, max_age: std::time::Duration) {
    for b in BACKUPS {
        let _ = std::fs::remove_file(data.join(format!("{b}.tmp")));
        let p = data.join(b);
        let old_enough = std::fs::metadata(&p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= max_age);
        if old_enough {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Left in the data folder while stored paths may still point at old
/// folders; removed once they have all been rewritten.
const PENDING: &str = "paths-rewrite-pending";

/// Move what can be moved, rewrite stored paths, and return the folders to use.
pub fn run(app: &tauri::AppHandle) -> Roots {
    use tauri::Manager;
    let pairs = pairs(app);
    let data_old_new = pairs[0].clone();
    let pairs: Vec<(PathBuf, PathBuf)> = pairs.iter().flatten().cloned().collect();
    // The marker goes where the data folder is now, so it travels with it.
    if pairs.iter().any(|(old, _)| old.exists()) {
        if let Some((old, new)) = &data_old_new {
            let at = pick_data(old, new);
            if std::fs::create_dir_all(&at).is_ok() {
                let _ = std::fs::write(at.join(PENDING), b"");
            }
        }
    }
    let mut kept = false;
    for (old, new) in &pairs {
        match move_dir(old, new) {
            Move::Moved => note(log::Level::Info, format!("folders: moved {old:?} to {new:?}")),
            Move::NothingOld => {}
            Move::BothExist => note(log::Level::Warn, format!("folders: {old:?} and {new:?} both had some of the same files; those stay in the old one")),
            Move::Kept(e) => {
                kept = true;
                note(log::Level::Warn, format!("folders: could not move {old:?} ({e}); still using it"));
            }
            Move::Skipped(e) => note(log::Level::Warn, format!("folders: left {old:?} alone ({e})")),
        }
        // Files left in an old folder are still served (history, previews).
        if old.exists() {
            let _ = app.asset_protocol_scope().allow_directory(old, true);
        }
    }
    if let Some((old, new)) = &data_old_new {
        let data = pick_data(old, new);
        if data.join(PENDING).exists() {
            match rewrite_stored(&data, &moved_pairs(&pairs)) {
                Ok(n) => {
                    note(log::Level::Info, format!("folders: {n} stored paths now point at the new folders"));
                    if !kept {
                        let _ = std::fs::remove_file(data.join(PENDING));
                    }
                }
                Err(e) => note(log::Level::Error, format!("folders: could not rewrite stored paths: {e:#}")),
            }
        } else {
            prune_backups(&data, KEEP_BACKUPS);
        }
    }
    resolve(app)
}

/// Pairs whose new folder is the one in use, now or since an earlier start.
fn moved_pairs(pairs: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    pairs.iter().filter(|(_, n)| n.exists()).cloned().collect()
}

/// Rewrite settings.json and the database, each backed up first (once).
fn rewrite_stored(data: &Path, moves: &[(PathBuf, PathBuf)]) -> anyhow::Result<usize> {
    if moves.is_empty() {
        return Ok(0);
    }
    let mut changed = 0;
    let settings = data.join("settings.json");
    if let Ok(text) = std::fs::read_to_string(&settings) {
        let mut v: serde_json::Value = serde_json::from_str(&text)?;
        let n = rebase_json(&mut v, moves);
        if n > 0 {
            let backup = data.join("settings.json.before-rename");
            if !backup.exists() {
                let tmp = data.join("settings.json.before-rename.tmp");
                std::fs::copy(&settings, &tmp)?;
                std::fs::rename(&tmp, &backup)?;
            }
            let tmp = data.join("settings.json.rename-tmp");
            std::fs::write(&tmp, serde_json::to_string_pretty(&v)?)?;
            std::fs::rename(&tmp, &settings)?;
            changed += n;
        }
    }
    let db = data.join("captiontool.db");
    if db.exists() {
        let mut conn = rusqlite::Connection::open(&db)?;
        let backup = data.join("captiontool.db.before-rename");
        if !backup.exists() {
            let tmp = data.join("captiontool.db.before-rename.tmp");
            let _ = std::fs::remove_file(&tmp);
            conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
            std::fs::rename(&tmp, &backup)?;
        }
        changed += rewrite_db(&mut conn, moves)?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lightsper-rename-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_old_folder_becomes_the_new_one_with_everything_in_it() {
        let d = scratch("move");
        let (old, new) = (d.join("com.captiontool.app"), d.join("com.lightsper.app"));
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::write(old.join("settings.json"), b"{}").unwrap();
        std::fs::write(old.join("logs").join("a.log"), b"x").unwrap();
        assert_eq!(move_dir(&old, &new), Move::Moved);
        assert!(!old.exists());
        assert_eq!(std::fs::read(new.join("settings.json")).unwrap(), b"{}");
        assert!(new.join("logs").join("a.log").exists());
        // Second start: nothing left to move.
        assert_eq!(move_dir(&old, &new), Move::NothingOld);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_empty_new_folder_is_replaced_but_a_full_one_is_never_overwritten() {
        let d = scratch("both");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a"), b"old").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(move_dir(&old, &new), Move::Moved);
        assert_eq!(std::fs::read(new.join("a")).unwrap(), b"old");

        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a"), b"older").unwrap();
        assert_eq!(move_dir(&old, &new), Move::BothExist);
        assert_eq!(std::fs::read(new.join("a")).unwrap(), b"old");
        assert_eq!(std::fs::read(old.join("a")).unwrap(), b"older");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_the_new_folder_lacks_moves_in_and_the_old_webview_cache_goes() {
        let d = scratch("merge");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir_all(old.join("tools")).unwrap();
        std::fs::write(old.join("tools").join("model.bin"), b"m").unwrap();
        std::fs::create_dir_all(old.join("EBWebView")).unwrap();
        std::fs::write(old.join("EBWebView").join("old-cache"), b"c").unwrap();
        std::fs::create_dir_all(new.join("EBWebView")).unwrap();
        assert_eq!(move_dir(&old, &new), Move::Moved);
        assert!(!old.exists());
        assert_eq!(std::fs::read(new.join("tools").join("model.bin")).unwrap(), b"m");
        assert!(!new.join("EBWebView").join("old-cache").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn folders_present_on_both_sides_are_merged_inside_too() {
        let d = scratch("deep");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir_all(old.join("captures")).unwrap();
        std::fs::create_dir_all(new.join("captures")).unwrap();
        std::fs::write(old.join("captures").join("a.png"), b"a").unwrap();
        std::fs::write(new.join("captures").join("b.png"), b"b").unwrap();
        assert_eq!(move_dir(&old, &new), Move::Moved);
        assert!(new.join("captures").join("a.png").exists());
        assert!(new.join("captures").join("b.png").exists());
        assert!(!old.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_path_whose_file_stayed_behind_keeps_pointing_at_it() {
        let d = scratch("stayed");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("left.png"), b"x").unwrap();
        std::fs::write(new.join("moved.png"), b"y").unwrap();
        let m = vec![(old.clone(), new.clone())];
        let left = old.join("left.png").to_string_lossy().to_string();
        let moved = old.join("moved.png").to_string_lossy().to_string();
        assert_eq!(rebase_existing(&left, &m), None);
        assert_eq!(rebase_existing(&moved, &m), Some(new.join("moved.png").to_string_lossy().to_string()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_data_folder_in_use_is_the_one_holding_the_settings_and_history() {
        let d = scratch("data");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(new.join("logs")).unwrap();
        std::fs::write(old.join("captiontool.db"), b"db").unwrap();
        assert_eq!(pick_data(&old, &new), old);
        std::fs::write(new.join("settings.json"), b"{}").unwrap();
        assert_eq!(pick_data(&old, &new), new);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_link_is_left_alone_and_does_not_count_as_pending() {
        let d = scratch("file");
        std::fs::write(d.join("old"), b"not a folder").unwrap();
        assert!(matches!(move_dir(&d.join("old"), &d.join("new")), Move::Skipped(_)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn backups_go_once_they_are_old_enough() {
        let d = scratch("prune");
        std::fs::write(d.join("settings.json.before-rename"), b"{}").unwrap();
        std::fs::write(d.join("captiontool.db.before-rename"), b"db").unwrap();
        std::fs::write(d.join("captiontool.db.before-rename.tmp"), b"half").unwrap();
        prune_backups(&d, std::time::Duration::from_secs(3600));
        assert!(d.join("settings.json.before-rename").exists());
        assert!(!d.join("captiontool.db.before-rename.tmp").exists());
        prune_backups(&d, std::time::Duration::ZERO);
        assert!(!d.join("settings.json.before-rename").exists());
        assert!(!d.join("captiontool.db.before-rename").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_folder_in_use_stays_where_it_is() {
        let d = scratch("busy");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        // An open file inside a folder blocks renaming it on Windows.
        let f = std::fs::File::create(old.join("open.db")).unwrap();
        let r = move_dir(&old, &new);
        if cfg!(windows) {
            assert!(matches!(r, Move::Kept(_)), "{r:?}");
            assert!(old.join("open.db").exists());
            assert!(!new.exists());
        }
        drop(f);
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn moves() -> Vec<(PathBuf, PathBuf)> {
        vec![
            (PathBuf::from(r"C:\Users\u\AppData\Roaming\com.captiontool.app"), PathBuf::from(r"C:\Users\u\AppData\Roaming\com.lightsper.app")),
            (PathBuf::from(r"C:\Users\u\Pictures\CaptionTool"), PathBuf::from(r"C:\Users\u\Pictures\Lightsper")),
        ]
    }

    #[test]
    fn stored_paths_follow_their_folder_and_nothing_else_changes() {
        let m = moves();
        assert_eq!(
            rebase(r"C:\Users\u\AppData\Roaming\com.captiontool.app\captures\a.png", &m).as_deref(),
            Some(r"C:\Users\u\AppData\Roaming\com.lightsper.app\captures\a.png")
        );
        assert_eq!(rebase(r"C:\Users\u\Pictures\CaptionTool", &m).as_deref(), Some(r"C:\Users\u\Pictures\Lightsper"));
        // Windows paths ignore case.
        assert_eq!(rebase(r"c:\users\u\pictures\captiontool\b.png", &m).as_deref(), Some(r"C:\Users\u\Pictures\Lightsper\b.png"));
        // A sibling folder that only starts with the same letters is not inside.
        assert_eq!(rebase(r"C:\Users\u\Pictures\CaptionTool Old\c.png", &m), None);
        assert_eq!(rebase(r"D:\Mis cosas\foto.png", &m), None);
        assert_eq!(rebase("hola", &m), None);
    }

    #[test]
    fn settings_paths_are_rewritten_wherever_they_are() {
        let mut v = serde_json::json!({
            "capture": { "lastSaveDir": r"C:\Users\u\Pictures\CaptionTool\Recortes", "selectionColor": "#ffffff" },
            "appearance": { "customBackground": r"D:\fondos\a.jpg" },
            "list": [r"C:\Users\u\Pictures\CaptionTool\x.png", 3]
        });
        assert_eq!(rebase_json(&mut v, &moves()), 2);
        assert_eq!(v["capture"]["lastSaveDir"], r"C:\Users\u\Pictures\Lightsper\Recortes");
        assert_eq!(v["capture"]["selectionColor"], "#ffffff");
        assert_eq!(v["appearance"]["customBackground"], r"D:\fondos\a.jpg");
        assert_eq!(v["list"][0], r"C:\Users\u\Pictures\Lightsper\x.png");
    }

    #[test]
    fn stored_paths_are_backed_up_then_rewritten() {
        let d = scratch("stored");
        let (old, new) = (d.join("Pictures").join("CaptionTool"), d.join("Pictures").join("Lightsper"));
        std::fs::create_dir_all(&new).unwrap();
        let moves = moved_pairs(&[(old.clone(), new.clone())]);
        assert_eq!(moves.len(), 1);
        let shot = old.join("a.png").to_string_lossy().to_string();
        let settings = serde_json::json!({ "capture": { "lastSaveDir": old.to_string_lossy() } }).to_string();
        std::fs::write(d.join("settings.json"), &settings).unwrap();
        {
            let c = rusqlite::Connection::open(d.join("captiontool.db")).unwrap();
            c.execute_batch("CREATE TABLE media_history (id TEXT PRIMARY KEY, path TEXT NOT NULL, thumb TEXT);").unwrap();
            c.execute("INSERT INTO media_history VALUES ('m', ?1, NULL)", [&shot]).unwrap();
        }
        assert_eq!(rewrite_stored(&d, &moves).unwrap(), 2);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("settings.json")).unwrap()).unwrap();
        assert_eq!(v["capture"]["lastSaveDir"], new.to_string_lossy().as_ref());
        assert_eq!(std::fs::read_to_string(d.join("settings.json.before-rename")).unwrap(), settings);
        let c = rusqlite::Connection::open(d.join("captiontool.db")).unwrap();
        let p: String = c.query_row("SELECT path FROM media_history", [], |r| r.get(0)).unwrap();
        assert_eq!(p, new.join("a.png").to_string_lossy());
        let b = rusqlite::Connection::open(d.join("captiontool.db.before-rename")).unwrap();
        let p: String = b.query_row("SELECT path FROM media_history", [], |r| r.get(0)).unwrap();
        assert_eq!(p, shot);
        drop((c, b));
        // A folder whose new name does not exist yet is not rewritten.
        assert!(moved_pairs(&[(d.join("x"), d.join("y"))]).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn database_rows_point_at_the_moved_files() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE media_history (id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, thumb TEXT);
             CREATE TABLE clipboard_items (id TEXT PRIMARY KEY, paths TEXT NOT NULL DEFAULT '[]', thumb TEXT);
             CREATE TABLE dictation_sessions (id TEXT PRIMARY KEY, path TEXT);",
        )
        .unwrap();
        let old = r"C:\Users\u\AppData\Roaming\com.captiontool.app";
        c.execute("INSERT INTO media_history VALUES ('m1', ?1, ?2)", [format!(r"{old}\captures\a.png"), format!(r"{old}\thumbs\a.jpg")]).unwrap();
        c.execute("INSERT INTO media_history VALUES ('m2', 'D:\\otro\\b.mp4', NULL)", []).unwrap();
        let paths = serde_json::to_string(&[format!(r"{old}\clipboard\c.png"), r"D:\doc.txt".to_string()]).unwrap();
        c.execute("INSERT INTO clipboard_items VALUES ('c1', ?1, NULL)", [paths]).unwrap();
        c.execute("INSERT INTO dictation_sessions VALUES ('s1', NULL)", []).unwrap();
        // clipboard_shelf is missing in this database: skipped, not an error.
        assert_eq!(rewrite_db(&mut c, &moves()).unwrap(), 3);

        let new = r"C:\Users\u\AppData\Roaming\com.lightsper.app";
        let (p, t): (String, String) = c.query_row("SELECT path, thumb FROM media_history WHERE id='m1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((p.as_str(), t.as_str()), (&*format!(r"{new}\captures\a.png"), &*format!(r"{new}\thumbs\a.jpg")));
        let other: String = c.query_row("SELECT path FROM media_history WHERE id='m2'", [], |r| r.get(0)).unwrap();
        assert_eq!(other, r"D:\otro\b.mp4");
        let list: String = c.query_row("SELECT paths FROM clipboard_items", [], |r| r.get(0)).unwrap();
        let list: Vec<String> = serde_json::from_str(&list).unwrap();
        assert_eq!(list, vec![format!(r"{new}\clipboard\c.png"), r"D:\doc.txt".to_string()]);
        // Running it again changes nothing.
        assert_eq!(rewrite_db(&mut c, &moves()).unwrap(), 0);
    }
}
