//! Windows implementation of the platform layer.

#![allow(clippy::missing_safety_doc)]

use super::{Bitmap, MonitorInfo, Rect};
use anyhow::{anyhow, bail, Result};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{Runtime, WebviewWindow};
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ShellExecuteW, DROPFILES};
use windows::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

// ------------------------------------------------------------- monitors ----

fn rect_of(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// GDI device name (`\\.\DISPLAY1`) → friendly monitor name.
fn friendly_names() -> Vec<(String, String)> {
    let mut out = Vec::new();
    unsafe {
        let mut np = 0u32;
        let mut nm = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return out;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None)
            != ERROR_SUCCESS
        {
            return out;
        }
        paths.truncate(np as usize);
        for p in &paths {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            tgt.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            tgt.header.adapterId = p.targetInfo.adapterId;
            tgt.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            let gdi = from_wide(&src.viewGdiDeviceName);
            let name = from_wide(&tgt.monitorFriendlyDeviceName);
            if !name.trim().is_empty() {
                out.push((gdi, name));
            }
        }
    }
    out
}

unsafe extern "system" fn enum_monitor(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let list = &mut *(data.0 as *mut Vec<(HMONITOR, MONITORINFOEXW)>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut MONITORINFO).as_bool() {
        list.push((hmon, info));
    }
    BOOL(1)
}

/// Friendly names with the time they were queried. DisplayConfig queries cost
/// milliseconds, so names are cached (see `cached_friendly_names`).
static NAME_CACHE: parking_lot::Mutex<Option<(std::time::Instant, Vec<(String, String)>)>> =
    parking_lot::Mutex::new(None);

/// DisplayConfig queries cost milliseconds; hotkey paths call `monitors()`
/// often. Names only change when displays change, so cache them and refresh
/// when a GDI device is unknown or the cache is older than 30 s.
fn cached_friendly_names(raw: &[(HMONITOR, MONITORINFOEXW)]) -> Vec<(String, String)> {
    use std::time::Duration;
    let mut guard = NAME_CACHE.lock();
    if let Some((at, names)) = guard.as_ref() {
        let all_known = raw.iter().all(|(_, info)| {
            let id = from_wide(&info.szDevice);
            names.iter().any(|(g, _)| g.eq_ignore_ascii_case(&id))
        });
        if all_known && at.elapsed() < Duration::from_secs(30) {
            return names.clone();
        }
    }
    let names = friendly_names();
    *guard = Some((std::time::Instant::now(), names.clone()));
    names
}

fn enum_raw_monitors() -> Vec<(HMONITOR, MONITORINFOEXW)> {
    let mut raw: Vec<(HMONITOR, MONITORINFOEXW)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_monitor), LPARAM(&mut raw as *mut _ as isize));
    }
    raw
}

/// Monitor list from one enumeration; `names` are `(GDI device, friendly name)`.
fn build_monitors(raw: &[(HMONITOR, MONITORINFOEXW)], names: &[(String, String)]) -> Vec<MonitorInfo> {
    let mut out: Vec<MonitorInfo> = raw
        .iter()
        .enumerate()
        .map(|(i, (hmon, info))| {
            let id = from_wide(&info.szDevice);
            let mut dx = 96u32;
            let mut dy = 96u32;
            unsafe {
                let _ = GetDpiForMonitor(*hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            }
            let name = names
                .iter()
                .find(|(g, _)| g.eq_ignore_ascii_case(&id))
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| format!("Pantalla {}", i + 1));
            MonitorInfo {
                id,
                name,
                rect: rect_of(&info.monitorInfo.rcMonitor),
                work: rect_of(&info.monitorInfo.rcWork),
                scale: dx as f64 / 96.0,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                index: i,
            }
        })
        .collect();
    // Same friendly name twice (two identical monitors) → add the number.
    let dupes: Vec<String> = out
        .iter()
        .filter(|m| out.iter().filter(|o| o.name == m.name).count() > 1)
        .map(|m| m.name.clone())
        .collect();
    for m in out.iter_mut() {
        if dupes.contains(&m.name) {
            m.name = format!("{} ({})", m.name, m.index + 1);
        }
    }
    out
}

pub fn monitors() -> Vec<MonitorInfo> {
    let raw = enum_raw_monitors();
    let names = cached_friendly_names(&raw);
    build_monitors(&raw, &names)
}

/// Same list as `monitors()` (ids, rects, work areas, scale, primary, order)
/// without the DisplayConfig name query. Names come from the cache when it
/// has them, otherwise they are the "Pantalla N" fallback; the cache is never
/// refreshed here. For callers that only place windows.
pub fn monitors_geometry() -> Vec<MonitorInfo> {
    let raw = enum_raw_monitors();
    let names = NAME_CACHE.lock().as_ref().map(|(_, n)| n.clone()).unwrap_or_default();
    build_monitors(&raw, &names)
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn virtual_screen() -> Rect {
    unsafe {
        Rect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

// --------------------------------------------------------------- screen ----

/// Grab a rectangle of the screen (physical px) with one BitBlt.
/// `CAPTUREBLT` includes layered windows (menus, tooltips) like Lightshot.
pub fn capture_rect(r: Rect) -> Result<Bitmap> {
    if r.w <= 0 || r.h <= 0 {
        bail!("empty capture rect");
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            bail!("GetDC failed");
        }
        let mem = CreateCompatibleDC(Some(screen));
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = r.w;
        bmi.bmiHeader.biHeight = -r.h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0);
        let dib = match dib {
            Ok(d) => d,
            Err(e) => {
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                bail!("CreateDIBSection: {e}");
            }
        };
        let old = SelectObject(mem, HGDIOBJ(dib.0));
        let blt = BitBlt(mem, 0, 0, r.w, r.h, Some(screen), r.x, r.y, SRCCOPY | CAPTUREBLT);
        let len = (r.w as usize) * (r.h as usize) * 4;
        // One pass: copy and make opaque in the same loop (no zero-filled
        // buffer, no second walk over ~45 MB).
        let bgra = if blt.is_ok() && !bits.is_null() {
            opaque_copy(std::slice::from_raw_parts(bits as *const u8, len))
        } else {
            Vec::new()
        };
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        blt.map_err(|e| anyhow!("BitBlt: {e}"))?;
        Ok(Bitmap { w: r.w as u32, h: r.h as u32, bgra })
    }
}

/// The thumbnail Explorer shows for a file (a video frame, for videos),
/// about `size` px. None when Windows has no thumbnail for it.
pub fn shell_thumbnail(p: &std::path::Path, size: i32) -> Option<Bitmap> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let path = wide(&p.to_string_lossy());
        let bmp = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(path.as_ptr()), None)
            .and_then(|f| f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK))
            .ok()
            .and_then(|h| {
                let px = hbitmap_pixels(h);
                let _ = DeleteObject(HGDIOBJ(h.0));
                px
            });
        if init.is_ok() {
            CoUninitialize();
        }
        bmp
    }
}

