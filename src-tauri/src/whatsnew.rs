//! What's new cards ("Novedades", src/whatsnew). After an update, the card of
//! the new version opens once in a small floating window; on a first install
//! the welcome card opens when onboarding finishes. The notes live in
//! src/whatsnew/changelog.json, shared with the frontend and the release script.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::platform::{self, Rect};
use crate::winmgr::{self, WinOpts};
use crate::{settings, toast};

pub const LABEL: &str = "whatsnew";
/// Window size in CSS px, including the margin the card's shadow paints into.
const W: f64 = 440.0;
const H: f64 = 560.0;
pub const WELCOME: &str = "welcome";

const CHANGELOG: &str = include_str!("../../src/whatsnew/changelog.json");

/// What the app shows about the current version when it starts.
#[derive(Debug, PartialEq, Eq)]
pub enum Startup {
    Nothing,
    /// The card of this version.
    Card(String),
    /// No card for this version: the plain "updated" toast.
    Toast,
}

/// Decided once per start. Onboarding not finished means a first install: the
/// welcome card opens when it finishes instead (see `finish_onboarding`).
pub fn startup_card(onboarding_done: bool, last_seen: &str, current: &str, has_entry: bool, just_updated: bool) -> Startup {
    if !onboarding_done {
        return Startup::Nothing;
    }
    let unseen = last_seen.is_empty() || newer(current, last_seen);
    if unseen && has_entry {
        Startup::Card(current.to_string())
    } else if just_updated {
        Startup::Toast
    } else {
        Startup::Nothing
    }
}

/// Numeric x.y.z comparison: true when `a` is newer than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> { v.trim().split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (pa, pb) = (parse(a), parse(b));
    for i in 0..3 {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Whether changelog.json has a card for this version.
pub fn has_entry(version: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(CHANGELOG)
        .ok()
        .and_then(|v| v.get("releases")?.as_array().cloned())
        .is_some_and(|rs| rs.iter().any(|r| r.get("version").and_then(|v| v.as_str()) == Some(version)))
}

fn remember_seen(app: &AppHandle, current: &str) {
    if let Err(e) = settings::update(app, &serde_json::json!({ "uiState": { "lastSeenVersion": current } })) {
        log::warn!("whatsnew: remember version: {e}");
    }
}

/// At startup: the card of a new version, once. `just_updated` comes from the
/// updater's marker, for versions without a card.
pub fn on_startup(app: &AppHandle, just_updated: bool) {
    let s = settings::get(app);
    let current = app.package_info().version.to_string();
    let decision = startup_card(s.onboarding_done, &s.ui_state.last_seen_version, &current, has_entry(&current), just_updated);
    if s.onboarding_done && s.ui_state.last_seen_version != current {
        remember_seen(app, &current);
    }
    if decision == Startup::Nothing {
        return;
    }
    let app = app.clone();
    // Let the shell settle so the card is seen, not lost behind startup.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        match decision {
            Startup::Card(v) => show(&app, &v),
            Startup::Toast => toast::success(&app, &format!("Lightsper se actualizó a la versión {current}.")),
            Startup::Nothing => {}
        }
    });
}

/// Onboarding just finished on a first install: this version counts as seen
/// and the welcome card opens.
pub fn finish_onboarding(app: &AppHandle) {
    remember_seen(app, &app.package_info().version.to_string());
    show(app, WELCOME);
}

#[derive(Clone, Serialize)]
struct ShowPayload<'a> {
    target: &'a str,
}

/// Open the floating card for a version ("x.y.z") or the welcome card.
pub fn show(app: &AppHandle, target: &str) {
    let existing = app.get_webview_window(LABEL);
    let mut o = WinOpts::overlay(LABEL, &format!("whatsnew.html?v={target}"));
    o.title = "Novedades de Lightsper".into();
    o.size = (W, H);
    let w = match winmgr::build(app, &o) {
        Ok(w) => w,
        Err(e) => {
            log::error!("whatsnew window: {e}");
            return;
        }
    };
    if existing.is_some() {
        // Already open: switch the card it shows.
        let _ = w.emit_to(LABEL, "whatsnew:show", ShowPayload { target });
    }
    if let Some(m) = platform::monitor_under_cursor() {
        let (pw, ph) = (platform::web_px(W, m.scale), platform::web_px(H, m.scale));
        let margin = (8.0 * m.scale) as i32;
        let x = m.work.right() - pw - margin;
        let y = m.work.bottom() - ph - margin;
        platform::set_window_rect(&w, Rect::new(x, y, pw, ph));
    }
    winmgr::show_when_ready(&w);
}

/// The card was dismissed: free the window.
pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_install_waits_for_onboarding() {
        assert_eq!(startup_card(false, "", "0.1.9", true, false), Startup::Nothing);
    }

    #[test]
    fn a_new_version_with_a_card_shows_it_once() {
        assert_eq!(startup_card(true, "", "0.1.9", true, true), Startup::Card("0.1.9".into()));
        assert_eq!(startup_card(true, "0.1.8", "0.1.9", true, true), Startup::Card("0.1.9".into()));
        // Seen already: nothing, even if the marker says it just updated.
        assert_eq!(startup_card(true, "0.1.9", "0.1.9", true, false), Startup::Nothing);
    }

    #[test]
    fn an_older_version_never_shows_its_card() {
        assert_eq!(startup_card(true, "0.2.0", "0.1.9", true, false), Startup::Nothing);
    }

    #[test]
    fn a_version_without_a_card_keeps_the_updated_toast() {
        assert_eq!(startup_card(true, "0.1.8", "0.1.9", false, true), Startup::Toast);
        assert_eq!(startup_card(true, "0.1.8", "0.1.9", false, false), Startup::Nothing);
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.1.10", "0.1.9"));
        assert!(newer("0.2.0", "0.1.99"));
        assert!(!newer("0.1.9", "0.1.9"));
        assert!(!newer("0.1.8", "0.1.9"));
    }

    #[test]
    fn the_changelog_has_this_build_and_nothing_unknown() {
        assert!(has_entry(env!("CARGO_PKG_VERSION")));
        assert!(!has_entry("9.9.9"));
    }
}
