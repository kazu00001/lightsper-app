//! Smart paste: remember where the user was typing, go back there and paste
//! exactly once.
//!
//! - The window comes from `GetForegroundWindow` at hotkey time (instant).
//! - The focused control is captured through UI Automation on a dedicated
//!   MTA worker thread *after* the folder is visible, with short timeouts, so
//!   a slow or hung app never delays the hotkey. Chromium/Firefox processes
//!   are skipped: querying UIA switches their accessibility tree on (slower
//!   pages), and they restore the focused field themselves when their window
//!   is reactivated.
//! - If the remembered control is gone or is not a text field (nothing was
//!   clicked, so the focus sits on a button, a list or the page), the paste
//!   goes to a visible text field of the same window, the lowest one (where
//!   chat apps keep their message box). In browsers and web-based apps only
//!   the page is searched, never the browser's own address or search bar.
//! - The paste is checked: if the focused field reads the same before and
//!   after Ctrl+V (the app dropped the keystroke), it is sent once more.
//! - When the focus had to move, the paste waits a moment: Chromium-based
//!   apps apply a focus change asynchronously, and an early Ctrl+V is lost.

use std::time::Duration;

use crate::platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Pasted into the target.
    Pasted,
    /// Text left on the clipboard (no target, or it was not reachable).
    Copied,
    /// Nothing done (copy and paste are both off).
    None,
}

/// What `deliver` did, and whether a paste was refused because the target
/// window is an administrator's (the text then waits on the clipboard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    pub outcome: Outcome,
    pub admin_blocked: bool,
}

impl From<Outcome> for Delivery {
    fn from(outcome: Outcome) -> Self {
        Self { outcome, admin_blocked: false }
    }
}

#[derive(Debug, Clone)]
pub struct Target {
    pub hwnd: isize,
    /// Session generation used as the key of the UIA element.
    pub key: u64,
}

impl Target {
    /// Where the text goes. Usually the active window, but Windows can leave
    /// "active" on the desktop, the taskbar or an app on another monitor when
    /// you only looked at (did not click) the app you meant, e.g. a
    /// full-screen app.
    pub fn foreground(key: u64) -> Option<Self> {
        let fg = platform::foreground_window();
        let hwnd = pick_window(
            platform::window_info(fg),
            platform::window_info(platform::window_under_cursor()),
            || platform::topmost_app_window(),
        )
        .unwrap_or(fg);
        (hwnd != 0).then_some(Self { hwnd, key })
    }
}

/// - The active window wins when it is a real app, unless it is on another
///   monitor and the pointer is over a full-screen app (the one in view).
/// - Otherwise (desktop, taskbar, our own windows): the app under the
///   pointer, then the app on top of the z-order.
fn pick_window(fg: Option<platform::WindowInfo>, cursor: Option<platform::WindowInfo>, topmost: impl FnOnce() -> isize) -> Option<isize> {
    let cursor_app = cursor.filter(|c| c.app);
    if let Some(f) = fg.filter(|f| f.app) {
        return Some(match cursor_app {
            Some(c) if c.fullscreen && c.monitor != f.monitor => c.hwnd,
            _ => f.hwnd,
        });
    }
    if let Some(c) = cursor_app {
        return Some(c.hwnd);
    }
    Some(topmost()).filter(|&h| h != 0)
}

const BROWSERS: [&str; 9] = [
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
    "zen.exe",
    "thorium.exe",
];

/// Remember the focused control of the target (async, best effort).
pub fn remember_focus(t: &Target) {
    let skip = platform::window_process_name(t.hwnd)
        .map(|n| BROWSERS.contains(&n.to_lowercase().as_str()))
        .unwrap_or(true);
    if !skip {
        uia::request(uia::Req::Capture(t.key, t.hwnd));
    }
}

/// Start the UIA worker (CoCreateInstance) at startup, off the hotkey path.
pub fn warm() {
    uia::request(uia::Req::Drop(0));
}

pub fn forget(t: &Target) {
    uia::request(uia::Req::Drop(t.key));
}

