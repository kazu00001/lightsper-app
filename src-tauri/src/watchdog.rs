//! UI watchdog (S12 "Vigilancia"): every window answers a ping; a visible
//! window that stops answering for 15 s is reloaded automatically.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

static LAST_PONG: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static PING_SENT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static RELOADED_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

const INTERVAL: Duration = Duration::from_secs(5);
const HUNG_AFTER: Duration = Duration::from_secs(15);
const RELOAD_GUARD: Duration = Duration::from_secs(30);

/// Whether a window counts as hung on this tick. Only a ping sent at least
/// `HUNG_AFTER` ago that nothing answered since counts: a missing pong alone
/// proves nothing (the machine may have been asleep, the page throttled).
/// Hidden or not-ready windows are never judged.
fn hung(judged: bool, ping_sent: Option<Instant>, last_pong: Option<Instant>, now: Instant) -> bool {
    let Some(sent) = ping_sent else { return false };
    judged && now.duration_since(sent) >= HUNG_AFTER && last_pong.is_none_or(|p| p < sent)
}

/// A loop tick that came much later than scheduled means the process was
/// suspended (sleep/resume): nothing can be judged from that tick.
fn after_gap(elapsed: Duration) -> bool {
    elapsed > INTERVAL * 2
}

/// Whether a page may be reloaded now: not when it was reloaded less than
/// `RELOAD_GUARD` ago, so a page that keeps failing is not reloaded in a loop.
fn reload_allowed(last_reload: Option<Instant>, now: Instant) -> bool {
    last_reload.is_none_or(|t| now.duration_since(t) >= RELOAD_GUARD)
}

/// Take the right to reload `label` now: true at most once per `RELOAD_GUARD`.
/// Checking and stamping are one step, so the loop and the renderer hook
/// cannot both reload a page they notice dead at the same moment.
fn claim_reload(at: &mut HashMap<String, Instant>, label: &str, now: Instant) -> bool {
    if !reload_allowed(at.get(label).copied(), now) {
        return false;
    }
    at.insert(label.to_string(), now);
    true
}

fn recently_reloaded(label: &str) -> bool {
    let last = RELOADED_AT.lock().get_or_insert_with(HashMap::new).get(label).copied();
    !reload_allowed(last, Instant::now())
}

/// What a reload does before the reload itself: take the right to reload,
/// forget the unanswered ping and count the page as just answered, so the
/// fresh page is not judged by the old one's silence. False, and nothing
/// touched, inside the guard.
fn begin_reload(label: &str) -> bool {
    if !claim_reload(RELOADED_AT.lock().get_or_insert_with(HashMap::new), label, Instant::now()) {
        return false;
    }
    PING_SENT.lock().get_or_insert_with(HashMap::new).remove(label);
    pong(label);
    true
}

/// The one recovery step for a page that is dead or hung, whoever noticed: the
/// same 30 s guard, the same stamp and ping cleanup, then the reload. Returns
/// whether it reloaded. No lock is held across the reload.
pub fn recover<R: Runtime>(w: &WebviewWindow<R>) -> bool {
    if !begin_reload(w.label()) {
        return false;
    }
    let _ = w.reload();
    true
}

