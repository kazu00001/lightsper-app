//! Replay-buffer ring: which rolling segments cover the last N seconds.
//!
//! ffmpeg's segment muxer rewrites `replay_000.ts … replay_<wrap-1>.ts` in a
//! circle. A file's modification time is the moment its last packet was
//! written, so ordering by mtime recovers the ring order even after the
//! names wrapped around. The newest file is the one being written.

#[derive(Debug, Clone, PartialEq)]
pub struct SegFile {
    pub name: String,
    /// Last write time, ms.
    pub mtime_ms: i64,
    pub size: u64,
}

/// Segments to concatenate (oldest first) so the result covers at least
/// `want_ms` before `now_ms` when that much is buffered.
///
/// - Empty files and files older than the ring could hold (left over from a
///   previous run) are ignored.
/// - Each finished segment lasts `seg_ms`; the newest (in progress) lasts
///   `now - previous mtime`.
pub fn select(files: &[SegFile], now_ms: i64, seg_ms: i64, want_ms: i64) -> Vec<String> {
    let stale_before = now_ms - want_ms - 2 * seg_ms;
    let mut live: Vec<&SegFile> = files
        .iter()
        .filter(|f| f.size > 0 && f.mtime_ms >= stale_before)
        .collect();
    live.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms));
    let mut picked = Vec::new();
    let mut covered = 0i64;
    for (i, f) in live.iter().enumerate() {
        picked.push(f.name.clone());
        covered += if i == 0 {
            // In progress: from the previous segment's end until now.
            live.get(1)
                .map(|p| (now_ms - p.mtime_ms).clamp(0, seg_ms))
                .unwrap_or(seg_ms)
        } else {
            seg_ms
        };
        if covered >= want_ms {
            break;
        }
    }
    picked.reverse();
    picked
}

/// Number of ring slots for a buffer of `duration_secs` (+2 slots of slack:
/// the one being written and the one being read while saving).
pub fn wrap_for(duration_secs: u32, seg_secs: u32) -> u32 {
    duration_secs.div_ceil(seg_secs.max(1)) + 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(name: &str, mtime_ms: i64) -> SegFile {
        SegFile {
            name: name.into(),
            mtime_ms,
            size: 1000,
        }
    }

    #[test]
    fn picks_newest_segments_in_ring_order_after_wrap() {
        // wrap=5: 3 and 4 are old laps, 0..2 are the newest after wrapping.
        let files = [
            f("r3", 6_000),
            f("r4", 8_000),
            f("r0", 10_000),
            f("r1", 12_000),
            f("r2", 13_000),
        ];
        // now=13_000: r2 is in progress (1 s), r1, r0 finished (2 s each).
        assert_eq!(select(&files, 13_000, 2_000, 4_000), vec!["r0", "r1", "r2"]);
    }

    #[test]
    fn returns_everything_buffered_when_less_than_wanted() {
        let files = [f("r0", 2_000), f("r1", 3_000)];
        assert_eq!(select(&files, 3_000, 2_000, 30_000), vec!["r0", "r1"]);
    }

    #[test]
    fn ignores_empty_and_stale_files() {
        let mut empty = f("r9", 9_900);
        empty.size = 0;
        let files = [f("old", 1_000), f("r0", 8_000), f("r1", 10_000), empty];
        // Stale: older than now - want - 2 segments.
        assert_eq!(select(&files, 10_000, 2_000, 4_000), vec!["r0", "r1"]);
    }

    #[test]
    fn nothing_buffered() {
        assert!(select(&[], 10_000, 2_000, 4_000).is_empty());
    }

    #[test]
    fn wrap_covers_duration_plus_slack() {
        assert_eq!(wrap_for(30, 2), 17);
        assert_eq!(wrap_for(5, 2), 5);
        assert_eq!(wrap_for(600, 2), 302);
    }
}
