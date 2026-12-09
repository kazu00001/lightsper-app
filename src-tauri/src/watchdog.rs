//! UI watchdog (S12 "Vigilancia"): every window answers a ping; a visible
//! window that stops answering for 15 s is reloaded automatically.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

static LAST_PONG: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static PING_SENT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
static RELOADED_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

const INTERVAL: Duration = Duration::from_secs(5);
const HUNG_AFTER: Duration = Duration::from_secs(15);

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
                let recently = RELOADED_AT
                    .lock()
                    .get_or_insert_with(HashMap::new)
                    .get(&label)
                    .map(|t| t.elapsed() < Duration::from_secs(30))
                    .unwrap_or(false);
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
                    RELOADED_AT.lock().get_or_insert_with(HashMap::new).insert(label.clone(), Instant::now());
                    PING_SENT.lock().get_or_insert_with(HashMap::new).remove(&label);
                    pong(&label);
                    let _ = w.reload();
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
}
