//! Low-level keyboard observer (WH_KEYBOARD_LL on Windows).
//!
//! Used for keys that must not be registered as global hotkeys:
//! - PrintScreen takeover (swallow plain PrtSc, Windows snip stays on Win+Shift+S)
//! - double Escape while recording (observe without blocking other apps)
//!
//! The hook is installed only while at least one handler exists, and handlers
//! must return immediately (spawn work elsewhere): every keystroke on the
//! system passes through them.

use parking_lot::RwLock;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct KeyEvent {
    pub vk: u16,
    pub down: bool,
}

/// Return `true` to swallow the key.
pub type Handler = Arc<dyn Fn(KeyEvent) -> bool + Send + Sync>;

static HANDLERS: RwLock<Vec<(&'static str, Handler)>> = RwLock::new(Vec::new());

/// Add/replace (`Some`) or remove (`None`) a handler by id.
pub fn set_handler(id: &'static str, handler: Option<Handler>) {
    let empty_now = {
        let mut list = HANDLERS.write();
        list.retain(|(k, _)| *k != id);
        if let Some(h) = handler {
            list.push((id, h));
        }
        list.is_empty()
    };
    if empty_now {
        imp::stop();
    } else {
        imp::start();
    }
}

fn dispatch(ev: KeyEvent) -> bool {
    let list = HANDLERS.read();
    let mut swallow = false;
    for (_, h) in list.iter() {
        swallow |= h(ev);
    }
    swallow
}

#[cfg(windows)]
mod imp {
    use super::{dispatch, KeyEvent};
    use parking_lot::Mutex;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    static THREAD: Mutex<Option<u32>> = Mutex::new(None);

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            // Ignore keys we inject ourselves (paste, focus tricks).
            if info.flags.0 & LLKHF_INJECTED.0 == 0 {
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                if dispatch(KeyEvent { vk: info.vkCode as u16, down }) {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    pub fn start() {
        let mut t = THREAD.lock();
        if t.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("kbhook".into())
            .spawn(move || unsafe {
                let module = GetModuleHandleW(None).ok();
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), module.map(|m| HINSTANCE(m.0)), 0);
                let _ = tx.send(GetCurrentThreadId());
                let Ok(hook) = hook else {
                    log::error!("keyboard hook failed");
                    return;
                };
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(hook);
            })
            .expect("spawn kbhook");
        if let Ok(id) = rx.recv() {
            *t = Some(id);
        }
    }

    pub fn stop() {
        if let Some(id) = THREAD.lock().take() {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn start() {}
    pub fn stop() {}
}
