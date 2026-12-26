//! Small pure rules: double Escape, silence padding, area geometry.

use std::time::{Duration, Instant};

use crate::platform::Rect;

// ------------------------------------------------------------- escape ----

/// Two Escape presses within this window stop the recording.
pub const ESC_WINDOW_MS: u64 = 700;

/// "Escape necesita dos pulsaciones seguidas": a held key (auto-repeat) is
/// one press; a second press needs a release in between.
#[derive(Debug, Default)]
pub struct EscDetector {
    held: bool,
    armed_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscOutcome {
    Ignored,
    Armed,
    Stop,
}

impl EscDetector {
    pub fn key(&mut self, down: bool, now_ms: u64) -> EscOutcome {
        if !down {
            self.held = false;
            return EscOutcome::Ignored;
        }
        if self.held {
            return EscOutcome::Ignored;
        }
        self.held = true;
        if self.armed(now_ms) {
            self.armed_at = None;
            EscOutcome::Stop
        } else {
            self.armed_at = Some(now_ms);
            EscOutcome::Armed
        }
    }

    /// Still armed at `now_ms`?
    pub fn armed(&self, now_ms: u64) -> bool {
        self.armed_at
            .map(|t| now_ms.saturating_sub(t) <= ESC_WINDOW_MS)
            .unwrap_or(false)
    }
}

// ------------------------------------------------------- audio track ----

/// Longest hole filled with silence. A bigger one (hours of sleep) is skipped:
/// it would take ffmpeg minutes to encode.
pub const MAX_PAD_GAP_MS: u64 = 10 * 60_000;
/// Silence is written in chunks of at most this long.
pub const PAD_CHUNK_MS: u64 = 100;
/// A buffer captured this long after the end of the track leaves a hole; less
/// than that is the jitter of the capture stamps.
const HOLE_MS: u64 = 60;
/// A buffer captured this long before the end of the track repeats time that
/// already went by as silence (or a device clock that runs fast).
const OVERLAP_MS: u64 = 120;
/// Room left for a late buffer when a quiet device is filled with silence.
const KEEP_MS: u64 = 20;

/// Where captured sound goes on the audio track, whose first sample is the
/// video's time zero.
///
/// WASAPI loopback delivers nothing while no app plays sound, a microphone can
/// stall, and capture starts before the video does. So each buffer is placed
/// by the moment it was captured: what came before the video is dropped, a
/// hole becomes silence, and one that arrives after its place was filled only
/// adds what is new. The track never drifts from the video.
#[derive(Debug)]
pub struct Timeline {
    origin: Instant,
    rate: u64,
    /// End of the track, in frames from the origin.
    at: u64,
}

/// What to write for one buffer: silence, then the buffer without its first
/// `skip` frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub silence: u64,
    pub skip: u64,
}

impl Timeline {
    pub fn new(origin: Instant, rate: u32) -> Timeline {
        Timeline { origin, rate: rate.max(1) as u64, at: 0 }
    }

    fn ms(&self, ms: u64) -> i64 {
        (ms * self.rate / 1000) as i64
    }

    /// `t` in frames from the origin (negative before it).
    fn frames(&self, t: Instant) -> i64 {
        let count = |d: Duration| (d.as_nanos() * self.rate as u128 / 1_000_000_000) as i64;
        match t.checked_duration_since(self.origin) {
            Some(d) => count(d),
            None => -count(self.origin.duration_since(t)),
        }
    }

    /// Move the end past a hole; returns how much of it to write as silence.
    fn fill(&mut self, gap: i64) -> u64 {
        let gap = gap.max(0) as u64;
        self.at += gap;
        if gap > self.ms(MAX_PAD_GAP_MS) as u64 {
            log::warn!("recording audio: hole of {} s skipped (sleep?)", gap / self.rate);
            return 0;
        }
        gap
    }

