use crate::ai::types::{AiProvider, AiProviderConfig, AiRole, AiUsage};
use crate::ui::theme::{self, ThemePalette};

use iced::{
    widget::{button, column, container, row, rule, scrollable, text, text_input},
    Alignment, Color, Element, Length, Renderer, Theme,
};
use iced_fonts::lucide;

#[derive(Debug, Clone)]
#[allow(dead_code)]
#[allow(clippy::enum_variant_names)]
pub enum Message {
    InputChanged(String),
    SendMessage,
    StopStreaming,
    ReceiveStreamStart,
    ReceiveStreamChunk(String),
    ReceiveStreamEnd,
    ReceiveUsage(AiUsage),
    ReceiveError(String),
    ProviderSelected(AiProvider),
    ActiveProviderSelected(ProviderOption),
    ModelChanged(String),
    ApiKeyChanged(String),
    BaseUrlChanged(String),
    ProviderNameChanged(String),
    MaxTokensChanged(String),
    TemperatureChanged(String),
    FetchModels,
    ModelsFetched(Result<Vec<String>, String>),
    ToggleSettings,
    SaveProviderConfig,
    EditProvider(usize),
    CancelEditProvider,
    SetDefaultProvider(usize),
    DeleteProvider(usize),
    ClearChat,
    CopyMessage(usize),
    ApplyToRequest(String),
    AutoContextToggled(bool),
    SystemPromptChanged(String),
    NewConversation,
    SelectConversation(usize),
    DeleteConversation(usize),
    QuickAction(QuickAction),
    TabChanged(AiTab),
    MockDescriptionChanged(String),
    MockCountChanged(String),
    MockFormatChanged(MockFormat),
    GenerateMockData,
    MockDataFinished(Result<String, String>),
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
#[allow(dead_code)]
pub enum QuickAction {
    GenerateRequest,
    ExplainResponse,
    GenerateScript,
    GenerateMockData,
    DebugError,
    TransformFormat,
}

impl QuickAction {
    pub fn label(&self) -> &str {
        match self {
            QuickAction::GenerateRequest => "Generate Request",
            QuickAction::ExplainResponse => "Explain Response",
            QuickAction::GenerateScript => "Generate Script",
            QuickAction::GenerateMockData => "Generate Mock Data",
            QuickAction::DebugError => "Debug Error",
            QuickAction::TransformFormat => "Transform",
        }
    }

    pub fn icon(&self) -> Element<'static, Message, Theme, Renderer> {
        match self {
            QuickAction::GenerateRequest => lucide::send().into(),
            QuickAction::ExplainResponse => lucide::info().into(),
            QuickAction::GenerateScript => lucide::code().into(),
            QuickAction::GenerateMockData => lucide::database().into(),
            QuickAction::DebugError => lucide::bug().into(),
            QuickAction::TransformFormat => lucide::repeat().into(),
        }
    }

