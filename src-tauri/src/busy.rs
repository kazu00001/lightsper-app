//! Guards for actions that would cut work in progress (quit, restart, update).

use std::sync::atomic::{AtomicBool, Ordering};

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

/// The refusal message, or `None` when nothing is running.
/// A recording wins over a dictation: it holds more work.
pub fn refusal(action: Action, dictating: bool, recording: bool) -> Option<String> {
    let what = if recording {
        "la grabación"
    } else if dictating {
        "el dictado"
    } else {
        return None;
    };
    Some(format!("Terminá {what} antes de {}.", action.verb()))
}

/// Fails with code `busy` while a dictation or a recording is running.
pub fn ensure_idle(app: &AppHandle, action: Action) -> AppResult<()> {
    match refusal(action, crate::dictation::is_busy(app), crate::recording::is_busy(app)) {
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
    fn idle_allows_every_action() {
        for a in [Action::Quit, Action::Restart, Action::Update] {
            assert_eq!(refusal(a, false, false), None);
        }
    }

    #[test]
    fn dictation_blocks_with_its_name() {
        assert_eq!(refusal(Action::Quit, true, false).as_deref(), Some("Terminá el dictado antes de salir."));
    }

    #[test]
    fn recording_blocks_and_wins_over_dictation() {
        assert_eq!(refusal(Action::Update, true, true).as_deref(), Some("Terminá la grabación antes de actualizar."));
        assert_eq!(refusal(Action::Restart, false, true).as_deref(), Some("Terminá la grabación antes de reiniciar."));
    }

    #[test]
    fn installing_refuses_starts_with_a_message() {
        assert_eq!(installing_refusal(false), None);
        assert!(installing_refusal(true).unwrap().contains("instalando una actualización"));
    }
}
