//! Session event log: in-memory ring (shown in Diagnóstico) + daily file.

use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::VecDeque;
use std::io::Write;

const CAPACITY: usize = 3000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub ts: i64,
    pub level: String,
    pub target: String,
    pub message: String,
}

struct Logger {
    ring: Mutex<VecDeque<LogLine>>,
    file: Mutex<Option<std::fs::File>>,
}

static LOGGER: OnceCell<Logger> = OnceCell::new();

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // Our crate at debug, dependencies at warn.
        if m.target().starts_with("captiontool") {
            m.level() <= log::Level::Debug
        } else {
            m.level() <= log::Level::Warn
        }
    }

    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = LogLine {
            ts: chrono::Utc::now().timestamp_millis(),
            level: r.level().to_string().to_lowercase(),
            target: r.target().to_string(),
            message: r.args().to_string(),
        };
        let text = format!(
            "{} {:5} {} {}\n",
            chrono::Local::now().format("%H:%M:%S%.3f"),
            r.level(),
            r.target(),
            line.message
        );
        #[cfg(debug_assertions)]
        eprint!("{text}");
        if let Some(f) = self.file.lock().as_mut() {
            let _ = f.write_all(text.as_bytes());
        }
        let mut ring = self.ring.lock();
        if ring.len() >= CAPACITY {
            ring.pop_front();
        }
        ring.push_back(line);
    }

    fn flush(&self) {
        if let Some(f) = self.file.lock().as_mut() {
            let _ = f.flush();
        }
    }
}

/// Install the logger. Later calls are ignored.
pub fn install() {
    let logger = LOGGER.get_or_init(|| Logger { ring: Mutex::new(VecDeque::new()), file: Mutex::new(None) });
    if log::set_logger(logger).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
}

/// Start writing to `logs/YYYY-MM-DD.log`; prunes logs older than 7 days.
pub fn attach_file(dir: &std::path::Path) {
    let name = format!("{}.log", chrono::Local::now().format("%Y-%m-%d"));
    if let Ok(entries) = std::fs::read_dir(dir) {
        let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 86400);
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).map(|t| t < cutoff).unwrap_or(false);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if let (Some(l), Ok(f)) = (
        LOGGER.get(),
        std::fs::OpenOptions::new().create(true).append(true).open(dir.join(name)),
    ) {
        *l.file.lock() = Some(f);
    }
}

pub fn lines() -> Vec<LogLine> {
    LOGGER.get().map(|l| l.ring.lock().iter().cloned().collect()).unwrap_or_default()
}