/// Pixels of a GDI bitmap, made opaque.
unsafe fn hbitmap_pixels(h: HBITMAP) -> Option<Bitmap> {
    let mut info = BITMAP::default();
    if GetObjectW(HGDIOBJ(h.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut c_void)) == 0 {
        return None;
    }
    let (w, ht) = (info.bmWidth, info.bmHeight.abs());
    if w <= 0 || ht <= 0 {
        return None;
    }
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -ht; // top-down
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    let mut buf = vec![0u8; (w as usize) * (ht as usize) * 4];
    let dc = GetDC(None);
    let lines = GetDIBits(dc, h, 0, ht as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut bmi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    (lines > 0).then(|| Bitmap { w: w as u32, h: ht as u32, bgra: opaque_copy(&buf) })
}

/// Copy GDI pixels (BGRA, alpha left at 0) into a fresh buffer with alpha
/// forced to 255, in a single pass over the data.
fn opaque_copy(src: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(src.len());
    let dst = out.spare_capacity_mut();
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        d[0].write(s[0]);
        d[1].write(s[1]);
        d[2].write(s[2]);
        d[3].write(255);
    }
    // SAFETY: the zip above initialized every 4-byte pixel, i.e. `src.len() / 4 * 4` bytes.
    unsafe { out.set_len(src.len() / 4 * 4) };
    out
}

#[cfg(test)]
mod grab_tests {
    use super::opaque_copy;

    #[test]
    fn copies_pixels_and_sets_alpha() {
        let src = [1u8, 2, 3, 0, 4, 5, 6, 7, 8, 9, 10, 0];
        assert_eq!(opaque_copy(&src), vec![1, 2, 3, 255, 4, 5, 6, 255, 8, 9, 10, 255]);
        assert!(opaque_copy(&[]).is_empty());
    }
}

/// Grab the whole virtual desktop in one call — every monitor frozen at the
/// same instant. Returns the bitmap and its virtual-desktop origin.
pub fn capture_virtual_screen() -> Result<(Rect, Bitmap)> {
    let vs = virtual_screen();
    Ok((vs, capture_rect(vs)?))
}

// -------------------------------------------------------------- windows ----

pub fn hwnd_of<R: Runtime>(w: &WebviewWindow<R>) -> isize {
    w.hwnd().map(|h| h.0 as isize).unwrap_or(0)
}

fn h(v: isize) -> HWND {
    HWND(v as *mut c_void)
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

const SHELL_CLASSES: [&str; 6] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland"];

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The class name of a window ("" when it cannot be read).
pub fn window_class(hwnd: isize) -> String {
    class_name(h(hwnd))
}

/// What we need to judge a window as a paste target.
pub fn window_info(hwnd: isize) -> Option<super::WindowInfo> {
    if !window_exists(hwnd) {
        return None;
    }
    unsafe {
        let w = h(hwnd);
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let mut cloaked = 0u32;
        let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
            w,
            windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        let app = IsWindowVisible(w).as_bool()
            && !IsIconic(w).as_bool()
            && cloaked == 0
            && ex & WS_EX_TOOLWINDOW.0 == 0
            && pid != GetCurrentProcessId()
            && !SHELL_CLASSES.contains(&class_name(w).as_str());
        let mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        let fullscreen = GetMonitorInfoW(mon, &mut mi).as_bool()
            && GetWindowRect(w, &mut r).is_ok()
            && r.left <= mi.rcMonitor.left
            && r.top <= mi.rcMonitor.top
            && r.right >= mi.rcMonitor.right
            && r.bottom >= mi.rcMonitor.bottom;
        Some(super::WindowInfo { hwnd, app, fullscreen, monitor: mon.0 as isize })
    }
}

/// The top-level window under the mouse pointer.
pub fn window_under_cursor() -> isize {
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_err() {
            return 0;
        }
        let w = WindowFromPoint(p);
        if w.0.is_null() {
            return 0;
        }
        GetAncestor(w, GA_ROOT).0 as isize
    }
}

/// The highest app window in z-order (what is on top on screen).
pub fn topmost_app_window() -> isize {
    unsafe {
        let mut w = GetTopWindow(None).unwrap_or_default();
        for _ in 0..512 {
            if w.0.is_null() {
                break;
            }
            if window_info(w.0 as isize).is_some_and(|i| i.app) {
                return w.0 as isize;
            }
            w = GetWindow(w, GW_HWNDNEXT).unwrap_or_default();
        }
        0
    }
}

pub fn window_exists(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { IsWindow(Some(h(hwnd))).as_bool() }
}

/// Executable name of the process owning `hwnd`, e.g. `chrome.exe`.
pub fn window_process_name(hwnd: isize) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h(hwnd), Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let res = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size);
        let _ = CloseHandle(proc);
        res.ok()?;
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        Path::new(&full).file_name().map(|s| s.to_string_lossy().to_string())
    }
}

/// Whether the process behind `proc` runs elevated, read from its token.
/// `None` when the token cannot be opened or read.
fn process_elevated(proc: HANDLE) -> Option<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(proc, windows::Win32::Security::TOKEN_QUERY, &mut token).ok()?;
        let mut elevation = windows::Win32::Security::TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let res = windows::Win32::Security::GetTokenInformation(
            token,
            windows::Win32::Security::TokenElevation,
            Some(&mut elevation as *mut _ as *mut c_void),
            std::mem::size_of::<windows::Win32::Security::TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        res.ok()?;
        Some(elevation.TokenIsElevated != 0)
    }
}

/// Whether this process runs elevated. `None` when it cannot be read.
pub fn own_elevated() -> Option<bool> {
    process_elevated(unsafe { GetCurrentProcess() })
}

/// Whether the process owning `hwnd` runs elevated. `None` when unreadable.
fn window_elevated(hwnd: isize) -> Option<bool> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h(hwnd), Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let elevated = process_elevated(proc);
        let _ = CloseHandle(proc);
        elevated
    }
}

/// Whether a Ctrl+V sent from here would be dropped by `hwnd`: its process is
/// elevated and this one is not. False whenever either side cannot be read,
/// so the paste goes out as it always did.
pub fn input_blocked(hwnd: isize) -> bool {
    super::elevation_blocks(window_elevated(hwnd), own_elevated())
}

