use crate::ai::provider::AiProviderAdapter;
use crate::ai::providers::common::{
    anthropic_supports_temperature, api_error_message, http_client, is_openai_reasoning_model,
    normalize_models, stream_error_message,
};
use crate::ai::providers::sse::{sse_data, LineBuffer};
use crate::ai::types::{AiChatRequest, AiChatResponse, AiProviderError, AiStreamEvent, AiUsage};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

pub struct OpenRouterProvider {
    pub api_key: String,
    pub base_url: String,
    pub http_client: reqwest::Client,
}

impl OpenRouterProvider {
    pub fn new(api_key: String, base_url: String) -> Self {
        Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            http_client: http_client(),
        }
    }

    fn auth(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if self.api_key.is_empty() {
            request
        } else {
            request.bearer_auth(&self.api_key)
        }
    }

    fn build_body(&self, request: &AiChatRequest, stream: bool) -> ChatCompletionRequest {
        let bare_model = request.model.rsplit('/').next().unwrap_or(&request.model);
        let omit_temperature = is_openai_reasoning_model(bare_model)
            || (bare_model.starts_with("claude-") && !anthropic_supports_temperature(bare_model));

        ChatCompletionRequest {
            model: request.model.clone(),
            messages: request
                .messages
                .iter()
                .map(|message| ChatMessage {
                    role: message.role.to_string(),
                    content: message.content.clone(),
                })
                .collect(),
            max_tokens: request.max_tokens,
            temperature: (!omit_temperature).then_some(request.temperature).flatten(),
            stream_options: stream.then_some(StreamOptions {
                include_usage: true,
            }),
            stream,
        }
    }
}

#[derive(Serialize)]
struct ChatCompletionRequest {
    model: String,
    messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream_options: Option<StreamOptions>,
    stream: bool,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

#[derive(Serialize, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
    usage: Option<CompletionUsage>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessageResponse,
}

#[derive(Deserialize)]
struct ChatMessageResponse {
    content: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
struct CompletionUsage {
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
    #[serde(default)]
    total_tokens: u32,
}

impl From<CompletionUsage> for AiUsage {
    fn from(usage: CompletionUsage) -> Self {
        Self {
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
            total_tokens: usage.total_tokens,
        }
    }
}

#[derive(Deserialize)]
struct StreamChunk {
    #[serde(default)]
    choices: Vec<StreamChoice>,
    usage: Option<CompletionUsage>,
}

#[derive(Deserialize)]
struct StreamChoice {
    delta: Option<StreamDelta>,
}

#[derive(Deserialize)]
struct StreamDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

#[async_trait]
impl AiProviderAdapter for OpenRouterProvider {
    async fn chat(&self, request: AiChatRequest) -> Result<AiChatResponse, AiProviderError> {
        let body = self.build_body(&request, false);

        let response = self
            .auth(
                self.http_client
                    .post(format!("{}/chat/completions", self.base_url)),
            )
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://astraio.vercel.app")
            .header("X-Title", "Astraio Client")
            .json(&body)
            .send()
            .await
            .map_err(|e| AiProviderError::new(format!("Request failed: {e}")))?;

        let status = response.status();
        let text = crate::ai::providers::common::read_limited_text(response)
            .await
            .map_err(AiProviderError::new)?;

        if !status.is_success() {
            return Err(AiProviderError::with_code(
                api_error_message(&text),
                status.as_u16().to_string(),
            ));
        }

        let completion: ChatCompletionResponse = serde_json::from_str(&text)
            .map_err(|e| AiProviderError::new(format!("Failed to parse response: {e}")))?;

        let content = completion
            .choices
            .first()
            .and_then(|choice| choice.message.content.clone())
            .unwrap_or_default();

        let usage = completion.usage.map(AiUsage::from).unwrap_or_default();

        Ok(AiChatResponse {
            content,
            model: body.model,
            usage,
        })
    }

