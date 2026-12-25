//! CaptionTool — dictation, captures, screen recording and clipboard history.
//!
//! Core (this crate root) owns: settings, database, tray, hotkeys, toasts,
//! window factory, updates, watchdog and the OS layer. Feature modules plug in
//! through the signatures defined in `src/stubs/*.rs`; each can be swapped for
//! its stub with `--no-default-features --features <others>`.

pub mod autostart;
pub mod busy;
pub mod db;
pub mod dir_rename;
pub mod error;
pub mod hotkeys;
pub mod lone_key;
pub mod legacy;
pub mod logbuf;
pub mod media_history;
pub mod net;
pub mod paths;
pub mod platform;
pub mod power;
pub mod rpc;
pub mod secrets;
pub mod session;
pub mod settings;
pub mod status;
pub mod temp_sweep;
pub mod toast;
pub mod tray;
pub mod updater;
pub mod watchdog;
pub mod whatsnew;
pub mod winmgr;

#[cfg(feature = "capture")]
pub mod capture;
#[cfg(not(feature = "capture"))]
#[path = "stubs/capture.rs"]
pub mod capture;

#[cfg(feature = "dictation")]
pub mod dictation;
#[cfg(not(feature = "dictation"))]
#[path = "stubs/dictation.rs"]
pub mod dictation;

#[cfg(feature = "recording")]
pub mod recording;
#[cfg(not(feature = "recording"))]
#[path = "stubs/recording.rs"]
pub mod recording;

#[cfg(feature = "clipboard")]
pub mod clipboard;
#[cfg(not(feature = "clipboard"))]
#[path = "stubs/clipboard.rs"]
pub mod clipboard;

use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

/// Whether the close button hides the window instead of destroying it.
/// Settings and the recorder are built on demand and destroyed on close: each
/// idle webview costs tens of MB. The recorder only hides while a recording
/// made in it is running, so its page keeps receiving the levels.
fn hide_on_close(label: &str, dictation_busy: bool) -> bool {
    label == "recorder" && dictation_busy
}

/// Arguments of the Windows Run entry: start in the tray.
const AUTOSTART_ARGS: [&str; 1] = ["--hidden"];

pub fn apply_autostart(app: &AppHandle, enabled: bool) -> error::AppResult<()> {
    let al = app.autolaunch();
    let current = al.is_enabled().unwrap_or(false);
    if current != enabled {
        let r = if enabled { al.enable() } else { al.disable() };
        r.map_err(|e| error::AppError::new("autostart", "No se pudo cambiar el inicio automático").with_detail(e.to_string()))?;
    }
    if enabled {
        autostart::repair(&app.package_info().name, &AUTOSTART_ARGS);
    }
    Ok(())
}

/// A piece of start-up work for the main thread.
type Step = Box<dyn FnOnce() + Send>;

/// Post each step once the one before it has run, so what reached the main
/// loop meanwhile is handled in between. `post` returns false when the loop is
/// gone. Not from the main thread: it waits for it.
fn one_at_a_time(steps: Vec<Step>, mut post: impl FnMut(Step) -> bool) {
    for step in steps {
        let (done, ran) = std::sync::mpsc::channel::<()>();
        let task: Step = Box::new(move || {
            step();
            let _ = done.send(());
        });
        // A dropped task drops `done`, which ends the wait too.
        if !post(task) || ran.recv().is_err() {
            break;
        }
    }
}

