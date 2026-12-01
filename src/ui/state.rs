use crate::protocols::websocket::WsSender;
use crate::ui::views::mock_server_view::MockServerView;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

type HttpStreamReceiver =
    Arc<Mutex<Option<mpsc::Receiver<crate::http_client::response::HttpStreamEvent>>>>;

pub struct WsState {
    pub sender: Option<WsSender>,
    pub receiver: Option<Arc<Mutex<Option<mpsc::Receiver<crate::protocols::websocket::WsEvent>>>>>,
    pub shutdown: Option<mpsc::UnboundedSender<()>>,
    pub write_handle: Option<Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>>,
    pub read_handle: Option<Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>>,
    pub ping_handle: Option<Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>>,
    pub connection_id: u64,
}

impl WsState {
    pub fn new() -> Self {
        Self {
            sender: None,
            receiver: None,
            shutdown: None,
            write_handle: None,
            read_handle: None,
            ping_handle: None,
            connection_id: 0,
        }
    }

    pub fn abort_handles(&mut self) {
        for handle in [
            &mut self.write_handle,
            &mut self.read_handle,
            &mut self.ping_handle,
        ] {
            if let Some(h) = handle.take() {
                if let Some(handle) = h.lock().ok().and_then(|mut h| h.take()) {
                    handle.abort();
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.abort_handles();
    }

    pub fn reset(&mut self) {
        self.sender = None;
        self.receiver = None;
    }
}

impl Default for WsState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct HttpStreamState {
    pub receivers: HashMap<usize, (u64, HttpStreamReceiver)>,
    pub next_id: u64,
}

impl HttpStreamState {
    pub fn new() -> Self {
        Self {
            receivers: HashMap::new(),
            next_id: 0,
        }
    }

    pub fn next_stream_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Drops the receiver of a tab that is being closed and shifts every
    /// receiver above it down by one, so keys keep matching `request_tabs`
    /// indices. Without the shift, a later `insert(index, ...)` would silently
    /// overwrite the receiver of a tab that moved into that slot.
    pub fn remove_tab(&mut self, closed: usize) {
        let previous = std::mem::take(&mut self.receivers);
        for (index, entry) in previous {
            match index.cmp(&closed) {
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Greater => {
                    self.receivers.insert(index - 1, entry);
                }
                std::cmp::Ordering::Less => {
                    self.receivers.insert(index, entry);
                }
            }
        }
    }
}

impl Default for HttpStreamState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct MockState {
    pub handles: HashMap<i32, crate::protocols::mock_server::MockServerHandle>,
    pub generation: Option<u64>,
    pub view: MockServerView,
}

impl MockState {
    pub fn new(view: MockServerView) -> Self {
        Self {
            handles: HashMap::new(),
            generation: None,
            view,
        }
    }
}

pub struct AiStreamState {
    pub connection_task: Option<iced::task::Handle>,
    pub receiver: Option<
        Arc<
            tokio::sync::Mutex<
                Option<tokio::sync::mpsc::Receiver<crate::ai::types::AiStreamEvent>>,
            >,
        >,
    >,
    pub stream_id: u64,
}

impl AiStreamState {
    pub fn new() -> Self {
        Self {
            connection_task: None,
            receiver: None,
            stream_id: 0,
        }
    }

    pub fn begin(&mut self) -> u64 {
        self.stream_id += 1;
        self.receiver = None;
        self.stream_id
    }

    pub fn set_receiver(
        &mut self,
        stream_id: u64,
        rx: Arc<
            tokio::sync::Mutex<
                Option<tokio::sync::mpsc::Receiver<crate::ai::types::AiStreamEvent>>,
            >,
        >,
    ) -> bool {
        if self.stream_id != stream_id {
            return false;
        }
        self.connection_task = None;
        self.receiver = Some(rx);
        true
    }

    pub fn clear(&mut self) {
        if let Some(task) = self.connection_task.take() {
            task.abort();
        }
        self.stream_id += 1;
        self.receiver = None;
    }
}

impl Default for AiStreamState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receiver() -> HttpStreamReceiver {
        let (_tx, rx) = tokio::sync::mpsc::channel(1);
        Arc::new(Mutex::new(Some(rx)))
    }

    #[test]
    fn ai_stream_rejects_receivers_from_cancelled_generations() {
        let mut state = AiStreamState::new();
        let cancelled = state.begin();
        state.clear();
        let current = state.begin();
        let (_tx, rx) = tokio::sync::mpsc::channel(1);
        let receiver = Arc::new(tokio::sync::Mutex::new(Some(rx)));

        assert!(!state.set_receiver(cancelled, receiver.clone()));
        assert!(state.receiver.is_none());
        assert!(state.set_receiver(current, receiver));
        assert!(state.receiver.is_some());
    }

    #[test]
    fn remove_tab_shifts_higher_receivers_down() {
        let mut state = HttpStreamState::new();
        state.receivers.insert(0, (10, receiver()));
        state.receivers.insert(1, (11, receiver()));
        state.receivers.insert(2, (12, receiver()));

        state.remove_tab(1);

        assert_eq!(state.receivers.len(), 2);
        assert_eq!(state.receivers[&0].0, 10);
        // The old tab 2 moved into slot 1 and must not collide with it.
        assert_eq!(state.receivers[&1].0, 12);
        assert!(!state.receivers.contains_key(&2));
    }

    #[test]
    fn remove_tab_drops_the_closed_receiver() {
        let mut state = HttpStreamState::new();
        state.receivers.insert(3, (77, receiver()));

        state.remove_tab(3);

        assert!(state.receivers.is_empty());
    }

    #[test]
    fn remove_tab_leaves_lower_indices_untouched() {
        let mut state = HttpStreamState::new();
        state.receivers.insert(0, (1, receiver()));
        state.receivers.insert(2, (3, receiver()));

        state.remove_tab(2);

        assert_eq!(state.receivers[&0].0, 1);
        assert_eq!(state.receivers.len(), 1);
    }
}
