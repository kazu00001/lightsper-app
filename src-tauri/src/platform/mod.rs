//! OS integration layer. All coordinates are physical pixels in the virtual
//! desktop (the process is per-monitor DPI aware v2).
//!
//! Windows is implemented in `win.rs`; other platforms get `fallback.rs`
//! (compiles, returns `Unsupported` / no-ops) until their native code lands.

use serde::{Deserialize, Serialize};

pub mod audio;
pub mod kbhook;

/// A top-level window considered as the paste target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: isize,
    /// A normal, visible app window (not the desktop, taskbar, a tool
    /// window or one of ours).
    pub app: bool,
    /// Covers its whole monitor.
    pub fullscreen: bool,
    pub monitor: isize,
}

/// First Windows build (10 version 2004) where `WDA_EXCLUDEFROMCAPTURE`
/// leaves a window out of captures. Earlier builds, which debloated
/// "optimized" Windows 10 editions are often based on, treat it as
/// `WDA_MONITOR` and paint the window black in every screenshot.
pub const CAPTURE_EXCLUSION_BUILD: u32 = 19041;

pub fn capture_exclusion_supported(build: u32) -> bool {
    build >= CAPTURE_EXCLUSION_BUILD
}

#[cfg(windows)]
mod rest;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod fallback;
#[cfg(not(windows))]
pub use fallback::*;

/// A page told to wake up ahead of its window showing (see `wake_page`).
pub struct PageWake(Option<(std::sync::mpsc::Receiver<()>, std::time::Duration)>);

impl PageWake {
    /// Wait, bounded, until the page heard it. Returns at once for a page
    /// that was already awake, or that has heard it by now.
    pub fn wait(self) {
        if let Some((heard, limit)) = self.0 {
            let _ = heard.recv_timeout(limit);
        }
    }
}

#[cfg(not(windows))]
pub fn wake_page<R: tauri::Runtime>(_w: &tauri::WebviewWindow<R>) -> PageWake {
    PageWake(None)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.right() && py < self.bottom()
    }
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }
    /// Round width/height down to even numbers (required by H.264 encoders).
    pub fn even(&self) -> Rect {
        Rect::new(self.x, self.y, self.w & !1, self.h & !1)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    /// Stable for the session: GDI device name, e.g. `\\.\DISPLAY1`.
    pub id: String,
    /// Friendly name, e.g. "DELL U2720Q" (falls back to "Pantalla 1").
    pub name: String,
    /// Full monitor bounds.
    pub rect: Rect,
    /// Work area (monitor minus taskbar).
    pub work: Rect,
    /// DPI scale (1.0 = 96 dpi).
    pub scale: f64,
    pub primary: bool,
    /// 0-based enumeration order.
    pub index: usize,
}

/// Clickable and visible part of a window, in window-relative physical px.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Full,
    Empty,
    /// `outer` minus `inner`.
    Ring { outer: Rect, inner: Rect },
}

/// Windows "Text size" (Settings → Accessibility) as a zoom factor. WebView2
/// applies it to web content on top of the monitor DPI.
pub fn text_scale_from_percent(percent: u32) -> f64 {
    percent.clamp(100, 225) as f64 / 100.0
}

/// Device px that `css` CSS px take in a webview on a monitor with `scale`.
pub fn web_px_with(css: f64, scale: f64, text: f64) -> i32 {
    (css * scale * text - 1e-6).ceil() as i32
}

/// Device px that `css` CSS px take in a webview on a monitor with `scale`,
/// with the current Windows text size.
pub fn web_px(css: f64, scale: f64) -> i32 {
    web_px_with(css, scale, text_scale())
}

/// Monitor of `all` that contains the point, else the primary one, else the first.
fn pick_monitor_at(all: &[MonitorInfo], x: i32, y: i32) -> Option<MonitorInfo> {
    all.iter()
        .find(|m| m.rect.contains(x, y))
        .cloned()
        .or_else(|| all.iter().find(|m| m.primary).cloned())
        .or_else(|| all.first().cloned())
}