fn setup(app: &AppHandle) {
    let t0 = std::time::Instant::now();
    winmgr::mark_main_thread();
    // Before anything opens a file: the folders may still have their old name.
    paths::init(app);
    logbuf::attach_file(&paths::logs_dir(app));
    dir_rename::flush_log();
    log::info!("Lightsper {} starting", app.package_info().version);

    let s = settings::init(app);
    power::set(power::Level::from_setting(&s.appearance.power));
    // Asset-scope grants are not persisted: re-allow the custom background folder.
    if let Some(dir) = s.appearance.custom_background.as_deref().and_then(|p| std::path::Path::new(p).parent()) {
        let _ = app.asset_protocol_scope().allow_directory(dir, false);
    }
    if let Err(e) = db::init(app) {
        log::error!("database: {e:#}");
    }
    if let Err(e) = media_history::init(app) {
        log::error!("media history: {e:#}");
    }
    status::init(app);
    secrets::preload();

    if let Err(e) = tray::init(app) {
        log::error!("tray: {e}");
    }

    for (name, r) in [
        ("capture", capture::init(app)),
        ("dictation", dictation::init(app)),
        ("recording", recording::init(app)),
        ("clipboard", clipboard::init(app)),
    ] {
        if let Err(e) = r {
            log::error!("{name} init: {e:#}");
        }
    }
    temp_sweep::start(app);

    let hotkey_errors = hotkeys::register_all(app);
    for (action, err) in &hotkey_errors {
        log::warn!("hotkey {action:?}: {}", err.message);
    }
    if hotkeys::retries_startup_failures(&hotkey_errors) {
        // Another app holds a combination, maybe only for a moment (the
        // previous instance during an update): try again, and let the notice
        // wait for the first retry so it names only what still fails.
        hotkeys::retry_startup_failures(app);
    } else if let Some(msg) = hotkeys::startup_notice(&hotkey_errors) {
        let app = app.clone();
        // Let the shell settle so the toast is seen, not lost behind startup.
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            toast::error(&app, &msg);
        });
    }

    if s.app.autostart && autostart::disabled_in_task_manager(&app.package_info().name) {
        // The user turned it off in Task Manager: respect that, show it as off.
        log::info!("autostart: disabled in Task Manager, turning the setting off");
        if let Err(e) = settings::update(app, &serde_json::json!({ "app": { "autostart": false } })) {
            log::warn!("autostart setting: {e}");
        }
    } else if let Err(e) = apply_autostart(app, s.app.autostart) {
        log::warn!("{e}");
    }
    whatsnew::on_startup(app, updater::take_update_marker(app));
    // After an update from the CaptionTool-named build, drop the old copy.
    // Delayed so the installer that just updated us has fully exited.
    let data = paths::data_dir(app);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(5));
        legacy::remove_old_install(&data);
    });

    // The tray and toasts are ready before setup returns. The other hidden
    // windows are built right after, one per main-loop turn in order of likely
    // use, so the tray answers while they load. A hotkey that fires before its
    // window exists builds it on demand. Settings is built on its first open.
    // Windows built on use in every level (recording) are skipped.
    let level = power::level();
    tray::prewarm(app);
    if power::preloads(level, toast::LABEL) {
        toast::prewarm(app);
    }
    log::info!("startup core ready in {} ms", t0.elapsed().as_millis());
    // Each step keeps its background work (clipboard history, replay buffer)
    // and builds its windows only when the level preloads them.
    let warm: [fn(&AppHandle); 4] = [dictation::prewarm, capture::prewarm, clipboard::prewarm, recording::prewarm];
    let mut steps: Vec<Step> = warm
        .into_iter()
        .map(|f| {
            let h = app.clone();
            Box::new(move || f(&h)) as Step
        })
        .collect();
    steps.push(Box::new(move || log::info!("startup windows ready in {} ms", t0.elapsed().as_millis())));
    // From a thread of its own: `run_on_main_thread` called on the main thread
    // runs the task at once, which built every window before setup returned.
    let h = app.clone();
    std::thread::spawn(move || one_at_a_time(steps, |step| h.run_on_main_thread(step).is_ok()));

    let hidden_launch = std::env::args().any(|a| a == "--hidden");
    if !s.onboarding_done {
        winmgr::open_onboarding(app);
    } else if !hidden_launch {
        toast::show(app, "Lightsper está listo en la bandeja", toast::Kind::Info);
    }
    // After the "ready" toast: a toast replaces the previous one, so this notice wins.
    session::start(app);

    watch_settings(app);
    watchdog::start(app);
    updater::schedule(app);
}

/// The power level changed. The hidden windows the new level does not keep
/// are closed, and any window it keeps that is missing is loaded again, so
/// its first use is instant (each prewarm checks `power::preloads`).
fn power_changed(app: &AppHandle, level: power::Level) {
    power::set(level);
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        for (label, w) in app.webview_windows() {
            if power::may_close_now(level, &label, recording::running()) && !w.is_visible().unwrap_or(true) {
                let _ = w.destroy();
            }
        }
        clipboard::prewarm_panel(&app);
        recording::prewarm_windows(&app);
    });
}

/// React to settings changes that affect the core.
fn watch_settings(app: &AppHandle) {
    let mut rx = settings::subscribe(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut prev = rx.borrow().clone();
        while rx.changed().await.is_ok() {
            let next = rx.borrow().clone();
            if next.appearance.power != prev.appearance.power {
                power_changed(&app, power::Level::from_setting(&next.appearance.power));
            }
            if next.hotkeys != prev.hotkeys {
                hotkeys::register_all(&app);
            }
            if next.appearance.theme != prev.appearance.theme || next.appearance.mode != prev.appearance.mode {
                winmgr::repaint_ground(&app);
            }
            if next.capture.search_text && !prev.capture.search_text {
                capture::search_text_turned_on(&app);
            }
            prev = next;
        }
    });
}

