//! SQLite storage for the clipboard history and the shelf (tables prefixed
//! `clipboard_`). Every function takes a `&Connection` so it can be tested
//! against an in-memory database.

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use super::classify::fold;

/// Characters of text sent to the panel per item (full text stays in the DB).
pub const PREVIEW_CHARS: i64 = 600;
/// Characters of text kept in the folded search column.
const SEARCH_CHARS: usize = 20_000;

pub fn create_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS clipboard_items (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            text_kind TEXT,
            text TEXT,
            paths TEXT NOT NULL DEFAULT '[]',
            hash TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            last_used_at INTEGER NOT NULL,
            pinned INTEGER NOT NULL DEFAULT 0,
            source_app TEXT,
            source_title TEXT,
            size_bytes INTEGER NOT NULL DEFAULT 0,
            width INTEGER,
            height INTEGER,
            transcript TEXT,
            thumb TEXT,
            search TEXT NOT NULL DEFAULT ''
         );
         CREATE INDEX IF NOT EXISTS clipboard_items_hash ON clipboard_items(hash);
         CREATE INDEX IF NOT EXISTS clipboard_items_order ON clipboard_items(pinned DESC, last_used_at DESC);
         -- Covers PRUNE_SQL and STATS_SQL, so neither reads a row's text.
         CREATE INDEX IF NOT EXISTS clipboard_items_prune ON clipboard_items(pinned, last_used_at, id, kind, size_bytes);
         CREATE TABLE IF NOT EXISTS clipboard_shelf (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            text TEXT,
            path TEXT,
            name TEXT NOT NULL,
            added_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS clipboard_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
         );",
    )?;
    migrate(conn)
}

const IMAGE_SEARCH_MIGRATION: &str = "image_search_without_paths";

/// One-time fixes of stored rows. Each step is idempotent and recorded in
/// `clipboard_meta`, so it runs once per database.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let done: Option<String> = conn
        .query_row(
            "SELECT value FROM clipboard_meta WHERE key = ?1",
            [IMAGE_SEARCH_MIGRATION],
            |r| r.get(0),
        )
        .optional()?;
    if done.is_none() {
        rebuild_image_search(conn)?;
        conn.execute(
            "INSERT OR REPLACE INTO clipboard_meta (key, value) VALUES (?1, '1')",
            [IMAGE_SEARCH_MIGRATION],
        )?;
    }
    Ok(())
}

