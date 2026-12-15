//! Pure helpers of the capture module (no windows, no I/O): frame paths,
//! crops, BMP encoding of a sub-rectangle and file names.

use std::path::{Path, PathBuf};

use crate::platform::{Bitmap, MonitorInfo, Rect};

/// Largest image the editor opens (pixels). A 50 MP photo needs ~1 GB at peak.
pub const MAX_EDITOR_PIXELS: u64 = 40_000_000;

/// Spanish error for an image too big for the editor, `None` when it fits.
pub fn editor_size_error(w: u32, h: u32) -> Option<String> {
    let px = w as u64 * h as u64;
    if px <= MAX_EDITOR_PIXELS {
        return None;
    }
    Some(format!(
        "La imagen es demasiado grande para editarla ({} megapíxeles; el máximo es {}). Abrila con otra app o achicala antes.",
        (px + 999_999) / 1_000_000,
        MAX_EDITOR_PIXELS / 1_000_000
    ))
}

/// Did the set of monitors change in a way overlays care about (position,
/// size, DPI, primary)? Friendly names are ignored.
pub fn monitors_changed(old: &[MonitorInfo], new: &[MonitorInfo]) -> bool {
    old.len() != new.len()
        || old.iter().zip(new).any(|(a, b)| {
            a.index != b.index || a.rect != b.rect || a.primary != b.primary || a.scale.to_bits() != b.scale.to_bits()
        })
}

/// Overlay indices that existed in `old` and have no monitor in `new`.
pub fn gone_monitors(old: &[MonitorInfo], new: &[MonitorInfo]) -> Vec<usize> {
    old.iter().map(|m| m.index).filter(|i| !new.iter().any(|m| m.index == *i)).collect()
}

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

/// One view of the frozen screen as a fast PNG. The overlay paints it far
/// sooner than the BMP: a 3440x1440 view is ~19 MB as BMP and has to cross
/// into the webview before it can be decoded, while the PNG is a tenth of
/// that and takes ~17 ms to encode. Lossless and opaque, so the pixels the
/// page flattens annotations onto are the captured ones.
pub fn frame_png(bmp: &Bitmap, r: Rect) -> anyhow::Result<Vec<u8>> {
    let full = Rect::new(0, 0, bmp.w as i32, bmp.h as i32);
    let r = r.intersect(&full).unwrap_or_default();
    bmp.crop(r.x, r.y, r.w, r.h).encode_png()
}