/// The primary monitor of `all`, else the first.
fn pick_primary(all: &[MonitorInfo]) -> Option<MonitorInfo> {
    all.iter().find(|m| m.primary).cloned().or_else(|| all.first().cloned())
}

/// Monitor that contains the point, or the primary one. Geometry only: never
/// triggers the friendly-name query.
pub fn monitor_at(x: i32, y: i32) -> Option<MonitorInfo> {
    pick_monitor_at(&monitors_geometry(), x, y)
}

pub fn monitor_under_cursor() -> Option<MonitorInfo> {
    let (x, y) = cursor_pos();
    monitor_at(x, y)
}

pub fn primary_monitor() -> Option<MonitorInfo> {
    pick_primary(&monitors_geometry())
}

/// A captured BGRA (top-down, stride = w*4) image.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

impl Bitmap {
    /// Copy a sub-rectangle (clamped to the bitmap).
    pub fn crop(&self, x: i32, y: i32, w: i32, h: i32) -> Bitmap {
        let x0 = x.clamp(0, self.w as i32) as usize;
        let y0 = y.clamp(0, self.h as i32) as usize;
        let x1 = (x + w).clamp(0, self.w as i32) as usize;
        let y1 = (y + h).clamp(0, self.h as i32) as usize;
        let cw = x1.saturating_sub(x0);
        let ch = y1.saturating_sub(y0);
        let stride = self.w as usize * 4;
        let mut out = Vec::with_capacity(cw * ch * 4);
        for row in y0..y1 {
            let start = row * stride + x0 * 4;
            out.extend_from_slice(&self.bgra[start..start + cw * 4]);
        }
        Bitmap { w: cw as u32, h: ch as u32, bgra: out }
    }

    /// RGBA copy (for PNG encoding).
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = self.bgra.clone();
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        out
    }

    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Bitmap {
        let mut bgra = rgba.to_vec();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        Bitmap { w, h, bgra }
    }

    /// Encode as PNG (fast compression — PNG size matters less than latency).
    pub fn encode_png(&self) -> anyhow::Result<Vec<u8>> {
        use image::ImageEncoder;
        let mut out = Vec::new();
        let enc = image::codecs::png::PngEncoder::new_with_quality(
            &mut out,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Adaptive,
        );
        enc.write_image(&self.to_rgba(), self.w, self.h, image::ExtendedColorType::Rgba8)?;
        Ok(out)
    }

    /// Uncompressed 32-bit top-down BMP: no encoding work, but large (a
    /// wide screen is ~19 MB), so the frozen screen is served as PNG instead.
    pub fn encode_bmp(&self) -> Vec<u8> {
        bmp_from_bgra(self.w, self.h, &self.bgra)
    }

    /// Small PNG thumbnail that fits `max` × `max`.
    pub fn thumbnail_png(&self, max: u32) -> anyhow::Result<Vec<u8>> {
        let img = image::RgbaImage::from_raw(self.w, self.h, self.to_rgba())
            .ok_or_else(|| anyhow::anyhow!("bad bitmap"))?;
        let (tw, th) = fit(self.w, self.h, max);
        let thumb = image::imageops::thumbnail(&img, tw, th);
        let mut out = std::io::Cursor::new(Vec::new());
        thumb.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    }
}

/// Fit `w`×`h` inside `max`×`max` keeping aspect ratio.
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    if w <= max && h <= max {
        return (w.max(1), h.max(1));
    }
    if w >= h {
        (max, ((h as u64 * max as u64) / w.max(1) as u64).max(1) as u32)
    } else {
        (((w as u64 * max as u64) / h.max(1) as u64).max(1) as u32, max)
    }
}

/// Build a BMP file (BITMAPFILEHEADER + BITMAPINFOHEADER, 32 bpp, top-down).
pub fn bmp_from_bgra(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    let data_len = (w * h * 4) as usize;
    let mut out = Vec::with_capacity(54 + data_len);
    let file_size = 54 + data_len as u32;
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes()); // top-down
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&bgra[..data_len.min(bgra.len())]);
    out
}