/// Image rows used to index their saved file path, so searching "users" or
/// "png" matched every image. Rewrites only the `search` column of image
/// rows, from the same fields `upsert` uses. Returns the rows it changed.
pub fn rebuild_image_search(conn: &Connection) -> rusqlite::Result<usize> {
    let rows: Vec<(String, Option<String>, Option<String>, Option<String>, String)> = {
        let mut st = conn.prepare(
            "SELECT id, text, source_app, transcript, search FROM clipboard_items WHERE kind = 'image'",
        )?;
        let v = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    let tx = conn.unchecked_transaction()?;
    let mut changed = 0;
    for (id, text, app, transcript, old) in rows {
        let search = search_key("image", text.as_deref(), &[], app.as_deref(), transcript.as_deref());
        if search != old {
            tx.execute(
                "UPDATE clipboard_items SET search = ?2 WHERE id = ?1",
                params![id, search],
            )?;
            changed += 1;
        }
    }
    tx.commit()?;
    Ok(changed)
}

/// A new capture, ready to store.
#[derive(Debug, Clone, Default)]
pub struct NewItem {
    pub kind: String,
    pub text_kind: Option<String>,
    pub text: Option<String>,
    pub paths: Vec<String>,
    pub hash: String,
    pub source_app: Option<String>,
    pub source_title: Option<String>,
    pub size_bytes: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub transcript: Option<String>,
    pub thumb: Option<String>,
}

/// One history row as the panel sees it (`ClipItem` + module extras).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipRow {
    pub id: String,
    pub kind: String,
    pub text_kind: Option<String>,
    pub text: Option<String>,
    /// The text was cut to `PREVIEW_CHARS` for the list.
    pub truncated: bool,
    pub paths: Vec<String>,
    pub thumb_url: Option<String>,
    pub created_at: i64,
    pub last_used_at: i64,
    pub pinned: bool,
    pub source_app: Option<String>,
    pub source_title: Option<String>,
    pub size_bytes: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub transcript: Option<String>,
    /// Absolute thumbnail path (server side only).
    #[serde(skip)]
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Upsert {
    Inserted(String),
    /// Same content was already there: it moved to the top.
    Moved(String),
}

impl Upsert {
    pub fn id(&self) -> &str {
        match self {
            Upsert::Inserted(id) | Upsert::Moved(id) => id,
        }
    }
}

/// Folded text a row is searched by. Image paths are not indexed: they are
/// the app's own saved files, so every image would match "users" or "png".
pub fn search_key(
    kind: &str,
    text: Option<&str>,
    paths: &[String],
    source_app: Option<&str>,
    transcript: Option<&str>,
) -> String {
    let mut s = String::new();
    if let Some(t) = text {
        s.extend(t.chars().take(SEARCH_CHARS));
        s.push('\n');
    }
    for p in paths.iter().filter(|_| kind != "image") {
        s.push_str(p);
        s.push('\n');
    }
    if let Some(a) = source_app {
        s.push_str(a);
        s.push('\n');
    }
    if let Some(t) = transcript {
        s.extend(t.chars().take(SEARCH_CHARS));
    }
    fold(&s)
}

/// Insert, or move the existing item with the same content to the top.
pub fn upsert(conn: &Connection, item: &NewItem, now: i64) -> rusqlite::Result<Upsert> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM clipboard_items WHERE hash = ?1 ORDER BY last_used_at DESC LIMIT 1",
            [&item.hash],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        conn.execute(
            "UPDATE clipboard_items SET last_used_at = ?2,
                source_app = COALESCE(?3, source_app), source_title = COALESCE(?4, source_title),
                transcript = COALESCE(transcript, ?5)
             WHERE id = ?1",
            params![id, now, item.source_app, item.source_title, item.transcript],
        )?;
        return Ok(Upsert::Moved(id));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let paths = serde_json::to_string(&item.paths).unwrap_or_else(|_| "[]".into());
    let search = search_key(
        &item.kind,
        item.text.as_deref(),
        &item.paths,
        item.source_app.as_deref(),
        item.transcript.as_deref(),
    );
    conn.execute(
        "INSERT INTO clipboard_items (id, kind, text_kind, text, paths, hash, created_at, last_used_at, pinned,
            source_app, source_title, size_bytes, width, height, transcript, thumb, search)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 0, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id,
            item.kind,
            item.text_kind,
            item.text,
            paths,
            item.hash,
            now,
            item.source_app,
            item.source_title,
            item.size_bytes,
            item.width,
            item.height,
            item.transcript,
            item.thumb,
            search
        ],
    )?;
    Ok(Upsert::Inserted(id))
}

fn preview_cols() -> String {
    let p = PREVIEW_CHARS;
    format!(
        "id, kind, text_kind, substr(text, 1, {p}), length(text) > {p}, paths, created_at, last_used_at, pinned,
         source_app, source_title, size_bytes, width, height, substr(transcript, 1, {p}), thumb"
    )
}
const FULL_COLS: &str = "id, kind, text_kind, text, 0, paths, created_at, last_used_at, pinned,
    source_app, source_title, size_bytes, width, height, transcript, thumb";

fn row(r: &Row) -> rusqlite::Result<ClipRow> {
    let paths: String = r.get(5)?;
    Ok(ClipRow {
        id: r.get(0)?,
        kind: r.get(1)?,
        text_kind: r.get(2)?,
        text: r.get(3)?,
        truncated: r.get::<_, Option<bool>>(4)?.unwrap_or(false),
        paths: serde_json::from_str(&paths).unwrap_or_default(),
        thumb_url: None,
        created_at: r.get(6)?,
        last_used_at: r.get(7)?,
        pinned: r.get::<_, i64>(8)? != 0,
        source_app: r.get(9)?,
        source_title: r.get(10)?,
        size_bytes: r.get(11)?,
        width: r.get(12)?,
        height: r.get(13)?,
        transcript: r.get(14)?,
        thumb: r.get(15)?,
    })
}

fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('%');
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// Filtered, searched page. Pinned first, then most recently used.
/// Every word of `query` must appear (accent- and case-insensitive).
pub fn list(
    conn: &Connection,
    filter: &str,
    query: &str,
    offset: u32,
    limit: u32,
) -> rusqlite::Result<(Vec<ClipRow>, u32)> {
    let mut wh = Vec::<String>::new();
    let mut args = Vec::<String>::new();
    if filter != "all" {
        args.push(filter.to_string());
        wh.push(format!("kind = ?{}", args.len()));
    }
    for word in fold(query).split_whitespace().take(8) {
        args.push(like_escape(word));
        wh.push(format!("search LIKE ?{} ESCAPE '\\'", args.len()));
    }
    let where_sql = if wh.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", wh.join(" AND "))
    };
    let limit = limit.clamp(1, 500);
    let count = || -> rusqlite::Result<u32> {
        conn.query_row(
            &format!("SELECT COUNT(*) FROM clipboard_items {where_sql}"),
            rusqlite::params_from_iter(args.iter()),
            |r| r.get(0),
        )
    };
    // The page walks the order index and stops at LIMIT: a window total
    // would build every matching row, text included. A page that is not full
    // already gives the total; only a full page, or one past the end, needs
    // the count.
    let sql = format!(
        "SELECT {} FROM clipboard_items {where_sql} ORDER BY pinned DESC, last_used_at DESC LIMIT {limit} OFFSET {offset}",
        preview_cols(),
    );
    let rows = conn
        .prepare(&sql)?
        .query_map(rusqlite::params_from_iter(args.iter()), row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let n = rows.len() as u32;
    let total = if n < limit && (n > 0 || offset == 0) {
        offset.saturating_add(n)
    } else {
        count()?
    };
    Ok((rows, total))
}