    /// A buffer of `len` frames whose first one was captured at `start`.
    pub fn place(&mut self, start: Instant, len: u64) -> Place {
        // Above 0: a hole before it. Below: it overlaps the track.
        let off = self.frames(start) - self.at as i64;
        // The very first buffer sets the track: exact, no jitter allowed.
        let (hole, overlap) = if self.at == 0 { (0, 0) } else { (self.ms(HOLE_MS), self.ms(OVERLAP_MS)) };
        let mut p = Place::default();
        if off > hole {
            p.silence = self.fill(off);
        } else if off < -overlap {
            p.skip = len.min(off.unsigned_abs());
        }
        self.at += len - p.skip;
        p
    }

    /// Nothing arrived for a while: silence to write once the track is more
    /// than `slack_ms` behind the clock.
    pub fn idle(&mut self, now: Instant, slack_ms: u64) -> u64 {
        let behind = self.frames(now) - self.at as i64;
        if behind <= self.ms(slack_ms) {
            return 0;
        }
        self.fill(behind - self.ms(KEEP_MS))
    }

    /// Length of the track minus the time since the origin (ms).
    pub fn drift_ms(&self, now: Instant) -> i64 {
        (self.at as i64 - self.frames(now)) * 1000 / self.rate as i64
    }
}

/// Split `total` frames into chunks of at most `chunk_ms`.
pub fn chunk_frames(total: u64, rate: u32, chunk_ms: u64) -> Vec<u64> {
    let max = (rate as u64 * chunk_ms / 1000).max(1);
    let mut v = Vec::with_capacity((total / max + 1) as usize);
    let mut left = total;
    while left > 0 {
        let n = left.min(max);
        v.push(n);
        left -= n;
    }
    v
}

// ----------------------------------------------------------- geometry ----

/// Smallest recordable area (physical px).
pub const MIN_AREA: i32 = 64;

/// Keep the area inside its monitor, at least `MIN_AREA`, even-sized.
pub fn clamp_area(r: Rect, monitor: Rect) -> Rect {
    let w = r.w.clamp(MIN_AREA.min(monitor.w), monitor.w);
    let h = r.h.clamp(MIN_AREA.min(monitor.h), monitor.h);
    let x = r.x.clamp(monitor.x, monitor.right() - w);
    let y = r.y.clamp(monitor.y, monitor.bottom() - h);
    Rect::new(x, y, w, h).even()
}

/// Where the recording bar goes: centered below the area, else above it,
/// else inside the bottom edge. Always inside the monitor work area.
pub fn place_bar(area: Rect, work: Rect, bar: (i32, i32), gap: i32) -> (i32, i32) {
    let (bw, bh) = bar;
    let x = (area.x + area.w / 2 - bw / 2)
        .clamp(work.x + gap, (work.right() - bw - gap).max(work.x + gap));
    let below = area.bottom() + gap;
    let above = area.y - gap - bh;
    let y = if below + bh <= work.bottom() {
        below
    } else if above >= work.y {
        above
    } else {
        area.bottom().min(work.bottom()) - gap - bh
    };
    (x, y)
}

/// Where a bar on screen goes when its content changes size: its left edge
/// and top stay put, so the tools unfold to the right and nothing under the
/// cursor moves (kept whole on its monitor, physical px).
pub fn resize_bar(current: Rect, bar: (i32, i32), monitor: Rect) -> (i32, i32) {
    drag_bar((current.x, current.y), (0, 0), (0, 0), bar, monitor)
}

