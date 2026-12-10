//! "Cortar solo al dejar de hablar" (S12): decides when a hands-free
//! dictation should end. Pure: it has no clock; the session loop feeds it the
//! level of each reading (0 to 1, from `dsp::level_from_peak`) and the time
//! since the reading before.
//!
//! How it decides, in one line: once speech has been heard, the level staying
//! at the noise floor for the chosen time means the user stopped talking.
//!
//! The noise floor follows the quietest recent level: it drops at once to a
//! quieter reading and rises slowly, so a steady fan or room noise becomes the
//! floor instead of counting as speech, while the voice, which is clearly
//! above it, does. Silence alone never ends a dictation: it takes a little
//! speech first, because the user may think before the first word.

/// A reading counts as speech when it is this far above the floor. The level
/// scale spans 44 dB over 0 to 1, so 0.12 is about 5 dB: more than the
/// reading-to-reading wobble of steady noise, far less than a voice.
const SPEECH_MARGIN: f32 = 0.12;
/// How fast the floor may rise, in level units per second. Slow on purpose:
/// speech must not drag the floor up with it (syllable gaps drop it back at
/// once), yet a fan that gets louder becomes the floor within a few seconds.
const FLOOR_RISE_PER_SEC: f32 = 0.02;
/// The floor never rises above this (about -28 dBFS): noise louder than that
/// is not a background, and a long speech without a gap cannot turn into one.
const FLOOR_MAX: f32 = 0.5;
/// Speech heard, in seconds, before silence can end the dictation: a click or
/// a cough is not the user talking. Until then the count drains while it is
/// quiet: it takes a word or two, not noises scattered over a long wait.
const ARM_SPEECH_SECS: f64 = 0.4;
/// How fast that count drains, in seconds per second of quiet. Slow enough
/// that a slow speaker (short words, half a second between them) arms it by
/// the second or third word; fast enough that a click a second never does.
const ARM_DRAIN_PER_SEC: f64 = 0.25;

/// Detector for one dictation.
pub struct AutoStop {
    /// Silence needed to end, in seconds. 0 or less: never ends.
    secs: f64,
    floor: Option<f32>,
    speech_secs: f64,
    quiet_secs: f64,
    done: bool,
}

impl AutoStop {
    pub fn new(secs: f64) -> Self {
        Self { secs, floor: None, speech_secs: 0.0, quiet_secs: 0.0, done: false }
    }

    /// No audio is being taken (a pause, a muted microphone): the silence
    /// counted so far is forgotten, so the dictation never ends the moment
    /// it is taken up again.
    pub fn pause(&mut self) {
        self.quiet_secs = 0.0;
    }

