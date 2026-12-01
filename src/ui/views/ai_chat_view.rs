use crate::ai::types::{AiProvider, AiProviderConfig, AiRole, AiUsage};
use crate::ui::theme::{self, ThemePalette};

use iced::{
    widget::{button, column, container, row, rule, scrollable, text, text_editor, text_input},
    Alignment, Color, Element, Length, Renderer, Theme,
};
use iced_aw::ContextMenu;
use iced_fonts::lucide;

pub(crate) const API_KEY_INPUT_ID: &str = "ai-provider-api-key";
pub(crate) const COMPOSER_ID: &str = "ai-chat-composer";
pub(crate) const MESSAGES_ID: &str = "ai-chat-messages";

#[derive(Clone)]
pub struct ApiKeyInput(pub String);

impl std::fmt::Debug for ApiKeyInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::enum_variant_names)]
pub enum Message {
    EditPrompt(text_editor::Action),
    SendMessage,
    StopStreaming,
    ReceiveStreamChunk(String),
    ReceiveStreamEnd,
    ReceiveUsage(AiUsage),
    ReceiveError(String),
    ProviderSelected(AiProvider),
    ActiveProviderSelected(ProviderOption),
    ModelChanged(String),
    ApiKeyChanged(ApiKeyInput),
    PasteApiKey,
    ApiKeyPasted(u64, Option<ApiKeyInput>),
    BaseUrlChanged(String),
    ProviderNameChanged(String),
    MaxTokensChanged(String),
    TemperatureChanged(String),
    FetchModels,
    CancelFetchModels,
    ModelsFetched(u64, Result<Vec<String>, String>),
    TestProviderConnection,
    ProviderConnectionFinished(u64, Result<(), String>),
    ToggleSettings,
    BackToMainApp,
    SaveProviderConfig,
    EditProvider(usize),
    CancelEditProvider,
    SetDefaultProvider(usize),
    AskDeleteProvider(i32),
    CancelDeleteProvider,
    DeleteProvider(i32),
    ClearChat,
    ChatScrolled(bool),
    JumpToLatest,
    CopyMessage(usize),
    ApplyToRequest(usize),
    AutoContextToggled(bool),
    ToggleContextPreview,
    RefreshContext,
    ContextUrlToggled(bool),
    ContextHeadersToggled(bool),
    ContextBodiesToggled(bool),
    ContextEnvironmentToggled(bool),
    SystemPromptChanged(String),
    QuickAction(QuickAction),
    TabChanged(AiTab),
    MockDescriptionChanged(String),
    MockCountChanged(String),
    MockFormatChanged(MockFormat),
    GenerateMockData,
    MockDataFinished(MockFormat, Result<String, String>),
    CopyMockData,
    OpenMockAsRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderOption {
    pub index: usize,
    pub label: String,
}

impl std::fmt::Display for ProviderOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiTab {
    #[default]
    Chat,
    MockData,
}

impl std::fmt::Display for AiTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiTab::Chat => write!(f, "Chat"),
            AiTab::MockData => write!(f, "Mock Data"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum QuickAction {
    GenerateRequest,
    ExplainResponse,
    GenerateScript,
    GenerateMockData,
    DebugError,
}

impl QuickAction {
    pub fn label(&self) -> &str {
        match self {
            QuickAction::GenerateRequest => "Generate Request",
            QuickAction::ExplainResponse => "Explain Response",
            QuickAction::GenerateScript => "Generate Script",
            QuickAction::GenerateMockData => "Generate Mock Data",
            QuickAction::DebugError => "Debug Error",
        }
    }

    pub fn icon(&self) -> Element<'static, Message, Theme, Renderer> {
        match self {
            QuickAction::GenerateRequest => lucide::send().into(),
            QuickAction::ExplainResponse => lucide::info().into(),
            QuickAction::GenerateScript => lucide::code().into(),
            QuickAction::GenerateMockData => lucide::database().into(),
            QuickAction::DebugError => lucide::bug().into(),
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ChatBubble {
    pub role: AiRole,
    pub content: String,
    pub timestamp: String,
    pub tokens_used: u32,
    pub is_streaming: bool,
    pub interrupted: bool,
}

#[derive(Debug, Clone)]
pub struct MockDataConfig {
    pub description: String,
    pub count: String,
    pub format: MockFormat,
    pub output: String,
    pub output_format: MockFormat,
    pub error: Option<String>,
    pub is_generating: bool,
}

impl Default for MockDataConfig {
    fn default() -> Self {
        Self {
            description: String::new(),
            count: "5".to_string(),
            format: MockFormat::Json,
            output: String::new(),
            output_format: MockFormat::Json,
            error: None,
            is_generating: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockFormat {
    Json,
    Csv,
    Xml,
}

impl std::fmt::Display for MockFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MockFormat::Json => write!(f, "JSON"),
            MockFormat::Csv => write!(f, "CSV"),
            MockFormat::Xml => write!(f, "XML"),
        }
    }
}

impl MockFormat {
    pub fn all() -> &'static [MockFormat] {
        &[MockFormat::Json, MockFormat::Csv, MockFormat::Xml]
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Csv => "text/csv",
            Self::Xml => "application/xml",
        }
    }
}

pub struct ContextAttachment {
    pub context: crate::ai::context::AiContext,
    pub preview: String,
}

#[derive(Default)]
pub struct AiChatView {
    pub input: text_editor::Content,
    pub messages: Vec<ChatBubble>,
    pub is_streaming: bool,
    pub active_tab: AiTab,
    pub auto_context: bool,
    pub show_context_preview: bool,
    pub context_attachment: Option<ContextAttachment>,
    pub context_include_url: bool,
    pub context_include_headers: bool,
    pub context_include_bodies: bool,
    pub context_include_environment: bool,
    pub system_prompt: String,
    pub show_settings: bool,
    pub providers: Vec<AiProviderConfig>,
    pub active_provider_index: Option<usize>,
    pub editing_api_key: String,
    pub editing_base_url: String,
    pub editing_model: String,
    pub editing_provider_name: String,
    pub editing_provider_id: Option<i32>,
    pub deleting_provider_id: Option<i32>,
    pub editing_max_tokens: String,
    pub editing_temperature: String,
    pub selected_provider_type: AiProvider,
    pub available_models: Vec<String>,
    pub is_fetching_models: bool,
    pub settings_task: Option<iced::task::Handle>,
    pub settings_revision: u64,
    pub api_key_saved: bool,
    pub is_testing_provider: bool,
    pub provider_test_status: Option<Result<(), String>>,
    pub last_usage: Option<AiUsage>,
    pub mock_data: MockDataConfig,
    pub error_message: Option<String>,
    pub follow_chat: bool,
}

impl AiChatView {
    pub fn new() -> Self {
        let provider = AiProvider::default();
        Self {
            context_include_url: true,
            follow_chat: true,
            available_models: provider
                .known_models()
                .iter()
                .map(|s| s.to_string())
                .collect(),
            editing_provider_name: provider.to_string(),
            editing_base_url: provider.default_base_url().to_string(),
            editing_model: provider.default_model().to_string(),
            editing_max_tokens: "8192".to_string(),
            editing_temperature: "0.7".to_string(),
            ..Default::default()
        }
    }

    pub fn add_message(&mut self, role: AiRole, content: String, tokens: u32) {
        let now = chrono::Utc::now().format("%H:%M:%S").to_string();
        self.messages.push(ChatBubble {
            role,
            content,
            timestamp: now,
            tokens_used: tokens,
            is_streaming: false,
            interrupted: false,
        });
    }

    pub fn start_streaming(&mut self) {
        self.is_streaming = true;
        self.error_message = None;
        self.last_usage = None;
        let now = chrono::Utc::now().format("%H:%M:%S").to_string();
        self.messages.push(ChatBubble {
            role: AiRole::Assistant,
            content: String::new(),
            timestamp: now,
            tokens_used: 0,
            is_streaming: true,
            interrupted: false,
        });
    }

    pub fn append_stream_chunk(&mut self, chunk: &str) {
        // Append in place: cloning the whole buffer on every token made long
        // answers quadratic in both time and allocations.
        if let Some(last) = self.messages.last_mut() {
            if last.role == AiRole::Assistant && last.is_streaming {
                last.content.push_str(chunk);
            }
        }
    }

    pub fn set_usage(&mut self, usage: AiUsage) {
        if let Some(last) = self.messages.last_mut() {
            if last.role == AiRole::Assistant && last.is_streaming {
                last.tokens_used = usage.completion_tokens;
            }
        }
        self.last_usage = Some(usage);
    }

    pub fn finish_streaming(&mut self, interrupted: bool) {
        self.is_streaming = false;
        if self.messages.last().is_some_and(|last| {
            last.role == AiRole::Assistant && last.is_streaming && last.content.is_empty()
        }) {
            self.messages.pop();
        } else if let Some(last) = self.messages.last_mut() {
            last.is_streaming = false;
            last.interrupted = interrupted;
        }
        if interrupted {
            if let Some(user) = self
                .messages
                .iter_mut()
                .rev()
                .find(|m| m.role == AiRole::User)
            {
                user.interrupted = true;
            }
        }
    }

    pub fn provider_options(&self) -> Vec<ProviderOption> {
        self.providers
            .iter()
            .enumerate()
            .map(|(index, config)| ProviderOption {
                index,
                label: format!("{} / {}", config.name, config.model),
            })
            .collect()
    }

    pub fn view(&self, theme: &Theme) -> Element<'_, Message, Theme, Renderer> {
        let c = theme::palette(theme);
        let content = if self.show_settings {
            self.render_settings(c)
        } else if self.providers.is_empty() {
            self.render_empty_state(c)
        } else {
            match self.active_tab {
                AiTab::Chat => self.render_chat(c),
                AiTab::MockData => self.render_mock_data(c),
            }
        };

        column![
            self.render_header(),
            rule::horizontal(1).style(theme::divider),
            content
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn render_header(&self) -> Element<'_, Message, Theme, Renderer> {
        if self.show_settings {
            return row![
                text("AI Settings").size(16).font(theme::heading_font()),
                iced::widget::Space::new().width(Length::Fill),
                button(text("Done").size(13))
                    .style(theme::secondary_button)
                    .on_press(Message::ToggleSettings),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding([8, 12])
            .into();
        }

        let tabs = row![
            button(text("Chat").size(13))
                .style(theme::selectable_button(self.active_tab == AiTab::Chat))
                .on_press(Message::TabChanged(AiTab::Chat)),
            button(text("Mock Data").size(13))
                .style(theme::selectable_button(self.active_tab == AiTab::MockData))
                .on_press(Message::TabChanged(AiTab::MockData)),
        ]
        .spacing(4);

        let settings_btn = button(
            row![lucide::settings().size(14), text("Settings").size(13)]
                .spacing(6)
                .align_y(Alignment::Center),
        )
        .style(theme::secondary_button)
        .on_press(Message::ToggleSettings);

        row![
            button(row![lucide::arrow_left().size(13), text("Request").size(13)].spacing(5))
                .style(theme::secondary_button)
                .on_press(Message::BackToMainApp),
            tabs,
            settings_btn,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .padding(iced::Padding::from([8, 12]))
        .wrap()
        .into()
    }

    fn render_chat(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        column![
            row![
                self.render_provider_picker(),
                self.last_usage.as_ref().map(|usage| text(format!(
                    "{} tokens",
                    usage.total_tokens
                ))
                .size(11)
                .color(c.text_muted)),
                button(text("New chat").size(12))
                    .style(theme::secondary_button)
                    .on_press_maybe((!self.messages.is_empty()).then_some(Message::ClearChat)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding([6, 12])
            .wrap(),
            self.render_context(c),
            rule::horizontal(1).style(theme::divider),
            self.render_messages(c),
            (!self.follow_chat && !self.messages.is_empty()).then(|| {
                button(text("Jump to latest").size(12))
                    .style(theme::secondary_button)
                    .on_press(Message::JumpToLatest)
            }),
            self.error_message
                .as_ref()
                .map(|error| container(text(error).size(12).color(c.error)).padding([6, 12])),
            self.render_quick_actions(),
            rule::horizontal(1).style(theme::divider),
            self.render_input(c),
        ]
        .height(Length::Fill)
        .into()
    }

    fn render_provider_picker(&self) -> Element<'_, Message, Theme, Renderer> {
        let options = self.provider_options();
        let selected = self
            .active_provider_index
            .and_then(|index| options.iter().find(|option| option.index == index).cloned());

        iced::widget::pick_list(options, selected, Message::ActiveProviderSelected)
            .placeholder("Select provider")
            .text_size(12)
            .padding([5, 8])
            .style(theme::picker)
            .into()
    }

    fn render_context(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        use iced::widget::checkbox;
        let preview = self
            .context_attachment
            .as_ref()
            .filter(|_| self.show_context_preview)
            .map(|attachment| attachment.preview.as_str());
        column![
            row![
                checkbox(self.auto_context)
                    .label("Attach HTTP context")
                    .text_size(12)
                    .on_toggle(Message::AutoContextToggled),
                button(
                    text(if self.show_context_preview {
                        "Hide preview"
                    } else {
                        "Preview context"
                    })
                    .size(12)
                )
                .style(theme::secondary_button)
                .on_press_maybe(self.auto_context.then_some(Message::ToggleContextPreview)),
                text(if self.auto_context {
                    "The captured data is sent with your message"
                } else {
                    "Workspace context is off"
                })
                .size(11)
                .color(c.text_secondary),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
            self.auto_context.then(|| row![
                checkbox(self.context_include_url)
                    .label("URL")
                    .text_size(12)
                    .on_toggle(Message::ContextUrlToggled),
                checkbox(self.context_include_headers)
                    .label("Headers")
                    .text_size(12)
                    .on_toggle(Message::ContextHeadersToggled),
                checkbox(self.context_include_bodies)
                    .label("Text bodies")
                    .text_size(12)
                    .on_toggle(Message::ContextBodiesToggled),
                checkbox(self.context_include_environment)
                    .label("Environment")
                    .text_size(12)
                    .on_toggle(Message::ContextEnvironmentToggled),
                button(text("Refresh from active tab").size(12))
                    .style(theme::secondary_button)
                    .on_press(Message::RefreshContext),
            ]
            .spacing(12)
            .wrap()),
            preview.map(|preview| container(
                scrollable(text(preview).size(11).font(iced::Font::MONOSPACE)).height(100)
            )
            .padding(8)
            .width(Length::Fill)
            .style(theme::card)),
        ]
        .spacing(5)
        .padding([6, 12])
        .width(Length::Fill)
        .into()
    }

    fn render_messages(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        if self.messages.is_empty() {
            return self.render_empty_state(c);
        }

        let mut messages_col = column![].spacing(8);

        for (idx, msg) in self.messages.iter().enumerate() {
            let bubble = self.render_bubble(idx, msg, c);
            messages_col = messages_col.push(bubble);
        }

        scrollable(messages_col.padding(12))
            .id(MESSAGES_ID)
            .on_scroll(|viewport| Message::ChatScrolled(viewport.relative_offset().y >= 0.98))
            .height(Length::Fill)
            .into()
    }

    fn render_empty_state(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let needs_provider = self.providers.is_empty();
        let detail = if needs_provider {
            "Configure a provider to generate requests, explain responses and create mock data."
        } else {
            "Ask about an API or choose a quick action below."
        };
        let mut content = column![
            lucide::sparkles().size(28).color(c.purple),
            text(if needs_provider {
                "Connect an AI provider"
            } else {
                "Start a conversation"
            })
            .size(19)
            .font(theme::heading_font()),
            text(detail)
                .size(13)
                .color(c.text_secondary)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_x(Alignment::Center);

        if needs_provider {
            content = content.push(
                button(text("Configure provider").size(13))
                    .padding([8, 12])
                    .style(theme::action_button)
                    .on_press(Message::ToggleSettings),
            );
        }

        container(container(content).max_width(400).padding(18))
            .center(Length::Fill)
            .into()
    }

    fn render_bubble<'s>(
        &'s self,
        idx: usize,
        msg: &'s ChatBubble,
        c: ThemePalette,
    ) -> Element<'s, Message, Theme, Renderer> {
        let is_user = msg.role == AiRole::User;
        let is_assistant = msg.role == AiRole::Assistant;

        let role_icon = if is_user {
            lucide::user().size(14)
        } else {
            lucide::sparkles().size(14)
        };

        let role_label = text(if is_user { "You" } else { "AI" })
            .size(11)
            .color(if is_user { c.accent } else { c.purple });

        let timestamp = text(&msg.timestamp).size(10).color(c.text_dim);

        let header = row![
            role_icon,
            role_label,
            timestamp,
            msg.interrupted
                .then(|| text("Interrupted").size(10).color(c.text_secondary))
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let content_text: Element<'_, Message, Theme, Renderer> =
            if msg.content.is_empty() && msg.is_streaming {
                row![
                    text("Thinking").size(13).color(c.text_secondary),
                    text("...").size(13).color(c.text_muted),
                ]
                .into()
            } else {
                text(&msg.content).size(13).color(c.text_primary).into()
            };

        let mut has_actions = false;
        let mut actions = row![].spacing(4);
        if is_assistant && !msg.content.is_empty() && !msg.is_streaming {
            has_actions = true;
            actions = actions.push(
                button(row![lucide::copy().size(11), text("Copy").size(10)].spacing(4))
                    .style(ghost_button_style())
                    .on_press(Message::CopyMessage(idx)),
            );
            if !msg.interrupted
                && crate::ui::handlers::ai::parse_http_request_from_ai(&msg.content).is_some()
            {
                actions = actions.push(
                    button(
                        row![
                            lucide::arrow_right().size(11),
                            text("Open request").size(11)
                        ]
                        .spacing(4),
                    )
                    .style(accent_button_style())
                    .on_press(Message::ApplyToRequest(idx)),
                );
            }
        }

        let mut bubble_content = column![header, content_text].spacing(6);

        if has_actions {
            bubble_content = bubble_content.push(actions);
        }

        let bubble_bg = if is_user {
            c.ai_bubble_user
        } else {
            c.bg_light
        };

        container(
            bubble_content
                .padding(12)
                .max_width(if is_user { 500.0 } else { 700.0 }),
        )
        .style(move |_theme: &Theme| container::Style {
            background: Some(iced::Background::Color(bubble_bg)),
            border: iced::Border::default().rounded(8),
            ..Default::default()
        })
        .into()
    }

    fn render_quick_actions(&self) -> Element<'_, Message, Theme, Renderer> {
        if self.is_streaming {
            return row![].into();
        }

        let actions = [
            QuickAction::GenerateRequest,
            QuickAction::ExplainResponse,
            QuickAction::GenerateScript,
            QuickAction::GenerateMockData,
            QuickAction::DebugError,
        ];

        let mut action_row = row![].spacing(6).padding(iced::Padding::from([6, 12]));

        for action in actions {
            let icon = action.icon();
            let label = action.label().to_string();
            let msg = Message::QuickAction(action);
            let btn = button(
                row![icon, text(label).size(11)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .style(small_button_style())
            .on_press(msg);
            action_row = action_row.push(btn);
        }

        action_row.width(Length::Fill).wrap().into()
    }

    fn render_input(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let input = text_editor(&self.input)
            .id(COMPOSER_ID)
            .placeholder("Ask about an API…")
            .on_action(Message::EditPrompt)
            .key_binding(|event| {
                if matches!(event.status, text_editor::Status::Focused { .. })
                    && event.modifiers.command()
                    && event.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
                {
                    Some(text_editor::Binding::Custom(Message::SendMessage))
                } else {
                    text_editor::Binding::from_key_press(event)
                }
            })
            .height(74)
            .style(theme::editor)
            .size(13)
            .padding(iced::Padding::from([10, 12]));

        let send_btn = if self.is_streaming {
            button(row![lucide::square().size(13), text("Stop").size(12)].spacing(5))
                .style(danger_button_style())
                .on_press(Message::StopStreaming)
        } else {
            button(row![lucide::send().size(13), text("Send").size(12)].spacing(5))
                .style(theme::action_button)
                .on_press_maybe((!self.input.is_empty()).then_some(Message::SendMessage))
        };

        let shortcut = if cfg!(target_os = "macos") {
            "⌘↵"
        } else {
            "Ctrl+Enter"
        };
        column![
            input,
            row![
                text(format!("{shortcut} to send"))
                    .size(11)
                    .color(c.text_secondary),
                iced::widget::Space::new().width(Length::Fill),
                send_btn
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(6)
        .padding([8, 12])
        .into()
    }

    fn render_api_key(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let input = text_input("Paste or type your API key", &self.editing_api_key)
            .id(API_KEY_INPUT_ID)
            .on_input(|value| Message::ApiKeyChanged(ApiKeyInput(value)))
            .on_paste(|value| Message::ApiKeyChanged(ApiKeyInput(value.trim().to_owned())))
            .style(theme::field)
            .size(13)
            .padding(8)
            .secure(true);
        let paste_menu = ContextMenu::new(input, || {
            container(
                button(text("Paste").size(13))
                    .padding([6, 12])
                    .style(theme::secondary_button)
                    .on_press(Message::PasteApiKey),
            )
            .padding(4)
            .style(theme::card)
            .into()
        })
        .style(|_, _| iced_aw::style::context_menu::Style {
            background: Color::TRANSPARENT.into(),
        });
        let shortcut = if cfg!(target_os = "macos") {
            "⌘V"
        } else {
            "Ctrl+V"
        };
        let status = if !self.editing_api_key.trim().is_empty() {
            "Key entered. Save the provider to store it in the system keychain."
        } else if self.api_key_saved {
            "Key saved in the system keychain. Leave blank to keep it."
        } else if self.selected_provider_type.requires_api_key() {
            "Required for this provider."
        } else {
            "Optional for this provider."
        };

        column![
            text("API key").size(12).color(c.text_secondary),
            row![
                paste_menu,
                iced::widget::tooltip(
                    button(text("Paste").size(13))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::PasteApiKey),
                    text(format!("Paste from clipboard ({shortcut})")).size(12),
                    iced::widget::tooltip::Position::Top,
                )
                .style(theme::card),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(status).size(11).color(c.text_secondary),
        ]
        .spacing(5)
        .into()
    }

    fn render_settings(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let system_prompt_section = column![
            text("Chat instructions")
                .size(13)
                .font(theme::heading_font()),
            text_input(
                "Extra instructions for the assistant...",
                &self.system_prompt
            )
            .on_input(Message::SystemPromptChanged)
            .style(theme::field)
            .size(13)
            .padding(8),
        ]
        .spacing(4);

        let mut providers_list = column![].spacing(8);

        for (idx, config) in self.providers.iter().enumerate() {
            let default_badge = if config.is_default {
                text(" (default)").size(10).color(c.success)
            } else {
                text("").size(10)
            };

            let confirming_delete = config.id.is_some() && self.deleting_provider_id == config.id;
            let actions = if confirming_delete {
                row![
                    button(text("Cancel").size(11))
                        .style(theme::secondary_button)
                        .on_press(Message::CancelDeleteProvider),
                    button(text("Remove provider and key").size(11))
                        .style(danger_button_style())
                        .on_press_maybe(config.id.map(Message::DeleteProvider)),
                ]
            } else {
                row![
                    button(text("Edit").size(11))
                        .style(theme::secondary_button)
                        .on_press(Message::EditProvider(idx)),
                    button(text("Set default").size(11))
                        .style(theme::secondary_button)
                        .on_press_maybe(
                            (!config.is_default).then_some(Message::SetDefaultProvider(idx))
                        ),
                    button(text("Remove").size(11))
                        .style(danger_button_style())
                        .on_press_maybe(config.id.map(Message::AskDeleteProvider)),
                ]
            }
            .spacing(5);

            let provider_row = row![
                column![
                    row![text(&config.name).size(13), default_badge]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    text(format!("{} / {}", config.provider, config.model))
                        .size(11)
                        .color(c.text_secondary),
                ]
                .spacing(2),
                actions,
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .padding(10)
            .wrap();

            providers_list = providers_list.push(
                container(provider_row)
                    .style(move |_theme: &Theme| container::Style {
                        background: Some(iced::Background::Color(c.bg_light)),
                        border: iced::Border::default().color(c.border).rounded(6),
                        ..Default::default()
                    })
                    .width(Length::Fill),
            );
        }

        let is_editing = self.editing_provider_id.is_some();
        let has_key = self.api_key_saved || !self.editing_api_key.trim().is_empty();
        let has_endpoint = !self.editing_base_url.trim().is_empty();
        let can_use_endpoint =
            has_endpoint && (has_key || !self.selected_provider_type.requires_api_key());
        let mut model_row = row![text_input("Model ID", &self.editing_model)
            .on_input(Message::ModelChanged)
            .style(theme::field)
            .size(13)
            .padding(8)]
        .spacing(8)
        .align_y(Alignment::Center);
        if !self.available_models.is_empty() {
            model_row = model_row.push(
                iced::widget::pick_list(
                    &self.available_models[..],
                    None::<String>,
                    Message::ModelChanged,
                )
                .placeholder("Choose model")
                .text_size(13)
                .padding(8)
                .style(theme::picker),
            );
        }

        let add_section = column![
            text(if is_editing {
                "Edit Provider"
            } else {
                "Add New Provider"
            })
            .size(16)
            .font(theme::heading_font()),
            text("Provider").size(12).color(c.text_secondary),
            iced::widget::pick_list(
                AiProvider::all().to_vec(),
                Some(self.selected_provider_type.clone()),
                Message::ProviderSelected,
            )
            .text_size(13)
            .padding(8)
            .style(theme::picker),
            text("Name").size(12).color(c.text_secondary),
            text_input("Provider name", &self.editing_provider_name)
                .on_input(Message::ProviderNameChanged)
                .style(theme::field)
                .size(13)
                .padding(8),
            self.render_api_key(c),
            text("Base URL").size(12).color(c.text_secondary),
            text_input("API endpoint", &self.editing_base_url)
                .on_input(Message::BaseUrlChanged)
                .style(theme::field)
                .size(13)
                .padding(8),
            text("Model").size(12).color(c.text_secondary),
            model_row,
            text("Fetch the models available to your account or enter a model ID.")
                .size(11)
                .color(c.text_secondary),
            row![
                {
                    let fetch_label = if self.is_fetching_models {
                        "Cancel model fetch"
                    } else {
                        "Fetch models"
                    };
                    let fetch_button =
                        button(text(fetch_label).size(12)).style(theme::secondary_button);
                    if self.is_fetching_models {
                        fetch_button.on_press(Message::CancelFetchModels)
                    } else {
                        fetch_button.on_press_maybe(
                            (can_use_endpoint && !self.is_testing_provider)
                                .then_some(Message::FetchModels),
                        )
                    }
                },
                button(
                    text(if self.is_testing_provider {
                        "Testing…"
                    } else {
                        "Test connection"
                    })
                    .size(12)
                )
                .style(theme::secondary_button)
                .on_press_maybe(
                    (can_use_endpoint
                        && !self.editing_model.trim().is_empty()
                        && !self.is_testing_provider
                        && !self.is_fetching_models)
                        .then_some(Message::TestProviderConnection)
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
            self.provider_test_status
                .as_ref()
                .map(|result| match result {
                    Ok(()) => text("The selected model accepted the test request")
                        .size(12)
                        .color(c.success),
                    Err(error) => text(error).size(12).color(c.error),
                }),
            row![
                column![
                    text("Max tokens").size(12).color(c.text_secondary),
                    text_input("8192", &self.editing_max_tokens)
                        .on_input(Message::MaxTokensChanged)
                        .style(theme::field)
                        .size(13)
                        .padding(8),
                ]
                .spacing(5),
                column![
                    text("Temperature").size(12).color(c.text_secondary),
                    text_input("0.7", &self.editing_temperature)
                        .on_input(Message::TemperatureChanged)
                        .style(theme::field)
                        .size(13)
                        .padding(8),
                ]
                .spacing(5),
            ]
            .spacing(8),
            row![
                button(
                    row![
                        lucide::check().size(14),
                        text(if is_editing {
                            "Save Changes"
                        } else {
                            "Add Provider"
                        })
                    ]
                    .spacing(4)
                )
                .padding([7, 12])
                .style(theme::action_button)
                .on_press(Message::SaveProviderConfig),
                if is_editing {
                    Element::from(
                        button(text("Cancel").size(12))
                            .style(ghost_button_style())
                            .on_press(Message::CancelEditProvider),
                    )
                } else {
                    iced::widget::Space::new().into()
                },
            ]
            .spacing(8),
        ]
        .spacing(9);

        let mut settings = column![].spacing(16).padding(16);
        if !is_editing && !self.providers.is_empty() {
            settings = settings.push(
                column![
                    text("Saved providers").size(13).font(theme::heading_font()),
                    providers_list,
                ]
                .spacing(8),
            );
        }
        settings = settings
            .push(
                container(add_section)
                    .padding(14)
                    .width(Length::Fill)
                    .style(theme::card),
            )
            .push(system_prompt_section);
        scrollable(container(container(settings).max_width(720)).center_x(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    fn render_mock_data(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let mock = &self.mock_data;
        let generate = button(
            text(if mock.is_generating {
                "Generating…"
            } else {
                "Generate"
            })
            .size(13),
        )
        .style(theme::action_button)
        .on_press_maybe(
            (!mock.is_generating && !mock.description.trim().is_empty())
                .then_some(Message::GenerateMockData),
        );

        let output: Element<'_, Message, Theme, Renderer> = if mock.output.is_empty() {
            container(
                text("Generated data will appear here.")
                    .size(13)
                    .color(c.text_secondary),
            )
            .center(Length::Fill)
            .into()
        } else {
            column![
                row![
                    text(mock.output_format.to_string())
                        .size(12)
                        .color(c.text_secondary),
                    button(text("Copy").size(12))
                        .style(theme::secondary_button)
                        .on_press(Message::CopyMockData),
                    button(text("Open as request body").size(12))
                        .style(theme::secondary_button)
                        .on_press(Message::OpenMockAsRequest),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .wrap(),
                container(
                    scrollable(text(&mock.output).size(12).font(iced::Font::MONOSPACE))
                        .height(Length::Fill)
                )
                .padding(10)
                .width(Length::Fill)
                .style(theme::card),
            ]
            .spacing(8)
            .height(Length::Fill)
            .into()
        };

        column![
            text("Mock Data").size(16).font(theme::heading_font()),
            self.render_provider_picker(),
            text_input(
                "Describe the fields and an example record",
                &mock.description
            )
            .on_input(Message::MockDescriptionChanged)
            .style(theme::field)
            .size(13)
            .padding(8),
            row![
                text("Records").size(12),
                text_input("1–100", &mock.count)
                    .on_input(Message::MockCountChanged)
                    .style(theme::field)
                    .width(64)
                    .size(13)
                    .padding(8),
                iced::widget::pick_list(
                    MockFormat::all(),
                    Some(mock.format),
                    Message::MockFormatChanged
                )
                .style(theme::picker)
                .text_size(13)
                .padding(8),
                generate,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
            mock.error
                .as_ref()
                .map(|error| text(error).size(12).color(c.error)),
            output,
        ]
        .spacing(10)
        .padding(16)
        .height(Length::Fill)
        .into()
    }
}

fn ghost_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, _status: button::Status| {
        let c = theme::palette(theme);
        button::Style {
            background: None,
            text_color: c.text_secondary,
            border: iced::Border::default(),
            ..Default::default()
        }
    })
}

fn accent_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, _status: button::Status| {
        let c = theme::palette(theme);
        button::Style {
            background: Some(iced::Background::Color(c.accent)),
            text_color: Color::WHITE,
            border: iced::Border::default().rounded(6),
            ..Default::default()
        }
    })
}

fn small_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, _status: button::Status| {
        let c = theme::palette(theme);
        button::Style {
            background: Some(iced::Background::Color(c.bg_hover)),
            text_color: c.text_secondary,
            border: iced::Border::default().rounded(4),
            ..Default::default()
        }
    })
}

fn danger_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, status: button::Status| {
        let mut style = theme::secondary_button(theme, status);
        if status != button::Status::Disabled {
            style.text_color = theme::palette(theme).error;
        }
        style
    })
}