/// Place a popup of `size` next to the cursor, pushed inward according to
/// where the taskbar is (work area vs monitor bounds). Pure for testing.
pub fn place_near_cursor(cursor: (i32, i32), monitor: Rect, work: Rect, size: (i32, i32), gap: i32) -> (i32, i32) {
    let (cx, cy) = cursor;
    let (w, h) = size;
    let clamp_x = |x: i32| x.clamp(work.x + gap, (work.right() - w - gap).max(work.x + gap));
    let clamp_y = |y: i32| y.clamp(work.y + gap, (work.bottom() - h - gap).max(work.y + gap));
    if work.bottom() < monitor.bottom() {
        // Taskbar at the bottom.
        (clamp_x(cx - w / 2), work.bottom() - h - gap)
    } else if work.y > monitor.y {
        // Taskbar at the top.
        (clamp_x(cx - w / 2), work.y + gap)
    } else if work.x > monitor.x {
        // Taskbar on the left.
        (work.x + gap, clamp_y(cy - h / 2))
    } else if work.right() < monitor.right() {
        // Taskbar on the right.
        (work.right() - w - gap, clamp_y(cy - h / 2))
    } else {
        // Auto-hide taskbar: open above the cursor when possible.
        let y = if cy - h - gap >= work.y { cy - h - gap } else { cy + gap };
        (clamp_x(cx - w / 2), clamp_y(y))
    }
}

