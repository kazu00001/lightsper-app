//! The app was published as "CaptionTool" before it became "Lightsper". The
//! renamed installer goes to a new folder, so updating from CaptionTool would
//! leave the old copy installed and starting with Windows next to the new one.
//! On startup, the new copy removes the old one directly: its autostart entry,
//! its folder, its shortcuts and its uninstall entry. The old uninstaller is
//! never run (it has this app's exe name and could kill the running process).
//! Settings and history are shared (same app identifier) and are not touched.

use std::path::Path;

/// Whether the old install should be removed: it exists and we are not it.
pub(crate) fn should_remove(old_uninstaller_exists: bool, current_exe: &Path, old_dir: &Path) -> bool {
    // Windows paths are case-insensitive: a shortcut with another casing must
    // still be recognised as the old install itself.
    let lower = |p: &Path| std::path::PathBuf::from(p.to_string_lossy().to_lowercase());
    old_uninstaller_exists && !lower(current_exe).starts_with(lower(old_dir))
}

/// The old install is removed at most this many times; after that we stop
/// trying (a locked folder must not be retried on every launch).
const MAX_ATTEMPTS: u32 = 2;

/// Parse the stored attempt counter and return the number for this attempt, or
/// `None` when the limit was already reached. Garbage counts as zero.
pub(crate) fn next_attempt(stored: &str) -> Option<u32> {
    let done: u32 = stored.trim().parse().unwrap_or(0);
    (done < MAX_ATTEMPTS).then_some(done + 1)
}

#[cfg(windows)]
fn reg_delete(key: &str, value: Option<&str>) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new("reg");
    c.args(["delete", key]);
    match value {
        Some(v) => c.args(["/v", v, "/f"]),
        None => c.arg("/f"),
    };
    match c.creation_flags(CREATE_NO_WINDOW).status() {
        Ok(st) if st.success() => log::info!("legacy: removed registry entry {key} {}", value.unwrap_or("")),
        Ok(_) => log::debug!("legacy: registry entry {key} {} not present", value.unwrap_or("")),
        Err(e) => log::warn!("legacy: reg delete {key} failed: {e}"),
    }
}

/// Remove the old CaptionTool install directly. Only the old folder, its
/// shortcuts and its HKCU entries are touched; user data lives under the app
/// identifier folders and is shared with this app.
#[cfg(windows)]
pub fn remove_old_install() {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
    let old_dir = Path::new(&local).join("CaptionTool");
    let uninstaller = old_dir.join("uninstall.exe");
    let Ok(exe) = std::env::current_exe() else { return };
    if !should_remove(uninstaller.exists(), &exe, &old_dir) {
        return;
    }
    // A junction/symlink there is not an install we made: leave it alone.
    if std::fs::symlink_metadata(&old_dir).map(|m| m.file_type().is_symlink()).unwrap_or(true) {
        log::warn!("legacy: {old_dir:?} is not a plain folder, skipping");
        return;
    }
    let appdata = std::env::var_os("APPDATA");
    let counter = appdata.as_ref().map(|a| Path::new(a).join("com.captiontool.app").join("legacy-removal-attempts"));
    if let Some(counter) = &counter {
        let stored = std::fs::read_to_string(counter).unwrap_or_default();
        let Some(n) = next_attempt(&stored) else {
            log::info!("legacy: giving up on the old install after {MAX_ATTEMPTS} attempts");
            return;
        };
        let _ = std::fs::write(counter, n.to_string());
    }
    log::info!("legacy: removing the old CaptionTool install at {old_dir:?}");

    reg_delete(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", Some("CaptionTool"));
    reg_delete(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\CaptionTool", None);

    // Shortcuts created by the old NSIS installer (Start menu, desktop).
    let mut links = Vec::new();
    let programs = appdata.as_ref().map(|a| Path::new(a).join(r"Microsoft\Windows\Start Menu\Programs"));
    if let Some(p) = &programs {
        links.push(p.join("CaptionTool.lnk"));
        links.push(p.join("CaptionTool").join("CaptionTool.lnk"));
    }
    if let Some(u) = std::env::var_os("USERPROFILE") {
        links.push(Path::new(&u).join("Desktop").join("CaptionTool.lnk"));
    }
    for l in links {
        if l.exists() {
            match std::fs::remove_file(&l) {
                Ok(()) => log::info!("legacy: removed shortcut {l:?}"),
                Err(e) => log::warn!("legacy: could not remove shortcut {l:?}: {e}"),
            }
        }
    }
    if let Some(p) = &programs {
        // Only succeeds when the start-menu folder is already empty.
        let _ = std::fs::remove_dir(p.join("CaptionTool"));
    }

    match std::fs::remove_dir_all(&old_dir) {
        Ok(()) => log::info!("legacy: old install folder removed"),
        Err(e) => log::warn!("legacy: could not fully remove {old_dir:?}: {e}"),
    }
}

#[cfg(not(windows))]
pub fn remove_old_install() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_the_old_install_only_from_another_folder() {
        let old = Path::new(r"C:\Users\u\AppData\Local\CaptionTool");
        let new_exe = Path::new(r"C:\Users\u\AppData\Local\Lightsper\captiontool.exe");
        let old_exe = Path::new(r"C:\Users\u\AppData\Local\CaptionTool\captiontool.exe");
        assert!(should_remove(true, new_exe, old));
        assert!(!should_remove(true, old_exe, old));
        assert!(!should_remove(false, new_exe, old));
    }

    #[test]
    fn removal_ignores_path_case() {
        let old = Path::new(r"C:\Users\u\AppData\Local\CaptionTool");
        let exe = Path::new(r"c:\users\u\appdata\local\captiontool\captiontool.exe");
        assert!(!should_remove(true, exe, old));
        let other = Path::new(r"c:\users\u\appdata\local\lightsper\captiontool.exe");
        assert!(should_remove(true, other, old));
    }

    #[test]
    fn removal_is_attempted_at_most_twice() {
        assert_eq!(next_attempt(""), Some(1));
        assert_eq!(next_attempt("1"), Some(2));
        assert_eq!(next_attempt("2\n"), None);
        assert_eq!(next_attempt("garbage"), Some(1));
    }
}
