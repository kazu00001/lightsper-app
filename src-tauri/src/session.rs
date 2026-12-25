//! Unexpected-exit notice. A marker file says "a session is open": written at
//! startup, removed on every clean exit. Finding it at the next start means the
//! last run ended without passing through the exit path (crash, kill, power
//! loss), and we tell the user once.

use std::path::{Path, PathBuf};
use tauri::AppHandle;

const MARKER: &str = "session.open";
const NOTICE: &str = "Lightsper se cerró de forma inesperada la última vez. Si vuelve a pasar, en Diagnóstico podés copiar la información para soporte.";

fn marker_path(dir: &Path) -> PathBuf {
    dir.join(MARKER)
}

/// Open a session in `dir`. Returns true when the previous one never closed
/// (its marker was still there). Always leaves a fresh marker behind.
fn begin(dir: &Path) -> bool {
    let marker = marker_path(dir);
    let unexpected = marker.exists();
    if let Err(e) = std::fs::write(&marker, std::process::id().to_string()) {
        log::warn!("session marker: {e}");
    }
    unexpected
}

/// Close the session: remove the marker. Safe to call more than once.
fn end(dir: &Path) {
    let _ = std::fs::remove_file(marker_path(dir));
}

/// Startup, after the toast system exists: notice a previous unexpected exit
/// (once) and open this session.
pub fn start(app: &AppHandle) {
    if begin(&crate::paths::data_dir(app)) {
        log::warn!("session: the previous run did not exit cleanly");
        crate::toast::show(app, NOTICE, crate::toast::Kind::Info);
    }
}

/// Every clean exit path (quit, restart, update, logoff) ends here.
pub fn clean_exit(app: &AppHandle) {
    end(&crate::paths::data_dir(app));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lightsper-session-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Three lines of the toast hold about 135 characters (toast.css).
    #[test]
    fn the_crash_notice_fits_the_toast() {
        assert!(NOTICE.chars().count() <= 135, "{}", NOTICE.chars().count());
    }

    #[test]
    fn first_ever_start_does_not_notify_and_opens_the_session() {
        let d = scratch("first");
        assert!(!begin(&d));
        assert!(marker_path(&d).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_leftover_marker_notifies_once() {
        let d = scratch("crash");
        begin(&d); // run 1 starts and never closes
        assert!(begin(&d), "run 2 sees the unexpected exit");
        // run 2 also dies; the notice is per unexpected exit, so run 3 sees it again
        assert!(begin(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_clean_exit_leaves_no_notice_for_the_next_start() {
        let d = scratch("clean");
        begin(&d);
        end(&d);
        assert!(!marker_path(&d).exists());
        assert!(!begin(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn notice_is_shown_once_then_a_clean_run_is_quiet() {
        let d = scratch("once");
        begin(&d); // crashed run
        assert!(begin(&d)); // next start notices
        end(&d); // that run exits cleanly
        assert!(!begin(&d)); // and the one after is quiet
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ending_twice_or_without_a_session_is_harmless() {
        let d = scratch("twice");
        end(&d);
        begin(&d);
        end(&d);
        end(&d);
        assert!(!begin(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
