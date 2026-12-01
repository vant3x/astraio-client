use crate::ai::context::MAX_HISTORY_MESSAGES;
use crate::ai::types::{AiChatMessage, AiChatRequest, AiProviderConfig, AiRole};
use crate::ai::{provider::AiProviderAdapter, service};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::message::{Protocol, View};
use crate::ui::views::ai_chat_view;
use iced::widget::{operation, text_editor};
use iced::Task;
use std::sync::Arc;

pub fn handle_message(app: &mut AstraioApp, message: ai_chat_view::Message) -> Task<Message> {
    match message {
        ai_chat_view::Message::EditPrompt(action) => {
            app.ai_view.input.perform(action);
            Task::none()
        }
        ai_chat_view::Message::SendMessage => handle_send(app),
        ai_chat_view::Message::StopStreaming => {
            app.ai_stream.clear();
            app.ai_view.finish_streaming(true);
            Task::none()
        }
        ai_chat_view::Message::ReceiveStreamChunk(chunk) => {
            app.ai_view.append_stream_chunk(&chunk);
            follow_chat(app)
        }
        ai_chat_view::Message::ReceiveUsage(usage) => {
            app.ai_view.set_usage(usage);
            Task::none()
        }
        ai_chat_view::Message::ReceiveStreamEnd => {
            if app
                .ai_view
                .messages
                .last()
                .is_some_and(|message| message.content.is_empty())
            {
                finish_with_error(app, "The provider returned no text. Try a different model or increase Max tokens in Settings.".into());
            } else {
                app.ai_view.finish_streaming(false);
            }
            follow_chat(app)
        }
        ai_chat_view::Message::ReceiveError(error) => {
            finish_with_error(app, actionable_ai_error(&error));
            follow_chat(app)
        }
        ai_chat_view::Message::ProviderSelected(provider) => {
            if app.ai_view.selected_provider_type == provider {
                return Task::none();
            }
            invalidate_settings_task(app);
            app.ai_view.editing_api_key.clear();
            app.ai_view.selected_provider_type = provider.clone();
            app.ai_view.editing_base_url = provider.default_base_url().to_string();
            app.ai_view.editing_model = provider.default_model().to_string();
            app.ai_view.editing_provider_name = provider.to_string();
            app.ai_view.api_key_saved = app
                .ai_view
                .editing_provider_id
                .and_then(|id| {
                    app.ai_view
                        .providers
                        .iter()
                        .find(|config| config.id == Some(id) && config.provider == provider)
                })
                .is_some_and(|config| saved_api_key(app, config).ok().flatten().is_some());
            app.ai_view.provider_test_status = None;
            app.ai_view.available_models = provider
                .known_models()
                .iter()
                .map(|s| s.to_string())
                .collect();
            Task::none()
        }
        ai_chat_view::Message::ActiveProviderSelected(option) => {
            if option.index < app.ai_view.providers.len() {
                app.ai_view.active_provider_index = Some(option.index);
                app.ai_view.error_message = None;
            }
            Task::none()
        }
        ai_chat_view::Message::ModelChanged(model) => {
            invalidate_settings_task(app);
            app.ai_view.editing_model = model;
            app.ai_view.provider_test_status = None;
            Task::none()
        }
        ai_chat_view::Message::ApiKeyChanged(ai_chat_view::ApiKeyInput(key)) => {
            invalidate_settings_task(app);
            app.ai_view.editing_api_key = key;
            app.ai_view.provider_test_status = None;
            Task::none()
        }
        ai_chat_view::Message::PasteApiKey if in_provider_settings(app) => {
            let revision = app.ai_view.settings_revision;
            iced::clipboard::read().map(move |text| {
                Message::AiMsg(ai_chat_view::Message::ApiKeyPasted(
                    revision,
                    text.map(ai_chat_view::ApiKeyInput),
                ))
            })
        }
        ai_chat_view::Message::ApiKeyPasted(revision, text)
            if in_provider_settings(app) && revision == app.ai_view.settings_revision =>
        {
            let Some(key) = text.as_ref().and_then(|text| clipboard_api_key(&text.0)) else {
                app.toast_manager
                    .warning("Copy a single-line API key to the clipboard and try again.");
                return Task::none();
            };
            invalidate_settings_task(app);
            app.ai_view.editing_api_key = key.to_owned();
            app.ai_view.provider_test_status = None;
            operation::focus(ai_chat_view::API_KEY_INPUT_ID).chain(operation::move_cursor_to_end(
                ai_chat_view::API_KEY_INPUT_ID,
            ))
        }
        ai_chat_view::Message::PasteApiKey | ai_chat_view::Message::ApiKeyPasted(..) => {
            Task::none()
        }
        ai_chat_view::Message::BaseUrlChanged(url) => {
            invalidate_settings_task(app);
            app.ai_view.editing_base_url = url;
            app.ai_view.provider_test_status = None;
            Task::none()
        }
        ai_chat_view::Message::ProviderNameChanged(name) => {
            app.ai_view.editing_provider_name = name;
            Task::none()
        }
        ai_chat_view::Message::MaxTokensChanged(value) => {
            invalidate_settings_task(app);
            app.ai_view.editing_max_tokens = value;
            app.ai_view.provider_test_status = None;
            Task::none()
        }
        ai_chat_view::Message::TemperatureChanged(value) => {
            invalidate_settings_task(app);
            app.ai_view.editing_temperature = value;
            app.ai_view.provider_test_status = None;
            Task::none()
        }
        ai_chat_view::Message::FetchModels => handle_fetch_models(app),
        ai_chat_view::Message::ModelsFetched(revision, result) => {
            if revision != app.ai_view.settings_revision {
                return Task::none();
            }
            app.ai_view.is_fetching_models = false;
            app.ai_view.settings_task = None;
            match result {
                Ok(models) if !models.is_empty() => {
                    let current = &app.ai_view.editing_model;
                    if current.is_empty()
                        || (current == app.ai_view.selected_provider_type.default_model()
                            && !models.contains(current))
                    {
                        let preferred = app
                            .ai_view
                            .selected_provider_type
                            .known_models()
                            .iter()
                            .find_map(|known| models.iter().find(|model| model == known));
                        app.ai_view.editing_model = preferred.unwrap_or(&models[0]).clone();
                    }
                    let count = models.len();
                    app.ai_view.available_models = models;
                    app.toast_manager.success(format!("Loaded {count} models"));
                }
                Ok(_) => {
                    app.toast_manager.warning("The provider returned no models");
                }
                Err(error) => {
                    app.toast_manager.error(format!(
                        "Could not fetch models: {}",
                        actionable_ai_error(&error)
                    ));
                }
            }
            Task::none()
        }
        ai_chat_view::Message::CancelFetchModels => {
            if app.ai_view.is_fetching_models {
                invalidate_settings_task(app);
            }
            Task::none()
        }
        ai_chat_view::Message::TestProviderConnection => handle_test_provider_connection(app),
        ai_chat_view::Message::ProviderConnectionFinished(revision, result) => {
            if revision != app.ai_view.settings_revision {
                return Task::none();
            }
            app.ai_view.is_testing_provider = false;
            app.ai_view.settings_task = None;
            let result = result.map_err(|error| actionable_ai_error(&error));
            app.ai_view.provider_test_status = Some(result.clone());
            match result {
                Ok(()) => app.toast_manager.success("Connection test succeeded"),
                Err(error) => app.toast_manager.error(error),
            }
            Task::none()
        }
        ai_chat_view::Message::ToggleSettings => {
            app.ai_view.show_settings = !app.ai_view.show_settings;
            if !app.ai_view.show_settings {
                reset_provider_form(app);
            }
            Task::none()
        }
        ai_chat_view::Message::BackToMainApp => {
            app.active_protocol = Protocol::Http;
            Task::none()
        }
        ai_chat_view::Message::SaveProviderConfig => handle_save_provider(app),
        ai_chat_view::Message::EditProvider(idx) => {
            let Some(config) = app.ai_view.providers.get(idx).cloned() else {
                return Task::none();
            };

            invalidate_settings_task(app);
            app.ai_view.deleting_provider_id = None;
            app.ai_view.editing_provider_id = config.id;
            app.ai_view.selected_provider_type = config.provider.clone();
            app.ai_view.editing_provider_name = config.name.clone();
            app.ai_view.editing_base_url = config.base_url.clone();
            app.ai_view.editing_model = config.model.clone();
            app.ai_view.editing_max_tokens = config.max_tokens.to_string();
            app.ai_view.editing_temperature = config.temperature.to_string();
            app.ai_view.editing_api_key.clear();
            let key = saved_api_key(app, &config);
            app.ai_view.api_key_saved = key.as_ref().is_ok_and(|key| key.is_some());
            app.ai_view.provider_test_status = key.err().map(Err);
            app.ai_view.available_models = config
                .provider
                .known_models()
                .iter()
                .map(|model| model.to_string())
                .collect();
            app.ai_view.show_settings = true;
            Task::none()
        }
        ai_chat_view::Message::CancelEditProvider => {
            reset_provider_form(app);
            Task::none()
        }
        ai_chat_view::Message::SetDefaultProvider(idx) => set_default_provider(app, idx),
        ai_chat_view::Message::AskDeleteProvider(id) => {
            app.ai_view.deleting_provider_id = Some(id);
            Task::none()
        }
        ai_chat_view::Message::CancelDeleteProvider => {
            app.ai_view.deleting_provider_id = None;
            Task::none()
        }
        ai_chat_view::Message::DeleteProvider(id) => delete_provider(app, id),
        ai_chat_view::Message::ClearChat => {
            app.ai_stream.clear();
            app.ai_view.is_streaming = false;
            app.ai_view.messages.clear();
            app.ai_view.last_usage = None;
            app.ai_view.error_message = None;
            app.ai_view.follow_chat = true;
            app.ai_view.auto_context = false;
            app.ai_view.show_context_preview = false;
            app.ai_view.context_attachment = None;
            operation::focus(ai_chat_view::COMPOSER_ID)
        }
        ai_chat_view::Message::ChatScrolled(at_end) => {
            app.ai_view.follow_chat = at_end;
            Task::none()
        }
        ai_chat_view::Message::JumpToLatest => {
            app.ai_view.follow_chat = true;
            follow_chat(app)
        }
        ai_chat_view::Message::CopyMessage(idx) => app
            .ai_view
            .messages
            .get(idx)
            .map_or_else(Task::none, |msg| {
                iced::clipboard::write(msg.content.clone())
            }),
        ai_chat_view::Message::ApplyToRequest(idx) => {
            let Some(request) = app
                .ai_view
                .messages
                .get(idx)
                .and_then(|msg| parse_http_request_from_ai(&msg.content))
            else {
                return Task::none();
            };
            open_request(app, request)
        }
        ai_chat_view::Message::AutoContextToggled(enabled) => {
            app.ai_view.auto_context = enabled;
            app.ai_view.show_context_preview = enabled;
            capture_context(app);
            Task::none()
        }
        ai_chat_view::Message::RefreshContext => {
            app.ai_view.show_context_preview = app.ai_view.auto_context;
            capture_context(app);
            Task::none()
        }
        ai_chat_view::Message::ToggleContextPreview => {
            app.ai_view.show_context_preview = !app.ai_view.show_context_preview;
            Task::none()
        }
        ai_chat_view::Message::ContextUrlToggled(enabled) => {
            app.ai_view.context_include_url = enabled;
            capture_context(app);
            Task::none()
        }
        ai_chat_view::Message::ContextHeadersToggled(enabled) => {
            app.ai_view.context_include_headers = enabled;
            capture_context(app);
            Task::none()
        }
        ai_chat_view::Message::ContextBodiesToggled(enabled) => {
            app.ai_view.context_include_bodies = enabled;
            capture_context(app);
            Task::none()
        }
        ai_chat_view::Message::ContextEnvironmentToggled(enabled) => {
            app.ai_view.context_include_environment = enabled;
            capture_context(app);
            Task::none()
        }
        ai_chat_view::Message::SystemPromptChanged(prompt) => {
            app.ai_view.system_prompt = prompt;
            Task::none()
        }
        ai_chat_view::Message::QuickAction(action) => handle_quick_action(app, action),
        ai_chat_view::Message::TabChanged(tab) => {
            app.ai_view.active_tab = tab;
            Task::none()
        }
        ai_chat_view::Message::MockDescriptionChanged(text) => {
            app.ai_view.mock_data.description = text;
            Task::none()
        }
        ai_chat_view::Message::MockCountChanged(text) => {
            app.ai_view.mock_data.count = text;
            Task::none()
        }
        ai_chat_view::Message::MockFormatChanged(format) => {
            app.ai_view.mock_data.format = format;
            Task::none()
        }
        ai_chat_view::Message::GenerateMockData => handle_generate_mock_data(app),
        ai_chat_view::Message::MockDataFinished(format, result) => {
            app.ai_view.mock_data.is_generating = false;
            match result {
                Ok(content) => {
                    app.ai_view.mock_data.output = content;
                    app.ai_view.mock_data.output_format = format;
                }
                Err(error) => app.ai_view.mock_data.error = Some(error),
            }
            Task::none()
        }
        ai_chat_view::Message::CopyMockData => {
            iced::clipboard::write(app.ai_view.mock_data.output.clone())
        }
        ai_chat_view::Message::OpenMockAsRequest => {
            let mock = &app.ai_view.mock_data;
            open_request(
                app,
                (
                    "POST".into(),
                    String::new(),
                    Some(vec![(
                        "Content-Type".into(),
                        mock.output_format.content_type().into(),
                    )]),
                    Some(mock.output.clone()),
                ),
            )
        }
    }
}

