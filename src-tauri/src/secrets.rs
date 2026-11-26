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

/// The stored Groq key, if any.
pub fn groq_key() -> Option<String> {
    if let Some(cached) = CACHE.lock().clone() {
        return cached;
    }
    let value = entry().ok().and_then(|e| e.get_password().ok()).filter(|k| !k.trim().is_empty());
    *CACHE.lock() = Some(value.clone());
    value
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

pub fn clear_groq_key() -> AppResult<()> {
    if let Ok(e) = entry() {
        let _ = e.delete_credential();
    }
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
    use super::mask;

    #[test]
    fn masks_keep_head_and_tail() {
        assert_eq!(mask("gsk_1234567890abcd"), "gsk_••••••••abcd");
        assert_eq!(mask("short"), "•••••");
    }
}
