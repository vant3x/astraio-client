use crate::ai::provider::AiProviderAdapter;
use crate::ai::providers::common::{
    api_error_message, http_client, normalize_models, stream_error_message,
};
use crate::ai::providers::sse::LineBuffer;
use crate::ai::types::{AiChatRequest, AiChatResponse, AiProviderError, AiStreamEvent, AiUsage};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

pub struct OllamaProvider {
    pub base_url: String,
    pub api_key: String,
    pub http_client: reqwest::Client,
}

impl OllamaProvider {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.unwrap_or_default(),
            http_client: http_client(),
        }
    }

    fn request(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if self.api_key.is_empty() {
            request
        } else {
            request.bearer_auth(&self.api_key)
        }
    }

    fn build_body(&self, request: &AiChatRequest, stream: bool) -> ChatRequest {
        ChatRequest {
            model: request.model.clone(),
            messages: request
                .messages
                .iter()
                .map(|message| ChatMessage {
                    role: message.role.to_string(),
                    content: message.content.clone(),
                })
                .collect(),
            stream,
            options: Some(ChatOptions {
                temperature: request.temperature,
                num_predict: request.max_tokens,
            }),
        }
    }
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<ChatOptions>,
}

#[derive(Serialize)]
struct ChatOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_predict: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    message: ChatMessageResponse,
    #[serde(default)]
    eval_count: Option<u32>,
    #[serde(default)]
    prompt_eval_count: Option<u32>,
}

#[derive(Deserialize)]
struct ChatMessageResponse {
    content: String,
}

#[derive(Deserialize)]
struct StreamResponse {
    message: Option<StreamDelta>,
    done: bool,
    #[serde(default)]
    eval_count: Option<u32>,
    #[serde(default)]
    prompt_eval_count: Option<u32>,
}

#[derive(Deserialize)]
struct StreamDelta {
    content: String,
}

#[derive(Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<TagEntry>,
}

#[derive(Deserialize)]
struct TagEntry {
    name: String,
}

fn usage_from_counts(prompt: Option<u32>, completion: Option<u32>) -> AiUsage {
    let prompt_tokens = prompt.unwrap_or(0);
    let completion_tokens = completion.unwrap_or(0);
    AiUsage {
        prompt_tokens,
        completion_tokens,
        total_tokens: prompt_tokens.saturating_add(completion_tokens),
    }
}

#[async_trait]
impl AiProviderAdapter for OllamaProvider {
    async fn chat(&self, request: AiChatRequest) -> Result<AiChatResponse, AiProviderError> {
        let body = self.build_body(&request, false);

        let response = self
            .request(self.http_client.post(format!("{}/api/chat", self.base_url)))
            .header("Content-Type", "application/json")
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

        let chat_response: ChatResponse = serde_json::from_str(&text)
            .map_err(|e| AiProviderError::new(format!("Failed to parse response: {e}")))?;

        let usage = usage_from_counts(chat_response.prompt_eval_count, chat_response.eval_count);

        Ok(AiChatResponse {
            content: chat_response.message.content,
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
            .request(self.http_client.post(format!("{}/api/chat", self.base_url)))
            .header("Content-Type", "application/json")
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
                    let line = line.trim();

                    if line.is_empty() {
                        continue;
                    }
                    if let Some(error) = stream_error_message(line) {
                        let _ = tx.send(AiStreamEvent::Error(error)).await;
                        return;
                    }

                    let Ok(chunk) = serde_json::from_str::<StreamResponse>(line) else {
                        log::debug!("Ollama stream: could not parse chunk: {line}");
                        continue;
                    };

                    if let Some(delta) = chunk.message {
                        if !delta.content.is_empty()
                            && tx.send(AiStreamEvent::Delta(delta.content)).await.is_err()
                        {
                            return;
                        }
                    }

                    if chunk.done {
                        let usage = usage_from_counts(chunk.prompt_eval_count, chunk.eval_count);
                        if usage.total_tokens > 0 {
                            let _ = tx.send(AiStreamEvent::Usage(usage)).await;
                        }
                        return;
                    }
                }
            }
        });

        Ok(rx)
    }

    async fn fetch_models(&self) -> Result<Vec<String>, AiProviderError> {
        let response = self
            .request(self.http_client.get(format!("{}/api/tags", self.base_url)))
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

        let tags: TagsResponse = serde_json::from_str(&text)
            .map_err(|e| AiProviderError::new(format!("Failed to parse model list: {e}")))?;

        Ok(normalize_models(
            tags.models.into_iter().map(|model| model.name).collect(),
        ))
    }
}