pub fn window_title(hwnd: isize) -> String {
    unsafe {
        let mut buf = vec![0u16; 512];
        let n = GetWindowTextW(h(hwnd), &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Bring `hwnd` to the foreground reliably (works around the foreground lock
/// without flashing the taskbar or activating menu bars).
pub fn focus_window(hwnd: isize) -> bool {
    if !window_exists(hwnd) {
        return false;
    }
    unsafe {
        let target = h(hwnd);
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        if GetForegroundWindow() == target {
            return true;
        }
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(target);
        let mut ok = SetForegroundWindow(target).as_bool();
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
        if !ok {
            // Alt + an unassigned key: grants foreground rights without
            // toggling the target's menu bar (plain Alt would).
            send(&[
                key_input(VK_MENU, false),
                key_input(VIRTUAL_KEY(0xE8), false),
                key_input(VIRTUAL_KEY(0xE8), true),
                key_input(VK_MENU, true),
            ]);
            ok = SetForegroundWindow(target).as_bool();
        }
        ok || GetForegroundWindow() == target
    }
}

fn ex_style(hwnd: isize) -> isize {
    unsafe { GetWindowLongPtrW(h(hwnd), GWL_EXSTYLE) }
}

fn set_ex_style(hwnd: isize, style: isize) {
    unsafe {
        SetWindowLongPtrW(h(hwnd), GWL_EXSTYLE, style);
    }
}

/// Clicking the window never steals focus from the app the user is typing in.
pub fn set_no_activate<R: Runtime>(w: &WebviewWindow<R>, on: bool) {
    let hwnd = hwnd_of(w);
    if hwnd == 0 {
        return;
    }
    let s = ex_style(hwnd);
    let flag = WS_EX_NOACTIVATE.0 as isize;
    set_ex_style(hwnd, if on { s | flag } else { s & !flag });
}

/// Hide from Alt+Tab and the taskbar.
pub fn set_tool_window<R: Runtime>(w: &WebviewWindow<R>) {
    let hwnd = hwnd_of(w);
    if hwnd == 0 {
        return;
    }
    let s = ex_style(hwnd);
    set_ex_style(hwnd, (s | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
}

/// Show topmost without activating (dictation folder, toasts, recording bar).
pub fn show_no_activate<R: Runtime>(w: &WebviewWindow<R>) {
    webview_shown(w);
    let hwnd = hwnd_of(w);
    if hwnd == 0 {
        let _ = w.show();
        return;
    }
    unsafe {
        let _ = ShowWindow(h(hwnd), SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            h(hwnd),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

// ------------------------------------------------ hidden webview rest ----

// A webview hidden for a while (crate::power::hidden_grace) is put to rest:
// its engine is told the page is not on screen (no frames, no animations,
// slow timers) and to trim its memory (WebView2 MemoryUsageTargetLevel=Low).
// Short hides (popups, toasts, dictations in a row) never pay the cost of
// waking up. The windows built on use in every level
// (crate::power::always_on_demand) are closed instead.

/// How long a show waits for the engine to hear the wake of a resting page.
/// Immediate on the UI thread; bounded everywhere else.
const WAKE_WAIT: Duration = Duration::from_millis(40);

static REST: parking_lot::Mutex<Option<super::rest::RestBook>> = parking_lot::Mutex::new(None);

fn rest_book<T>(f: impl FnOnce(&mut super::rest::RestBook) -> T) -> T {
    f(REST.lock().get_or_insert_with(Default::default))
}

/// `LIGHTSPER_KEEP_PAGES_AWAKE` (any value) keeps hidden pages visible to
/// their engine, as before 0.5.9: only their memory is trimmed. A switch for
/// telling this behaviour apart from another cause in the field.
fn pages_may_sleep() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LIGHTSPER_KEEP_PAGES_AWAKE").is_none())
}

fn set_memory_low(core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows::core::Interface;
    let Ok(core19) = core.cast::<ICoreWebView2_19>() else { return };
    let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    unsafe {
        let _ = core19.SetMemoryUsageTargetLevel(level);
    }
}

/// Apply the rest decided by the timer of hide `ticket`, on the UI thread.
fn put_to_rest<R: Runtime>(w: &WebviewWindow<R>, ticket: u64) {
    let label = w.label().to_string();
    let hwnd = hwnd_of(w);
    let close = w.clone();
    let _ = w.with_webview(move |pw| unsafe {
        // Decided on a timer: a show since then wins, and a window that is on
        // screen is never put to rest, whoever showed it.
        if !rest_book(|b| b.still_due(&label, ticket)) {
            return;
        }
        if hwnd != 0 && IsWindowVisible(h(hwnd)).as_bool() {
            rest_book(|b| b.skipped(&label, ticket));
            return;
        }
        // A capture overlay that grew to its monitor is closed and built again
        // tiny (see power::recycles_when_hidden).
        let recycle = hwnd != 0 && crate::power::recycles_when_hidden(&label, window_width(hwnd));
        if recycle || crate::power::closes_when_hidden(crate::power::level(), &label) {
            // Freed for good; it is built again on its next use. Checked again
            // in the same UI-thread step as the close, so a show that came in
            // between wins and nothing on screen is ever closed.
            use tauri::Manager as _;
            let w = close.clone();
            let _ = close.app_handle().run_on_main_thread(move || {
                let hwnd = hwnd_of(&w);
                if !rest_book(|b| b.still_due(&label, ticket)) {
                    return;
                }
                let on_screen = hwnd != 0 && IsWindowVisible(h(hwnd)).as_bool();
                let recording = crate::recording::running();
                // Never rebuilt while a capture is on: it may be about to show it.
                let busy = recycle && crate::capture::session_on();
                if busy || on_screen || !(recycle || crate::power::may_close_now(crate::power::level(), &label, recording)) {
                    rest_book(|b| b.skipped(&label, ticket));
                    if busy && !on_screen {
                        webview_hidden(&w);
                        return;
                    }
                    if !on_screen && crate::power::close_again_later(crate::power::level(), &label, recording) {
                        webview_hidden(&w);
                    }
                    return;
                }
                if rest_book(|b| b.close(&label, ticket)) {
                    let _ = w.destroy();
                }
            });
            return;
        }
        let controller = pw.controller();
        if pages_may_sleep() {
            let _ = controller.SetIsVisible(false);
        }
        if let Ok(core) = controller.CoreWebView2() {
            set_memory_low(&core, true);
        }
    });
}

/// Outer width of a window, in physical px (0 when unknown).
fn window_width(hwnd: isize) -> i32 {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe {
        if GetWindowRect(h(hwnd), &mut r).is_ok() {
            r.right - r.left
        } else {
            0
        }
    }
}

/// The window was hidden: its page goes to rest if it stays hidden.
fn webview_hidden<R: Runtime>(w: &WebviewWindow<R>) {
    let label = w.label().to_string();
    let ticket = rest_book(|b| b.hidden(&label));
    let w = w.clone();
    // A timer on the async runtime, not an OS thread parked for 20 s on every
    // hide (toasts and popups hide often).
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(crate::power::hidden_grace(crate::power::level(), &label)).await;
            if !rest_book(|b| b.current(&label, ticket)) {
                return;
            }
            // A page that has not reported ready yet still needs its frames
            // to finish loading (the ready signal waits on two of them), and
            // the toast and click rings are only shown once it is ready.
            if crate::winmgr::is_ready(&label) {
                break;
            }
        }
        if rest_book(|b| b.due(&label, ticket)) {
            put_to_rest(&w, ticket);
        }
    });
}

/// The page is about to reload after its renderer died: it must load awake,
/// then rest again if its window stays hidden.
pub fn wake_for_reload<R: Runtime>(w: &WebviewWindow<R>) {
    webview_shown(w);
    let hwnd = hwnd_of(w);
    if hwnd == 0 || !unsafe { IsWindowVisible(h(hwnd)) }.as_bool() {
        webview_hidden(w);
    }
}

/// A window built hidden (prewarmed) rests like one that was hidden after
/// use, unless it is shown within the grace period.
pub fn trim_when_idle<R: Runtime>(w: &WebviewWindow<R>) {
    webview_hidden(w);
}

/// The window is about to show: its page is visible to the engine again and
/// back to the normal memory target. Every show goes through here first, so
/// a window on screen is never left resting.
fn webview_shown<R: Runtime>(w: &WebviewWindow<R>) {
    wake_page(w).wait();
}

/// `webview_shown` without the wait: for a window that shows a little later
/// (the capture overlays, woken before the screen grab). The caller waits on
/// the result right before showing it.
pub fn wake_page<R: Runtime>(w: &WebviewWindow<R>) -> super::PageWake {
    let was_resting = rest_book(|b| b.shown(w.label()));
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let _ = w.with_webview(move |pw| unsafe {
        let controller = pw.controller();
        // Always, not only after a rest: cheap, and it cannot leave a page
        // asleep on screen if the bookkeeping were ever wrong.
        let _ = controller.SetIsVisible(true);
        if was_resting {
            if let Ok(core) = controller.CoreWebView2() {
                set_memory_low(&core, false);
            }
        }
        let _ = tx.send(());
    });
    // Off the UI thread the wake is queued: waiting lets it land before the
    // window appears, so the window never shows without its page.
    super::PageWake(was_resting.then_some((rx, WAKE_WAIT)))
}

/// Windows "Text size" setting (HKCU\Software\Microsoft\Accessibility).
pub fn text_scale() -> f64 {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key = wide("Software\\Microsoft\\Accessibility");
    let name = wide("TextScaleFactor");
    let mut value = 100u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if r != ERROR_SUCCESS {
        value = 100;
    }
    super::text_scale_from_percent(value)
}

/// Windows "app mode" is light (Settings > Personalization > Colors).
pub fn apps_use_light_theme() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    r == ERROR_SUCCESS && value == 1
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Command of the HKCU Run entry `name` (start with Windows), if any.
pub fn run_entry(name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let key = wide(RUN_KEY);
    let name = wide(name);
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Set the HKCU Run entry `name` to `command`.
pub fn set_run_entry(name: &str, command: &str) -> Result<()> {
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let key = wide(RUN_KEY);
    let name = wide(name);
    let data = wide(command);
    let r = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr() as *const c_void),
            (data.len() * 2) as u32,
        )
    };
    if r != ERROR_SUCCESS {
        bail!("RegSetKeyValueW failed: {}", r.0);
    }
    Ok(())
}

const STARTUP_APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Raw Task Manager state (Startup apps) of the HKCU Run entry `name`.
pub fn startup_approved(name: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
    let key = wide(STARTUP_APPROVED_KEY);
    let name = wide(name);
    let mut buf = [0u8; 64];
    let mut size = buf.len() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    Some(buf[..size as usize].to_vec())
}

/// Clip a window to `r`: outside it the window is neither drawn nor clickable.
/// Unlike `set_ignore_cursor_events`, this never touches tao's window flags,
/// so it cannot hide a window shown with `show_no_activate`.
/// `style` without the title bar and frame bits.
fn without_caption(style: u32) -> u32 {
    style & !(WS_CAPTION | WS_SYSMENU | WS_SIZEBOX | WS_MAXIMIZEBOX | WS_MINIMIZEBOX).0
}

pub fn set_window_region<R: Runtime>(w: &WebviewWindow<R>, r: super::Region) {
    let hwnd = hwnd_of(w);
    if hwnd == 0 {
        return;
    }
    unsafe {
        let rgn = match r {
            super::Region::Full => None,
            super::Region::Empty => Some(CreateRectRgn(0, 0, 0, 0)),
            super::Region::Ring { outer, inner } => {
                let o = CreateRectRgn(outer.x, outer.y, outer.right(), outer.bottom());
                let i = CreateRectRgn(inner.x, inner.y, inner.right(), inner.bottom());
                let _ = CombineRgn(Some(o), Some(o), Some(i), RGN_DIFF);
                let _ = DeleteObject(i.into());
                Some(o)
            }
        };
        // tao keeps a hidden caption on undecorated windows; with a region
        // set, Windows may paint it (a white "Lightsper" title strip). Drop
        // it, every time: tao re-applies its styles when its flags change.
        let style = GetWindowLongW(h(hwnd), GWL_STYLE) as u32;
        let bare = without_caption(style);
        if bare != style {
            SetWindowLongW(h(hwnd), GWL_STYLE, bare as i32);
            let _ = SetWindowPos(
                h(hwnd),
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        // On success the system owns the region; on failure we still do.
        // No redraw: it erases WebView2's child window to white, which stays
        // visible until the page paints a new frame (a white flash). The
        // content is composited, so nothing needs repainting.
        if SetWindowRgn(h(hwnd), rgn, false) == 0 {
            log::warn!("SetWindowRgn({r:?}) failed: {:?}", GetLastError());
            if let Some(g) = rgn {
                let _ = DeleteObject(g.into());
            }
        }
    }
}

/// Hide a window, whichever way it was shown. Tauri tracks visibility itself
/// and skips `hide()` when it thinks the window is already hidden, which is
/// the case after `show_no_activate` (raw `ShowWindow`). So hide through
/// Tauri first (keeps its state in sync for a later `show()`), then for real.
pub fn hide_window<R: Runtime>(w: &WebviewWindow<R>) {
    let _ = w.hide();
    webview_hidden(w);
    let hwnd = hwnd_of(w);
    if hwnd != 0 {
        unsafe {
            let _ = ShowWindow(h(hwnd), SW_HIDE);
        }
    }
}

/// Show, raise and focus one of our windows (capture overlay, panels).
pub fn show_and_focus<R: Runtime>(w: &WebviewWindow<R>) {
    webview_shown(w);
    let _ = w.show();
    let hwnd = hwnd_of(w);
    if hwnd != 0 {
        focus_window(hwnd);
    }
    let _ = w.set_focus();
}

/// The running Windows version as (major, minor, build). `RtlGetVersion`
/// reports the real one even without a compatibility manifest.
pub fn os_version() -> Option<(u32, u32, u32)> {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }
    let mut info = OsVersionInfoW {
        size: std::mem::size_of::<OsVersionInfoW>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        csd: [0; 128],
    };
    // SAFETY: `info` is a valid, correctly sized OSVERSIONINFOW; the call only fills it.
    let status = unsafe { RtlGetVersion(&mut info) };
    (status == 0).then_some((info.major, info.minor, info.build))
}

/// Keep the window out of screenshots and recordings (WDA_EXCLUDEFROMCAPTURE).
/// Only where Windows supports it, and only if it took: an older build would
/// show the window as a black box in every capture, which is worse than
/// letting it appear.
pub fn exclude_from_capture<R: Runtime>(w: &WebviewWindow<R>, on: bool) {
    let hwnd = hwnd_of(w);
    if hwnd == 0 {
        return;
    }
    let build = os_version().map_or(0, |v| v.2);
    unsafe {
        if !on || !super::capture_exclusion_supported(build) {
            let _ = SetWindowDisplayAffinity(h(hwnd), WDA_NONE);
            return;
        }
        let set = SetWindowDisplayAffinity(h(hwnd), WDA_EXCLUDEFROMCAPTURE);
        let mut applied = 0u32;
        let read = GetWindowDisplayAffinity(h(hwnd), &mut applied);
        if set.is_err() || read.is_err() || applied != WDA_EXCLUDEFROMCAPTURE.0 {
            log::warn!("capture: Windows did not exclude a window from captures (build {build}); leaving it visible");
            let _ = SetWindowDisplayAffinity(h(hwnd), WDA_NONE);
        }
    }
}

/// Move/resize in physical pixels without activating.
pub fn set_window_rect<R: Runtime>(w: &WebviewWindow<R>, r: Rect) {
    let hwnd = hwnd_of(w);
    if hwnd == 0 {
        let _ = w.set_position(tauri::PhysicalPosition::new(r.x, r.y));
        let _ = w.set_size(tauri::PhysicalSize::new(r.w as u32, r.h as u32));
        return;
    }
    unsafe {
        let _ = SetWindowPos(h(hwnd), None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

// ---------------------------------------------------------------- input ----

const MODIFIERS: [VIRTUAL_KEY; 7] = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_LMENU, VK_RMENU];

fn modifier_down() -> Option<VIRTUAL_KEY> {
    MODIFIERS.iter().copied().find(|vk| unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 })
}

/// Wait until the user releases hotkey modifiers (so our Ctrl+V does not
/// become Ctrl+Alt+Shift+V). Returns false on timeout.
pub fn wait_modifiers_released(timeout: Duration) -> bool {
    let start = Instant::now();
    while modifier_down().is_some() {
        if start.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    true
}

/// An unassigned virtual key: apps ignore it.
const VK_MASK: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Call when a global hotkey fires. The hotkey's letter is swallowed, so the
/// foreground app sees Alt (or Win) pressed and released alone, which opens
/// its menu (or the Start menu) and then eats the next keystrokes, our Ctrl+V
/// included. A harmless key while the modifier is still down prevents that.
pub fn mask_menu_key() {
    let down = |vk: VIRTUAL_KEY| unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };
    if [VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(down) {
        send(&[key_input(VK_MASK, false), key_input(VK_MASK, true)]);
    }
}

/// Whether a released key is Alt or Win (left/right as the hook reports them).
pub(crate) fn is_menu_modifier(vk: u16) -> bool {
    matches!(vk, 0x12 | 0xA4 | 0xA5 | 0x5B | 0x5C)
}

static MASK_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Also mask the modifier's release. Holding Alt after the hotkey lets key
/// repeat send more lone Alt presses, so the release still opens the app's
/// menu and the paste that follows is lost. Like AutoHotkey's menu mask key,
/// the real Alt/Win release is held back and replayed right after a harmless
/// key, then the keyboard hook is removed again.
pub fn arm_menu_mask_on_release() {
    use std::sync::atomic::Ordering;
    let down = |vk: VIRTUAL_KEY| unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 };
    if ![VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(down) {
        return;
    }
    MASK_ARMED.store(true, Ordering::SeqCst);
    super::kbhook::set_handler(
        "menu-mask",
        Some(std::sync::Arc::new(|ev: super::kbhook::KeyEvent| {
            if ev.down || !is_menu_modifier(ev.vk) || !MASK_ARMED.swap(false, Ordering::SeqCst) {
                return false;
            }
            let mut up = key_input(VIRTUAL_KEY(ev.vk), true);
            if matches!(ev.vk, 0xA5 | 0x5B | 0x5C) {
                unsafe { up.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
            }
            send(&[key_input(VK_MASK, false), key_input(VK_MASK, true), up]);
            // Not from inside the hook: removing a handler takes the lock the hook
            // holds. A hotkey pressed meanwhile re-arms the mask: keep its handler.
            std::thread::spawn(|| super::kbhook::remove_handler_unless("menu-mask", || MASK_ARMED.load(Ordering::SeqCst)));
            true
        })),
    );
}

/// Whether the foreground window's thread is in menu mode (keys go to a menu).
fn foreground_in_menu() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).is_ok() && (info.flags.0 & GUI_INMENUMODE.0) != 0
    }
}

/// Send exactly one Ctrl+V to the focused control. Answers how long it waited
/// for the keys of the hotkey to go up (latency log).
pub fn send_paste() -> Duration {
    if foreground_in_menu() {
        log::warn!("paste: the target window is in menu mode");
    }
    let held = modifier_down();
    let t0 = Instant::now();
    if !wait_modifiers_released(Duration::from_millis(1200)) {
        // Still held: lift them logically so the paste is a clean Ctrl+V.
        let ups: Vec<INPUT> = MODIFIERS.iter().map(|vk| key_input(*vk, true)).collect();
        send(&ups);
    }
    let waited = t0.elapsed();
    let keys = [
        key_input(VK_CONTROL, false),
        key_input(VK_V, false),
        key_input(VK_V, true),
        key_input(VK_CONTROL, true),
    ];
    let sent = unsafe { SendInput(&keys, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != keys.len() {
        // Blocked: an elevated window in front, or the secure desktop.
        log::warn!("paste: SendInput sent {sent} of {} keys ({:?})", keys.len(), windows::core::Error::from_thread());
    } else {
        log::info!("paste: Ctrl+V sent (held at start: {:?})", held.map(|v| v.0));
    }
    waited
}

/// Send exactly one Ctrl+C to the focused control ("Editar con la voz"
/// copies the selection). Like the paste, modifiers still down from the
/// hotkey are waited for, then lifted.
pub fn send_copy() {
    if !wait_modifiers_released(Duration::from_millis(1200)) {
        let ups: Vec<INPUT> = MODIFIERS.iter().map(|vk| key_input(*vk, true)).collect();
        send(&ups);
    }
    let keys = [
        key_input(VK_CONTROL, false),
        key_input(VK_C, false),
        key_input(VK_C, true),
        key_input(VK_CONTROL, true),
    ];
    let sent = unsafe { SendInput(&keys, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != keys.len() {
        log::warn!("copy: SendInput sent {sent} of {} keys ({:?})", keys.len(), windows::core::Error::from_thread());
    }
}

/// Virtual key for a KeyboardEvent.code name (the same table global-hotkey uses).
pub fn vk_for_code(code: &str) -> Option<u16> {
    let c = code;
    if let Some(l) = c.strip_prefix("Key") {
        let ch = l.chars().next()?;
        if l.len() == 1 && ch.is_ascii_uppercase() {
            return Some(ch as u16);
        }
    }
    if let Some(d) = c.strip_prefix("Digit") {
        let n: u16 = d.parse().ok()?;
        return (n <= 9).then_some(0x30 + n);
    }
    if let Some(d) = c.strip_prefix("Numpad") {
        if let Ok(n) = d.parse::<u16>() {
            return (n <= 9).then_some(0x60 + n);
        }
    }
    if let Some(f) = c.strip_prefix('F') {
        if let Ok(n) = f.parse::<u16>() {
            return (1..=24).contains(&n).then_some(0x70 + n - 1);
        }
    }
    Some(match c {
        "Space" => 0x20,
        "Enter" => 0x0D,
        "Tab" => 0x09,
        "Backspace" => 0x08,
        "Delete" => 0x2E,
        "Insert" => 0x2D,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "ArrowUp" => 0x26,
        "ArrowDown" => 0x28,
        "ArrowLeft" => 0x25,
        "ArrowRight" => 0x27,
        "PrintScreen" => 0x2C,
        "ScrollLock" => 0x91,
        "Pause" => 0x13,
        "Escape" => 0x1B,
        "Backquote" => 0xC0,
        "Minus" => 0xBD,
        "Equal" => 0xBB,
        "BracketLeft" => 0xDB,
        "BracketRight" => 0xDD,
        "Backslash" => 0xDC,
        "Semicolon" => 0xBA,
        "Quote" => 0xDE,
        "Comma" => 0xBC,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        "IntlBackslash" => 0xE2,
        "NumpadAdd" => 0x6B,
        "NumpadSubtract" => 0x6D,
        "NumpadMultiply" => 0x6A,
        "NumpadDivide" => 0x6F,
        "NumpadDecimal" => 0x6E,
        "NumpadEnter" => 0x0D,
        "CapsLock" => 0x14,
        "NumLock" => 0x90,
        "AudioVolumeMute" => 0xAD,
        "AudioVolumeDown" => 0xAE,
        "AudioVolumeUp" => 0xAF,
        "MediaTrackNext" => 0xB0,
        "MediaTrackPrevious" => 0xB1,
        "MediaStop" => 0xB2,
        "MediaPlayPause" => 0xB3,
        "MediaPlay" => 0xFA,
        "MediaPause" => 0x13,
        // NumpadEqual stays out: global-hotkey maps it to VK_E.
        _ => return None,
    })
}

/// Does the current keyboard layout have a physical key for this code's
/// virtual key? (Layout-dependent keys like Backquote can be missing.)
pub fn key_exists(code: &str) -> bool {
    let Some(vk) = vk_for_code(code) else { return false };
    unsafe {
        let layout = GetKeyboardLayout(0);
        MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC, Some(layout)) != 0
    }
}

/// Is a physical key currently held? (`vk` virtual key code)
pub fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

#[cfg(test)]
mod key_table_tests {
    use super::{key_exists, vk_for_code};

    // global-hotkey registers these with the same virtual keys
    // (platform_impl/windows/mod.rs). Missing here, the shortcut field said
    // "Esa tecla no existe en tu teclado" for Caps Lock or a volume key.
    #[test]
    fn lock_num_enter_and_media_keys_have_the_virtual_key_global_hotkey_uses() {
        assert_eq!(vk_for_code("CapsLock"), Some(0x14));
        assert_eq!(vk_for_code("NumLock"), Some(0x90));
        assert_eq!(vk_for_code("NumpadEnter"), Some(0x0D));
        assert_eq!(vk_for_code("AudioVolumeMute"), Some(0xAD));
        assert_eq!(vk_for_code("AudioVolumeDown"), Some(0xAE));
        assert_eq!(vk_for_code("AudioVolumeUp"), Some(0xAF));
        assert_eq!(vk_for_code("MediaTrackNext"), Some(0xB0));
        assert_eq!(vk_for_code("MediaTrackPrevious"), Some(0xB1));
        assert_eq!(vk_for_code("MediaStop"), Some(0xB2));
        assert_eq!(vk_for_code("MediaPlayPause"), Some(0xB3));
        assert_eq!(vk_for_code("MediaPlay"), Some(0xFA));
        assert_eq!(vk_for_code("MediaPause"), Some(0x13));
    }

    #[test]
    fn caps_lock_is_a_key_this_keyboard_has() {
        assert!(key_exists("CapsLock"));
    }

    #[test]
    fn keys_already_in_the_table_keep_their_virtual_keys() {
        assert_eq!(vk_for_code("Enter"), Some(0x0D));
        assert_eq!(vk_for_code("Pause"), Some(0x13));
        assert_eq!(vk_for_code("Numpad7"), Some(0x67));
        assert_eq!(vk_for_code("NumpadAdd"), Some(0x6B));
        assert_eq!(vk_for_code("KeyA"), Some(0x41));
        assert_eq!(vk_for_code("Digit5"), Some(0x35));
        assert_eq!(vk_for_code("F24"), Some(0x87));
        assert_eq!(vk_for_code("Backquote"), Some(0xC0));
        // global-hotkey maps NumpadEqual to VK_E: it stays out of the table.
        assert_eq!(vk_for_code("NumpadEqual"), None);
        assert_eq!(vk_for_code("NoSuchKey"), None);
    }
}

// ------------------------------------------------------------ clipboard ----

fn open_clipboard() -> Result<()> {
    // Another app may hold the clipboard for a few ms; retry briefly.
    for _ in 0..25 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    bail!("the clipboard is busy")
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn register_format(name: &str) -> u32 {
    let w = wide(name);
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

unsafe fn put_bytes(format: u32, bytes: &[u8]) -> Result<()> {
    let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
    let ptr = GlobalLock(mem) as *mut u8;
    if ptr.is_null() {
        let _ = GlobalFree(Some(mem));
        bail!("GlobalLock failed");
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    let _ = GlobalUnlock(mem);
    if SetClipboardData(format, Some(HANDLE(mem.0))).is_err() {
        let _ = GlobalFree(Some(mem));
        bail!("SetClipboardData failed for format {format}");
    }
    Ok(())
}

/// Marks content as transient: our own history listener and Windows clipboard
/// history both skip it (used for paste-and-restore).
unsafe fn mark_transient() -> Result<()> {
    put_bytes(register_format("ExcludeClipboardContentFromMonitorProcessing"), &[0])?;
    put_bytes(register_format("CanIncludeInClipboardHistory"), &0u32.to_le_bytes())?;
    put_bytes(register_format("CanUploadToCloudClipboard"), &0u32.to_le_bytes())?;
    Ok(())
}

fn utf16_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect()
}

/// Public name of the "transient" marker format (for listeners).
pub fn transient_format_names() -> [&'static str; 2] {
    ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory"]
}

pub fn clipboard_set_text(text: &str, transient: bool) -> Result<()> {
    open_clipboard()?;
    let _g = ClipboardGuard;
    unsafe {
        EmptyClipboard()?;
        put_bytes(CF_UNICODETEXT.0 as u32, &utf16_bytes(text))?;
        if transient {
            mark_transient()?;
        }
    }
    Ok(())
}

/// DIBV5 bytes (bottom-up, 32 bpp BGRA with alpha mask) for an image.
fn dibv5(bmp: &Bitmap) -> Vec<u8> {
    let w = bmp.w as usize;
    let hgt = bmp.h as usize;
    let mut header = BITMAPV5HEADER::default();
    header.bV5Size = std::mem::size_of::<BITMAPV5HEADER>() as u32;
    header.bV5Width = bmp.w as i32;
    header.bV5Height = bmp.h as i32; // bottom-up: the most compatible layout
    header.bV5Planes = 1;
    header.bV5BitCount = 32;
    header.bV5Compression = BI_BITFIELDS;
    header.bV5SizeImage = (w * hgt * 4) as u32;
    header.bV5RedMask = 0x00FF_0000;
    header.bV5GreenMask = 0x0000_FF00;
    header.bV5BlueMask = 0x0000_00FF;
    header.bV5AlphaMask = 0xFF00_0000;
    header.bV5CSType = 0x7352_4742; // 'sRGB'
    header.bV5Intent = 4; // LCS_GM_IMAGES
    let hsize = std::mem::size_of::<BITMAPV5HEADER>();
    let mut out = Vec::with_capacity(hsize + w * hgt * 4);
    let hb = unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, hsize) };
    out.extend_from_slice(hb);
    let stride = w * 4;
    for row in (0..hgt).rev() {
        out.extend_from_slice(&bmp.bgra[row * stride..row * stride + stride]);
    }
    out
}

pub fn clipboard_set_image(bmp: &Bitmap, transient: bool) -> Result<()> {
    clipboard_set_image_with_png(bmp, None, transient)
}

/// Like `clipboard_set_image`; `png` is a ready-made PNG for the registered
/// "PNG" format. It must render exactly like the opaque PNG the bitmap would
/// encode to (same pixels, alpha 255, no colour, size, orientation or
/// animation metadata). With `None` the bitmap is encoded as before.
pub fn clipboard_set_image_with_png(bmp: &Bitmap, png: Option<&[u8]>, transient: bool) -> Result<()> {
    let dib = dibv5(bmp);
    // Registered "PNG" format too: apps that paste transparency read it
    // instead of the DIB. Failing to encode it must not fail the copy.
    let encoded;
    let png = match png {
        Some(ready) => Some(ready),
        None => {
            encoded = bmp.encode_png().ok();
            encoded.as_deref()
        }
    };
    open_clipboard()?;
    let _g = ClipboardGuard;
    unsafe {
        EmptyClipboard()?;
        put_bytes(CF_DIBV5.0 as u32, &dib)?;
        if let Some(png) = png {
            let _ = put_bytes(register_format("PNG"), png);
        }
        if transient {
            mark_transient()?;
        }
    }
    Ok(())
}

fn dropfiles(paths: &[PathBuf]) -> Vec<u8> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    let hsize = std::mem::size_of::<DROPFILES>();
    let mut out = unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, hsize) }.to_vec();
    for p in paths {
        for c in p.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)) {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Files on the clipboard (paste in Explorer, chats, mail…), optionally with a
/// text alternative (video transcript).
pub fn clipboard_set_files(paths: &[PathBuf], text: Option<&str>, transient: bool) -> Result<()> {
    if paths.is_empty() {
        bail!("no files");
    }
    let drop = dropfiles(paths);
    open_clipboard()?;
    let _g = ClipboardGuard;
    unsafe {
        EmptyClipboard()?;
        put_bytes(CF_HDROP.0 as u32, &drop)?;
        put_bytes(register_format("Preferred DropEffect"), &1u32.to_le_bytes())?; // DROPEFFECT_COPY
        if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            put_bytes(CF_UNICODETEXT.0 as u32, &utf16_bytes(t))?;
        }
        if transient {
            mark_transient()?;
        }
    }
    Ok(())
}

/// Copy of the clipboard's HGLOBAL-backed formats (enough to restore text,
/// images, files, HTML and RTF after a paste).
pub struct ClipSnapshot(Vec<(u32, Vec<u8>)>);

const SKIP_FORMATS: [u32; 4] = [
    2,  // CF_BITMAP (GDI handle, synthesized from DIB)
    3,  // CF_METAFILEPICT
    14, // CF_ENHMETAFILE
    9,  // CF_PALETTE
];

pub fn clipboard_snapshot() -> Option<ClipSnapshot> {
    open_clipboard().ok()?;
    let _g = ClipboardGuard;
    let mut out = Vec::new();
    unsafe {
        let has_v5 = IsClipboardFormatAvailable(CF_DIBV5.0 as u32).is_ok();
        let mut fmt = 0u32;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            // Skip GDI-handle formats and the DIB that Windows synthesizes
            // from DIBV5 (restoring both would duplicate the image).
            if SKIP_FORMATS.contains(&fmt) || (fmt == 8 && has_v5) {
                continue;
            }
            let Ok(handle) = GetClipboardData(fmt) else { continue };
            let mem = HGLOBAL(handle.0);
            let size = GlobalSize(mem);
            if size == 0 || size > 256 * 1024 * 1024 {
                continue;
            }
            let ptr = GlobalLock(mem) as *const u8;
            if ptr.is_null() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
            let _ = GlobalUnlock(mem);
            out.push((fmt, bytes));
        }
    }
    Some(ClipSnapshot(out))
}

/// Put a snapshot back. Restored content is marked transient so it does not
/// re-enter the clipboard history as a "new" item.
pub fn clipboard_restore(snap: &ClipSnapshot) -> Result<()> {
    open_clipboard()?;
    let _g = ClipboardGuard;
    unsafe {
        EmptyClipboard()?;
        for (fmt, bytes) in &snap.0 {
            let _ = put_bytes(*fmt, bytes);
        }
        mark_transient()?;
    }
    Ok(())
}

pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// The most text `clipboard_text` reads: far more than any caller keeps.
const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// The text on the clipboard, if it holds any (cut at `MAX_TEXT_BYTES`).
pub fn clipboard_text() -> Option<String> {
    open_clipboard().ok()?;
    let _g = ClipboardGuard;
    let bytes = unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let mem = HGLOBAL(handle.0);
        let size = GlobalSize(mem).min(MAX_TEXT_BYTES);
        let ptr = GlobalLock(mem) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(mem);
        bytes
    };
    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}

// ---------------------------------------------------------------- shell ----

fn shell_execute(verb: &str, file: &Path) -> Result<()> {
    let v = wide(verb);
    let f = wide(&file.to_string_lossy());
    let r = unsafe { ShellExecuteW(None, PCWSTR(v.as_ptr()), PCWSTR(f.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if (r.0 as isize) <= 32 {
        bail!("ShellExecute {verb} failed ({})", r.0 as isize);
    }
    Ok(())
}

pub fn open_path(path: &Path) -> Result<()> {
    shell_execute("open", path)
}

/// Open Explorer with the file selected.
pub fn reveal_path(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    if path.is_dir() {
        return open_path(path);
    }
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()?;
    Ok(())
}

/// Send an image/document to the default print dialog.
pub fn print_file(path: &Path) -> Result<()> {
    shell_execute("print", path)
}

#[cfg(test)]
mod menu_mask_tests {
    use super::is_menu_modifier;

    #[test]
    fn only_alt_and_win_releases_are_masked() {
        for vk in [0x12, 0xA4, 0xA5, 0x5B, 0x5C] {
            assert!(is_menu_modifier(vk));
        }
        for vk in [0x10, 0x11, 0xA0, 0xA2, 0x5A, 0x56] {
            assert!(!is_menu_modifier(vk));
        }
    }
}

/// Whether a WebView2 process failure is a renderer that exited: the only kind
/// the app reloads for. Unresponsive renderers and the other kinds are left to
/// WebView2 and the watchdog.
fn is_render_exit(kind: i32) -> bool {
    kind == webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED.0
}

/// The calling thread gives way to everything else: for long background
/// work nobody is waiting for.
pub fn lower_thread_priority() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

/// Call `on_exit` when this window's WebView2 renderer process exits. Tauri and
/// wry expose no such hook on Windows, so it is `ProcessFailed` on the
/// WebView2 itself. The handler runs on the UI thread: `on_exit` must only hand
/// the news over. Other kinds of failure are logged and ignored. The webview
/// owns the handler for its whole life; the token is never needed because the
/// handler is never removed. Errors are logged, never returned.
/// Files the page hands over with `chrome.webview.postMessageWithAdditionalObjects`
/// under a message `accept` takes: `on_files` gets their paths. The page's
/// own drop handling replaces Tauri's, which refuses drags without paths.
pub fn on_dropped_files<R: Runtime>(
    w: &WebviewWindow<R>,
    accept: fn(&str) -> bool,
    on_files: impl Fn(Vec<String>) + Send + 'static,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2};
    use webview2_com::WebMessageReceivedEventHandler;
    use windows::core::Interface;
    let label = w.label().to_string();
    let r = w.with_webview(move |pw| unsafe {
        let core = match pw.controller().CoreWebView2() {
            Ok(c) => c,
            Err(e) => return log::warn!("drop watch: no WebView2 for '{label}': {e}"),
        };
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut msg = PWSTR::null();
            if args.TryGetWebMessageAsString(&mut msg).is_err() || msg.is_null() {
                return Ok(());
            }
            let text = msg.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(msg.0 as *const c_void));
            if !accept(&text) {
                return Ok(());
            }
            let Ok(args2) = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>() else {
                return Ok(());
            };
            let objects = args2.AdditionalObjects()?;
            let mut count = 0u32;
            objects.Count(&mut count)?;
            let mut list = Vec::new();
            for i in 0..count {
                let Ok(file) = objects.GetValueAtIndex(i).and_then(|o| o.cast::<ICoreWebView2File>()) else {
                    continue;
                };
                let mut path = PWSTR::null();
                if file.Path(&mut path).is_ok() && !path.is_null() {
                    if let Ok(p) = path.to_string() {
                        list.push(p);
                    }
                    windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const c_void));
                }
            }
            if !list.is_empty() {
                on_files(list);
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = core.add_WebMessageReceived(&handler, &mut token) {
            log::warn!("drop watch: cannot attach to '{label}': {e}");
        }
    });
    if let Err(e) = r {
        log::warn!("drop watch: with_webview failed: {e}");
    }
}

pub fn on_renderer_exit<R: Runtime>(w: &WebviewWindow<R>, on_exit: impl Fn() + Send + 'static) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND;
    use webview2_com::ProcessFailedEventHandler;
    let label = w.label().to_string();
    let r = w.with_webview(move |pw| unsafe {
        let core = match pw.controller().CoreWebView2() {
            Ok(c) => c,
            Err(e) => return log::warn!("renderer watch: no WebView2 for '{label}': {e}"),
        };
        let name = label.clone();
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args {
                args.ProcessFailedKind(&mut kind)?;
            }
            if is_render_exit(kind.0) {
                log::error!("renderer of '{name}' exited");
                on_exit();
            } else {
                log::warn!("webview process failure {} in '{name}' (left to WebView2)", kind.0);
            }
            Ok(())
        }));
        let mut token = 0i64;
        match core.add_ProcessFailed(&handler, &mut token) {
            Ok(()) => log::debug!("renderer watch: attached to '{label}'"),
            Err(e) => log::warn!("renderer watch: cannot attach to '{label}': {e}"),
        }
    });
    if let Err(e) = r {
        log::warn!("renderer watch: with_webview failed: {e}");
    }
}

