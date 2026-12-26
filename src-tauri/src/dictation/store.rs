//! Persistence: transcript history, audio sessions (pending audio for
//! retry), dictionary rules. Tables are prefixed `dictation_`.
//! Sessions (audio) are deleted automatically after 48 h; transcripts too,
//! unless "Guardar transcripciones" keeps them longer (S6).

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::AppHandle;

use super::dict::DictRule;
use crate::db;
use crate::error::AppResult;

pub const RETENTION_MS: i64 = 48 * 3600 * 1000;

/// How long transcripts stay for the `transcriptRetention` setting, in ms
/// (`None`: until the user deletes them). Audio always goes after
/// `RETENTION_MS`.
pub fn transcript_ttl_ms(retention: &str) -> Option<i64> {
    const DAY: i64 = 24 * 3600 * 1000;
    match retention {
        "7d" => Some(7 * DAY),
        "30d" => Some(30 * DAY),
        "never" => None,
        _ => Some(RETENTION_MS),
    }
}

pub fn create_tables(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS dictation_history (
            id TEXT PRIMARY KEY,
            text TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            engine TEXT NOT NULL DEFAULT '',
            session_id TEXT
         );
         CREATE INDEX IF NOT EXISTS dictation_history_created ON dictation_history(created_at DESC);
         CREATE TABLE IF NOT EXISTS dictation_sessions (
            id TEXT PRIMARY KEY,
            path TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL,
            error TEXT
         );
         CREATE TABLE IF NOT EXISTS dictation_dict (
            id TEXT PRIMARY KEY,
            from_text TEXT NOT NULL,
            to_text TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL
         );",
    )?;
    // Added in 0.6.8: the name of a transcribed file, kept so "Transcribir
    // un archivo" can list the last ones. Older rows keep it empty.
    add_column_once(c, "dictation_history", "source_name", "TEXT")?;
    super::learn::create_table(c)
}

/// Add a nullable column unless the table already has it. Existing rows are
/// untouched, so an older history opens unchanged.
fn add_column_once(c: &Connection, table: &str, column: &str, kind: &str) -> rusqlite::Result<()> {
    let has = c
        .prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"))?
        .exists([column])?;
    if !has {
        c.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
    }
    Ok(())
}

// --------------------------------------------------------------- pure ----

/// Ids whose `created_at` is at least `ttl` old.
pub fn expired(rows: &[(String, i64)], now: i64, ttl: i64) -> Vec<String> {
    rows.iter().filter(|(_, t)| now - *t >= ttl).map(|(id, _)| id.clone()).collect()
}

/// LIKE pattern for a user query (escapes `%`, `_` and `\`).
pub fn like_pattern(q: &str) -> String {
    let mut s = String::from("%");
    for ch in q.trim().chars() {
        if matches!(ch, '%' | '_' | '\\') {
            s.push('\\');
        }
        s.push(ch);
    }
    s.push('%');
    s
}

// ------------------------------------------------------------ history ----

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptItem {
    pub id: String,
    pub text: String,
    pub created_at: i64,
    pub duration_ms: i64,
    pub engine: String,
    pub session_id: Option<String>,
    /// The file's name, for a transcribed audio or video file.
    pub source_name: Option<String>,
}

const ITEM_COLUMNS: &str = "id, text, created_at, duration_ms, engine, session_id, source_name";

fn item(r: &rusqlite::Row) -> rusqlite::Result<TranscriptItem> {
    Ok(TranscriptItem {
        id: r.get(0)?,
        text: r.get(1)?,
        created_at: r.get(2)?,
        duration_ms: r.get(3)?,
        engine: r.get(4)?,
        session_id: r.get(5)?,
        source_name: r.get(6)?,
    })
}

pub fn history_add(c: &Connection, id: &str, text: &str, duration_ms: i64, engine: &str, session_id: Option<&str>) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO dictation_history (id, text, created_at, duration_ms, engine, session_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, text, db::now_ms(), duration_ms, engine, session_id],
    )?;
    Ok(())
}

/// A transcribed file: its text, how long it plays and its name.
pub fn history_add_file(c: &Connection, id: &str, text: &str, duration_ms: i64, engine: &str, name: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO dictation_history (id, text, created_at, duration_ms, engine, source_name) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, text, db::now_ms(), duration_ms, engine, name],
    )?;
    Ok(())
}