fn in_provider_settings(app: &AstraioApp) -> bool {
    app.current_view == View::Main
        && app.active_protocol == Protocol::Ai
        && app.ai_view.show_settings
}

fn clipboard_api_key(text: &str) -> Option<&str> {
    let key = text.trim();
    (!key.is_empty() && !key.contains(|c: char| c.is_whitespace() || c.is_control())).then_some(key)
}

fn invalidate_settings_task(app: &mut AstraioApp) {
    app.ai_view.settings_revision += 1;
    if let Some(task) = app.ai_view.settings_task.take() {
        task.abort();
    }
    app.ai_view.is_fetching_models = false;
    app.ai_view.is_testing_provider = false;
}

fn follow_chat(app: &AstraioApp) -> Task<Message> {
    if app.ai_view.follow_chat {
        operation::snap_to_end(ai_chat_view::MESSAGES_ID)
    } else {
        Task::none()
    }
}

fn finish_with_error(app: &mut AstraioApp, error: String) {
    app.ai_view.finish_streaming(true);
    if app.ai_view.input.text().trim().is_empty() {
        if let Some(user) = app
            .ai_view
            .messages
            .iter()
            .rev()
            .find(|m| m.role == AiRole::User)
        {
            app.ai_view.input = text_editor::Content::with_text(&user.content);
        }
    }
    app.ai_view.error_message = Some(error);
}