    pub fn prompt_prefix(&self) -> &str {
        match self {
            QuickAction::GenerateRequest => "Generate an HTTP request for: ",
            QuickAction::ExplainResponse => "Explain this API response and identify any issues: ",
            QuickAction::GenerateScript => "Generate a pre-request JavaScript script that: ",
            QuickAction::GenerateMockData => {
                "Generate realistic mock data for an API endpoint that returns: "
            }
            QuickAction::DebugError => "Help me debug this API error: ",
            QuickAction::TransformFormat => "Transform this data: ",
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
}

#[derive(Debug, Clone)]
pub struct MockDataConfig {
    pub description: String,
    pub count: String,
    pub format: MockFormat,
    pub output: String,
    pub is_generating: bool,
}

impl Default for MockDataConfig {
    fn default() -> Self {
        Self {
            description: String::new(),
            count: "5".to_string(),
            format: MockFormat::Json,
            output: String::new(),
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
}

#[derive(Debug, Clone, Default)]
pub struct AiChatView {
    pub input: String,
    pub messages: Vec<ChatBubble>,
    pub is_streaming: bool,
    pub active_tab: AiTab,
    pub auto_context: bool,
    pub system_prompt: String,
    pub show_settings: bool,
    pub providers: Vec<AiProviderConfig>,
    pub active_provider_index: Option<usize>,
    pub editing_api_key: String,
    pub editing_base_url: String,
    pub editing_model: String,
    pub editing_provider_name: String,
    pub editing_provider_id: Option<i32>,
    pub editing_max_tokens: String,
    pub editing_temperature: String,
    pub selected_provider_type: AiProvider,
    pub available_models: Vec<String>,
    pub is_fetching_models: bool,
    pub last_usage: Option<AiUsage>,
    pub mock_data: MockDataConfig,
    pub error_message: Option<String>,
}

impl AiChatView {
    pub fn new() -> Self {
        Self {
            system_prompt: "You are an expert API development assistant. Help generate requests, \
             explain responses, create scripts, and generate mock data for testing."
                .to_string(),
            available_models: AiProvider::default()
                .known_models()
                .iter()
                .map(|s| s.to_string())
                .collect(),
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

    pub fn finish_streaming(&mut self) {
        self.is_streaming = false;
        if self.messages.last().is_some_and(|last| {
            last.role == AiRole::Assistant && last.is_streaming && last.content.is_empty()
        }) {
            self.messages.pop();
        } else if let Some(last) = self.messages.last_mut() {
            last.is_streaming = false;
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
        let header = self.render_header(c);
        let content = match self.active_tab {
            AiTab::Chat => self.render_chat(c),
            AiTab::MockData => self.render_mock_data(c),
        };

        column![header, rule::horizontal(1), content]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn render_header(&self, _c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let tabs = row![
            button(text("Chat").size(13))
                .style(if self.active_tab == AiTab::Chat {
                    primary_button_style()
                } else {
                    secondary_button_style()
                })
                .on_press(Message::TabChanged(AiTab::Chat)),
            button(text("Mock Data").size(13))
                .style(if self.active_tab == AiTab::MockData {
                    primary_button_style()
                } else {
                    secondary_button_style()
                })
                .on_press(Message::TabChanged(AiTab::MockData)),
        ]
        .spacing(4);

        let settings_btn = button(row![lucide::settings().size(14)].spacing(4))
            .style(ghost_button_style())
            .on_press(Message::ToggleSettings);

        row![
            text("AI Assistant").size(16).font(iced::Font::default()),
            iced::widget::Space::new().width(Length::Fill),
            tabs,
            iced::widget::Space::new().width(Length::Fill),
            settings_btn,
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .padding(iced::Padding::from([8, 12]))
        .into()
    }

    fn render_chat(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        if self.show_settings {
            return self.render_settings(c);
        }

        let provider_info = self.render_provider_bar(c);
        let messages_area = self.render_messages(c);
        let quick_actions = self.render_quick_actions(c);
        let input_area = self.render_input(c);

        column![
            provider_info,
            rule::horizontal(1),
            messages_area,
            quick_actions,
            rule::horizontal(1),
            input_area,
        ]
        .height(Length::Fill)
        .into()
    }

    fn render_provider_bar(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let options = self.provider_options();
        let selected = self
            .active_provider_index
            .and_then(|index| options.iter().find(|option| option.index == index).cloned());

        let provider_picker: Element<'_, Message, Theme, Renderer> = if options.is_empty() {
            text("No provider configured")
                .size(12)
                .color(c.text_secondary)
                .into()
        } else {
            iced::widget::pick_list(options, selected, Message::ActiveProviderSelected)
                .text_size(12)
                .padding(4)
                .into()
        };

        let usage_text = self
            .last_usage
            .as_ref()
            .map(|usage| format!("{} tokens", usage.total_tokens))
            .map(|label| text(label).size(11).color(c.text_muted));

        let context_toggle = button(
            row![
                if self.auto_context {
                    lucide::check().size(12).color(c.success)
                } else {
                    lucide::square().size(12).color(c.text_muted)
                },
                text(if self.auto_context {
                    "Context on"
                } else {
                    "Context off"
                })
                .size(11)
                .color(if self.auto_context {
                    c.text_primary
                } else {
                    c.text_muted
                }),
            ]
            .spacing(4),
        )
        .style(ghost_button_style())
        .on_press(Message::AutoContextToggled(!self.auto_context));

        let clear_btn = button(row![lucide::trash().size(12)].spacing(4))
            .style(ghost_button_style())
            .on_press(Message::ClearChat);

        let mut bar = row![provider_picker]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding(iced::Padding::from([6, 12]));

        if let Some(usage_text) = usage_text {
            bar = bar.push(usage_text);
        }

        bar.push(iced::widget::Space::new().width(Length::Fill))
            .push(context_toggle)
            .push(clear_btn)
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
            .height(Length::Fill)
            .into()
    }

    fn render_empty_state(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let icon = lucide::sparkles().size(48);
        let title = text("AI Assistant").size(20).color(c.text_primary);
        let subtitle = text("Ask me anything about APIs, generate requests, or create mock data")
            .size(13)
            .color(c.text_secondary);

        let tips = column![
            tip_row(
                lucide::send::<Theme, Renderer>().size(12).into(),
                "Generate HTTP requests from descriptions",
                c,
            ),
            tip_row(
                lucide::info::<Theme, Renderer>().size(12).into(),
                "Explain API responses",
                c,
            ),
            tip_row(
                lucide::code::<Theme, Renderer>().size(12).into(),
                "Create pre/post-request scripts",
                c,
            ),
            tip_row(
                lucide::database::<Theme, Renderer>().size(12).into(),
                "Generate mock data for testing",
                c,
            ),
            tip_row(
                lucide::bug::<Theme, Renderer>().size(12).into(),
                "Debug API errors",
                c,
            ),
        ]
        .spacing(6)
        .padding(iced::Padding::from([16, 0]));

        container(
            column![icon, title, subtitle, tips]
                .spacing(12)
                .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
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

        let header = row![role_icon, role_label, timestamp]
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
            if self.has_applyable_request(&msg.content) {
                actions = actions.push(
                    button(row![lucide::arrow_right().size(11), text("Apply").size(10)].spacing(4))
                        .style(accent_button_style())
                        .on_press(Message::ApplyToRequest(msg.content.clone())),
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

    fn has_applyable_request(&self, content: &str) -> bool {
        let upper = content.to_uppercase();
        (upper.contains("GET ")
            || upper.contains("POST ")
            || upper.contains("PUT ")
            || upper.contains("PATCH ")
            || upper.contains("DELETE "))
            && (upper.contains("HTTP/")
                || upper.contains("HTTPS://")
                || upper.contains("CONTENT-TYPE"))
    }

    fn render_quick_actions(&self, _c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        if self.is_streaming {
            return row![].into();
        }

        let actions = vec![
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

        action_row.into()
    }

    fn render_input(&self, _c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let placeholder = if self.is_streaming {
            "AI is thinking..."
        } else {
            "Ask AI anything about APIs..."
        };

        let input = text_input(placeholder, &self.input)
            .on_input(Message::InputChanged)
            .on_submit(Message::SendMessage)
            .size(13)
            .padding(iced::Padding::from([10, 12]));

        let send_btn = if self.is_streaming {
            button(row![lucide::square().size(14)].spacing(4))
                .style(danger_button_style())
                .on_press(Message::StopStreaming)
        } else if self.input.trim().is_empty() {
            button(row![lucide::send().size(14)].spacing(4)).style(disabled_button_style())
        } else {
            button(row![lucide::send().size(14)].spacing(4))
                .style(accent_button_style())
                .on_press(Message::SendMessage)
        };

        row![input, send_btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding(iced::Padding::from([8, 12]))
            .into()
    }

    fn render_settings(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let back_btn = button(row![lucide::arrow_left().size(14), text("Back to Chat")].spacing(4))
            .style(ghost_button_style())
            .on_press(Message::ToggleSettings);

        let title = text("AI Provider Settings").size(16);

        let system_prompt_section = column![
            text("System prompt").size(12).color(c.text_secondary),
            text_input(
                "Extra instructions for the assistant...",
                &self.system_prompt
            )
            .on_input(Message::SystemPromptChanged)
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
                iced::widget::Space::new().width(Length::Fill),
                button(text("Edit").size(11))
                    .style(ghost_button_style())
                    .on_press(Message::EditProvider(idx)),
                button(text("Set Default").size(11))
                    .style(ghost_button_style())
                    .on_press(Message::SetDefaultProvider(idx)),
                button(text("Delete").size(11))
                    .style(danger_button_style())
                    .on_press(Message::DeleteProvider(idx)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding(10);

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
        let add_section = column![
            text(if is_editing {
                "Edit Provider"
            } else {
                "Add New Provider"
            })
            .size(14)
            .color(c.text_primary),
            text("Provider").size(12).color(c.text_secondary),
            iced::widget::pick_list(
                AiProvider::all().to_vec(),
                Some(self.selected_provider_type.clone()),
                Message::ProviderSelected,
            ),
            text("Name").size(12).color(c.text_secondary),
            text_input("My OpenAI", &self.editing_provider_name)
                .on_input(Message::ProviderNameChanged)
                .size(13)
                .padding(8),
            text("API Key").size(12).color(c.text_secondary),
            text_input("sk-...", &self.editing_api_key)
                .on_input(Message::ApiKeyChanged)
                .size(13)
                .padding(8)
                .secure(true),
            text("Base URL").size(12).color(c.text_secondary),
            text_input("https://api.openai.com/v1", &self.editing_base_url)
                .on_input(Message::BaseUrlChanged)
                .size(13)
                .padding(8),
            text("Model").size(12).color(c.text_secondary),
            {
                let model_input: Element<'_, Message, Theme, Renderer> =
                    if self.available_models.is_empty() {
                        text_input("gpt-4o", &self.editing_model)
                            .on_input(Message::ModelChanged)
                            .size(13)
                            .padding(8)
                            .into()
                    } else {
                        iced::widget::pick_list(
                            self.available_models.clone(),
                            Some(self.editing_model.clone()),
                            Message::ModelChanged,
                        )
                        .into()
                    };
                model_input
            },
            row![
                {
                    let fetch_label = if self.is_fetching_models {
                        "Fetching..."
                    } else {
                        "Fetch models"
                    };
                    let fetch_button =
                        button(row![lucide::refresh_cw().size(13), text(fetch_label)].spacing(4))
                            .style(ghost_button_style());
                    if self.is_fetching_models {
                        fetch_button
                    } else {
                        fetch_button.on_press(Message::FetchModels)
                    }
                },
                iced::widget::Space::new().width(Length::Fill),
            ]
            .align_y(Alignment::Center),
            text("Max tokens").size(12).color(c.text_secondary),
            text_input("8192", &self.editing_max_tokens)
                .on_input(Message::MaxTokensChanged)
                .size(13)
                .padding(8),
            text("Temperature").size(12).color(c.text_secondary),
            text_input("0.7", &self.editing_temperature)
                .on_input(Message::TemperatureChanged)
                .size(13)
                .padding(8),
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
                .style(accent_button_style())
                .on_press(Message::SaveProviderConfig),
                if is_editing {
                    button(text("Cancel").size(12))
                        .style(ghost_button_style())
                        .on_press(Message::CancelEditProvider)
                } else {
                    button(text("Cancel").size(12)).style(ghost_button_style())
                },
            ]
            .spacing(8),
        ]
        .spacing(6)
        .padding(12);

        scrollable(
            column![
                back_btn,
                title,
                system_prompt_section,
                rule::horizontal(1),
                providers_list,
                rule::horizontal(1),
                add_section,
            ]
            .spacing(12)
            .padding(16),
        )
        .height(Length::Fill)
        .into()
    }

    fn render_mock_data(&self, c: ThemePalette) -> Element<'_, Message, Theme, Renderer> {
        let description_input = text_input(
            "Describe the data shape... (e.g. 'user profiles with name, email, avatar, created_at')",
            &self.mock_data.description,
        )
        .on_input(Message::MockDescriptionChanged)
        .size(13)
        .padding(10)
        .width(Length::Fill);

        let count_input = text_input("Count", &self.mock_data.count)
            .on_input(Message::MockCountChanged)
            .size(13)
            .padding(8)
            .width(Length::Fixed(80.0));

        let format_picker = iced::widget::pick_list(
            MockFormat::all().to_vec(),
            Some(self.mock_data.format),
            Message::MockFormatChanged,
        );

        let generate_btn = if self.mock_data.is_generating || self.mock_data.description.is_empty()
        {
            button(row![lucide::loader().size(14), text("Generate")].spacing(4))
                .style(disabled_button_style())
        } else {
            button(row![lucide::sparkles().size(14), text("Generate Mock Data")].spacing(4))
                .style(accent_button_style())
                .on_press(Message::GenerateMockData)
        };

        let config_row = row![count_input, format_picker, generate_btn]
            .spacing(8)
            .align_y(Alignment::Center);

        let output: Element<'_, Message, Theme, Renderer> = if self.mock_data.output.is_empty() {
            container(
                column![
                    lucide::database::<Theme, Renderer>().size(32),
                    text("Generated mock data will appear here").size(13),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        } else {
            scrollable(
                column![text(&self.mock_data.output).size(12).color(c.text_primary)].padding(12),
            )
            .height(Length::Fill)
            .into()
        };

        column![
            column![
                text("Mock Data Generator").size(14),
                text("Describe your data and AI will generate realistic mock data for testing")
                    .size(12)
                    .color(c.text_secondary),
            ]
            .spacing(4),
            description_input,
            config_row,
            rule::horizontal(1),
            output,
        ]
        .spacing(10)
        .padding(16)
        .height(Length::Fill)
        .into()
    }
}

fn tip_row<'a>(
    icon: Element<'a, Message, Theme, Renderer>,
    label: &'a str,
    c: ThemePalette,
) -> Element<'a, Message, Theme, Renderer> {
    row![icon, text(label).size(12).color(c.text_secondary)]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

fn primary_button_style<'a>() -> button::StyleFn<'a, Theme> {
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

fn secondary_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, _status: button::Status| {
        let c = theme::palette(theme);
        button::Style {
            background: Some(iced::Background::Color(c.bg_light)),
            text_color: c.text_secondary,
            border: iced::Border::default().rounded(6),
            ..Default::default()
        }
    })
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

fn disabled_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, _status: button::Status| {
        let c = theme::palette(theme);
        button::Style {
            background: Some(iced::Background::Color(c.bg_medium)),
            text_color: c.text_dim,
            border: iced::Border::default().rounded(6),
            ..Default::default()
        }
    })
}

fn danger_button_style<'a>() -> button::StyleFn<'a, Theme> {
    Box::new(|theme: &Theme, _status: button::Status| {
        let c = theme::palette(theme);
        button::Style {
            background: Some(iced::Background::Color(c.error_dim)),
            text_color: c.error,
            border: iced::Border::default().rounded(6),
            ..Default::default()
        }
    })
}
