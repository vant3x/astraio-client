use crate::ui::message::Message;
use iced::futures::stream::BoxStream;
use iced::futures::{self, StreamExt as _};
use iced_futures::subscription::{EventStream, Recipe};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub(crate) struct AiStreamRecipe {
    pub receiver: Arc<tokio::sync::Mutex<Option<mpsc::Receiver<crate::ai::types::AiStreamEvent>>>>,
    pub stream_id: u64,
}

impl Recipe for AiStreamRecipe {
    type Output = Message;

    fn hash(&self, state: &mut iced_futures::subscription::Hasher) {
        use std::hash::Hash;
        std::any::TypeId::of::<AiStreamRecipe>().hash(state);
        self.stream_id.hash(state);
    }

    fn stream(self: Box<Self>, _input: EventStream) -> BoxStream<'static, Message> {
        use futures::stream::StreamExt;

        let receiver_arc = self.receiver;
        let stream_id = self.stream_id;

        async fn poll_next(
            arc: &Arc<tokio::sync::Mutex<Option<mpsc::Receiver<crate::ai::types::AiStreamEvent>>>>,
            stream_id: u64,
        ) -> Option<Message> {
            let mut guard = arc.lock().await;
            let mut receiver = guard.take()?;
            drop(guard);

            let result =
                tokio::time::timeout(std::time::Duration::from_secs(300), receiver.recv()).await;

            {
                let mut guard = arc.lock().await;
                match result {
                    Ok(Some(crate::ai::types::AiStreamEvent::Delta(text))) => {
                        *guard = Some(receiver);
                        Some(Message::AiStreamUpdate(
                            stream_id,
                            crate::ui::views::ai_chat_view::Message::ReceiveStreamChunk(text),
                        ))
                    }
                    Ok(Some(crate::ai::types::AiStreamEvent::Usage(usage))) => {
                        *guard = Some(receiver);
                        Some(Message::AiStreamUpdate(
                            stream_id,
                            crate::ui::views::ai_chat_view::Message::ReceiveUsage(usage),
                        ))
                    }
                    Ok(Some(crate::ai::types::AiStreamEvent::Error(error))) => {
                        // The provider stopped after this event; do not put the
                        // receiver back, so the subscription finishes too.
                        Some(Message::AiStreamUpdate(
                            stream_id,
                            crate::ui::views::ai_chat_view::Message::ReceiveError(error),
                        ))
                    }
                    Ok(None) => {
                        // Stream finished normally
                        Some(Message::AiStreamUpdate(
                            stream_id,
                            crate::ui::views::ai_chat_view::Message::ReceiveStreamEnd,
                        ))
                    }
                    Err(_) => {
                        // Timeout - receiver took too long, force end
                        log::warn!("AI stream timed out after 5 minutes");
                        Some(Message::AiStreamUpdate(
                            stream_id,
                            crate::ui::views::ai_chat_view::Message::ReceiveError(
                                "Stream timed out".to_string(),
                            ),
                        ))
                    }
                }
            }
        }

        futures::stream::unfold((receiver_arc, stream_id), |(arc, stream_id)| async move {
            poll_next(&arc, stream_id)
                .await
                .map(|msg| (msg, (arc, stream_id)))
        })
        .boxed()
    }
}

pub(crate) struct WsRecipe {
    pub receiver: Arc<Mutex<Option<mpsc::Receiver<crate::protocols::websocket::WsEvent>>>>,
    pub connection_id: u64,
}

impl Recipe for WsRecipe {
    type Output = Message;

    fn hash(&self, state: &mut iced_futures::subscription::Hasher) {
        use std::hash::Hash;
        std::any::TypeId::of::<WsRecipe>().hash(state);
        self.connection_id.hash(state);
    }

    fn stream(self: Box<Self>, _input: EventStream) -> BoxStream<'static, Message> {
        let receiver_arc = self.receiver;
        futures::stream::unfold(receiver_arc, |arc| async move {
            let mut receiver = {
                let mut guard = arc.lock().ok()?;
                guard.take()?
            };
            let event = receiver.recv().await?;
            if let Ok(mut guard) = arc.lock() {
                *guard = Some(receiver);
            }
            Some((Message::WsEvent(event), arc))
        })
        .boxed()
    }
}

pub(crate) struct HttpStreamRecipe {
    pub receiver: Arc<Mutex<Option<mpsc::Receiver<crate::http_client::response::HttpStreamEvent>>>>,
    pub stream_id: u64,
}

impl Recipe for HttpStreamRecipe {
    type Output = Message;

    fn hash(&self, state: &mut iced_futures::subscription::Hasher) {
        use std::hash::Hash;
        std::any::TypeId::of::<HttpStreamRecipe>().hash(state);
        self.stream_id.hash(state);
    }

    fn stream(self: Box<Self>, _input: EventStream) -> BoxStream<'static, Message> {
        use crate::http_client::response::HttpStreamEvent;