/// Full item (untruncated text and transcript).
pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<ClipRow>> {
    conn.query_row(
        &format!("SELECT {FULL_COLS} FROM clipboard_items WHERE id = ?1"),
        [id],
        row,
    )
    .optional()
}

/// Used again (copied/pasted from the panel): move to the top.
pub fn touch(conn: &Connection, id: &str, now: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "UPDATE clipboard_items SET last_used_at = ?2 WHERE id = ?1",
        params![id, now],
    )? > 0)
}

pub fn set_pinned(conn: &Connection, id: &str, pinned: bool) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "UPDATE clipboard_items SET pinned = ?2 WHERE id = ?1",
        params![id, pinned as i64],
    )? > 0)
}

pub fn set_transcript(conn: &Connection, id: &str, transcript: &str) -> rusqlite::Result<()> {
    let row = get(conn, id)?;
    if let Some(r) = row {
        let search = search_key(
            &r.kind,
            r.text.as_deref(),
            &r.paths,
            r.source_app.as_deref(),
            Some(transcript),
        );
        conn.execute(
            "UPDATE clipboard_items SET transcript = ?2, search = ?3 WHERE id = ?1",
            params![id, transcript, search],
        )?;
    }
    Ok(())
}

/// Recent videos without a transcript yet: `(id, first path)`.
pub fn videos_missing_transcript(
    conn: &Connection,
    limit: u32,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st = conn.prepare(
        "SELECT id, paths FROM clipboard_items WHERE kind = 'video' AND transcript IS NULL ORDER BY last_used_at DESC LIMIT ?1",
    )?;
    let rows = st
        .query_map([limit], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .filter_map(|r| r.ok())
        .filter_map(|(id, paths)| {
            let v: Vec<String> = serde_json::from_str(&paths).ok()?;
            v.into_iter().next().map(|p| (id, p))
        })
        .collect();
    Ok(rows)
}

/// Delete one item; returns it so the caller can remove owned files.
pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<Option<ClipRow>> {
    let r = get(conn, id)?;
    if r.is_some() {
        conn.execute("DELETE FROM clipboard_items WHERE id = ?1", [id])?;
    }
    Ok(r)
}

/// What the history needs to know about a deleted row to remove the files
/// it owns: no text, no transcript.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedFiles {
    pub kind: String,
    pub paths: Vec<String>,
    pub thumb: Option<String>,
}

impl From<&ClipRow> for OwnedFiles {
    fn from(r: &ClipRow) -> Self {
        Self {
            kind: r.kind.clone(),
            paths: r.paths.clone(),
            thumb: r.thumb.clone(),
        }
    }
}

/// Ids per `DELETE ... WHERE id IN (...)` (SQLite caps bound variables).
const DELETE_BATCH: usize = 400;

