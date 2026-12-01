use crate::protocols::websocket::{WsMessage, WsMessageType, WsSender, WsStats, WsStatus};

use crate::ui::theme;
use iced::{
    widget::{
        button, column, container, pick_list, row, rule, scrollable, text, text_input, toggler,
        tooltip, Space,
    },
    Alignment, Element, Length,
};
use iced_fonts::lucide;

#[derive(Debug, Clone)]
#[allow(dead_code)]
#[allow(clippy::enum_variant_names)]
pub enum Message {
    UrlChanged(String),
    HeaderKeyChanged(String),
    HeaderValueChanged(String),
    AddHeader,
    RemoveHeader(usize),
    Connect,
    Disconnect,
    Disconnected(String),
    SendMessage(String),
    SendBinary(String),
    SendPing,
    SendClose(String),
    InputChanged(String),
    HexInputChanged(String),
    CloseReasonChanged(String),
    MessageTypeSelected(MessageTypeFilter),
    ComposerModeSelected(ComposerMode),
    ToggleHeaders,
    ToggleAutoReconnect,
    ReconnectDelayChanged(String),
    MaxRetriesChanged(String),
    SearchChanged(String),
    SubprotocolChanged(String),
    ClearMessages,
    ClearHistory,
    ConnectTimeoutChanged(String),
    PingIntervalChanged(String),
    ToggleSkipVerify,
    ToggleShowTls,
    ToggleShowAdvanced,
    ToggleMessageExpand(u64, String, String),
    CopyMessage(String),
    ReSendMessage(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageTypeFilter {
    All,
    Text,
    Binary,
    Ping,
    Pong,
    Close,
}

impl MessageTypeFilter {
    const ALL: [Self; 6] = [
        Self::All,
        Self::Text,
        Self::Binary,
        Self::Ping,
        Self::Pong,
        Self::Close,
    ];

    fn matches(self, kind: &WsMessageType) -> bool {
        matches!(
            (self, kind),
            (Self::All, _)
                | (Self::Text, WsMessageType::Text)
                | (Self::Binary, WsMessageType::Binary)
                | (Self::Ping, WsMessageType::Ping)
                | (Self::Pong, WsMessageType::Pong)
                | (Self::Close, WsMessageType::Close)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerMode {
    Text,
    Binary,
    Close,
}

impl ComposerMode {
    const ALL: [Self; 3] = [Self::Text, Self::Binary, Self::Close];
}

impl std::fmt::Display for ComposerMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Text => "Text",
            Self::Binary => "Binary",
            Self::Close => "Close",
        })
    }
}

impl std::fmt::Display for MessageTypeFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MessageTypeFilter::All => write!(f, "All types"),
            MessageTypeFilter::Text => write!(f, "Text"),
            MessageTypeFilter::Binary => write!(f, "Binary"),
            MessageTypeFilter::Ping => write!(f, "Ping"),
            MessageTypeFilter::Pong => write!(f, "Pong"),
            MessageTypeFilter::Close => write!(f, "Close"),
        }
    }
}

#[derive(Debug)]
pub struct WebSocketView {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub header_key: String,
    pub header_value: String,
    pub status: WsStatus,
    pub messages: Vec<WsMessage>,
    pub input: String,
    pub hex_input: String,
    pub close_reason: String,
    pub message_type_filter: MessageTypeFilter,
    pub composer_mode: ComposerMode,
    pub show_headers: bool,
    pub auto_reconnect: bool,
    pub reconnect_delay_ms: u64,
    pub max_retries: u32,
    pub current_retries: u32,
    pub ws_sender: Option<WsSender>,
    pub search_query: String,
    pub subprotocol: String,
    pub config: crate::protocols::websocket::WsConfig,
    pub stats: WsStats,
    pub show_tls: bool,
    pub show_advanced: bool,
    pub max_messages: usize,
    pub dropped_events: u64,
    pub expanded_message: Option<(u64, String, String)>,
    pub last_sent_message: String,
}

impl Clone for WebSocketView {
    fn clone(&self) -> Self {
        Self {
            url: self.url.clone(),
            headers: self.headers.clone(),
            header_key: self.header_key.clone(),
            header_value: self.header_value.clone(),
            status: self.status.clone(),
            messages: self.messages.clone(),
            input: self.input.clone(),
            hex_input: self.hex_input.clone(),
            close_reason: self.close_reason.clone(),
            message_type_filter: self.message_type_filter,
            composer_mode: self.composer_mode,
            show_headers: self.show_headers,
            auto_reconnect: self.auto_reconnect,
            reconnect_delay_ms: self.reconnect_delay_ms,
            max_retries: self.max_retries,
            current_retries: self.current_retries,
            ws_sender: self.ws_sender.clone(),
            search_query: self.search_query.clone(),
            subprotocol: self.subprotocol.clone(),
            config: self.config.clone(),
            stats: self.stats.clone(),
            show_tls: self.show_tls,
            show_advanced: self.show_advanced,
            max_messages: self.max_messages,
            dropped_events: self.dropped_events,
            expanded_message: self.expanded_message.clone(),
            last_sent_message: self.last_sent_message.clone(),
        }
    }
}

