//! Groq API key in the OS secure store (Windows Credential Manager / macOS
//! Keychain). Cached in memory after the first read so dictation never waits
//! on the credential store.

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;

use crate::error::{args, ok, AppError, AppResult};

const SERVICE: &str = "CaptionTool";
const USER: &str = "groq_api_key";

static CACHE: Mutex<Option<Option<String>>> = Mutex::new(None);

fn entry() -> AppResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, USER)
        .map_err(|e| AppError::new("keyring", "No se pudo abrir el almacén seguro").with_detail(e.to_string()))
}

/// What one read of the credential store produced.
enum Read {
    Key(String),
    NoEntry,
    /// Transient or unexpected store failure: must not be cached.
    Failed(String),
}

fn read_store() -> Read {
    let e = match keyring::Entry::new(SERVICE, USER) {
        Ok(e) => e,
        Err(err) => return Read::Failed(err.to_string()),
    };
    match e.get_password() {
        Ok(k) => Read::Key(k),
        Err(keyring::Error::NoEntry) => Read::NoEntry,
        Err(err) => Read::Failed(err.to_string()),
    }
}

/// Resolve the key through `cache`. Only a real key or a confirmed absence is
/// cached; a store failure is logged and retried on the next call. The cache
/// is filled with get-or-insert semantics so a slow read never overwrites a
/// key that was saved or cleared in the meantime.
fn resolve(cache: &Mutex<Option<Option<String>>>, read: impl FnOnce() -> Read) -> Option<String> {
    if let Some(cached) = cache.lock().clone() {
        return cached;
    }
    let value = match read() {
        Read::Key(k) if !k.trim().is_empty() => Some(k),
        Read::Key(_) | Read::NoEntry => None,
        Read::Failed(e) => {
            log::error!("could not read the Groq key from the credential store: {e}");
            return None;
        }
    };
    cache.lock().get_or_insert(value).clone()
}

/// The stored Groq key, if any.
pub fn groq_key() -> Option<String> {
    resolve(&CACHE, read_store)
}

/// Read the key once at startup on a worker thread (keeps first dictation fast).
pub fn preload() {
    std::thread::spawn(|| {
        let _ = groq_key();
    });
}

pub fn set_groq_key(key: &str) -> AppResult<()> {
    let key = key.trim();
    entry()?
        .set_password(key)
        .map_err(|e| AppError::new("keyring", "No se pudo guardar la clave").with_detail(e.to_string()))?;
    *CACHE.lock() = Some(Some(key.to_string()));
    Ok(())
}

/// A missing entry counts as success; any other failure is reported.
fn delete_outcome(r: Result<(), keyring::Error>) -> AppResult<()> {
    match r {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AppError::new("keyring", "No se pudo borrar la clave").with_detail(e.to_string())),
    }
}

pub fn clear_groq_key() -> AppResult<()> {
    delete_outcome(entry()?.delete_credential())?;
    *CACHE.lock() = Some(None);
    Ok(())
}

/// `gsk_••••••••3f9a`
pub fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "•".repeat(chars.len());
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}{}{tail}", "•".repeat(8))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyStatus {
    present: bool,
    masked: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    pub ok: bool,
    pub code: Option<String>,
    pub message: Option<String>,
}

/// Validate a key against Groq (`GET /openai/v1/models`).
pub async fn validate_groq_key(key: &str) -> Validation {
    let key = key.trim();
    if key.is_empty() {
        return Validation { ok: false, code: Some("empty".into()), message: Some("Pegá tu clave de Groq.".into()) };
    }
    let res = crate::net::client()
        .get("https://api.groq.com/openai/v1/models")
        .bearer_auth(key)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await;
    match res {
        Ok(r) if r.status().is_success() => Validation { ok: true, code: None, message: None },
        Ok(r) if matches!(r.status().as_u16(), 401 | 403) => Validation {
            ok: false,
            code: Some("invalid".into()),
            message: Some("Groq rechazó la clave. Revisá que esté completa.".into()),
        },
        Ok(r) => Validation {
            ok: false,
            code: Some("http".into()),
            message: Some(format!("Groq respondió {}. Probá de nuevo en un momento.", r.status().as_u16())),
        },
        Err(e) => Validation {
            ok: false,
            code: Some("offline".into()),
            message: Some(if e.is_timeout() { "Groq no respondió a tiempo.".into() } else { "No hay conexión con Groq.".into() }),
        },
    }
}

#[derive(serde::Deserialize)]
struct KeyArg {
    key: String,
}

pub async fn rpc(_app: &AppHandle, method: &str, a: Value) -> AppResult<Value> {
    match method {
        "groqStatus" => {
            let k = groq_key();
            ok(KeyStatus { present: k.is_some(), masked: k.as_deref().map(mask) })
        }
        // Validates first; only a key Groq accepts is stored.
        "setGroqKey" => {
            let a: KeyArg = args(a)?;
            let v = validate_groq_key(&a.key).await;
            if v.ok {
                set_groq_key(&a.key)?;
            }
            ok(v)
        }
        "validateGroqKey" => {
            let a: KeyArg = args(a)?;
            ok(validate_groq_key(&a.key).await)
        }
        "clearGroqKey" => {
            clear_groq_key()?;
            ok(true)
        }
        _ => Err(AppError::unknown_method("secrets", method)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_keep_head_and_tail() {
        assert_eq!(mask("gsk_1234567890abcd"), "gsk_••••••••abcd");
        assert_eq!(mask("short"), "•••••");
    }

    fn cache() -> Mutex<Option<Option<String>>> {
        Mutex::new(None)
    }

    #[test]
    fn a_key_is_cached() {
        let c = cache();
        assert_eq!(resolve(&c, || Read::Key("gsk_a".into())).as_deref(), Some("gsk_a"));
        // Second call never touches the store.
        assert_eq!(resolve(&c, || panic!("store read again")).as_deref(), Some("gsk_a"));
    }

    #[test]
    fn no_entry_is_cached_as_absent() {
        let c = cache();
        assert_eq!(resolve(&c, || Read::NoEntry), None);
        assert_eq!(resolve(&c, || panic!("store read again")), None);
    }

    #[test]
    fn a_store_failure_is_not_cached_and_is_retried() {
        let c = cache();
        assert_eq!(resolve(&c, || Read::Failed("locked".into())), None);
        assert!(c.lock().is_none());
        assert_eq!(resolve(&c, || Read::Key("gsk_b".into())).as_deref(), Some("gsk_b"));
    }

    #[test]
    fn a_blank_stored_key_counts_as_absent() {
        let c = cache();
        assert_eq!(resolve(&c, || Read::Key("  ".into())), None);
    }

    #[test]
    fn a_slow_read_does_not_overwrite_a_newer_key() {
        let c = cache();
        // The key is saved while the (stale) read is still in flight.
        let got = resolve(&c, || {
            *c.lock() = Some(Some("gsk_new".into()));
            Read::Key("gsk_old".into())
        });
        assert_eq!(got.as_deref(), Some("gsk_new"));
        assert_eq!(c.lock().clone(), Some(Some("gsk_new".into())));
    }

    #[test]
    fn deleting_a_missing_entry_is_success_other_errors_surface() {
        assert!(delete_outcome(Ok(())).is_ok());
        assert!(delete_outcome(Err(keyring::Error::NoEntry)).is_ok());
        let e = delete_outcome(Err(keyring::Error::Invalid("x".into(), "y".into()))).unwrap_err();
        assert_eq!(e.code, "keyring");
    }
}