fn focus_target(t: &Target) -> bool {
    if !platform::window_exists(t.hwnd) {
        return false;
    }
    let was_foreground = platform::foreground_window() == t.hwnd;
    if !platform::focus_window(t.hwnd) {
        return false;
    }
    // Back to the exact control, or to a text field of the window when the
    // focus is not on one. Best effort: on timeout the paste still goes out.
    let t0 = std::time::Instant::now();
    let got = uia::focus_field(t.key, t.hwnd, Duration::from_millis(700));
    log::info!(
        "paste: target {} ({}), field {} in {} ms",
        platform::window_process_name(t.hwnd).unwrap_or_default(),
        if was_foreground { "already active" } else { "activated" },
        if got { "ready" } else { "not confirmed" },
        t0.elapsed().as_millis()
    );
    if !was_foreground {
        // Let the target process its activation before the keystrokes.
        std::thread::sleep(Duration::from_millis(60));
    }
    true
}

/// Kind of a UI Automation element, as far as pasting cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Edit,
    Document,
    Other,
}

/// Whether a paste can land in an element. `read_only` is its Value pattern's
/// flag, `None` when it has none. A browser page reports itself as a
/// read-only document (its value is the URL), so only that is excluded;
/// editors such as Word or Notepad are documents without a Value pattern.
pub(crate) fn accepts_text(kind: Kind, read_only: Option<bool>) -> bool {
    match kind {
        Kind::Edit | Kind::Document => read_only != Some(true),
        Kind::Other => false,
    }
}

/// Which of the window's text fields gets the paste: the lowest one on
/// screen (chat apps keep the message box at the bottom, search boxes at the
/// top), then the biggest. Rects are (left, top, right, bottom); empty ones
/// are skipped.
pub(crate) fn pick_field(rects: &[(i32, i32, i32, i32)]) -> Option<usize> {
    rects
        .iter()
        .enumerate()
        .filter(|(_, r)| r.2 > r.0 && r.3 > r.1)
        .max_by_key(|(_, r)| (r.3, (r.2 - r.0) as i64 * (r.3 - r.1) as i64))
        .map(|(i, _)| i)
}

/// Whether a Ctrl+V was dropped: the field's text is readable before and
/// after it and did not change. Unreadable fields are never retried, so a
/// paste can't land twice.
pub(crate) fn paste_dropped(before: Option<&str>, after: Option<&str>) -> bool {
    matches!((before, after), (Some(b), Some(a)) if a == b)
}

/// Whether to send Ctrl+V again: the first check saw no change, and a second
/// one a moment later (slow Electron fields insert late) still sees none.
pub(crate) fn needs_resend(before: Option<&str>, after: Option<&str>, later: Option<&str>) -> bool {
    paste_dropped(before, after) && paste_dropped(before, later)
}

/// Put the old clipboard back only if nothing was copied since our write.
fn should_restore(seq_after_write: u32, seq_now: u32) -> bool {
    seq_after_write == seq_now
}