/// Log panics (any thread) with their location, then flush so the line
/// survives the crash that may follow.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{}", panic_message(info));
        log::logger().flush();
        default(info);
    }));
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let msg = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(|s| s.as_str())).unwrap_or("non-string payload");
    let thread = std::thread::current();
    let at = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_else(|| "unknown location".into());
    format!("panic in thread '{}': {msg} at {at}", thread.name().unwrap_or("<unnamed>"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logbuf::install();
    install_panic_hook();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            winmgr::open_settings(app, None);
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(AUTOSTART_ARGS.to_vec())))
        .plugin(hotkeys::plugin())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("ct", rpc::protocol_handler)
        .invoke_handler(tauri::generate_handler![rpc::rpc, rpc::rpc_bin])
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(focused) => winmgr::on_focus_changed(window, *focused),
            WindowEvent::CloseRequested { api, .. } => {
                // Alt+F4 on a capture overlay cancels the capture instead of destroying it.
                if capture::on_close_requested(window.app_handle(), window.label()) {
                    api.prevent_close();
                    return;
                }
                let busy = window.label() == "recorder" && dictation::is_busy(window.app_handle());
                if hide_on_close(window.label(), busy) {
                    api.prevent_close();
                    // Through the platform layer, so the closed page goes to rest.
                    match window.app_handle().get_webview_window(window.label()) {
                        Some(w) => platform::hide_window(&w),
                        None => {
                            let _ = window.hide();
                        }
                    }
                } else if window.label() == "settings" {
                    winmgr::remember_position(window);
                }
            }
            WindowEvent::Destroyed => {
                winmgr::forget_ready(window.label());
                watchdog::forget(window.label());
                // A page destroyed while editing a hotkey never resumes them.
                hotkeys::editor_gone(window.app_handle(), window.label());
                dictation::on_window_destroyed(window.app_handle(), window.label());
                // A capture overlay closed after use is built again, tiny.
                if window.label().starts_with("capture-") {
                    capture::rebuild_overlays_now(window.app_handle());
                }
            }
            // Windows switched between light and dark: "Como Windows" follows.
            WindowEvent::ThemeChanged(_) => winmgr::repaint_ground(window.app_handle()),
            _ => {}
        })
        .setup(|app| {
            setup(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Lightsper");

    app.run(|app, event| match event {
        // Tray app: closing every window must not quit. Only app.exit() does.
        RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                api.prevent_exit();
            }
        }
        // Stop the replay buffer and delete its ring so no screen footage stays on disk (R3).
        RunEvent::Exit => {
            recording::on_exit(app);
            session::clean_exit(app);
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_busy_recorder_hides_on_close() {
        assert!(!hide_on_close("settings", true));
        assert!(!hide_on_close("recorder", false));
        assert!(hide_on_close("recorder", true));
        assert!(!hide_on_close("tray", true));
    }

    /// The next window is queued only once the one before it was built, so
    /// what arrived meanwhile (a hotkey, a tray click) is answered first.
    #[test]
    fn startup_windows_are_queued_one_at_a_time() {
        use std::sync::{mpsc, Arc};
        let ran = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let (queue, main_loop) = mpsc::channel::<Step>();
        let steps: Vec<Step> = (0..3)
            .map(|i| {
                let ran = ran.clone();
                Box::new(move || ran.lock().push(i)) as Step
            })
            .collect();
        let poster = std::thread::spawn(move || one_at_a_time(steps, |s| queue.send(s).is_ok()));
        while let Ok(step) = main_loop.recv() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            assert!(main_loop.try_recv().is_err(), "nothing else queued behind this one");
            step();
        }
        poster.join().unwrap();
        assert_eq!(*ran.lock(), [0, 1, 2]);
    }

    #[test]
    fn a_panic_is_logged_with_message_and_location() {
        let logged = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
        let sink = logged.clone();
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| *sink.lock() = panic_message(info)));
        let _ = std::thread::Builder::new().name("worker-x".into()).spawn(|| panic!("boom {}", 7)).unwrap().join();
        std::panic::set_hook(prev);
        let m = logged.lock().clone();
        assert!(m.contains("worker-x") && m.contains("boom 7") && m.contains("lib.rs"), "{m}");
    }
}
