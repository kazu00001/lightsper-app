//! Groq's text model: one small client for the features that rewrite text
//! (the AI polish of a dictation, the voice edit). The transcription keeps
//! its own client in `groq.rs`.
//!
//! How the request is built and how the reply is read are pure functions;
//! `ask` is the only one that touches the network. Neither the text nor the
//! key is ever logged here, and no error made here carries the text.

use std::time::Duration;

use serde_json::{json, Value};

use super::groq;
use crate::error::{AppError, AppResult};

const ENDPOINT: &str = "https://api.groq.com/openai/v1/chat/completions";

/// The text model. It is a reasoning model: it is asked for little reasoning
/// and to leave it out of the reply.
pub const MODEL: &str = "openai/gpt-oss-20b";

/// The request: `instructions` say what to do and `text` is what to do it
/// to. `max_tokens` bounds the reply, the model's reasoning included.
pub fn request_body(instructions: &str, text: &str, max_tokens: u32) -> Value {
    json!({
        "model": MODEL,
        "messages": [
            { "role": "system", "content": instructions },
            { "role": "user", "content": text },
        ],
        "reasoning_effort": "low",
        "include_reasoning": false,
        "max_completion_tokens": max_tokens,
        "temperature": 0.2,
        "stream": false,
    })
}

fn bad_reply() -> AppError {
    AppError::new("groq_bad_reply", "Groq devolvió una respuesta que no se pudo leer.")
}

/// The text of a reply, trimmed. A reply that was cut at the token limit is
/// an error, never half a text.
pub fn read_reply(body: &str) -> AppResult<String> {
    let v: Value = serde_json::from_str(body).map_err(|_| bad_reply())?;
    let choice = v.get("choices").and_then(|c| c.get(0)).ok_or_else(bad_reply)?;
    if choice.get("finish_reason").and_then(Value::as_str) == Some("length") {
        return Err(AppError::new("groq_cut_reply", "La respuesta de Groq quedó cortada."));
    }
    let content = choice.pointer("/message/content").and_then(Value::as_str).ok_or_else(bad_reply)?;
    Ok(content.trim().to_string())
}

/// One call to the text model. `timeout` covers the whole call: the
/// connection, the wait and the reply. Without a saved key it fails at once.
pub async fn ask(instructions: &str, text: &str, max_tokens: u32, timeout: Duration) -> AppResult<String> {
    let key = crate::secrets::groq_key().ok_or_else(groq::missing_key)?;
    let res = crate::net::client()
        .post(ENDPOINT)
        .bearer_auth(key)
        .json(&request_body(instructions, text, max_tokens))
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| groq::map_transport(&e))?;
    let status = res.status();
    let body = res.text().await.map_err(|e| groq::map_transport(&e))?;
    if !status.is_success() {
        return Err(groq::map_status(status.as_u16(), &body));
    }
    read_reply(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_names_the_model_and_asks_for_little_reasoning_left_out() {
        let b = request_body("do this", "to that", 900);
        assert_eq!(b["model"], MODEL);
        assert_eq!(b["reasoning_effort"], "low");
        assert_eq!(b["include_reasoning"], false);
        assert_eq!(b["max_completion_tokens"], 900);
        assert_eq!(b["stream"], false);
    }

    #[test]
    fn the_instructions_and_the_text_travel_in_separate_messages() {
        let b = request_body("do this", "to that", 900);
        let m = b["messages"].as_array().unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0], json!({ "role": "system", "content": "do this" }));
        assert_eq!(m[1], json!({ "role": "user", "content": "to that" }));
    }

    #[test]
    fn a_reply_gives_its_text_trimmed() {
        let body = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"  Hola, ¿cómo estás?\n"},"finish_reason":"stop"}]}"#;
        assert_eq!(read_reply(body).unwrap(), "Hola, ¿cómo estás?");
    }

    #[test]
    fn a_reply_cut_at_the_token_limit_is_an_error() {
        let body = r#"{"choices":[{"message":{"content":"Hola, ¿cómo"},"finish_reason":"length"}]}"#;
        assert_eq!(read_reply(body).unwrap_err().code, "groq_cut_reply");
    }

    #[test]
    fn a_reply_that_cannot_be_read_is_an_error_without_the_body_in_it() {
        for body in ["", "not json", "{}", r#"{"choices":[]}"#, r#"{"choices":[{"message":{}}]}"#, r#"{"choices":[{"message":{"content":null}}]}"#] {
            let e = read_reply(body).unwrap_err();
            assert_eq!(e.code, "groq_bad_reply", "{body}");
            assert!(e.detail.is_none(), "{body}");
        }
    }
}
