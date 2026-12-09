//! Crash-recovery manifest. Every recording works in
//! `recordings/<id>/` with `manifest.json` + `seg_000.mp4`, `seg_001.mp4`…
//! (fragmented MP4, playable up to the last finished fragment). A clean stop
//! deletes the folder; anything left at the next start is a pending video.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "manifest.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub created_at: i64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Segment file names, in order.
    pub segments: Vec<String>,
}

/// File name of segment `index` inside the work folder.
pub fn segment_name(index: u32) -> String {
    format!("seg_{index:03}.mp4")
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingVideo {
    pub id: String,
    pub created_at: i64,
    pub segments: usize,
    pub size_bytes: u64,
}

impl Manifest {
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        // Write-then-rename so a crash never leaves a half-written manifest.
        let tmp = dir.join("manifest.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, dir.join(FILE))
    }

    pub fn load(dir: &Path) -> Option<Manifest> {
        serde_json::from_slice(&std::fs::read(dir.join(FILE)).ok()?).ok()
    }

    /// Record a segment once it produced its first frame. A segment that was
    /// started but never got a frame holds only an MP4 header and would break
    /// the join in crash recovery, so it must not be listed. Idempotent.
    pub fn note_started(&mut self, name: String) -> bool {
        if self.segments.contains(&name) {
            return false;
        }
        self.segments.push(name);
        true
    }

    /// Existing, non-empty segment files in order.
    pub fn existing_segments(&self, dir: &Path) -> Vec<PathBuf> {
        self.segments
            .iter()
            .map(|s| dir.join(s))
            .filter(|p| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false))
            .collect()
    }
}

/// Recoverable recordings under `root`, newest first. `active` is skipped.
pub fn pending(root: &Path, active: Option<&str>) -> Vec<PendingVideo> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<PendingVideo> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let dir = e.path();
            let m = Manifest::load(&dir)?;
            if Some(m.id.as_str()) == active {
                return None;
            }
            let segs = m.existing_segments(&dir);
            if segs.is_empty() {
                return None;
            }
            let size_bytes = segs
                .iter()
                .filter_map(|p| std::fs::metadata(p).ok())
                .map(|m| m.len())
                .sum();
            Some(PendingVideo {
                id: m.id,
                created_at: m.created_at,
                segments: segs.len(),
                size_bytes,
            })
        })
        .collect();
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ct-manifest-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn m(id: &str, at: i64, segs: &[&str]) -> Manifest {
        Manifest {
            id: id.into(),
            created_at: at,
            width: 1280,
            height: 720,
            fps: 30,
            segments: segs.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn round_trip() {
        let d = tmp("rt");
        let a = m("a", 5, &["seg_000.mp4", "seg_001.mp4"]);
        a.save(&d).unwrap();
        assert_eq!(Manifest::load(&d), Some(a));
        assert_eq!(Manifest::load(&d.join("nope")), None);
    }

    #[test]
    fn pending_lists_recoverable_folders_newest_first() {
        let root = tmp("pending");
        for (id, at, data) in [
            ("old", 1, 10usize),
            ("new", 2, 20),
            ("active", 3, 5),
            ("empty", 4, 0),
        ] {
            let d = root.join(id);
            std::fs::create_dir_all(&d).unwrap();
            m(id, at, &["seg_000.mp4"]).save(&d).unwrap();
            std::fs::write(d.join("seg_000.mp4"), vec![0u8; data]).unwrap();
        }
        std::fs::create_dir_all(root.join("garbage")).unwrap();
        let p = pending(&root, Some("active"));
        let ids: Vec<_> = p.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, vec!["new", "old"]);
        assert_eq!(
            p[0],
            PendingVideo {
                id: "new".into(),
                created_at: 2,
                segments: 1,
                size_bytes: 20
            }
        );
    }

    #[test]
    fn only_segments_with_a_frame_are_listed() {
        let mut man = m("x", 1, &[]);
        assert!(man.note_started(segment_name(0)));
        assert!(!man.note_started(segment_name(0)));
        // seg_001 never produced a frame: never noted, never recovered.
        assert!(man.note_started(segment_name(2)));
        assert_eq!(man.segments, vec!["seg_000.mp4", "seg_002.mp4"]);
    }

    #[test]
    fn existing_segments_skips_missing_and_empty() {
        let d = tmp("segs");
        std::fs::write(d.join("seg_000.mp4"), b"x").unwrap();
        std::fs::write(d.join("seg_002.mp4"), b"").unwrap();
        let man = m("x", 1, &["seg_000.mp4", "seg_001.mp4", "seg_002.mp4"]);
        assert_eq!(man.existing_segments(&d), vec![d.join("seg_000.mp4")]);
    }
}