    async fn chat_stream(
        &self,
        request: AiChatRequest,
    ) -> Result<tokio::sync::mpsc::Receiver<AiStreamEvent>, AiProviderError> {
        let body = self.build_body(&request, true);

        let response = self
            .auth(
                self.http_client
                    .post(format!("{}/chat/completions", self.base_url)),
            )
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://astraio.vercel.app")
            .header("X-Title", "Astraio Client")
            .json(&body)
            .send()
            .await
            .map_err(|e| AiProviderError::new(format!("Request failed: {e}")))?;

        let status = response.status();
        if !status.is_success() {
            let text = crate::ai::providers::common::read_limited_text(response)
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(AiProviderError::with_code(
                api_error_message(&text),
                status.as_u16().to_string(),
            ));
        }

        let (tx, rx) = tokio::sync::mpsc::channel(256);
        let stream = response.bytes_stream();

        tokio::spawn(async move {
            let mut lines = LineBuffer::new();
            let mut usage_sent = false;
            let mut stream = stream;

            loop {
                let chunk_result = tokio::select! {
                    _ = tx.closed() => return,
                    item = stream.next() => match item {
                        Some(item) => item,
                        None => break,
                    },
                };
                let chunk = match chunk_result {
                    Ok(chunk) => chunk,
                    Err(e) => {
                        let _ = tx
                            .send(AiStreamEvent::Error(format!("Stream error: {e}")))
                            .await;
                        return;
                    }
                };

                if !lines.push(&chunk) {
                    let _ = tx
                        .send(AiStreamEvent::Error(
                            "Provider stream line exceeded the 1 MiB safety limit".to_string(),
                        ))
                        .await;
                    return;
                }

                while let Some(line) = lines.next_line() {
                    let Some(data) = sse_data(&line) else {
                        continue;
                    };
                    let data = data.trim();

                    if data.is_empty() {
                        continue;
                    }
                    if data == "[DONE]" {
                        return;
                    }
                    if let Some(error) = stream_error_message(data) {
                        let _ = tx.send(AiStreamEvent::Error(error)).await;
                        return;
                    }

                    let Ok(chunk) = serde_json::from_str::<StreamChunk>(data) else {
                        log::debug!("OpenRouter stream: could not parse chunk: {data}");
                        continue;
                    };

                    if let Some(usage) = chunk.usage {
                        if !usage_sent {
                            usage_sent = true;
                            let _ = tx.send(AiStreamEvent::Usage(usage.into())).await;
                        }
                    }

                    for choice in chunk.choices {
                        if let Some(content) = choice.delta.and_then(|delta| delta.content) {
                            if !content.is_empty()
                                && tx.send(AiStreamEvent::Delta(content)).await.is_err()
                            {
                                return;
                            }
                        }
                    }
                }
            }
        });

        Ok(rx)
    }

    async fn fetch_models(&self) -> Result<Vec<String>, AiProviderError> {
        let response = self
            .auth(self.http_client.get(format!("{}/models", self.base_url)))
            .send()
            .await
            .map_err(|e| AiProviderError::new(format!("Request failed: {e}")))?;

        let status = response.status();
        let text = crate::ai::providers::common::read_limited_text(response)
            .await
            .map_err(AiProviderError::new)?;

        if !status.is_success() {
            return Err(AiProviderError::with_code(
                api_error_message(&text),
                status.as_u16().to_string(),
            ));
        }

        let models: ModelsResponse = serde_json::from_str(&text)
            .map_err(|e| AiProviderError::new(format!("Failed to parse model list: {e}")))?;

        Ok(normalize_models(
            models.data.into_iter().map(|model| model.id).collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::{AiChatMessage, AiRole};

    fn request(model: &str) -> AiChatRequest {
        AiChatRequest {
            model: model.to_string(),
            messages: vec![AiChatMessage {
                role: AiRole::User,
                content: "hi".to_string(),
            }],
            max_tokens: Some(1024),
            temperature: Some(0.7),
            stream: true,
        }
    }

    #[test]
    fn reasoning_models_omit_temperature_and_request_usage() {
        let provider = OpenRouterProvider::new("key".into(), "https://openrouter.ai/api/v1".into());
        let json = serde_json::to_value(provider.build_body(&request("openai/gpt-6.1-sol"), true))
            .unwrap();

        assert!(json.get("temperature").is_none());
        assert_eq!(json["stream_options"]["include_usage"], true);
        assert_eq!(json["max_tokens"], 1024);
    }

    #[test]
    fn claude_5_models_omit_temperature() {
        let provider = OpenRouterProvider::new("key".into(), "https://openrouter.ai/api/v1".into());
        let json = serde_json::to_value(
            provider.build_body(&request("anthropic/claude-sonnet-5-5"), true),
        )
        .unwrap();

        assert!(json.get("temperature").is_none());
    }

    #[test]
    fn older_models_keep_temperature() {
        let provider = OpenRouterProvider::new("key".into(), "https://openrouter.ai/api/v1".into());
        let json =
            serde_json::to_value(provider.build_body(&request("openai/gpt-4.1"), false)).unwrap();

        assert_eq!(json["temperature"].as_f64(), Some(0.7f32 as f64));
        assert!(json.get("stream_options").is_none());
    }
}