fn handle_send(app: &mut AstraioApp) -> Task<Message> {
    let input = app.ai_view.input.text();
    let input = input.trim();
    if input.is_empty()
        || app.ai_view.is_streaming
        || app.ai_view.show_settings
        || app.ai_view.active_tab != ai_chat_view::AiTab::Chat
    {
        return Task::none();
    }

    let (config, adapter) = match active_provider(app) {
        Ok(provider) => provider,
        Err(error) => {
            app.ai_view.error_message = Some(error);
            return Task::none();
        }
    };

    let history = build_history(&app.ai_view.messages);
    let empty = crate::ai::context::AiContext::new();
    let context = app
        .ai_view
        .context_attachment
        .as_ref()
        .map_or(&empty, |attachment| &attachment.context);
    let messages = context.build_messages(Some(&app.ai_view.system_prompt), input, &history);
    app.ai_view.input = text_editor::Content::new();
    app.ai_view.add_message(AiRole::User, input.to_owned(), 0);
    app.ai_view.start_streaming();
    app.ai_view.follow_chat = true;

    let request = AiChatRequest {
        model: config.model,
        messages,
        max_tokens: Some(config.max_tokens),
        temperature: Some(config.temperature),
        stream: true,
    };
    let stream_id = app.ai_stream.begin();

    let (task, handle) = Task::perform(
        async move { adapter.chat_stream(request).await },
        move |result| match result {
            Ok(rx) => {
                let wrapped = std::sync::Arc::new(tokio::sync::Mutex::new(Some(rx)));
                Message::AiStreamReady(stream_id, wrapped)
            }
            Err(error) => Message::AiStreamUpdate(
                stream_id,
                ai_chat_view::Message::ReceiveError(error.to_string()),
            ),
        },
    )
    .abortable();
    app.ai_stream.connection_task = Some(handle);
    Task::batch([
        task,
        follow_chat(app),
        operation::focus(ai_chat_view::COMPOSER_ID),
    ])
}

pub(super) fn explain_http_response(app: &mut AstraioApp, index: usize) -> Task<Message> {
    app.active_request_tab_index = index;
    app.active_protocol = Protocol::Ai;
    app.current_view = View::Main;
    if app.ai_view.show_settings {
        reset_provider_form(app);
        app.ai_view.show_settings = false;
    }
    app.ai_view.active_tab = ai_chat_view::AiTab::Chat;
    attach_response_context(app);
    set_prompt_if_empty(
        app,
        "Explain the latest HTTP response and suggest next steps.",
    );
    operation::focus(ai_chat_view::COMPOSER_ID)
}

fn attach_response_context(app: &mut AstraioApp) {
    app.ai_view.auto_context = true;
    app.ai_view.context_include_bodies = true;
    app.ai_view.show_context_preview = true;
    capture_context(app);
}

fn set_prompt_if_empty(app: &mut AstraioApp, prompt: &str) {
    if app.ai_view.input.text().trim().is_empty() {
        app.ai_view.input = text_editor::Content::with_text(prompt);
        app.ai_view
            .input
            .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
    }
}

fn handle_quick_action(app: &mut AstraioApp, action: ai_chat_view::QuickAction) -> Task<Message> {
    use ai_chat_view::QuickAction;
    let has_response = app
        .request_tabs
        .get(app.active_request_tab_index)
        .is_some_and(|tab| tab.last_response.is_some());

    let prompt = match action {
        QuickAction::GenerateRequest => "Generate an HTTP request for ",
        QuickAction::ExplainResponse if has_response => {
            attach_response_context(app);
            "Explain the latest HTTP response and suggest next steps."
        }
        QuickAction::ExplainResponse => "Explain this HTTP response:\n",
        QuickAction::GenerateScript => "Generate a pre-request JavaScript script that ",
        QuickAction::GenerateMockData => {
            app.ai_view.active_tab = ai_chat_view::AiTab::MockData;
            return Task::none();
        }
        QuickAction::DebugError if has_response => {
            attach_response_context(app);
            "Help me debug the latest HTTP response. What should I check first?"
        }
        QuickAction::DebugError => "Help me debug this API error:\n",
    };
    set_prompt_if_empty(app, prompt);
    operation::focus(ai_chat_view::COMPOSER_ID)
}

