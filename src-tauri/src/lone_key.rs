//! Ctrl, Alt or Shift alone as a hotkey, left and right apart ("ControlRight",
//! "AltLeft"...). Windows cannot register a modifier as a hotkey, so these go
//! through the keyboard observer (`platform::kbhook`), which never blocks the
//! key: Ctrl still works for Ctrl+C.
//!
//! A lone modifier counts only when it is pressed by itself:
//! - a tap (down and up with no other key in between, within `TAP_MAX`)
//!   runs the action;
//! - with "Mantener apretado para hablar", holding it alone for `HOLD_AFTER`
//!   starts the dictation and releasing it stops it.
//! Any other key while it is down makes it part of a combination instead.

use std::time::{Duration, Instant};

/// Longest press that still counts as a tap.
pub const TAP_MAX: Duration = Duration::from_millis(1000);
/// A hold-to-talk press starts after this long alone, so Ctrl+C never does.
pub const HOLD_AFTER: Duration = Duration::from_millis(250);

pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_RMENU: u16 = 0xA5;

/// The virtual key of a lone-modifier hotkey, `None` for anything else.
pub fn vk_of(accel: &str) -> Option<u16> {
    Some(match accel {
        "ControlLeft" => VK_LCONTROL,
        "ControlRight" => VK_RCONTROL,
        "AltLeft" => VK_LMENU,
        "AltRight" => VK_RMENU,
        "ShiftLeft" => VK_LSHIFT,
        "ShiftRight" => VK_RSHIFT,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fire {
    /// Run the action (a tap).
    Tap(u16),
    /// Hold to talk: the press, with when the key really went down.
    Press(u16, Instant),
    /// Hold to talk: the release after a press.
    Release(u16),
}

#[derive(Debug, Clone, Copy)]
struct Cand {
    vk: u16,
    at: Instant,
    holds: bool,
    dirty: bool,
    pressed: bool,
    gen: u64,
}

/// The modifier being watched right now, if any.
#[derive(Debug, Default)]
pub struct Machine {
    cand: Option<Cand>,
    gen: u64,
}

impl Machine {
    pub const fn new() -> Self {
        Machine { cand: None, gen: 0 }
    }

    /// A key went down. `watched`: it is a lone-modifier hotkey; `holds`: it
    /// times a hold; `others_held`: another modifier was already down. Returns
    /// the generation to `tick` after `HOLD_AFTER` when the press is timed.
    pub fn down(&mut self, vk: u16, now: Instant, watched: bool, holds: bool, others_held: bool) -> Option<u64> {
        if let Some(c) = self.cand.as_mut() {
            if c.vk == vk || c.pressed {
                // A key repeat, or keys typed while holding to talk.
                return None;
            }
            c.dirty = true;
        }
        if !watched {
            return None;
        }
        if others_held {
            self.cand = None;
            return None;
        }
        self.gen += 1;
        let gen = self.gen;
        self.cand = Some(Cand { vk, at: now, holds, dirty: false, pressed: false, gen });
        holds.then_some(gen)
    }

    /// `HOLD_AFTER` passed since the press of generation `gen`.
    pub fn tick(&mut self, gen: u64) -> Option<Fire> {
        let c = self.cand.as_mut()?;
        if c.gen != gen || c.dirty || c.pressed || !c.holds {
            return None;
        }
        c.pressed = true;
        Some(Fire::Press(c.vk, c.at))
    }

    /// A key went up.
    pub fn up(&mut self, vk: u16, now: Instant) -> Option<Fire> {
        if self.cand.map(|c| c.vk) != Some(vk) {
            return None;
        }
        let c = self.cand.take()?;
        if c.pressed {
            Some(Fire::Release(vk))
        } else if !c.dirty && !c.holds && now.saturating_duration_since(c.at) <= TAP_MAX {
            Some(Fire::Tap(vk))
        } else {
            None
        }
    }

    /// Forget the key being watched (the hotkeys changed).
    /// A hold-to-talk press in progress comes back as its release, so the
    /// dictation it started does not stay on.
    pub fn reset(&mut self) -> Option<Fire> {
        self.cand.take().filter(|c| c.pressed).map(|c| Fire::Release(c.vk))
    }

    /// Whether `vk` is the key being watched and still down.
    pub fn is_down(&self, vk: u16) -> bool {
        self.cand.is_some_and(|c| c.vk == vk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_C: u16 = 0x43;

    fn ms(t: Instant, n: u64) -> Instant {
        t + Duration::from_millis(n)
    }

    #[test]
    fn only_a_lone_side_modifier_is_one() {
        assert_eq!(vk_of("ControlLeft"), Some(VK_LCONTROL));
        assert_eq!(vk_of("ControlRight"), Some(VK_RCONTROL));
        assert_eq!(vk_of("AltLeft"), Some(VK_LMENU));
        assert_eq!(vk_of("AltRight"), Some(VK_RMENU));
        assert_eq!(vk_of("ShiftLeft"), Some(VK_LSHIFT));
        assert_eq!(vk_of("ShiftRight"), Some(VK_RSHIFT));
        for other in ["Ctrl+KeyA", "Ctrl", "MetaLeft", "Ctrl+ControlRight", "KeyA", ""] {
            assert_eq!(vk_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_tap_alone_runs_the_action() {
        let (mut m, t) = (Machine::new(), Instant::now());
        assert_eq!(m.down(VK_RCONTROL, t, true, false, false), None);
        assert_eq!(m.up(VK_RCONTROL, ms(t, 180)), Some(Fire::Tap(VK_RCONTROL)));
        // Key repeats while held do not restart it.
        m.down(VK_RCONTROL, t, true, false, false);
        m.down(VK_RCONTROL, ms(t, 600), true, false, false);
        assert_eq!(m.up(VK_RCONTROL, ms(t, 1200)), None, "held past a tap");
    }

    #[test]
    fn a_combination_or_another_modifier_is_not_a_tap() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.down(VK_RCONTROL, t, true, false, false);
        m.down(KEY_C, ms(t, 50), false, false, true);
        assert_eq!(m.up(VK_RCONTROL, ms(t, 120)), None, "Ctrl+C");
        // Shift tapped while Ctrl is held (switching keyboard layout).
        m.down(VK_LSHIFT, t, true, false, true);
        assert_eq!(m.up(VK_LSHIFT, ms(t, 80)), None);
        // An unrelated key up does nothing.
        m.down(VK_RCONTROL, t, true, false, false);
        assert_eq!(m.up(KEY_C, ms(t, 10)), None);
        assert_eq!(m.up(VK_RCONTROL, ms(t, 90)), Some(Fire::Tap(VK_RCONTROL)));
    }

    #[test]
    fn a_second_watched_modifier_takes_over() {
        // AltGr: Windows sends left Ctrl, then right Alt.
        let (mut m, t) = (Machine::new(), Instant::now());
        m.down(VK_LCONTROL, t, true, false, false);
        m.down(VK_RMENU, ms(t, 1), true, false, false);
        assert_eq!(m.up(VK_RMENU, ms(t, 100)), Some(Fire::Tap(VK_RMENU)));
        assert_eq!(m.up(VK_LCONTROL, ms(t, 101)), None);
    }

    #[test]
    fn hold_to_talk_presses_after_a_moment_alone_and_releases_on_up() {
        let (mut m, t) = (Machine::new(), Instant::now());
        let g = m.down(VK_RCONTROL, t, true, true, false).expect("timed");
        assert_eq!(m.tick(g), Some(Fire::Press(VK_RCONTROL, t)), "timed from the real press");
        assert_eq!(m.tick(g), None, "once");
        // Other keys after the press do not stop the dictation.
        m.down(KEY_C, ms(t, 900), false, false, true);
        assert_eq!(m.up(VK_RCONTROL, ms(t, 5000)), Some(Fire::Release(VK_RCONTROL)));
    }

    #[test]
    fn forgetting_a_held_press_releases_it() {
        let (mut m, t) = (Machine::new(), Instant::now());
        assert_eq!(m.reset(), None);
        let g = m.down(VK_RCONTROL, t, true, true, false).unwrap();
        assert!(m.is_down(VK_RCONTROL) && !m.is_down(VK_LCONTROL));
        m.tick(g);
        assert_eq!(m.reset(), Some(Fire::Release(VK_RCONTROL)), "the dictation must not stay on");
        assert_eq!(m.up(VK_RCONTROL, ms(t, 900)), None);
    }

    #[test]
    fn hold_to_talk_ignores_a_combination_and_a_quick_tap() {
        let (mut m, t) = (Machine::new(), Instant::now());
        let g = m.down(VK_RCONTROL, t, true, true, false).unwrap();
        m.down(KEY_C, ms(t, 40), false, false, true);
        assert_eq!(m.tick(g), None, "Ctrl+C");
        assert_eq!(m.up(VK_RCONTROL, ms(t, 120)), None);
        let g = m.down(VK_RCONTROL, t, true, true, false).unwrap();
        assert_eq!(m.up(VK_RCONTROL, ms(t, 100)), None, "too short to talk");
        assert_eq!(m.tick(g), None, "a late timer does nothing");
    }
}