/// The last transcribed files still in the history, newest first.
pub fn recent_files(c: &Connection, limit: i64) -> rusqlite::Result<Vec<TranscriptItem>> {
    let mut st = c.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM dictation_history WHERE source_name IS NOT NULL ORDER BY created_at DESC LIMIT ?1"
    ))?;
    let items = st.query_map([limit.clamp(1, 50)], item)?.collect();
    items
}

/// A page of the history, newest first, and how many transcripts there are in
/// all (with `query`, how many hold it).
pub fn history_list(c: &Connection, query: &str, offset: i64, limit: i64) -> rusqlite::Result<(Vec<TranscriptItem>, i64)> {
    let (offset, limit) = (offset.max(0), limit.clamp(1, 500));
    let needle = crate::media_history::search_form(query);
    if !needle.is_empty() {
        return history_search(c, &needle, offset, limit);
    }
    let total: i64 = c.query_row("SELECT COUNT(*) FROM dictation_history", [], |r| r.get(0))?;
    let mut st = c.prepare(&format!("SELECT {ITEM_COLUMNS} FROM dictation_history ORDER BY created_at DESC LIMIT ?1 OFFSET ?2"))?;
    let items = st.query_map(params![limit, offset], item)?.collect::<Result<Vec<_>, _>>()?;
    Ok((items, total))
}

/// The match is done here, not with LIKE: SQLite ignores case only for ASCII
/// and never accents ("reunion" must find "Reunión").
fn history_search(c: &Connection, needle: &str, offset: i64, limit: i64) -> rusqlite::Result<(Vec<TranscriptItem>, i64)> {
    let mut st = c.prepare(&format!("SELECT {ITEM_COLUMNS} FROM dictation_history ORDER BY created_at DESC"))?;
    let mut rows = st.query([])?;
    let (mut items, mut total) = (Vec::new(), 0i64);
    while let Some(r) = rows.next()? {
        let found = r.get_ref(1)?.as_str().is_ok_and(|t| crate::media_history::search_form(t).contains(needle));
        if !found {
            continue;
        }
        if total >= offset && (items.len() as i64) < limit {
            items.push(item(r)?);
        }
        total += 1;
    }
    Ok((items, total))
}

/// Save an edited transcript. Words fixed in it are counted, so the same fix
/// made twice is offered as a dictionary rule (see `learn`).
pub fn history_update(c: &Connection, id: &str, text: &str) -> rusqlite::Result<bool> {
    let before: Option<String> = c
        .query_row("SELECT text FROM dictation_history WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    let changed = c.execute("UPDATE dictation_history SET text = ?2 WHERE id = ?1", params![id, text])? > 0;
    if let (true, Some(before)) = (changed, before) {
        let swaps = super::learn::word_swaps(&before, text);
        if let Err(e) = super::learn::record(c, &swaps, db::now_ms()) {
            log::warn!("dictionary learning: {e}");
        }
    }
    Ok(changed)
}

pub fn history_delete(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM dictation_history WHERE id = ?1", [id])? > 0)
}

pub fn history_last(c: &Connection) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT text FROM dictation_history ORDER BY created_at DESC LIMIT 1", [], |r| r.get(0))
        .optional()
}

// ----------------------------------------------------------- sessions ----

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAudio {
    pub session_id: String,
    pub path: String,
    pub created_at: i64,
    pub duration_ms: i64,
    pub error: Option<String>,
}

/// status: "pending" (being transcribed), "error", "saved" (kept without
/// transcribing), "done".
pub fn session_upsert(c: &Connection, id: &str, path: &Path, duration_ms: i64, status: &str, error: Option<&str>) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO dictation_sessions (id, path, created_at, duration_ms, status, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET status = excluded.status, error = excluded.error, duration_ms = excluded.duration_ms",
        params![id, path.to_string_lossy(), db::now_ms(), duration_ms, status, error],
    )?;
    Ok(())
}

pub fn session_set_status(c: &Connection, id: &str, status: &str, error: Option<&str>) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE dictation_sessions SET status = ?2, error = ?3 WHERE id = ?1",
        params![id, status, error],
    )?;
    Ok(())
}

