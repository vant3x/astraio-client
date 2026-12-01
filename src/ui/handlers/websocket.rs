use crate::protocols::websocket::{
    connect_ws, format_hex, parse_hex_input, WsMessage, WsRequest, WsStats, WsStatus,
};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::websocket_view;
use iced::Task;
use std::sync::{Arc, Mutex};

fn report_send_error(app: &mut AstraioApp, action: &str, error: &crate::error::AppError) {
    let message = error.to_string();
    log::error!("WebSocket {action} failed: {message}");
    app.websocket_view.status = WsStatus::Error(message.clone());
    app.toast_manager
        .error(format!("WebSocket {action} failed: {message}"));
}

pub fn handle_message(app: &mut AstraioApp, message: websocket_view::Message) -> Task<Message> {
    match message {
        websocket_view::Message::UrlChanged(url) => {
            app.websocket_view.url = url;
            Task::none()
        }
        websocket_view::Message::HeaderKeyChanged(key) => {
            app.websocket_view.header_key = key;
            Task::none()
        }
        websocket_view::Message::HeaderValueChanged(value) => {
            app.websocket_view.header_value = value;
            Task::none()
        }
        websocket_view::Message::AddHeader => {
            let key = app.websocket_view.header_key.clone();
            let value = app.websocket_view.header_value.clone();
            if !key.is_empty() {
                app.websocket_view.headers.push((key, value));
                app.websocket_view.header_key.clear();
                app.websocket_view.header_value.clear();
            }
            Task::none()
        }
        websocket_view::Message::RemoveHeader(index) => {
            if index < app.websocket_view.headers.len() {
                app.websocket_view.headers.remove(index);
            }
            Task::none()
        }
        websocket_view::Message::Connect => handle_connect(app),
        websocket_view::Message::Disconnect => handle_disconnect(app),
        websocket_view::Message::Disconnected(reason) => handle_disconnected(app, reason),
        websocket_view::Message::SendMessage(text) => {
            let sender = app.websocket_view.ws_sender.clone();
            if let Some(sender) = sender {
                if !text.is_empty() {
                    let bytes = text.len() as u64;
                    match sender.send(&text) {
                        Ok(()) => {
                            app.websocket_view.stats.messages_sent += 1;
                            app.websocket_view.stats.bytes_sent += bytes;
                            app.websocket_view.last_sent_message = text.clone();
                            app.websocket_view.add_message(WsMessage::outgoing(text));
                            app.websocket_view.input.clear();
                        }
                        Err(e) => report_send_error(app, "send", &e),
                    }
                }
            }
            Task::none()
        }
        websocket_view::Message::SendBinary(hex) => {
            if hex.trim().is_empty() {
                return Task::none();
            }
            let sender = app.websocket_view.ws_sender.clone();
            if let Some(sender) = sender {
                let bytes = match parse_hex_input(&hex) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        app.toast_manager.error(e.to_string());
                        return Task::none();
                    }
                };
                let byte_len = bytes.len() as u64;
                let hex_display = format_hex(&bytes);
                match sender.send_binary(bytes) {
                    Ok(()) => {
                        app.websocket_view.stats.messages_sent += 1;
                        app.websocket_view.stats.bytes_sent += byte_len;
                        app.websocket_view
                            .add_message(WsMessage::outgoing_binary(hex_display));
                        app.websocket_view.hex_input.clear();
                    }
                    Err(e) => report_send_error(app, "send binary", &e),
                }
            }
            Task::none()
        }
        websocket_view::Message::SendPing => {
            let sender = app.websocket_view.ws_sender.clone();
            if let Some(sender) = sender {
                let ping_ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    .to_string();
                match sender.send_ping(ping_ts.as_bytes().to_vec()) {
                    Ok(()) => {
                        app.websocket_view.stats.messages_sent += 1;
                        app.websocket_view.stats.bytes_sent += ping_ts.len() as u64;
                        app.websocket_view
                            .add_message(WsMessage::outgoing_ping(ping_ts));
                    }
                    Err(e) => report_send_error(app, "send ping", &e),
                }
            }
            Task::none()
        }
        websocket_view::Message::SendClose(reason) => {
            let sender = app.websocket_view.ws_sender.clone();
            if let Some(sender) = sender {
                let close_reason = if reason.is_empty() {
                    "Goodbye".to_string()
                } else {
                    reason
                };
                match sender.send_close(&close_reason) {
                    Ok(()) => {
                        app.websocket_view
                            .add_message(WsMessage::outgoing_close(format!(
                                "Close sent: {close_reason}"
                            )));
                        // Do not tear the tasks down here: the read task will
                        // deliver the single `Disconnected` event once the
                        // close handshake completes. Aborting now would drop
                        // the queued close frame.
                        app.websocket_view.status = WsStatus::Disconnecting;
                    }
                    Err(e) => report_send_error(app, "send close", &e),
                }
            }
            Task::none()
        }
        websocket_view::Message::InputChanged(input) => {
            app.websocket_view.input = input;
            Task::none()
        }
        websocket_view::Message::CloseReasonChanged(reason) => {
            app.websocket_view.close_reason = reason;
            Task::none()
        }
        websocket_view::Message::HexInputChanged(hex) => {
            app.websocket_view.hex_input = hex;
            Task::none()
        }
        websocket_view::Message::ComposerModeSelected(mode) => {
            app.websocket_view.composer_mode = mode;
            Task::none()
        }
        websocket_view::Message::MessageTypeSelected(filter) => {
            app.websocket_view.message_type_filter = filter;
            Task::none()
        }
        websocket_view::Message::ToggleHeaders => {
            app.websocket_view.show_headers = !app.websocket_view.show_headers;
            Task::none()
        }
        websocket_view::Message::ToggleAutoReconnect => {
            app.websocket_view.auto_reconnect = !app.websocket_view.auto_reconnect;
            if app.websocket_view.auto_reconnect {
                log::info!("WebSocket auto-reconnect enabled");
            } else {
                log::info!("WebSocket auto-reconnect disabled");
            }
            Task::none()
        }
        websocket_view::Message::ReconnectDelayChanged(delay) => {
            if let Ok(d) = delay.parse::<u64>() {
                app.websocket_view.reconnect_delay_ms = d;
            }
            Task::none()
        }
        websocket_view::Message::MaxRetriesChanged(retries) => {
            if let Ok(r) = retries.parse::<u32>() {
                app.websocket_view.max_retries = r;
            }
            Task::none()
        }
        websocket_view::Message::SearchChanged(query) => {
            app.websocket_view.search_query = query;
            Task::none()
        }
        websocket_view::Message::SubprotocolChanged(sub) => {
            app.websocket_view.subprotocol = sub;
            Task::none()
        }
        websocket_view::Message::ClearMessages => {
            app.websocket_view.messages.clear();
            Task::none()
        }
        websocket_view::Message::ClearHistory => {
            app.websocket_view.messages.clear();
            Task::none()
        }
        websocket_view::Message::ConnectTimeoutChanged(timeout) => {
            if let Ok(t) = timeout.parse::<u64>() {
                app.websocket_view.config.connect_timeout_ms = t;
            }
            Task::none()
        }
        websocket_view::Message::PingIntervalChanged(interval) => {
            if let Ok(i) = interval.parse::<u64>() {
                app.websocket_view.config.ping_interval_ms = i;
            }
            Task::none()
        }
        websocket_view::Message::ToggleSkipVerify => {
            app.websocket_view.config.tls.skip_verify = !app.websocket_view.config.tls.skip_verify;
            Task::none()
        }
        websocket_view::Message::ToggleShowTls => {
            app.websocket_view.show_tls = !app.websocket_view.show_tls;
            Task::none()
        }
        websocket_view::Message::ToggleShowAdvanced => {
            app.websocket_view.show_advanced = !app.websocket_view.show_advanced;
            Task::none()
        }
        websocket_view::Message::ToggleMessageExpand(id, timestamp, direction) => {
            let key = (id, timestamp, direction);
            app.websocket_view.expanded_message =
                if app.websocket_view.expanded_message.as_ref() == Some(&key) {
                    None
                } else {
                    Some(key)
                };
            Task::none()
        }
        websocket_view::Message::CopyMessage(data) => {
            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                let _ = clipboard.set_text(data);
            }
            Task::none()
        }
        websocket_view::Message::ReSendMessage(data) => {
            let sender = app.websocket_view.ws_sender.clone();
            if let Some(sender) = sender {
                if !data.is_empty() && matches!(app.websocket_view.status, WsStatus::Connected) {
                    let bytes = data.len() as u64;
                    match sender.send(&data) {
                        Ok(()) => {
                            app.websocket_view.stats.messages_sent += 1;
                            app.websocket_view.stats.bytes_sent += bytes;
                            app.websocket_view.last_sent_message = data.clone();
                            app.websocket_view.add_message(WsMessage::outgoing(data));
                        }
                        Err(e) => report_send_error(app, "re-send", &e),
                    }
                }
            }
            Task::none()
        }
    }
}

