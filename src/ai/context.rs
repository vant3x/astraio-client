use crate::ai::types::{AiChatMessage, AiRole};
use crate::http_client::request::HttpRequest;
use crate::http_client::response::HttpResponse;
use crate::persistence::redact::{
    credential_header_values, is_sensitive_header_name, redact_json, redact_secret_values,
    redact_url,
};

const MAX_REQUEST_BODY_BYTES: usize = 2_000;
const MAX_RESPONSE_BODY_BYTES: usize = 4_000;
pub const MAX_HISTORY_MESSAGES: usize = 24;
const MAX_HISTORY_BYTES: usize = 80_000;

/// Owned snapshot of everything the assistant is allowed to see.
///
/// Keeping this owned avoids the lifetime gymnastics of the previous builder
/// (and the bug where borrowed requests silently produced an empty method).
#[derive(Debug, Clone, Default)]
pub struct AiContext {
    pub method: Option<String>,
    pub url: Option<String>,
    pub request_headers: Vec<(String, String)>,
    pub request_body: Option<String>,
    pub response_status: Option<u16>,
    pub response_url: Option<String>,
    pub response_headers: Vec<(String, String)>,
    pub response_body: Option<String>,
    pub env_name: Option<String>,
    pub env_vars: Vec<(String, String)>,
    pub known_secrets: Vec<String>,
}

impl AiContext {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub fn with_request(mut self, request: &HttpRequest) -> Self {
        self.method = Some(request.method.to_string());
        self.url = Some(redact_url(&request.url));
        self.request_headers = request.headers.clone();
        self.request_body = request.body.clone();
        self
    }

    #[allow(dead_code)]
    pub fn with_response(mut self, response: &HttpResponse) -> Self {
        self.response_status = Some(response.status);
        self.response_headers = response.headers.clone();
        self.response_body = Some(response.body.clone());
        self
    }

    #[allow(dead_code)]
    pub fn with_environment(mut self, name: &str, vars: Vec<(String, String)>) -> Self {
        self.env_name = Some(name.to_string());
        self.env_vars = vars;
        self
    }

    pub fn with_environment_owned(mut self, name: String, vars: Vec<(String, String)>) -> Self {
        self.env_name = Some(name);
        self.env_vars = vars;
        self
    }

    pub fn build_system_prompt(&self, custom_instructions: Option<&str>) -> String {
        let mut parts = vec![
            "You are an expert API development assistant integrated into Astraio Client, \
             a desktop HTTP/API client built in Rust."
                .to_string(),
            String::new(),
            "CAPABILITIES:".to_string(),
            "- Generate HTTP requests from natural language descriptions".to_string(),
            "- Explain API responses and debug errors".to_string(),
            "- Generate pre/post-request scripts in JavaScript (QuickJS)".to_string(),
            "- Generate mock data (JSON) for testing".to_string(),
            "- Create API test assertions".to_string(),
            "- Transform data between formats".to_string(),
            String::new(),
            "RESPONSE FORMAT:".to_string(),
            "- Put generated HTTP requests in a fenced http block. Start with METHOD and an absolute URL, \
             add one header per line, then a blank line before the optional body."
                .to_string(),
            "- When generating scripts, use valid JavaScript code blocks".to_string(),
            "- When generating mock data, use valid JSON".to_string(),
            "- Be concise and practical".to_string(),
        ];

        if let Some(instructions) = custom_instructions
            .map(str::trim)
            .filter(|instructions| !instructions.is_empty())
        {
            parts.push(String::new());
            parts.push("USER INSTRUCTIONS:".to_string());
            parts.push(instructions.to_string());
        }

        let instructions = redact_secret_values(&parts.join("\n"), &self.known_secrets);
        let context = self.workspace_prompt();
        if context.is_empty() {
            instructions
        } else {
            format!("{instructions}\n\n{context}")
        }
    }

