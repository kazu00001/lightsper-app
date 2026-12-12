//! Power levels (Apariencia › Consumo): what each level keeps loaded and how
//! soon a hidden page lets go of its resources. Every feature works in every
//! level; the levels only trade speed of a first open for memory.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// "Completo": everything preloaded and animated, except the windows built
    /// on use in every level (`always_on_demand`).
    Normal,
    /// "Liviano": no costly motion; hidden pages rest sooner.
    Light,
    /// "Ultra ahorro": Liviano, and only the tray, dictation and the capture
    /// overlays stay loaded; the rest is built on use and closed after it hides.
    Saver,
}

impl Level {
    /// `appearance.power`; an unknown value is "Completo".
    pub fn from_setting(s: &str) -> Self {
        match s {
            "light" => Level::Light,
            "saver" => Level::Saver,
            _ => Level::Normal,
        }
    }
}

static LEVEL: AtomicU8 = AtomicU8::new(0);

/// The level in force (set from the settings at startup and on change).
pub fn set(l: Level) {
    LEVEL.store(l as u8, Ordering::Relaxed);
}

pub fn level() -> Level {
    match LEVEL.load(Ordering::Relaxed) {
        1 => Level::Light,
        2 => Level::Saver,
        _ => Level::Normal,
    }
}

/// Windows that "Ultra ahorro" does not keep loaded: each is built on use
/// and closed after it hides. Each one gets what it missed once its page
/// loads (the toast queues, the recording pages and the panel ask for their
/// state). The tray, dictation and the capture overlays stay: a capture
/// sends its picture once, so its overlay must already be listening. User
/// windows (Settings, the recorder, trimmers) already close for good.
pub fn on_demand(label: &str) -> bool {
    matches!(label, "toast" | "clipboard" | "recbar" | "recframe" | "recclicks")
}

/// Windows built on use in every level: the recording bar, frame and click
/// rings are needed only while recording, and a toast only for a moment.
/// Each loaded page is a process of its own (tens of MB, more for the
/// full-screen ones), so none is kept loaded while hidden.
pub fn always_on_demand(label: &str) -> bool {
    matches!(label, "toast" | "recbar" | "recframe" | "recclicks")
}

/// Windows that must open instantly in every level: dictation and the
/// capture overlays. A rested page takes a moment to wake, so they rest as
/// late as in "Completo" whatever the level.
pub fn keeps_full_speed(label: &str) -> bool {
    label == "dictation" || label.starts_with("capture-")
}

/// How long a hidden page waits before it rests, or in "Ultra ahorro" closes.
pub fn hidden_grace(l: Level, label: &str) -> Duration {
    match l {
        _ if keeps_full_speed(label) => Duration::from_secs(20),
        _ if closes_when_hidden(l, label) => Duration::from_secs(30),
        Level::Normal => Duration::from_secs(20),
        Level::Light | Level::Saver => Duration::from_secs(5),
    }
}

/// A hidden window is closed (its page and renderer freed) instead of rested.
pub fn closes_when_hidden(l: Level, label: &str) -> bool {
    always_on_demand(label) || (l == Level::Saver && on_demand(label))
}

/// The close may happen now: a running recording keeps its bar, frame and
/// click rings, whatever the level (they show again as soon as it moves on).
pub fn may_close_now(l: Level, label: &str, recording: bool) -> bool {
    closes_when_hidden(l, label) && !(recording && matches!(label, "recbar" | "recframe" | "recclicks"))
}

/// A close held back only by a recording (its save can outlast the grace):
/// the hide timer runs again, so the window still closes once it ends.
pub fn close_again_later(l: Level, label: &str, recording: bool) -> bool {
    closes_when_hidden(l, label) && !may_close_now(l, label, recording)
}

/// A capture overlay that grew to its monitor is closed once it rests (and
/// built again tiny): its graphics memory follows the largest size it ever
/// had, which shrinking does not give back. One still waiting tiny stays.
pub fn recycles_when_hidden(label: &str, width: i32) -> bool {
    label.starts_with("capture-") && width > 64
}