fn open_request(
    app: &mut AstraioApp,
    (method, url, headers, body): ParsedRequest,
) -> Task<Message> {
    use crate::ui::views::http_request_view::{
        ContentType, HttpRequestView, Message as HttpMessage, TabId,
    };
    let mut tab = HttpRequestView {
        method,
        request_config: app.global_config.request_config.clone(),
        highlighter_theme: app.app_settings_view.highlighter_theme,
        sessions: crate::persistence::database::load_sessions(&app.db_conn).unwrap_or_default(),
        ..Default::default()
    };
    tab.update(HttpMessage::UrlInputChanged(url));
    if let Some(headers) = headers {
        if let Some((_, mime)) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            let mime = mime.to_ascii_lowercase();
            tab.request_content_type = if mime.contains("json") {
                ContentType::Json
            } else if mime.contains("xml") {
                ContentType::Xml
            } else if mime.starts_with("text/html") {
                ContentType::Html
            } else {
                ContentType::Text
            };
        }
        tab.headers_editor.set_pairs(headers);
    }
    if let Some(body) = body {
        tab.body_input = text_editor::Content::with_text(&body);
        tab.active_tab = TabId::Body;
    }
    app.request_tabs.push(tab);
    app.active_request_tab_index = app.request_tabs.len() - 1;
    app.active_protocol = Protocol::Http;
    app.current_view = View::Main;
    app.sync_cookie_data_to_tabs();
    app.toast_manager.success("Opened a new request draft");
    operation::snap_to_end(super::super::view_render::REQUEST_TABS_SCROLL)
}

type ParsedRequest = (
    String,
    String,
    Option<Vec<(String, String)>>,
    Option<String>,
);

pub(crate) fn parse_http_request_from_ai(content: &str) -> Option<ParsedRequest> {
    let mut lines = content.lines();
    let (method, url, fenced) = loop {
        let line = lines.next()?.trim();
        if matches!(line, "```http" | "```https" | "```") {
            let mut block = lines
                .by_ref()
                .take_while(|line| !line.trim().starts_with("```"));
            let first = block.find(|line| !line.trim().is_empty());
            if let Some((method, url)) = first.and_then(|line| parse_request_line(line.trim())) {
                return Some(parse_request_body(method, url, block));
            }
            block.for_each(drop);
        } else if line.starts_with("```") {
            lines
                .by_ref()
                .take_while(|line| !line.trim().starts_with("```"))
                .for_each(drop);
        } else if let Some((method, url)) = parse_request_line(line) {
            break (
                method,
                url,
                lines.take_while(|line| !line.trim().starts_with("```")),
            );
        }
    };
    Some(parse_request_body(method, url, fenced))
}

fn parse_request_body<'a>(
    method: String,
    url: String,
    lines: impl Iterator<Item = &'a str>,
) -> ParsedRequest {
    let mut headers = Vec::new();
    let mut body = Vec::new();
    let mut in_body = false;
    for line in lines {
        if in_body {
            body.push(line);
        } else if line.trim().is_empty() {
            in_body = true;
        } else if let Some(header) = parse_header_line(line) {
            headers.push(header);
        } else {
            in_body = true;
            body.push(line);
        }
    }
    let body = body.join("\n");
    let body = body.trim_end();
    (
        method,
        url,
        (!headers.is_empty()).then_some(headers),
        (!body.is_empty()).then(|| body.to_owned()),
    )
}

fn parse_request_line(line: &str) -> Option<(String, String)> {
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();

    if !matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" | "TRACE"
    ) {
        return None;
    }

    let url = parts.next()?;
    if parts.next().is_some_and(|version| {
        !matches!(
            version,
            "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/2.0" | "HTTP/3"
        )
    }) || parts.next().is_some()
    {
        return None;
    }
    let parsed = reqwest::Url::parse(url).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| (method, url.to_owned()))
}

fn parse_header_line(line: &str) -> Option<(String, String)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();

    let value = value.trim();
    http::header::HeaderName::from_bytes(key.as_bytes()).ok()?;
    http::header::HeaderValue::from_str(value).ok()?;
    Some((key.to_owned(), value.to_owned()))
}

fn capture_context(app: &mut AstraioApp) {
    app.ai_view.context_attachment = build_context(app).map(|context| {
        let preview = context.workspace_prompt();
        let preview = if preview.trim().is_empty() {
            "No context is available for this tab.".into()
        } else {
            preview
        };
        ai_chat_view::ContextAttachment { context, preview }
    });
}

fn build_context(app: &AstraioApp) -> Option<crate::ai::context::AiContext> {
    use crate::ai::context::{secret_values_from_headers, AiContext};
    use crate::http_client::response::BodyEncoding;
    use crate::persistence::redact::{is_sensitive_header_name, is_sensitive_query_name};

    if !app.ai_view.auto_context {
        return None;
    }
    let mut context = AiContext::new();
    if let Some(tab) = app.request_tabs.get(app.active_request_tab_index) {
        context.method = Some(tab.method.clone());
        if app.ai_view.context_include_url && !tab.url_input.trim().is_empty() {
            context.url = Some(tab.url_input.clone());
        }

        context.known_secrets.extend(tab.auth.secret_values());
        context.known_secrets.extend(
            tab.headers_editor
                .entries
                .iter()
                .chain(&tab.params_editor.entries)
                .filter(|entry| entry.secret || is_sensitive_header_name(&entry.key))
                .map(|entry| entry.value.clone()),
        );
        let headers: Vec<_> = tab
            .headers_editor
            .entries
            .iter()
            .filter(|entry| !entry.key.trim().is_empty())
            .map(|entry| (entry.key.clone(), entry.value.clone()))
            .collect();
        context
            .known_secrets
            .extend(secret_values_from_headers(&headers));
        if app.ai_view.context_include_headers {
            context.request_headers = tab
                .headers_editor
                .entries
                .iter()
                .filter(|entry| !entry.key.trim().is_empty())
                .map(|entry| {
                    (
                        entry.key.clone(),
                        if entry.secret {
                            "__redacted__".into()
                        } else {
                            entry.value.clone()
                        },
                    )
                })
                .collect();
        }

        if app.ai_view.context_include_bodies
            && tab.body_type == crate::ui::views::http_request_view::BodyType::Text
        {
            context.request_body = Some(tab.body_input.text());
        }
        if let Some(response) = &tab.last_response {
            context.response_status = Some(response.status);
            context
                .known_secrets
                .extend(secret_values_from_headers(&response.headers));
            if app.ai_view.context_include_url {
                context.response_url = Some(response.url.clone());
            }
            if app.ai_view.context_include_headers {
                context.response_headers = response.headers.clone();
            }
            if app.ai_view.context_include_bodies && response.body_encoding == BodyEncoding::Text {
                context.response_body = Some(response.body.clone());
            }
        }
    }

    if let Some(env) = &app.active_environment {
        context.known_secrets.extend(
            env.variables
                .iter()
                .filter(|(key, _)| env.secret_keys.contains(key) || is_sensitive_query_name(key))
                .map(|(_, value)| value.clone()),
        );
        if app.ai_view.context_include_environment {
            let vars: Vec<_> = env
                .variables
                .iter()
                .filter(|(key, _)| !env.secret_keys.contains(key) && !is_sensitive_query_name(key))
                .cloned()
                .collect();
            if !vars.is_empty() {
                context = context.with_environment_owned(env.name.clone(), vars);
            }
        }
    }
    for collection in &app.collection_view.collections {
        context.known_secrets.extend(
            collection
                .variables
                .iter()
                .filter(|(key, _)| {
                    collection.secret_keys.contains(key) || is_sensitive_query_name(key)
                })
                .map(|(_, value)| value.clone()),
        );
    }

    Some(context)
}

