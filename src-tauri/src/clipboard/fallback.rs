//! Non-Windows stand-ins for the listener glue (macOS paths are compile-gated
//! and untested in v1).

use super::reader::Read;

pub fn start(_on_change: impl Fn() + Send + Sync + 'static) {}

pub fn is_own_window(_hwnd: isize) -> bool {
    false
}

pub fn paste_target() -> isize {
    crate::platform::foreground_window()
}

pub fn cursor_scale() -> f64 {
    crate::platform::monitor_under_cursor()
        .map(|m| m.scale)
        .unwrap_or(1.0)
}

pub fn read() -> Read {
    Read::Skip("unsupported platform")
}

pub fn read_filtered(_excluded_apps: &[String]) -> Read {
    Read::Skip("unsupported platform")
}
