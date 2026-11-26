//! Shared HTTP client: one connection pool for the whole app so TLS sessions
//! to Groq stay warm between dictations (lower latency on stop).

use once_cell::sync::Lazy;

static CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .user_agent(concat!("CaptionTool/", env!("CARGO_PKG_VERSION")))
        .pool_idle_timeout(std::time::Duration::from_secs(90))
        .tcp_keepalive(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(8))
        .build()
        .expect("http client")
});

pub fn client() -> &'static reqwest::Client {
    &CLIENT
}

/// Open (or refresh) a pooled connection to `url`'s host without waiting.
/// Call when a dictation starts so the upload at the end skips the handshake.
pub fn prewarm(url: &'static str) {
    tauri::async_runtime::spawn(async move {
        let _ = client().head(url).timeout(std::time::Duration::from_secs(5)).send().await;
    });
}