/// Copy and/or paste `text` according to the settings. Blocking (sleeps):
/// call from a worker thread.
///
/// `on_sent` runs once, right after the first Ctrl+V is sent: from there the
/// outcome is always `Pasted`, so the caller can close the folder while the
/// paste is checked (and sent again if it was dropped).
pub fn deliver(text: &str, target: Option<&Target>, auto_copy: bool, auto_paste: bool, on_sent: impl FnOnce()) -> Delivery {
    if text.trim().is_empty() {
        return Outcome::None.into();
    }
    if auto_paste {
        if let Some(t) = target {
            // Windows drops the Ctrl+V a normal process sends to an elevated
            // window, so none is sent: the text stays on the clipboard (as a
            // normal item, whatever the copy setting says) and the caller
            // tells the user to paste by hand.
            if platform::input_blocked(t.hwnd) {
                log::warn!("paste: the target window is elevated and this app is not, no Ctrl+V sent");
                return match platform::clipboard_set_text(text, false) {
                    Ok(()) => Delivery { outcome: Outcome::Copied, admin_blocked: true },
                    Err(_) => Outcome::None.into(),
                };
            }
            // Each step before the Ctrl+V delays the text on screen; the log
            // says which one took the time.
            let t0 = std::time::Instant::now();
            let snapshot = if auto_copy { None } else { platform::clipboard_snapshot() };
            let saved_ms = t0.elapsed().as_millis();
            if platform::clipboard_set_text(text, !auto_copy).is_err() {
                return Outcome::None.into();
            }
            let written_ms = t0.elapsed().as_millis();
            // Taken right after our write, so a copy made while focusing or
            // pasting also counts as "someone copied meanwhile".
            let ours = platform::clipboard_sequence();
            if focus_target(t) {
                let focused_ms = t0.elapsed().as_millis();
                let before = uia::focused_value(Duration::from_millis(150));
                let now = platform::clipboard_sequence();
                if now != ours {
                    log::warn!("paste: the clipboard changed after our write ({ours} -> {now})");
                }
                let read_ms = t0.elapsed().as_millis();
                let keys_held = platform::send_paste();
                on_sent();
                log::info!(
                    "latency: paste Ctrl+V sent {}ms after the text (clipboard saved {saved_ms}, written {}, field focused {}, field read {}, hotkey still held {})",
                    t0.elapsed().as_millis(),
                    written_ms - saved_ms,
                    focused_ms - written_ms,
                    read_ms - focused_ms,
                    keys_held.as_millis()
                );
                // Give the app a moment to insert, then check it did.
                std::thread::sleep(Duration::from_millis(160));
                let after = uia::focused_value(Duration::from_millis(150));
                let mut resend = false;
                if paste_dropped(before.as_deref(), after.as_deref()) {
                    // Slow fields (Electron) can insert late: look again
                    // before sending a second paste that would land twice.
                    std::thread::sleep(Duration::from_millis(250));
                    let later = uia::focused_value(Duration::from_millis(150));
                    resend = needs_resend(before.as_deref(), after.as_deref(), later.as_deref());
                    if !resend {
                        log::info!("paste: landed late, not resending");
                    }
                }
                if resend {
                    log::warn!("paste: the field did not change after Ctrl+V, sending it once more");
                    platform::send_paste();
                    std::thread::sleep(Duration::from_millis(160));
                    let again = uia::focused_value(Duration::from_millis(150));
                    log::info!("paste: retry {}", if paste_dropped(before.as_deref(), again.as_deref()) { "also dropped" } else { "landed" });
                } else {
                    log::info!(
                        "paste: {}",
                        if before.is_some() && after.is_some() { "landed (field changed)" } else { "sent (field not readable)" }
                    );
                }
                if let Some(snap) = snapshot {
                    // The target reads the clipboard asynchronously after Ctrl+V,
                    // so the old clipboard comes back a moment later, off this
                    // path: the folder can close as soon as the paste is sent.
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(450));
                        if should_restore(ours, platform::clipboard_sequence()) {
                            let _ = platform::clipboard_restore(&snap);
                        }
                    });
                }
                return Outcome::Pasted.into();
            }
            // Not reachable: keep the text copied (as a normal clipboard item).
            let _ = platform::clipboard_set_text(text, false);
            return Outcome::Copied.into();
        }
    }
    if auto_copy || auto_paste {
        if platform::clipboard_set_text(text, false).is_ok() {
            return Outcome::Copied.into();
        }
    }
    Outcome::None.into()
}

/// Whether a dictation's sound clips are pasted as files before its text:
/// only when there are some, the text itself is pasted into a window, and
/// the user's clipboard can be put back afterwards (`restorable`).
pub(crate) fn pastes_files(files: usize, auto_paste: bool, has_target: bool, restorable: bool) -> bool {
    files > 0 && auto_paste && has_target && restorable
}

/// Time the target gets to read the pasted files before the clipboard
/// changes again (apps read it asynchronously after Ctrl+V).
const FILES_SETTLE: Duration = Duration::from_millis(450);