fn build_history(messages: &[ai_chat_view::ChatBubble]) -> Vec<AiChatMessage> {
    let mut history: Vec<_> = messages
        .iter()
        .rev()
        .filter(|m| !m.content.is_empty() && !m.is_streaming && !m.interrupted)
        .take(MAX_HISTORY_MESSAGES)
        .map(|m| AiChatMessage {
            role: m.role.clone(),
            content: m.content.clone(),
        })
        .collect();
    history.reverse();
    history
}

pub(super) fn active_provider(
    app: &AstraioApp,
) -> Result<(AiProviderConfig, Arc<dyn AiProviderAdapter>), String> {
    let config = app
        .ai_view
        .active_provider_index
        .and_then(|idx| app.ai_view.providers.get(idx))
        .ok_or("Add an AI provider in AI Settings.")?;
    if !valid_provider_config(config) {
        return Err("Review the selected provider's endpoint, model, and generation settings in AI Settings.".into());
    }
    let key = match saved_api_key(app, config) {
        Ok(key) => key,
        Err(error) if !config.provider.requires_api_key() => {
            log::debug!("{error}");
            None
        }
        Err(error) => return Err(error),
    };
    if config.provider.requires_api_key() && key.is_none() {
        return Err(format!(
            "Add an API key for {} in AI Settings.",
            config.name
        ));
    }
    Ok((
        config.clone(),
        service::create_adapter(config, key.as_deref()),
    ))
}

fn saved_api_key(app: &AstraioApp, config: &AiProviderConfig) -> Result<Option<String>, String> {
    service::load_api_key(&app.secret_store, config)
        .map(|key| key.filter(|key| !key.trim().is_empty()))
        .map_err(|_| {
            format!(
                "Could not read the API key for {} from the system keychain.",
                config.name
            )
        })
}

fn is_secure_base_url(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url) else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    match url.scheme() {
        "https" => true,
        "http" => url
            .host_str()
            .is_some_and(|host| matches!(host, "127.0.0.1" | "localhost" | "[::1]")),
        _ => false,
    }
}

fn provider_endpoint_matches(provider: &crate::ai::types::AiProvider, base_url: &str) -> bool {
    if matches!(
        provider,
        crate::ai::types::AiProvider::Custom | crate::ai::types::AiProvider::Ollama
    ) {
        return true;
    }
    reqwest::Url::parse(provider.default_base_url())
        .ok()
        .zip(reqwest::Url::parse(base_url).ok())
        .is_some_and(|(expected, actual)| expected.host_str() == actual.host_str())
}

fn valid_provider_config(config: &AiProviderConfig) -> bool {
    !config.model.trim().is_empty()
        && (1..=200_000).contains(&config.max_tokens)
        && config.temperature.is_finite()
        && (0.0..=2.0).contains(&config.temperature)
        && is_secure_base_url(&config.base_url)
        && (!config.provider.requires_api_key()
            || provider_endpoint_matches(&config.provider, &config.base_url))
}

fn actionable_ai_error(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if lower.contains("401") || lower.contains("unauthorized") || lower.contains("invalid api key")
    {
        format!("{error}. Check the API key and confirm it belongs to this provider.")
    } else if lower.contains("403") || lower.contains("forbidden") {
        format!("{error}. Check key permissions, billing, and model access.")
    } else if lower.contains("404") || lower.contains("not found") {
        format!("{error}. Check the Base URL path and model ID; some providers require /v1.")
    } else if lower.contains("connect") || lower.contains("dns") || lower.contains("request failed")
    {
        format!("{error}. Check the Base URL, network connection, proxy, and TLS certificate.")
    } else if lower.contains("429") || lower.contains("rate limit") {
        format!("{error}. Wait briefly, then check provider quota and rate limits.")
    } else {
        format!("{error}. Check Base URL, API key, model ID, and provider availability.")
    }
}

fn editing_api_key(app: &AstraioApp) -> Result<Option<String>, String> {
    let entered = app.ai_view.editing_api_key.trim();
    if !entered.is_empty() {
        return clipboard_api_key(entered)
            .map(|key| Some(key.to_owned()))
            .ok_or_else(|| "Enter a single-line API key without spaces.".into());
    }
    let provider = &app.ai_view.selected_provider_type;
    let existing = app.ai_view.editing_provider_id.and_then(|id| {
        app.ai_view
            .providers
            .iter()
            .find(|config| config.id == Some(id) && &config.provider == provider)
    });
    let key = match existing {
        Some(config) => saved_api_key(app, config)?,
        None => None,
    };
    if provider.requires_api_key() && key.is_none() {
        return Err(format!("Enter an API key for {provider}."));
    }
    Ok(key)
}