        let receiver = self.receiver.lock().ok().and_then(|mut slot| slot.take());
        // Emit the stream id rather than a tab index: iced keeps this recipe
        // alive across re-renders, so any captured index would go stale as soon
        // as a tab to its left is closed.
        let stream_id = self.stream_id;
        futures::stream::unfold(receiver, move |receiver| async move {
            let mut receiver = receiver?;
            let event = receiver.recv().await.unwrap_or_else(|| {
                HttpStreamEvent::Finished(Box::new(Err(crate::error::AppError::Http(
                    "Response stream closed before completion".to_owned(),
                ))))
            });
            // Closing the sender after Finished is normal. Stop polling before
            // that EOF can be delivered as a second, conflicting result.
            let receiver = (!matches!(&event, HttpStreamEvent::Finished(_))).then_some(receiver);
            Some((Message::HttpStreamChunk { stream_id, event }, receiver))
        })
        .boxed()
    }
}

pub(crate) struct MenuEventRecipe;

impl Recipe for MenuEventRecipe {
    type Output = Message;

    fn hash(&self, state: &mut iced_futures::subscription::Hasher) {
        use std::hash::Hash;
        std::any::TypeId::of::<MenuEventRecipe>().hash(state);
    }

    fn stream(self: Box<Self>, _input: EventStream) -> BoxStream<'static, Message> {
        let interval = std::time::Duration::from_millis(50);
        futures::stream::unfold((), move |()| async move {
            loop {
                tokio::time::sleep(interval).await;
                if let Ok(event) = muda::MenuEvent::receiver().try_recv() {
                    if let Some(message) = crate::ui::menu::handle_menu_event(&event) {
                        return Some((message, ()));
                    }
                }
            }
        })
        .boxed()
    }
}

pub(crate) struct DevicePollRecipe {
    pub tab_id: usize,
    pub device_code: String,
    pub client_id: String,
    pub client_secret: String,
    pub token_url: String,
    pub interval_secs: u64,
    pub http_client: Arc<reqwest::Client>,
}

impl Recipe for DevicePollRecipe {
    type Output = Message;

    fn hash(&self, state: &mut iced_futures::subscription::Hasher) {
        use std::hash::Hash;
        std::any::TypeId::of::<DevicePollRecipe>().hash(state);
        self.tab_id.hash(state);
        self.device_code.hash(state);
    }

    fn stream(self: Box<Self>, _input: EventStream) -> BoxStream<'static, Message> {
        let tab_id = self.tab_id;
        let device_code = self.device_code;
        let client_id = self.client_id;
        let client_secret = self.client_secret;
        let token_url = self.token_url;
        let interval = std::time::Duration::from_secs(self.interval_secs.max(5));
        let http_client = self.http_client;

        futures::stream::unfold((), move |()| {
            let device_code = device_code.clone();
            let client_id = client_id.clone();
            let client_secret = client_secret.clone();
            let token_url = token_url.clone();
            let http_client = http_client.clone();
            async move {
                tokio::time::sleep(interval).await;
                let result = crate::data::oauth2::poll_device_token(
                    &http_client,
                    &token_url,
                    &device_code,
                    &client_id,
                    &client_secret,
                )
                .await;
                Some((Message::OAuth2DeviceTokenPoll(tab_id, result), ()))
            }
        })
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_client::{
        request::HttpMethod,
        response::{BodyEncoding, HttpResponse, HttpStreamEvent},
    };

    #[tokio::test]
    async fn completed_http_response_is_the_last_event_even_after_the_sender_closes() {
        let (sender, receiver) = mpsc::channel(2);
        let body = bytes::Bytes::from_static(br#"{"id":499}"#);
        sender
            .send(HttpStreamEvent::BodyChunk(body.clone()))
            .await
            .unwrap();
        sender
            .send(HttpStreamEvent::Finished(Box::new(Ok(HttpResponse {
                url: "https://example.com/pokemon/499".into(),
                method: HttpMethod::Get,
                status: 200,
                headers: Vec::new(),
                body: String::from_utf8(body.to_vec()).unwrap(),
                body_encoding: BodyEncoding::Text,
                duration: std::time::Duration::ZERO,
                size: body.len() as u64,
                truncated: false,
                redirect_chain: Vec::new(),
            }))))
            .await
            .unwrap();
        drop(sender);

        let mut events = Box::new(HttpStreamRecipe {
            receiver: Arc::new(Mutex::new(Some(receiver))),
            stream_id: 7,
        })
        .stream(futures::stream::empty().boxed());

        assert!(
            matches!(events.next().await, Some(Message::HttpStreamChunk {
            stream_id: 7, event: HttpStreamEvent::BodyChunk(chunk),
        }) if chunk == body)
        );
        assert!(
            matches!(events.next().await, Some(Message::HttpStreamChunk {
            stream_id: 7, event: HttpStreamEvent::Finished(result),
        }) if result.as_ref().as_ref().is_ok_and(|response| response.body.as_bytes() == body.as_ref()))
        );
        assert!(events.next().await.is_none());
    }

    #[tokio::test]
    async fn http_stream_without_a_terminal_event_reports_one_error() {
        let (sender, receiver) = mpsc::channel(1);
        drop(sender);
        let mut events = Box::new(HttpStreamRecipe {
            receiver: Arc::new(Mutex::new(Some(receiver))),
            stream_id: 9,
        })
        .stream(futures::stream::empty().boxed());

        assert!(
            matches!(events.next().await, Some(Message::HttpStreamChunk {
            stream_id: 9, event: HttpStreamEvent::Finished(result),
        }) if matches!(result.as_ref(), Err(crate::error::AppError::Http(message))
            if message == "Response stream closed before completion"))
        );
        assert!(events.next().await.is_none());
    }
}