/// Like `deliver`, but first pastes the dictation's sound clips as files
/// (attachments in chat apps), then the text. The user's clipboard is put
/// back before the text goes out, so `deliver` restores it afterwards.
/// When the files cannot be pasted the text still is. Blocking (sleeps).
pub fn deliver_with_files(
    text: &str,
    files: &[std::path::PathBuf],
    target: Option<&Target>,
    auto_copy: bool,
    auto_paste: bool,
    on_sent: impl FnOnce(),
) -> Delivery {
    if let Some(t) = target.filter(|t| pastes_files(files.len(), auto_paste, true, true) && !platform::input_blocked(t.hwnd)) {
        // With "copy" off the user's clipboard must come back, so without a
        // copy of it the files are skipped and only the text is pasted.
        let snapshot = if auto_copy { None } else { platform::clipboard_snapshot() };
        if !pastes_files(files.len(), auto_paste, true, auto_copy || snapshot.is_some()) {
            log::warn!("paste: the clipboard could not be saved, sound files not pasted");
        } else {
            match platform::clipboard_set_files(files, None, true) {
                Ok(()) => {
                    let ours = platform::clipboard_sequence();
                    if focus_target(t) {
                        platform::send_paste();
                        std::thread::sleep(FILES_SETTLE);
                        log::info!("paste: {} sound file(s) sent before the text", files.len());
                    } else {
                        log::warn!("paste: target not reachable, sound files not pasted");
                    }
                    // Put back only if nothing was copied meanwhile.
                    if let Some(snap) = snapshot.filter(|_| should_restore(ours, platform::clipboard_sequence())) {
                        if let Err(e) = platform::clipboard_restore(&snap) {
                            log::warn!("paste: could not put the clipboard back after the sound files: {e}");
                        }
                    }
                }
                Err(e) => log::warn!("paste: could not put the sound files on the clipboard: {e}"),
            }
        }
    }
    deliver(text, target, auto_copy, auto_paste, on_sent)
}

/// Paste `text` over the selection of `target` ("Editar con la voz") and put
/// the clipboard back as it was. Unlike `deliver`, the text is never left on
/// the clipboard: when the paste cannot be sent, nothing changes and the
/// answer is false. One Ctrl+V and no second try, so one Ctrl+Z undoes it.
/// Blocking (sleeps): call from a worker thread.
pub fn replace(text: &str, target: &Target) -> bool {
    if text.is_empty() || platform::input_blocked(target.hwnd) {
        return false;
    }
    let Some(snapshot) = platform::clipboard_snapshot() else { return false };
    if platform::clipboard_set_text(text, true).is_err() {
        // The write may have emptied the clipboard before it failed.
        let _ = platform::clipboard_restore(&snapshot);
        return false;
    }
    let ours = platform::clipboard_sequence();
    let focused = focus_target(target);
    if focused {
        platform::send_paste();
        // The target reads the clipboard a moment after Ctrl+V.
        std::thread::sleep(Duration::from_millis(450));
    }
    if should_restore(ours, platform::clipboard_sequence()) {
        let _ = platform::clipboard_restore(&snapshot);
    }
    focused
}

/// Press Enter once in the focused control, after a paste ("Dictar y
/// enviar"). Modifiers still down from the hotkey would turn it into
/// Alt+Shift+Enter: wait for them like the paste does, then lift any left.
pub fn send_enter() {
    #[cfg(windows)]
    keys::enter();
}