fn provider_form_config(app: &AstraioApp) -> Result<AiProviderConfig, String> {
    let view = &app.ai_view;
    let max_tokens = view
        .editing_max_tokens
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|value| (1..=200_000).contains(value))
        .ok_or("Max tokens must be between 1 and 200,000.")?;
    let temperature = view
        .editing_temperature
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| (0.0..=2.0).contains(value))
        .ok_or("Temperature must be between 0 and 2.")?;
    let mut config = provider_form_endpoint(app)?;
    if config.model.is_empty() {
        return Err("Enter a model ID or select a model.".into());
    }
    config.max_tokens = max_tokens;
    config.temperature = temperature;
    Ok(config)
}

fn provider_form_endpoint(app: &AstraioApp) -> Result<AiProviderConfig, String> {
    let view = &app.ai_view;
    let base_url = view
        .editing_base_url
        .trim()
        .trim_end_matches('/')
        .to_owned();
    if !is_secure_base_url(&base_url) {
        return Err("Enter an HTTPS API base URL or an HTTP localhost URL. Use the base path with no credentials, query string, or fragment.".into());
    }
    if !provider_endpoint_matches(&view.selected_provider_type, &base_url) {
        return Err("Select Custom for a third-party OpenAI-compatible endpoint.".into());
    }
    Ok(AiProviderConfig {
        id: view.editing_provider_id,
        provider: view.selected_provider_type.clone(),
        name: view.editing_provider_name.trim().into(),
        base_url,
        model: view.editing_model.trim().into(),
        max_tokens: 0,
        temperature: 0.0,
        is_default: false,
    })
}

fn handle_test_provider_connection(app: &mut AstraioApp) -> Task<Message> {
    if app.ai_view.settings_task.is_some() {
        return Task::none();
    }
    let (config, api_key) = match provider_form_config(app)
        .and_then(|config| editing_api_key(app).map(|key| (config, key)))
    {
        Ok(values) => values,
        Err(error) => {
            app.ai_view.provider_test_status = Some(Err(error));
            return Task::none();
        }
    };
    app.ai_view.is_testing_provider = true;
    app.ai_view.provider_test_status = None;
    let revision = app.ai_view.settings_revision;
    let (task, handle) = Task::perform(
        async move {
            let adapter = service::create_adapter(&config, api_key.as_deref());
            let request = AiChatRequest {
                model: config.model,
                messages: vec![AiChatMessage {
                    role: AiRole::User,
                    content: "Reply with OK.".into(),
                }],
                max_tokens: Some(config.max_tokens.min(256)),
                temperature: Some(config.temperature),
                stream: false,
            };
            tokio::time::timeout(std::time::Duration::from_secs(45), adapter.chat(request))
                .await
                .map_err(|_| "The test request timed out".to_owned())?
                .map(|_| ())
                .map_err(|error| error.to_string())
        },
        move |result| {
            Message::AiMsg(ai_chat_view::Message::ProviderConnectionFinished(
                revision, result,
            ))
        },
    )
    .abortable();
    app.ai_view.settings_task = Some(handle);
    task
}

fn handle_fetch_models(app: &mut AstraioApp) -> Task<Message> {
    if app.ai_view.settings_task.is_some() {
        return Task::none();
    }
    let (config, api_key) = match provider_form_endpoint(app)
        .and_then(|config| editing_api_key(app).map(|key| (config, key)))
    {
        Ok(values) => values,
        Err(error) => {
            app.toast_manager.error(error);
            return Task::none();
        }
    };
    app.ai_view.is_fetching_models = true;
    let revision = app.ai_view.settings_revision;
    let (task, handle) = Task::perform(
        async move {
            let adapter = service::create_adapter(&config, api_key.as_deref());
            tokio::time::timeout(std::time::Duration::from_secs(20), adapter.fetch_models())
                .await
                .map_err(|_| "Fetching models timed out after 20 seconds".to_owned())?
                .map_err(|error| error.to_string())
        },
        move |result| Message::AiMsg(ai_chat_view::Message::ModelsFetched(revision, result)),
    )
    .abortable();
    app.ai_view.settings_task = Some(handle);
    task
}

fn handle_save_provider(app: &mut AstraioApp) -> Task<Message> {
    match save_provider(app) {
        Ok(()) => {}
        Err(error) => app.toast_manager.error(error),
    }
    Task::none()
}

fn save_provider(app: &mut AstraioApp) -> Result<(), String> {
    use crate::persistence::database::{insert_ai_provider, update_ai_provider};
    let mut config = provider_form_config(app)?;
    if config.name.is_empty() {
        return Err("Enter a name for the provider.".into());
    }
    let existing_index = config.id.and_then(|id| {
        app.ai_view
            .providers
            .iter()
            .position(|config| config.id == Some(id))
    });
    if app.ai_view.providers.iter().any(|other| {
        config.id != other.id
            && config.provider == other.provider
            && config.name.eq_ignore_ascii_case(&other.name)
    }) {
        return Err("Choose a unique name for this provider.".into());
    }
    let key = editing_api_key(app)?;
    let existing = existing_index.map(|index| &app.ai_view.providers[index]);
    config.is_default =
        existing.is_some_and(|existing| existing.is_default) || app.ai_view.providers.is_empty();

    let write_error = |error| format!("Could not save the provider: {error}");
    let transaction = app.db_conn.unchecked_transaction().map_err(write_error)?;
    let id = match config.id {
        Some(id) => {
            update_ai_provider(&transaction, id, &config).map_err(write_error)?;
            id
        }
        None => insert_ai_provider(&transaction, &config).map_err(write_error)?,
    };
    config.id = Some(id);

    let store = &app.secret_store;
    let key_id = service::provider_key_id(id, &config.provider);
    let mut previous_key = None;
    if let Some(key) = &key {
        previous_key = store
            .get_secret("ai", &key_id, "api_key")
            .map_err(|_| "Could not access the system keychain.")?;
        store
            .store_secret("ai", &key_id, "api_key", key)
            .map_err(|_| "Could not save the API key in the system keychain.")?;
    }
    if let Err(error) = transaction.commit() {
        if key.is_some() {
            let restored = match previous_key {
                Some(previous) => store
                    .store_secret("ai", &key_id, "api_key", &previous)
                    .is_ok(),
                None => store.delete_secret("ai", &key_id, "api_key").is_ok(),
            };
            if !restored {
                return Err(
                    "Could not save the provider or restore the previous keychain entry.".into(),
                );
            }
        }
        return Err(write_error(error));
    }

    if let Some(index) = existing_index {
        let old = std::mem::replace(&mut app.ai_view.providers[index], config);
        remove_unused_provider_keys(app, &old);
        app.toast_manager.success("Provider updated");
    } else {
        app.ai_view.providers.push(config);
        app.ai_view.active_provider_index = Some(app.ai_view.providers.len() - 1);
        app.ai_view.show_settings = false;
        app.toast_manager.success("Provider added");
    }
    reset_provider_form(app);
    Ok(())
}

