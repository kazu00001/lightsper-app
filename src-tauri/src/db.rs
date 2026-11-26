//! Single SQLite database (WAL) shared by every module. Each module owns its
//! own tables and creates them in its `init` with `CREATE TABLE IF NOT EXISTS`.

use parking_lot::{Mutex, MutexGuard};
use rusqlite::Connection;
use tauri::{AppHandle, Manager};

pub struct Db(Mutex<Connection>);

pub fn init(app: &AppHandle) -> anyhow::Result<()> {
    let path = crate::paths::db_file(app);
    let conn = Connection::open(&path)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA busy_timeout=3000;",
    )?;
    app.manage(Db(Mutex::new(conn)));
    Ok(())
}

/// Lock the connection. Keep the guard short-lived (never across an await).
pub fn conn(app: &AppHandle) -> MutexGuard<'_, Connection> {
    app.state::<Db>().inner().0.lock()
}

/// Milliseconds since the Unix epoch — the timestamp unit used in every table.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
