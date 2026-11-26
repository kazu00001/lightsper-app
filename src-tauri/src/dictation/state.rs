//! Dictation state machine and recording clock (pure, unit-tested).

use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Recording,
    Paused,
    Transcribing,
    Done,
    Error,
}

impl Phase {
    /// Recording, paused or transcribing.
    pub fn busy(self) -> bool {
        matches!(self, Phase::Recording | Phase::Paused | Phase::Transcribing)
    }

    pub fn capturing(self) -> bool {
        matches!(self, Phase::Recording | Phase::Paused)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    Start,
    Pause,
    Resume,
    Stop,
    Cancel,
    /// Transcription finished (true = text, false = error).
    Finish(bool),
    /// Recording failed (device lost…).
    Fail,
    Dismiss,
}

/// Next phase, or `None` when the command does not apply.
pub fn next(phase: Phase, cmd: Cmd) -> Option<Phase> {
    use Phase::*;
    match (phase, cmd) {
        (Idle | Done | Error, Cmd::Start) => Some(Recording),
        (Recording, Cmd::Pause) => Some(Paused),
        (Paused, Cmd::Resume) => Some(Recording),
        (Recording | Paused, Cmd::Stop) => Some(Transcribing),
        (Recording | Paused | Transcribing, Cmd::Cancel) => Some(Idle),
        (Transcribing, Cmd::Finish(true)) => Some(Done),
        (Transcribing, Cmd::Finish(false)) => Some(Error),
        (Recording | Paused, Cmd::Fail) => Some(Error),
        (Done | Error, Cmd::Dismiss) => Some(Idle),
        _ => None,
    }
}

/// What the global hotkey means in each phase (None = ignore).
pub fn toggle_cmd(phase: Phase) -> Option<Cmd> {
    match phase {
        Phase::Idle | Phase::Done | Phase::Error => Some(Cmd::Start),
        Phase::Recording | Phase::Paused => Some(Cmd::Stop),
        Phase::Transcribing => None,
    }
}

/// Elapsed recording time that stops while paused.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clock {
    acc: Duration,
    running_since: Option<Instant>,
}

impl Clock {
    pub fn started(now: Instant) -> Self {
        Self {
            acc: Duration::ZERO,
            running_since: Some(now),
        }
    }

    pub fn pause(&mut self, now: Instant) {
        if let Some(t) = self.running_since.take() {
            self.acc += now.saturating_duration_since(t);
        }
    }

    pub fn resume(&mut self, now: Instant) {
        if self.running_since.is_none() {
            self.running_since = Some(now);
        }
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        self.acc + self.running_since.map(|t| now.saturating_duration_since(t)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Phase::*;

    #[test]
    fn happy_path() {
        let mut p = Idle;
        for (cmd, want) in [
            (Cmd::Start, Recording),
            (Cmd::Pause, Paused),
            (Cmd::Resume, Recording),
            (Cmd::Stop, Transcribing),
            (Cmd::Finish(true), Done),
            (Cmd::Dismiss, Idle),
        ] {
            p = next(p, cmd).unwrap_or_else(|| panic!("{cmd:?} from {p:?}"));
            assert_eq!(p, want);
        }
    }

    #[test]
    fn invalid_commands_are_rejected() {
        assert_eq!(next(Idle, Cmd::Stop), None);
        assert_eq!(next(Idle, Cmd::Pause), None);
        assert_eq!(next(Recording, Cmd::Resume), None);
        assert_eq!(next(Transcribing, Cmd::Start), None);
        assert_eq!(next(Transcribing, Cmd::Stop), None);
        assert_eq!(next(Done, Cmd::Finish(true)), None);
        assert_eq!(next(Idle, Cmd::Cancel), None);
    }

    #[test]
    fn errors_and_cancel() {
        assert_eq!(next(Transcribing, Cmd::Finish(false)), Some(Error));
        assert_eq!(next(Recording, Cmd::Fail), Some(Error));
        assert_eq!(next(Paused, Cmd::Cancel), Some(Idle));
        assert_eq!(next(Transcribing, Cmd::Cancel), Some(Idle));
        assert_eq!(next(Error, Cmd::Start), Some(Recording));
        assert_eq!(next(Done, Cmd::Start), Some(Recording));
    }

    #[test]
    fn toggle_starts_stops_and_ignores_while_transcribing() {
        assert_eq!(toggle_cmd(Idle), Some(Cmd::Start));
        assert_eq!(toggle_cmd(Done), Some(Cmd::Start));
        assert_eq!(toggle_cmd(Recording), Some(Cmd::Stop));
        assert_eq!(toggle_cmd(Paused), Some(Cmd::Stop));
        assert_eq!(toggle_cmd(Transcribing), None);
    }

    #[test]
    fn busy_phases() {
        assert!(Recording.busy() && Paused.busy() && Transcribing.busy());
        assert!(!Idle.busy() && !Done.busy() && !Error.busy());
    }

    #[test]
    fn clock_stops_while_paused() {
        let t0 = Instant::now();
        let mut c = Clock::started(t0);
        let s = Duration::from_secs;
        assert_eq!(c.elapsed(t0 + s(2)), s(2));
        c.pause(t0 + s(2));
        assert_eq!(c.elapsed(t0 + s(10)), s(2));
        c.resume(t0 + s(10));
        c.resume(t0 + s(11)); // idempotent
        assert_eq!(c.elapsed(t0 + s(13)), s(5));
        c.pause(t0 + s(13));
        c.pause(t0 + s(20)); // idempotent
        assert_eq!(c.elapsed(t0 + s(30)), s(5));
    }
}