fn reset_provider_form(app: &mut AstraioApp) {
    invalidate_settings_task(app);
    let provider = &app.ai_view.selected_provider_type;
    app.ai_view.editing_provider_id = None;
    app.ai_view.deleting_provider_id = None;
    app.ai_view.editing_api_key.clear();
    app.ai_view.api_key_saved = false;
    app.ai_view.provider_test_status = None;
    app.ai_view.editing_provider_name = provider.to_string();
    app.ai_view.editing_base_url = provider.default_base_url().into();
    app.ai_view.editing_model = provider.default_model().into();
    app.ai_view.editing_max_tokens = "8192".into();
    app.ai_view.editing_temperature = "0.7".into();
    app.ai_view.available_models = provider
        .known_models()
        .iter()
        .map(|model| model.to_string())
        .collect();
}

fn set_default_provider(app: &mut AstraioApp, index: usize) -> Task<Message> {
    let Some(id) = app
        .ai_view
        .providers
        .get(index)
        .and_then(|config| config.id)
    else {
        return Task::none();
    };
    match crate::persistence::database::set_default_ai_provider(&app.db_conn, id) {
        Ok(()) => {
            for config in &mut app.ai_view.providers {
                config.is_default = config.id == Some(id);
            }
            app.ai_view.active_provider_index = Some(index);
        }
        Err(error) => app
            .toast_manager
            .error(format!("Could not set the default provider: {error}")),
    }
    Task::none()
}

fn delete_provider(app: &mut AstraioApp, id: i32) -> Task<Message> {
    use crate::persistence::database::{delete_ai_provider, set_default_ai_provider};
    if app.ai_view.deleting_provider_id != Some(id) {
        return Task::none();
    }
    let Some(index) = app
        .ai_view
        .providers
        .iter()
        .position(|config| config.id == Some(id))
    else {
        app.ai_view.deleting_provider_id = None;
        return Task::none();
    };
    let config = &app.ai_view.providers[index];
    let next_default = app
        .ai_view
        .providers
        .iter()
        .enumerate()
        .find(|(idx, _)| *idx != index)
        .and_then(|(_, config)| config.id)
        .filter(|_| config.is_default);
    let result = (|| {
        let transaction = app.db_conn.unchecked_transaction()?;
        delete_ai_provider(&transaction, id)?;
        if let Some(id) = next_default {
            set_default_ai_provider(&transaction, id)?;
        }
        transaction.commit()
    })();
    if let Err(error) = result {
        app.toast_manager
            .error(format!("Could not delete the provider: {error}"));
        return Task::none();
    }
    app.ai_view.deleting_provider_id = None;
    let old = app.ai_view.providers.remove(index);
    if app.ai_view.editing_provider_id == old.id {
        reset_provider_form(app);
    }
    if let Some(id) = next_default {
        for config in &mut app.ai_view.providers {
            config.is_default = config.id == Some(id);
        }
    }
    app.ai_view.active_provider_index = match app.ai_view.active_provider_index {
        Some(active) if active < index => Some(active),
        Some(active) if active > index => Some(active - 1),
        _ => app
            .ai_view
            .providers
            .iter()
            .position(|config| config.is_default),
    };
    remove_unused_provider_keys(app, &old);
    Task::none()
}

fn remove_unused_provider_keys(app: &mut AstraioApp, old: &AiProviderConfig) {
    let store = &app.secret_store;
    let current = &app.ai_view.providers;
    let legacy = service::legacy_key_id(old);
    if !current
        .iter()
        .any(|config| config.id != old.id && service::legacy_key_id(config) == legacy)
    {
        if let Err(error) = store.delete_secret("ai", &legacy, "api_key") {
            log::warn!("Could not remove the legacy AI keychain entry: {error}");
        }
    }
    if let Some(id) = old.id {
        if !current
            .iter()
            .any(|config| config.id == Some(id) && config.provider == old.provider)
        {
            let key_id = service::provider_key_id(id, &old.provider);
            if store.delete_secret("ai", &key_id, "api_key").is_err() {
                app.toast_manager
                    .warning("Could not remove the old API key from the system keychain.");
            }
        }
    }
}

fn handle_generate_mock_data(app: &mut AstraioApp) -> Task<Message> {
    let description = app.ai_view.mock_data.description.trim().to_string();
    if description.is_empty() || app.ai_view.mock_data.is_generating {
        return Task::none();
    }

    let Some(count) = app
        .ai_view
        .mock_data
        .count
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|count| (1..=100).contains(count))
    else {
        app.ai_view.mock_data.error = Some("Enter a record count between 1 and 100.".into());
        return Task::none();
    };
    let format = app.ai_view.mock_data.format;
    let (config, adapter) = match active_provider(app) {
        Ok(provider) => provider,
        Err(error) => {
            app.ai_view.mock_data.error = Some(error);
            return Task::none();
        }
    };
    let request = AiChatRequest {
        model: config.model,
        messages: vec![AiChatMessage {
            role: AiRole::User,
            content: build_mock_data_prompt(count, format, &description),
        }],
        max_tokens: Some(config.max_tokens),
        temperature: Some(config.temperature),
        stream: false,
    };
    app.ai_view.mock_data.is_generating = true;
    app.ai_view.mock_data.error = None;

    Task::perform(
        async move {
            let response = adapter
                .chat(request)
                .await
                .map_err(|error| actionable_ai_error(&error.to_string()))?;
            let body = strip_markdown_fences(&response.content);
            if body.is_empty() {
                return Err("The provider returned no data. Try increasing Max tokens.".into());
            }
            match format {
                ai_chat_view::MockFormat::Json => {
                    serde_json::from_str::<serde_json::Value>(&body)
                        .map_err(|_| "The provider returned invalid JSON. Try fewer records or increase Max tokens.")?;
                }
                ai_chat_view::MockFormat::Csv => {
                    let mut reader = csv::Reader::from_reader(body.as_bytes());
                    for record in reader.records() {
                        record
                            .map_err(|_| "The provider returned CSV with inconsistent columns.")?;
                    }
                }
                ai_chat_view::MockFormat::Xml => {
                    roxmltree::Document::parse(&body)
                        .map_err(|_| "The provider returned invalid XML. Try fewer records or increase Max tokens.")?;
                }
            }
            Ok(body)
        },
        move |result| Message::AiMsg(ai_chat_view::Message::MockDataFinished(format, result)),
    )
}

