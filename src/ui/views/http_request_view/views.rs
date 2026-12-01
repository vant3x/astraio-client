use super::{HttpRequestView, Message, TabId};
use crate::data::auth::Auth;
use crate::ui::request_status::RequestStatus;
use crate::ui::theme;
use iced::widget::{
    button, column, container, pick_list, responsive, row, rule, scrollable, text, text_input,
    Space,
};
use iced::{highlighter, Alignment, Element, Font, Length, Theme};
use iced_aw::{TabLabel, Tabs};
use iced_fonts::lucide;

impl HttpRequestView {
    pub(crate) fn view(&self, dark_mode: bool, show_ai: bool) -> Element<'_, Message> {
        let highlight = self.highlighter_theme.resolve(dark_mode);
        if self.show_snippets {
            responsive(move |size| {
                if size.width < 820.0 {
                    self.create_snippets_panel(highlight)
                } else {
                    row![
                        container(self.request_editor(highlight, show_ai)).width(Length::Fill),
                        rule::vertical(1).style(theme::divider),
                        container(self.create_snippets_panel(highlight))
                            .width((size.width * 0.34).clamp(300.0, 500.0)),
                    ]
                    .height(Length::Fill)
                    .into()
                }
            })
            .into()
        } else {
            self.request_editor(highlight, show_ai)
        }
    }

    fn request_editor(&self, highlight: highlighter::Theme, show_ai: bool) -> Element<'_, Message> {
        let body_tab_content = self.create_body_tab_content(highlight);
        let auth_tab_content = self.create_auth_tab_content();
        let settings_tab_content = self.create_settings_tab_content();

        let tabs = Tabs::new(Message::TabSelected)
            .push(
                TabId::Body,
                TabLabel::Text("Body".to_string()),
                body_tab_content,
            )
            .push(
                TabId::Headers,
                TabLabel::Text("Headers".to_string()),
                container(
                    scrollable(self.headers_editor.view().map(Message::HeadersEditor))
                        .height(Length::Fill),
                )
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .push(
                TabId::Params,
                TabLabel::Text("Params".to_string()),
                container(
                    scrollable(self.params_editor.view().map(Message::ParamsEditor))
                        .height(Length::Fill),
                )
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .push(
                TabId::Authorization,
                TabLabel::Text("Auth".to_string()),
                container(auth_tab_content)
                    .padding(10)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .push(
                TabId::Scripts,
                TabLabel::Text("Scripts".to_string()),
                container(self.create_scripts_tab_content(highlight))
                    .padding(10)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .push(
                TabId::Cookies,
                TabLabel::Text(if self.cookie_count == 0 {
                    "Cookies".to_owned()
                } else {
                    format!("Cookies {}", self.cookie_count)
                }),
                container(self.create_cookies_tab_content())
                    .padding(10)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .push(
                TabId::Settings,
                TabLabel::Text("Settings".to_string()),
                container(settings_tab_content)
                    .padding(10)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .set_active_tab(&self.active_tab)
            .tab_bar_style(theme::tabs)
            .tab_bar_width(Length::Fixed(560.0))
            .tab_label_padding([6, 2])
            .tab_label_spacing(3)
            .text_size(12.0)
            .width(Length::Fill)
            .height(Length::FillPortion(5));

        let is_loading = matches!(self.request_status, RequestStatus::Loading { .. });
        let method = self.method.as_str();
        let can_send = !self.url_input.trim().is_empty();
        let (send_icon, send_label, send_message) = if is_loading {
            (lucide::x(), "Cancel", Some(Message::CancelRequest))
        } else {
            (
                lucide::send(),
                "Send",
                can_send.then_some(Message::SendRequest),
            )
        };
        let request_bar = row![
            pick_list(&super::HTTP_METHODS[..], Some(method), |s: &str| {
                Message::MethodSelected(s.to_string())
            })
            .text_size(13)
            .padding([8, 9])
            .style(move |theme, status| {
                let mut style = theme::picker(theme, status);
                let c = theme::palette(theme);
                style.text_color = c.method_color(method);
                style.background = c.method_badge_bg(method).into();
                style
            }),
            text_input("Enter a URL or paste cURL", &self.url_input)
                .on_input(Message::UrlInputChanged)
                .on_submit_maybe((can_send && !is_loading).then_some(Message::SendRequest))
                .font(Font::MONOSPACE)
                .size(13)
                .padding([8, 10])
                .style(theme::field),
            button(
                row![
                    send_icon.size(14),
                    text(send_label).size(13).font(theme::heading_font())
                ]
                .spacing(6)
                .align_y(Alignment::Center)
            )
            .padding([8, 12])
            .style(if is_loading {
                theme::secondary_button
            } else {
                theme::action_button
            })
            .on_press_maybe(send_message),
            button(
                row![lucide::code().size(14), text("Code").size(13)]
                    .spacing(6)
                    .align_y(Alignment::Center)
            )
            .padding([8, 10])
            .style(theme::secondary_button)
            .on_press(if self.show_snippets {
                Message::HideSnippets
            } else {
                Message::ShowSnippets
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        column![
            container(request_bar).padding([12, 12]).width(Length::Fill),
            self.build_http_warning(),
            tabs,
            rule::horizontal(1).style(theme::divider),
            column![
                self.response_toolbar(show_ai),
                self.create_response_area(highlight)
            ]
            .height(Length::FillPortion(6)),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn response_toolbar(&self, show_ai: bool) -> Element<'_, Message> {
        let mut summary = row![text("Response").size(13).font(theme::heading_font())]
            .spacing(8)
            .align_y(Alignment::Center);

        if let RequestStatus::Success = self.request_status {
            if let Some(status) = self.status_code {
                let label = theme::status_label(status);
                let label = if label.is_empty() {
                    status.to_string()
                } else {
                    format!("{status} {label}")
                };
                summary = summary.push(
                    container(text(label).font(theme::heading_font()).size(11))
                        .padding([3, 6])
                        .style(move |theme| {
                            let c = theme::palette(theme);
                            container::Style::default()
                                .background(c.status_badge_bg(status))
                                .color(c.status_color(status))
                                .border(iced::Border::default().rounded(4))
                        }),
                );
            }
            if let Some(duration) = self.response_duration {
                summary = summary.push(text(format!("{duration:.2?}")).size(12));
            }
            if let Some(size) = self.response_size {
                let size = if size >= 1024 {
                    format!("{:.1} KB", size as f64 / 1024.0)
                } else {
                    format!("{size} B")
                };
                summary = summary.push(text(size).size(12));
            }
        }

        let body_active = matches!(self.request_status, RequestStatus::Success)
            && self.active_response_tab == super::ResponseTab::Body;
        let mut bar = row![summary].spacing(8).align_y(Alignment::Center);
        if show_ai
            && matches!(self.request_status, RequestStatus::Success)
            && self.last_response.is_some()
        {
            bar = bar.push(
                button(
                    row![
                        lucide::sparkles().size(12),
                        text("Explain with AI").size(12)
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .style(theme::secondary_button)
                .on_press(Message::ExplainWithAi),
            );
        }
        if body_active {
            let controls = row![
                self.build_content_type_badge(),
                self.build_copy_button(),
                self.build_download_button(),
                self.build_image_preview_button(),
                self.build_wrap_toggle(),
            ]
            .spacing(5)
            .align_y(Alignment::Center);
            bar = bar.push(controls);
        }

        container(bar.width(Length::Fill).wrap())
            .width(Length::Fill)
            .padding([7, 12])
            .style(theme::chrome)
            .into()
    }

    fn build_content_type_badge(&self) -> Element<'_, Message> {
        let Some(ct) = &self.content_type else {
            return Space::new().into();
        };
        let label = if ct.contains("json") {
            "JSON"
        } else if ct.contains("html") {
            "HTML"
        } else if ct.contains("xml") {
            "XML"
        } else if ct.contains("image/") {
            "Image"
        } else if ct.contains("pdf") {
            "PDF"
        } else if ct.contains("octet-stream") {
            "Binary"
        } else if ct.contains("text/") {
            "Text"
        } else {
            ct.split(';').next().unwrap_or(ct)
        };
        container(text(label).size(11))
            .padding([3, 6])
            .style(|theme| {
                let c = theme::palette(theme);
                container::Style::default()
                    .background(c.bg_light)
                    .color(c.text_secondary)
                    .border(iced::Border::default().rounded(4))
            })
            .into()
    }

    fn build_http_warning(&self) -> Element<'_, Message, Theme, iced::Renderer> {
        let has_auth = !matches!(self.auth, Auth::None);
        let is_http = self.url_input.starts_with("http://");
        if is_http && has_auth {
            container(
                row![
                    lucide::triangle_alert().size(14),
                    text("Credentials will be sent over plaintext HTTP").size(12),
                ]
                .spacing(8),
            )
            .padding([7, 12])
            .width(Length::Fill)
            .style(|theme| {
                let c = theme::palette(theme);
                container::Style::default()
                    .background(c.warning_bg)
                    .color(c.warning)
            })
            .into()
        } else {
            column![].into()
        }
    }

    fn build_copy_button(&self) -> Element<'_, Message, Theme, iced::Renderer> {
        if matches!(
            self.request_status,
            RequestStatus::Success | RequestStatus::Error(_)
        ) {
            button(
                row![lucide::copy().size(13), text("Copy").size(12)]
                    .spacing(5)
                    .align_y(Alignment::Center),
            )
            .padding([5, 8])
            .style(theme::secondary_button)
            .on_press(Message::CopyResponse)
            .into()
        } else {
            column![].into()
        }
    }

    fn build_download_button(&self) -> Element<'_, Message, Theme, iced::Renderer> {
        if matches!(self.request_status, RequestStatus::Success) {
            let is_binary = self.content_type.as_deref().is_some_and(|ct| {
                ct.contains("image/")
                    || ct.contains("application/octet-stream")
                    || ct.contains("application/pdf")
                    || ct.contains("application/zip")
                    || ct.contains("application/gzip")
                    || ct.contains("audio/")
                    || ct.contains("video/")
            });
            if is_binary {
                button(
                    row![lucide::download().size(13), text("Save File").size(12)]
                        .spacing(5)
                        .align_y(Alignment::Center),
                )
                .padding([5, 8])
                .style(theme::secondary_button)
                .on_press(Message::DownloadResponse)
                .into()
            } else {
                column![].into()
            }
        } else {
            column![].into()
        }
    }

    fn build_image_preview_button(&self) -> Element<'_, Message, Theme, iced::Renderer> {
        if self.image_preview_handle.is_some() {
            button(
                row![
                    if self.show_image_preview {
                        lucide::eye_off().size(14)
                    } else {
                        lucide::eye().size(14)
                    },
                    text(if self.show_image_preview {
                        "Hide Image"
                    } else {
                        "Show Image"
                    })
                    .size(11),
                ]
                .spacing(4),
            )
            .padding([5, 8])
            .style(theme::selectable_button(self.show_image_preview))
            .on_press(Message::ToggleImagePreview)
            .into()
        } else {
            column![].into()
        }
    }

    fn build_wrap_toggle(&self) -> Element<'_, Message, Theme, iced::Renderer> {
        if matches!(self.request_status, RequestStatus::Success) {
            button(row![lucide::wrap_text().size(14), text("Wrap").size(12),].spacing(4))
                .padding([5, 8])
                .style(theme::selectable_button(self.word_wrap))
                .on_press(Message::ToggleWordWrap)
                .into()
        } else {
            column![].into()
        }
    }
}