fn handle_connect(app: &mut AstraioApp) -> Task<Message> {
    let url = app.websocket_view.url.clone();
    let headers = app.websocket_view.headers.clone();
    let subprotocol = if app.websocket_view.subprotocol.is_empty() {
        None
    } else {
        Some(app.websocket_view.subprotocol.clone())
    };
    let config = app.websocket_view.config.clone();

    if url.is_empty() {
        app.websocket_view.status = WsStatus::Error("URL is required".to_string());
        return Task::none();
    }

    app.websocket_view.status = WsStatus::Connecting;
    app.websocket_view.current_retries = 0;
    app.websocket_view.stats = WsStats::default();

    log::info!("Connecting to WebSocket: {url}");

    Task::perform(
        async move {
            let request = WsRequest {
                url,
                headers,
                subprotocol,
                config,
            };
            connect_ws(&request).await
        },
        |result| match result {
            Ok(conn) => Message::WsConnected(
                conn.sender,
                Arc::new(Mutex::new(Some(conn.receiver))),
                conn.shutdown_tx,
                Arc::new(Mutex::new(Some(conn.write_handle))),
                Arc::new(Mutex::new(Some(conn.read_handle))),
                Arc::new(Mutex::new(conn.ping_handle)),
            ),
            Err(e) => {
                log::error!("WebSocket connection failed: {e}");
                Message::WebSocketMsg(websocket_view::Message::Disconnected(e.to_string()))
            }
        },
    )
}