    /// One reading: `level` (0 to 1) and `dt`, the seconds since the reading
    /// before. True exactly once: when the dictation should end now.
    pub fn feed(&mut self, level: f32, dt: f64) -> bool {
        if self.done || self.secs <= 0.0 || !level.is_finite() {
            return false;
        }
        let dt = dt.max(0.0);
        // A level of exactly 0 is a stream that is still waking up (or a dead
        // one, which the loop handles): it says nothing about the room.
        let floor = match self.floor {
            Some(f) => f,
            None if level > 0.0 => level,
            None => return false,
        };
        // Drops at once, rises slowly. A reading of exactly 0 is a gap in the
        // stream or a noise gate, not the room: it counts as quiet below, but
        // it never moves the floor, or a fan would read as speech after it.
        let floor = if level <= 0.0 {
            floor
        } else if level < floor {
            level
        } else {
            (floor + FLOOR_RISE_PER_SEC * dt as f32).min(level).min(FLOOR_MAX)
        };
        self.floor = Some(floor);
        if level > floor + SPEECH_MARGIN {
            self.speech_secs += dt;
            self.quiet_secs = 0.0;
            return false;
        }
        // The small slack keeps eight readings of 50 ms counting as 0.4 s.
        if self.speech_secs + 1e-9 < ARM_SPEECH_SECS {
            // Not armed yet: what was heard drains away while it is quiet, so
            // scattered clicks, breaths and key presses never add up to speech.
            self.speech_secs = (self.speech_secs - ARM_DRAIN_PER_SEC * dt).max(0.0);
            return false;
        }
        self.quiet_secs += dt;
        if self.quiet_secs >= self.secs {
            self.done = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f64 = 0.05;

    /// A made-up stream: `(level, seconds)` stretches read every 50 ms, a small
    /// steady wobble on each level. Returns the second at which it said "end"
    /// (counting only the first time) and how many times it said so.
    fn run(secs: f64, stream: &[(f32, f64)]) -> (Option<f64>, usize) {
        let mut d = AutoStop::new(secs);
        let (mut t, mut at, mut count) = (0.0f64, None, 0usize);
        let mut i = 0usize;
        for &(level, len) in stream {
            let n = (len / TICK).round() as usize;
            for _ in 0..n {
                let wobble = if i % 2 == 0 { 0.02 } else { -0.02 };
                i += 1;
                t += TICK;
                if d.feed((level + wobble).clamp(0.0, 1.0), TICK) {
                    count += 1;
                    at.get_or_insert(t);
                }
            }
        }
        (at, count)
    }

    const ROOM: f32 = 0.05;
    const FAN: f32 = 0.30;
    const VOICE: f32 = 0.75;

    #[test]
    fn speech_then_silence_ends_after_the_chosen_time() {
        let (at, _) = run(2.0, &[(ROOM, 1.0), (VOICE, 3.0), (ROOM, 6.0)]);
        let at = at.expect("it should end");
        assert!((at - 6.0).abs() < 0.2, "ended at {at}");
    }

    #[test]
    fn silence_alone_never_ends_it() {
        assert_eq!(run(1.5, &[(ROOM, 120.0)]).0, None);
        assert_eq!(run(1.5, &[(FAN, 120.0)]).0, None);
    }

    #[test]
    fn a_short_noise_is_not_speech() {
        assert_eq!(run(1.5, &[(ROOM, 2.0), (VOICE, 0.1), (ROOM, 30.0)]).0, None);
    }

    #[test]
    fn scattered_noises_do_not_add_up_to_speech() {
        // A click every second while the user thinks: twelve of them, 0.6 s
        // in all, which would count as speech if they were added up.
        let mut stream = vec![(ROOM, 1.0)];
        for _ in 0..12 {
            stream.push((VOICE, 0.05));
            stream.push((ROOM, 0.95));
        }
        stream.push((ROOM, 30.0));
        assert_eq!(run(1.5, &stream).0, None);
    }

    /// Plain readings every 50 ms, with no wobble; true when it said "end".
    fn feed_all(d: &mut AutoStop, level: f32, secs: f64) -> bool {
        let mut ended = false;
        for _ in 0..(secs / TICK).round() as usize {
            ended |= d.feed(level, TICK);
        }
        ended
    }

    #[test]
    fn a_slow_speaker_still_counts_as_speaking() {
        // Words of 0.3 s with half a second between them.
        let mut d = AutoStop::new(2.0);
        feed_all(&mut d, ROOM, 1.0);
        for _ in 0..4 {
            assert!(!feed_all(&mut d, VOICE, 0.3));
            assert!(!feed_all(&mut d, ROOM, 0.5));
        }
        assert!(feed_all(&mut d, ROOM, 2.0));
    }

    #[test]
    fn a_reading_of_zero_does_not_pull_the_floor_under_a_fan() {
        let mut d = AutoStop::new(2.0);
        feed_all(&mut d, FAN, 2.0);
        feed_all(&mut d, VOICE, 3.0);
        assert!(!d.feed(0.0, TICK));
        assert!(feed_all(&mut d, FAN, 2.5));
    }

    #[test]
    fn a_pause_starts_the_count_of_silence_again() {
        let mut d = AutoStop::new(2.0);
        feed_all(&mut d, ROOM, 1.0);
        feed_all(&mut d, VOICE, 2.0);
        assert!(!feed_all(&mut d, ROOM, 1.9));
        d.pause();
        assert!(!feed_all(&mut d, ROOM, 1.9));
        assert!(feed_all(&mut d, ROOM, 0.2));
    }

    #[test]
    fn leading_zero_readings_do_not_make_a_steady_fan_look_like_speech() {
        let mut d = AutoStop::new(2.0);
        assert!(!feed_all(&mut d, 0.0, 1.0));
        assert!(!feed_all(&mut d, FAN, 40.0));
    }

    #[test]
    fn readings_that_are_not_numbers_say_nothing() {
        let mut d = AutoStop::new(2.0);
        feed_all(&mut d, ROOM, 1.0);
        feed_all(&mut d, VOICE, 1.0);
        assert!(!feed_all(&mut d, f32::NAN, 10.0));
        assert!(!feed_all(&mut d, f32::INFINITY, 10.0));
    }

    #[test]
    fn time_never_runs_backwards() {
        let mut d = AutoStop::new(2.0);
        feed_all(&mut d, ROOM, 1.0);
        feed_all(&mut d, VOICE, 2.0);
        assert!(!feed_all(&mut d, ROOM, 1.0));
        assert!(!d.feed(ROOM, -10.0));
        assert!(feed_all(&mut d, ROOM, 1.1));
    }

    #[test]
    fn words_with_short_gaps_between_them_are_speech() {
        let mut stream = vec![(ROOM, 1.0)];
        for _ in 0..4 {
            stream.push((VOICE, 0.25));
            stream.push((ROOM, 0.15));
        }
        stream.push((ROOM, 10.0));
        assert!(run(2.0, &stream).0.is_some());
    }

    #[test]
    fn speech_over_a_steady_fan_still_ends() {
        let (at, _) = run(2.0, &[(FAN, 2.0), (VOICE, 3.0), (FAN, 6.0)]);
        let at = at.expect("the fan must not hold it open");
        assert!((at - 7.0).abs() < 0.2, "ended at {at}");
    }

    #[test]
    fn a_pause_shorter_than_the_chosen_time_does_not_end_it() {
        assert_eq!(run(3.0, &[(ROOM, 1.0), (VOICE, 2.0), (ROOM, 2.5), (VOICE, 2.0)]).0, None);
    }

    #[test]
    fn speech_that_comes_back_starts_the_count_again() {
        // 2 s of silence, 1 s of speech, 2 s of silence: neither stretch is 3 s.
        assert_eq!(run(3.0, &[(ROOM, 1.0), (VOICE, 2.0), (ROOM, 2.0), (VOICE, 1.0), (ROOM, 2.0)]).0, None);
        // Counting again from the second silence: the end comes 3 s after it began.
        let (at, _) = run(3.0, &[(ROOM, 1.0), (VOICE, 2.0), (ROOM, 2.0), (VOICE, 1.0), (ROOM, 5.0)]);
        let at = at.expect("it should end");
        assert!((at - 9.0).abs() < 0.2, "ended at {at}");
    }

    #[test]
    fn it_answers_end_only_once() {
        let (at, count) = run(1.5, &[(ROOM, 1.0), (VOICE, 2.0), (ROOM, 30.0)]);
        assert!(at.is_some());
        assert_eq!(count, 1);
    }

    #[test]
    fn with_zero_seconds_it_never_ends() {
        assert_eq!(run(0.0, &[(ROOM, 1.0), (VOICE, 3.0), (ROOM, 60.0)]).0, None);
    }

    #[test]
    fn a_long_speech_without_a_gap_does_not_turn_into_the_background() {
        assert_eq!(run(1.5, &[(ROOM, 1.0), (VOICE, 90.0)]).0, None);
    }

    #[test]
    fn a_fan_that_gets_louder_becomes_the_background() {
        let (at, _) = run(2.0, &[(ROOM, 1.0), (VOICE, 2.0), (0.45, 40.0)]);
        assert!(at.is_some());
    }

    #[test]
    fn the_first_readings_of_a_stream_that_is_still_waking_up_do_not_fix_the_floor_at_zero() {
        let (at, _) = run(2.0, &[(0.0, 1.0), (FAN, 5.0)]);
        assert_eq!(at, None);
    }
}
