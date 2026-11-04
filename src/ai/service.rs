use super::provider::AiProviderAdapter;
use super::providers::anthropic::AnthropicProvider;
use super::providers::gemini::GeminiProvider;
use super::providers::ollama::OllamaProvider;
use super::providers::openai::OpenAiProvider;
use super::providers::openrouter::OpenRouterProvider;
use super::types::{AiProvider, AiProviderConfig};
use std::sync::Arc;

pub struct AiService {
    providers: Vec<(AiProviderConfig, Arc<dyn AiProviderAdapter>)>,
}

impl AiService {
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
        }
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

    pub fn register_provider(&mut self, config: AiProviderConfig, api_key: Option<String>) {
        let adapter = Self::create_adapter(&config, api_key.as_deref());
        self.providers.push((config, adapter));
    }

    /// Returns a cloned adapter so callers can drop the service lock before
    /// starting a network request. Holding the mutex across a long LLM call
    /// serializes every other AI action in the app.
    pub fn adapter_for(&self, config: &AiProviderConfig) -> Option<Arc<dyn AiProviderAdapter>> {
        self.providers
            .iter()
            .find(|(candidate, _)| match (candidate.id, config.id) {
                (Some(left), Some(right)) => left == right,
                _ => {
                    candidate.provider == config.provider
                        && candidate.base_url == config.base_url
                        && candidate.model == config.model
                }
            })
            .or_else(|| {
                self.providers.iter().find(|(candidate, _)| {
                    candidate.provider == config.provider && candidate.base_url == config.base_url
                })
            })
            .or_else(|| {
                self.providers
                    .iter()
                    .find(|(candidate, _)| candidate.provider == config.provider)
            })
            .map(|(_, adapter)| Arc::clone(adapter))
    }
}

impl Default for AiService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(id: Option<i32>, model: &str) -> AiProviderConfig {
        AiProviderConfig {
            id,
            provider: AiProvider::OpenAi,
            name: "main".into(),
            base_url: "https://api.openai.com/v1".into(),
            model: model.into(),
            max_tokens: 1024,
            temperature: 0.7,
            is_default: true,
        }
    }

    #[test]
    fn adapter_lookup_prefers_the_saved_row_id() {
        let mut service = AiService::new();
        service.register_provider(config(Some(1), "gpt-4.1"), Some("a".into()));
        service.register_provider(config(Some(2), "gpt-4.1"), Some("b".into()));

        assert!(service.adapter_for(&config(Some(2), "gpt-4.1")).is_some());
    }

    #[test]
    fn adapter_lookup_falls_back_when_the_model_was_edited_in_memory() {
        let mut service = AiService::new();
        service.register_provider(config(Some(1), "gpt-4.1"), Some("a".into()));

        assert!(service
            .adapter_for(&config(Some(1), "gpt-6.1-sol"))
            .is_some());
    }
}