fn handle_disconnect(app: &mut AstraioApp) -> Task<Message> {
    log::info!("Disconnecting WebSocket");
    app.ws.shutdown();
    app.ws.reset();
    app.websocket_view.ws_sender = None;
    app.websocket_view.status = WsStatus::Disconnected;
    app.websocket_view.current_retries = 0;
    Task::none()
}

fn handle_disconnected(app: &mut AstraioApp, reason: String) -> Task<Message> {
    let user_closed = matches!(app.websocket_view.status, WsStatus::Disconnecting);
    let is_error = !reason.is_empty() && reason != "Connection closed";

    if !app.websocket_view.messages.is_empty() {
        let url = app.websocket_view.url.clone();
        let messages = app.websocket_view.messages.clone();
        let duration_ms = app
            .websocket_view
            .stats
            .connected_at
            .map(|t| t.elapsed().as_millis() as u64);

        let request_data = serde_json::to_string(&serde_json::json!({
            "url": url,
            "headers": app.websocket_view.headers,
            "subprotocol": app.websocket_view.subprotocol,
            "config": app.websocket_view.config,
        }))
        .ok()
        .map(|d| crate::persistence::redact::redact_json(&d));

        let response_data = serde_json::to_string(&messages)
            .ok()
            .map(|d| crate::persistence::redact::redact_json(&d));

        let connected = u16::from(app.websocket_view.status.is_connected() || user_closed);

        let redacted_url = crate::persistence::redact::redact_url(&url);
        match crate::services::history_service::save_raw(
            &app.db_conn,
            "WS",
            &url,
            Some(connected),
            duration_ms,
            request_data.as_deref(),
            response_data.as_deref(),
        ) {
            Ok(id) => {
                if let Err(e) = crate::services::history_service::trim(
                    &app.db_conn,
                    crate::persistence::database::DEFAULT_HISTORY_LIMIT,
                ) {
                    log::warn!("Failed to trim history: {e}");
                }
                // Append new entry in-memory instead of reloading 200 rows
                let new_entry = crate::persistence::database::RequestHistoryEntry {
                    id,
                    method: "WS".to_string(),
                    url: redacted_url,
                    status: Some(connected),
                    duration_ms,
                    timestamp: crate::utils::timestamp_seconds(),
                    request_data,
                    response_data,
                };
                app.history_view.push_entry(new_entry);
            }
            Err(e) => log::error!("Failed to save WebSocket history: {e}"),
        }
    }

    app.ws.shutdown();
    app.ws.reset();
    app.websocket_view.ws_sender = None;

    if user_closed {
        app.websocket_view.status = WsStatus::Disconnected;
        app.websocket_view.current_retries = 0;
        return Task::none();
    }

    if app.websocket_view.auto_reconnect
        && app.websocket_view.current_retries < app.websocket_view.max_retries
    {
        app.websocket_view.current_retries += 1;
        let delay = app.websocket_view.reconnect_delay_ms;
        let retries = app.websocket_view.current_retries;
        let max = app.websocket_view.max_retries;

        log::info!("Auto-reconnect {retries}/{max} in {delay}ms");

        app.websocket_view.status = WsStatus::Connecting;

        let url = app.websocket_view.url.clone();
        let headers = app.websocket_view.headers.clone();
        let subprotocol = if app.websocket_view.subprotocol.is_empty() {
            None
        } else {
            Some(app.websocket_view.subprotocol.clone())
        };
        let config = app.websocket_view.config.clone();

        return Task::perform(
            async move {
                tokio::time::sleep(tokio::time::Duration::from_millis(delay)).await;
                let request = WsRequest {
                    url,
                    headers,
                    subprotocol,
                    config,
                };
                connect_ws(&request).await
            },
            |result| match result {
                Ok(conn) => Message::WsConnected(
                    conn.sender,
                    Arc::new(Mutex::new(Some(conn.receiver))),
                    conn.shutdown_tx,
                    Arc::new(Mutex::new(Some(conn.write_handle))),
                    Arc::new(Mutex::new(Some(conn.read_handle))),
                    Arc::new(Mutex::new(conn.ping_handle)),
                ),
                Err(e) => {
                    log::error!("WebSocket reconnection failed: {e}");
                    Message::WebSocketMsg(websocket_view::Message::Disconnected(e.to_string()))
                }
            },
        );
    }

    if is_error {
        log::warn!("WebSocket disconnected: {reason}");
        app.websocket_view.status = WsStatus::Error(reason);
    } else {
        app.websocket_view.status = WsStatus::Disconnected;
    }

    Task::none()
}

