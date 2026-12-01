use super::provider::AiProviderAdapter;
use super::providers::anthropic::AnthropicProvider;
use super::providers::gemini::GeminiProvider;
use super::providers::ollama::OllamaProvider;
use super::providers::openai::OpenAiProvider;
use super::providers::openrouter::OpenRouterProvider;
use super::types::{AiProvider, AiProviderConfig};
use std::sync::Arc;

use crate::error::AppError;
use crate::services::secret_store::SecretStore;

pub fn legacy_key_id(config: &AiProviderConfig) -> String {
    format!("{}_{}", config.provider, config.name)
}

pub fn provider_key_id(id: i32, provider: &AiProvider) -> String {
    format!("provider-{id}-{provider}")
}

pub fn load_api_key(
    store: &SecretStore,
    config: &AiProviderConfig,
) -> Result<Option<String>, AppError> {
    if let Some(id) = config.id {
        if let Some(key) =
            store.get_secret("ai", &provider_key_id(id, &config.provider), "api_key")?
        {
            return Ok(Some(key));
        }
    }
    store.get_secret("ai", &legacy_key_id(config), "api_key")
}

/// Builds a provider adapter from a config. Used both for saved providers
/// and for the settings screen before a provider is saved.
pub fn create_adapter(
    config: &AiProviderConfig,
    api_key: Option<&str>,
) -> Arc<dyn AiProviderAdapter> {
    let api_key = api_key.unwrap_or_default().to_string();
    let base_url = config.base_url.clone();

    match config.provider {
        AiProvider::OpenAi => Arc::new(OpenAiProvider::new(api_key, base_url)),
        AiProvider::Anthropic => Arc::new(AnthropicProvider::new(api_key, base_url)),
        AiProvider::Gemini => Arc::new(GeminiProvider::new(api_key, base_url)),
        AiProvider::OpenRouter => Arc::new(OpenRouterProvider::new(api_key, base_url)),
        AiProvider::Ollama => Arc::new(OllamaProvider::new(
            base_url,
            (!api_key.is_empty()).then_some(api_key),
        )),
        AiProvider::Custom => Arc::new(OpenAiProvider::compatible(api_key, base_url)),
    }
}
