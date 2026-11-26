//! Live app status shown by the tray header and the tray icon:
//! "Listo", "Grabando", "En pausa", "Transcribiendo", "Video en curso".

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT_CHANGED: &str = "status:changed";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Dictation {
    #[default]
    Idle,
    Recording,
    Paused,
    Transcribing,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub dictation: Dictation,
    /// A screen recording is in progress (including paused).
    pub video: bool,
    /// Replay buffer is running in the background.
    pub replay: bool,
    /// Resolved label: "ready" | "recording" | "paused" | "transcribing" | "video".
    pub label: &'static str,
}

#[derive(Default)]
pub struct StatusState(Mutex<Status>);

pub fn init(app: &AppHandle) {
    let mut s = Status::default();
    s.label = label_for(&s);
    app.manage(StatusState(Mutex::new(s)));
}

pub fn label_for(s: &Status) -> &'static str {
    if s.video {
        return "video";
    }
    match s.dictation {
        Dictation::Idle => "ready",
        Dictation::Recording => "recording",
        Dictation::Paused => "paused",
        Dictation::Transcribing => "transcribing",
    }
}

pub fn get(app: &AppHandle) -> Status {
    app.state::<StatusState>().0.lock().clone()
}

fn change(app: &AppHandle, f: impl FnOnce(&mut Status)) {
    let next = {
        let state = app.state::<StatusState>();
        let mut s = state.0.lock();
        let before = s.clone();
        f(&mut s);
        s.label = label_for(&s);
        if *s == before {
            return;
        }
        s.clone()
    };
    let _ = app.emit(EVENT_CHANGED, &next);
    crate::tray::on_status(app, &next);
}

pub fn set_dictation(app: &AppHandle, d: Dictation) {
    change(app, |s| s.dictation = d);
}

pub fn set_video(app: &AppHandle, on: bool) {
    change(app, |s| s.video = on);
}

pub fn set_replay(app: &AppHandle, on: bool) {
    change(app, |s| s.replay = on);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_wins_over_dictation() {
        let s = Status { dictation: Dictation::Recording, video: true, replay: false, label: "" };
        assert_eq!(label_for(&s), "video");
    }

    #[test]
    fn dictation_labels() {
        let mut s = Status::default();
        assert_eq!(label_for(&s), "ready");
        s.dictation = Dictation::Paused;
        assert_eq!(label_for(&s), "paused");
        s.dictation = Dictation::Transcribing;
        assert_eq!(label_for(&s), "transcribing");
    }
}
