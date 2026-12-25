//! Guards for actions that would cut work in progress (quit, restart, update).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tauri::AppHandle;

use crate::error::{AppError, AppResult};

/// What the user is about to do; only used to word the refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Quit,
    Restart,
    Update,
}

impl Action {
    fn verb(self) -> &'static str {
        match self {
            Action::Quit => "salir",
            Action::Restart => "reiniciar",
            Action::Update => "actualizar",
        }
    }
}

/// Video files being written right now (a replay save, a trim, a GIF).
static EXPORTS: AtomicUsize = AtomicUsize::new(0);

/// Counts one export until dropped, on success, error or panic.
#[must_use = "the export is counted only while the guard lives"]
pub struct ExportGuard(&'static AtomicUsize);

impl Drop for ExportGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn claim(count: &'static AtomicUsize) -> ExportGuard {
    count.fetch_add(1, Ordering::SeqCst);
    ExportGuard(count)
}

/// Hold this while writing a video file, so quitting, restarting and updating
/// wait for it.
pub fn export_guard() -> ExportGuard {
    claim(&EXPORTS)
}

/// The refusal message, or `None` when nothing is running.
/// A recording wins over a dictation (it holds more work), and both over an export.
pub fn refusal(action: Action, dictating: bool, recording: bool, exporting: bool) -> Option<String> {
    let what = if recording {
        "la grabación"
    } else if dictating {
        "el dictado"
    } else if exporting {
        "de guardar el video"
    } else {
        return None;
    };
    Some(format!("Terminá {what} antes de {}.", action.verb()))
}

/// Fails with code `busy` while a dictation, a recording or an export is running.
pub fn ensure_idle(app: &AppHandle, action: Action) -> AppResult<()> {
    let exporting = EXPORTS.load(Ordering::SeqCst) > 0;
    match refusal(action, crate::dictation::is_busy(app), crate::recording::is_busy(app), exporting) {
        Some(msg) => Err(AppError::new("busy", msg)),
        None => Ok(()),
    }
}

/// Set while the updater is about to run the installer (which kills the app).
static INSTALLING: AtomicBool = AtomicBool::new(false);

const INSTALLING_MSG: &str = "Se está instalando una actualización. Esperá unos segundos y volvé a intentar.";

fn installing_refusal(installing: bool) -> Option<String> {
    installing.then(|| INSTALLING_MSG.to_string())
}

/// Dictation and recording starts must call this first: fails with code
/// `busy` while an update is being installed.
pub fn ensure_not_installing() -> AppResult<()> {
    match installing_refusal(INSTALLING.load(Ordering::SeqCst)) {
        Some(msg) => Err(AppError::new("busy", msg)),
        None => Ok(()),
    }
}

/// Claims the install slot, then re-checks that nothing is running. The flag
/// goes up first so a start racing with this call is refused instead of cut.
/// On `Err` the flag is already released.
pub fn begin_install(app: &AppHandle) -> AppResult<()> {
    INSTALLING.store(true, Ordering::SeqCst);
    if let Err(e) = ensure_idle(app, Action::Update) {
        INSTALLING.store(false, Ordering::SeqCst);
        return Err(e);
    }
    Ok(())
}

/// Releases the install slot after a failed install.
pub fn end_install() {
    INSTALLING.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_in_progress_blocks_after_recording_and_dictation() {
        assert_eq!(refusal(Action::Quit, false, false, true).as_deref(), Some("Terminá de guardar el video antes de salir."));
        assert_eq!(refusal(Action::Restart, false, false, true).as_deref(), Some("Terminá de guardar el video antes de reiniciar."));
        assert_eq!(refusal(Action::Update, false, false, true).as_deref(), Some("Terminá de guardar el video antes de actualizar."));
        assert_eq!(refusal(Action::Update, true, false, true).as_deref(), Some("Terminá el dictado antes de actualizar."));
        assert_eq!(refusal(Action::Update, false, true, true).as_deref(), Some("Terminá la grabación antes de actualizar."));
    }

    #[test]
    fn every_export_is_counted_until_its_guard_drops_even_on_panic() {
        static N: AtomicUsize = AtomicUsize::new(0);
        let a = claim(&N);
        let b = claim(&N);
        assert_eq!(N.load(Ordering::SeqCst), 2);
        drop(a);
        assert_eq!(N.load(Ordering::SeqCst), 1);
        drop(b);
        let r = std::panic::catch_unwind(|| {
            let _g = claim(&N);
            panic!("export failed");
        });
        assert!(r.is_err());
        assert_eq!(N.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn idle_allows_every_action() {
        for a in [Action::Quit, Action::Restart, Action::Update] {
            assert_eq!(refusal(a, false, false, false), None);
        }
    }

    #[test]
    fn dictation_blocks_with_its_name() {
        assert_eq!(refusal(Action::Quit, true, false, false).as_deref(), Some("Terminá el dictado antes de salir."));
    }

    #[test]
    fn recording_blocks_and_wins_over_dictation() {
        assert_eq!(refusal(Action::Update, true, true, false).as_deref(), Some("Terminá la grabación antes de actualizar."));
        assert_eq!(refusal(Action::Restart, false, true, false).as_deref(), Some("Terminá la grabación antes de reiniciar."));
    }

    #[test]
    fn installing_refuses_starts_with_a_message() {
        assert_eq!(installing_refusal(false), None);
        assert!(installing_refusal(true).unwrap().contains("instalando una actualización"));
    }
}