pub fn session_get(c: &Connection, id: &str) -> rusqlite::Result<Option<(PathBuf, i64)>> {
    c.query_row("SELECT path, duration_ms FROM dictation_sessions WHERE id = ?1", [id], |r| {
        Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?))
    })
    .optional()
}

pub fn pending_list(c: &Connection) -> rusqlite::Result<Vec<PendingAudio>> {
    let mut st = c.prepare(
        "SELECT id, path, created_at, duration_ms, error FROM dictation_sessions
         WHERE status IN ('error', 'saved', 'pending') ORDER BY created_at DESC",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok(PendingAudio {
                session_id: r.get(0)?,
                path: r.get(1)?,
                created_at: r.get(2)?,
                duration_ms: r.get(3)?,
                error: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().filter(|p| Path::new(&p.path).exists()).collect())
}

pub fn session_delete(c: &Connection, id: &str) -> rusqlite::Result<Option<PathBuf>> {
    let p = session_get(c, id)?.map(|(p, _)| p);
    c.execute("DELETE FROM dictation_sessions WHERE id = ?1", [id])?;
    Ok(p)
}

/// Sessions left "pending" by a crash are retryable errors.
pub fn mark_interrupted(c: &Connection) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE dictation_sessions SET status = 'error', error = 'Se interrumpió la transcripción.' WHERE status = 'pending'",
        [],
    )?;
    Ok(())
}

/// Recordings that were still being written when the app died: keep the audio
/// that reached the disk as a retryable error (rows without audio go away).
pub fn recover_recordings(c: &Connection) -> rusqlite::Result<usize> {
    let rows: Vec<(String, String)> = c
        .prepare("SELECT id, path FROM dictation_sessions WHERE status = 'recording'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut recovered = 0;
    for (id, path) in &rows {
        let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let ms = super::dsp::wav_duration_ms(len);
        if ms <= 0 {
            c.execute("DELETE FROM dictation_sessions WHERE id = ?1", [id])?;
        } else {
            c.execute(
                "UPDATE dictation_sessions SET status = 'error', error = 'Se interrumpió la grabación. Recuperamos el audio.', duration_ms = ?2 WHERE id = ?1",
                params![id, ms],
            )?;
            recovered += 1;
        }
    }
    Ok(recovered)
}

// ---------------------------------------------------------- dictionary ----

pub fn dict_list(c: &Connection, query: &str) -> rusqlite::Result<Vec<DictRule>> {
    let pat = like_pattern(query);
    let mut st = c.prepare(
        "SELECT id, from_text, to_text, enabled FROM dictation_dict
         WHERE from_text LIKE ?1 ESCAPE '\\' OR to_text LIKE ?1 ESCAPE '\\' ORDER BY created_at DESC",
    )?;
    let rows = st
        .query_map([pat], |r| {
            Ok(DictRule {
                id: r.get(0)?,
                from: r.get(1)?,
                to: r.get(2)?,
                enabled: r.get::<_, i64>(3)? != 0,
            })
        })?
        .collect();
    rows
}

pub fn dict_add(c: &Connection, from: &str, to: &str) -> rusqlite::Result<DictRule> {
    let rule = DictRule {
        id: uuid::Uuid::new_v4().to_string(),
        from: from.trim().to_string(),
        to: to.trim().to_string(),
        enabled: true,
    };
    c.execute(
        "INSERT INTO dictation_dict (id, from_text, to_text, enabled, created_at) VALUES (?1, ?2, ?3, 1, ?4)",
        params![rule.id, rule.from, rule.to, db::now_ms()],
    )?;
    Ok(rule)
}

pub fn dict_update(c: &Connection, r: &DictRule) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "UPDATE dictation_dict SET from_text = ?2, to_text = ?3, enabled = ?4 WHERE id = ?1",
        params![r.id, r.from.trim(), r.to.trim(), r.enabled as i64],
    )? > 0)
}

pub fn dict_delete(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM dictation_dict WHERE id = ?1", [id])? > 0)
}

// ------------------------------------------------------------ cleanup ----

