use crate::ai::provider::AiProviderAdapter;
use crate::ai::providers::common::{
    api_error_message, http_client, normalize_models, stream_error_message,
};
use crate::ai::providers::sse::{sse_data, LineBuffer};
use crate::ai::types::{
    AiChatRequest, AiChatResponse, AiProviderError, AiRole, AiStreamEvent, AiUsage,
};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

pub struct GeminiProvider {
    pub api_key: String,
    pub base_url: String,
    pub http_client: reqwest::Client,
}

impl GeminiProvider {
    pub fn new(api_key: String, base_url: String) -> Self {
        Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            http_client: http_client(),
        }
    }

    fn request(&self, url: &str) -> reqwest::RequestBuilder {
        let request = self
            .http_client
            .post(url)
            .header("Content-Type", "application/json");

        if self.api_key.is_empty() {
            request
        } else {
            request.header("x-goog-api-key", &self.api_key)
        }
    }

    fn build_body(&self, request: &AiChatRequest) -> GeminiRequest {
        let (system, contents) = split_system_prompt(request);

        GeminiRequest {
            contents,
            system_instruction: system,
            generation_config: Some(GenerationConfig {
                max_output_tokens: request.max_tokens,
                temperature: request.temperature,
            }),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiRequest {
    contents: Vec<GeminiContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<GeminiContent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_config: Option<GenerationConfig>,
}

#[derive(Serialize, Deserialize)]
struct GeminiContent {
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default)]
    parts: Vec<GeminiPart>,
}

