use super::{HttpRequestView, Message};
use crate::http_client::snippets::SnippetFormat;
use crate::ui::theme::ThemeColors;
use iced::widget::{button, column, container, pick_list, row, rule, scrollable, text, text_input};
use iced::{Color, Element, Length, Theme};
use iced_fonts::lucide;

impl HttpRequestView {
    pub(super) fn create_snippets_panel(&self) -> Element<'_, Message, Theme, iced::Renderer> {
        let format_selector = pick_list(
            &SnippetFormat::ALL[..],
            Some(self.snippet_format),
            Message::SnippetFormatSelected,
        )
        .padding(8);

        let import_btn = button(row![lucide::download().size(12), text(" Import cURL")].spacing(4))
            .on_press(Message::ImportCurlToggle);

        let close_button = button(lucide::x().size(14))
            .on_press(Message::HideSnippets)
            .width(Length::Fixed(35.0));

        let header = row![
            text("Code").size(16),
            format_selector,
            import_btn,
            close_button,
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center);

        let content: Element<Message> = if self.show_import_curl {
            let curl_input = text_input("Paste cURL command here...", &self.import_curl_input)
                .on_input(Message::ImportCurlChanged)
                .padding(8)
                .width(Length::Fill);

            let file_refs = crate::import::curl::file_refs(&self.import_curl_input);

            let import_area: Element<'_, Message, Theme, iced::Renderer> = if file_refs.is_empty() {
                button(row![lucide::download().size(12), text(" Import")].spacing(4))
                    .on_press(Message::ImportCurlSubmit)
                    .into()
            } else {
                let mut files = column![].spacing(2);
                for path in &file_refs {
                    files = files.push(
                        text(format!("  {path}"))
                            .size(11)
                            .color(ThemeColors::TEXT_SECONDARY),
                    );
                }

                let warning = container(
                    column![
                        row![lucide::triangle_alert().size(13), text("Read local files?")]
                            .spacing(6)
                            .align_y(iced::Alignment::Center),
                        text(
                            "This cURL command loads the content of local files into \
                             the request body. Nothing is read until you confirm."
                        )
                        .size(11)
                        .color(ThemeColors::TEXT_SECONDARY),
                        files,
                    ]
                    .spacing(6),
                )
                .padding(10)
                .style(|_theme: &Theme| iced::widget::container::Style {
                    background: Some(iced::Background::Color(Color::from_rgb(0.20, 0.16, 0.06))),
                    border: iced::Border {
                        color: ThemeColors::WARNING_DIM,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..iced::widget::container::Style::default()
                });

                let confirm = button(
                    row![lucide::file_input().size(12), text(" Read files & import")].spacing(4),
                )
                .on_press(Message::ImportCurlConfirmFiles);

                let cancel = button(text("Cancel").size(12))
                    .on_press(Message::ImportCurlChanged(String::new()));

                column![
                    warning,
                    row![confirm, cancel]
                        .spacing(8)
                        .align_y(iced::Alignment::Center)
                ]
                .spacing(8)
                .into()
            };

            column![text("Import from cURL").size(14), curl_input, import_area,]
                .spacing(8)
                .padding(10)
                .into()
        } else {
            let syntax = match self.snippet_format {
                SnippetFormat::Curl => "sh",
                SnippetFormat::Python => "python",
                SnippetFormat::JavaScript => "javascript",
                SnippetFormat::Rust => "rust",
            };

            let editor = iced::widget::text_editor(&self.snippet_content)
                .highlight(syntax, self.highlighter_theme)
                .height(Length::Fill);

            let copy_button = button(row![lucide::copy().size(14), text(" Copy")].spacing(4))
                .on_press(Message::CopySnippet);

            column![scrollable(editor).height(Length::Fill), copy_button,]
                .spacing(8)
                .into()
        };

        container(
            column![header, rule::horizontal(5), content,]
                .spacing(10)
                .padding(10),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}
