use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AiProvider {
    #[default]
    OpenAi,
    Anthropic,
    Gemini,
    OpenRouter,
    Ollama,
    Custom,
}

impl std::fmt::Display for AiProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiProvider::OpenAi => write!(f, "OpenAI"),
            AiProvider::Anthropic => write!(f, "Anthropic"),
            AiProvider::Gemini => write!(f, "Google Gemini"),
            AiProvider::OpenRouter => write!(f, "OpenRouter"),
            AiProvider::Ollama => write!(f, "Ollama"),
            AiProvider::Custom => write!(f, "Custom"),
        }
    }
}

impl AiProvider {
    pub fn all() -> &'static [AiProvider] {
        &[
            AiProvider::OpenAi,
            AiProvider::Anthropic,
            AiProvider::Gemini,
            AiProvider::OpenRouter,
            AiProvider::Ollama,
            AiProvider::Custom,
        ]
    }

    /// Parses a provider from the strings that appear in the database.
    ///
    /// Accepts both the human-readable [`Display`] labels (`"OpenAI"`,
    /// `"Google Gemini"`) written by older versions and the serde variant
    /// names (`"OpenAi"`, `"Gemini"`), so existing rows keep working without
    /// a migration. Unknown strings fall back to [`AiProvider::Custom`].
    pub fn parse(s: &str) -> AiProvider {
        match s {
            "OpenAi" | "OpenAI" => AiProvider::OpenAi,
            "Anthropic" => AiProvider::Anthropic,
            "Gemini" | "Google Gemini" => AiProvider::Gemini,
            "OpenRouter" => AiProvider::OpenRouter,
            "Ollama" => AiProvider::Ollama,
            "Custom" => AiProvider::Custom,
            _ => AiProvider::Custom,
        }
    }

    pub fn default_base_url(&self) -> &str {
        match self {
            AiProvider::OpenAi => "https://api.openai.com/v1",
            AiProvider::Anthropic => "https://api.anthropic.com/v1",
            AiProvider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            AiProvider::OpenRouter => "https://openrouter.ai/api/v1",
            AiProvider::Ollama => "http://localhost:11434",
            AiProvider::Custom => "",
        }
    }

    pub fn default_model(&self) -> &str {
        match self {
            AiProvider::OpenAi => "gpt-4.1-mini",
            AiProvider::Anthropic => "claude-sonnet-5-5",
            AiProvider::Gemini => "gemini-3.8-flash",
            AiProvider::OpenRouter => "openai/gpt-6.1-sol",
            AiProvider::Ollama => "qwen3.5:9b",
            AiProvider::Custom => "",
        }
    }

    /// Curated fallback list. The settings screen can also fetch the live list
    /// from each provider, so this only needs to cover the common case and
    /// keep working offline.
    pub fn known_models(&self) -> &'static [&'static str] {
        match self {
            AiProvider::OpenAi => &[
                "gpt-4.1-mini",
                "gpt-6.1-sol",
                "gpt-6-astra",
                "gpt-6-sol",
                "gpt-6-luna",
                "gpt-5.6-sol",
                "gpt-5.6-terra",
                "gpt-5.6-luna",
                "gpt-5.4",
                "gpt-5.2",
                "gpt-4.1",
                "gpt-4o",
                "gpt-4o-mini",
            ],
            AiProvider::Anthropic => &[
                "claude-opus-5-5",
                "claude-sonnet-5-5",
                "claude-haiku-5-5",
                "claude-fable-5-1",
                "claude-opus-5",
                "claude-sonnet-5",
                "claude-opus-4-8",
                "claude-opus-4-7",
                "claude-sonnet-4-5",
            ],
            AiProvider::Gemini => &[
                "gemini-4-argon",
                "gemini-3.8-flash",
                "gemini-3.6-flash",
                "gemini-3.5-flash-lite",
                "gemini-3.1-pro-preview",
                "gemini-3-flash-preview",
                "gemini-2.5-pro",
                "gemini-2.5-flash",
                "gemini-2.5-flash-lite",
            ],
            AiProvider::OpenRouter => &[
                "openai/gpt-6.1-sol",
                "openai/gpt-6-astra",
                "openai/gpt-6-sol",
                "openai/gpt-6-luna",
                "anthropic/claude-opus-5-5",
                "anthropic/claude-sonnet-5-5",
                "anthropic/claude-haiku-5-5",
                "google/gemini-4-argon",
                "google/gemini-3.8-flash",
                "xai/grok-4-7",
                "deepseek/deepseek-v4.1-flash",
                "moonshot/kimi-k3",
                "meta/muse-spark-1.3",
            ],
            AiProvider::Ollama => &[
                "qwen3.5:9b",
                "qwen3.5:4b",
                "qwen3.8:27b",
                "gemma4:12b",
                "gemma4:26b",
                "qwen3-coder:30b",
                "gpt-oss:20b",
                "llama4:16x17b",
                "deepseek-r1:32b",
                "llama3.3:70b",
                "llama3.1",
            ],
            AiProvider::Custom => &[],
        }
    }

    /// Whether a missing API key should be treated as a configuration error.
    /// Custom OpenAI-compatible servers (LM Studio, vLLM, local gateways) often
    /// run without authentication, so they are not included.
    pub fn requires_api_key(&self) -> bool {
        matches!(
            self,
            AiProvider::OpenAi
                | AiProvider::Anthropic
                | AiProvider::Gemini
                | AiProvider::OpenRouter
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderConfig {
    pub id: Option<i32>,
    pub provider: AiProvider,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub is_default: bool,
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        Self {
            id: None,
            provider: AiProvider::OpenAi,
            name: "OpenAI".to_string(),
            base_url: AiProvider::OpenAi.default_base_url().to_string(),
            model: AiProvider::OpenAi.default_model().to_string(),
            max_tokens: 8192,
            temperature: 0.7,
            is_default: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AiRole {
    System,
    User,
    Assistant,
}

impl std::fmt::Display for AiRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiRole::System => write!(f, "system"),
            AiRole::User => write!(f, "user"),
            AiRole::Assistant => write!(f, "assistant"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatMessage {
    pub role: AiRole,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatRequest {
    pub model: String,
    pub messages: Vec<AiChatMessage>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub stream: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct AiChatResponse {
    pub content: String,
    pub model: String,
    pub usage: AiUsage,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub struct AiUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

/// Events emitted by a streaming completion.
///
/// A channel close still means "done"; `Error` exists so a provider that fails
/// halfway through a stream is not silently rendered as a truncated answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiStreamEvent {
    Delta(String),
    Usage(AiUsage),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct AiProviderError {
    pub message: String,
    pub code: Option<String>,
}

impl AiProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
        }
    }

    pub fn with_code(message: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: Some(code.into()),
        }
    }
}

impl std::fmt::Display for AiProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.code {
            Some(code) => write!(f, "[{}] {}", code, self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for AiProviderError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct AiConversation {
    pub id: Option<i32>,
    pub provider_config_id: i32,
    pub title: Option<String>,
    pub system_prompt: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct AiMessage {
    pub id: Option<i32>,
    pub conversation_id: i32,
    pub role: AiRole,
    pub content: String,
    pub tokens_used: u32,
    pub created_at: String,
}

#[cfg(test)]
mod tests {
    use super::AiProvider;

    #[test]
    fn parse_accepts_display_and_variant_names() {
        assert_eq!(AiProvider::parse("OpenAI"), AiProvider::OpenAi);
        assert_eq!(AiProvider::parse("OpenAi"), AiProvider::OpenAi);
        assert_eq!(AiProvider::parse("Google Gemini"), AiProvider::Gemini);
        assert_eq!(AiProvider::parse("Gemini"), AiProvider::Gemini);
        assert_eq!(AiProvider::parse("Anthropic"), AiProvider::Anthropic);
        assert_eq!(AiProvider::parse("OpenRouter"), AiProvider::OpenRouter);
        assert_eq!(AiProvider::parse("Ollama"), AiProvider::Ollama);
        assert_eq!(AiProvider::parse("Custom"), AiProvider::Custom);
    }

    #[test]
    fn parse_unknown_falls_back_to_custom() {
        assert_eq!(AiProvider::parse("Something Else"), AiProvider::Custom);
    }

    #[test]
    fn display_labels_roundtrip_through_parse() {
        for provider in AiProvider::all() {
            assert_eq!(
                AiProvider::parse(&provider.to_string()),
                *provider,
                "Display label of {provider} must parse back"
            );
        }
    }
}
