//! Output › Post-processing's Custom backend: one chat request per dictation
//! to an OpenAI-compatible endpoint (`llama-server`, Ollama, vLLM, OpenAI),
//! after speech preparation and the mode's corrections and instead of the
//! Apple Intelligence cleanup. A mode with an OpenCode rewrite keeps its own
//! model.
//!
//! Whatever happens, the dictation pastes: an unreachable, late, refused,
//! empty, or runaway answer falls back to the corrected transcript with the
//! reason recorded in History. The live log gets the endpoint's host, the
//! latency, and the reason, never the words or the full URL.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::app_settings::{PostProcessSettings, TRANSCRIPT_PLACEHOLDER};
use crate::dictation::processor::ProcessingObservation;

/// The stage's name in History and the live log.
pub(crate) const PROFILE: &str = "Custom post-processing";

/// The largest answer Hex reads.
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;

/// The stage for one dictation: the words to paste and, when a request was
/// sent, the observation History and the live log record. `numbers_only` is
/// the mode's numbers-only transcript; `cancelled` is checked before any
/// request so a cancelled job sends nothing.
pub(crate) fn stage(
    settings: &PostProcessSettings,
    text: &str,
    numbers_only: bool,
    cancelled: &AtomicBool,
) -> (String, Option<ProcessingObservation>) {
    if !settings.custom()
        || numbers_only
        || cancelled.load(Ordering::Acquire)
        || text.trim().is_empty()
    {
        return (text.to_owned(), None);
    }
    run_cancellable(settings, text, cancelled)
}

/// One request against `backend`, whichever backend is chosen: `hex dev
/// post-process` and tests call it directly.
pub(crate) fn run(
    backend: &PostProcessSettings,
    text: &str,
) -> (String, Option<ProcessingObservation>) {
    run_cancellable(backend, text, &AtomicBool::new(false))
}

/// Runs one request on a helper thread so cancelling a dictation doesn't block
/// the worker for the full timeout.
fn run_cancellable(
    backend: &PostProcessSettings,
    text: &str,
    cancelled: &AtomicBool,
) -> (String, Option<ProcessingObservation>) {
    let started = Instant::now();
    let backend_owned = backend.clone();
    let text_owned = text.to_owned();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(complete(&backend_owned, &text_owned));
    });
    let completed = loop {
        if cancelled.load(Ordering::Acquire) {
            return (text.to_owned(), None);
        }
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(result) => break result,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err("the post-processing request ended unexpectedly".into());
            }
        }
    };
    if cancelled.load(Ordering::Acquire) {
        return (text.to_owned(), None);
    }
    let outcome = completed.and_then(|answer| accept(text, &answer));
    let latency_ms = started.elapsed().as_millis() as u64;
    let host = crate::net::host(&backend.endpoint);
    let model = (!backend.model.trim().is_empty()).then(|| backend.model.trim().to_owned());
    match outcome {
        Ok(cleaned) => {
            tracing::info!(host, latency_ms, "dictation post-processing completed");
            (cleaned, Some(observation_of(latency_ms, model, None)))
        }
        Err(reason) => {
            tracing::warn!(
                host,
                latency_ms,
                %reason,
                "dictation post-processing fell back to the corrected transcript"
            );
            (
                text.to_owned(),
                Some(observation_of(latency_ms, model, Some(reason))),
            )
        }
    }
}

/// `hex dev post-process`: one request against the saved settings, read
/// without writing anything back, printed as JSON.
#[cfg(target_os = "macos")]
pub(crate) fn run_cli(text: &str) -> color_eyre::Result<()> {
    let backend = crate::app_settings::AppSettings::read()
        .unwrap_or_default()
        .dictation_processing
        .post_process;
    let (output, observation) = run(&backend, text);
    let observation = observation.unwrap_or_else(|| observation_of(0, None, None));
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "endpoint": chat_url(&backend.endpoint).ok().map(|url| public_endpoint(&url)),
            "model": observation.model,
            "thinking": backend.thinking,
            "input": text,
            "output": output,
            "latency_ms": observation.latency_ms,
            "fallback": observation.fallback,
        }))?
    );
    Ok(())
}

