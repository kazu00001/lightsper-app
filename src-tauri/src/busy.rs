//! Guards for actions that would cut work in progress (quit, restart, update).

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
}
