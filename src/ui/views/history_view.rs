use crate::persistence::database::{RequestHistoryEntry, RequestHistorySummary};
use crate::ui::theme::{self, ThemePalette};
use iced::{
    widget::{button, column, container, row, scrollable, text, text_input},
    Alignment, Element, Length, Padding, Renderer, Theme,
};
use iced_aw::ContextMenu;
use iced_fonts::lucide;

#[derive(Debug, Clone)]
pub enum Message {
    ResendEntry(i32),
    RequestDeleteEntry(i32),
    ConfirmDeleteEntry(i32),
    CancelDeleteEntry,
    RequestClearHistory,
    ConfirmClearHistory,
    CancelClearHistory,
    SearchChanged(String),
    FilterMethod(String),
    ExportHistory,
    ViewResponse(i32),
    CloseResponse,
}

#[derive(Debug, Default)]
pub struct HistoryView {
    /// Only metadata is kept in memory; full payloads are fetched on demand.
    pub entries: Vec<RequestHistorySummary>,
    pub selected_index: Option<usize>,
    pub search_query: String,
    pub filter_method: String,
    pub viewing_response: Option<RequestHistoryEntry>,
    /// Parsed copy of `viewing_response.response_data`, computed once when the
    /// panel opens instead of re-parsing up to 50 KB of JSON every frame.
    viewing_response_parsed: Option<crate::http_client::response::HttpResponse>,
    pub pending_delete_entry: Option<i32>,
    pub pending_clear_history: bool,
}

impl Clone for HistoryView {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            selected_index: self.selected_index,
            search_query: self.search_query.clone(),
            filter_method: self.filter_method.clone(),
            viewing_response: self.viewing_response.clone(),
            viewing_response_parsed: self.viewing_response_parsed.clone(),
            pending_delete_entry: self.pending_delete_entry,
            pending_clear_history: self.pending_clear_history,
        }
    }
}

impl HistoryView {
    /// Replaces the entry list with lightweight summaries.
    pub fn set_entries(&mut self, entries: Vec<RequestHistorySummary>) {
        self.entries = entries;
    }

    /// Inserts a new entry at the top (most recent first), trimming to 200.
    pub fn push_entry(&mut self, entry: RequestHistoryEntry) {
        let data = entry.request_data.as_deref().unwrap_or_default();
        self.entries.insert(
            0,
            RequestHistorySummary {
                id: entry.id,
                method: entry.method,
                url: entry.url,
                status: entry.status,
                duration_ms: entry.duration_ms,
                timestamp: entry.timestamp,
                has_body: data.contains("\"body\":"),
                has_auth: data.contains("\"auth_type\":"),
            },
        );
        if self.entries.len() > 200 {
            self.entries.pop();
        }
    }

    /// Shows a full entry in the response/details panel.
    pub fn show_response(&mut self, entry: Option<RequestHistoryEntry>) {
        self.viewing_response_parsed = entry.as_ref().and_then(|entry| {
            entry.response_data.as_ref().and_then(|data| {
                serde_json::from_str::<crate::http_client::response::HttpResponse>(data).ok()
            })
        });
        self.viewing_response = entry;
    }
}

impl HistoryView {
    pub fn new() -> Self {
        Self::default()
    }

    fn filtered_entries(&self) -> Vec<&RequestHistorySummary> {
        // The database already applied both the FTS query and the method
        // filter. Filtering again here would scan payloads that are no longer
        // in memory and drop body-only matches.
        self.entries.iter().collect()
    }

    pub fn update(&mut self, message: Message) -> Option<i32> {
        match message {
            Message::ResendEntry(entry_id) => Some(entry_id),
            Message::RequestDeleteEntry(entry_id) => {
                self.pending_delete_entry = Some(entry_id);
                None
            }
            Message::ConfirmDeleteEntry(entry_id) => {
                self.pending_delete_entry = None;
                self.entries.retain(|e| e.id != entry_id);
                self.selected_index = None;
                if self
                    .viewing_response
                    .as_ref()
                    .map(|e| e.id == entry_id)
                    .unwrap_or(false)
                {
                    self.viewing_response = None;
                    self.viewing_response_parsed = None;
                }
                None
            }
            Message::CancelDeleteEntry => {
                self.pending_delete_entry = None;
                None
            }
            Message::RequestClearHistory => {
                self.pending_clear_history = true;
                None
            }
            Message::ConfirmClearHistory => {
                self.pending_clear_history = false;
                self.entries.clear();
                self.selected_index = None;
                self.search_query.clear();
                self.filter_method.clear();
                self.viewing_response = None;
                self.viewing_response_parsed = None;
                None
            }
            Message::CancelClearHistory => {
                self.pending_clear_history = false;
                None
            }
            Message::SearchChanged(query) => {
                self.search_query = query;
                None
            }
            Message::FilterMethod(method) => {
                if self.filter_method == method {
                    self.filter_method.clear();
                } else {
                    self.filter_method = method;
                }
                None
            }
            Message::ExportHistory => None,
            // The handler fetches the full row and calls `show_response`.
            Message::ViewResponse(_) => None,
            Message::CloseResponse => {
                self.viewing_response = None;
                self.viewing_response_parsed = None;
                None
            }
        }
    }