    pub fn workspace_prompt(&self) -> String {
        let mut parts = Vec::new();
        if self.method.is_some() || self.url.is_some() {
            parts.push("CURRENT REQUEST DRAFT:".to_string());
            if let Some(method) = &self.method {
                parts.push(format!("  Method: {method}"));
            }
            if let Some(url) = &self.url {
                parts.push(format!("  URL: {}", redact_url(url)));
            }

            if !self.request_headers.is_empty() {
                parts.push("  Headers:".to_string());
                for (name, value) in redacted_headers(&self.request_headers) {
                    parts.push(format!("    {name}: {value}"));
                }
            }

            if let Some(body) = self
                .request_body
                .as_deref()
                .filter(|body| !body.trim().is_empty())
            {
                let secrets = secret_values_from_headers(&self.request_headers);
                parts.push(format!(
                    "  Body: {}",
                    redacted_body(body, MAX_REQUEST_BODY_BYTES, &secrets)
                ));
            }
        }

        if let Some(status) = self.response_status {
            parts.push(String::new());
            parts.push("LATEST HTTP RESPONSE:".to_string());
            parts.push(format!("  Status: {status}"));
            if let Some(url) = &self.response_url {
                parts.push(format!("  URL: {}", redact_url(url)));
            }

            if !self.response_headers.is_empty() {
                parts.push("  Headers:".to_string());
                for (name, value) in redacted_headers(&self.response_headers) {
                    parts.push(format!("    {name}: {value}"));
                }
            }

            if let Some(body) = self
                .response_body
                .as_deref()
                .filter(|body| !body.trim().is_empty())
            {
                let secrets = secret_values_from_headers(&self.response_headers);
                parts.push(format!(
                    "  Body: {}",
                    redacted_body(body, MAX_RESPONSE_BODY_BYTES, &secrets)
                ));
            }
        }

        if !self.env_vars.is_empty() {
            parts.push(String::new());
            parts.push(format!(
                "ENVIRONMENT{}:",
                self.env_name
                    .as_deref()
                    .map(|name| format!(" ({name})"))
                    .unwrap_or_default()
            ));
            for (name, value) in &self.env_vars {
                parts.push(format!("  {{{{{name}}}}} = {value}"));
            }
        }

        redact_secret_values(&parts.join("\n"), &self.known_secrets)
    }

    pub fn build_messages(
        &self,
        custom_instructions: Option<&str>,
        user_prompt: &str,
        history: &[AiChatMessage],
    ) -> Vec<AiChatMessage> {
        let mut messages = Vec::with_capacity(history.len() + 2);
        messages.push(AiChatMessage {
            role: AiRole::System,
            content: self.build_system_prompt(custom_instructions),
        });
        messages.extend(trimmed_history(history).into_iter().map(|mut message| {
            message.content = redact_secret_values(&message.content, &self.known_secrets);
            message
        }));
        messages.push(AiChatMessage {
            role: AiRole::User,
            content: redact_secret_values(user_prompt, &self.known_secrets),
        });
        messages
    }
}

fn redacted_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            if is_sensitive_header_name(name) {
                (name.clone(), "__redacted__".to_string())
            } else {
                (name.clone(), value.clone())
            }
        })
        .collect()
}

/// Values a provider could echo back in a body. Redacting by value catches
/// `token=...` form bodies and plain-text payloads that key-based redaction
/// cannot see.
pub(crate) fn secret_values_from_headers(headers: &[(String, String)]) -> Vec<String> {
    headers
        .iter()
        .filter(|(name, value)| is_sensitive_header_name(name) && value.len() >= 3)
        .flat_map(|(name, value)| {
            let mut credentials = credential_header_values(name, value);
            if let Some((_, token)) = value
                .split_once(' ')
                .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("token"))
            {
                credentials.push(token.to_owned());
            }
            credentials
        })
        .collect()
}

fn redacted_body(body: &str, max_bytes: usize, secrets: &[String]) -> String {
    let redacted = redact_secret_values(&redact_json(body), secrets);
    if redacted.len() > max_bytes {
        format!("{}...", crate::utils::truncate_str(&redacted, max_bytes))
    } else {
        redacted
    }
}

