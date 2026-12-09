//! Windows glue: clipboard change listener, clipboard reader and a tracker
//! for the last foreground window of another app (paste target).
//!
//! The listener never slows down copying in other apps: WM_CLIPBOARDUPDATE is
//! posted (not sent) after the copying app closed the clipboard, our window
//! only forwards a signal, and the worker opens the clipboard for the few
//! microseconds it takes to memcpy one format.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Duration;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::reader::{Raw, Read, Snapshot};

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 256 * 1024 * 1024;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn register_format(name: &str) -> u32 {
    let w = wide(name);
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

// ------------------------------------------------------------- listener ----

static ON_CHANGE: once_cell::sync::OnceCell<Box<dyn Fn() + Send + Sync>> =
    once_cell::sync::OnceCell::new();
static LAST_EXTERNAL: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if let Some(cb) = ON_CHANGE.get() {
            cb();
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

const SHELL_CLASSES: [&str; 5] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
];

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Taskbar, tray overflow and similar shell surfaces are never paste targets.
fn is_paste_target(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let class = class_name(hwnd);
    !SHELL_CLASSES.contains(&class.as_str())
}

unsafe extern "system" fn on_foreground(
    _h: HWINEVENTHOOK,
    _ev: u32,
    hwnd: HWND,
    id_object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // OBJID_WINDOW = 0; WINEVENT_SKIPOWNPROCESS already filters our windows.
    if id_object == 0 && is_paste_target(hwnd) {
        LAST_EXTERNAL.store(hwnd.0 as isize, Ordering::Relaxed);
    }
}

/// Start the listener thread. `on_change` runs on that thread: keep it tiny.
pub fn start(on_change: impl Fn() + Send + Sync + 'static) {
    if ON_CHANGE.set(Box::new(on_change)).is_err() {
        return;
    }
    let fg = unsafe { GetForegroundWindow() };
    if !is_own_window(fg.0 as isize) && is_paste_target(fg) {
        LAST_EXTERNAL.store(fg.0 as isize, Ordering::Relaxed);
    }
    std::thread::Builder::new()
        .name("clipboard-listener".into())
        .spawn(|| unsafe {
            let class = wide("CaptionToolClipboardListener");
            let hinst = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).ok();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.unwrap_or_default(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class.as_ptr()),
                PCWSTR(class.as_ptr()),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                hinst,
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    log::error!("clipboard listener window: {e}");
                    return;
                }
            };
            if let Err(e) = AddClipboardFormatListener(hwnd) {
                log::error!("clipboard listener: {e}");
                return;
            }
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if hook.0.is_null() {
                log::warn!("clipboard: foreground tracking unavailable");
            }
            log::info!("clipboard listener ready");
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

pub fn is_own_window(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(HWND(hwnd as *mut c_void), Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

/// DPI scale of the monitor under the cursor, without enumerating displays
/// (`platform::monitors()` also queries friendly names: too slow for a hotkey).
pub fn cursor_scale() -> f64 {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return 1.0;
        }
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 {
            return 1.0;
        }
        dx as f64 / 96.0
    }
}

/// The window to paste into: the current foreground window when it belongs
/// to another app, else the last such window we saw.
pub fn paste_target() -> isize {
    let fg = unsafe { GetForegroundWindow() };
    if !fg.0.is_null() && !is_own_window(fg.0 as isize) && is_paste_target(fg) {
        return fg.0 as isize;
    }
    LAST_EXTERNAL.load(Ordering::Relaxed)
}

// --------------------------------------------------------------- reader ----

fn open_clipboard() -> bool {
    for _ in 0..20 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn available(fmt: u32) -> bool {
    fmt != 0 && unsafe { IsClipboardFormatAvailable(fmt) }.is_ok()
}

/// Copy the raw bytes of one HGLOBAL format.
unsafe fn global_bytes(fmt: u32, max: usize) -> Option<Vec<u8>> {
    let handle = unsafe { GetClipboardData(fmt) }.ok()?;
    let mem = HGLOBAL(handle.0);
    let size = unsafe { GlobalSize(mem) };
    if size > max {
        log::info!("clipboard: format {fmt} not stored: {size} bytes exceeds the {max} byte limit");
    }
    if size == 0 || size > max {
        return None;
    }
    let ptr = unsafe { GlobalLock(mem) } as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec();
    let _ = unsafe { GlobalUnlock(mem) };
    Some(bytes)
}

unsafe fn read_text() -> Option<String> {
    let bytes = unsafe { global_bytes(CF_UNICODETEXT, MAX_TEXT_BYTES) }?;
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}

unsafe fn read_files() -> Option<Vec<PathBuf>> {
    let handle = unsafe { GetClipboardData(CF_HDROP) }.ok()?;
    let hdrop = HDROP(handle.0);
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
    if count > 500 {
        log::info!("clipboard: {count} files copied, keeping the first 500");
    }
    let mut out = Vec::new();
    for i in 0..count.min(500) {
        let len = unsafe { DragQueryFileW(hdrop, i, None) } as usize;
        let mut buf = vec![0u16; len + 1];
        let n = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) } as usize;
        if n > 0 {
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..n])));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The copying app asked monitors (us, Windows clipboard history) to skip
/// this content: password managers, our own paste-and-restore, etc.
unsafe fn excluded() -> bool {
    let [exclude, can_include] = crate::platform::transient_format_names();
    if available(register_format(exclude)) || available(register_format("Clipboard Viewer Ignore"))
    {
        return true;
    }
    let ci = register_format(can_include);
    if available(ci) {
        if let Some(b) = unsafe { global_bytes(ci, 64) } {
            if b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0 {
                return true;
            }
        }
    }
    false
}

