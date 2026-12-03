//! CaptionTool — dictation, captures, screen recording and clipboard history.
//!
//! Core (this crate root) owns: settings, database, tray, hotkeys, toasts,
//! window factory, updates, watchdog and the OS layer. Feature modules plug in
//! through the signatures defined in `src/stubs/*.rs`; each can be swapped for
//! its stub with `--no-default-features --features <others>`.

pub mod autostart;
pub mod busy;
pub mod db;
pub mod error;
pub mod hotkeys;
pub mod legacy;
pub mod logbuf;
pub mod media_history;
pub mod net;
pub mod paths;
pub mod platform;
pub mod rpc;
pub mod secrets;
pub mod settings;
pub mod status;
pub mod toast;
pub mod tray;
pub mod updater;
pub mod watchdog;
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

/// Windows whose close button hides them (they stay prewarmed).
const HIDE_ON_CLOSE: [&str; 2] = ["settings", "recorder"];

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

fn setup(app: &AppHandle) {
    let t0 = std::time::Instant::now();
    winmgr::mark_main_thread();
    logbuf::attach_file(&paths::logs_dir(app));
    log::info!("Lightsper {} starting", app.package_info().version);

    let s = settings::init(app);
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

    let hotkey_errors = hotkeys::register_all(app);
    for (action, err) in &hotkey_errors {
        log::warn!("hotkey {action:?}: {}", err.message);
    }
    if let Some(msg) = hotkeys::startup_notice(&hotkey_errors) {
        let app = app.clone();
        // Let the shell settle so the toast is seen, not lost behind startup.
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            toast::error(&app, &msg);
        });
    }

    if let Err(e) = apply_autostart(app, s.app.autostart) {
        log::warn!("{e}");
    }
    updater::announce_if_updated(app);
    // After an update from the CaptionTool-named build, drop the old copy.
    // Delayed so the installer that just updated us has fully exited.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(5));
        legacy::remove_old_install();
    });

    // The tray and toasts are ready before setup returns. The other hidden
    // windows are built right after, one per main-loop turn in order of likely
    // use, so the tray answers while they load. A hotkey that fires before its
    // window exists builds it on demand.
    tray::prewarm(app);
    toast::prewarm(app);
    log::info!("startup core ready in {} ms", t0.elapsed().as_millis());
    let warm: [fn(&AppHandle); 4] = [dictation::prewarm, capture::prewarm, clipboard::prewarm, recording::prewarm];
    for (i, f) in warm.into_iter().enumerate() {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            f(&h);
            if i == 3 {
                log::info!("startup windows ready in {} ms", t0.elapsed().as_millis());
            }
        });
    }

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        let h = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let _ = winmgr::build(&h, &winmgr::settings_opts());
        });
    });

    let hidden_launch = std::env::args().any(|a| a == "--hidden");
    if !s.onboarding_done {
        winmgr::open_onboarding(app);
    } else if !hidden_launch {
        toast::show(app, "Lightsper está listo en la bandeja", toast::Kind::Info);
    }

    watch_settings(app);
    watchdog::start(app);
    updater::schedule(app);
}

/// React to settings changes that affect the core.
fn watch_settings(app: &AppHandle) {
    let mut rx = settings::subscribe(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut prev = rx.borrow().clone();
        while rx.changed().await.is_ok() {
            let next = rx.borrow().clone();
            if next.hotkeys != prev.hotkeys {
                hotkeys::register_all(&app);
            }
            if next.appearance.theme != prev.appearance.theme {
                let bg = winmgr::theme_bg(&app);
                for (label, w) in app.webview_windows() {
                    if matches!(label.as_str(), "settings" | "onboarding" | "recorder") || label.starts_with("trimmer") {
                        let _ = w.set_background_color(Some(bg));
                    }
                }
            }
            prev = next;
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logbuf::install();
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
                if HIDE_ON_CLOSE.contains(&window.label()) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            WindowEvent::Destroyed => winmgr::forget_ready(window.label()),
            _ => {}
        })
        .setup(|app| {
            setup(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Lightsper");

    app.run(|_app, event| {
        // Tray app: closing every window must not quit. Only app.exit() does.
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