/// Keeps the most recent turns under both a message and a byte budget. The
/// window always starts on a user message so providers do not receive an
/// assistant reply without its question.
fn trimmed_history(history: &[AiChatMessage]) -> Vec<AiChatMessage> {
    let mut messages: Vec<AiChatMessage> = history
        .iter()
        .filter(|message| message.role != AiRole::System && !message.content.trim().is_empty())
        .rev()
        .take(MAX_HISTORY_MESSAGES)
        .cloned()
        .collect();
    messages.reverse();

    let mut total_bytes: usize = messages.iter().map(|message| message.content.len()).sum();
    while messages.len() > 1 && total_bytes > MAX_HISTORY_BYTES {
        if let Some(dropped) = messages.first() {
            total_bytes = total_bytes.saturating_sub(dropped.content.len());
        }
        messages.remove(0);
    }

    if let Some(first_user) = messages
        .iter()
        .position(|message| message.role == AiRole::User)
    {
        messages.drain(..first_user);
    }

    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(role: AiRole, content: &str) -> AiChatMessage {
        AiChatMessage {
            role,
            content: content.to_string(),
        }
    }

    #[test]
    fn custom_instructions_are_included_in_the_system_prompt() {
        let context = AiContext::new();
        let prompt = context.build_system_prompt(Some("Answer in Spanish"));
        assert!(prompt.contains("USER INSTRUCTIONS:"));
        assert!(prompt.contains("Answer in Spanish"));
    }

    #[test]
    fn empty_custom_instructions_are_ignored() {
        let context = AiContext::new();
        let prompt = context.build_system_prompt(Some("   "));
        assert!(!prompt.contains("USER INSTRUCTIONS:"));
    }

    #[test]
    fn request_headers_are_redacted_by_name() {
        let mut context = AiContext {
            method: Some("POST".into()),
            url: Some("https://example.com/users?token=abc123".into()),
            ..AiContext::default()
        };
        context.request_headers = vec![
            ("Authorization".into(), "Bearer super-secret".into()),
            ("Content-Type".into(), "application/json".into()),
        ];

        let prompt = context.build_system_prompt(None);
        assert!(prompt.contains("Authorization: __redacted__"));
        assert!(!prompt.contains("super-secret"));
        assert!(prompt.contains("Content-Type: application/json"));
        assert!(!prompt.contains("abc123"));
    }

    #[test]
    fn request_body_secrets_are_redacted_by_value_and_key() {
        let context = AiContext {
            method: Some("POST".into()),
            url: Some("https://example.com".into()),
            request_headers: vec![("Authorization".into(), "Bearer token-value".into())],
            request_body: Some(r#"{"password":"hunter2","note":"token-value"}"#.into()),
            ..Default::default()
        };

        let prompt = context.build_system_prompt(None);
        assert!(!prompt.contains("hunter2"), "{prompt}");
        assert!(!prompt.contains("token-value"), "{prompt}");
        assert!(prompt.contains("__redacted__"));
    }

    #[test]
    fn workspace_preview_matches_the_sent_context_with_headers_hidden() {
        let cookies = vec![("Set-Cookie".into(), "sid=example-secret; Path=/".into())];
        let context = AiContext {
            response_status: Some(200),
            response_url: Some("https://example.com/?token=another-secret".into()),
            response_body: Some("Session example-secret expired".into()),
            known_secrets: secret_values_from_headers(&cookies),
            ..Default::default()
        };
        let preview = context.workspace_prompt();
        let messages = context.build_messages(None, "Explain example-secret", &[]);
        assert!(messages[0].content.contains(&preview));
        assert!(preview.contains("Session __redacted__ expired"));
        assert!(!preview.contains("Set-Cookie"));
        assert!(!preview.contains("another-secret"));
        assert!(!messages[1].content.contains("example-secret"));
    }

    #[test]
    fn long_bodies_are_truncated_on_a_char_boundary() {
        let body = "ñ".repeat(MAX_REQUEST_BODY_BYTES);
        let context = AiContext {
            method: Some("POST".into()),
            url: Some("https://example.com".into()),
            request_body: Some(body),
            ..Default::default()
        };

        let prompt = context.build_system_prompt(None);
        assert!(prompt.contains("..."));
        assert!(prompt.is_char_boundary(prompt.len()));
    }

    #[test]
    fn history_is_trimmed_and_starts_with_a_user_message() {
        let mut history = vec![
            message(AiRole::User, "old"),
            message(AiRole::Assistant, "old reply"),
        ];
        for index in 0..40 {
            history.push(message(AiRole::User, &format!("question {index}")));
            history.push(message(AiRole::Assistant, &format!("answer {index}")));
        }

        let trimmed = trimmed_history(&history);
        assert!(trimmed.len() <= MAX_HISTORY_MESSAGES);
        assert_eq!(
            trimmed.first().map(|message| &message.role),
            Some(&AiRole::User)
        );
        assert_eq!(trimmed.last().unwrap().content, "answer 39");
    }

    #[test]
    fn history_drops_leading_assistant_messages() {
        let history = vec![
            message(AiRole::Assistant, "orphan"),
            message(AiRole::User, "question"),
            message(AiRole::Assistant, "answer"),
        ];
        let trimmed = trimmed_history(&history);
        assert_eq!(trimmed.len(), 2);
        assert_eq!(trimmed[0].content, "question");
    }

    #[test]
    fn system_and_empty_history_messages_are_skipped() {
        let history = vec![
            message(AiRole::System, "old system"),
            message(AiRole::User, "   "),
            message(AiRole::User, "hello"),
        ];
        let trimmed = trimmed_history(&history);
        assert_eq!(trimmed.len(), 1);
        assert_eq!(trimmed[0].content, "hello");
    }

    #[test]
    fn built_messages_put_the_system_prompt_first_and_user_prompt_last() {
        let context = AiContext::new();
        let messages = context.build_messages(
            Some("be brief"),
            "hello",
            &[message(AiRole::User, "previous")],
        );

        assert_eq!(messages.first().unwrap().role, AiRole::System);
        assert_eq!(messages.last().unwrap().content, "hello");
        assert_eq!(messages.len(), 3);
    }
}