/// `url` with only scheme, host, optional port, and path: never query params,
/// fragments, or embedded credentials.
#[cfg(any(target_os = "macos", test))]
fn public_endpoint(url: &url::Url) -> String {
    let mut cleaned = url.clone();
    let _ = cleaned.set_username("");
    let _ = cleaned.set_password(None);
    cleaned.set_query(None);
    cleaned.set_fragment(None);
    cleaned.to_string()
}

fn observation_of(
    latency_ms: u64,
    model: Option<String>,
    fallback: Option<String>,
) -> ProcessingObservation {
    ProcessingObservation {
        profile: PROFILE.into(),
        latency_ms,
        model,
        fallback,
    }
}

/// The chat completions URL under `endpoint`, or why it can't be used.
pub(crate) fn chat_url(endpoint: &str) -> Result<url::Url, String> {
    let endpoint = endpoint.trim();
    let mut url = url::Url::parse(endpoint).map_err(|_| "the endpoint isn't a URL".to_owned())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("the endpoint isn't an http or https URL".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("put credentials in the API key field instead of the URL".into());
    }
    url.set_fragment(None);
    let trimmed_path = url.path().trim_end_matches('/');
    if trimmed_path.ends_with("/chat/completions") {
        if trimmed_path.len() != url.path().len() {
            let path = trimmed_path.to_owned();
            url.set_path(&path);
        }
    } else {
        let path = format!("{trimmed_path}/chat/completions");
        url.set_path(&path);
    }
    Ok(url)
}

/// Whether `url` names this computer.
pub(crate) fn is_loopback(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

/// Whether Hex may send a bearer token to `url` (https or loopback).
pub(crate) fn allows_api_key(url: &url::Url) -> bool {
    url.scheme() == "https" || is_loopback(url)
}

/// Checks that `key` contains only printable ASCII characters safe for an HTTP
/// `Authorization` header.
pub(crate) fn validate_api_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        Ok(())
    } else {
        Err("the API key contains unsupported characters".into())
    }
}

/// The prompt with the transcript in place of [`TRANSCRIPT_PLACEHOLDER`], or
/// on its own line after a prompt without one.
pub(crate) fn user_message(prompt: &str, text: &str) -> String {
    if prompt.contains(TRANSCRIPT_PLACEHOLDER) {
        prompt.replace(TRANSCRIPT_PLACEHOLDER, text)
    } else if prompt.trim().is_empty() {
        text.to_owned()
    } else {
        format!("{}\n\n{text}", prompt.trim_end())
    }
}

