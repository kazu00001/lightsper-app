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
    fn command_matches_the_plugin_format() {
        assert_eq!(command(Path::new(EXE), &["--hidden"]), format!("{EXE} --hidden"));
    }
}