#[derive(Serialize, Deserialize)]
struct GeminiPart {
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    thought: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl GeminiPart {
    fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            thought: false,
        }
    }

    fn visible_text(&self) -> Option<&str> {
        (!self.thought).then_some(self.text.as_deref()).flatten()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiResponse {
    candidates: Option<Vec<GeminiCandidate>>,
    usage_metadata: Option<GeminiUsage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiUsage {
    prompt_token_count: Option<u32>,
    candidates_token_count: Option<u32>,
    total_token_count: Option<u32>,
}

impl GeminiUsage {
    fn into_usage(self) -> AiUsage {
        AiUsage {
            prompt_tokens: self.prompt_token_count.unwrap_or(0),
            completion_tokens: self.candidates_token_count.unwrap_or(0),
            total_tokens: self.total_token_count.unwrap_or(0),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiStreamChunk {
    candidates: Option<Vec<GeminiCandidate>>,
    usage_metadata: Option<GeminiUsage>,
}

#[derive(Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    models: Vec<ModelEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelEntry {
    name: String,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

#[async_trait]
impl AiProviderAdapter for GeminiProvider {
    async fn chat(&self, request: AiChatRequest) -> Result<AiChatResponse, AiProviderError> {
        let body = self.build_body(&request);
        let url = format!("{}/models/{}:generateContent", self.base_url, request.model);

        let response = self
            .request(&url)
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

        let resp: GeminiResponse = serde_json::from_str(&text)
            .map_err(|e| AiProviderError::new(format!("Failed to parse response: {e}")))?;

        let content = resp
            .candidates
            .as_ref()
            .and_then(|candidates| candidates.first())
            .and_then(|candidate| candidate.content.as_ref())
            .map(|content| {
                content
                    .parts
                    .iter()
                    .filter_map(GeminiPart::visible_text)
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default();

        let usage = resp
            .usage_metadata
            .map(GeminiUsage::into_usage)
            .unwrap_or_default();

        Ok(AiChatResponse {
            content,
            model: request.model,
            usage,
        })
    }

    async fn chat_stream(
        &self,
        request: AiChatRequest,
    ) -> Result<tokio::sync::mpsc::Receiver<AiStreamEvent>, AiProviderError> {
        let body = self.build_body(&request);
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.base_url, request.model
        );

        let response = self
            .request(&url)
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

                    let Ok(chunk) = serde_json::from_str::<GeminiStreamChunk>(data) else {
                        log::debug!("Gemini stream: could not parse chunk: {data}");
                        continue;
                    };

                    if let Some(usage) = chunk.usage_metadata {
                        let _ = tx.send(AiStreamEvent::Usage(usage.into_usage())).await;
                    }

                    if let Some(candidates) = chunk.candidates {
                        for candidate in candidates {
                            if let Some(content) = candidate.content {
                                for part in content.parts {
                                    if let Some(text) = part.visible_text() {
                                        if !text.is_empty()
                                            && tx
                                                .send(AiStreamEvent::Delta(text.to_string()))
                                                .await
                                                .is_err()
                                        {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });

        Ok(rx)
    }

    async fn fetch_models(&self) -> Result<Vec<String>, AiProviderError> {
        let mut request = self
            .http_client
            .get(format!("{}/models?pageSize=1000", self.base_url));

        if !self.api_key.is_empty() {
            request = request.header("x-goog-api-key", &self.api_key);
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

        let models = models
            .models
            .into_iter()
            .filter(|model| {
                model
                    .supported_generation_methods
                    .iter()
                    .any(|method| method == "generateContent")
            })
            .map(|model| {
                model
                    .name
                    .strip_prefix("models/")
                    .unwrap_or(&model.name)
                    .to_string()
            })
            .collect();

        Ok(normalize_models(models))
    }
}

fn split_system_prompt(request: &AiChatRequest) -> (Option<GeminiContent>, Vec<GeminiContent>) {
    let mut system_parts = Vec::new();
    let mut contents = Vec::new();

    for message in &request.messages {
        match message.role {
            AiRole::System => system_parts.push(message.content.clone()),
            AiRole::User => contents.push(GeminiContent {
                role: Some("user".to_string()),
                parts: vec![GeminiPart::text(message.content.clone())],
            }),
            AiRole::Assistant => contents.push(GeminiContent {
                role: Some("model".to_string()),
                parts: vec![GeminiPart::text(message.content.clone())],
            }),
        }
    }

    let system = (!system_parts.is_empty()).then(|| GeminiContent {
        role: None,
        parts: vec![GeminiPart::text(system_parts.join("\n\n"))],
    });

    (system, contents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::{AiChatMessage, AiRole};

    #[test]
    fn serializes_camel_case_fields_expected_by_the_api() {
        let provider = GeminiProvider::new("key".into(), "https://example.com/v1beta".into());
        let request = AiChatRequest {
            model: "gemini-3.8-flash".into(),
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
            max_tokens: Some(512),
            temperature: Some(0.2),
            stream: false,
        };

        let json = serde_json::to_value(provider.build_body(&request)).unwrap();
        assert_eq!(json["systemInstruction"]["parts"][0]["text"], "be concise");
        assert_eq!(json["generationConfig"]["maxOutputTokens"], 512);
        assert_eq!(
            json["generationConfig"]["temperature"].as_f64(),
            Some(0.2f32 as f64)
        );
        assert_eq!(json["contents"][0]["role"], "user");
    }

    #[test]
    fn parses_camel_case_usage_and_skips_thought_parts() {
        let raw = r#"{
            "candidates": [{"content": {"role": "model", "parts": [
                {"text": "internal", "thought": true},
                {"text": "hello"}
            ]}}],
            "usageMetadata": {
                "promptTokenCount": 10,
                "candidatesTokenCount": 4,
                "totalTokenCount": 14
            }
        }"#;
        let response: GeminiResponse = serde_json::from_str(raw).unwrap();
        let content = response
            .candidates
            .as_ref()
            .unwrap()
            .first()
            .unwrap()
            .content
            .as_ref()
            .unwrap()
            .parts
            .iter()
            .filter_map(GeminiPart::visible_text)
            .collect::<String>();
        let usage = response
            .usage_metadata
            .map(GeminiUsage::into_usage)
            .unwrap();

        assert_eq!(content, "hello");
        assert_eq!(usage.total_tokens, 14);
    }
}