    fn build_response_panel<'a>(
        entry: &'a RequestHistoryEntry,
        parsed: Option<&'a crate::http_client::response::HttpResponse>,
        c: ThemePalette,
    ) -> Element<'a, Message, Theme, Renderer> {
        let status_color = c.status_color(entry.status.unwrap_or(0));
        let status_text = match entry.status {
            Some(s) => format!("{} {}", s, theme::status_label(s)),
            None => "N/A".to_string(),
        };
        let duration_text = match entry.duration_ms {
            Some(d) => format!("{}ms", d),
            None => "N/A".to_string(),
        };

        let close_btn = button(row![lucide::x().size(12), text(" Close").size(11)].spacing(2))
            .padding(Padding::from([4, 10]))
            .style(move |_theme, _status| button::Style {
                background: Some(iced::Background::Color(c.bg_light)),
                text_color: c.text_secondary,
                border: iced::Border::default().rounded(4).color(c.border).width(1),
                ..button::Style::default()
            })
            .on_press(Message::CloseResponse);

        let header = row![
            text("Response Details").size(14).color(status_color),
            text(format!("  {}  ", status_text))
                .size(12)
                .color(c.text_secondary),
            text(duration_text).size(11).color(c.text_muted),
            close_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut response_content = column![header].spacing(8);

        if let Some(resp) = parsed {
            let headers = resp.headers.clone();
            let body = resp.body.clone();
            let size = resp.size;

            if !headers.is_empty() {
                let mut headers_col = column![].spacing(3);
                for (k, v) in headers {
                    headers_col = headers_col.push(
                        row![
                            text(k.to_string())
                                .size(11)
                                .color(c.accent)
                                .font(iced::Font {
                                    weight: iced::font::Weight::Medium,
                                    ..iced::font::Font::default()
                                }),
                            text(": ").size(11).color(c.text_muted),
                            text(v).size(11).color(c.text_primary),
                        ]
                        .spacing(0),
                    );
                }
                response_content = response_content
                    .push(text("Headers").size(12).color(c.text_secondary))
                    .push(
                        container(scrollable(headers_col).height(Length::Fixed(140.0)))
                            .padding(8)
                            .style(move |_theme: &Theme| iced::widget::container::Style {
                                background: Some(iced::Background::Color(c.bg_dark)),
                                border: iced::Border::default().rounded(6).color(c.border).width(1),
                                ..iced::widget::container::Style::default()
                            }),
                    );
            }

            let body_display: String = body.chars().take(2000).collect();
            let body_truncated = if body.len() > 2000 {
                format!("{}...", body_display)
            } else {
                body_display
            };
            let size_label = if size > 1024 {
                format!("{:.1} KB", size as f64 / 1024.0)
            } else {
                format!("{} B", size)
            };
            response_content = response_content
                .push(
                    text(format!("Body ({})", size_label))
                        .size(12)
                        .color(c.text_secondary),
                )
                .push(
                    container(scrollable(
                        text(body_truncated)
                            .size(11)
                            .font(iced::Font::MONOSPACE)
                            .color(c.text_primary),
                    ))
                    .height(Length::Fixed(200.0))
                    .padding(8)
                    .style(move |_theme: &Theme| {
                        iced::widget::container::Style {
                            background: Some(iced::Background::Color(c.bg_dark)),
                            border: iced::Border::default().rounded(6).color(c.border).width(1),
                            ..iced::widget::container::Style::default()
                        }
                    }),
                );
        } else if let Some(response_data) = &entry.response_data {
            response_content = response_content
                .push(text("Response data (raw)").size(12).color(c.text_secondary))
                .push(
                    container(scrollable(
                        text(response_data).size(11).font(iced::Font::MONOSPACE),
                    ))
                    .height(Length::Fixed(200.0))
                    .padding(8)
                    .style(move |_theme: &Theme| {
                        iced::widget::container::Style {
                            background: Some(iced::Background::Color(c.bg_dark)),
                            border: iced::Border::default().rounded(6).color(c.border).width(1),
                            ..iced::widget::container::Style::default()
                        }
                    }),
                );
        } else {
            response_content =
                response_content.push(text("No response data stored").size(12).color(c.text_muted));
        }

        container(response_content)
            .padding(12)
            .style(move |_theme: &Theme| iced::widget::container::Style {
                background: Some(iced::Background::Color(c.bg_medium)),
                border: iced::Border::default().rounded(8).color(c.border).width(1),
                ..iced::widget::container::Style::default()
            })
            .width(Length::Fill)
            .into()
    }

    pub fn view(&self, theme: &Theme) -> Element<'_, Message, Theme, Renderer> {
        let c = theme::palette(theme);

        // ── Clear button with confirmation ──
        let clear_button: Element<'_, Message, Theme, Renderer> = if self.pending_clear_history {
            row![
                text("Clear all?").size(12).color(c.error),
                button(row![lucide::check().size(11), text(" Yes").size(11)].spacing(2),)
                    .padding(Padding::from([3, 8]))
                    .style(move |_theme, _status| button::Style {
                        background: Some(iced::Background::Color(c.error_dim)),
                        text_color: c.error,
                        border: iced::Border::default().rounded(4).color(c.error).width(1),
                        ..button::Style::default()
                    })
                    .on_press(Message::ConfirmClearHistory),
                button(row![lucide::x().size(11), text(" No").size(11)].spacing(2),)
                    .padding(Padding::from([3, 8]))
                    .style(move |_theme, _status| button::Style {
                        background: Some(iced::Background::Color(c.bg_light)),
                        text_color: c.text_secondary,
                        border: iced::Border::default().rounded(4).color(c.border).width(1),
                        ..button::Style::default()
                    })
                    .on_press(Message::CancelClearHistory),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        } else {
            button(row![lucide::trash().size(13), text(" Clear").size(12)].spacing(4))
                .padding(Padding::from([5, 10]))
                .style(move |_theme, _status| button::Style {
                    background: Some(iced::Background::Color(c.bg_light)),
                    text_color: if self.entries.is_empty() {
                        c.text_dim
                    } else {
                        c.text_secondary
                    },
                    border: iced::Border::default().rounded(4).color(c.border).width(1),
                    ..button::Style::default()
                })
                .on_press_maybe(if self.entries.is_empty() {
                    None
                } else {
                    Some(Message::RequestClearHistory)
                })
                .into()
        };

        let export_button: Element<'_, Message, Theme, Renderer> =
            button(row![lucide::download().size(13), text(" Export").size(12)].spacing(4))
                .padding(Padding::from([5, 10]))
                .style(move |_theme, _status| button::Style {
                    background: Some(iced::Background::Color(c.bg_light)),
                    text_color: if self.entries.is_empty() {
                        c.text_dim
                    } else {
                        c.text_secondary
                    },
                    border: iced::Border::default().rounded(4).color(c.border).width(1),
                    ..button::Style::default()
                })
                .on_press_maybe(if self.entries.is_empty() {
                    None
                } else {
                    Some(Message::ExportHistory)
                })
                .into();

        // ── Header ──
        let header = row![
            text("History").size(16).color(c.text_primary),
            clear_button,
            export_button,
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        // ── Search input ──
        let search_input = text_input("  Search by URL, method, body...", &self.search_query)
            .on_input(Message::SearchChanged)
            .padding(Padding::from([8, 10]))
            .width(Length::Fill)
            .style(
                move |_theme: &Theme, status: iced::widget::text_input::Status| {
                    let border_color = match status {
                        iced::widget::text_input::Status::Focused { .. } => c.accent,
                        _ => c.border,
                    };
                    iced::widget::text_input::Style {
                        background: iced::Background::Color(c.bg_dark),
                        border: iced::Border::default()
                            .rounded(6)
                            .color(border_color)
                            .width(1),
                        icon: c.text_muted,
                        placeholder: c.text_dim,
                        value: c.text_primary,
                        selection: c.accent_dim,
                    }
                },
            );

        // ── Method filter buttons ──
        let methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
        let mut filter_buttons = row![text("Filter").size(11).color(c.text_secondary)]
            .spacing(4)
            .align_y(Alignment::Center);
        for method in methods {
            let is_active = self.filter_method.eq_ignore_ascii_case(method);
            let method_col = c.method_color(method);
            let btn = button(text(method).size(10).color(if is_active {
                c.text_primary
            } else {
                method_col
            }))
            .padding(Padding::from([3, 8]))
            .style(move |_theme, _status| {
                if is_active {
                    button::Style {
                        background: Some(iced::Background::Color(c.method_badge_bg(method))),
                        text_color: c.text_primary,
                        border: iced::Border::default()
                            .rounded(4)
                            .color(method_col)
                            .width(1),
                        ..button::Style::default()
                    }
                } else {
                    button::Style {
                        background: Some(iced::Background::Color(c.bg_dark)),
                        text_color: method_col,
                        border: iced::Border::default().rounded(4).color(c.border).width(1),
                        ..button::Style::default()
                    }
                }
            })
            .on_press(Message::FilterMethod(method.to_string()));
            filter_buttons = filter_buttons.push(btn);
        }

        // Filter once per frame and reuse for both the counter and the list.
        let filtered = self.filtered_entries();
        let count = filtered.len();
        let total = self.entries.len();
        let count_text = text(format!("{}/{}", count, total))
            .size(10)
            .color(c.text_muted);

        let filter_row = filter_buttons.push(count_text).width(Length::Fill).wrap();

        // ── Empty state ──
        if self.entries.is_empty() {
            return container(
                column![
                    header,
                    search_input,
                    filter_row,
                    column![
                        lucide::history().size(40).color(c.text_dim),
                        text("No request history yet")
                            .size(15)
                            .color(c.text_secondary),
                        text("Send a request to start building history")
                            .size(12)
                            .color(c.text_muted),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                ]
                .spacing(12)
                .padding(16),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        }

        // ── History entries ──
        let mut list = column![].spacing(2);

        for entry in &filtered {
            let method_color = c.method_color(&entry.method);
            let method_bg = c.method_badge_bg(&entry.method);

            let status_val = entry.status.unwrap_or(0);
            let status_color = c.status_color(status_val);
            let status_bg = c.status_badge_bg(status_val);
            let status_text = match entry.status {
                Some(s) => format!("{}", s),
                None => "---".to_string(),
            };

            let duration_text = match entry.duration_ms {
                Some(d) => {
                    if d < 1000 {
                        format!("{}ms", d)
                    } else {
                        format!("{:.1}s", d as f64 / 1000.0)
                    }
                }
                None => "N/A".to_string(),
            };

            let timestamp_display = entry
                .timestamp
                .parse::<i64>()
                .ok()
                .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
                .map(|date| {
                    date.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| entry.timestamp.clone());

            // ── Method badge ──
            let method_badge = container(text(&entry.method).size(10).color(method_color).font(
                iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::font::Font::default()
                },
            ))
            .padding(Padding::from([3, 6]))
            .style(move |_theme: &Theme| iced::widget::container::Style {
                background: Some(iced::Background::Color(method_bg)),
                border: iced::Border::default()
                    .rounded(4)
                    .color(method_color)
                    .width(1),
                ..iced::widget::container::Style::default()
            });

            // ── Status badge ──
            let status_badge =
                container(text(status_text.clone()).size(10).color(status_color).font(
                    iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::font::Font::default()
                    },
                ))
                .padding(Padding::from([3, 6]))
                .style(move |_theme: &Theme| iced::widget::container::Style {
                    background: Some(iced::Background::Color(status_bg)),
                    border: iced::Border::default()
                        .rounded(4)
                        .color(status_color)
                        .width(1),
                    ..iced::widget::container::Style::default()
                });

            // ── Duration ──
            let duration_label = text(duration_text.clone()).size(11).color(c.text_muted);

            // ── Timestamp ──
            let timestamp_label = text(timestamp_display).size(10).color(c.text_muted);

            // ── URL ──
            let url_label = text(&entry.url)
                .size(12)
                .color(c.text_primary)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph);

            // ── Indicators (computed by the summary query) ──
            let mut indicators = row![].spacing(3);
            if entry.has_body {
                indicators = indicators.push(
                    container(text("body").size(9).color(c.cyan))
                        .padding(Padding::from([1, 4]))
                        .style(move |_theme: &Theme| iced::widget::container::Style {
                            background: Some(iced::Background::Color(c.cyan_dim)),
                            border: iced::Border::default().rounded(3),
                            ..iced::widget::container::Style::default()
                        }),
                );
            }
            if entry.has_auth {
                indicators = indicators.push(
                    container(text("auth").size(9).color(c.orange))
                        .padding(Padding::from([1, 4]))
                        .style(move |_theme: &Theme| iced::widget::container::Style {
                            background: Some(iced::Background::Color(c.orange_dim)),
                            border: iced::Border::default().rounded(3),
                            ..iced::widget::container::Style::default()
                        }),
                );
            }

            // ── Entry content row ──
            let entry_content = column![
                row![
                    method_badge,
                    status_badge,
                    duration_label,
                    indicators,
                    timestamp_label
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                url_label.width(Length::Fill),
            ]
            .spacing(5);

            // ── Entry button (main clickable area) ──
            let entry_button = button(entry_content)
                .width(Length::Fill)
                .padding(Padding::from([8, 10]))
                .style(move |_theme, _status| button::Style {
                    background: Some(iced::Background::Color(c.bg_medium)),
                    border: iced::Border::default().rounded(6).color(c.border).width(1),
                    ..button::Style::default()
                })
                .on_press(Message::ResendEntry(entry.id));

            // ── Three-dot context menu ──
            let entry_id = entry.id;
            let is_pending_delete = self.pending_delete_entry == Some(entry.id);

            let context_menu: Element<'_, Message, Theme, Renderer> = if is_pending_delete {
                // Show inline confirm/cancel instead of context menu
                row![
                    entry_button,
                    row![
                        button(row![lucide::check().size(10), text(" Yes").size(10)].spacing(2),)
                            .padding(Padding::from([3, 6]))
                            .style(move |_theme, _status| button::Style {
                                background: Some(iced::Background::Color(c.error_dim)),
                                text_color: c.error,
                                border: iced::Border::default().rounded(4).color(c.error).width(1),
                                ..button::Style::default()
                            })
                            .on_press(Message::ConfirmDeleteEntry(entry_id)),
                        button(row![lucide::x().size(10), text(" No").size(10)].spacing(2),)
                            .padding(Padding::from([3, 6]))
                            .style(move |_theme, _status| button::Style {
                                background: Some(iced::Background::Color(c.bg_light)),
                                text_color: c.text_secondary,
                                border: iced::Border::default().rounded(4).color(c.border).width(1),
                                ..button::Style::default()
                            })
                            .on_press(Message::CancelDeleteEntry),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into()
            } else {
                ContextMenu::new(entry_button, move || {
                    container(
                        column![
                            button(row![lucide::eye().size(12), text(" View").size(11)].spacing(4))
                                .width(Length::Fill)
                                .padding(Padding::from([6, 10]))
                                .style(move |_theme, _status| button::Style {
                                    background: Some(iced::Background::Color(c.bg_light)),
                                    text_color: c.text_primary,
                                    border: iced::Border::default()
                                        .rounded(4)
                                        .color(c.border)
                                        .width(1),
                                    ..button::Style::default()
                                })
                                .on_press(Message::ViewResponse(entry_id)),
                            button(
                                row![lucide::trash().size(12), text(" Delete").size(11)].spacing(4)
                            )
                            .width(Length::Fill)
                            .padding(Padding::from([6, 10]))
                            .style(move |_theme, _status| button::Style {
                                background: Some(iced::Background::Color(c.bg_light)),
                                text_color: c.text_secondary,
                                border: iced::Border::default().rounded(4).color(c.border).width(1),
                                ..button::Style::default()
                            })
                            .on_press(Message::RequestDeleteEntry(entry_id)),
                        ]
                        .spacing(2),
                    )
                    .padding(4)
                    .style(move |_theme: &Theme| iced::widget::container::Style {
                        background: Some(iced::Background::Color(c.bg_dark)),
                        border: iced::Border::default().rounded(6).color(c.border).width(1),
                        ..iced::widget::container::Style::default()
                    })
                    .width(Length::Fixed(150.0))
                    .into()
                })
                .into()
            };

            // ── Full row with entry + context menu ──
            let full_row = row![context_menu]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill);

            list = list.push(full_row);
        }

        // ── No results state ──
        if filtered.is_empty() && !self.search_query.is_empty() {
            list = list.push(
                container(
                    column![
                        lucide::search().size(32).color(c.text_dim),
                        text(format!("No results for \"{}\"", self.search_query))
                            .size(13)
                            .color(c.text_secondary),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                )
                .padding(20)
                .width(Length::Fill),
            );
        }

        let mut content = column![header, search_input, filter_row].spacing(10);

        if let Some(ref entry) = self.viewing_response {
            content = content
                .push(container(text("")).height(1).width(Length::Fill).style(
                    move |_theme: &Theme| iced::widget::container::Style {
                        background: Some(iced::Background::Color(c.border)),
                        ..iced::widget::container::Style::default()
                    },
                ))
                .push(Self::build_response_panel(
                    entry,
                    self.viewing_response_parsed.as_ref(),
                    c,
                ));
        }

        content = content.push(scrollable(list).height(Length::Fill));

        container(content.padding(16))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|theme: &Theme| iced::widget::container::Style {
                background: Some(iced::Background::Color(theme.palette().background)),
                ..iced::widget::container::Style::default()
            })
            .into()
    }
}