/// Paint `rects` (px inside `bmp`, clamped to it) opaque white.
pub fn blank_rects(bmp: &mut Bitmap, rects: &[Rect]) {
    let full = Rect::new(0, 0, bmp.w as i32, bmp.h as i32);
    let stride = bmp.w as usize * 4;
    for r in rects.iter().filter_map(|r| r.intersect(&full)) {
        for row in r.y as usize..(r.y + r.h) as usize {
            let start = row * stride + r.x as usize * 4;
            bmp.bgra[start..start + r.w as usize * 4].fill(255);
        }
    }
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

    fn mon(index: usize, x: i32, w: i32) -> MonitorInfo {
        MonitorInfo {
            id: format!("\\\\.\\DISPLAY{}", index + 1),
            name: format!("Pantalla {}", index + 1),
            rect: Rect::new(x, 0, w, 1080),
            work: Rect::new(x, 0, w, 1040),
            scale: 1.0,
            primary: index == 0,
            index,
        }
    }

    #[test]
    fn detects_monitor_changes_by_rect_not_by_total_size() {
        let a = vec![mon(0, 0, 1920), mon(1, 1920, 1920)];
        assert!(!monitors_changed(&a, &a.clone()));
        // Same virtual desktop (3840x1080), but the monitors were re-arranged.
        let b = vec![mon(0, 0, 1280), mon(1, 1280, 2560)];
        assert!(monitors_changed(&a, &b));
        // A monitor unplugged / plugged.
        assert!(monitors_changed(&a, &a[..1]));
        assert!(monitors_changed(&a[..1], &a));
        // Only the friendly name differs: not a change.
        let mut renamed = a.clone();
        renamed[1].name = "DELL U2720Q".into();
        assert!(!monitors_changed(&a, &renamed));
        // DPI change counts.
        let mut dpi = a.clone();
        dpi[1].scale = 1.5;
        assert!(monitors_changed(&a, &dpi));
    }

    #[test]
    fn lists_that_differ_only_in_names_are_unchanged() {
        // The stored list has friendly names; the geometry-only list has the
        // "Pantalla N" fallbacks.
        let mut stored = vec![mon(0, 0, 1920), mon(1, 1920, 1920)];
        stored[0].name = "DELL U2720Q".into();
        stored[1].name = "LG 27GL850".into();
        let mut geometry = stored.clone();
        geometry[0].name = "Pantalla 1".into();
        geometry[1].name = "Pantalla 2".into();
        assert!(!monitors_changed(&stored, &geometry));
    }

    #[test]
    fn finds_overlays_of_unplugged_monitors() {
        let a = vec![mon(0, 0, 1920), mon(1, 1920, 1920), mon(2, 3840, 1920)];
        assert_eq!(gone_monitors(&a, &a[..1]), vec![1, 2]);
        assert!(gone_monitors(&a[..1], &a).is_empty());
        assert!(gone_monitors(&a, &a).is_empty());
    }

    #[test]
    fn editor_refuses_huge_images_with_a_spanish_message() {
        assert_eq!(editor_size_error(6000, 6000), None); // 36 MP
        assert_eq!(editor_size_error(8000, 5000), None); // exactly 40 MP
        let msg = editor_size_error(8256, 6192).expect("51 MP is over the limit");
        assert!(msg.contains("demasiado grande") && msg.contains("52") && msg.contains("40"), "{msg}");
        assert!(editor_size_error(u32::MAX, u32::MAX).is_some());
    }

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
    fn frame_png_keeps_every_pixel_of_the_view() {
        let bmp = Bitmap { w: 4, h: 3, bgra: (0..48).collect() };
        let png = frame_png(&bmp, Rect::new(1, 1, 2, 2)).unwrap();
        let img = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!((img.width(), img.height()), (2, 2));
        assert_eq!(img.into_raw(), bmp.crop(1, 1, 2, 2).to_rgba(), "lossless and opaque");
        // Out-of-bounds rects are clamped, like the BMP.
        let edge = image::load_from_memory(&frame_png(&bmp, Rect::new(3, 2, 5, 5)).unwrap()).unwrap();
        assert_eq!((edge.width(), edge.height()), (1, 1));
    }

    #[test]
    fn a_wide_frame_is_much_smaller_as_png_than_as_bmp() {
        // A flat screen with a little text: what a desktop mostly is.
        let (w, h) = (640u32, 360u32);
        let mut bgra = vec![30u8; (w * h * 4) as usize];
        for (i, p) in bgra.chunks_exact_mut(4).enumerate() {
            if i % 97 < 5 {
                p[0] = 220;
            }
        }
        let bmp = Bitmap { w, h, bgra };
        let full = Rect::new(0, 0, w as i32, h as i32);
        assert!(frame_png(&bmp, full).unwrap().len() * 8 < bmp_crop(&bmp, full).len());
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
    fn blanks_masked_areas_clamped_to_the_bitmap() {
        let mut bmp = Bitmap { w: 4, h: 3, bgra: vec![0; 48] };
        blank_rects(&mut bmp, &[Rect::new(1, 1, 2, 1), Rect::new(3, 2, 9, 9), Rect::new(-5, -5, 2, 2)]);
        let white = |x: usize, y: usize| bmp.bgra[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].iter().all(|b| *b == 255);
        let blanked: Vec<(usize, usize)> = (0..3).flat_map(|y| (0..4).map(move |x| (x, y))).filter(|&(x, y)| white(x, y)).collect();
        assert_eq!(blanked, vec![(1, 1), (2, 1), (3, 2)]);
        // No rects: untouched.
        let mut same = Bitmap { w: 2, h: 2, bgra: vec![7; 16] };
        blank_rects(&mut same, &[]);
        assert_eq!(same.bgra, vec![7; 16]);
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
