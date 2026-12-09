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

/// Serializes handler changes with hook start/stop, so two threads changing
/// handlers at once cannot apply their start/stop out of order.
static LIFECYCLE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// Add/replace (`Some`) or remove (`None`) a handler by id.
pub fn set_handler(id: &'static str, handler: Option<Handler>) {
    update_handlers(id, handler, || true);
}

/// Remove a handler only if `still_wanted` is false when checked under the
/// handler lock. For a removal deferred to another thread that a newer
/// registration under the same id may have overtaken.
pub fn remove_handler_unless(id: &'static str, still_wanted: impl Fn() -> bool) {
    update_handlers(id, None, || !still_wanted());
}

fn update_handlers(id: &'static str, handler: Option<Handler>, apply: impl Fn() -> bool) {
    let _life = LIFECYCLE.lock();
    let empty_now = {
        let mut list = HANDLERS.write();
        if !apply() {
            return;
        }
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

/// Thread-id bookkeeping of the hook thread: the id is stored only when the
/// install succeeded, so a failed install is retried by the next `start`.
struct Slot(parking_lot::Mutex<Option<u32>>);

impl Slot {
    const fn new() -> Self {
        Slot(parking_lot::Mutex::new(None))
    }

    /// Run `spawn` (returns the thread id on a successful install) unless a
    /// hook thread is already stored. Start and stop share this one lock.
    fn start(&self, spawn: impl FnOnce() -> Option<u32>) {
        let mut t = self.0.lock();
        if t.is_none() {
            *t = spawn();
        }
    }

    fn stop(&self) -> Option<u32> {
        self.0.lock().take()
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
    use super::{dispatch, KeyEvent, Slot};
    use windows::Win32::Foundation::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    use windows::Win32::UI::WindowsAndMessaging::*;

    static THREAD: Slot = Slot::new();

    /// Windows silently drops a low-level hook whose callback ever exceeded its
    /// timeout. While handlers exist the hook is installed again this often.
    const REINSTALL_MS: u32 = 30_000;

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

    unsafe fn install() -> Option<HHOOK> {
        let module = GetModuleHandleW(None).ok();
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), module.map(|m| HINSTANCE(m.0)), 0).ok()
    }

    pub fn start() {
        THREAD.start(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Option<u32>>();
            let spawned = std::thread::Builder::new().name("kbhook".into()).spawn(move || unsafe {
                // The hook callback must answer fast even when the machine is busy.
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                let Some(mut hook) = install() else {
                    log::error!("keyboard hook failed");
                    let _ = tx.send(None);
                    return;
                };
                let _ = tx.send(Some(GetCurrentThreadId()));
                let timer = SetTimer(None, 0, REINSTALL_MS, None);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_TIMER && msg.hwnd.0.is_null() {
                        // New hook first, then drop the old one: no gap.
                        match install() {
                            Some(fresh) => {
                                let _ = UnhookWindowsHookEx(hook);
                                hook = fresh;
                            }
                            None => log::warn!("keyboard hook: re-install failed, keeping the current one"),
                        }
                        continue;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if timer != 0 {
                    let _ = KillTimer(None, timer);
                }
                let _ = UnhookWindowsHookEx(hook);
            });
            if spawned.is_err() {
                log::error!("keyboard hook: could not spawn its thread");
                return None;
            }
            rx.recv().ok().flatten()
        });
    }

    pub fn stop() {
        if let Some(id) = THREAD.stop() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_install_is_not_remembered_and_is_retried() {
        let slot = Slot::new();
        slot.start(|| None);
        let mut retried = false;
        slot.start(|| {
            retried = true;
            Some(7)
        });
        assert!(retried, "a failed install must not block the next start");
        assert_eq!(slot.stop(), Some(7));
        assert_eq!(slot.stop(), None);
    }

    #[test]
    fn a_running_hook_is_not_started_twice() {
        let slot = Slot::new();
        slot.start(|| Some(1));
        slot.start(|| panic!("second spawn"));
        assert_eq!(slot.stop(), Some(1));
    }

    #[test]
    fn a_deferred_removal_loses_to_a_newer_registration() {
        let h: Handler = Arc::new(|_| false);
        set_handler("test-deferred", Some(h));
        remove_handler_unless("test-deferred", || true);
        assert!(HANDLERS.read().iter().any(|(k, _)| *k == "test-deferred"));
        remove_handler_unless("test-deferred", || false);
        assert!(!HANDLERS.read().iter().any(|(k, _)| *k == "test-deferred"));
    }
}
