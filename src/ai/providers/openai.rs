use crate::ai::provider::AiProviderAdapter;
use crate::ai::providers::common::{
    api_error_message, http_client, is_openai_reasoning_model, normalize_models,
    stream_error_message,
};
use crate::ai::providers::sse::{sse_data, LineBuffer};
use crate::ai::types::{AiChatRequest, AiChatResponse, AiProviderError, AiStreamEvent, AiUsage};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

pub struct OpenAiProvider {
    pub api_key: String,
    pub base_url: String,
    pub http_client: reqwest::Client,
    /// Official OpenAI endpoints use `max_completion_tokens` and
    /// `stream_options`. Third-party OpenAI-compatible servers usually only
    /// understand the older `max_tokens`, so the custom provider opts out.
    official: bool,
}

impl OpenAiProvider {
    pub fn new(api_key: String, base_url: String) -> Self {
        Self::with_options(api_key, base_url, true)
    }

    /// Adapter for OpenAI-compatible third-party endpoints.
    pub fn compatible(api_key: String, base_url: String) -> Self {
        Self::with_options(api_key, base_url, false)
    }

    fn with_options(api_key: String, base_url: String, official: bool) -> Self {
        Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            http_client: http_client(),
            official,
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
        let reasoning = is_openai_reasoning_model(&request.model);

        let (max_tokens, max_completion_tokens) = if self.official {
            (None, request.max_tokens)
        } else {
            (request.max_tokens, None)
        };

        let temperature = if self.official && reasoning {
            None
        } else {
            request.temperature
        };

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
            max_tokens,
            max_completion_tokens,
            temperature,
            stream_options: (self.official && stream).then_some(StreamOptions {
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
    max_completion_tokens: Option<u32>,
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
#[allow(dead_code)]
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
impl AiProviderAdapter for OpenAiProvider {
    async fn chat(&self, request: AiChatRequest) -> Result<AiChatResponse, AiProviderError> {
        let body = self.build_body(&request, false);

        let response = self
            .auth(
                self.http_client
                    .post(format!("{}/chat/completions", self.base_url)),
            )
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
                        log::debug!("OpenAI stream: could not parse chunk: {data}");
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

        let models = models
            .data
            .into_iter()
            .map(|model| model.id)
            .filter(|id| is_chat_model(id))
            .collect();

        Ok(normalize_models(models))
    }
}

fn is_chat_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    const NON_CHAT: &[&str] = &[
        "embedding",
        "tts",
        "whisper",
        "transcribe",
        "dall-e",
        "moderation",
        "image",
        "audio",
        "realtime",
        "sora",
    ];
    !NON_CHAT.iter().any(|needle| id.contains(needle))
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
            max_tokens: Some(1234),
            temperature: Some(0.7),
            stream: true,
        }
    }

    #[test]
    fn official_reasoning_models_use_max_completion_tokens_and_no_temperature() {
        let provider = OpenAiProvider::new("key".into(), "https://api.openai.com/v1".into());
        let body = provider.build_body(&request("gpt-6.1-sol"), true);
        let json = serde_json::to_value(body).unwrap();

        assert_eq!(json["max_completion_tokens"], 1234);
        assert!(json.get("max_tokens").is_none());
        assert!(json.get("temperature").is_none());
        assert_eq!(json["stream_options"]["include_usage"], true);
    }

    #[test]
    fn compatible_endpoints_keep_max_tokens_and_temperature() {
        let provider = OpenAiProvider::compatible("".into(), "http://localhost:1234/v1".into());
        let body = provider.build_body(&request("gpt-6.1-sol"), true);
        let json = serde_json::to_value(body).unwrap();

        assert_eq!(json["max_tokens"], 1234);
        assert!(json.get("max_completion_tokens").is_none());
        assert_eq!(json["temperature"].as_f64(), Some(0.7f32 as f64));
        assert!(json.get("stream_options").is_none());
    }

    #[test]
    fn filters_non_chat_models() {
        assert!(is_chat_model("gpt-6.1-sol"));
        assert!(!is_chat_model("text-embedding-3-large"));
        assert!(!is_chat_model("whisper-1"));
        assert!(!is_chat_model("dall-e-3"));
    }

    #[tokio::test]
    async fn openai_endpoint_lists_models_and_streams_with_bearer_auth() {
        use axum::{
            http::{header, HeaderMap},
            response::IntoResponse,
            routing::{get, post},
            Json, Router,
        };
        use serde_json::{json, Value};

        const TEST_KEY: &str = "sk-test-local-only";
        let router = Router::new()
            .route(
                "/v1/models",
                get(|headers: HeaderMap| async move {
                    assert_eq!(headers[header::AUTHORIZATION], format!("Bearer {TEST_KEY}"));
                    Json(
                        json!({"data": [{"id": "gpt-4.1-mini"}, {"id": "text-embedding-3-small"}]}),
                    )
                }),
            )
            .route(
                "/v1/chat/completions",
                post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers[header::AUTHORIZATION], format!("Bearer {TEST_KEY}"));
                    assert_eq!(body["model"], "gpt-4.1-mini");
                    if body["stream"] == true {
                        assert_eq!(body["stream_options"]["include_usage"], true);
                        (
                            [(header::CONTENT_TYPE, "text/event-stream")],
                            concat!(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
                                "data: {\"usage\":{\"total_tokens\":5}}\n\n",
                                "data: [DONE]\n\n",
                            ),
                        )
                            .into_response()
                    } else {
                        Json(json!({"choices": [{"message": {"content": "OK"}}]})).into_response()
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider = OpenAiProvider::new(TEST_KEY.into(), base_url);

        assert_eq!(provider.fetch_models().await.unwrap(), ["gpt-4.1-mini"]);
        assert_eq!(
            provider
                .chat(request("gpt-4.1-mini"))
                .await
                .unwrap()
                .content,
            "OK"
        );
        let mut stream = provider.chat_stream(request("gpt-4.1-mini")).await.unwrap();
        assert!(matches!(stream.recv().await, Some(AiStreamEvent::Delta(text)) if text == "Hello"));
        assert!(
            matches!(stream.recv().await, Some(AiStreamEvent::Usage(usage)) if usage.total_tokens == 5)
        );
        assert!(stream.recv().await.is_none());
        server.abort();
    }
}
