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

/// Size at which a day's log continues in a new part file.
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

/// The open daily log file and what is needed to roll it over.
struct FileState {
    file: std::fs::File,
    dir: std::path::PathBuf,
    day: String,
    part: u32,
    size: u64,
}

struct Logger {
    ring: Mutex<VecDeque<LogLine>>,
    file: Mutex<Option<FileState>>,
}

/// `YYYY-MM-DD.log`, or `YYYY-MM-DD.<part>.log` once a day outgrows one file.
fn file_name(day: &str, part: u32) -> String {
    if part == 0 {
        format!("{day}.log")
    } else {
        format!("{day}.{part}.log")
    }
}

/// What a write should do first: keep the file, start a new day, or a new part.
#[derive(Debug, PartialEq, Eq)]
enum Roll {
    Keep,
    NewDay,
    NewPart,
}

fn roll_decision(current_day: &str, today: &str, size: u64, incoming: u64) -> Roll {
    if current_day != today {
        Roll::NewDay
    } else if size + incoming > MAX_FILE_BYTES {
        Roll::NewPart
    } else {
        Roll::Keep
    }
}

fn open_log(dir: &std::path::Path, day: &str, part: u32) -> Option<(std::fs::File, u64)> {
    let f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(file_name(day, part))).ok()?;
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    Some((f, size))
}

/// Delete logs not modified in the last 7 days.
fn prune(dir: &std::path::Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 86400);
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).map(|t| t < cutoff).unwrap_or(false);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

static LOGGER: OnceCell<Logger> = OnceCell::new();

/// The module a line comes from, as people see it: our own crate is named
/// after the app ("captiontool" is only its internal build name).
fn shown_target(target: &str) -> String {
    for internal in ["captiontool_lib", "captiontool"] {
        if let Some(rest) = target.strip_prefix(internal) {
            if rest.is_empty() || rest.starts_with("::") {
                return format!("lightsper{rest}");
            }
        }
    }
    target.to_string()
}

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
            target: shown_target(r.target()),
            message: r.args().to_string(),
        };
        let text = format!(
            "{} {:5} {} {}\n",
            chrono::Local::now().format("%H:%M:%S%.3f"),
            r.level(),
            line.target,
            line.message
        );
        #[cfg(debug_assertions)]
        eprint!("{text}");
        if let Some(st) = self.file.lock().as_mut() {
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            match roll_decision(&st.day, &today, st.size, text.len() as u64) {
                Roll::Keep => {}
                Roll::NewDay => {
                    if let Some((f, size)) = open_log(&st.dir, &today, 0) {
                        st.file = f;
                        st.size = size;
                        st.day = today;
                        st.part = 0;
                        prune(&st.dir);
                    }
                }
                Roll::NewPart => {
                    if let Some((f, size)) = open_log(&st.dir, &st.day, st.part + 1) {
                        st.file = f;
                        st.size = size;
                        st.part += 1;
                    }
                }
            }
            if st.file.write_all(text.as_bytes()).is_ok() {
                st.size += text.len() as u64;
            }
        }
        let mut ring = self.ring.lock();
        if ring.len() >= CAPACITY {
            ring.pop_front();
        }
        ring.push_back(line);
    }

    fn flush(&self) {
        if let Some(st) = self.file.lock().as_mut() {
            let _ = st.file.flush();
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

/// Start writing to `logs/YYYY-MM-DD.log`; prunes logs older than 7 days. The
/// file rolls over at midnight (and prunes again) and at ~5 MB.
pub fn attach_file(dir: &std::path::Path) {
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    prune(dir);
    if let (Some(l), Some((file, size))) = (LOGGER.get(), open_log(dir, &day, 0)) {
        *l.file.lock() = Some(FileState { file, dir: dir.to_path_buf(), day, part: 0, size });
    }
}

pub fn lines() -> Vec<LogLine> {
    LOGGER.get().map(|l| l.ring.lock().iter().cloned().collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_lines_say_lightsper_not_the_internal_crate_name() {
        assert_eq!(shown_target("captiontool_lib::capture"), "lightsper::capture");
        assert_eq!(shown_target("captiontool_lib::capture::output"), "lightsper::capture::output");
        assert_eq!(shown_target("captiontool_lib"), "lightsper");
        assert_eq!(shown_target("captiontool"), "lightsper");
        assert_eq!(shown_target("captiontool::main"), "lightsper::main");
        // Other crates keep their own names.
        assert_eq!(shown_target("wry::webview"), "wry::webview");
        assert_eq!(shown_target("captiontoolbox"), "captiontoolbox");
    }

    #[test]
    fn rolls_over_when_the_date_changes() {
        assert_eq!(roll_decision("2026-12-08", "2026-12-09", 10, 50), Roll::NewDay);
        assert_eq!(roll_decision("2026-12-09", "2026-12-09", 10, 50), Roll::Keep);
    }

    #[test]
    fn starts_a_new_part_past_the_cap() {
        assert_eq!(roll_decision("d", "d", MAX_FILE_BYTES - 10, 10), Roll::Keep);
        assert_eq!(roll_decision("d", "d", MAX_FILE_BYTES - 10, 11), Roll::NewPart);
        assert_eq!(file_name("2026-12-09", 0), "2026-12-09.log");
        assert_eq!(file_name("2026-12-09", 2), "2026-12-09.2.log");
    }
}
