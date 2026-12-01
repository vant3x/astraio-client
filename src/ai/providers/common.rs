use serde_json::Value;
use std::sync::OnceLock;
use std::time::Duration;

/// Shared HTTP client for every AI provider.
///
/// Reusing one client keeps the connection pool warm and avoids creating a new
/// TLS stack for each configured provider. The read timeout is intentionally
/// generous because reasoning models can take a while before the first token,
/// but it still prevents a dead socket from hanging the UI forever.
pub fn http_client() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(300))
                .user_agent(format!("Astraio/{}", env!("CARGO_PKG_VERSION")))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

/// Reads provider responses with a hard memory bound, including error bodies.
pub async fn read_limited_text(response: reqwest::Response) -> Result<String, String> {
    const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("Failed to read response: {error}"))?;
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err("Provider response exceeded the 8 MiB safety limit".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| "Provider response was not valid UTF-8".to_string())
}

/// Extracts a human-readable message from the many error shapes returned by
/// OpenAI-compatible, Anthropic and Gemini endpoints.
pub fn api_error_message(body: &str) -> String {
    let fallback = || {
        let trimmed = body.trim();
        if trimmed.is_empty() {
            "The provider returned an empty error response".to_string()
        } else {
            crate::utils::truncate_str(trimmed, 1200).to_string()
        }
    };

    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return fallback();
    };

    let message = value
        .get("error")
        .and_then(|error| {
            error
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| error.as_str())
        })
        .or_else(|| value.get("message").and_then(Value::as_str))
        .or_else(|| value.get("detail").and_then(Value::as_str));

    match message {
        Some(message) if !message.trim().is_empty() => {
            crate::utils::truncate_str(message.trim(), 1200).to_string()
        }
        _ => fallback(),
    }
}

/// Returns an error message when an SSE/NDJSON line is an error event.
pub fn stream_error_message(data: &str) -> Option<String> {
    let value: Value = serde_json::from_str(data).ok()?;

    let is_error_event =
        value.get("error").is_some() || value.get("type").and_then(Value::as_str) == Some("error");

    if !is_error_event {
        return None;
    }

    Some(api_error_message(data))
}

/// GPT-5/GPT-6/o-series models reject `temperature` (or only accept the
/// default) and require `max_completion_tokens` instead of `max_tokens`.
pub fn is_openai_reasoning_model(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    model.starts_with("gpt-5")
        || model.starts_with("gpt-6")
        || model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
}

/// Claude 5.x and Opus 4.7+ reject non-default sampling parameters. Older
/// models still accept them, so only omit the field when necessary.
pub fn anthropic_supports_temperature(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    let rest = model.strip_prefix("claude-").unwrap_or(&model);

    if rest.starts_with("3-") || rest.starts_with("2") || rest.starts_with("instant") {
        return true;
    }

    let mut parts = rest.split('-');
    let _family = parts.next();
    let Some(major) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return false;
    };
    let minor = parts.next().and_then(|part| part.parse::<u32>().ok());

    match major {
        5.. => false,
        4 => minor.is_none_or(|minor| minor < 7),
        _ => true,
    }
}

/// Sorts and de-duplicates model IDs returned by provider APIs.
pub fn normalize_models(mut models: Vec<String>) -> Vec<String> {
    models.retain(|model| !model.trim().is_empty());
    models.sort_unstable();
    models.dedup();
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_openai_and_anthropic_error_shapes() {
        assert_eq!(
            api_error_message(r#"{"error":{"message":"bad key"}}"#),
            "bad key"
        );
        assert_eq!(
            api_error_message(r#"{"error":"quota exceeded"}"#),
            "quota exceeded"
        );
        assert_eq!(
            api_error_message(
                r#"{"type":"error","error":{"type":"overloaded","message":"try later"}}"#
            ),
            "try later"
        );
    }

    #[test]
    fn falls_back_to_raw_error_text() {
        assert_eq!(
            api_error_message("upstream unavailable"),
            "upstream unavailable"
        );
    }

    #[test]
    fn detects_stream_error_events_only() {
        assert!(stream_error_message(r#"{"error":{"message":"boom"}}"#).is_some());
        assert!(stream_error_message(r#"{"choices":[{"delta":{"content":"hi"}}]}"#).is_none());
    }

    #[test]
    fn identifies_reasoning_models() {
        assert!(is_openai_reasoning_model("gpt-6.1-sol"));
        assert!(is_openai_reasoning_model("gpt-5.6-terra"));
        assert!(is_openai_reasoning_model("o3"));
        assert!(!is_openai_reasoning_model("gpt-4.1"));
    }

    #[test]
    fn temperature_support_matches_claude_generations() {
        assert!(anthropic_supports_temperature("claude-sonnet-4-5"));
        assert!(anthropic_supports_temperature("claude-3-5-sonnet-20241022"));
        assert!(!anthropic_supports_temperature("claude-sonnet-5-5"));
        assert!(!anthropic_supports_temperature("claude-opus-5"));
        assert!(!anthropic_supports_temperature("claude-opus-4-8"));
        assert!(!anthropic_supports_temperature("claude-fable-5-1"));
    }

    #[test]
    fn normalizes_models() {
        assert_eq!(
            normalize_models(vec!["b".into(), "a".into(), "b".into(), "".into()]),
            vec!["a".to_string(), "b".to_string()]
        );
    }
}