pub fn handle_ws_event(
    app: &mut AstraioApp,
    event: crate::protocols::websocket::WsEvent,
) -> Task<Message> {
    match event {
        crate::protocols::websocket::WsEvent::Dropped(count) => {
            app.websocket_view.dropped_events =
                app.websocket_view.dropped_events.saturating_add(count);
            Task::none()
        }
        crate::protocols::websocket::WsEvent::Message(msg) => {
            if msg.direction == "<" {
                app.websocket_view.stats.messages_received += 1;
                app.websocket_view.stats.bytes_received += msg.payload_len();
            }
            app.websocket_view.add_message(msg);
            Task::none()
        }
        crate::protocols::websocket::WsEvent::Disconnected(reason) => {
            handle_disconnected(app, reason)
        }
    }
}

pub fn handle_ws_connected(
    app: &mut AstraioApp,
    sender: crate::protocols::websocket::WsSender,
    receiver: Arc<Mutex<Option<tokio::sync::mpsc::Receiver<crate::protocols::websocket::WsEvent>>>>,
    shutdown_tx: Option<tokio::sync::mpsc::UnboundedSender<()>>,
    write_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    read_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    ping_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
) {
    app.ws.abort_handles();
    app.ws.connection_id = app.ws.connection_id.wrapping_add(1);

    app.ws.sender = Some(sender.clone());
    app.websocket_view.ws_sender = Some(sender);
    app.ws.receiver = Some(receiver);
    app.ws.shutdown = shutdown_tx;
    app.ws.write_handle = Some(write_handle);
    app.ws.read_handle = Some(read_handle);
    app.ws.ping_handle = Some(ping_handle);
    app.websocket_view.status = WsStatus::Connected;
    app.websocket_view.current_retries = 0;
    app.websocket_view.stats.connected_at = Some(std::time::Instant::now());
    log::info!("WebSocket connection established");
}
