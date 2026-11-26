//! Pure helpers of the capture module (no windows, no I/O): frame paths,
//! crops, BMP encoding of a sub-rectangle and file names.

use std::path::{Path, PathBuf};

use crate::platform::{Bitmap, Rect};

/// `frame/<index>?gen=<n>` → `(index, gen)`.
pub fn parse_frame_path(path: &str) -> Option<(usize, u64)> {
    let rest = path.strip_prefix("frame/")?;
    let (index, query) = rest.split_once('?')?;
    let index = index.parse().ok()?;
    let gen = query.split('&').find_map(|kv| kv.strip_prefix("gen="))?.parse().ok()?;
    Some((index, gen))
}

/// `r` in virtual-desktop px → px inside a bitmap whose top-left is `origin`.
pub fn relative_to(r: Rect, origin: Rect) -> Rect {
    Rect::new(r.x - origin.x, r.y - origin.y, r.w, r.h)
}

/// Selection `sel` (px relative to a view) → px in the session bitmap,
/// clamped to the view's source rect. `None` when empty.
pub fn sel_to_src(view_src: Rect, sel: Rect) -> Option<Rect> {
    if sel.w <= 0 || sel.h <= 0 {
        return None;
    }
    Rect::new(view_src.x + sel.x, view_src.y + sel.y, sel.w, sel.h).intersect(&view_src)
}

/// Top-down 32-bit BMP of a sub-rectangle, written in one pass (no
/// intermediate crop buffer).
pub fn bmp_crop(bmp: &Bitmap, r: Rect) -> Vec<u8> {
    let full = Rect::new(0, 0, bmp.w as i32, bmp.h as i32);
    let r = r.intersect(&full).unwrap_or_default();
    let (w, h) = (r.w as usize, r.h as usize);
    // Header only: the shared encoder copies at most the pixels it is given.
    let mut out = crate::platform::bmp_from_bgra(w as u32, h as u32, &[]);
    out.reserve_exact(w * h * 4);
    let stride = bmp.w as usize * 4;
    for row in r.y as usize..r.y as usize + h {
        let start = row * stride + r.x as usize * 4;
        out.extend_from_slice(&bmp.bgra[start..start + w * 4]);
    }
    out
}

pub fn default_file_name(stamp: &str) -> String {
    format!("Captura {stamp}.png")
}

/// "foto.jpg" → "foto editada.png".
pub fn edited_file_name(original: &Path) -> String {
    let stem = original.file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty());
    format!("{} editada.png", stem.unwrap_or_else(|| "Imagen".into()))
}

/// `dir/name`, or `dir/name (2).ext`, `(3)`… when taken.
pub fn unique_path(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|c| !exists(c)).unwrap_or(first)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFmt {
    Png,
    Jpeg,
}

/// Format from the extension the user typed; adds `.png` when missing.
pub fn output_format(path: &Path) -> (PathBuf, ImageFmt) {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("jpg") | Some("jpeg") => (path.to_path_buf(), ImageFmt::Jpeg),
        Some("png") => (path.to_path_buf(), ImageFmt::Png),
        _ => {
            let mut s = path.as_os_str().to_os_string();
            s.push(".png");
            (PathBuf::from(s), ImageFmt::Png)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frame_paths() {
        assert_eq!(parse_frame_path("frame/1?gen=5"), Some((1, 5)));
        assert_eq!(parse_frame_path("frame/0?x=1&gen=12"), Some((0, 12)));
        assert_eq!(parse_frame_path("frame/0"), None);
        assert_eq!(parse_frame_path("frame/a?gen=1"), None);
        assert_eq!(parse_frame_path("thumb/1?gen=1"), None);
    }

    #[test]
    fn maps_monitors_into_the_virtual_bitmap() {
        // Secondary monitor on the left: the virtual desktop starts at x = -1920.
        let origin = Rect::new(-1920, 0, 3840, 1080);
        assert_eq!(relative_to(Rect::new(0, 0, 1920, 1080), origin), Rect::new(1920, 0, 1920, 1080));
        assert_eq!(relative_to(Rect::new(-1920, 0, 1920, 1080), origin), Rect::new(0, 0, 1920, 1080));
    }

    #[test]
    fn clamps_selections_to_their_view() {
        let view = Rect::new(1920, 0, 1920, 1080);
        assert_eq!(sel_to_src(view, Rect::new(10, 20, 100, 50)), Some(Rect::new(1930, 20, 100, 50)));
        assert_eq!(sel_to_src(view, Rect::new(1900, 1000, 100, 200)), Some(Rect::new(3820, 1000, 20, 80)));
        assert_eq!(sel_to_src(view, Rect::new(-50, -50, 40, 40)), None);
        assert_eq!(sel_to_src(view, Rect::new(5, 5, 0, 10)), None);
    }

    #[test]
    fn bmp_crop_matches_crop_then_encode() {
        let bmp = Bitmap { w: 4, h: 3, bgra: (0..48).collect() };
        let r = Rect::new(1, 1, 2, 2);
        let c = bmp.crop(1, 1, 2, 2);
        assert_eq!(bmp_crop(&bmp, r), c.encode_bmp());
        // Out-of-bounds rects are clamped.
        let edge = bmp_crop(&bmp, Rect::new(3, 2, 5, 5));
        assert_eq!(edge, bmp.crop(3, 2, 1, 1).encode_bmp());
    }

    #[test]
    fn file_names() {
        assert_eq!(default_file_name("2026-11-26 16.05.33"), "Captura 2026-11-26 16.05.33.png");
        assert_eq!(edited_file_name(Path::new("C:/x/foto.jpg")), "foto editada.png");
        assert_eq!(edited_file_name(Path::new("")), "Imagen editada.png");
    }

    #[test]
    fn unique_paths_add_a_counter() {
        let dir = Path::new("C:/caps");
        let taken = [dir.join("a.png"), dir.join("a (2).png")];
        let p = unique_path(dir, "a.png", |p| taken.iter().any(|t| t == p));
        assert_eq!(p, dir.join("a (3).png"));
        assert_eq!(unique_path(dir, "b.png", |_| false), dir.join("b.png"));
    }

    #[test]
    fn output_format_by_extension() {
        assert_eq!(output_format(Path::new("x/a.JPG")), (PathBuf::from("x/a.JPG"), ImageFmt::Jpeg));
        assert_eq!(output_format(Path::new("x/a.jpeg")).1, ImageFmt::Jpeg);
        assert_eq!(output_format(Path::new("x/a.png")), (PathBuf::from("x/a.png"), ImageFmt::Png));
        assert_eq!(output_format(Path::new("x/Captura 1")), (PathBuf::from("x/Captura 1.png"), ImageFmt::Png));
    }
}