/// Delete sessions and their audio files older than 48 h, and transcripts
/// older than the "Guardar transcripciones" setting (48 h by default).
pub fn cleanup(app: &AppHandle) -> AppResult<usize> {
    let now = db::now_ms();
    let ttl = transcript_ttl_ms(&crate::settings::get(app).transcription.transcript_retention);
    let (files, removed) = cleanup_rows(&db::conn(app), now, ttl)?;
    for f in &files {
        let _ = std::fs::remove_file(f);
    }
    // Orphan audio files (crash between write and insert).
    let dir = crate::paths::sessions_dir(app);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map(|age| age.as_millis() as i64 >= RETENTION_MS)
                .unwrap_or(false);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(files.len() + removed)
}

/// The database part of `cleanup`: expired sessions (their audio paths are
/// returned for deletion) and transcripts older than `transcript_ttl`.
fn cleanup_rows(c: &Connection, now: i64, transcript_ttl: Option<i64>) -> rusqlite::Result<(Vec<PathBuf>, usize)> {
    let rows: Vec<(String, i64)> = c
        .prepare("SELECT id, created_at FROM dictation_sessions")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut files = Vec::new();
    for id in expired(&rows, now, RETENTION_MS) {
        if let Some(p) = session_delete(c, &id)? {
            files.push(p);
        }
    }
    let removed = match transcript_ttl {
        Some(ttl) => c.execute("DELETE FROM dictation_history WHERE created_at <= ?1", [now - ttl])?,
        None => 0,
    };
    Ok((files, removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        create_tables(&c).unwrap();
        c
    }

    #[test]
    fn fixing_the_same_words_in_two_transcripts_suggests_a_rule() {
        let c = mem();
        history_add(&c, "a", "probé light super hoy", 0, "local", None).unwrap();
        history_add(&c, "b", "light super anda bien", 0, "local", None).unwrap();
        history_update(&c, "a", "probé Lightsper hoy").unwrap();
        assert!(super::super::learn::suggestions(&c).unwrap().is_empty());
        history_update(&c, "b", "Lightsper anda bien").unwrap();
        let got = super::super::learn::suggestions(&c).unwrap();
        assert_eq!((got[0].from.as_str(), got[0].to.as_str()), ("light super", "Lightsper"));
    }

    #[test]
    fn an_older_history_gains_the_file_name_and_keeps_every_transcript() {
        let c = Connection::open_in_memory().unwrap();
        // The table as 0.6.7 and earlier created it.
        c.execute_batch(
            "CREATE TABLE dictation_history (id TEXT PRIMARY KEY, text TEXT NOT NULL, created_at INTEGER NOT NULL,
             duration_ms INTEGER NOT NULL DEFAULT 0, engine TEXT NOT NULL DEFAULT '', session_id TEXT);
             INSERT INTO dictation_history (id, text, created_at, duration_ms, engine) VALUES ('old', 'hola', 5, 1200, 'groq');",
        )
        .unwrap();
        create_tables(&c).unwrap();
        create_tables(&c).unwrap(); // every start runs it again
        let (items, total) = history_list(&c, "", 0, 10).unwrap();
        assert_eq!(total, 1);
        assert_eq!((items[0].id.as_str(), items[0].text.as_str(), items[0].duration_ms), ("old", "hola", 1200));
        assert_eq!(items[0].source_name, None);
        assert!(recent_files(&c, 6).unwrap().is_empty());
    }

    #[test]
    fn recent_files_are_the_file_transcriptions_newest_first() {
        let c = mem();
        history_add(&c, "dictado", "un dictado", 900, "groq", None).unwrap();
        history_add_file(&c, "f1", "primera", 61_000, "groq", "entrevista.m4a").unwrap();
        history_add_file(&c, "f2", "segunda", 125_000, "local", "nota de voz.mp3").unwrap();
        c.execute("UPDATE dictation_history SET created_at = 1 WHERE id = 'f1'", []).unwrap();
        let got = recent_files(&c, 6).unwrap();
        let rows: Vec<_> = got.iter().map(|i| (i.id.as_str(), i.source_name.as_deref(), i.duration_ms)).collect();
        assert_eq!(rows, [("f2", Some("nota de voz.mp3"), 125_000), ("f1", Some("entrevista.m4a"), 61_000)]);
        assert_eq!(recent_files(&c, 1).unwrap().len(), 1);
        let (all, _) = history_list(&c, "", 0, 10).unwrap();
        assert_eq!(all.iter().find(|i| i.id == "f1").unwrap().source_name.as_deref(), Some("entrevista.m4a"));
    }

    const H: i64 = 3600 * 1000;

    fn transcript_at(c: &Connection, id: &str, created_at: i64) {
        c.execute(
            "INSERT INTO dictation_history (id, text, created_at) VALUES (?1, 'texto', ?2)",
            params![id, created_at],
        )
        .unwrap();
    }

    fn audio_at(c: &Connection, id: &str, created_at: i64) {
        c.execute(
            "INSERT INTO dictation_sessions (id, path, created_at, status) VALUES (?1, ?2, ?3, 'done')",
            params![id, format!("{id}.wav"), created_at],
        )
        .unwrap();
    }

    fn ids(c: &Connection, table: &str) -> Vec<String> {
        c.prepare(&format!("SELECT id FROM {table} ORDER BY id"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// Transcripts 1 h, 47 h, 3 days, 10 days and 40 days old; audio 1 h and 49 h old.
    fn aged(now: i64) -> Connection {
        let c = mem();
        for (id, age) in [("a_1h", H), ("b_47h", 47 * H), ("c_3d", 72 * H), ("d_10d", 240 * H), ("e_40d", 960 * H)] {
            transcript_at(&c, id, now - age);
        }
        audio_at(&c, "new", now - H);
        audio_at(&c, "old", now - 49 * H);
        c
    }

    #[test]
    fn transcripts_still_go_after_48_hours_by_default() {
        assert_eq!(transcript_ttl_ms("48h"), Some(RETENTION_MS));
        let now = 1000 * H;
        let c = aged(now);
        transcript_at(&c, "edge", now - RETENTION_MS);
        let (files, removed) = cleanup_rows(&c, now, transcript_ttl_ms("48h")).unwrap();
        assert_eq!(ids(&c, "dictation_history"), ["a_1h", "b_47h"]);
        assert_eq!(removed, 4);
        assert_eq!(files, vec![PathBuf::from("old.wav")]);
        assert_eq!(ids(&c, "dictation_sessions"), ["new"]);
    }

    #[test]
    fn transcripts_follow_the_retention_but_audio_still_goes_after_48_hours() {
        let now = 1000 * H;
        let c = aged(now);
        let (files, removed) = cleanup_rows(&c, now, transcript_ttl_ms("7d")).unwrap();
        assert_eq!(ids(&c, "dictation_history"), ["a_1h", "b_47h", "c_3d"]);
        assert_eq!(removed, 2);
        assert_eq!(files, vec![PathBuf::from("old.wav")]);
        assert_eq!(ids(&c, "dictation_sessions"), ["new"]);

        let c = aged(now);
        cleanup_rows(&c, now, transcript_ttl_ms("30d")).unwrap();
        assert_eq!(ids(&c, "dictation_history"), ["a_1h", "b_47h", "c_3d", "d_10d"]);
    }

    #[test]
    fn transcripts_kept_forever_with_never() {
        let now = 1000 * H;
        let c = aged(now);
        let (files, removed) = cleanup_rows(&c, now, transcript_ttl_ms("never")).unwrap();
        assert_eq!(removed, 0);
        assert_eq!(ids(&c, "dictation_history").len(), 5);
        assert_eq!(files, vec![PathBuf::from("old.wav")]);
    }

    #[test]
    fn expired_selects_at_or_past_ttl() {
        let rows = vec![("old".to_string(), 0), ("edge".to_string(), 100), ("new".to_string(), 101)];
        assert_eq!(expired(&rows, 200, 100), vec!["old".to_string(), "edge".to_string()]);
        assert!(expired(&rows, 50, 100).is_empty());
    }

    #[test]
    fn like_pattern_escapes_wildcards() {
        assert_eq!(like_pattern(" 50%_x\\ "), "%50\\%\\_x\\\\%");
        assert_eq!(like_pattern(""), "%%");
    }

    #[test]
    fn history_search_paginates_and_counts() {
        let c = mem();
        for i in 0..5 {
            history_add(&c, &format!("h{i}"), &format!("texto {i} 100%"), 1000, "groq", None).unwrap();
        }
        history_add(&c, "z", "otra cosa", 0, "local", Some("s1")).unwrap();
        let (items, total) = history_list(&c, "100%", 0, 2).unwrap();
        assert_eq!(total, 5);
        assert_eq!(items.len(), 2);
        let (_, all) = history_list(&c, "", 0, 50).unwrap();
        assert_eq!(all, 6);
        assert!(history_update(&c, "z", "editado").unwrap());
        assert_eq!(history_list(&c, "editado", 0, 10).unwrap().1, 1);
        assert!(history_delete(&c, "z").unwrap());
        assert!(!history_delete(&c, "z").unwrap());
    }

    #[test]
    fn a_history_search_ignores_case_accents_and_line_breaks() {
        let c = mem();
        history_add(&c, "a", "Mañana hay REUNIÓN\nde equipo", 0, "groq", None).unwrap();
        history_add(&c, "b", "nada que ver", 0, "groq", None).unwrap();
        for query in ["reunion", "Reunión de", " manana "] {
            let (items, total) = history_list(&c, query, 0, 10).unwrap();
            assert_eq!((items.len(), total), (1, 1), "{query}");
            assert_eq!(items[0].text, "Mañana hay REUNIÓN\nde equipo");
        }
        // The second page of a search keeps the whole count.
        history_add(&c, "d", "otra reunión", 0, "groq", None).unwrap();
        let (items, total) = history_list(&c, "reunion", 1, 10).unwrap();
        assert_eq!((items.len(), total), (1, 2));
    }

    #[test]
    fn dictionary_crud() {
        let c = mem();
        let r = dict_add(&c, " guisper ", "Whisper").unwrap();
        assert_eq!(r.from, "guisper");
        let mut r2 = r.clone();
        r2.enabled = false;
        assert!(dict_update(&c, &r2).unwrap());
        let list = dict_list(&c, "whis").unwrap();
        assert_eq!(list, vec![r2.clone()]);
        assert!(dict_delete(&c, &r.id).unwrap());
        assert!(dict_list(&c, "").unwrap().is_empty());
    }

    #[test]
    fn pending_lists_only_failed_or_saved_with_existing_files() {
        let c = mem();
        let dir = std::env::temp_dir().join(format!("ct-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.wav");
        std::fs::write(&f, b"x").unwrap();
        session_upsert(&c, "a", &f, 1000, "error", Some("sin red")).unwrap();
        session_upsert(&c, "b", &dir.join("missing.wav"), 1000, "saved", None).unwrap();
        session_upsert(&c, "c", &f, 1000, "done", None).unwrap();
        let p = pending_list(&c).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].session_id, "a");
        assert_eq!(p[0].error.as_deref(), Some("sin red"));
        session_upsert(&c, "d", &f, 1000, "pending", None).unwrap();
        mark_interrupted(&c).unwrap();
        assert_eq!(pending_list(&c).unwrap().len(), 2);
        assert_eq!(session_delete(&c, "a").unwrap(), Some(f.clone()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_cut_short_by_a_crash_becomes_a_retryable_error() {
        let c = mem();
        let dir = std::env::temp_dir().join(format!("ct-store-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("r.wav");
        let mut sink = super::super::dsp::WavSink::create(&f).unwrap();
        sink.append(&vec![0.1; 16_000 * 3]).unwrap();
        sink.sync_header().unwrap();
        session_upsert(&c, "r", &f, 0, "recording", None).unwrap();
        // A row whose file never got any audio is just dropped.
        let empty = dir.join("e.wav");
        super::super::dsp::WavSink::create(&empty).unwrap();
        session_upsert(&c, "e", &empty, 0, "recording", None).unwrap();
        // The user is told about the ones that can be brought back.
        assert_eq!(recover_recordings(&c).unwrap(), 1);
        let p = pending_list(&c).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].session_id, "r");
        assert_eq!(p[0].duration_ms, 3000);
        assert!(p[0].error.as_deref().unwrap().contains("interrumpió"));
        assert_eq!(recover_recordings(&c).unwrap(), 0);
        drop(sink);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