#[cfg(windows)]
mod keys {
    use std::time::Duration;

    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN,
        VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
    };

    use crate::platform;

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    pub fn enter() {
        platform::wait_modifiers_released(Duration::from_millis(1200));
        let mut keys: Vec<INPUT> = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .into_iter()
            .filter(|vk| platform::key_down(vk.0))
            .map(|vk| key(vk, true))
            .collect();
        keys.push(key(VK_RETURN, false));
        keys.push(key(VK_RETURN, true));
        let sent = unsafe { SendInput(&keys, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize != keys.len() {
            log::warn!("send: SendInput sent {sent} of {} keys ({:?})", keys.len(), windows::core::Error::from_thread());
        } else {
            log::info!("send: Enter sent");
        }
    }
}

#[cfg(windows)]
mod uia {
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use once_cell::sync::Lazy;
    use parking_lot::Mutex;
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationValuePattern, TreeScope_Descendants,
        TreeScope_Subtree,
        UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_IsEnabledPropertyId,
        UIA_IsKeyboardFocusablePropertyId, UIA_ValuePatternId,
    };

    use super::{accepts_text, pick_field, Kind};

    pub enum Req {
        /// Remember the focused control of this window.
        Capture(u64, isize),
        /// The `Instant` is when the asker stops waiting (and pastes): a slow
        /// app must not get its focus moved after that.
        Focus(u64, isize, Instant, mpsc::Sender<bool>),
        Value(Instant, mpsc::Sender<Option<String>>),
        Drop(u64),
    }

    static TX: Lazy<Mutex<mpsc::Sender<Req>>> = Lazy::new(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("ct-uia".into()).spawn(move || worker(rx)).expect("uia thread");
        Mutex::new(tx)
    });

    pub fn request(r: Req) {
        let _ = TX.lock().send(r);
    }

    pub fn focus_field(key: u64, hwnd: isize, timeout: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        request(Req::Focus(key, hwnd, Instant::now() + timeout, tx));
        rx.recv_timeout(timeout).unwrap_or(false)
    }

    /// The text of the focused field, when it exposes one.
    pub fn focused_value(timeout: Duration) -> Option<String> {
        let (tx, rx) = mpsc::channel();
        request(Req::Value(Instant::now() + timeout, tx));
        rx.recv_timeout(timeout).ok().flatten()
    }

    /// "Edit 'Mensaje' read_only=Some(false)" — for the paste log.
    fn describe(el: &IUIAutomationElement) -> String {
        unsafe {
            let ct = el.CurrentControlType().map(|t| t.0).unwrap_or(0);
            let name = el.CurrentName().map(|n| n.to_string()).unwrap_or_default();
            let name: String = name.chars().take(40).collect();
            let ro = el
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
                .and_then(|p| p.CurrentIsReadOnly().ok())
                .map(|b| b.as_bool());
            format!("type {ct} '{name}' read_only={ro:?}")
        }
    }

    fn takes_text(el: &IUIAutomationElement) -> bool {
        unsafe {
            let kind = match el.CurrentControlType() {
                Ok(t) if t == UIA_EditControlTypeId => Kind::Edit,
                Ok(t) if t == UIA_DocumentControlTypeId => Kind::Document,
                _ => Kind::Other,
            };
            if kind == Kind::Other {
                return false;
            }
            let read_only = el
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()
                .and_then(|p| p.CurrentIsReadOnly().ok())
                .map(|b| b.as_bool());
            accepts_text(kind, read_only)
        }
    }

    /// How long a moved focus gets to land before the Ctrl+V goes out.
    const SETTLE: Duration = Duration::from_millis(60);

    /// The web pages of a window (browser tabs, or the several webviews of a
    /// web-based app like Claude or Discord): read-only documents.
    fn web_pages(a: &IUIAutomation, root: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(cond) = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0)) else {
                return Vec::new();
            };
            let Ok(docs) = root.FindAll(TreeScope_Subtree, &cond) else { return Vec::new() };
            (0..docs.Length().unwrap_or(0))
                .filter_map(|i| docs.GetElement(i).ok())
                .filter(|d| {
                    d.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .ok()
                        .and_then(|p| p.CurrentIsReadOnly().ok())
                        .is_some_and(|b| b.as_bool())
                })
                .collect()
        }
    }

    /// Focus the remembered control if it takes text; else leave a focused
    /// text field alone; else focus the window's best visible text field.
    /// Past `deadline` the paste already went out, so nothing is focused.
    fn focus_field_now(a: &IUIAutomation, remembered: Option<&IUIAutomationElement>, hwnd: isize, deadline: Instant) -> bool {
        let late = || {
            let late = Instant::now() >= deadline;
            if late {
                log::info!("paste: the field took too long to answer, the focus stays where it is");
            }
            late
        };
        unsafe {
            if late() {
                return false;
            }
            if let Some(el) = remembered.filter(|el| takes_text(el)) {
                if el.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) {
                    log::info!("paste: still in the remembered field");
                    return true;
                }
                if late() {
                    return false;
                }
                if el.SetFocus().is_ok() {
                    std::thread::sleep(SETTLE);
                    log::info!("paste: back to the remembered field");
                    return true;
                }
            }
            match a.GetFocusedElement() {
                Ok(el) if takes_text(&el) => {
                    log::info!("paste: focus already in a field ({})", describe(&el));
                    return true;
                }
                Ok(el) => log::info!("paste: focus is not a field ({}), looking for one", describe(&el)),
                Err(e) => log::info!("paste: no focused element ({e}), looking for a field"),
            }
            if late() {
                return false;
            }
            let Ok(root) = a.ElementFromHandle(HWND(hwnd as *mut _)) else { return false };
            let cond = (|| {
                let edit = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0))?;
                let doc = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0))?;
                let kind = a.CreateOrCondition(&edit, &doc)?;
                let enabled = a.CreatePropertyCondition(UIA_IsEnabledPropertyId, &VARIANT::from(true))?;
                let focusable = a.CreatePropertyCondition(UIA_IsKeyboardFocusablePropertyId, &VARIANT::from(true))?;
                a.CreateAndCondition(&a.CreateAndCondition(&kind, &enabled)?, &focusable)
            })();
            let Ok(cond) = cond else { return false };
            // In a browser or web-based app, only its pages: never the address
            // bar. Every page counts, since apps like Claude have several.
            let pages = web_pages(a, &root);
            let scopes = if pages.is_empty() { vec![root.clone()] } else { pages.clone() };
            let mut fields = Vec::new();
            let mut seen = 0;
            for scope in &scopes {
                let Ok(found) = scope.FindAll(TreeScope_Descendants, &cond) else { continue };
                seen += found.Length().unwrap_or(0);
                for i in 0..found.Length().unwrap_or(0) {
                    if late() {
                        return false;
                    }
                    let Ok(el) = found.GetElement(i) else { continue };
                    if el.CurrentIsOffscreen().is_ok_and(|b| b.as_bool()) || !takes_text(&el) {
                        continue;
                    }
                    if let Ok(r) = el.CurrentBoundingRectangle() {
                        fields.push((el, (r.left, r.top, r.right, r.bottom)));
                    }
                }
            }
            let rects: Vec<_> = fields.iter().map(|(_, r)| *r).collect();
            if late() {
                return false;
            }
            let picked = pick_field(&rects);
            let ok = picked.is_some_and(|i| fields[i].0.SetFocus().is_ok());
            if ok {
                std::thread::sleep(SETTLE);
            }
            log::info!(
                "paste: {} candidate field(s) of {} found in {}, picked {:?}, focus {}",
                fields.len(),
                seen,
                if pages.is_empty() { "the window".to_string() } else { format!("{} page(s)", pages.len()) },
                picked.map(|i| describe(&fields[i].0)),
                if ok { "set" } else { "failed" }
            );
            ok
        }
    }

    fn worker(rx: mpsc::Receiver<Req>) {
        // MTA for the life of the thread: elements stay valid between calls.
        let auto: Option<IUIAutomation> = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        };
        if let Some(a) = &auto {
            if let Ok(a2) = a.cast::<IUIAutomation2>() {
                unsafe {
                    let _ = a2.SetConnectionTimeout(400);
                    let _ = a2.SetTransactionTimeout(400);
                }
            }
        }
        let mut elements: HashMap<u64, IUIAutomationElement> = HashMap::new();
        while let Ok(req) = rx.recv() {
            match req {
                Req::Capture(key, hwnd) => {
                    // The focused control is the active window's. The target
                    // can be another one (a full-screen app under the pointer,
                    // or a click elsewhere while the microphone opened), and
                    // going back to that control would take the paste with it.
                    let active = || crate::platform::foreground_window() == hwnd;
                    if let Some(a) = auto.as_ref().filter(|_| active()) {
                        if let Some(el) = unsafe { a.GetFocusedElement() }.ok().filter(|_| active()) {
                            elements.retain(|k, _| *k + 4 > key); // keep only recent sessions
                            elements.insert(key, el);
                        }
                    }
                }
                Req::Focus(key, hwnd, deadline, reply) => {
                    let ok = auto.as_ref().is_some_and(|a| focus_field_now(a, elements.get(&key), hwnd, deadline));
                    let _ = reply.send(ok);
                }
                Req::Value(deadline, reply) => {
                    let v = auto.as_ref().filter(|_| Instant::now() < deadline).and_then(|a| unsafe {
                        let el = a.GetFocusedElement().ok()?;
                        let p = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?;
                        p.CurrentValue().ok().map(|b| b.to_string())
                    });
                    let _ = reply.send(v);
                }
                Req::Drop(key) => {
                    elements.remove(&key);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod uia {
    use std::sync::mpsc;
    use std::time::Duration;

    pub enum Req {
        Capture(u64, isize),
        #[allow(dead_code)]
        Focus(u64, isize, mpsc::Sender<bool>),
        Drop(u64),
    }

    pub fn request(_r: Req) {}

    pub fn focus_field(_key: u64, _hwnd: isize, _timeout: Duration) -> bool {
        false
    }

    pub fn focused_value(_timeout: Duration) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod restore_tests {
    use super::*;

    #[test]
    fn sound_files_are_pasted_only_into_a_target_with_auto_paste() {
        assert!(pastes_files(2, true, true, true));
        assert!(!pastes_files(0, true, true, true));
        assert!(!pastes_files(2, false, true, true));
        assert!(!pastes_files(2, true, false, true));
    }

    #[test]
    fn sound_files_are_not_pasted_when_the_clipboard_cannot_be_put_back() {
        assert!(!pastes_files(2, true, true, false));
    }

    fn win(hwnd: isize, app: bool, fullscreen: bool, monitor: isize) -> Option<platform::WindowInfo> {
        Some(platform::WindowInfo { hwnd, app, fullscreen, monitor })
    }

    #[test]
    fn the_active_app_wins_on_its_own_monitor() {
        assert_eq!(pick_window(win(1, true, false, 10), win(2, true, true, 10), || 9), Some(1));
        assert_eq!(pick_window(win(1, true, false, 10), win(2, true, false, 20), || 9), Some(1));
    }

    #[test]
    fn a_full_screen_app_under_the_pointer_on_another_monitor_wins() {
        assert_eq!(pick_window(win(1, true, false, 10), win(2, true, true, 20), || 9), Some(2));
    }

    #[test]
    fn desktop_or_taskbar_active_falls_back_to_what_is_in_view() {
        assert_eq!(pick_window(win(1, false, true, 10), win(2, true, false, 10), || 9), Some(2));
        assert_eq!(pick_window(win(1, false, true, 10), win(3, false, false, 10), || 9), Some(9));
        assert_eq!(pick_window(None, None, || 0), None);
    }

    #[test]
    fn text_fields_take_the_paste_but_a_browser_page_does_not() {
        assert!(accepts_text(Kind::Edit, None));
        assert!(accepts_text(Kind::Edit, Some(false)));
        assert!(!accepts_text(Kind::Edit, Some(true)));
        assert!(accepts_text(Kind::Document, None)); // Word, Notepad
        assert!(!accepts_text(Kind::Document, Some(true))); // a web page
        assert!(!accepts_text(Kind::Other, None)); // a button, a list
    }

    #[test]
    fn the_lowest_visible_field_wins_like_a_chat_box() {
        let search = (100, 40, 400, 70);
        let message = (100, 900, 1200, 960);
        assert_eq!(pick_field(&[search, message]), Some(1));
        assert_eq!(pick_field(&[(0, 0, 0, 0), search]), Some(1));
        assert_eq!(pick_field(&[(10, 10, 100, 500), (10, 400, 900, 500)]), Some(1)); // same bottom: bigger
        assert_eq!(pick_field(&[]), None);
    }

    #[test]
    fn retries_only_when_a_readable_field_did_not_change() {
        assert!(paste_dropped(Some("hola"), Some("hola")));
        assert!(!paste_dropped(Some("hola"), Some("hola mundo")));
        assert!(!paste_dropped(None, Some("hola")));
        assert!(!paste_dropped(Some("hola"), None));
        assert!(!paste_dropped(None, None));
    }

    #[test]
    fn a_late_insert_is_not_pasted_twice() {
        // Still unchanged after the second look: resend.
        assert!(needs_resend(Some("hola"), Some("hola"), Some("hola")));
        // The slow field caught up meanwhile: do not send it again.
        assert!(!needs_resend(Some("hola"), Some("hola"), Some("hola mundo")));
        // Unreadable at the second look: never risk a double paste.
        assert!(!needs_resend(Some("hola"), Some("hola"), None));
        // The first check already saw the change.
        assert!(!needs_resend(Some("hola"), Some("hola mundo"), Some("hola mundo")));
    }

    #[test]
    fn restores_only_if_nobody_copied_meanwhile() {
        assert!(should_restore(41, 41));
        assert!(!should_restore(41, 42));
    }

    // `on_sent` closes the folder: it must never run when nothing was pasted.
    #[test]
    fn nothing_to_paste_never_reports_a_sent_paste() {
        let mut sent = false;
        assert_eq!(deliver("   ", None, true, true, || sent = true), Delivery::from(Outcome::None));
        assert_eq!(deliver("hola", None, false, false, || sent = true), Delivery::from(Outcome::None));
        assert!(!sent);
    }

    #[test]
    fn a_plain_outcome_is_a_delivery_that_was_not_blocked() {
        for o in [Outcome::Pasted, Outcome::Copied, Outcome::None] {
            assert_eq!(Delivery::from(o), Delivery { outcome: o, admin_blocked: false });
        }
    }
}
