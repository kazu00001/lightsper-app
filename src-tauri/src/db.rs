//! Single SQLite database (WAL) shared by every module. Each module owns its
//! own tables and creates them in its `init` with `CREATE TABLE IF NOT EXISTS`.

use parking_lot::{Mutex, MutexGuard};
use once_cell::sync::Lazy;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

pub struct Db(Mutex<Connection>);

/// How the connection was obtained at startup.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// The file opened and passed `quick_check` (possibly freshly created).
    Normal,
    /// The old file was corrupt: moved aside, a new empty database created.
    Recovered(PathBuf),
    /// Nothing on disk could be used: history lives in memory for this session.
    InMemory,
}

// busy_timeout goes first: switching to WAL needs a lock, and a file briefly
// held by an antivirus or sync client must be waited for, not given up on.
const PRAGMAS: &str = "PRAGMA busy_timeout=3000;
         PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;";

/// True when this session is NOT using the user's real database (it was
/// recovered empty or lives in memory). Anything that deletes files because
/// "no row points to them" must not run then.
static DEGRADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_degraded() -> bool {
    DEGRADED.load(std::sync::atomic::Ordering::SeqCst)
}

fn is_corruption(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseCorrupt) | Some(rusqlite::ErrorCode::NotADatabase)
    )
}

/// Open `path` and verify it. `Err(true)` means the file is corrupt (safe to
/// move aside); `Err(false)` means a transient/environmental failure (locked,
/// disk full, no permission) where the file must be left alone.
fn open_checked(path: &Path) -> Result<Connection, bool> {
    let conn = Connection::open(path).map_err(|e| {
        log::error!("database: open failed: {e}");
        is_corruption(&e)
    })?;
    conn.execute_batch(PRAGMAS).map_err(|e| {
        log::error!("database: setup failed: {e}");
        is_corruption(&e)
    })?;
    match conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)) {
        Ok(r) if r == "ok" => Ok(conn),
        Ok(r) => {
            log::error!("database: quick_check reported: {r}");
            Err(true)
        }
        Err(e) => {
            log::error!("database: quick_check failed: {e}");
            Err(is_corruption(&e))
        }
    }
}

/// `<file>.corrupt-<stamp>` next to `path`; `suffix` is "", "-wal" or "-shm".
pub(crate) fn corrupt_name(path: &Path, stamp: &str, suffix: &str) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".corrupt-{stamp}{suffix}"));
    path.with_file_name(name)
}

/// Rename the database and its WAL/SHM sidecars aside. Never deletes.
fn move_aside(path: &Path, stamp: &str) -> std::io::Result<PathBuf> {
    let target = corrupt_name(path, stamp, "");
    std::fs::rename(path, &target)?;
    for suffix in ["-wal", "-shm"] {
        let mut side = path.as_os_str().to_os_string();
        side.push(suffix);
        let side = PathBuf::from(side);
        if side.exists() {
            if let Err(e) = std::fs::rename(&side, corrupt_name(path, stamp, suffix)) {
                log::warn!("database: could not move {side:?} aside: {e}");
            }
        }
    }
    Ok(target)
}

fn in_memory() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory sqlite");
    let _ = conn.execute_batch("PRAGMA foreign_keys=ON;");
    conn
}

/// Open the database at `path`, recovering from corruption. Always returns a
/// usable connection.
pub(crate) fn open_recovering(path: &Path, stamp: &str) -> (Connection, Opened) {
    match open_checked(path) {
        Ok(c) => return (c, Opened::Normal),
        Err(false) => {
            // Transient failure: one retry, never touch the file.
            std::thread::sleep(std::time::Duration::from_millis(300));
            return match open_checked(path) {
                Ok(c) => (c, Opened::Normal),
                Err(_) => (in_memory(), Opened::InMemory),
            };
        }
        Err(true) => {}
    }
    match move_aside(path, stamp) {
        Ok(aside) => {
            log::error!("database: corrupt file moved to {aside:?}; creating a new one");
            match open_checked(path) {
                Ok(c) => (c, Opened::Recovered(aside)),
                Err(_) => (in_memory(), Opened::InMemory),
            }
        }
        Err(e) => {
            log::error!("database: could not move the corrupt file aside: {e}");
            (in_memory(), Opened::InMemory)
        }
    }
}

