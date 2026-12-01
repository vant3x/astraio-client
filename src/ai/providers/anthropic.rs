use crate::ai::provider::AiProviderAdapter;
use crate::ai::providers::common::{
    anthropic_supports_temperature, api_error_message, http_client, normalize_models,
    stream_error_message,
};
use crate::ai::providers::sse::{sse_data, LineBuffer};
use crate::ai::types::{
    AiChatRequest, AiChatResponse, AiProviderError, AiRole, AiStreamEvent, AiUsage,
};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u32 = 8192;

pub struct AnthropicProvider {
    pub api_key: String,
    pub base_url: String,
    pub http_client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(api_key: String, base_url: String) -> Self {
        Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            http_client: http_client(),
        }
    }

    fn request(&self, path: &str) -> reqwest::RequestBuilder {
        let request = self
            .http_client
            .post(format!("{}{}", self.base_url, path))
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("Content-Type", "application/json");

        if self.api_key.is_empty() {
            request
        } else {
            request.header("x-api-key", &self.api_key)
        }
    }

    fn build_body(&self, request: &AiChatRequest, stream: bool) -> MessagesRequest {
        let (system, messages) = split_system_prompt(request);

        MessagesRequest {
            model: request.model.clone(),
            messages,
            max_tokens: request.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS).max(1),
            temperature: request
                .temperature
                .filter(|_| anthropic_supports_temperature(&request.model)),
            system,
            stream,
        }
    }
}

#[derive(Serialize)]
struct MessagesRequest {
    model: String,
    messages: Vec<AnthropicMessage>,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    stream: bool,
}

#[derive(Serialize, Deserialize)]
struct AnthropicMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct MessagesResponse {
    content: Vec<ContentBlock>,
    usage: Option<AnthropicUsage>,
}

#[derive(Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    block_type: String,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize, Clone, Copy, Default)]
struct AnthropicUsage {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
}

impl AnthropicUsage {
    fn to_usage(self, input_fallback: u32) -> AiUsage {
        let prompt_tokens = self.input_tokens.unwrap_or(input_fallback);
        let completion_tokens = self.output_tokens.unwrap_or(0);
        AiUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens.saturating_add(completion_tokens),
        }
    }
}

#[derive(Deserialize)]
struct StreamEvent {
    #[serde(rename = "type")]
    event_type: String,
    delta: Option<StreamDelta>,
    usage: Option<AnthropicUsage>,
    message: Option<StreamMessage>,
}

#[derive(Deserialize)]
struct StreamMessage {
    usage: Option<AnthropicUsage>,
}

#[derive(Deserialize)]
struct StreamDelta {
    text: Option<String>,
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
impl AiProviderAdapter for AnthropicProvider {
    async fn chat(&self, request: AiChatRequest) -> Result<AiChatResponse, AiProviderError> {
        let body = self.build_body(&request, false);

        let response = self
            .request("/messages")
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

        let resp: MessagesResponse = serde_json::from_str(&text)
            .map_err(|e| AiProviderError::new(format!("Failed to parse response: {e}")))?;

        let content = resp
            .content
            .into_iter()
            .filter(|block| block.block_type == "text")
            .filter_map(|block| block.text)
            .collect::<Vec<_>>()
            .join("");

        let usage = resp
            .usage
            .map(|usage| usage.to_usage(0))
            .unwrap_or_default();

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
            .request("/messages")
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
            let mut input_tokens = 0;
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
                    if let Some(error) = stream_error_message(data) {
                        let _ = tx.send(AiStreamEvent::Error(error)).await;
                        return;
                    }

                    let Ok(event) = serde_json::from_str::<StreamEvent>(data) else {
                        log::debug!("Anthropic stream: could not parse event: {data}");
                        continue;
                    };

                    match event.event_type.as_str() {
                        "message_start" => {
                            if let Some(usage) = event.message.and_then(|message| message.usage) {
                                input_tokens = usage.input_tokens.unwrap_or(0);
                            }
                        }
                        "content_block_delta" => {
                            if let Some(text) = event.delta.and_then(|delta| delta.text) {
                                if !text.is_empty()
                                    && tx.send(AiStreamEvent::Delta(text)).await.is_err()
                                {
                                    return;
                                }
                            }
                        }
                        "message_delta" => {
                            if let Some(usage) = event.usage {
                                let _ = tx
                                    .send(AiStreamEvent::Usage(usage.to_usage(input_tokens)))
                                    .await;
                            }
                        }
                        "message_stop" => return,
                        _ => {}
                    }
                }
            }
        });

        Ok(rx)
    }

    async fn fetch_models(&self) -> Result<Vec<String>, AiProviderError> {
        let mut request = self
            .http_client
            .get(format!("{}/models?limit=1000", self.base_url))
            .header("anthropic-version", ANTHROPIC_VERSION);

        if !self.api_key.is_empty() {
            request = request.header("x-api-key", &self.api_key);
        }

        let response = request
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

fn split_system_prompt(request: &AiChatRequest) -> (Option<String>, Vec<AnthropicMessage>) {
    let mut system = Vec::new();
    let mut messages = Vec::new();

    for message in &request.messages {
        match message.role {
            AiRole::System => system.push(message.content.clone()),
            AiRole::User => messages.push(AnthropicMessage {
                role: "user".to_string(),
                content: message.content.clone(),
            }),
            AiRole::Assistant => messages.push(AnthropicMessage {
                role: "assistant".to_string(),
                content: message.content.clone(),
            }),
        }
    }

    let system = (!system.is_empty()).then(|| system.join("\n\n"));
    (system, messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::{AiChatMessage, AiRole};

    fn request(model: &str) -> AiChatRequest {
        AiChatRequest {
            model: model.to_string(),
            messages: vec![
                AiChatMessage {
                    role: AiRole::System,
                    content: "be concise".into(),
                },
                AiChatMessage {
                    role: AiRole::User,
                    content: "hi".into(),
                },
            ],
            max_tokens: None,
            temperature: Some(0.7),
            stream: false,
        }
    }

    #[test]
    fn claude_5_omits_temperature_and_defaults_max_tokens() {
        let provider = AnthropicProvider::new("key".into(), "https://api.anthropic.com/v1".into());
        let body = provider.build_body(&request("claude-sonnet-5-5"), false);
        let json = serde_json::to_value(body).unwrap();

        assert_eq!(json["max_tokens"], DEFAULT_MAX_TOKENS);
        assert!(json.get("temperature").is_none());
        assert_eq!(json["system"], "be concise");
    }

    #[test]
    fn older_claude_keeps_temperature() {
        let provider = AnthropicProvider::new("key".into(), "https://api.anthropic.com/v1".into());
        let body = provider.build_body(&request("claude-sonnet-4-5"), false);
        let json = serde_json::to_value(body).unwrap();

        assert_eq!(json["temperature"].as_f64(), Some(0.7f32 as f64));
    }

    #[test]
    fn concatenates_multiple_system_messages() {
        let mut request = request("claude-sonnet-4-5");
        request.messages.insert(
            1,
            AiChatMessage {
                role: AiRole::System,
                content: "use JSON".into(),
            },
        );
        let (system, messages) = split_system_prompt(&request);
        assert_eq!(system.as_deref(), Some("be concise\n\nuse JSON"));
        assert_eq!(messages.len(), 1);
    }
}
