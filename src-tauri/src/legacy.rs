//! The app was published as "CaptionTool" before it became "Lightsper". The
//! renamed installer goes to a new folder, so updating from CaptionTool would
//! leave the old copy installed and starting with Windows next to the new one.
//! On startup, the new copy removes the old one: its autostart entry first,
//! then a silent run of its uninstaller. Settings and history are shared (same
//! app identifier) and the uninstaller keeps them.

use std::path::Path;

/// Whether the old install should be removed: it exists and we are not it.
pub(crate) fn should_remove(old_uninstaller_exists: bool, current_exe: &Path, old_dir: &Path) -> bool {
    old_uninstaller_exists && !current_exe.starts_with(old_dir)
}

#[cfg(windows)]
pub fn remove_old_install() {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
    let old_dir = Path::new(&local).join("CaptionTool");
    let uninstaller = old_dir.join("uninstall.exe");
    let Ok(exe) = std::env::current_exe() else { return };
    if !should_remove(uninstaller.exists(), &exe, &old_dir) {
        return;
    }
    log::info!("legacy: removing the old CaptionTool install");
    let _ = Command::new("reg")
        .args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "CaptionTool", "/f"])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    if let Err(e) = Command::new(&uninstaller).arg("/S").creation_flags(CREATE_NO_WINDOW).spawn() {
        log::warn!("legacy: could not start the old uninstaller: {e}");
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
}
