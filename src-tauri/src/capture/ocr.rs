//! Optional "Copiar texto" (S5, `capture.ocr`, off by default): reads the
//! text inside the selection with the offline Windows OCR engine
//! (`Windows.Media.Ocr`, in the user's profile languages). Nothing here runs
//! while the setting is off.

use crate::platform::Bitmap;

#[derive(Debug)]
pub(super) enum OcrError {
    /// No OCR language installed (or no engine on this system).
    Unavailable,
    Failed(String),
}

/// Upscale target: below this longest side, the selection is doubled first
/// (screen text at 100 % is ~12 px tall, small for the engine).
const UPSCALE_UNTIL: u32 = 1600;

/// Scale applied before reading: doubled when small, shrunk to the engine's
/// limit when too large, else 1.
pub(super) fn ocr_scale(w: u32, h: u32, max_dim: u32) -> f64 {
    let longest = w.max(h).max(1);
    let limit = max_dim.max(1);
    if longest > limit {
        return limit as f64 / longest as f64;
    }
    if longest <= UPSCALE_UNTIL && longest * 2 <= limit {
        return 2.0;
    }
    1.0
}

/// The engine's lines as clipboard text: trimmed, empty ones dropped, CRLF.
pub(super) fn join_lines<I: IntoIterator<Item = String>>(lines: I) -> String {
    lines.into_iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\r\n")
}

/// BGRA pixels ready for the engine: scaled by `ocr_scale`, fully opaque
/// (a screen grab's alpha can be 0, which would read as transparent).
pub(super) fn prepare(bmp: &Bitmap, max_dim: u32) -> (u32, u32, Vec<u8>) {
    let scale = ocr_scale(bmp.w, bmp.h, max_dim);
    let (w, h, mut px) = if scale == 1.0 {
        (bmp.w, bmp.h, bmp.bgra.clone())
    } else {
        let nw = ((bmp.w as f64 * scale).round() as u32).max(1);
        let nh = ((bmp.h as f64 * scale).round() as u32).max(1);
        // Four 8-bit channels: the filter does not care that they are BGRA.
        match image::RgbaImage::from_raw(bmp.w, bmp.h, bmp.bgra.clone()) {
            Some(src) => (nw, nh, image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle).into_raw()),
            None => (bmp.w, bmp.h, bmp.bgra.clone()),
        }
    };
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
    (w, h, px)
}

/// Text inside `bmp`, lines joined with CRLF ("" when there is none).
#[cfg(windows)]
pub(super) fn recognize(bmp: &Bitmap) -> Result<String, OcrError> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| OcrError::Unavailable)?;
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let (w, h, px) = prepare(bmp, max_dim);
    let run = || -> windows::core::Result<String> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&px)?;
        let buffer = writer.DetachBuffer()?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let lines = result.Lines()?;
        let mut out = Vec::with_capacity(lines.Size()? as usize);
        for i in 0..lines.Size()? {
            out.push(lines.GetAt(i)?.Text()?.to_string_lossy());
        }
        Ok(join_lines(out))
    };
    run().map_err(|e| OcrError::Failed(format!("{e}")))
}

#[cfg(not(windows))]
pub(super) fn recognize(_bmp: &Bitmap) -> Result<String, OcrError> {
    Err(OcrError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_small_selections_and_shrinks_huge_ones() {
        assert_eq!(ocr_scale(400, 120, 10_000), 2.0);
        assert_eq!(ocr_scale(1600, 900, 10_000), 2.0);
        assert_eq!(ocr_scale(2400, 1300, 10_000), 1.0);
        assert_eq!(ocr_scale(900, 300, 1200), 1.0, "doubling must stay under the limit");
        assert!((ocr_scale(5200, 1000, 2600) - 0.5).abs() < 1e-9);
        assert_eq!(ocr_scale(0, 0, 2600), 2.0);
    }

    #[test]
    fn joins_lines_for_the_clipboard() {
        let lines = ["  Hola ", "", "mundo", "   "].map(String::from);
        assert_eq!(join_lines(lines), "Hola\r\nmundo");
        assert_eq!(join_lines(Vec::<String>::new()), "");
    }

    #[test]
    fn prepares_opaque_scaled_pixels() {
        let bmp = Bitmap { w: 3, h: 2, bgra: [10u8, 20, 30, 0].repeat(6) };
        let (w, h, px) = prepare(&bmp, 10_000);
        assert_eq!((w, h), (6, 4));
        assert_eq!(px.len(), 6 * 4 * 4);
        assert!(px.chunks_exact(4).all(|p| p == [10, 20, 30, 255]));
        let (w, h, px) = prepare(&bmp, 4);
        assert_eq!((w, h, px.len()), (3, 2, 24), "no doubling past the limit");
    }

    /// Black text drawn with GDI on white, like a screenshot of a document.
    #[cfg(windows)]
    fn text_bitmap(text: &str, w: i32, h: i32) -> Bitmap {
        use std::ffi::c_void;
        use windows::core::w;
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, dib.into());
            let _ = PatBlt(dc, 0, 0, w, h, WHITENESS);
            let font = CreateFontW(
                28,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0));
            let wide: Vec<u16> = text.encode_utf16().collect();
            let _ = TextOutW(dc, 12, 16, &wide);
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            SelectObject(dc, old_font);
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(dib.into());
            let _ = DeleteDC(dc);
            Bitmap { w: w as u32, h: h as u32, bgra: px }
        }
    }

    /// End to end through Windows.Media.Ocr. A system without any OCR
    /// language reports Unavailable instead.
    #[cfg(windows)]
    #[test]
    fn reads_the_text_of_a_screenshot() {
        let bmp = text_bitmap("Lightsper 2026", 360, 64);
        match recognize(&bmp) {
            Ok(text) => assert!(text.contains("2026") && text.to_lowercase().contains("lightsper"), "read {text:?}"),
            Err(OcrError::Unavailable) => eprintln!("no OCR language installed: skipped"),
            Err(e) => panic!("{e:?}"),
        }
    }

    #[test]
    fn reads_nothing_from_a_blank_image() {
        let bmp = Bitmap { w: 200, h: 80, bgra: [255u8, 255, 255, 255].repeat(200 * 80) };
        match recognize(&bmp) {
            Ok(text) => assert_eq!(text, ""),
            Err(OcrError::Unavailable) => {}
            Err(e) => panic!("{e:?}"),
        }
    }
}