/// Where a dragged bar goes: its top-left at the start of the drag moved by
/// the cursor's travel, kept whole on its monitor (physical px; the monitor
/// may start at negative coordinates).
pub fn drag_bar(origin: (i32, i32), from: (i32, i32), to: (i32, i32), bar: (i32, i32), monitor: Rect) -> (i32, i32) {
    let x = origin.0 + to.0 - from.0;
    let y = origin.1 + to.1 - from.1;
    (
        x.clamp(monitor.x, (monitor.right() - bar.0).max(monitor.x)),
        y.clamp(monitor.y, (monitor.bottom() - bar.1).max(monitor.y)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_escape_stops() {
        let mut d = EscDetector::default();
        assert_eq!(d.key(true, 1000), EscOutcome::Armed);
        assert!(d.armed(1100));
        assert_eq!(d.key(false, 1050), EscOutcome::Ignored);
        assert_eq!(d.key(true, 1300), EscOutcome::Stop);
        assert!(!d.armed(1301));
    }

    #[test]
    fn auto_repeat_is_one_press() {
        let mut d = EscDetector::default();
        assert_eq!(d.key(true, 1000), EscOutcome::Armed);
        assert_eq!(d.key(true, 1030), EscOutcome::Ignored);
        assert_eq!(d.key(true, 1060), EscOutcome::Ignored);
    }

    #[test]
    fn slow_second_press_rearms() {
        let mut d = EscDetector::default();
        d.key(true, 1000);
        d.key(false, 1100);
        assert!(!d.armed(1000 + ESC_WINDOW_MS + 1));
        assert_eq!(d.key(true, 1000 + ESC_WINDOW_MS + 1), EscOutcome::Armed);
    }

    /// A 48 kHz track that starts now, and a moment `ms` from its start.
    fn track() -> (Timeline, impl Fn(i64) -> Instant) {
        // Away from the clock's own zero, so moments before the start exist.
        let origin = Instant::now() + Duration::from_secs(3600);
        let at = move |ms: i64| {
            let d = Duration::from_millis(ms.unsigned_abs());
            if ms < 0 { origin - d } else { origin + d }
        };
        (Timeline::new(origin, 48_000), at)
    }

    fn silence(n: u64) -> Place {
        Place { silence: n, skip: 0 }
    }

    fn skip(n: u64) -> Place {
        Place { silence: 0, skip: n }
    }

    #[test]
    fn sound_from_before_the_video_is_dropped_to_the_sample() {
        let (mut t, at) = track();
        assert_eq!(t.place(at(-30), 480), skip(480));
        assert_eq!(t.place(at(-4), 480), skip(192), "the 6 ms that belong to the video stay");
        assert_eq!(t.place(at(6), 480), Place::default());
        assert_eq!(t.drift_ms(at(16)), 0);
    }

    #[test]
    fn a_microphone_that_opened_late_starts_at_its_own_moment() {
        let (mut t, at) = track();
        assert_eq!(t.place(at(250), 480), silence(12_000));
        assert_eq!(t.place(at(260), 480), Place::default());
    }

    #[test]
    fn stamps_that_jitter_do_not_cut_the_sound() {
        let (mut t, at) = track();
        t.place(at(0), 480);
        for (i, jitter) in [8, -9, 30, -40, 0].into_iter().enumerate() {
            assert_eq!(t.place(at(10 + 10 * i as i64 + jitter), 480), Place::default());
        }
    }

    #[test]
    fn a_hole_becomes_silence() {
        let (mut t, at) = track();
        t.place(at(0), 480);
        assert_eq!(t.place(at(1010), 480), silence(48_000));
        assert_eq!(t.drift_ms(at(1020)), 0);
    }

    /// Bluetooth microphones stall and then deliver everything at once: what
    /// was filled with silence meanwhile must not push the rest later.
    #[test]
    fn a_burst_after_a_stall_does_not_delay_what_follows() {
        let (mut t, at) = track();
        t.place(at(0), 480);
        assert_eq!(t.idle(at(200), 250), 0, "it may still come");
        assert_eq!(t.idle(at(510), 250), 48 * 480);
        // 490 ms on the track: buffers from before that are already covered.
        assert_eq!(t.place(at(10), 4800), skip(4800));
        assert_eq!(t.place(at(110), 48 * 390), skip(48 * 380));
        assert_eq!(t.place(at(500), 480), Place::default());
        assert_eq!(t.drift_ms(at(510)), 0);
    }

    #[test]
    fn a_quiet_device_is_filled_close_to_the_clock() {
        let (mut t, at) = track();
        assert_eq!(t.idle(at(40), 60), 0);
        assert_eq!(t.idle(at(1000), 60), 48_000 - 960);
        assert_eq!(t.idle(at(1010), 60), 0);
    }

    #[test]
    fn minutes_away_are_silence_and_hours_are_skipped() {
        let (mut t, at) = track();
        t.place(at(0), 480);
        assert_eq!(t.place(at(5 * 60_000), 480).silence, 48 * (5 * 60_000 - 10));
        assert_eq!(t.place(at(2 * 3_600_000), 480), Place::default());
        // The clock goes on from there: nothing is filled later either.
        assert_eq!(t.idle(at(2 * 3_600_000 + 20), 60), 0);
    }

    #[test]
    fn padding_is_chunked_to_100_ms() {
        let c = chunk_frames(12_000, 48_000, PAD_CHUNK_MS);
        assert_eq!(c, vec![4800, 4800, 2400]);
        assert_eq!(c.iter().sum::<u64>(), 12_000);
        assert!(chunk_frames(0, 48_000, PAD_CHUNK_MS).is_empty());
    }

    #[test]
    fn area_is_clamped_even_and_inside() {
        let mon = Rect::new(1920, 0, 2560, 1440);
        assert_eq!(
            clamp_area(Rect::new(2000, 100, 801, 451), mon),
            Rect::new(2000, 100, 800, 450)
        );
        assert_eq!(
            clamp_area(Rect::new(4400, 1400, 300, 300), mon),
            Rect::new(4180, 1140, 300, 300)
        );
        assert_eq!(
            clamp_area(Rect::new(1800, -20, 10, 10), mon),
            Rect::new(1920, 0, 64, 64)
        );
        assert_eq!(clamp_area(Rect::new(0, 0, 9999, 9999), mon), mon);
    }

    #[test]
    fn bar_goes_below_then_above_then_inside() {
        let work = Rect::new(0, 0, 1920, 1040);
        assert_eq!(
            place_bar(Rect::new(100, 100, 800, 400), work, (300, 50), 10),
            (350, 510)
        );
        assert_eq!(
            place_bar(Rect::new(100, 600, 800, 420), work, (300, 50), 10),
            (350, 540)
        );
        assert_eq!(
            place_bar(Rect::new(0, 0, 1920, 1080), work, (300, 50), 10),
            (810, 980)
        );
        // Clamped horizontally.
        assert_eq!(
            place_bar(Rect::new(1800, 100, 100, 100), work, (300, 50), 10).0,
            1610
        );
    }

    // The second monitor in the report sits left of and below the primary.
    const LEFT: Rect = Rect { x: -1920, y: 237, w: 1920, h: 1080 };

    #[test]
    fn a_dragged_bar_follows_the_cursor_on_a_negative_origin_monitor() {
        assert_eq!(drag_bar((-1200, 1200), (-1100, 1210), (-1500, 800), (300, 50), LEFT), (-1600, 790));
    }

    #[test]
    fn a_dragged_bar_stays_on_its_monitor() {
        assert_eq!(drag_bar((-1200, 1200), (-1100, 1210), (-5000, 9000), (300, 50), LEFT), (-1920, 237 + 1080 - 50));
        assert_eq!(drag_bar((-1200, 1200), (-1100, 1210), (4000, -500), (300, 50), LEFT), (-300, 237));
    }

    #[test]
    fn a_growing_bar_keeps_its_left_edge() {
        // The tools unfold to the right: the bar's left edge and top stay put.
        assert_eq!(resize_bar(Rect::new(-1500, 1100, 400, 60), (640, 60), LEFT), (-1500, 1100));
        // Folding back returns to the same place.
        assert_eq!(resize_bar(Rect::new(-1500, 1100, 640, 60), (400, 60), LEFT), (-1500, 1100));
    }

    #[test]
    fn a_growing_bar_near_the_edge_stays_on_its_monitor() {
        assert_eq!(resize_bar(Rect::new(-500, 1100, 400, 60), (640, 60), LEFT), (-640, 1100));
    }
}