/// Opens (or recovers) the database and registers it. Always registers a `Db`,
/// so `conn` never has nothing to lock.
pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    let path = crate::paths::db_file(app);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let (conn, opened) = open_recovering(&path, &stamp);
    app.manage(Db(Mutex::new(conn)));
    DEGRADED.store(opened != Opened::Normal, std::sync::atomic::Ordering::SeqCst);
    let msg = match opened {
        Opened::Normal => return Ok(()),
        Opened::Recovered(_) => {
            "La base de datos estaba dañada: la guardamos aparte y empezamos una nueva. Tu historial anterior no se ve."
        }
        Opened::InMemory => "No pudimos abrir la base de datos. El historial no se va a guardar en esta sesión.",
    };
    let app = app.clone();
    // The toast window is built after setup returns: wait for it.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        crate::toast::show(&app, msg, crate::toast::Kind::Error);
    });
    Ok(())
}

static FALLBACK: Lazy<Mutex<Connection>> = Lazy::new(|| Mutex::new(in_memory()));

/// Lock the connection. Keep the guard short-lived (never across an await).
/// Never panics: without a registered `Db` it hands out a private in-memory one.
pub fn conn(app: &AppHandle) -> MutexGuard<'_, Connection> {
    match app.try_state::<Db>() {
        Some(db) => db.inner().0.lock(),
        None => FALLBACK.lock(),
    }
}

/// Milliseconds since the Unix epoch — the timestamp unit used in every table.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_briefly_locked_database_is_still_opened() {
        let d = scratch("locked");
        let p = d.join("captiontool.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE t(x);").unwrap();
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let p2 = p.clone();
        let holder = std::thread::spawn(move || {
            let c = Connection::open(&p2).unwrap();
            c.execute_batch("BEGIN EXCLUSIVE; INSERT INTO t VALUES(1);").unwrap();
            tx.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1200));
            c.execute_batch("COMMIT").unwrap();
        });
        rx.recv().unwrap();
        let (_c, opened) = open_recovering(&p, "T9");
        holder.join().unwrap();
        assert_eq!(opened, Opened::Normal);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lightsper-dbtest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn corrupt_file_is_moved_aside_and_recreated() {
        let d = scratch("garbage");
        let p = d.join("captiontool.db");
        std::fs::write(&p, vec![0x41u8; 4096]).unwrap();
        let (conn, opened) = open_recovering(&p, "T1");
        let aside = d.join("captiontool.db.corrupt-T1");
        assert_eq!(opened, Opened::Recovered(aside.clone()));
        assert!(aside.exists(), "original bytes are kept");
        assert_eq!(std::fs::read(&aside).unwrap(), vec![0x41u8; 4096]);
        conn.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (1);").unwrap();
        drop(conn);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn move_aside_takes_the_wal_and_shm_along() {
        let d = scratch("sidecars");
        let p = d.join("captiontool.db");
        for (f, b) in [("captiontool.db", "a"), ("captiontool.db-wal", "b"), ("captiontool.db-shm", "c")] {
            std::fs::write(d.join(f), b).unwrap();
        }
        move_aside(&p, "T4").unwrap();
        assert!(!p.exists());
        assert_eq!(std::fs::read(d.join("captiontool.db.corrupt-T4-wal")).unwrap(), b"b");
        assert_eq!(std::fs::read(d.join("captiontool.db.corrupt-T4-shm")).unwrap(), b"c");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn valid_database_is_left_untouched() {
        let d = scratch("valid");
        let p = d.join("captiontool.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch("CREATE TABLE t(x); INSERT INTO t VALUES (7);").unwrap();
        }
        let (conn, opened) = open_recovering(&p, "T2");
        assert_eq!(opened, Opened::Normal);
        let v: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 7);
        assert!(!d.join("captiontool.db.corrupt-T2").exists());
        drop(conn);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unopenable_path_falls_back_to_memory_without_moving_anything() {
        let d = scratch("unopenable");
        // A directory where the file should be: SQLite cannot open it.
        let p = d.join("captiontool.db");
        std::fs::create_dir_all(&p).unwrap();
        let (conn, opened) = open_recovering(&p, "T3");
        assert_eq!(opened, Opened::InMemory);
        assert!(p.is_dir(), "nothing was renamed");
        conn.execute_batch("CREATE TABLE t(x)").unwrap();
        drop(conn);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn corrupt_name_keeps_the_file_name() {
        let p = Path::new("a/b/captiontool.db");
        assert_eq!(corrupt_name(p, "S", "-shm"), Path::new("a/b/captiontool.db.corrupt-S-shm"));
    }
}
