//! Timing experiment for the screen grab, run by hand:
//! `cargo test --release --lib grab_timing -- --ignored --nocapture`.
//! The grabbed pixels stay in memory and are dropped: nothing is saved or
//! printed but sizes and times. It decides nothing by itself; the app's grab
//! is `platform::capture_virtual_screen`.

use std::ffi::c_void;
use std::hint::black_box;
use std::time::Instant;

use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, ROP_CODE, SRCCOPY,
};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

use crate::platform::{self, Rect};

struct Dib {
    mem: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut c_void,
}

unsafe fn create(screen: HDC, r: Rect) -> Dib {
    let mem = CreateCompatibleDC(Some(screen));
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = r.w;
    bmi.bmiHeader.biHeight = -r.h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    let mut bits: *mut c_void = std::ptr::null_mut();
    let dib = CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).expect("CreateDIBSection");
    let old = SelectObject(mem, HGDIOBJ(dib.0));
    Dib { mem, dib, old, bits }
}

unsafe fn destroy(d: Dib) {
    SelectObject(d.mem, d.old);
    let _ = DeleteObject(HGDIOBJ(d.dib.0));
    let _ = DeleteDC(d.mem);
}

/// BitBlt into `d` and copy out opaque, as `capture_rect` does.
unsafe fn blt_and_copy(screen: HDC, d: &Dib, r: Rect, rop: ROP_CODE) -> Vec<u8> {
    BitBlt(d.mem, 0, 0, r.w, r.h, Some(screen), r.x, r.y, rop).expect("BitBlt");
    let src = std::slice::from_raw_parts(d.bits as *const u8, r.w as usize * r.h as usize * 4);
    let mut out = Vec::with_capacity(src.len());
    for p in src.chunks_exact(4) {
        out.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    out
}

unsafe fn fresh_grab(r: Rect, rop: ROP_CODE) -> Vec<u8> {
    let screen = GetDC(None);
    let d = create(screen, r);
    let px = blt_and_copy(screen, &d, r, rop);
    destroy(d);
    ReleaseDC(None, screen);
    px
}

fn timed(ms: &mut Vec<f64>, grab: impl FnOnce() -> usize) {
    let t = Instant::now();
    black_box(grab());
    ms.push(t.elapsed().as_secs_f64() * 1000.0);
}

#[test]
#[ignore = "timing, grabs the real screen"]
fn grab_timing() {
    // Physical pixels, as in the app.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let r = platform::virtual_screen();
    let (mut app, mut current, mut plain, mut reused) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    unsafe {
        let screen = GetDC(None);
        let kept = create(screen, r);
        // Warm up, and fault the kept section's pages in once.
        black_box(blt_and_copy(screen, &kept, r, SRCCOPY | CAPTUREBLT).len());
        // Interleaved, so a busy moment hits every variant alike.
        for _ in 0..10 {
            timed(&mut app, || platform::capture_rect(r).expect("grab").bgra.len());
            timed(&mut current, || fresh_grab(r, SRCCOPY | CAPTUREBLT).len());
            timed(&mut plain, || fresh_grab(r, SRCCOPY).len());
            timed(&mut reused, || blt_and_copy(screen, &kept, r, SRCCOPY | CAPTUREBLT).len());
        }
        destroy(kept);
        ReleaseDC(None, screen);
    }
    println!("virtual screen {}x{}, 10 runs each", r.w, r.h);
    for (name, mut ms) in [
        ("app grab (platform::capture_rect)", app),
        ("same calls, here", current),
        ("without CAPTUREBLT", plain),
        ("reused DIB section", reused),
    ] {
        ms.sort_by(f64::total_cmp);
        println!("{name}: median {:.1} ms, min {:.1}, max {:.1}", (ms[4] + ms[5]) / 2.0, ms[0], ms[9]);
    }
}
