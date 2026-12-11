//! Platform-independent clipboard content and its conversion to a history
//! item (classification, image decode, hashing, thumbnails).

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

use super::classify::{self, TextKind};
use super::store::NewItem;
use crate::platform::Bitmap;

/// Raw bytes copied out of the clipboard.
pub enum Raw {
    Text(String),
    Files(Vec<PathBuf>),
    /// Registered "PNG" format (browsers, modern apps).
    Png(Vec<u8>),
    /// CF_DIB / CF_DIBV5 (BITMAPINFOHEADER-family header + pixels).
    Dib(Vec<u8>),
}

pub struct Snapshot {
    pub raw: Raw,
    /// Executable of the clipboard owner (or the foreground window).
    pub exe: Option<String>,
    /// Title of the window where the copy happened.
    pub title: Option<String>,
    pub seq: u32,
}

pub enum Read {
    /// Marked as not-for-history, busy, or nothing we keep.
    Skip(&'static str),
    Got(Snapshot),
}

/// Content ready to store, plus image pixels to save as PNG.
pub struct Prepared {
    pub item: NewItem,
    pub image: Option<PreparedImage>,
    /// Single image file (Explorer copy): make a thumbnail from it.
    pub thumb_from: Option<PathBuf>,
}

pub struct PreparedImage {
    pub bitmap: Bitmap,
    /// Original PNG bytes when the source gave PNG (saved as-is).
    pub png: Option<Vec<u8>>,
}

fn sha(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    let out = h.finalize();
    out.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn text_hash(text: &str) -> String {
    sha(&[b"text", text.as_bytes()])
}

pub fn image_hash(bmp: &Bitmap) -> String {
    sha(&[
        b"image",
        &bmp.w.to_le_bytes(),
        &bmp.h.to_le_bytes(),
        &bmp.bgra,
    ])
}

pub fn files_hash(paths: &[String]) -> String {
    let joined = paths
        .iter()
        .map(|p| p.to_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
    sha(&[b"files", joined.as_bytes()])
}

/// Dedupe hash of a stored text item. Links are stored trimmed, so they hash
/// trimmed too: the same URL copied with a trailing space/newline is one item.
pub fn item_text_hash(kind: &str, text: &str) -> String {
    if kind == "link" {
        text_hash(text.trim())
    } else {
        text_hash(text)
    }
}

/// `kind`, `text_kind` for a text capture.
pub fn text_kinds(text: &str) -> (&'static str, Option<&'static str>) {
    match classify::classify_text(text) {
        TextKind::Link => ("link", None),
        k => ("text", k.tag()),
    }
}

/// Decode a CF_DIB/CF_DIBV5 payload (24/32 bpp, BI_RGB or BI_BITFIELDS).
pub fn dib_to_bitmap(dib: &[u8]) -> Option<Bitmap> {
    let u32_at = |o: usize| {
        dib.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let i32_at = |o: usize| u32_at(o).map(|v| v as i32);
    let u16_at = |o: usize| dib.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let header = u32_at(0)? as usize;
    if header < 40 {
        return None;
    }
    let width = i32_at(4)?;
    let height = i32_at(8)?;
    let bpp = u16_at(14)?;
    let compression = u32_at(16)?;
    let colors_used = u32_at(32)? as usize;
    if width <= 0 || height == 0 || width > 32_768 || height.abs() > 32_768 {
        return None;
    }
    if !(bpp == 24 || bpp == 32) || !(compression == 0 || compression == 3) {
        return None;
    }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let top_down = height < 0;
    let mut offset = header;
    if compression == 3 && header == 40 {
        offset += 12; // three DWORD masks follow a plain BITMAPINFOHEADER
    }
    offset += colors_used * 4;
    let stride = (w * bpp as usize).div_ceil(32) * 4;
    let pixels = dib.get(offset..offset + stride * h)?;
    let mut bgra = vec![0u8; w * h * 4];
    let mut any_alpha = false;
    for y in 0..h {
        let src_row = if top_down { y } else { h - 1 - y };
        let src = &pixels[src_row * stride..src_row * stride + stride];
        let dst = &mut bgra[y * w * 4..(y + 1) * w * 4];
        if bpp == 32 {
            dst.copy_from_slice(&src[..w * 4]);
            any_alpha |= dst.chunks_exact(4).any(|p| p[3] != 0);
        } else {
            for x in 0..w {
                dst[x * 4..x * 4 + 3].copy_from_slice(&src[x * 3..x * 3 + 3]);
                dst[x * 4 + 3] = 255;
            }
            any_alpha = true;
        }
    }
    if !any_alpha {
        // 32 bpp BI_RGB usually leaves alpha at 0: it means opaque.
        for p in bgra.chunks_exact_mut(4) {
            p[3] = 255;
        }
    }
    Some(Bitmap {
        w: w as u32,
        h: h as u32,
        bgra,
    })
}

fn png_to_bitmap(png: &[u8]) -> Option<Bitmap> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    Some(Bitmap::from_rgba(img.width(), img.height(), img.as_raw()))
}

fn file_names(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.to_string_lossy().to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn size_of_paths(paths: &[PathBuf]) -> i64 {
    paths
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len() as i64)
        .sum()
}

/// Turn a snapshot into an item to store. `None` = nothing worth keeping.
pub fn prepare(snap: Snapshot) -> Option<Prepared> {
    let source_app = snap
        .exe
        .as_deref()
        .map(classify::friendly_app_name)
        .filter(|s| !s.is_empty());
    let mut item = NewItem {
        source_app,
        source_title: snap.title,
        ..Default::default()
    };
    match snap.raw {
        Raw::Text(text) => {
            let (kind, tk) = text_kinds(&text);
            item.kind = kind.into();
            item.text_kind = tk.map(String::from);
            item.hash = item_text_hash(kind, &text);
            item.size_bytes = text.len() as i64;
            item.text = Some(if kind == "link" {
                text.trim().to_string()
            } else {
                text
            });
            Some(Prepared {
                item,
                image: None,
                thumb_from: None,
            })
        }
        Raw::Files(paths) => {
            let strs: Vec<String> = paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            let all_video = paths.iter().all(|p| classify::is_video_path(p));
            item.kind = if all_video { "video" } else { "file" }.into();
            item.text = Some(file_names(&paths));
            item.hash = files_hash(&strs);
            item.size_bytes = size_of_paths(&paths);
            let thumb_from =
                (paths.len() == 1 && (classify::is_image_path(&paths[0]) || classify::is_video_path(&paths[0])))
                    .then(|| paths[0].clone());
            item.paths = strs;
            Some(Prepared {
                item,
                image: None,
                thumb_from,
            })
        }
        Raw::Png(bytes) => {
            let bitmap = png_to_bitmap(&bytes)?;
            image_item(item, bitmap, Some(bytes))
        }
        Raw::Dib(bytes) => {
            let bitmap = dib_to_bitmap(&bytes)?;
            image_item(item, bitmap, None)
        }
    }
}

fn image_item(mut item: NewItem, bitmap: Bitmap, png: Option<Vec<u8>>) -> Option<Prepared> {
    if bitmap.w == 0 || bitmap.h == 0 {
        return None;
    }
    item.kind = "image".into();
    item.hash = image_hash(&bitmap);
    item.width = Some(bitmap.w);
    item.height = Some(bitmap.h);
    Some(Prepared {
        item,
        image: Some(PreparedImage { bitmap, png }),
        thumb_from: None,
    })
}

/// Load an image file as a bitmap (copying a history image back).
pub fn load_bitmap(path: &Path) -> anyhow::Result<Bitmap> {
    let img = image::open(path)?.to_rgba8();
    Ok(Bitmap::from_rgba(img.width(), img.height(), img.as_raw()))
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Does `bytes` start with the 8-byte PNG signature?
fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&PNG_SIGNATURE)
}

/// Is every alpha byte of this RGBA buffer 255?
pub(super) fn all_opaque(rgba: &[u8]) -> bool {
    rgba.chunks_exact(4).all(|px| px[3] == 255)
}

/// Is `bytes` a plain PNG stream: signature, then only IHDR, PLTE, IDAT, IEND
/// and the text/time chunks, ending exactly at IEND? Chunk CRCs are not checked.
pub(super) fn is_plain_png(bytes: &[u8]) -> bool {
    const ALLOWED: [&[u8; 4]; 8] = [b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tEXt", b"zTXt", b"iTXt", b"tIME"];
    let mut rest = match bytes.strip_prefix(&PNG_SIGNATURE) {
        Some(rest) => rest,
        None => return false,
    };
    while rest.len() >= 12 {
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let kind = &rest[4..8];
        if !ALLOWED.iter().any(|a| a.as_slice() == kind) {
            return false;
        }
        // Length, type, data, CRC.
        let Some(total) = len.checked_add(12).filter(|t| *t <= rest.len()) else {
            return false;
        };
        rest = &rest[total..];
        if kind == b"IEND" {
            return rest.is_empty();
        }
    }
    false
}

/// The stored file bytes, when they can go to the clipboard's "PNG" format as
/// they are: a plain PNG whose image is fully opaque, so it renders exactly
/// like the opaque PNG `Bitmap::encode_png` would produce. Anything else is
/// encoded from the bitmap as before.
fn reusable_png(bytes: Vec<u8>, rgba: &[u8]) -> Option<Vec<u8>> {
    (is_png(&bytes) && all_opaque(rgba) && is_plain_png(&bytes)).then_some(bytes)
}

/// Like `load_bitmap`, but reads the file once and also returns its bytes when
/// they can be reused for the clipboard's "PNG" format (see `reusable_png`).
/// The decoder is picked from the file extension, as `image::open` does.
pub fn load_bitmap_and_png(path: &Path) -> anyhow::Result<(Bitmap, Option<Vec<u8>>)> {
    let bytes = std::fs::read(path)?;
    let decoded = image::ImageFormat::from_path(path)
        .and_then(|format| image::load_from_memory_with_format(&bytes, format));
    match decoded {
        Ok(img) => {
            let img = img.to_rgba8();
            let png = reusable_png(bytes, img.as_raw());
            Ok((Bitmap::from_rgba(img.width(), img.height(), img.as_raw()), png))
        }
        // Whatever `load_bitmap` does with this file (including its error).
        Err(_) => Ok((load_bitmap(path)?, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_png_signature_counts_as_png() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0];
        assert!(is_png(&png));
        assert!(is_png(&png[..8]));
        assert!(!is_png(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F']));
        assert!(!is_png(&[]));
        assert!(!is_png(&png[..7]));
    }

    // Test streams are built by hand from chunk headers: the walker does not
    // decode, so the CRCs and the IHDR/IDAT payloads are stubs.
    fn chunk(kind: &[u8; 4], len: u32) -> Vec<u8> {
        let mut c = len.to_be_bytes().to_vec();
        c.extend_from_slice(kind);
        c.extend(std::iter::repeat(0u8).take(len as usize));
        c.extend_from_slice(&[0, 0, 0, 0]);
        c
    }

    fn stream(kinds: &[&[u8; 4]]) -> Vec<u8> {
        let mut s = PNG_SIGNATURE.to_vec();
        s.extend(chunk(b"IHDR", 13));
        for k in kinds {
            s.extend(chunk(k, 3));
        }
        s.extend(chunk(b"IDAT", 4));
        s.extend(chunk(b"IEND", 0));
        s
    }

    const OPAQUE: [u8; 8] = [1, 2, 3, 255, 4, 5, 6, 255];

    #[test]
    fn a_plain_opaque_png_is_reused() {
        let png = stream(&[]);
        assert_eq!(reusable_png(png.clone(), &OPAQUE), Some(png));
        let with_text = stream(&[b"tEXt", b"zTXt", b"iTXt", b"tIME", b"PLTE"]);
        assert_eq!(reusable_png(with_text.clone(), &OPAQUE), Some(with_text));
    }

    #[test]
    fn a_pixel_with_alpha_below_255_is_not_reused() {
        assert!(all_opaque(&OPAQUE));
        let translucent = [1, 2, 3, 255, 4, 5, 6, 254];
        assert!(!all_opaque(&translucent));
        assert_eq!(reusable_png(stream(&[]), &translucent), None);
    }

    #[test]
    fn chunks_that_change_how_the_file_renders_block_reuse() {
        for kind in [b"acTL", b"iCCP", b"gAMA", b"pHYs", b"eXIf", b"tRNS", b"sRGB", b"cHRM", b"abCd"] {
            assert_eq!(reusable_png(stream(&[kind]), &OPAQUE), None, "{}", String::from_utf8_lossy(kind));
        }
    }

    #[test]
    fn a_broken_chunk_stream_is_not_reused() {
        let ok = stream(&[]);
        // Truncated in the middle of a chunk, and cut right before IEND.
        assert_eq!(reusable_png(ok[..ok.len() - 14].to_vec(), &OPAQUE), None);
        assert_eq!(reusable_png(ok[..ok.len() - 12].to_vec(), &OPAQUE), None);
        // Bytes after IEND.
        let mut trailing = ok.clone();
        trailing.extend_from_slice(&[0]);
        assert_eq!(reusable_png(trailing, &OPAQUE), None);
        // Signature only.
        assert_eq!(reusable_png(PNG_SIGNATURE.to_vec(), &OPAQUE), None);
    }

    #[test]
    fn non_png_bytes_are_not_reused() {
        assert_eq!(reusable_png(vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, 1, 2, 3], &OPAQUE), None);
        assert_eq!(reusable_png(Vec::new(), &OPAQUE), None);
    }

    fn snap(raw: Raw) -> Snapshot {
        Snapshot {
            raw,
            exe: Some("chrome.exe".into()),
            title: Some("Docs".into()),
            seq: 1,
        }
    }

    #[test]
    fn text_items() {
        let p = prepare(snap(Raw::Text("  https://example.com/x  ".into()))).unwrap();
        assert_eq!(p.item.kind, "link");
        assert_eq!(p.item.text.as_deref(), Some("https://example.com/x"));
        assert_eq!(p.item.source_app.as_deref(), Some("Chrome"));
        let p = prepare(snap(Raw::Text("#7a3cff".into()))).unwrap();
        assert_eq!(
            (p.item.kind.as_str(), p.item.text_kind.as_deref()),
            ("text", Some("color"))
        );
        let p = prepare(snap(Raw::Text("hola".into()))).unwrap();
        assert_eq!(p.item.text_kind.as_deref(), Some("plain"));
        assert_eq!(p.item.hash, text_hash("hola"));
        assert_ne!(text_hash("hola"), text_hash("hola "));
    }

    #[test]
    fn same_link_with_and_without_whitespace_is_one_item() {
        let a = prepare(snap(Raw::Text("https://example.com/x".into()))).unwrap();
        let b = prepare(snap(Raw::Text("https://example.com/x 

".into()))).unwrap();
        let c = prepare(snap(Raw::Text("  https://example.com/x".into()))).unwrap();
        assert_eq!(a.item.hash, b.item.hash);
        assert_eq!(a.item.hash, c.item.hash);
        assert_eq!(a.item.hash, item_text_hash("link", " https://example.com/x
"));
        // Plain text keeps whitespace significant.
        assert_ne!(item_text_hash("text", "hola"), item_text_hash("text", "hola "));
    }

    // Any copied video gets a preview, not only the ones Lightsper recorded.
    #[test]
    fn a_single_copied_video_is_a_thumbnail_source() {
        let p = prepare(snap(Raw::Files(vec!["C:/v/clip.mp4".into()]))).unwrap();
        assert_eq!(p.item.kind, "video");
        assert_eq!(p.thumb_from, Some(PathBuf::from("C:/v/clip.mp4")));
        let p = prepare(snap(Raw::Files(vec!["C:/v/a.mp4".into(), "C:/v/b.mp4".into()]))).unwrap();
        assert!(p.thumb_from.is_none());
    }

    #[test]
    fn file_items() {
        let p = prepare(snap(Raw::Files(vec!["C:/v/a.mp4".into()]))).unwrap();
        assert_eq!(p.item.kind, "video");
        assert_eq!(p.item.text.as_deref(), Some("a.mp4"));
        let p = prepare(snap(Raw::Files(vec![
            "C:/v/a.mp4".into(),
            "C:/d/b.pdf".into(),
        ])))
        .unwrap();
        assert_eq!(p.item.kind, "file");
        assert!(p.thumb_from.is_none());
        let p = prepare(snap(Raw::Files(vec!["C:/i/foto.png".into()]))).unwrap();
        assert_eq!(p.item.kind, "file");
        assert_eq!(p.thumb_from, Some(PathBuf::from("C:/i/foto.png")));
        assert_eq!(
            files_hash(&["C:/A.txt".into()]),
            files_hash(&["c:/a.txt".into()])
        );
    }

    /// DIB = BMP file minus its 14-byte file header.
    fn dib_of(bmp: &Bitmap) -> Vec<u8> {
        bmp.encode_bmp()[14..].to_vec()
    }

    #[test]
    fn dib_roundtrip_and_dedupe_hash() {
        let px: Vec<u8> = (0..2 * 3).flat_map(|i| [i as u8, 10, 20, 255]).collect();
        let bmp = Bitmap {
            w: 2,
            h: 3,
            bgra: px,
        };
        let back = dib_to_bitmap(&dib_of(&bmp)).expect("decodes");
        assert_eq!((back.w, back.h), (2, 3));
        assert_eq!(back.bgra, bmp.bgra);
        assert_eq!(image_hash(&back), image_hash(&bmp));
        let p = prepare(snap(Raw::Dib(dib_of(&bmp)))).unwrap();
        assert_eq!(p.item.kind, "image");
        assert_eq!((p.item.width, p.item.height), (Some(2), Some(3)));
    }

    #[test]
    fn dib_bottom_up_24bpp() {
        // 1x2 bottom-up 24 bpp: rows padded to 4 bytes; last row stored first.
        let mut dib = vec![0u8; 40];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&2i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[1, 2, 3, 0]); // bottom row
        dib.extend_from_slice(&[4, 5, 6, 0]); // top row
        let b = dib_to_bitmap(&dib).unwrap();
        assert_eq!(b.bgra, vec![4, 5, 6, 255, 1, 2, 3, 255]);
        assert!(dib_to_bitmap(&dib[..30]).is_none());
    }

    #[test]
    fn zero_alpha_means_opaque() {
        let bmp = Bitmap {
            w: 1,
            h: 1,
            bgra: vec![9, 9, 9, 0],
        };
        let back = dib_to_bitmap(&dib_of(&bmp)).unwrap();
        assert_eq!(back.bgra, vec![9, 9, 9, 255]);
    }
}