fn build_mock_data_prompt(
    count: u32,
    format: crate::ui::views::ai_chat_view::MockFormat,
    description: &str,
) -> String {
    format!(
        "Generate {count} mock data records in {format} format: {description}. \
         Return ONLY the data in {format} format with no explanation and no markdown code fences."
    )
}

/// Strips an optional markdown code fence (and its language tag) from a model
/// response so the output can be saved or inserted as raw data.
pub(super) fn strip_markdown_fences(text: &str) -> String {
    let text = text.trim();
    text.strip_prefix("```")
        .and_then(|text| text.split_once('\n'))
        .and_then(|(_, body)| body.trim_end().strip_suffix("```"))
        .unwrap_or(text)
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::AiRole;
    use crate::ui::views::ai_chat_view::ChatBubble;
    use crate::ui::views::ai_chat_view::MockFormat;

    #[test]
    fn clipboard_key_accepts_surrounding_whitespace() {
        assert_eq!(
            clipboard_api_key(" \tsk-test-example\r\n"),
            Some("sk-test-example")
        );
        assert_eq!(clipboard_api_key("\n  "), None);
        assert_eq!(clipboard_api_key("sk-test\nextra"), None);
    }

    #[test]
    fn request_draft_uses_the_http_block_without_trailing_prose() {
        let content = "Try this first.\n```http\nPOST http://localhost:8080/users\n\n{\"name\":\"Ada\"}\n```\n\nThen review the result.";
        let (_, url, _, body) = parse_http_request_from_ai(content).unwrap();
        assert_eq!(url, "http://localhost:8080/users");
        assert_eq!(body.as_deref(), Some("{\"name\":\"Ada\"}"));
        assert!(parse_http_request_from_ai("GET file:///etc/hosts").is_none());
    }

    #[test]
    fn history_clones_only_the_most_recent_message_window() {
        let mut messages = Vec::new();
        for index in 0..40 {
            messages.push(ChatBubble {
                role: AiRole::User,
                content: format!("question {index}"),
                timestamp: String::new(),
                tokens_used: 0,
                is_streaming: false,
                interrupted: false,
            });
            messages.push(ChatBubble {
                role: AiRole::Assistant,
                content: format!("answer {index}"),
                timestamp: String::new(),
                tokens_used: 0,
                is_streaming: false,
                interrupted: false,
            });
        }

        let history = build_history(&messages);
        assert_eq!(history.len(), MAX_HISTORY_MESSAGES);
        assert_eq!(history.first().unwrap().content, "question 28");
        assert_eq!(history.last().unwrap().content, "answer 39");
    }

    #[test]
    fn strip_fences_removes_json_fence_and_language_tag() {
        let raw = "```json\n{\"id\": 1}\n```";
        assert_eq!(strip_markdown_fences(raw), "{\"id\": 1}");
    }

    #[test]
    fn strip_fences_handles_plain_text() {
        assert_eq!(strip_markdown_fences("id,name\n1,Ada"), "id,name\n1,Ada");
    }

    #[test]
    fn strip_fences_handles_fence_without_language() {
        assert_eq!(strip_markdown_fences("```\n[1,2]\n```"), "[1,2]");
    }

    #[test]
    fn mock_prompt_includes_count_format_and_description() {
        let prompt = build_mock_data_prompt(3, MockFormat::Csv, "users with id and email");
        assert!(prompt.contains("3 mock data records"));
        assert!(prompt.contains("CSV"));
        assert!(prompt.contains("users with id and email"));
        assert!(prompt.contains("no markdown code fences"));
    }

    #[test]
    fn parses_method_url_headers_and_json_body() {
        let content = "```http\nPOST https://api.example.com/users HTTP/1.1\n\
                       Content-Type: application/json\n\
                       Authorization: Bearer abc\n\
                       \n\
                       {\n  \"name\": \"Ada\"\n}\n```";

        let (method, url, headers, body) = parse_http_request_from_ai(content).unwrap();

        assert_eq!(method, "POST");
        assert_eq!(url, "https://api.example.com/users");
        assert_eq!(
            headers,
            Some(vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Authorization".to_string(), "Bearer abc".to_string()),
            ])
        );
        assert_eq!(body.as_deref(), Some("{\n  \"name\": \"Ada\"\n}"));
    }

    #[test]
    fn parses_form_body_without_a_blank_line() {
        let content = "POST https://api.example.com/login\n\
                       Content-Type: application/x-www-form-urlencoded\n\
                       user=ada&password=secret";

        let (_, _, headers, body) = parse_http_request_from_ai(content).unwrap();

        assert_eq!(headers.unwrap()[0].0, "Content-Type");
        assert_eq!(body.as_deref(), Some("user=ada&password=secret"));
    }

    #[test]
    fn https_is_always_allowed() {
        assert!(is_secure_base_url("https://api.openai.com/v1"));
        assert!(is_secure_base_url("HTTPS://API.OPENAI.COM/v1"));
    }

    #[test]
    fn http_is_only_allowed_on_loopback() {
        assert!(is_secure_base_url("http://localhost:11434"));
        assert!(is_secure_base_url("http://127.0.0.1:11434"));
        assert!(is_secure_base_url("http://[::1]:11434"));
        assert!(!is_secure_base_url("http://api.example.com"));
        assert!(!is_secure_base_url("http://192.168.1.10:11434"));
    }

    #[test]
    fn invalid_or_scheme_less_urls_are_rejected() {
        assert!(!is_secure_base_url("api.example.com"));
        assert!(!is_secure_base_url("ftp://api.example.com"));
    }

    #[test]
    fn ignores_prose_before_the_request_line() {
        let content = "Here is the request:\n\nGET https://api.example.com/health";
        let (method, url, headers, body) = parse_http_request_from_ai(content).unwrap();

        assert_eq!(method, "GET");
        assert_eq!(url, "https://api.example.com/health");
        assert!(headers.is_none());
        assert!(body.is_none());
    }
}
