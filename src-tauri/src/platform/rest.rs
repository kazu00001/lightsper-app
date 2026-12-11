//! Rest state of hidden webviews.
//!
//! A page keeps running while its window is hidden unless its engine is told
//! the page is not on screen: animation frames, CSS animations and timers go
//! on. Measured on 0.5.8 with every window hidden: the recording bar's meter
//! loop cost 5 to 7% of a core and the dictation page 1.7%.
//!
//! So a webview hidden for a while is put to rest (not visible to its engine,
//! low memory target) and woken right before its window shows again. This
//! file is the bookkeeping only, free of windows so it can be tested.

use std::collections::HashMap;

#[derive(Clone, Copy, Default)]
struct Page {
    /// Counts hides and shows: a timer only acts for the hide that armed it.
    turn: u64,
    resting: bool,
}

#[derive(Default)]
pub struct RestBook(HashMap<String, Page>);

impl RestBook {
    /// The window was hidden. Returns the ticket its rest timer must present.
    pub fn hidden(&mut self, label: &str) -> u64 {
        let p = self.0.entry(label.to_string()).or_default();
        p.turn += 1;
        p.turn
    }

    /// The timer armed by hide `ticket` fired. True, once, when the page was
    /// neither shown nor hidden again since: it goes to rest now.
    pub fn due(&mut self, label: &str, ticket: u64) -> bool {
        match self.0.get_mut(label) {
            Some(p) if p.turn == ticket && !p.resting => {
                p.resting = true;
                true
            }
            _ => false,
        }
    }

    /// Asked on the UI thread right before the rest is applied: a show that
    /// came after `due` wins, so the rest is dropped.
    pub fn still_due(&self, label: &str, ticket: u64) -> bool {
        self.0.get(label).is_some_and(|p| p.turn == ticket && p.resting)
    }

    /// "Ultra ahorro" is about to close the window of `ticket`. True, once,
    /// when no show came since the timer; the page then starts over.
    pub fn close(&mut self, label: &str, ticket: u64) -> bool {
        if !self.still_due(label, ticket) {
            return false;
        }
        self.0.remove(label);
        true
    }

    /// The hide that armed `ticket` is still the latest and its page is not
    /// resting: the timer may keep waiting (a page that is still loading).
    pub fn current(&self, label: &str, ticket: u64) -> bool {
        self.0.get(label).is_some_and(|p| p.turn == ticket && !p.resting)
    }

    /// The rest of `ticket` was not applied (the window was on screen): the
    /// page is awake, so a later hide may rest it.
    pub fn skipped(&mut self, label: &str, ticket: u64) {
        if let Some(p) = self.0.get_mut(label).filter(|p| p.turn == ticket) {
            p.resting = false;
        }
    }

    /// The window is about to show. True when its page was resting and must
    /// be woken first.
    pub fn shown(&mut self, label: &str) -> bool {
        let p = self.0.entry(label.to_string()).or_default();
        p.turn += 1;
        std::mem::replace(&mut p.resting, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_due_close_happens_once_and_a_show_first_cancels_it() {
        let mut b = RestBook::default();
        let t = b.hidden("toast");
        assert!(b.due("toast", t));
        assert!(b.close("toast", t));
        assert!(!b.close("toast", t), "only once");

        let t = b.hidden("recbar");
        assert!(b.due("recbar", t));
        b.shown("recbar");
        assert!(!b.close("recbar", t), "a show between the timer and the close wins");
    }

    #[test]
    fn a_page_hidden_long_enough_rests_once() {
        let mut b = RestBook::default();
        let t = b.hidden("toast");
        assert!(b.due("toast", t));
        assert!(b.still_due("toast", t));
        assert!(!b.due("toast", t), "the same hide must not rest the page twice");
    }

    #[test]
    fn a_show_before_the_timer_keeps_the_page_awake() {
        let mut b = RestBook::default();
        let t = b.hidden("dictation");
        assert!(!b.shown("dictation"), "an awake page needs no wake");
        assert!(!b.due("dictation", t));
    }

    #[test]
    fn only_the_latest_hide_can_rest_the_page() {
        let mut b = RestBook::default();
        let first = b.hidden("tray");
        b.shown("tray");
        let second = b.hidden("tray");
        assert!(!b.due("tray", first));
        assert!(b.due("tray", second));
    }

    #[test]
    fn a_show_after_the_rest_asks_for_a_wake_once() {
        let mut b = RestBook::default();
        let t = b.hidden("clipboard");
        b.due("clipboard", t);
        assert!(b.shown("clipboard"));
        assert!(!b.shown("clipboard"));
    }

    #[test]
    fn a_rest_decided_before_a_show_is_dropped() {
        let mut b = RestBook::default();
        let t = b.hidden("capture-0");
        assert!(b.due("capture-0", t));
        // The window shows between the timer and the UI thread applying it.
        assert!(b.shown("capture-0"));
        assert!(!b.still_due("capture-0", t));
    }

    #[test]
    fn pages_rest_independently() {
        let mut b = RestBook::default();
        let a = b.hidden("toast");
        let c = b.hidden("tray");
        b.shown("tray");
        assert!(b.due("toast", a));
        assert!(!b.due("tray", c));
    }

    #[test]
    fn a_timer_may_wait_while_its_hide_is_the_latest() {
        let mut b = RestBook::default();
        let t = b.hidden("toast");
        assert!(b.current("toast", t), "still loading: the timer keeps the turn");
        b.shown("toast");
        assert!(!b.current("toast", t), "a show ends that wait");
    }

    #[test]
    fn a_resting_page_is_not_waited_for_again() {
        let mut b = RestBook::default();
        let t = b.hidden("toast");
        b.due("toast", t);
        assert!(!b.current("toast", t));
    }

    #[test]
    fn a_skipped_rest_leaves_the_page_awake_for_the_next_hide() {
        // A show raced the hide and the window stayed on screen.
        let mut b = RestBook::default();
        let t = b.hidden("dictation");
        assert!(b.due("dictation", t));
        b.skipped("dictation", t);
        assert!(!b.shown("dictation"), "nothing to wake: it never rested");
        let next = b.hidden("dictation");
        assert!(b.due("dictation", next));
    }

    #[test]
    fn a_late_skip_does_not_undo_a_newer_rest() {
        let mut b = RestBook::default();
        let old = b.hidden("tray");
        b.shown("tray");
        let new = b.hidden("tray");
        b.due("tray", new);
        b.skipped("tray", old);
        assert!(b.shown("tray"), "the newer rest stands and must be woken");
    }

    #[test]
    fn a_timer_for_an_unknown_page_does_nothing() {
        let mut b = RestBook::default();
        assert!(!b.due("ghost", 1));
        assert!(!b.still_due("ghost", 1));
    }
}
