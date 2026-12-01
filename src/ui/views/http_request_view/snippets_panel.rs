use super::{HttpRequestView, Message};
use crate::http_client::snippets::SnippetFormat;
use crate::ui::theme;
use iced::widget::{button, column, container, pick_list, row, rule, scrollable, text, text_input};
use iced::{highlighter, Element, Font, Length, Theme};
use iced_fonts::lucide;

impl HttpRequestView {
    pub(super) fn create_snippets_panel(
        &self,
        highlight: highlighter::Theme,
    ) -> Element<'_, Message, Theme, iced::Renderer> {
        let format_selector = pick_list(
            &SnippetFormat::ALL[..],
            Some(self.snippet_format),
            Message::SnippetFormatSelected,
        )
        .text_size(13)
        .padding([7, 8])
        .style(theme::picker);

        let import_btn = button(
            row![lucide::download().size(12), text("Import cURL").size(12)]
                .spacing(5)
                .align_y(iced::Alignment::Center),
        )
        .padding([7, 8])
        .style(theme::selectable_button(self.show_import_curl))
        .on_press(Message::ImportCurlToggle);

        let close_button = button(
            row![lucide::x().size(14), text("Close").size(12)]
                .spacing(5)
                .align_y(iced::Alignment::Center),
        )
        .padding([6, 8])
        .style(theme::secondary_button)
        .on_press(Message::HideSnippets);

        let header = row![
            text("Code").size(15).font(theme::heading_font()),
            iced::widget::Space::new().width(Length::Fill),
            close_button,
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        let actions = row![format_selector, import_btn]
            .spacing(8)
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
                    files = files.push(text(format!("  {path}")).size(11));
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
                        .size(11),
                        files,
                    ]
                    .spacing(6),
                )
                .padding(10)
                .style(|theme: &Theme| {
                    let c = theme::palette(theme);
                    iced::widget::container::Style {
                        background: Some(iced::Background::Color(c.warning_bg)),
                        border: iced::Border {
                            color: c.warning,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..iced::widget::container::Style::default()
                    }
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
                .highlight(syntax, highlight)
                .font(Font::MONOSPACE)
                .size(13)
                .padding(10)
                .style(theme::code_editor(highlight));

            let copy_button = button(
                row![lucide::copy().size(14), text("Copy code").size(13)]
                    .spacing(6)
                    .align_y(iced::Alignment::Center),
            )
            .padding([7, 9])
            .style(theme::secondary_button)
            .on_press(Message::CopySnippet);

            column![
                container(scrollable(editor)).height(Length::Fill),
                copy_button,
            ]
            .spacing(8)
            .into()
        };

        container(
            column![
                header,
                rule::horizontal(1).style(theme::divider),
                actions,
                content,
            ]
            .spacing(10)
            .padding(10),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::surface)
        .into()
    }
}