fn process_name(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            proc,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(proc);
        res.ok()?;
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
    }
}

/// Read the clipboard once, on an explicit user request (shelf "Pegar").
pub fn read() -> Read {
    read_filtered(&[])
}

/// Read the clipboard for the history: copies made by (or while in front
/// of) an app on `excluded_apps` are skipped before anything is read.
pub fn read_filtered(excluded_apps: &[String]) -> Read {
    let seq = crate::platform::clipboard_sequence();
    let owner = unsafe { GetClipboardOwner() }.ok();
    let fg = unsafe { GetForegroundWindow() };
    // The owner is often a hidden window; the foreground window is where
    // the user pressed Ctrl+C (title + fallback app).
    let owner_exe = owner.filter(|h| !h.0.is_null()).and_then(process_name);
    let fg_exe = (!fg.0.is_null()).then(|| process_name(fg)).flatten();
    if !excluded_apps.is_empty() {
        let apps: Vec<&str> = [owner_exe.as_deref(), fg_exe.as_deref()].into_iter().flatten().collect();
        if super::classify::is_excluded_app(&apps, excluded_apps) {
            return Read::Skip("excluded app");
        }
    }
    if !open_clipboard() {
        return Read::Skip("busy");
    }
    let raw = {
        let _g = Guard;
        unsafe {
            if excluded() {
                return Read::Skip("excluded");
            }
            let png = register_format("PNG");
            if available(CF_HDROP) {
                read_files().map(Raw::Files)
            } else if let Some(t) = available(CF_UNICODETEXT)
                .then(|| read_text())
                .flatten()
                .filter(|t| !t.trim().is_empty())
            {
                Some(Raw::Text(t))
            } else if available(png) {
                global_bytes(png, MAX_IMAGE_BYTES).map(Raw::Png)
            } else if available(CF_DIBV5) {
                global_bytes(CF_DIBV5, MAX_IMAGE_BYTES).map(Raw::Dib)
            } else if available(CF_DIB) {
                global_bytes(CF_DIB, MAX_IMAGE_BYTES).map(Raw::Dib)
            } else {
                None
            }
        }
    };
    let Some(raw) = raw else {
        return Read::Skip("unsupported");
    };
    let title = (!fg.0.is_null())
        .then(|| crate::platform::window_title(fg.0 as isize))
        .filter(|t| !t.trim().is_empty());
    Read::Got(Snapshot {
        raw,
        exe: owner_exe.or(fg_exe),
        title,
        seq,
    })
}
