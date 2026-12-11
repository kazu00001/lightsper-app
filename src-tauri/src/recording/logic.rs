//! Small pure rules: double Escape, silence padding, area geometry.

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

// ------------------------------------------------------- silence pad ----

/// Frames of silence to write so the audio stream keeps up with the clock.
///
/// WASAPI loopback delivers nothing while no app plays sound, and a mic can
/// stall; without padding the audio track would be shorter than the video
/// and drift. We pad only when more than `slack_ms` behind and fill up to
/// `keep_ms` behind the clock, leaving room for late device buffers.
pub fn silence_frames(
    written_frames: u64,
    elapsed_ms: u64,
    rate: u32,
    slack_ms: u64,
    keep_ms: u64,
) -> u64 {
    let rate = rate as u64;
    let expected = elapsed_ms * rate / 1000;
    let slack = slack_ms * rate / 1000;
    let keep = keep_ms * rate / 1000;
    if written_frames + slack >= expected {
        return 0;
    }
    expected.saturating_sub(keep).saturating_sub(written_frames)
}

/// Longest silence gap we pad for. A bigger gap (system sleep, a device that
/// vanished) is skipped instead: padding hours of silence would allocate GBs.
pub const MAX_PAD_GAP_MS: u64 = 5_000;
/// Silence is written in chunks of at most this long.
pub const PAD_CHUNK_MS: u64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pad {
    None,
    /// Write this many frames of silence.
    Fill(u64),
    /// Gap too big: move the clock anchor forward by this many frames.
    Reset(u64),
}

/// [`silence_frames`] with the gap limit applied.
pub fn plan_padding(
    written_frames: u64,
    elapsed_ms: u64,
    rate: u32,
    slack_ms: u64,
    keep_ms: u64,
    max_gap_ms: u64,
) -> Pad {
    let n = silence_frames(written_frames, elapsed_ms, rate, slack_ms, keep_ms);
    if n == 0 {
        Pad::None
    } else if n * 1000 / rate.max(1) as u64 > max_gap_ms {
        Pad::Reset(n)
    } else {
        Pad::Fill(n)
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

    #[test]
    fn pads_only_when_behind() {
        // 1 s elapsed at 48 kHz, nothing written: fill to 20 ms behind.
        assert_eq!(silence_frames(0, 1000, 48_000, 60, 20), 48_000 - 960);
        // 30 ms behind: within slack, no padding.
        assert_eq!(silence_frames(48_000 - 1440, 1000, 48_000, 60, 20), 0);
        // Ahead of the clock: never negative.
        assert_eq!(silence_frames(60_000, 1000, 48_000, 60, 20), 0);
    }

    #[test]
    fn small_gaps_are_filled_big_ones_reset() {
        // 1 s behind: fill.
        assert_eq!(
            plan_padding(0, 1000, 48_000, 60, 20, MAX_PAD_GAP_MS),
            Pad::Fill(48_000 - 960)
        );
        // Two hours asleep: skip, never pad.
        let two_h = 2 * 3600 * 1000;
        assert!(matches!(
            plan_padding(0, two_h, 48_000, 60, 20, MAX_PAD_GAP_MS),
            Pad::Reset(n) if n > 48_000 * 7000
        ));
        assert_eq!(plan_padding(48_000, 1000, 48_000, 60, 20, MAX_PAD_GAP_MS), Pad::None);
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
