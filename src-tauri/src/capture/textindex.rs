//! Optional "Buscar dentro de las capturas" (S11, `capture.searchText`, off
//! by default): reads the text of the captures in the history with the
//! offline Windows OCR, so they can be found by what they show. Nothing
//! here runs while the setting is off.
//!
//! One thread at the lowest priority, one capture at a time with a pause
//! between them, newest first. What is read is stored with the capture's row
//! and never leaves this PC; it is never logged.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use super::ocr::{self, OcrError};
use crate::media_history;

const BATCH: u32 = 20;
const PAUSE: Duration = Duration::from_millis(250);
/// Longest text kept for one capture.
const MAX_CHARS: usize = 20_000;

/// A pass is running.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Windows has no OCR language: no pass until the app restarts or the
/// setting is turned on again.
static NO_ENGINE: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
enum Unread {
    /// The file is gone or is not an image, or the reading failed.
    Unreadable,
    /// No OCR language installed.
    NoEngine,
}

#[derive(Debug, PartialEq)]
enum Step {
    /// Keep this text for the capture ("" = nothing to find in it).
    Store(String),
    /// Stop the pass and leave the capture unread.
    Stop,
}

/// What to do with one capture after trying to read it. A capture that
/// cannot be read is stored empty, so it is not tried forever.
fn step_for(read: Result<String, Unread>) -> Step {
    match read {
        Ok(text) => Step::Store(text.chars().take(MAX_CHARS).collect()),
        Err(Unread::Unreadable) => Step::Store(String::new()),
        Err(Unread::NoEngine) => Step::Stop,
    }
}

fn read(path: &str) -> Result<String, Unread> {
    let img = image::open(Path::new(path)).map_err(|_| Unread::Unreadable)?.to_rgba8();
    let bmp = crate::platform::Bitmap::from_rgba(img.width(), img.height(), img.as_raw());
    match ocr::recognize(&bmp) {
        Ok(text) => Ok(text),
        Err(OcrError::Unavailable) => Err(Unread::NoEngine),
        Err(OcrError::Failed(e)) => {
            log::warn!("capture text: a capture could not be read: {e}");
            Err(Unread::Unreadable)
        }
    }
}

fn on(app: &AppHandle) -> bool {
    crate::settings::get(app).capture.search_text
}

/// Read what is still unread. Returns how many captures got their text, and
/// whether the pass broke (the database failed, or there is nothing to read
/// with): a pass that broke is not started again by itself.
fn pass(app: &AppHandle) -> (usize, bool) {
    let mut stored = 0;
    while on(app) {
        let batch = match media_history::next_unread(app, BATCH) {
            Ok(b) if !b.is_empty() => b,
            Ok(_) => break,
            Err(e) => {
                log::warn!("capture text: could not list the captures: {e}");
                return (stored, true);
            }
        };
        for (id, path) in batch {
            if !on(app) {
                return (stored, false);
            }
            match step_for(read(&path)) {
                Step::Store(text) => {
                    if let Err(e) = media_history::set_text(app, &id, &text) {
                        log::warn!("capture text: could not keep a text: {e}");
                        return (stored, true);
                    }
                    stored += 1;
                }
                Step::Stop => {
                    NO_ENGINE.store(true, Ordering::SeqCst);
                    log::info!("capture text: Windows has no language to read text; not reading");
                    return (stored, true);
                }
            }
            std::thread::sleep(PAUSE);
        }
    }
    (stored, false)
}

/// Whether the thread reads on after a pass. Never after one that broke.
fn goes_again(broke: bool, due: bool) -> bool {
    !broke && due
}

/// Whether a pass has something to do now.
fn due(app: &AppHandle) -> bool {
    on(app) && !NO_ENGINE.load(Ordering::SeqCst) && media_history::next_unread(app, 1).is_ok_and(|b| !b.is_empty())
}

/// Start reading the captures that have no text yet, unless the setting is
/// off, a pass is already running or there is nothing to read with.
pub fn kick(app: &AppHandle) {
    if !on(app) || NO_ENGINE.load(Ordering::SeqCst) || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        crate::platform::lower_thread_priority();
        loop {
            // A panic while reading one capture must not leave the flag up,
            // or nothing would be read again until the app restarts.
            let (stored, broke) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pass(&app))).unwrap_or((0, true));
            if stored > 0 {
                log::info!("capture text: {stored} captures read");
                let _ = app.emit(media_history::EVENT_CHANGED, ());
            }
            RUNNING.store(false, Ordering::SeqCst);
            // A capture that came in as the pass ended is not left waiting.
            if !goes_again(broke, due(&app)) || RUNNING.swap(true, Ordering::SeqCst) {
                break;
            }
        }
    });
}

/// The setting was just turned on: a missing OCR language gets another try.
pub fn turned_on(app: &AppHandle) {
    NO_ENGINE.store(false, Ordering::SeqCst);
    kick(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_capture_keeps_its_text() {
        assert_eq!(step_for(Ok("Factura 123\r\nTotal".into())), Step::Store("Factura 123\r\nTotal".into()));
    }

    #[test]
    fn a_capture_with_nothing_in_it_or_that_cannot_be_read_is_kept_empty() {
        assert_eq!(step_for(Ok(String::new())), Step::Store(String::new()));
        assert_eq!(step_for(Err(Unread::Unreadable)), Step::Store(String::new()));
    }

    #[test]
    fn without_an_ocr_language_the_pass_stops_and_the_capture_stays_unread() {
        assert_eq!(step_for(Err(Unread::NoEngine)), Step::Stop);
    }

    #[test]
    fn a_pass_that_broke_is_not_started_again_by_itself() {
        // Something to read is left (the text could not be kept): starting
        // again at once would read the same capture in a loop.
        assert!(!goes_again(true, true));
        assert!(!goes_again(true, false));
        assert!(goes_again(false, true));
        assert!(!goes_again(false, false));
    }

    #[test]
    fn a_very_long_text_is_cut_by_characters() {
        let Step::Store(t) = step_for(Ok("ñ".repeat(MAX_CHARS + 50))) else { panic!("not stored") };
        assert_eq!(t.chars().count(), MAX_CHARS);
    }
}