/// The request body: one user message, the model when named, and each knob
/// the settings set.
pub(crate) fn request_body(backend: &PostProcessSettings, text: &str) -> Value {
    let mut body = json!({
        "messages": [{ "role": "user", "content": user_message(&backend.prompt, text) }],
        "temperature": backend.temperature.get(),
        "stream": false,
    });
    let model = backend.model.trim();
    if !model.is_empty() {
        body["model"] = json!(model);
    }
    if let Some(max_tokens) = backend.max_tokens() {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(enable) = backend.thinking.enable_thinking() {
        body["chat_template_kwargs"] = json!({ "enable_thinking": enable });
    }
    body
}

/// Sends the request and returns the model's text, or why it failed, in a
/// person's words and without the URL.
fn complete(backend: &PostProcessSettings, text: &str) -> Result<String, String> {
    let url = chat_url(&backend.endpoint)?;
    let loopback = is_loopback(&url);
    let key = backend.api_key.trim();
    validate_api_key(key)?;
    if !key.is_empty() && !allows_api_key(&url) {
        return Err("Hex sends an API key only over https or to this computer".into());
    }
    let timeout = backend.timeout();
    let configure =
        |config: crate::net::Config| config.timeout_global(Some(timeout)).max_redirects(0);
    let agent = if loopback {
        crate::net::loopback_agent(configure)
    } else {
        crate::net::agent(url.as_str(), configure)
    };
    let mut request = agent
        .post(url.as_str())
        .header("Content-Type", "application/json");
    if !key.is_empty() {
        request = request.header("Authorization", &format!("Bearer {key}"));
    }
    let body = request_body(backend, text).to_string();
    let mut response = request
        .send(body.as_bytes())
        .map_err(|error| describe(&error))?;
    if !response.status().is_success() {
        return Err(format!(
            "the server answered HTTP {}",
            response.status().as_u16()
        ));
    }
    let raw = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_string()
        .map_err(|error| describe(&error))?;
    answer(&raw)
}

/// A request failure without the URL or headers.
fn describe(error: &ureq::Error) -> String {
    match error {
        ureq::Error::BadUri(_) => "the endpoint isn't a valid URL".into(),
        ureq::Error::Http(_) => "the request couldn't be built".into(),
        ureq::Error::Timeout(_) => "the model didn't answer in time".into(),
        ureq::Error::BodyExceedsLimit(_) => "the answer is larger than 1 MB".into(),
        error => crate::net::reason(error),
    }
}

/// The first choice's text from a chat completions answer, without any
/// `<think>` block a reasoning model wrote first.
pub(crate) fn answer(raw: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|_| "the answer isn't chat completions JSON".to_owned())?;
    let content = value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| "the answer has no message".to_owned())?;
    Ok(without_thinking(content))
}