#[cfg(test)]
mod renderer_exit_tests {
    use super::is_render_exit;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;

    #[test]
    fn only_an_exited_renderer_is_acted_on() {
        assert!(is_render_exit(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED.0));
        assert!(!is_render_exit(COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED.0));
        assert!(!is_render_exit(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE.0));
        assert!(!is_render_exit(COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED.0));
        assert!(!is_render_exit(COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED.0));
    }

    #[test]
    fn no_other_kind_value_is_acted_on() {
        let acted: Vec<i32> = (-1..=12).filter(|k| is_render_exit(*k)).collect();
        assert_eq!(acted, vec![COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED.0]);
    }
}

#[cfg(test)]
mod elevation_tests {
    use super::own_elevated;

    #[test]
    fn this_process_can_read_its_own_elevation() {
        assert!(own_elevated().is_some());
    }
}

#[cfg(test)]
mod caption_tests {
    use super::*;

    // tao keeps WS_CAPTION on undecorated windows. Once a window region is
    // set, Windows may paint that caption: a white "Lightsper" title strip.
    #[test]
    fn a_clipped_window_loses_its_hidden_caption_and_frame() {
        let tao = (WS_CAPTION | WS_CLIPSIBLINGS | WS_SYSMENU | WS_SIZEBOX | WS_MAXIMIZEBOX | WS_MINIMIZEBOX | WS_VISIBLE).0;
        let s = without_caption(tao);
        assert_eq!(s & (WS_CAPTION | WS_SYSMENU | WS_SIZEBOX | WS_MAXIMIZEBOX | WS_MINIMIZEBOX).0, 0);
        assert_eq!(s, (WS_CLIPSIBLINGS | WS_VISIBLE).0);
        assert_eq!(without_caption(s), s);
    }
}

#[cfg(test)]
mod shell_thumb_tests {
    use super::*;

    #[test]
    fn windows_hands_over_the_thumbnail_explorer_shows() {
        let dir = std::env::temp_dir().join(format!("lightsper-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("frame.png");
        image::RgbaImage::from_pixel(64, 48, image::Rgba([20, 200, 180, 255])).save(&file).unwrap();
        let bmp = shell_thumbnail(&file, 160);
        let _ = std::fs::remove_dir_all(&dir);
        let bmp = bmp.expect("a thumbnail");
        assert!(bmp.w > 0 && bmp.h > 0);
        assert_eq!(bmp.bgra.len(), (bmp.w * bmp.h * 4) as usize);
        assert!(bmp.bgra.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn a_missing_file_has_no_thumbnail() {
        assert!(shell_thumbnail(std::path::Path::new("C:/no/such/clip.mp4"), 160).is_none());
    }
}
