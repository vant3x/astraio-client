use super::{HttpRequestView, Message, ScriptTab};
use crate::ui::theme;
use iced::widget::text_editor;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{highlighter, Alignment, Element, Font, Length, Theme};
use std::fmt::Write;

impl HttpRequestView {
    pub(super) fn create_scripts_tab_content(
        &self,
        highlight: highlighter::Theme,
    ) -> Element<'_, Message, Theme, iced::Renderer> {
        let mut controls = row![].spacing(6).align_y(Alignment::Center);
        for (tab, label) in [
            (ScriptTab::PreRequest, "Pre-request"),
            (ScriptTab::PostResponse, "Post-response"),
            (ScriptTab::Output, "Output"),
        ] {
            controls = controls.push(
                button(text(label).size(12))
                    .padding([6, 8])
                    .style(theme::selectable_button(self.active_script_tab == tab))
                    .on_press(Message::ScriptTabSelected(tab)),
            );
        }
        let actions = row![
            button(text("Copy scripts").size(12))
                .style(theme::secondary_button)
                .on_press(Message::CopyScripts),
            button(text("Paste scripts").size(12))
                .style(theme::secondary_button)
                .on_press(Message::PasteScripts),
            button(text("Save").size(12))
                .style(theme::action_button)
                .on_press(Message::SaveScripts),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let editor_content: Element<'_, Message> = match self.active_script_tab {
            ScriptTab::PreRequest => text_editor(&self.pre_request_script_editor)
                .on_action(Message::PreRequestScriptChanged)
                .highlight("javascript", highlight)
                .font(Font::MONOSPACE)
                .size(13)
                .padding(10)
                .style(theme::code_editor(highlight))
                .height(Length::Fill)
                .into(),
            ScriptTab::PostResponse => text_editor(&self.post_response_script_editor)
                .on_action(Message::PostResponseScriptChanged)
                .highlight("javascript", highlight)
                .font(Font::MONOSPACE)
                .size(13)
                .padding(10)
                .style(theme::code_editor(highlight))
                .height(Length::Fill)
                .into(),
            ScriptTab::Output => {
                let mut output_text = String::new();
                if !self.script_output.pre_logs.is_empty() {
                    output_text.push_str("=== Pre-request logs ===\n");
                    for log in &self.script_output.pre_logs {
                        let _ = writeln!(output_text, "  {log}");
                    }
                    output_text.push('\n');
                }
                if !self.script_output.pre_errors.is_empty() {
                    output_text.push_str("=== Pre-request errors ===\n");
                    for err in &self.script_output.pre_errors {
                        let _ = writeln!(output_text, "  {err}");
                    }
                    output_text.push('\n');
                }
                if !self.script_output.post_logs.is_empty() {
                    output_text.push_str("=== Post-response logs ===\n");
                    for log in &self.script_output.post_logs {
                        let _ = writeln!(output_text, "  {log}");
                    }
                    output_text.push('\n');
                }
                if !self.script_output.post_errors.is_empty() {
                    output_text.push_str("=== Post-response errors ===\n");
                    for err in &self.script_output.post_errors {
                        let _ = writeln!(output_text, "  {err}");
                    }
                    output_text.push('\n');
                }
                if !self.script_output.extracted_vars.is_empty() {
                    output_text.push_str("=== Extracted variables ===\n");
                    for (k, v) in &self.script_output.extracted_vars {
                        let preview: String = v.chars().take(80).collect();
                        let _ = writeln!(output_text, "  {k} = {preview}");
                    }
                    output_text.push('\n');
                }
                if !self.script_output.test_results.is_empty() {
                    output_text.push_str("=== Test Results ===\n");
                    let passed = self
                        .script_output
                        .test_results
                        .iter()
                        .filter(|t| t.passed)
                        .count();
                    let total = self.script_output.test_results.len();
                    writeln!(output_text, "  {passed}/{total} passed").unwrap();
                    output_text.push('\n');
                    for test in &self.script_output.test_results {
                        let icon = if test.passed { "PASS" } else { "FAIL" };
                        let _ = write!(output_text, "  [{icon}] {}", test.name);
                        if let Some(msg) = &test.message {
                            let _ = write!(output_text, " - {msg}");
                        }
                        output_text.push('\n');
                    }
                    output_text.push('\n');
                }
                if output_text.is_empty() {
                    output_text =
                        "No script output yet. Send a request to see results.".to_string();
                }
                scrollable(text(output_text).size(12))
                    .height(Length::Fill)
                    .into()
            }
        };

        let reference = iced::widget::tooltip(
            text("API reference").size(12),
            container(text("JavaScript API: pm.environment.get/set(name, value), pm.request.getUrl/setUrl/setMethod/setBody/setHeader/getHeader/removeHeader, pm.response.status/body/headers/json/url/method/responseTime/size, pm.log(...), pm.test(name, fn), pm.expect(value).toBe/toBeTruthy/toContain/toBeGreaterThan/toBeLessThan/toHaveLength. Tokens: Date.now(), Math.*, JSON.*, String.*, Array methods.").size(12))
                .max_width(360)
                .padding(8),
            iced::widget::tooltip::Position::Bottom,
        ).style(theme::card);
        container(
            column![
                controls
                    .push(actions)
                    .push(reference)
                    .width(Length::Fill)
                    .wrap(),
                editor_content,
            ]
            .spacing(8),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}
