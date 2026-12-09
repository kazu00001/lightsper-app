//! Start with Windows. The autostart plugin only checks that the Run entry
//! exists, not where it points: an entry left by another copy of the app (an
//! older install folder, a sandboxed test build) stays "enabled" while
//! Windows has nothing to start. On startup we point it back at this exe.

use std::path::Path;

/// Whether the Run entry `stored` starts this `exe` (quoted or not, any case).
pub(crate) fn points_to(stored: &str, exe: &Path) -> bool {
    let cmd = stored.trim().trim_start_matches('"').to_lowercase();
    let exe = exe.to_string_lossy().to_lowercase();
    match cmd.strip_prefix(&exe) {
        Some(rest) => rest.is_empty() || rest.starts_with('"') || rest.starts_with(' '),
        None => false,
    }
}

/// The command the autostart plugin writes for `exe`.
pub(crate) fn command(exe: &Path, args: &[&str]) -> String {
    format!("{} {}", exe.display(), args.join(" "))
}

/// Whether the Task Manager state bytes (StartupApproved/Run) say the user
/// turned the entry off. The first byte is 2 or 6 when enabled and 3 or 7 when
/// disabled (the low bit); an absent or short value means enabled.
pub(crate) fn approval_is_disabled(state: Option<&[u8]>) -> bool {
    state.and_then(|b| b.first()).is_some_and(|b| b & 1 == 1)
}

/// The user disabled the entry `name` in Task Manager > Startup apps.
pub fn disabled_in_task_manager(name: &str) -> bool {
    #[cfg(windows)]
    {
        approval_is_disabled(crate::platform::startup_approved(name).as_deref())
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        false
    }
}

/// Point an existing Run entry named `name` back at this exe. Leaves the
/// Task Manager on/off state alone.
pub fn repair(name: &str, args: &[&str]) {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(stored) = crate::platform::run_entry(name) else { return };
    if points_to(&stored, &exe) {
        return;
    }
    let cmd = command(&exe, args);
    match crate::platform::set_run_entry(name, &cmd) {
        Ok(()) => log::info!("autostart: entry pointed to '{stored}', now '{cmd}'"),
        Err(e) => log::warn!("autostart: could not repair the entry: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\u\AppData\Local\Lightsper\captiontool.exe";

    #[test]
    fn an_entry_for_this_exe_is_kept() {
        let exe = Path::new(EXE);
        assert!(points_to(&command(exe, &["--hidden"]), exe));
        assert!(points_to(r#""C:\Users\u\AppData\Local\Lightsper\captiontool.exe" --hidden"#, exe));
        assert!(points_to(r"c:\users\u\appdata\local\lightsper\CAPTIONTOOL.EXE", exe));
    }

    #[test]
    fn an_entry_for_another_copy_is_repaired() {
        let exe = Path::new(EXE);
        let sandbox = r"C:\Users\u\AppData\Local\Packages\Claude_x\LocalCache\Local\Lightsper\captiontool.exe --hidden";
        assert!(!points_to(sandbox, exe));
        assert!(!points_to(r"C:\Users\u\AppData\Local\CaptionTool\captiontool.exe --hidden", exe));
        assert!(!points_to(r"C:\Users\u\AppData\Local\Lightsper\captiontool.exe.old --hidden", exe));
    }

    #[test]
    fn task_manager_state_is_read_from_the_first_byte() {
        let mut enabled = vec![0u8; 12];
        enabled[0] = 2;
        let mut disabled = vec![0u8; 12];
        disabled[0] = 3;
        assert!(!approval_is_disabled(Some(&enabled)));
        assert!(approval_is_disabled(Some(&disabled)));
        assert!(!approval_is_disabled(Some(&[6])));
        assert!(approval_is_disabled(Some(&[7])));
        assert!(!approval_is_disabled(Some(&[])));
        assert!(!approval_is_disabled(None));
    }

    #[test]
    fn command_matches_the_plugin_format() {
        assert_eq!(command(Path::new(EXE), &["--hidden"]), format!("{EXE} --hidden"));
    }
}