/// Delete rows by id in batches: reads only the columns the file cleanup
/// needs (never the text) and issues one DELETE per batch.
fn delete_ids(conn: &Connection, ids: &[String]) -> rusqlite::Result<Vec<OwnedFiles>> {
    let mut out = Vec::new();
    for chunk in ids.chunks(DELETE_BATCH) {
        let marks = vec!["?"; chunk.len()].join(",");
        {
            let mut st = conn.prepare(&format!(
                "SELECT kind, paths, thumb FROM clipboard_items WHERE id IN ({marks})"
            ))?;
            let rows = st.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
                let paths: String = r.get(1)?;
                Ok(OwnedFiles {
                    kind: r.get(0)?,
                    paths: serde_json::from_str(&paths).unwrap_or_default(),
                    thumb: r.get(2)?,
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        }
        conn.execute(
            &format!("DELETE FROM clipboard_items WHERE id IN ({marks})"),
            rusqlite::params_from_iter(chunk.iter()),
        )?;
    }
    Ok(out)
}

/// Remove everything except pinned items.
pub fn clear_unpinned(conn: &Connection) -> rusqlite::Result<Vec<OwnedFiles>> {
    let ids: Vec<String> = {
        let mut st = conn.prepare("SELECT id FROM clipboard_items WHERE pinned = 0")?;
        let v = st
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        v
    };
    let tx = conn.unchecked_transaction()?;
    let out = delete_ids(&tx, &ids)?;
    tx.commit()?;
    Ok(out)
}

/// `retention` setting → max age in ms (`None` = keep forever).
pub fn retention_ms(retention: &str) -> Option<i64> {
    const H: i64 = 3_600_000;
    match retention {
        "24h" => Some(24 * H),
        "48h" => Some(48 * H),
        "7d" => Some(7 * 24 * H),
        "30d" => Some(30 * 24 * H),
        _ => None,
    }
}

/// Which items to delete: unpinned items older than `max_age` (by last use),
/// and unpinned items beyond the newest `max_items`. Pinned items never go
/// and do not count toward the cap. Input: `(id, pinned, last_used_at)`.
pub fn select_prunable(
    items: &[(String, bool, i64)],
    now: i64,
    max_age: Option<i64>,
    max_items: usize,
) -> Vec<String> {
    let mut unpinned: Vec<&(String, bool, i64)> = items.iter().filter(|i| !i.1).collect();
    unpinned.sort_by(|a, b| b.2.cmp(&a.2));
    let mut out = Vec::new();
    for (idx, (id, _, used)) in unpinned.into_iter().enumerate() {
        let too_old = max_age.map(|age| now - *used > age).unwrap_or(false);
        if too_old || idx >= max_items {
            out.push(id.clone());
        }
    }
    out
}

const PRUNE_SQL: &str = "SELECT id, pinned, last_used_at FROM clipboard_items";
const STATS_SQL: &str = "SELECT COUNT(*), COALESCE(SUM(pinned), 0), COALESCE(SUM(size_bytes), 0) FROM clipboard_items";

/// (id, pinned, last_used_at) for every item: the input of select_prunable.
fn prune_items(conn: &Connection) -> rusqlite::Result<Vec<(String, bool, i64)>> {
    let mut st = conn.prepare(PRUNE_SQL)?;
    let v = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, i64>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

/// How many items prune would delete with these limits; deletes nothing.
pub fn count_prunable(conn: &Connection, now: i64, max_age: Option<i64>, max_items: usize) -> rusqlite::Result<usize> {
    Ok(select_prunable(&prune_items(conn)?, now, max_age, max_items).len())
}

/// Apply retention and capacity. Returns the deleted rows.
pub fn prune(
    conn: &Connection,
    now: i64,
    max_age: Option<i64>,
    max_items: usize,
) -> rusqlite::Result<Vec<OwnedFiles>> {
    let ids = select_prunable(&prune_items(conn)?, now, max_age, max_items);
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let tx = conn.unchecked_transaction()?;
    let out = delete_ids(&tx, &ids)?;
    tx.commit()?;
    Ok(out)
}

pub fn stats(conn: &Connection) -> rusqlite::Result<(u32, u32, i64)> {
    conn.query_row(
        STATS_SQL,
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
}

/// Every thumbnail/image path the history still references (orphan cleanup).
pub fn referenced_files(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut out = Vec::new();
    let mut st = conn.prepare("SELECT kind, paths, thumb FROM clipboard_items")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    for r in rows.flatten() {
        if r.0 == "image" {
            out.extend(serde_json::from_str::<Vec<String>>(&r.1).unwrap_or_default());
        }
        if let Some(t) = r.2 {
            out.push(t);
        }
    }
    let mut st = conn.prepare("SELECT path FROM clipboard_shelf WHERE path IS NOT NULL")?;
    out.extend(st.query_map([], |r| r.get::<_, String>(0))?.flatten());
    Ok(out)
}

// ----------------------------------------------------------------- shelf ----

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShelfRow {
    pub id: String,
    pub kind: String,
    pub text: Option<String>,
    pub path: Option<String>,
    pub name: String,
    pub added_at: i64,
}

pub fn shelf_list(conn: &Connection) -> rusqlite::Result<Vec<ShelfRow>> {
    let mut st = conn.prepare(
        "SELECT id, kind, text, path, name, added_at FROM clipboard_shelf ORDER BY added_at DESC",
    )?;
    let v = st
        .query_map([], |r| {
            Ok(ShelfRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                text: r.get(2)?,
                path: r.get(3)?,
                name: r.get(4)?,
                added_at: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(v)
}

pub fn shelf_get(conn: &Connection, id: &str) -> rusqlite::Result<Option<ShelfRow>> {
    conn.query_row(
        "SELECT id, kind, text, path, name, added_at FROM clipboard_shelf WHERE id = ?1",
        [id],
        |r| {
            Ok(ShelfRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                text: r.get(2)?,
                path: r.get(3)?,
                name: r.get(4)?,
                added_at: r.get(5)?,
            })
        },
    )
    .optional()
}

/// Add a shelf item; the same path or text moves to the top instead of duplicating.
pub fn shelf_add(
    conn: &Connection,
    kind: &str,
    text: Option<&str>,
    path: Option<&str>,
    name: &str,
    now: i64,
) -> rusqlite::Result<String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM clipboard_shelf WHERE (path IS NOT NULL AND path = ?1) OR (text IS NOT NULL AND text = ?2)",
            params![path, text],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        conn.execute(
            "UPDATE clipboard_shelf SET added_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO clipboard_shelf (id, kind, text, path, name, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, kind, text, path, name, now],
    )?;
    Ok(id)
}

pub fn shelf_remove(conn: &Connection, id: &str) -> rusqlite::Result<Option<ShelfRow>> {
    let r = shelf_get(conn, id)?;
    conn.execute("DELETE FROM clipboard_shelf WHERE id = ?1", [id])?;
    Ok(r)
}

pub fn shelf_clear(conn: &Connection) -> rusqlite::Result<Vec<ShelfRow>> {
    let all = shelf_list(conn)?;
    conn.execute("DELETE FROM clipboard_shelf", [])?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        create_tables(&c).unwrap();
        c
    }

    fn text(t: &str) -> NewItem {
        NewItem {
            kind: "text".into(),
            text_kind: Some("plain".into()),
            text: Some(t.into()),
            hash: format!("h:{t}"),
            ..Default::default()
        }
    }

    #[test]
    fn duplicate_moves_to_top() {
        let c = db();
        let a = upsert(&c, &text("uno"), 100).unwrap();
        let b = upsert(&c, &text("dos"), 200).unwrap();
        assert!(matches!(a, Upsert::Inserted(_)));
        assert!(matches!(b, Upsert::Inserted(_)));
        let again = upsert(&c, &text("uno"), 300).unwrap();
        assert_eq!(again, Upsert::Moved(a.id().to_string()));
        let (rows, total) = list(&c, "all", "", 0, 50).unwrap();
        assert_eq!(total, 2);
        assert_eq!(rows[0].text.as_deref(), Some("uno"));
        assert_eq!(rows[0].last_used_at, 300);
        assert_eq!(rows[0].created_at, 100);
        assert_eq!(rows[1].text.as_deref(), Some("dos"));
    }

    #[test]
    fn pinned_first_then_recent() {
        let c = db();
        let a = upsert(&c, &text("viejo"), 100).unwrap();
        upsert(&c, &text("nuevo"), 200).unwrap();
        set_pinned(&c, a.id(), true).unwrap();
        let (rows, _) = list(&c, "all", "", 0, 50).unwrap();
        assert_eq!(rows[0].text.as_deref(), Some("viejo"));
        assert!(rows[0].pinned);
        touch(&c, rows[1].id.as_str(), 500).unwrap();
        let (rows, _) = list(&c, "all", "", 0, 50).unwrap();
        assert_eq!(rows[0].text.as_deref(), Some("viejo"));
    }

    #[test]
    fn search_and_filter() {
        let c = db();
        upsert(&c, &text("Canción de cuna"), 1).unwrap();
        upsert(&c, &text("100% real_value"), 2).unwrap();
        let mut link = text("https://example.com");
        link.kind = "link".into();
        link.text_kind = None;
        upsert(&c, &link, 3).unwrap();
        let file = NewItem {
            kind: "file".into(),
            paths: vec!["C:\\Docs\\Informe Anual.pdf".into()],
            hash: "f".into(),
            source_app: Some("Explorador".into()),
            ..Default::default()
        };
        upsert(&c, &file, 4).unwrap();

        assert_eq!(list(&c, "all", "cancion", 0, 50).unwrap().1, 1);
        assert_eq!(list(&c, "all", "CUNA canción", 0, 50).unwrap().1, 1);
        assert_eq!(list(&c, "all", "cuna example", 0, 50).unwrap().1, 0);
        assert_eq!(
            list(&c, "all", "%", 0, 50).unwrap().1,
            1,
            "LIKE wildcards are literal"
        );
        assert_eq!(list(&c, "all", "_", 0, 50).unwrap().1, 1);
        assert_eq!(list(&c, "link", "", 0, 50).unwrap().1, 1);
        assert_eq!(list(&c, "text", "", 0, 50).unwrap().1, 2);
        assert_eq!(list(&c, "file", "informe", 0, 50).unwrap().1, 1);
        assert_eq!(
            list(&c, "all", "explorador", 0, 50).unwrap().1,
            1,
            "source app is searchable"
        );
        let (page, total) = list(&c, "all", "", 1, 2).unwrap();
        assert_eq!((page.len(), total), (2, 4));
    }

    #[test]
    fn long_text_is_previewed() {
        let c = db();
        let long = "a".repeat(2000);
        let id = upsert(&c, &text(&long), 1).unwrap();
        let (rows, _) = list(&c, "all", "", 0, 10).unwrap();
        assert_eq!(rows[0].text.as_ref().unwrap().len(), PREVIEW_CHARS as usize);
        assert!(rows[0].truncated);
        let full = get(&c, id.id()).unwrap().unwrap();
        assert_eq!(full.text.unwrap().len(), 2000);
        assert!(!full.truncated);
    }

    #[test]
    fn prune_selection_keeps_pins() {
        let day = 86_400_000;
        let items = vec![
            ("pin-old".to_string(), true, 0),
            ("old".to_string(), false, 0),
            ("a".to_string(), false, 10 * day - 3),
            ("b".to_string(), false, 10 * day - 2),
            ("c".to_string(), false, 10 * day - 1),
        ];
        let now = 10 * day;
        let mut gone = select_prunable(&items, now, Some(7 * day), 1000);
        gone.sort();
        assert_eq!(gone, vec!["old"]);
        let mut gone = select_prunable(&items, now, None, 2);
        gone.sort();
        assert_eq!(gone, vec!["a", "old"]);
        assert!(select_prunable(&items, now, None, 0)
            .iter()
            .all(|id| id != "pin-old"));
        assert_eq!(retention_ms("never"), None);
        assert_eq!(retention_ms("48h"), Some(48 * 3_600_000));
    }

    #[test]
    fn prunable_count_matches_prune_and_deletes_nothing() {
        let c = db();
        let p = upsert(&c, &text("fijado"), 1).unwrap();
        set_pinned(&c, p.id(), true).unwrap();
        for i in 0..5 {
            upsert(&c, &text(&format!("t{i}")), 10 + i).unwrap();
        }
        assert_eq!(count_prunable(&c, 100, None, 3).unwrap(), 2);
        assert_eq!(count_prunable(&c, 100, None, 50).unwrap(), 0);
        assert_eq!(stats(&c).unwrap().0, 6);
        assert_eq!(prune(&c, 100, None, 3).unwrap().len(), 2);
    }

    #[test]
    fn prune_and_clear_in_db() {
        let c = db();
        let p = upsert(&c, &text("fijado"), 1).unwrap();
        set_pinned(&c, p.id(), true).unwrap();
        for i in 0..5 {
            upsert(&c, &text(&format!("t{i}")), 10 + i).unwrap();
        }
        let gone = prune(&c, 100, None, 3).unwrap();
        assert_eq!(gone.len(), 2);
        let (rows, total) = list(&c, "all", "", 0, 50).unwrap();
        assert_eq!(total, 4);
        assert!(rows.iter().any(|r| r.text.as_deref() == Some("fijado")));
        assert!(!rows.iter().any(|r| r.text.as_deref() == Some("t0")));
        let cleared = clear_unpinned(&c).unwrap();
        assert_eq!(cleared.len(), 3);
        let (rows, _) = list(&c, "all", "", 0, 50).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].pinned);
        assert_eq!(stats(&c).unwrap(), (1, 1, 0));
    }

    #[test]
    fn transcripts_attach_and_search() {
        let c = db();
        let v = NewItem {
            kind: "video".into(),
            paths: vec!["C:/v/clip.mp4".into()],
            hash: "v".into(),
            ..Default::default()
        };
        let id = upsert(&c, &v, 1).unwrap();
        assert_eq!(
            videos_missing_transcript(&c, 10).unwrap(),
            vec![(id.id().to_string(), "C:/v/clip.mp4".to_string())]
        );
        set_transcript(&c, id.id(), "hola mundo").unwrap();
        assert!(videos_missing_transcript(&c, 10).unwrap().is_empty());
        assert_eq!(list(&c, "video", "mundo", 0, 10).unwrap().1, 1);
    }

    #[test]
    fn shelf_dedupes() {
        let c = db();
        let a = shelf_add(&c, "file", None, Some("C:/a.txt"), "a.txt", 1).unwrap();
        shelf_add(&c, "text", Some("hola"), None, "hola", 2).unwrap();
        let again = shelf_add(&c, "file", None, Some("C:/a.txt"), "a.txt", 3).unwrap();
        assert_eq!(a, again);
        let all = shelf_list(&c).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, a);
        shelf_remove(&c, &a).unwrap();
        assert_eq!(shelf_list(&c).unwrap().len(), 1);
        assert_eq!(shelf_clear(&c).unwrap().len(), 1);
        assert!(shelf_list(&c).unwrap().is_empty());
    }

    fn image(path: &str, hash: &str) -> NewItem {
        NewItem {
            kind: "image".into(),
            paths: vec![path.into()],
            hash: hash.into(),
            source_app: Some("Chrome".into()),
            thumb: Some(format!("{path}.thumb")),
            ..Default::default()
        }
    }

    #[test]
    fn images_are_not_searched_by_their_file_path() {
        let c = db();
        upsert(&c, &image("C:/Users/bob/AppData/clip/abc.png", "i1"), 1).unwrap();
        upsert(&c, &text("users manual"), 2).unwrap();
        assert_eq!(list(&c, "all", "users", 0, 50).unwrap().1, 1, "only the text matches");
        assert_eq!(list(&c, "all", "png", 0, 50).unwrap().1, 0);
        assert_eq!(list(&c, "image", "chrome", 0, 50).unwrap().1, 1, "source app still matches");
    }

    #[test]
    fn existing_image_rows_are_rebuilt_once_without_touching_the_rest() {
        let c = db();
        let id = upsert(&c, &image("C:/Users/bob/x.png", "i1"), 1).unwrap();
        upsert(&c, &text("hola"), 2).unwrap();
        let file = NewItem {
            kind: "file".into(),
            paths: vec!["C:/Users/bob/informe.pdf".into()],
            hash: "f".into(),
            ..Default::default()
        };
        upsert(&c, &file, 3).unwrap();
        // Legacy state: the path was indexed and the migration never ran.
        c.execute(
            "UPDATE clipboard_items SET search = 'c:/users/bob/x.png'||char(10)||'chrome'||char(10) WHERE id = ?1",
            [id.id()],
        )
        .unwrap();
        c.execute("DELETE FROM clipboard_meta", []).unwrap();
        assert_eq!(list(&c, "all", "users", 0, 50).unwrap().1, 2);

        create_tables(&c).unwrap(); // runs the migration
        assert_eq!(list(&c, "image", "users", 0, 50).unwrap().1, 0);
        assert_eq!(list(&c, "image", "chrome", 0, 50).unwrap().1, 1);
        assert_eq!(list(&c, "file", "users", 0, 50).unwrap().1, 1, "file rows are left alone");
        assert_eq!(list(&c, "text", "hola", 0, 50).unwrap().1, 1);
        // Idempotent: nothing left to change, and it does not run again.
        assert_eq!(rebuild_image_search(&c).unwrap(), 0);
        create_tables(&c).unwrap();
        assert_eq!(list(&c, "image", "users", 0, 50).unwrap().1, 0);
    }

    #[test]
    fn a_search_reports_the_total_of_every_match() {
        let c = db();
        for i in 0..7 {
            upsert(&c, &text(&format!("nota {i}")), i).unwrap();
        }
        upsert(&c, &text("otra cosa"), 100).unwrap();
        let (page, total) = list(&c, "all", "nota", 0, 3).unwrap();
        assert_eq!((page.len(), total), (3, 7));
        let (page, total) = list(&c, "all", "nota", 6, 3).unwrap();
        assert_eq!((page.len(), total), (1, 7));
        let (page, total) = list(&c, "all", "nota", 50, 3).unwrap();
        assert_eq!((page.len(), total), (0, 7), "past the end still reports the total");
        assert_eq!(list(&c, "all", "nada", 0, 3).unwrap(), (vec![], 0));
    }

    #[test]
    fn list_without_search_reports_the_real_total() {
        let c = db();
        assert_eq!(list(&c, "all", "", 0, 3).unwrap(), (vec![], 0), "empty history");
        assert_eq!(list(&c, "all", "", 5, 3).unwrap(), (vec![], 0));
        for i in 0..7 {
            upsert(&c, &text(&format!("nota {i}")), i).unwrap();
        }
        let mut link = text("https://example.com");
        link.kind = "link".into();
        link.text_kind = None;
        upsert(&c, &link, 100).unwrap();

        let page = |f: &str, o: u32, l: u32| {
            let (rows, total) = list(&c, f, "  ", o, l).unwrap();
            (rows.len(), total)
        };
        // Full page: more rows may follow, so the total is counted.
        assert_eq!(page("all", 0, 3), (3, 8));
        assert_eq!(page("all", 5, 3), (3, 8), "a page that ends exactly at the last row");
        assert_eq!(page("text", 0, 3), (3, 7));
        // Partial page: the end was reached.
        assert_eq!(page("all", 6, 3), (2, 8));
        assert_eq!(page("text", 4, 50), (3, 7));
        assert_eq!(page("link", 0, 50), (1, 1));
        assert_eq!(page("image", 0, 50), (0, 0));
        // Past the end: still the real count, never the offset.
        assert_eq!(page("all", 50, 3), (0, 8));
        assert_eq!(page("text", 7, 3), (0, 7));
        assert_eq!(page("image", 4, 3), (0, 0));
        // The limit is clamped before deciding whether the page is full.
        assert_eq!(page("all", 0, 0), (1, 8));
        assert_eq!(page("all", 0, 10_000), (8, 8));
        // Same order as with a search.
        let (rows, _) = list(&c, "all", "", 0, 2).unwrap();
        assert_eq!(rows[0].text.as_deref(), Some("https://example.com"));
        assert_eq!(rows[1].text.as_deref(), Some("nota 6"));
    }

    // `text` sits before `pinned` in the row: reading the table walks every
    // long text just to reach the columns after it.
    #[test]
    fn pruning_and_stats_never_read_the_item_texts() {
        let c = db();
        let plan = |sql: &str| {
            c.query_row(&format!("EXPLAIN QUERY PLAN {sql}"), [], |r| r.get::<_, String>(3)).unwrap()
        };
        let covered = |sql: &str| {
            let p = plan(sql);
            assert!(p.contains("USING COVERING INDEX clipboard_items_prune"), "{sql}: {p}");
        };
        covered(PRUNE_SQL);
        covered(STATS_SQL);
        // A database from before the index gets it, rows untouched.
        upsert(&c, &text("hola"), 1).unwrap();
        c.execute_batch("DROP INDEX clipboard_items_prune").unwrap();
        let before = list(&c, "all", "", 0, 10).unwrap();
        create_tables(&c).unwrap();
        covered(PRUNE_SQL);
        covered(STATS_SQL);
        assert_eq!(list(&c, "all", "", 0, 10).unwrap(), before);
    }

    #[test]
    fn search_pages_keep_pins_first_filters_words_and_totals() {
        let c = db();
        let mut ids = Vec::new();
        for i in 0..6 {
            ids.push(upsert(&c, &text(&format!("alfa nota {i}")), i).unwrap().id().to_string());
        }
        upsert(&c, &text("alfa sola"), 50).unwrap();
        let mut link = text("https://alfa.dev/nota");
        link.kind = "link".into();
        upsert(&c, &link, 60).unwrap();
        set_pinned(&c, &ids[1], true).unwrap();
        let page = |filter: &str, offset: u32, limit: u32| {
            let (rows, total) = list(&c, filter, "NOTA alfa", offset, limit).unwrap();
            (rows.into_iter().map(|r| r.text.unwrap()).collect::<Vec<_>>(), total)
        };
        let (first, total) = page("text", 0, 3);
        assert_eq!((first, total), (vec!["alfa nota 1".into(), "alfa nota 5".into(), "alfa nota 4".into()], 6));
        assert_eq!(page("text", 4, 3), (vec!["alfa nota 2".into(), "alfa nota 0".into()], 6));
        assert_eq!(page("all", 1, 2), (vec!["https://alfa.dev/nota".into(), "alfa nota 5".into()], 7));
        assert_eq!(page("all", 9, 2), (vec![], 7));
    }

    #[test]
    fn prune_deletes_in_batches_and_reports_owned_files() {
        let c = db();
        let keep = upsert(&c, &image("C:/clip/keep.png", "ik"), 100_000).unwrap();
        for i in 0..(DELETE_BATCH * 2 + 50) {
            upsert(&c, &text(&format!("t{i}")), i as i64).unwrap();
        }
        upsert(&c, &image("C:/clip/old.png", "io"), 0).unwrap();
        let gone = prune(&c, 200_000, None, 1).unwrap();
        assert_eq!(gone.len(), DELETE_BATCH * 2 + 51);
        let old = gone.iter().find(|g| g.kind == "image").expect("old image reported");
        assert_eq!(old.paths, vec!["C:/clip/old.png".to_string()]);
        assert_eq!(old.thumb.as_deref(), Some("C:/clip/old.png.thumb"));
        let (rows, total) = list(&c, "all", "", 0, 10).unwrap();
        assert_eq!((rows.len(), total), (1, 1));
        assert_eq!(rows[0].id, keep.id());
    }
}