/// First byte offset of ASCII `needle` inside `haystack`, ignoring ASCII case.
/// Safe on UTF-8 because ASCII bytes never occur inside multi-byte sequences.
fn find_ascii_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// `text` without `<think>…</think>` blocks (case-insensitive). An orphan
/// `</think>` before any `<think>` (from chat templates that prefill
/// `<think>`) drops everything up through that closing tag; an unclosed
/// `<think>` drops the rest, since its answer never started.
fn without_thinking(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    if let Some(close) = find_ascii_ignore_case(rest, "</think>") {
        let open = find_ascii_ignore_case(rest, "<think>");
        if open.is_none_or(|open| close < open) {
            rest = &rest[close + "</think>".len()..];
        }
    }
    while let Some(start) = find_ascii_ignore_case(rest, "<think>") {
        out.push_str(&rest[..start]);
        match find_ascii_ignore_case(&rest[start..], "</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The cleaned text Hex pastes, or why the answer isn't used: it must say
/// something and stay near the transcript's length, since a chat model that
/// answers a dictated question instead of cleaning it runs long.
pub(crate) fn accept(original: &str, answer: &str) -> Result<String, String> {
    let cleaned = crate::dictation::apple_cleanup::tidy(answer, original);
    if cleaned.trim().is_empty() {
        return Err("the model answered with nothing".into());
    }
    let heard = original.trim().chars().count();
    if cleaned.trim().chars().count() > heard.saturating_mul(3).saturating_add(200) {
        return Err("the answer is much longer than the transcript".into());
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    use super::*;
    use crate::app_settings::{PostProcessBackend, Thinking};

    #[test]
    fn the_s1_mini_request_matches_handy_and_llama_server() {
        let backend = PostProcessSettings::default();
        let body = request_body(&backend, "so um lets ship it friday");
        assert_eq!(
            body["messages"][0]["content"],
            "[Styling: casual] [Structure: prose] [Context: general]\nso um lets ship it friday"
        );
        assert_eq!(body["model"], "s1-mini");
        assert_eq!(body["temperature"], 0.0);
        assert_eq!(body["stream"], false);
        assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
        assert!(body.get("max_tokens").is_none());
    }

    #[test]
    fn server_default_thinking_and_an_empty_model_send_neither() {
        let backend = PostProcessSettings {
            model: " ".into(),
            thinking: Thinking::ServerDefault,
            max_tokens: 256,
            ..Default::default()
        };
        let body = request_body(&backend, "hi");
        assert!(body.get("model").is_none());
        assert!(body.get("chat_template_kwargs").is_none());
        assert_eq!(body["max_tokens"], 256);
    }

    #[test]
    fn a_prompt_without_the_placeholder_gets_the_transcript_last() {
        assert_eq!(
            user_message("Fix this.\n", "hi there"),
            "Fix this.\n\nhi there"
        );
        assert_eq!(user_message("", "hi there"), "hi there");
        assert_eq!(user_message("A ${output} B ${output}", "x"), "A x B x");
    }

    #[test]
    fn endpoints_resolve_to_chat_completions() {
        assert_eq!(
            chat_url("http://127.0.0.1:8080/v1/").unwrap().as_str(),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
        assert_eq!(
            chat_url("https://api.openai.com/v1/chat/completions")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_url("https://example.com/v1/chat/completions/?api-version=2024-06-01#frag")
                .unwrap()
                .as_str(),
            "https://example.com/v1/chat/completions?api-version=2024-06-01"
        );
        assert_eq!(
            public_endpoint(
                &chat_url("https://example.com/v1/chat/completions?api-key=secret").unwrap()
            ),
            "https://example.com/v1/chat/completions"
        );
        assert!(chat_url("http://user:pass@203.0.113.9/v1").is_err());
        assert!(chat_url("ftp://example.com").is_err());
        assert!(chat_url("not a url").is_err());
        assert!(is_loopback(&chat_url("http://localhost:11434/v1").unwrap()));
        assert!(is_loopback(&chat_url("http://[::1]:8080").unwrap()));
        assert!(!is_loopback(&chat_url("http://192.168.1.4:8080").unwrap()));
        assert!(validate_api_key("sk-test_123").is_ok());
        assert!(validate_api_key("bad\r\nheader").is_err());
        assert!(validate_api_key("bad-ü").is_err());
    }

    #[test]
    fn answers_lose_thinking_and_wrapping_quotes() {
        let raw = r#"{"choices":[{"message":{"role":"assistant","content":"<think>hmm</think>\n\"Let's ship it Friday.\""}}]}"#;
        let text = answer(raw).unwrap();
        assert_eq!(
            accept("lets ship it friday", &text).unwrap(),
            "Let's ship it Friday."
        );
        assert_eq!(without_thinking("a<think>never closed"), "a");
        assert_eq!(
            without_thinking("prefilled thought\n</think>\nCleaned."),
            "\nCleaned."
        );
        assert_eq!(without_thinking("<THINK>loud</THINK>Cleaned."), "Cleaned.");
        assert_eq!(
            without_thinking("prefill</THINK>ok <Think>more</think>!"),
            "ok !"
        );
        assert!(answer("{}").is_err());
        assert!(answer("<html>").is_err());
    }

    #[test]
    fn empty_or_runaway_answers_fall_back() {
        assert!(accept("hello", "  ").is_err());
        assert!(accept("hello", &"word ".repeat(100)).is_err());
        assert_eq!(accept("  hello\n", "Hello.").unwrap(), "  Hello.\n");
    }

    #[test]
    fn an_api_key_never_leaves_over_plain_http() {
        let backend = PostProcessSettings {
            endpoint: "http://203.0.113.9:8080/v1".into(),
            api_key: "secret".into(),
            ..Default::default()
        };
        let (text, observation) = run(&backend, "keep me");
        assert_eq!(text, "keep me");
        assert!(
            observation
                .unwrap()
                .fallback
                .unwrap()
                .contains("only over https"),
        );
    }

    /// Serves one canned HTTP answer on loopback and hands back the request.
    fn serve_once(status: &str, body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let status = status.to_owned();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        request.extend_from_slice(&buffer[..read]);
                        let text = String::from_utf8_lossy(&request);
                        if let Some(split) = text.find("\r\n\r\n") {
                            let length = text
                                .lines()
                                .find_map(|line| {
                                    line.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .map(|value| value.trim().parse::<usize>().unwrap())
                                })
                                .unwrap_or(0);
                            if request.len() >= split + 4 + length {
                                break;
                            }
                        }
                    }
                }
            }
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (endpoint, handle)
    }

    #[test]
    fn a_loopback_endpoint_cleans_the_dictation() {
        let (endpoint, server) = serve_once(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Let's ship it on Friday."}}]}"#,
        );
        let backend = PostProcessSettings {
            endpoint,
            api_key: "local-key".into(),
            ..Default::default()
        };
        let (text, observation) = run(&backend, "so um lets ship it on friday");
        assert_eq!(text, "Let's ship it on Friday.");
        let observation = observation.unwrap();
        assert_eq!(observation.profile, PROFILE);
        assert_eq!(observation.model.as_deref(), Some("s1-mini"));
        assert!(observation.fallback.is_none());
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(request.contains("Bearer local-key"));
        assert!(request.contains(r#""enable_thinking":false"#));
    }

    #[test]
    fn a_server_error_pastes_the_transcript() {
        let (endpoint, server) = serve_once("503 Service Unavailable", "{}");
        let backend = PostProcessSettings {
            endpoint,
            ..Default::default()
        };
        let (text, observation) = run(&backend, "keep my words");
        server.join().unwrap();
        assert_eq!(text, "keep my words");
        assert_eq!(
            observation.unwrap().fallback.as_deref(),
            Some("the server answered HTTP 503")
        );
    }

    #[test]
    fn a_late_answer_pastes_the_transcript() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let backend = PostProcessSettings {
            endpoint: format!("http://{}/v1", listener.local_addr().unwrap()),
            timeout_ms: 500,
            ..Default::default()
        };
        let started = Instant::now();
        let (text, observation) = run(&backend, "keep my words");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(text, "keep my words");
        assert_eq!(
            observation.unwrap().fallback.as_deref(),
            Some("the model didn't answer in time")
        );
        drop(listener);
    }

    #[test]
    fn redirects_are_refused_without_following() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let _ = stream.read(&mut buffer);
            let reply = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/never\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(reply.as_bytes()).unwrap();
        });
        let backend = PostProcessSettings {
            endpoint,
            ..Default::default()
        };
        let (text, observation) = run(&backend, "keep my words");
        server.join().unwrap();
        assert_eq!(text, "keep my words");
        assert_eq!(
            observation.unwrap().fallback.as_deref(),
            Some("the server answered HTTP 302")
        );
    }

    #[test]
    fn cancelling_mid_request_returns_without_waiting_for_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let backend = PostProcessSettings {
            endpoint: format!("http://{}/v1", listener.local_addr().unwrap()),
            timeout_ms: 10_000,
            ..Default::default()
        };
        let cancelled = std::sync::Arc::new(AtomicBool::new(false));
        let trip = std::sync::Arc::clone(&cancelled);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            trip.store(true, Ordering::Release);
        });
        let started = Instant::now();
        let (text, observation) = run_cancellable(&backend, "keep me", &cancelled);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(text, "keep me");
        assert!(observation.is_none());
        drop(listener);
    }

    #[test]
    fn the_stage_does_nothing_for_built_in_numbers_or_a_cancelled_job() {
        let cancelled = AtomicBool::new(false);
        let built_in = PostProcessSettings::default();
        assert_eq!(
            stage(&built_in, "hello", false, &cancelled),
            ("hello".into(), None)
        );
        let custom = PostProcessSettings {
            backend: PostProcessBackend::Custom,
            endpoint: "http://127.0.0.1:9/v1".into(),
            ..Default::default()
        };
        assert_eq!(stage(&custom, "42", true, &cancelled), ("42".into(), None));
        cancelled.store(true, Ordering::Release);
        assert_eq!(
            stage(&custom, "hello", false, &cancelled),
            ("hello".into(), None)
        );
    }
}