/// The window is built at startup instead of on first use.
pub fn preloads(l: Level, label: &str) -> bool {
    !closes_when_hidden(l, label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_names_the_level_and_anything_else_is_complete() {
        assert_eq!(Level::from_setting("normal"), Level::Normal);
        assert_eq!(Level::from_setting("light"), Level::Light);
        assert_eq!(Level::from_setting("saver"), Level::Saver);
        assert_eq!(Level::from_setting("turbo"), Level::Normal);
        assert_eq!(Level::from_setting(""), Level::Normal);
    }

    #[test]
    fn only_the_tray_dictation_and_capture_stay_loaded_in_ultra_ahorro() {
        for l in ["toast", "clipboard", "recbar", "recframe", "recclicks"] {
            assert!(on_demand(l), "{l}");
        }
        for l in ["tray", "dictation", "capture-0", "capture-3", "settings", "shelf", "recorder", "onboarding", "trimmer-ab12cd34"] {
            assert!(!on_demand(l), "{l}");
        }
    }

    #[test]
    fn a_hidden_page_waits_less_the_lighter_the_level() {
        assert_eq!(hidden_grace(Level::Normal, "dictation"), Duration::from_secs(20));
        assert_eq!(hidden_grace(Level::Normal, "clipboard"), Duration::from_secs(20));
        assert_eq!(hidden_grace(Level::Light, "clipboard"), Duration::from_secs(5));
        // Closed rather than rested: a little longer, so using it twice in a
        // row does not rebuild it.
        assert_eq!(hidden_grace(Level::Saver, "clipboard"), Duration::from_secs(30));
    }

    #[test]
    fn dictation_and_capture_wait_as_long_as_in_completo_whatever_the_level() {
        // A rested page takes a moment to wake: these two must feel instant.
        for l in [Level::Normal, Level::Light, Level::Saver] {
            for label in ["dictation", "capture-0", "capture-1"] {
                assert_eq!(hidden_grace(l, label), Duration::from_secs(20), "{l:?} {label}");
            }
        }
        assert_eq!(hidden_grace(Level::Light, "recorder"), Duration::from_secs(5));
    }

    #[test]
    fn ultra_ahorro_closes_hidden_on_demand_windows_and_nothing_else() {
        assert!(closes_when_hidden(Level::Saver, "clipboard"));
        assert!(!closes_when_hidden(Level::Saver, "capture-1"));
        assert!(!closes_when_hidden(Level::Saver, "dictation"));
        assert!(!closes_when_hidden(Level::Saver, "tray"));
        assert!(!closes_when_hidden(Level::Light, "clipboard"));
        assert!(!closes_when_hidden(Level::Normal, "clipboard"));
    }

    #[test]
    fn a_running_recording_keeps_its_windows() {
        for l in ["recbar", "recframe", "recclicks"] {
            assert!(may_close_now(Level::Saver, l, false), "{l}");
            assert!(!may_close_now(Level::Saver, l, true), "{l}");
        }
        assert!(may_close_now(Level::Saver, "toast", true));
        assert!(!may_close_now(Level::Light, "clipboard", false));
    }

    #[test]
    fn startup_preloads_on_demand_windows_except_in_ultra_ahorro() {
        assert!(preloads(Level::Normal, "clipboard"));
        assert!(preloads(Level::Light, "clipboard"));
        assert!(!preloads(Level::Saver, "clipboard"));
        assert!(preloads(Level::Saver, "dictation"));
    }

    #[test]
    fn recording_windows_and_toasts_are_built_on_use_in_every_level() {
        // Each is a page of its own held in memory; they are needed only
        // while recording or for a moment, so no level keeps them loaded.
        for l in [Level::Normal, Level::Light, Level::Saver] {
            for label in ["toast", "recbar", "recframe", "recclicks"] {
                assert!(closes_when_hidden(l, label), "{l:?} {label}");
                assert!(!preloads(l, label), "{l:?} {label}");
                assert_eq!(hidden_grace(l, label), Duration::from_secs(30), "{l:?} {label}");
            }
            assert!(!may_close_now(l, "recframe", true), "a recording keeps its frame");
        }
        // The clipboard panel opens on a hotkey: kept loaded but in Ultra ahorro.
        assert!(preloads(Level::Normal, "clipboard"));
        assert!(!closes_when_hidden(Level::Light, "clipboard"));
    }

    #[test]
    fn a_close_held_back_by_a_recording_is_tried_again() {
        // The save after a recording can outlast the grace: the bar and frame
        // must still close once it ends, not stay loaded until the next hide.
        assert!(close_again_later(Level::Normal, "recframe", true));
        assert!(!close_again_later(Level::Normal, "recframe", false));
        assert!(!close_again_later(Level::Normal, "clipboard", true));
        assert!(!close_again_later(Level::Normal, "dictation", true));
    }

    #[test]
    fn a_capture_overlay_that_grew_is_rebuilt_small_once_hidden() {
        // Its graphics memory follows the largest size it ever had, and
        // shrinking it does not give that back: only a new window does.
        assert!(recycles_when_hidden("capture-0", 3440));
        assert!(recycles_when_hidden("capture-1", 1920));
        assert!(!recycles_when_hidden("capture-0", 16), "a parked one is left as it is");
        assert!(!recycles_when_hidden("dictation", 3440));
        assert!(!recycles_when_hidden("clipboard", 800));
    }

    #[test]
    fn the_current_level_is_shared() {
        set(Level::Saver);
        assert_eq!(level(), Level::Saver);
        set(Level::Normal);
        assert_eq!(level(), Level::Normal);
    }
}