/// Whether Windows drops the input this process sends to a window: only
/// when the window's process is elevated and this one is not. When either
/// side could not be read (`None`), nothing is blocked and the paste goes
/// out as it always did.
pub fn elevation_blocks(target_elevated: Option<bool>, own_elevated: Option<bool>) -> bool {
    matches!((target_elevated, own_elevated), (Some(true), Some(false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_hides_a_window_from_captures_only_from_windows_10_2004() {
        // 1809 (LTSC 2019) and 1909 paint an excluded window black instead.
        assert!(!capture_exclusion_supported(17763));
        assert!(!capture_exclusion_supported(18363));
        assert!(capture_exclusion_supported(19041));
        assert!(capture_exclusion_supported(26100));
    }

    #[test]
    fn input_is_blocked_only_for_an_elevated_target_and_a_normal_process() {
        assert!(elevation_blocks(Some(true), Some(false)));
        assert!(!elevation_blocks(Some(false), Some(false)));
        assert!(!elevation_blocks(Some(true), Some(true)));
        assert!(!elevation_blocks(Some(false), Some(true)));
    }

    #[test]
    fn input_is_never_blocked_when_either_side_is_unknown() {
        assert!(!elevation_blocks(None, Some(false)));
        assert!(!elevation_blocks(Some(true), None));
        assert!(!elevation_blocks(None, None));
    }

    #[test]
    fn text_size_percent_becomes_a_web_zoom_factor() {
        assert_eq!(text_scale_from_percent(110), 1.1);
        assert_eq!(text_scale_from_percent(0), 1.0);
        assert_eq!(text_scale_from_percent(400), 2.25);
    }

    #[test]
    fn web_px_includes_the_text_zoom() {
        // 434 CSS px at 100 % DPI and 110 % text size need 478 device px.
        assert_eq!(web_px_with(434.0, 1.0, 1.1), 478);
        assert_eq!(web_px_with(340.0, 1.5, 1.0), 510);
    }

    fn test_mon(index: usize, x: i32, primary: bool) -> MonitorInfo {
        MonitorInfo {
            id: format!("\\\\.\\DISPLAY{}", index + 1),
            name: format!("Pantalla {}", index + 1),
            rect: Rect::new(x, 0, 1920, 1080),
            work: Rect::new(x, 0, 1920, 1040),
            scale: 1.0,
            primary,
            index,
        }
    }

    #[test]
    fn picks_the_monitor_that_contains_the_point() {
        let all = vec![test_mon(0, 0, true), test_mon(1, 1920, false)];
        assert_eq!(pick_monitor_at(&all, 2000, 10).map(|m| m.index), Some(1));
        assert_eq!(pick_monitor_at(&all, 10, 10).map(|m| m.index), Some(0));
    }

    #[test]
    fn a_point_outside_every_monitor_falls_back_to_the_primary() {
        let all = vec![test_mon(0, 0, false), test_mon(1, 1920, true)];
        assert_eq!(pick_monitor_at(&all, -500, 10).map(|m| m.index), Some(1));
    }

    #[test]
    fn without_a_primary_the_first_monitor_is_used() {
        let all = vec![test_mon(0, 0, false), test_mon(1, 1920, false)];
        assert_eq!(pick_monitor_at(&all, -500, 10).map(|m| m.index), Some(0));
        assert_eq!(pick_primary(&all).map(|m| m.index), Some(0));
    }

    #[test]
    fn primary_is_found_and_an_empty_list_gives_none() {
        let all = vec![test_mon(0, 0, false), test_mon(1, 1920, true)];
        assert_eq!(pick_primary(&all).map(|m| m.index), Some(1));
        assert_eq!(pick_monitor_at(&[], 0, 0), None);
        assert_eq!(pick_primary(&[]), None);
    }

    const MON: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };

    #[test]
    fn bottom_taskbar_opens_above_it_and_stays_inside() {
        let work = Rect::new(0, 0, 1920, 1032);
        let (x, y) = place_near_cursor((1900, 1060), MON, work, (320, 400), 8);
        assert_eq!(y, 1032 - 400 - 8);
        assert_eq!(x, 1920 - 320 - 8);
    }

    #[test]
    fn top_taskbar_opens_below_it() {
        let work = Rect::new(0, 48, 1920, 1032);
        let (_, y) = place_near_cursor((960, 20), MON, work, (320, 400), 8);
        assert_eq!(y, 56);
    }

    #[test]
    fn left_and_right_taskbars() {
        let left = Rect::new(60, 0, 1860, 1080);
        assert_eq!(place_near_cursor((30, 900), MON, left, (320, 400), 8), (68, 672));
        let right = Rect::new(0, 0, 1860, 1080);
        assert_eq!(place_near_cursor((1890, 100), MON, right, (320, 400), 8).0, 1860 - 320 - 8);
    }

    #[test]
    fn second_monitor_offsets() {
        let mon = Rect::new(1920, 0, 2560, 1440);
        let work = Rect::new(1920, 0, 2560, 1392);
        let (x, y) = place_near_cursor((1925, 1420), mon, work, (320, 400), 8);
        assert_eq!(x, 1928);
        assert_eq!(y, 1392 - 408);
    }

    #[test]
    fn crop_and_even() {
        let bmp = Bitmap { w: 4, h: 2, bgra: (0..32).collect() };
        let c = bmp.crop(1, 1, 2, 5);
        assert_eq!((c.w, c.h), (2, 1));
        assert_eq!(c.bgra, vec![20, 21, 22, 23, 24, 25, 26, 27]);
        assert_eq!(Rect::new(0, 0, 101, 57).even(), Rect::new(0, 0, 100, 56));
    }

    #[test]
    fn rect_intersect() {
        let a = Rect::new(0, 0, 100, 100);
        assert_eq!(a.intersect(&Rect::new(50, 50, 100, 100)), Some(Rect::new(50, 50, 50, 50)));
        assert_eq!(a.intersect(&Rect::new(100, 0, 10, 10)), None);
    }

    #[test]
    fn bmp_header() {
        let b = bmp_from_bgra(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&b[..2], b"BM");
        assert_eq!(b.len(), 54 + 8);
        assert_eq!(i32::from_le_bytes(b[22..26].try_into().unwrap()), -1);
    }

    #[test]
    fn fit_keeps_ratio() {
        assert_eq!(fit(1920, 1080, 320), (320, 180));
        assert_eq!(fit(100, 400, 200), (50, 200));
        assert_eq!(fit(10, 10, 200), (10, 10));
    }
}