pub fn pong(label: &str) {
    LAST_PONG.lock().get_or_insert_with(HashMap::new).insert(label.to_string(), Instant::now());
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_tick = Instant::now();
        loop {
            tokio::time::sleep(INTERVAL).await;
            let now = Instant::now();
            let elapsed = now.duration_since(last_tick);
            let gap = after_gap(elapsed);
            last_tick = now;
            if gap {
                // Woke from sleep: pages had no chance to answer. Start over.
                log::info!("watchdog: skipping a tick after a {} s gap", elapsed.as_secs());
                PING_SENT.lock().get_or_insert_with(HashMap::new).clear();
                for (label, _) in app.webview_windows() {
                    pong(&label);
                }
                continue;
            }
            for (label, w) in app.webview_windows() {
                if !w.is_visible().unwrap_or(false) || !crate::winmgr::is_ready(&label) {
                    // Hidden pages may be throttled; only judge visible ones.
                    pong(&label);
                    PING_SENT.lock().get_or_insert_with(HashMap::new).remove(&label);
                    continue;
                }
                let last = LAST_PONG.lock().get_or_insert_with(HashMap::new).get(&label).copied();
                let sent = PING_SENT.lock().get_or_insert_with(HashMap::new).get(&label).copied();
                let hung = hung(true, sent, last, now);
                let recently = recently_reloaded(&label);
                // Only visible, ready pages are judged, so only they are woken.
                // The oldest unanswered ping is kept: that is the one judged.
                {
                    let mut p = PING_SENT.lock();
                    let e = p.get_or_insert_with(HashMap::new).entry(label.clone()).or_insert(now);
                    if last.is_some_and(|l| l >= *e) {
                        *e = now;
                    }
                }
                let _ = app.emit_to(label.as_str(), "watchdog:ping", ());
                if hung && !recently {
                    log::error!("watchdog: window '{label}' stopped responding — reloading");
                    recover(&w);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ago(now: Instant, secs: u64) -> Option<Instant> {
        now.checked_sub(Duration::from_secs(secs))
    }

    #[test]
    fn only_an_old_unanswered_ping_makes_a_window_hung() {
        let now = Instant::now();
        // Pinged 20 s ago, last pong before that ping: hung.
        assert!(hung(true, ago(now, 20), ago(now, 30), now));
        assert!(hung(true, ago(now, 20), None, now));
        // Answered since the ping.
        assert!(!hung(true, ago(now, 20), ago(now, 10), now));
        // Ping too recent to judge, whatever the last pong says.
        assert!(!hung(true, ago(now, 5), ago(now, 60), now));
        // No ping outstanding (first tick, or just woken): never judged.
        assert!(!hung(true, None, ago(now, 60), now));
        // Hidden/not-ready windows are never judged.
        assert!(!hung(false, ago(now, 20), None, now));
    }

    #[test]
    fn a_long_gap_between_ticks_is_a_sleep() {
        assert!(!after_gap(INTERVAL));
        assert!(!after_gap(INTERVAL * 2));
        assert!(after_gap(INTERVAL * 2 + Duration::from_secs(1)));
        assert!(after_gap(Duration::from_secs(3600)));
    }

    #[test]
    fn a_page_reloaded_in_the_last_30_seconds_is_not_reloaded_again() {
        let now = Instant::now();
        assert!(reload_allowed(None, now));
        assert!(reload_allowed(ago(now, 31), now));
        assert!(reload_allowed(ago(now, 30), now));
        assert!(!reload_allowed(ago(now, 29), now));
        assert!(!reload_allowed(Some(now), now));
    }

    /// The loop and the renderer hook may notice the same dead page at once.
    #[test]
    fn only_one_caller_gets_to_reload_a_page_within_the_guard() {
        let now = Instant::now();
        let mut at = HashMap::new();
        assert!(claim_reload(&mut at, "tray", now));
        assert!(!claim_reload(&mut at, "tray", now));
        assert!(!claim_reload(&mut at, "tray", now + Duration::from_secs(29)));
        assert!(claim_reload(&mut at, "toast", now), "each page has its own guard");
        assert!(claim_reload(&mut at, "tray", now + Duration::from_secs(30)));
    }

    #[test]
    fn the_guard_reads_each_page_s_own_stamp() {
        let label = "probe-guard-stamp";
        let now = Instant::now();
        RELOADED_AT.lock().get_or_insert_with(HashMap::new).insert(label.into(), now);
        assert!(recently_reloaded(label));
        let old = ago(now, 31).expect("the PC has been on for more than 31 s");
        RELOADED_AT.lock().get_or_insert_with(HashMap::new).insert(label.into(), old);
        assert!(!recently_reloaded(label));
        assert!(!recently_reloaded("probe-guard-never-reloaded"));
    }

    /// What the loop always did around a reload, now shared with the hook.
    #[test]
    fn a_reload_forgets_the_unanswered_ping_and_counts_the_page_as_answered() {
        let label = "probe-begin-reload";
        let before = Instant::now();
        PING_SENT.lock().get_or_insert_with(HashMap::new).insert(label.into(), before);
        assert!(begin_reload(label));
        assert!(!PING_SENT.lock().get_or_insert_with(HashMap::new).contains_key(label));
        assert!(LAST_PONG.lock().get_or_insert_with(HashMap::new).get(label).is_some_and(|t| *t >= before));
        assert!(recently_reloaded(label));
        // A second caller inside the guard touches nothing.
        PING_SENT.lock().get_or_insert_with(HashMap::new).insert(label.into(), before);
        assert!(!begin_reload(label));
        assert!(PING_SENT.lock().get_or_insert_with(HashMap::new).contains_key(label));
    }
}