impl Default for WebSocketView {
    fn default() -> Self {
        Self {
            url: String::new(),
            headers: Vec::new(),
            header_key: String::new(),
            header_value: String::new(),
            status: WsStatus::Disconnected,
            messages: Vec::new(),
            input: String::new(),
            hex_input: String::new(),
            close_reason: String::new(),
            message_type_filter: MessageTypeFilter::All,
            composer_mode: ComposerMode::Text,
            show_headers: false,
            auto_reconnect: false,
            reconnect_delay_ms: 3000,
            max_retries: 5,
            current_retries: 0,
            ws_sender: None,
            search_query: String::new(),
            subprotocol: String::new(),
            config: crate::protocols::websocket::WsConfig::default(),
            stats: WsStats::default(),
            show_tls: false,
            show_advanced: false,
            max_messages: 1000,
            dropped_events: 0,
            expanded_message: None,
            last_sent_message: String::new(),
        }
    }
}

impl WebSocketView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_message(&mut self, msg: WsMessage) {
        self.messages.push(msg);
        if self.messages.len() > self.max_messages {
            let excess = self.messages.len() - self.max_messages;
            self.messages.drain(..excess);
        }
    }

    pub fn view(&self, height: f32) -> Element<'_, Message> {
        let (status, connect_label, connect_message) = match &self.status {
            WsStatus::Disconnected => ("Disconnected", "Connect", Some(Message::Connect)),
            WsStatus::Connecting => ("Connecting…", "Connecting…", None),
            WsStatus::Disconnecting => (
                "Disconnecting…",
                "Disconnect now",
                Some(Message::Disconnect),
            ),
            WsStatus::Connected => ("Connected", "Disconnect", Some(Message::Disconnect)),
            WsStatus::Error(_) => ("Connection error", "Reconnect", Some(Message::Connect)),
        };
        let connect_message = connect_message
            .filter(|message| !matches!(message, Message::Connect) || !self.url.trim().is_empty());
        let endpoint = row![
            text_input("wss://echo.websocket.org", &self.url)
                .on_input(Message::UrlChanged)
                .on_submit_maybe(
                    connect_message
                        .clone()
                        .filter(|m| matches!(m, Message::Connect))
                )
                .font(iced::Font::MONOSPACE)
                .size(13)
                .padding([8, 10])
                .style(theme::field),
            button(
                row![lucide::plug().size(14), text(connect_label).size(13)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .style(if matches!(self.status, WsStatus::Connected) {
                theme::secondary_button
            } else {
                theme::action_button
            })
            .on_press_maybe(connect_message),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut controls = row![
            container(
                row![lucide::circle().size(10), text(status).size(12)]
                    .spacing(5)
                    .align_y(Alignment::Center),
            )
            .padding([5, 8])
            .style(|theme| {
                let c = theme::palette(theme);
                let (foreground, background) = match self.status {
                    WsStatus::Connected => (c.status_color(200), c.status_badge_bg(200)),
                    WsStatus::Connecting | WsStatus::Disconnecting => {
                        (c.status_color(400), c.status_badge_bg(400))
                    }
                    WsStatus::Error(_) => (c.status_color(500), c.status_badge_bg(500)),
                    WsStatus::Disconnected => (c.text_secondary, c.bg_light),
                };
                container::Style::default()
                    .background(background)
                    .color(foreground)
                    .border(iced::Border::default().rounded(6))
            }),
            button(text(format!("Headers ({})", self.headers.len())).size(12))
                .style(theme::selectable_button(self.show_headers))
                .padding([6, 9])
                .on_press(Message::ToggleHeaders),
            button(text("Connection options").size(12))
                .style(theme::selectable_button(self.show_advanced))
                .padding([6, 9])
                .on_press(Message::ToggleShowAdvanced),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if self.current_retries > 0 && self.auto_reconnect {
            controls = controls.push(
                text(format!(
                    "Retry {}/{}",
                    self.current_retries, self.max_retries
                ))
                .size(11)
                .style(theme::muted_text),
            );
        }

        let mut connection = column![endpoint, controls].spacing(8);
        if self.url.starts_with("ws://") {
            connection = connection.push(theme::notice(
                "Plaintext WebSocket. Use wss:// for an encrypted connection.",
            ));
        }
        if let WsStatus::Error(error) = &self.status {
            connection = connection.push(
                text(error)
                    .size(12)
                    .style(|theme| text::Style {
                        color: Some(theme::palette(theme).status_color(500)),
                    })
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            );
        }
        let connection = container(
            scrollable(connection)
                .height(Length::Shrink)
                .direction(theme::panel_scrollbar()),
        )
        .max_height(148)
        .width(Length::Fill);

        let options: Element<'_, Message> = if self.show_headers || self.show_advanced {
            let mut content = column![].spacing(10);
            if self.show_advanced {
                content = content.push(self.connection_options());
            }
            if self.show_headers {
                content = content.push(self.handshake_headers());
            }
            container(
                scrollable(content.padding(10))
                    .height(Length::Shrink)
                    .direction(theme::panel_scrollbar()),
            )
            .max_height((height - 310.0).clamp(102.0, 280.0))
            .width(Length::Fill)
            .style(theme::card)
            .into()
        } else {
            Space::new().into()
        };

        column![connection, options, self.transcript(), self.composer()]
            .padding(12)
            .spacing(8)
            .height(Length::Fill)
            .into()
    }

    fn connection_options(&self) -> Element<'_, Message> {
        let number_field = |label: &'static str, value: String, on_input: fn(String) -> Message| {
            column![
                text(label).size(11).style(theme::muted_text),
                text_input(label, &value)
                    .on_input(on_input)
                    .padding([6, 8])
                    .size(12)
                    .style(theme::field),
            ]
            .spacing(4)
            .width(130)
        };
        let subprotocol = column![
            text("Subprotocol").size(11).style(theme::muted_text),
            text_input("Optional", &self.subprotocol)
                .on_input(Message::SubprotocolChanged)
                .padding([6, 8])
                .size(12)
                .style(theme::field),
        ]
        .spacing(4)
        .width(130);

        let mut fields = row![
            subprotocol,
            number_field(
                "Connect timeout (ms)",
                self.config.connect_timeout_ms.to_string(),
                Message::ConnectTimeoutChanged
            ),
            number_field(
                "Ping interval (ms)",
                self.config.ping_interval_ms.to_string(),
                Message::PingIntervalChanged
            ),
        ]
        .spacing(8)
        .width(Length::Fill);
        if self.auto_reconnect {
            fields = fields
                .push(number_field(
                    "Retry delay (ms)",
                    self.reconnect_delay_ms.to_string(),
                    Message::ReconnectDelayChanged,
                ))
                .push(number_field(
                    "Max retries",
                    self.max_retries.to_string(),
                    Message::MaxRetriesChanged,
                ));
        }

        let mut options = column![
            row![
                toggler(self.auto_reconnect)
                    .label("Auto-reconnect")
                    .style(theme::toggle)
                    .text_size(12)
                    .on_toggle(|_| Message::ToggleAutoReconnect),
                button(text("TLS").size(12))
                    .style(theme::selectable_button(self.show_tls))
                    .padding([6, 9])
                    .on_press(Message::ToggleShowTls),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            fields.wrap(),
        ]
        .spacing(8);
        if self.show_tls {
            options = options.push(
                toggler(self.config.tls.skip_verify)
                    .label("Skip certificate verification")
                    .style(theme::toggle)
                    .text_size(12)
                    .on_toggle(|_| Message::ToggleSkipVerify),
            );
            if self.config.tls.skip_verify {
                options = options.push(theme::notice("Certificate verification is disabled."));
            }
        }
        options.into()
    }

    fn handshake_headers(&self) -> Element<'_, Message> {
        let mut entries = column![text("Handshake headers")
            .size(13)
            .font(theme::heading_font())]
        .spacing(6);
        for (index, (name, value)) in self.headers.iter().enumerate() {
            let value = if crate::persistence::redact::is_sensitive_header_name(name) {
                "••••••"
            } else {
                value
            };
            entries = entries.push(
                row![
                    text(format!("{name}: {value}"))
                        .font(iced::Font::MONOSPACE)
                        .size(12)
                        .width(Length::Fill)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                    button(lucide::x().size(13))
                        .padding(6)
                        .style(theme::secondary_button)
                        .on_press(Message::RemoveHeader(index)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let add = (!self.header_key.trim().is_empty()).then_some(Message::AddHeader);
        entries
            .push(
                row![
                    text_input("Name", &self.header_key)
                        .on_input(Message::HeaderKeyChanged)
                        .on_submit_maybe(add.clone())
                        .size(12)
                        .padding([6, 8])
                        .style(theme::field),
                    text_input("Value", &self.header_value)
                        .on_input(Message::HeaderValueChanged)
                        .on_submit_maybe(add.clone())
                        .secure(crate::persistence::redact::is_sensitive_header_name(
                            &self.header_key
                        ))
                        .size(12)
                        .padding([6, 8])
                        .style(theme::field),
                    button(text("Add").size(12))
                        .style(theme::secondary_button)
                        .on_press_maybe(add),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .into()
    }

    fn transcript(&self) -> Element<'_, Message> {
        let query = self.search_query.trim().to_lowercase();
        let matches = self.messages.iter().filter(|message| {
            self.message_type_filter.matches(&message.message_type)
                && (query.is_empty()
                    || message.data.to_lowercase().contains(&query)
                    || message.direction.contains(&query))
        });
        const MAX_RENDERED_MESSAGES: usize = 200;
        let count = matches.clone().count();
        let total = self.messages.len();
        let count_label = if count == total {
            count.to_string()
        } else {
            format!("{count}/{total}")
        };
        let heading = row![
            text("Messages").size(13).font(theme::heading_font()),
            text(count_label).size(12).style(theme::muted_text),
            Space::new().width(Length::Fill),
            button(text("Clear").size(12))
                .style(theme::secondary_button)
                .on_press_maybe((total > 0).then_some(Message::ClearMessages)),
        ]
        .spacing(7)
        .align_y(Alignment::Center);

        let filters = row![
            text_input("Search messages", &self.search_query)
                .on_input(Message::SearchChanged)
                .size(13)
                .padding([6, 8])
                .style(theme::field),
            pick_list(
                &MessageTypeFilter::ALL[..],
                Some(self.message_type_filter),
                Message::MessageTypeSelected,
            )
            .text_size(12)
            .padding([6, 8])
            .width(100)
            .style(theme::picker),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let messages: Element<'_, Message> = if count == 0 {
            let (title, detail) = if total > 0 {
                (
                    "No matching messages",
                    "Change the search or the frame type.",
                )
            } else if matches!(self.status, WsStatus::Connected) {
                ("No messages yet", "Send a frame to start the conversation.")
            } else {
                (
                    "No messages yet",
                    "Connect to a WebSocket endpoint to see frames here.",
                )
            };
            theme::empty_state(lucide::inbox().size(22), title, detail)
        } else {
            let mut entries = column![].spacing(4);
            let skipped = count.saturating_sub(MAX_RENDERED_MESSAGES);
            if skipped > 0 {
                entries = entries.push(
                    text(format!(
                        "Showing the latest {MAX_RENDERED_MESSAGES} of {count} matches"
                    ))
                    .size(11)
                    .style(theme::muted_text),
                );
            }
            for message in matches.skip(skipped) {
                entries = entries.push(self.message_row(message));
            }
            scrollable(entries)
                .height(Length::Fill)
                .direction(theme::panel_scrollbar())
                .into()
        };

        let mut title = column![heading, filters].spacing(7);
        if matches!(self.status, WsStatus::Connected) || self.dropped_events > 0 {
            let stats = &self.stats;
            let mut summary = row![].spacing(10).width(Length::Fill);
            if matches!(self.status, WsStatus::Connected) {
                for label in [
                    stats.format_duration(),
                    format!(
                        "Sent {} · {}",
                        stats.messages_sent,
                        WsStats::format_bytes(stats.bytes_sent)
                    ),
                    format!(
                        "Received {} · {}",
                        stats.messages_received,
                        WsStats::format_bytes(stats.bytes_received)
                    ),
                ] {
                    summary = summary.push(text(label).size(11).style(theme::muted_text));
                }
            }
            if self.dropped_events > 0 {
                summary = summary.push(
                    text(format!("Dropped {}", self.dropped_events))
                        .size(11)
                        .style(|theme| text::Style {
                            color: Some(theme::palette(theme).status_color(400)),
                        }),
                );
            }
            title = title.push(summary.wrap());
        }

        container(
            column![
                container(title).width(Length::Fill).padding(9),
                rule::horizontal(1).style(theme::divider),
                container(messages)
                    .padding([4, 8])
                    .height(Length::Fill)
                    .width(Length::Fill),
            ]
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card)
        .into()
    }

    fn message_row<'a>(&self, message: &'a WsMessage) -> Element<'a, Message> {
        let outgoing = message.direction == ">";
        let kind = match message.message_type {
            WsMessageType::Text => "Text",
            WsMessageType::Binary => "Binary",
            WsMessageType::Ping => "Ping",
            WsMessageType::Pong => "Pong",
            WsMessageType::Close => "Close",
        };
        let expanded = self
            .expanded_message
            .as_ref()
            .is_some_and(|(id, time, direction)| {
                *id == message.id && *time == message.timestamp && *direction == message.direction
            });
        let preview = if expanded {
            message.formatted_data()
        } else {
            let mut preview: String = message
                .data
                .chars()
                .take(140)
                .map(|ch| match ch {
                    '\n' | '\r' | '\t' => ' ',
                    _ => ch,
                })
                .collect();
            if message.data.chars().nth(140).is_some() {
                preview.push('…');
            }
            preview
        };
        let time = message
            .timestamp
            .parse::<i64>()
            .ok()
            .and_then(chrono::DateTime::from_timestamp_secs)
            .map(|time| {
                time.with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string()
            });
        let metadata = row![
            if expanded {
                lucide::chevron_down().size(12)
            } else {
                lucide::chevron_right().size(12)
            },
            text(if outgoing { "Sent" } else { "Received" })
                .size(11)
                .style(move |theme| text::Style {
                    color: Some(theme::palette(theme).status_color(if outgoing {
                        300
                    } else {
                        200
                    })),
                }),
            text(kind).size(11).font(theme::heading_font()),
            text(time.unwrap_or_else(|| message.timestamp.clone()))
                .size(11)
                .style(theme::muted_text),
            text(WsStats::format_bytes(message.payload_len()))
                .size(11)
                .style(theme::muted_text),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .wrap();
        let mut actions = row![tooltip(
            button(lucide::copy().size(13))
                .padding(6)
                .style(theme::secondary_button)
                .on_press(Message::CopyMessage(message.data.clone())),
            text("Copy payload").size(12),
            tooltip::Position::Bottom,
        )
        .style(theme::card)]
        .spacing(4);
        if outgoing
            && message.message_type == WsMessageType::Text
            && matches!(self.status, WsStatus::Connected)
        {
            actions = actions.push(
                tooltip(
                    button(lucide::repeat().size(13))
                        .padding(6)
                        .style(theme::secondary_button)
                        .on_press(Message::ReSendMessage(message.data.clone())),
                    text("Resend text").size(12),
                    tooltip::Position::Bottom,
                )
                .style(theme::card),
            );
        }

        row![
            button(
                column![
                    metadata,
                    text(preview)
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                ]
                .spacing(4)
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(theme::selectable_button(expanded))
            .on_press(Message::ToggleMessageExpand(
                message.id,
                message.timestamp.clone(),
                message.direction.clone()
            )),
            actions,
        ]
        .spacing(4)
        .align_y(Alignment::Start)
        .into()
    }

    fn composer(&self) -> Element<'_, Message> {
        let connected = matches!(self.status, WsStatus::Connected) && self.ws_sender.is_some();
        let (placeholder, input, on_input, send, label): (_, _, fn(String) -> Message, _, _) =
            match self.composer_mode {
                ComposerMode::Text => (
                    "Message",
                    &self.input,
                    Message::InputChanged,
                    (connected && !self.input.is_empty())
                        .then(|| Message::SendMessage(self.input.clone())),
                    "Send",
                ),
                ComposerMode::Binary => (
                    "Hex bytes (e.g. 48 65 6c 6c 6f)",
                    &self.hex_input,
                    Message::HexInputChanged,
                    (connected && !self.hex_input.trim().is_empty())
                        .then(|| Message::SendBinary(self.hex_input.clone())),
                    "Send",
                ),
                ComposerMode::Close => (
                    "Close reason (optional)",
                    &self.close_reason,
                    Message::CloseReasonChanged,
                    connected.then(|| Message::SendClose(self.close_reason.clone())),
                    "Close",
                ),
            };

        container(
            row![
                pick_list(
                    &ComposerMode::ALL[..],
                    Some(self.composer_mode),
                    Message::ComposerModeSelected
                )
                .text_size(12)
                .width(86)
                .padding([7, 8])
                .style(theme::picker),
                text_input(placeholder, input)
                    .on_input(on_input)
                    .on_submit_maybe(send.clone())
                    .font(iced::Font::MONOSPACE)
                    .size(13)
                    .padding([7, 8])
                    .style(theme::field),
                button(text("Ping").size(13))
                    .padding([7, 10])
                    .style(theme::secondary_button)
                    .on_press_maybe(connected.then_some(Message::SendPing)),
                button(
                    row![lucide::send().size(13), text(label).size(13)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .padding([7, 11])
                .style(theme::action_button)
                .on_press_maybe(send),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(8)
        .style(theme::card)
        .into()
    }
}
