//! Non-Windows placeholder implementation (macOS port pending). Compiles and
//! fails gracefully; never panics.

use super::{Bitmap, MonitorInfo, Rect};
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{Runtime, WebviewWindow};

pub fn monitors() -> Vec<MonitorInfo> {
    Vec::new()
}
pub fn monitors_geometry() -> Vec<MonitorInfo> {
    Vec::new()
}
pub fn cursor_pos() -> (i32, i32) {
    (0, 0)
}
pub fn virtual_screen() -> Rect {
    Rect::default()
}
pub fn capture_rect(_r: Rect) -> Result<Bitmap> {
    bail!("screen capture not implemented on this platform yet")
}
pub fn capture_virtual_screen() -> Result<(Rect, Bitmap)> {
    bail!("screen capture not implemented on this platform yet")
}
pub fn hwnd_of<R: Runtime>(_w: &WebviewWindow<R>) -> isize {
    0
}
pub fn foreground_window() -> isize {
    0
}
pub fn window_info(_h: isize) -> Option<super::WindowInfo> {
    None
}
pub fn window_under_cursor() -> isize {
    0
}
pub fn topmost_app_window() -> isize {
    0
}
pub fn window_exists(_h: isize) -> bool {
    false
}
pub fn window_process_name(_h: isize) -> Option<String> {
    None
}
/// Never blocks: there is no elevation to read here.
pub fn input_blocked(_h: isize) -> bool {
    false
}
pub fn window_title(_h: isize) -> String {
    String::new()
}
pub fn focus_window(_h: isize) -> bool {
    false
}
pub fn set_no_activate<R: Runtime>(_w: &WebviewWindow<R>, _on: bool) {}
pub fn set_tool_window<R: Runtime>(_w: &WebviewWindow<R>) {}
pub fn text_scale() -> f64 {
    1.0
}
pub fn run_entry(_name: &str) -> Option<String> {
    None
}
pub fn set_run_entry(_name: &str, _command: &str) -> anyhow::Result<()> {
    Ok(())
}
pub fn set_window_region<R: Runtime>(w: &WebviewWindow<R>, r: super::Region) {
    let _ = w.set_ignore_cursor_events(!matches!(r, super::Region::Full));
}
pub fn trim_when_idle<R: Runtime>(_w: &WebviewWindow<R>) {}
pub fn wake_for_reload<R: Runtime>(_w: &WebviewWindow<R>) {}
pub fn hide_window<R: Runtime>(w: &WebviewWindow<R>) {
    let _ = w.hide();
}
pub fn show_no_activate<R: Runtime>(w: &WebviewWindow<R>) {
    let _ = w.show();
}
pub fn show_and_focus<R: Runtime>(w: &WebviewWindow<R>) {
    let _ = w.show();
    let _ = w.set_focus();
}
pub fn exclude_from_capture<R: Runtime>(w: &WebviewWindow<R>, on: bool) {
    let _ = w.set_content_protected(on);
}
/// Thread priorities are left alone off Windows.
pub fn lower_thread_priority() {}
/// No renderer hook off Windows.
pub fn shell_thumbnail(_p: &std::path::Path, _size: i32) -> Option<super::Bitmap> {
    None
}

pub fn on_dropped_files<R: Runtime>(_w: &WebviewWindow<R>, _accept: fn(&str) -> bool, _on_files: impl Fn(Vec<String>) + Send + 'static) {}

pub fn on_renderer_exit<R: Runtime>(_w: &WebviewWindow<R>, _on_exit: impl Fn() + Send + 'static) {}
pub fn set_window_rect<R: Runtime>(w: &WebviewWindow<R>, r: Rect) {
    let _ = w.set_position(tauri::PhysicalPosition::new(r.x, r.y));
    let _ = w.set_size(tauri::PhysicalSize::new(r.w as u32, r.h as u32));
}
pub fn wait_modifiers_released(_t: Duration) -> bool {
    true
}
pub fn send_paste() -> std::time::Duration {
    std::time::Duration::ZERO
}
pub fn send_copy() {}
pub fn window_class(_h: isize) -> String {
    String::new()
}
pub fn mask_menu_key() {}
pub fn arm_menu_mask_on_release() {}
pub fn vk_for_code(_code: &str) -> Option<u16> {
    None
}
pub fn key_exists(_code: &str) -> bool {
    true
}
pub fn key_down(_vk: u16) -> bool {
    false
}
pub fn transient_format_names() -> [&'static str; 2] {
    ["", ""]
}
pub fn clipboard_set_text(_t: &str, _transient: bool) -> Result<()> {
    bail!("clipboard not implemented on this platform yet")
}
pub fn clipboard_set_image(_b: &Bitmap, _transient: bool) -> Result<()> {
    bail!("clipboard not implemented on this platform yet")
}
pub fn clipboard_set_image_with_png(_b: &Bitmap, _png: Option<&[u8]>, _transient: bool) -> Result<()> {
    bail!("clipboard not implemented on this platform yet")
}
pub fn clipboard_set_files(_p: &[PathBuf], _t: Option<&str>, _transient: bool) -> Result<()> {
    bail!("clipboard not implemented on this platform yet")
}
pub struct ClipSnapshot;
pub fn clipboard_snapshot() -> Option<ClipSnapshot> {
    None
}
pub fn clipboard_restore(_s: &ClipSnapshot) -> Result<()> {
    Ok(())
}
pub fn clipboard_sequence() -> u32 {
    0
}
pub fn clipboard_text() -> Option<String> {
    None
}
pub fn open_path(p: &Path) -> Result<()> {
    std::process::Command::new("open").arg(p).spawn()?;
    Ok(())
}
pub fn reveal_path(p: &Path) -> Result<()> {
    std::process::Command::new("open").arg("-R").arg(p).spawn()?;
    Ok(())
}
pub fn print_file(p: &Path) -> Result<()> {
    std::process::Command::new("lp").arg(p).spawn()?;
    Ok(())
}

pub fn apps_use_light_theme() -> bool {
    false
}
