use super::json_highlighter::{format_json_color, JsonHighlightSettings, JsonHighlighter};
use super::response_preview::ResponseHighlight;
use super::{HttpRequestView, Message, ResponseTab};
use crate::ui::request_status::RequestStatus;
use crate::ui::theme;
use iced::widget::text::Wrapping;
use iced::widget::text_editor;
use iced::widget::{button, column, container, row, rule, scrollable, text, text_input};
use iced::{highlighter, Alignment, Color, Element, Font, Length, Theme};
use iced_aw::{ContextMenu, TabLabel, Tabs};
use iced_fonts::lucide;

impl HttpRequestView {
    pub(super) fn create_response_area(
        &self,
        highlight: highlighter::Theme,
    ) -> Element<'_, Message, Theme, iced::Renderer> {
        match &self.request_status {
            RequestStatus::Idle => container(
                column![
                    lucide::inbox().size(23),
                    text("No response yet").size(16).font(theme::heading_font()),
                    text(if self.url_input.trim().is_empty() {
                        "Enter a URL or paste a cURL command above."
                    } else {
                        "Send the request to see the result here."
                    })
                    .size(12),
                ]
                .spacing(7)
                .align_x(Alignment::Center),
            )
            .style(|theme| container::Style::default().color(theme::palette(theme).text_secondary))
            .padding(12)
            .center(Length::Fill)
            .into(),
            RequestStatus::Loading { started_at } => {
                let elapsed = started_at.elapsed().as_millis();
                let elapsed_text = if elapsed < 1000 {
                    format!("{elapsed}ms")
                } else {
                    format!("{:.1}s", elapsed as f64 / 1000.0)
                };
                let detail = if self.preparing_response {
                    "Preparing response preview…".to_owned()
                } else if self.streaming_received_bytes > 0 {
                    format!(
                        "Receiving response… ({elapsed_text}, {:.1} KB)",
                        self.streaming_received_bytes as f64 / 1024.0
                    )
                } else {
                    format!("Sending request… ({elapsed_text})")
                };
                container(
                    column![
                        iced_aw::Spinner::new().width(32).height(32),
                        text(detail).size(14),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
            }
            RequestStatus::Success => {
                let search_bar = if self.show_response_search
                    && self.active_response_tab == ResponseTab::Body
                {
                    let match_info = if self.response_search_matches.is_empty() {
                        text("No matches")
                            .size(12)
                            .style(|theme| iced::widget::text::Style {
                                color: Some(theme::palette(theme).text_secondary),
                            })
                    } else {
                        text(format!(
                            "{}/{}",
                            self.response_search_index + 1,
                            self.response_search_matches.len()
                        ))
                        .size(12)
                        .color(Color::from_rgb(0.3, 0.7, 0.3))
                    };
                    Some(
                        row![
                            button(lucide::x().size(12)).on_press(Message::ToggleResponseSearch),
                            text_input("Search...", &self.response_search_query)
                                .on_input(Message::ResponseSearchChanged)
                                .padding(5)
                                .width(Length::Fill),
                            match_info,
                            button(lucide::chevron_up().size(12)).on_press(Message::SearchPrev),
                            button(lucide::chevron_down().size(12)).on_press(Message::SearchNext),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .padding(iced::Padding::from([4, 8])),
                    )
                } else {
                    None
                };

                let response_tabs = Tabs::new(Message::ResponseTabSelected)
                    .push(ResponseTab::Body, TabLabel::Text("Body".to_string()), {
                        if self.show_image_preview {
                            if let Some(handle) = &self.image_preview_handle {
                                let img = iced::widget::image::Image::new(handle.clone())
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                                    .content_fit(iced::ContentFit::Contain);
                                container(img)
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                                    .center(Length::Fill)
                            } else {
                                container(text("No image available"))
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                                    .align_x(Alignment::Center)
                                    .align_y(Alignment::Center)
                            }
                        } else {
                            self.create_response_body_editor(highlight)
                        }
                    })
                    .push(
                        ResponseTab::Headers,
                        TabLabel::Text("Headers".to_string()),
                        self.create_response_headers_view(),
                    )
                    .push(
                        ResponseTab::Timeline,
                        TabLabel::Text("Timeline".to_string()),
                        self.create_response_timeline_view(),
                    )
                    .set_active_tab(&self.active_response_tab)
                    .tab_bar_style(theme::tabs)
                    .tab_bar_width(Length::Fixed(300.0))
                    .tab_label_padding([7, 6])
                    .tab_label_spacing(4)
                    .text_size(12.0)
                    .width(Length::Fill)
                    .height(Length::Fill);

                let response_content = if let Some(search_bar) = search_bar {
                    column![search_bar, response_tabs]
                        .spacing(0)
                        .width(Length::Fill)
                        .height(Length::Fill)
                } else {
                    column![response_tabs]
                        .width(Length::Fill)
                        .height(Length::Fill)
                };

                container(response_content)
                    .padding([6, 12])
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
            RequestStatus::Error(error_message) => {
                let error_content = column![
                    text("Request Failed")
                        .size(16)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).error)
                        }),
                    scrollable(text(error_message.clone()).size(13)).height(Length::Shrink),
                    row![
                        button(row![lucide::copy().size(12), text(" Copy Error")].spacing(4))
                            .on_press(Message::CopyError(error_message.clone()))
                            .style(theme::secondary_button),
                        button(row![lucide::refresh_cw().size(12), text(" Retry")].spacing(4))
                            .on_press(Message::SendRequest)
                            .style(theme::action_button),
                    ]
                    .spacing(8),
                ]
                .spacing(12)
                .align_x(Alignment::Center);

                container(error_content)
                    .padding(16)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .into()
            }
        }
    }

    fn create_response_body_editor(
        &self,
        highlight: highlighter::Theme,
    ) -> iced::widget::Container<'_, Message> {
        let wrap = if self.word_wrap {
            Wrapping::WordOrGlyph
        } else {
            Wrapping::None
        };
        let editor = text_editor(&self.response_body_editor)
            .on_action(Message::ResponseContentChanged)
            .font(Font::MONOSPACE)
            .size(13)
            .padding(10)
            .height(Length::Fill)
            .wrapping(wrap)
            .placeholder(if self.pending_response_preview.is_some() {
                "Preparing preview…"
            } else {
                "Empty response body"
            })
            .style(theme::code_editor(highlight));

        let editor: Element<'_, Message> = match self
            .pending_response_preview
            .is_none()
            .then_some(&self.preview_highlight)
        {
            Some(ResponseHighlight::Json(highlights)) => editor
                .highlight_with::<JsonHighlighter>(
                    JsonHighlightSettings {
                        highlights: highlights.clone(),
                        theme: highlight,
                    },
                    format_json_color,
                )
                .into(),
            Some(ResponseHighlight::Syntax) => {
                let syntax = self
                    .content_type
                    .as_deref()
                    .map_or("text", super::helpers::response_content_type_to_syntax);
                editor.highlight(syntax, highlight).into()
            }
            Some(ResponseHighlight::PlainText) | None => editor.into(),
        };
        let editor = if self.pending_response_preview.is_some() {
            let tab_id = self.tab_id;
            let revision = self.response_preview_revision;
            iced::widget::sensor(editor)
                .key((tab_id, revision))
                .on_show(move |_| Message::PopulateResponseEditor { tab_id, revision })
                .into()
        } else {
            editor
        };
        let menu = ContextMenu::new(editor, || {
            column![
                button(text("Copy Selection")).on_press(Message::CopySelection),
                button(text("Copy Body")).on_press(Message::CopyBody),
            ]
            .into()
        });

        let notice = if self
            .last_response
            .as_ref()
            .is_some_and(|response| response.truncated)
        {
            Some("This response reached the configured download limit.")
        } else if self.preview_limited {
            Some("Preview shortened. Copy or save the full response body.")
        } else {
            None
        };
        let banner = notice.map(|notice| {
            container(
                row![lucide::info().size(13), text(notice).size(12)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .padding([6, 10])
            .width(Length::Fill)
            .style(|theme| {
                let c = theme::palette(theme);
                container::Style::default()
                    .background(c.info_dim)
                    .color(c.text_primary)
            })
        });

        container(column![banner, menu])
            .width(Length::Fill)
            .height(Length::Fill)
    }

    pub(super) fn create_response_headers_view(
        &self,
    ) -> Element<'_, Message, Theme, iced::Renderer> {
        if let Some(response) = &self.last_response {
            if response.headers.is_empty() {
                return container(text("No headers available."))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .into();
            }

            let cookie_count = response
                .headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
                .count();

            let header_count_text = if cookie_count > 0 {
                format!(
                    "{} headers ({} cookies)",
                    response.headers.len(),
                    cookie_count
                )
            } else {
                format!("{} headers", response.headers.len())
            };

            let header_count =
                text(header_count_text)
                    .size(11)
                    .style(|theme| iced::widget::text::Style {
                        color: Some(theme::palette(theme).text_secondary),
                    });

            let header_row = row![
                container(
                    text("Name")
                        .size(11)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        })
                )
                .width(Length::FillPortion(2)),
                container(
                    text("Value")
                        .size(11)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        })
                )
                .width(Length::FillPortion(3)),
            ]
            .spacing(1)
            .padding(iced::Padding::from([6, 8]));

            let mut rows = column![header_row].spacing(0);
            for (i, (key, value)) in response.headers.iter().enumerate() {
                let is_set_cookie = key.eq_ignore_ascii_case("set-cookie");
                let bg = if is_set_cookie {
                    Color::from_rgba(0.15, 0.6, 0.15, 0.18)
                } else if i % 2 == 0 {
                    Color::from_rgba(0.55, 0.65, 1.0, 0.06)
                } else {
                    Color::from_rgba(0.0, 0.0, 0.0, 0.0)
                };
                let key_style = move |theme: &Theme| {
                    let c = theme::palette(theme);
                    iced::widget::text::Style {
                        color: Some(if is_set_cookie { c.success } else { c.info }),
                    }
                };
                let row = row![
                    container(
                        row![
                            if is_set_cookie {
                                Element::from(lucide::cookie().size(12).style(key_style))
                            } else {
                                Element::from(column![])
                            },
                            text(key).size(12).font(Font::MONOSPACE).style(key_style),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center)
                    )
                    .width(Length::FillPortion(2))
                    .padding(iced::Padding::from([5, 8]))
                    .style(move |_: &Theme| iced::widget::container::Style {
                        background: Some(bg.into()),
                        ..iced::widget::container::Style::default()
                    }),
                    container(text(value).size(12).font(Font::MONOSPACE))
                        .width(Length::FillPortion(3))
                        .padding(iced::Padding::from([5, 8]))
                        .style(move |_: &Theme| iced::widget::container::Style {
                            background: Some(bg.into()),
                            ..iced::widget::container::Style::default()
                        }),
                ]
                .spacing(1);
                rows = rows.push(row);
            }

            column![
                header_count,
                container(scrollable(rows).width(Length::Fill).height(Length::Fill))
                    .padding(1)
                    .style(|_: &Theme| iced::widget::container::Style {
                        border: iced::Border::default()
                            .rounded(4)
                            .color(Color::from_rgb(0.3, 0.3, 0.35)),
                        ..iced::widget::container::Style::default()
                    }),
            ]
            .spacing(6)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        } else {
            container(text("No headers available."))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
        }
    }

    pub(super) fn create_response_timeline_view(
        &self,
    ) -> Element<'_, Message, Theme, iced::Renderer> {
        if let Some(response) = &self.last_response {
            let mut items = column![].spacing(8);

            items = items.push(
                row![
                    text("Status:")
                        .size(14)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        }),
                    text(response.status.to_string())
                        .size(14)
                        .style(move |theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).status_color(response.status))
                        }),
                ]
                .spacing(8),
            );

            items = items.push(
                row![
                    text("Duration:")
                        .size(14)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        }),
                    text(if response.duration.as_millis() > 0 {
                        format!("{:.2?}", response.duration)
                    } else if let Some(started) = match &self.request_status {
                        crate::ui::request_status::RequestStatus::Loading { started_at } =>
                            Some(*started_at),
                        _ => None,
                    } {
                        let elapsed = started.elapsed();
                        format!("{elapsed:.2?}")
                    } else {
                        "N/A".to_string()
                    })
                    .size(14),
                ]
                .spacing(8),
            );

            let size_str = if response.size > 1024 {
                format!("{:.2} KB", response.size as f64 / 1024.0)
            } else {
                format!("{} bytes", response.size)
            };
            items = items.push(
                row![
                    text("Size:")
                        .size(14)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        }),
                    text(size_str).size(14),
                ]
                .spacing(8),
            );

            items = items.push(
                row![
                    text("URL:")
                        .size(14)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        }),
                    text(&response.url).size(14),
                ]
                .spacing(8),
            );

            items = items.push(
                row![
                    text("Method:")
                        .size(14)
                        .style(|theme| iced::widget::text::Style {
                            color: Some(theme::palette(theme).text_secondary)
                        }),
                    text(response.method.to_string())
                        .size(14)
                        .style(move |theme| iced::widget::text::Style {
                            color: Some(
                                theme::palette(theme).method_color(&response.method.to_string())
                            )
                        }),
                ]
                .spacing(8),
            );

            if !response.redirect_chain.is_empty() {
                items = items.push(rule::horizontal(1).style(theme::divider));
                items = items.push(
                    text(format!(
                        "Redirect Chain ({} hops):",
                        response.redirect_chain.len()
                    ))
                    .size(14)
                    .style(|theme| iced::widget::text::Style {
                        color: Some(theme::palette(theme).text_secondary),
                    }),
                );
                for (i, url) in response.redirect_chain.iter().enumerate() {
                    items = items.push(text(format!("  {}. {}", i + 1, url)).size(13));
                }
            }

            container(scrollable(items))
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            container(text("No timeline available."))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
        }
    }
}
