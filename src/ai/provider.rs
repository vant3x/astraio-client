use super::types::{AiChatRequest, AiChatResponse, AiProviderError, AiStreamEvent};
use async_trait::async_trait;

#[async_trait]
pub trait AiProviderAdapter: Send + Sync {
    async fn chat(&self, request: AiChatRequest) -> Result<AiChatResponse, AiProviderError>;

    async fn chat_stream(
        &self,
        request: AiChatRequest,
    ) -> Result<tokio::sync::mpsc::Receiver<AiStreamEvent>, AiProviderError>;

    async fn fetch_models(&self) -> Result<Vec<String>, AiProviderError>;
}
