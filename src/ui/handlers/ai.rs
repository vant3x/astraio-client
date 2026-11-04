use crate::ai::context::MAX_HISTORY_MESSAGES;
use crate::ai::types::{AiChatMessage, AiChatRequest, AiProviderConfig, AiRole};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::ai_chat_view;
use iced::Task;

pub fn handle_message(app: &mut AstraioApp, message: ai_chat_view::Message) -> Task<Message> {
    match message {
        ai_chat_view::Message::InputChanged(text) => {
            app.ai_view.input = text;
            Task::none()
        }
        ai_chat_view::Message::SendMessage => handle_send(app),
        ai_chat_view::Message::StopStreaming => {
            app.ai_stream.clear();
            app.ai_view.finish_streaming();
            Task::none()
        }
        ai_chat_view::Message::ReceiveStreamStart => {
            app.ai_view.start_streaming();
            Task::none()
        }
        ai_chat_view::Message::ReceiveStreamChunk(chunk) => {
            app.ai_view.append_stream_chunk(&chunk);
            Task::none()
        }
        ai_chat_view::Message::ReceiveUsage(usage) => {
            app.ai_view.set_usage(usage);
            Task::none()
        }
        ai_chat_view::Message::ReceiveStreamEnd => {
            app.ai_view.finish_streaming();
            Task::none()
        }
        ai_chat_view::Message::ReceiveError(err) => {
            app.ai_view.finish_streaming();
            app.ai_view.error_message = Some(err.clone());
            app.ai_view
                .add_message(AiRole::Assistant, format!("Error: {err}"), 0);
            Task::none()
        }
        ai_chat_view::Message::ProviderSelected(provider) => {
            app.ai_view.selected_provider_type = provider.clone();
            app.ai_view.editing_base_url = provider.default_base_url().to_string();
            app.ai_view.editing_model = provider.default_model().to_string();
            app.ai_view.editing_provider_name = provider.to_string();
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
            }
            Task::none()
        }
        ai_chat_view::Message::ModelChanged(model) => {
            app.ai_view.editing_model = model;
            Task::none()
        }
        ai_chat_view::Message::ApiKeyChanged(key) => {
            app.ai_view.editing_api_key = key;
            Task::none()
        }
        ai_chat_view::Message::BaseUrlChanged(url) => {
            app.ai_view.editing_base_url = url;
            Task::none()
        }
        ai_chat_view::Message::ProviderNameChanged(name) => {
            app.ai_view.editing_provider_name = name;
            Task::none()
        }
        ai_chat_view::Message::MaxTokensChanged(value) => {
            app.ai_view.editing_max_tokens = value;
            Task::none()
        }
        ai_chat_view::Message::TemperatureChanged(value) => {
            app.ai_view.editing_temperature = value;
            Task::none()
        }
        ai_chat_view::Message::FetchModels => handle_fetch_models(app),
        ai_chat_view::Message::ModelsFetched(result) => {
            app.ai_view.is_fetching_models = false;
            match result {
                Ok(models) if !models.is_empty() => {
                    if app.ai_view.editing_model.trim().is_empty() {
                        app.ai_view.editing_model = models[0].clone();
                    }
                    let count = models.len();
                    app.ai_view.available_models = models;
                    app.toast_manager.success(format!("Loaded {count} models"));
                }
                Ok(_) => {
                    app.toast_manager.warning("The provider returned no models");
                }
                Err(error) => {
                    app.toast_manager
                        .error(format!("Could not fetch models: {error}"));
                }
            }
            Task::none()
        }
        ai_chat_view::Message::ToggleSettings => {
            app.ai_view.show_settings = !app.ai_view.show_settings;
            Task::none()
        }
        ai_chat_view::Message::SaveProviderConfig => handle_save_provider(app),
        ai_chat_view::Message::EditProvider(idx) => {
            let Some(config) = app.ai_view.providers.get(idx).cloned() else {
                return Task::none();
            };

            app.ai_view.editing_provider_id = config.id;
            app.ai_view.selected_provider_type = config.provider.clone();
            app.ai_view.editing_provider_name = config.name.clone();
            app.ai_view.editing_base_url = config.base_url.clone();
            app.ai_view.editing_model = config.model.clone();
            app.ai_view.editing_max_tokens = config.max_tokens.to_string();
            app.ai_view.editing_temperature = config.temperature.to_string();
            app.ai_view.editing_api_key.clear();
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
        ai_chat_view::Message::SetDefaultProvider(idx) => {
            if idx >= app.ai_view.providers.len() {
                return Task::none();
            }
            for (i, config) in app.ai_view.providers.iter_mut().enumerate() {
                config.is_default = i == idx;
            }
            // "Default" is what gets selected on the next launch, so make it
            // the active provider too instead of leaving the chat on another
            // provider until restart.
            app.ai_view.active_provider_index = Some(idx);
            persist_providers(app);
            Task::none()
        }
        ai_chat_view::Message::DeleteProvider(idx) => {
            // Guard the removal: a double-click (or a stale index after a
            // reload) would otherwise panic with "removal index out of bounds".
            if idx >= app.ai_view.providers.len() {
                return Task::none();
            }
            if let Some(config) = app.ai_view.providers.get(idx) {
                if let Some(id) = config.id {
                    let _ = crate::persistence::database::delete_ai_provider(&app.db_conn, id);
                }
                if let Some(provider_type) = app.ai_view.providers.get(idx) {
                    let _ = app.secret_store.delete_secret(
                        "ai",
                        &format!("{}_{}", provider_type.provider, provider_type.name),
                        "api_key",
                    );
                }
            }
            app.ai_view.providers.remove(idx);

            if app.ai_view.providers.is_empty() {
                app.ai_view.active_provider_index = None;
            } else {
                // Deleting the default provider (or the only one) used to
                // leave the list without any default row, so the next launch
                // picked an arbitrary provider.
                if !app.ai_view.providers.iter().any(|config| config.is_default) {
                    if let Some(first) = app.ai_view.providers.first_mut() {
                        first.is_default = true;
                    }
                    persist_providers(app);
                }

                if app.ai_view.active_provider_index == Some(idx)
                    || app
                        .ai_view
                        .active_provider_index
                        .is_none_or(|active| active >= app.ai_view.providers.len())
                {
                    app.ai_view.active_provider_index = app
                        .ai_view
                        .providers
                        .iter()
                        .position(|config| config.is_default)
                        .or(Some(0));
                } else if app
                    .ai_view
                    .active_provider_index
                    .is_some_and(|active| active > idx)
                {
                    app.ai_view.active_provider_index =
                        app.ai_view.active_provider_index.map(|active| active - 1);
                }
            }

            rebuild_ai_service(app);
            Task::none()
        }
        ai_chat_view::Message::ClearChat => {
            app.ai_stream.clear();
            app.ai_view.finish_streaming();
            app.ai_view.messages.clear();
            app.ai_view.last_usage = None;
            app.ai_view.error_message = None;
            Task::none()
        }
        ai_chat_view::Message::CopyMessage(idx) => {
            if let Some(msg) = app.ai_view.messages.get(idx) {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(&msg.content);
                }
            }
            Task::none()
        }
        ai_chat_view::Message::ApplyToRequest(content) => handle_apply_to_request(app, &content),
        ai_chat_view::Message::AutoContextToggled(enabled) => {
            app.ai_view.auto_context = enabled;
            if enabled {
                app.toast_manager
                    .success("AI context enabled: request and environment (non-secret) shared");
            } else {
                app.toast_manager
                    .info("AI context disabled: nothing from this workspace is shared");
            }
            Task::none()
        }
        ai_chat_view::Message::SystemPromptChanged(prompt) => {
            app.ai_view.system_prompt = prompt;
            Task::none()
        }
        ai_chat_view::Message::NewConversation => {
            app.ai_stream.clear();
            app.ai_view.finish_streaming();
            app.ai_view.messages.clear();
            app.ai_view.last_usage = None;
            app.ai_view.error_message = None;
            Task::none()
        }
        ai_chat_view::Message::SelectConversation(_idx) => Task::none(),
        ai_chat_view::Message::DeleteConversation(_idx) => Task::none(),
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
        ai_chat_view::Message::MockDataFinished(result) => {
            app.ai_view.mock_data.is_generating = false;
            match result {
                Ok(content) => {
                    app.ai_view.mock_data.output = strip_markdown_fences(&content);
                }
                Err(e) => {
                    app.toast_manager
                        .error(format!("Mock generation failed: {e}"));
                }
            }
            Task::none()
        }
    }
}

fn handle_send(app: &mut AstraioApp) -> Task<Message> {
    let input = app.ai_view.input.trim().to_string();
    if input.is_empty() || app.ai_view.is_streaming {
        return Task::none();
    }

    // Build history *before* adding the new bubble. Otherwise the current
    // prompt appears twice: once from the history and once as `user_prompt`.
    let history = build_history(&app.ai_view.messages);
    let system_prompt = app.ai_view.system_prompt.clone();

    app.ai_view.input.clear();
    app.ai_view.add_message(AiRole::User, input.clone(), 0);

    let Some(config) = get_active_provider_config(app).cloned() else {
        app.ai_view.add_message(
            AiRole::Assistant,
            "No AI provider configured. Open Settings to add one.".to_string(),
            0,
        );
        return Task::none();
    };

    if !provider_has_api_key(app, &config) {
        app.ai_view.add_message(
            AiRole::Assistant,
            format!(
                "No API key configured for {}. Open Settings and add one.",
                config.name
            ),
            0,
        );
        return Task::none();
    }

    let context = build_context(app).unwrap_or_default();
    let messages = context.build_messages(Some(&system_prompt), &input, &history);

    let request = AiChatRequest {
        model: config.model.clone(),
        messages,
        max_tokens: Some(config.max_tokens),
        temperature: Some(config.temperature),
        stream: true,
    };

    let provider_config = config;
    let ai_service = app.ai_service.clone();
    let stream_id = app.ai_stream.begin();

    app.ai_view.start_streaming();

    Task::perform(
        async move {
            // Clone the adapter under the lock, then release it before the
            // network call. Holding the service mutex for the whole response
            // blocked mock generation, settings and every other AI action.
            let adapter = {
                let service = ai_service.lock().await;
                service.adapter_for(&provider_config)
            }
            .ok_or_else(|| {
                "Provider is not registered. Open Settings and save it again.".to_string()
            })?;

            adapter
                .chat_stream(request)
                .await
                .map(|rx| (stream_id, rx))
                .map_err(|e| e.to_string())
        },
        move |result| match result {
            Ok((stream_id, rx)) => {
                let wrapped = std::sync::Arc::new(tokio::sync::Mutex::new(Some(rx)));
                Message::AiStreamReady(stream_id, wrapped)
            }
            Err(e) => Message::AiStreamUpdate(stream_id, ai_chat_view::Message::ReceiveError(e)),
        },
    )
}

fn handle_quick_action(app: &mut AstraioApp, action: ai_chat_view::QuickAction) -> Task<Message> {
    let prompt = match &action {
        ai_chat_view::QuickAction::GenerateRequest => {
            let prefix = action.prompt_prefix();
            let context_hint = if app.ai_view.auto_context {
                if let Some(req) = app.request_tabs.get(app.active_request_tab_index) {
                    if !req.url_input.is_empty() {
                        format!(" for URL: {}", req.url_input)
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            format!("{prefix}{context_hint}")
        }
        ai_chat_view::QuickAction::ExplainResponse => {
            let prefix = action.prompt_prefix();
            if app.ai_view.auto_context {
                format!("{prefix}Check the current response tab for details.")
            } else {
                format!("{prefix}I will paste the response below.")
            }
        }
        ai_chat_view::QuickAction::GenerateScript => {
            let prefix = action.prompt_prefix();
            format!("{prefix}Generate variables, set headers, or validate the response.")
        }
        ai_chat_view::QuickAction::GenerateMockData => {
            if app.ai_view.mock_data.description.is_empty() {
                "Generate 5 realistic user records with id, name, email, avatar_url, created_at, and status fields".to_string()
            } else {
                format!(
                    "Generate {} mock data records in {} format: {}",
                    app.ai_view.mock_data.count,
                    app.ai_view.mock_data.format,
                    app.ai_view.mock_data.description
                )
            }
        }
        ai_chat_view::QuickAction::DebugError => {
            let prefix = action.prompt_prefix();
            format!("{prefix}I'm getting an unexpected error from my API.")
        }
        ai_chat_view::QuickAction::TransformFormat => {
            let prefix = action.prompt_prefix();
            format!("{prefix}Convert between JSON, CSV, and XML formats.")
        }
    };

    app.ai_view.input = prompt;
    handle_send(app)
}

fn handle_apply_to_request(app: &mut AstraioApp, content: &str) -> Task<Message> {
    let Some((method, url, headers, body)) = parse_http_request_from_ai(content) else {
        return Task::none();
    };

    if let Some(tab) = app.request_tabs.get_mut(app.active_request_tab_index) {
        tab.method = method;
        tab.url_input = url;

        if let Some(headers) = headers {
            tab.headers_editor.set_pairs(headers);
        }

        if let Some(body) = body {
            tab.body_input = iced::widget::text_editor::Content::with_text(&body);
            tab.body_type = crate::ui::views::http_request_view::BodyType::Text;
        }

        app.toast_manager.success("Request applied from AI");
    }

    Task::none()
}

type ParsedRequest = (
    String,
    String,
    Option<Vec<(String, String)>>,
    Option<String>,
);

fn parse_http_request_from_ai(content: &str) -> Option<ParsedRequest> {
    let mut method = String::new();
    let mut url = String::new();
    let mut headers = Vec::new();
    let mut body_lines = Vec::new();
    let mut in_body = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            continue;
        }

        if method.is_empty() {
            if let Some((parsed_method, parsed_url)) = parse_request_line(trimmed) {
                method = parsed_method;
                url = parsed_url;
            }
            continue;
        }

        if in_body {
            body_lines.push(line.to_string());
            continue;
        }

        if trimmed.is_empty() {
            if !headers.is_empty() {
                in_body = true;
            }
            continue;
        }

        if let Some((key, value)) = parse_header_line(trimmed) {
            headers.push((key, value));
        } else {
            in_body = true;
            body_lines.push(line.to_string());
        }
    }

    if method.is_empty() || url.is_empty() {
        return None;
    }

    let headers = (!headers.is_empty()).then_some(headers);
    let body = body_lines.join("\n");
    let body = body.trim_end();
    let body = (!body.is_empty()).then(|| body.to_string());

    Some((method, url, headers, body))
}

fn parse_request_line(line: &str) -> Option<(String, String)> {
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();

    if !matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
    ) {
        return None;
    }

    let url = parts.next()?;
    if url.is_empty() || url.starts_with("HTTP/") {
        return None;
    }

    Some((method, url.to_string()))
}

fn parse_header_line(line: &str) -> Option<(String, String)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();

    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }

    Some((key.to_string(), value.trim().to_string()))
}

/// Builds the AI context for the next prompt.
///
/// Returns `None` when the user has auto-context disabled: nothing from the
/// current request or environment is sent to the provider in that case.
fn build_context(app: &AstraioApp) -> Option<crate::ai::context::AiContext> {
    if !app.ai_view.auto_context {
        return None;
    }

    let mut builder = crate::ai::context::AiContext::new();

    if let Some(tab) = app.request_tabs.get(app.active_request_tab_index) {
        let method: crate::http_client::request::HttpMethod = tab
            .method
            .parse()
            .unwrap_or(crate::http_client::request::HttpMethod::Get);
        builder = builder.with_request_owned(method, tab.url_input.clone());

        builder.request_headers = tab
            .headers_editor
            .entries
            .iter()
            .filter(|entry| !entry.key.trim().is_empty())
            .map(|entry| (entry.key.clone(), entry.value.clone()))
            .collect();

        let body = tab.body_input.text();
        if !body.trim().is_empty() {
            builder.request_body = Some(body);
        }

        if let Some(response) = &tab.last_response {
            builder.response_status = Some(response.status);
            builder.response_headers = response.headers.clone();
            builder.response_body = Some(response.body.clone());
        }
    }

    if let Some(env) = &app.active_environment {
        // Never hand secret values to a third-party model: skip every key the
        // user flagged as secret in the environment manager.
        let secrets: std::collections::HashSet<&str> =
            env.secret_keys.iter().map(String::as_str).collect();
        let vars: Vec<(String, String)> = env
            .variables
            .iter()
            .filter(|(k, _)| !secrets.contains(k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        if !vars.is_empty() {
            builder = builder.with_environment_owned(env.name.clone(), vars);
        }
    }

    Some(builder)
}

fn build_history(messages: &[ai_chat_view::ChatBubble]) -> Vec<AiChatMessage> {
    let mut history: Vec<_> = messages
        .iter()
        .rev()
        .filter(|m| !m.content.is_empty() && !m.is_streaming)
        .take(MAX_HISTORY_MESSAGES)
        .map(|m| AiChatMessage {
            role: m.role.clone(),
            content: m.content.clone(),
        })
        .collect();
    history.reverse();
    history
}

fn get_active_provider_config(app: &AstraioApp) -> Option<&AiProviderConfig> {
    app.ai_view
        .active_provider_index
        .and_then(|idx| app.ai_view.providers.get(idx))
}

fn provider_has_api_key(app: &AstraioApp, config: &AiProviderConfig) -> bool {
    if !config.provider.requires_api_key() {
        return true;
    }

    app.secret_store
        .get_secret(
            "ai",
            &format!("{}_{}", config.provider, config.name),
            "api_key",
        )
        .ok()
        .flatten()
        .is_some_and(|key| !key.trim().is_empty())
}

fn is_secure_base_url(base_url: &str) -> bool {
    match reqwest::Url::parse(base_url) {
        Ok(url) if url.scheme() == "https" => true,
        Ok(url) if url.scheme() == "http" => url
            .host_str()
            .is_some_and(|host| matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")),
        _ => false,
    }
}

fn handle_fetch_models(app: &mut AstraioApp) -> Task<Message> {
    if app.ai_view.is_fetching_models {
        return Task::none();
    }

    let provider = app.ai_view.selected_provider_type.clone();
    let base_url = app.ai_view.editing_base_url.trim().to_string();
    let model = app.ai_view.editing_model.trim().to_string();
    let mut api_key = app.ai_view.editing_api_key.trim().to_string();

    if base_url.is_empty() {
        app.toast_manager
            .error("Enter a Base URL before fetching models");
        return Task::none();
    }

    if !is_secure_base_url(&base_url) {
        app.toast_manager.error(
            "Base URL must use https:// for remote hosts (the API key would be sent in plaintext).",
        );
        return Task::none();
    }

    if provider.requires_api_key() && api_key.is_empty() {
        if let Some(config) = app.ai_view.editing_provider_id.and_then(|id| {
            app.ai_view
                .providers
                .iter()
                .find(|config| config.id == Some(id))
        }) {
            if config.provider == provider {
                api_key = app
                    .secret_store
                    .get_secret(
                        "ai",
                        &format!("{}_{}", config.provider, config.name),
                        "api_key",
                    )
                    .ok()
                    .flatten()
                    .unwrap_or_default();
            }
        }
    }

    if provider.requires_api_key() && api_key.is_empty() {
        app.toast_manager
            .error(format!("Enter an API key to fetch {provider} models"));
        return Task::none();
    }

    let config = AiProviderConfig {
        id: None,
        provider,
        name: app.ai_view.editing_provider_name.trim().to_string(),
        base_url,
        model,
        max_tokens: 0,
        temperature: 0.0,
        is_default: false,
    };

    app.ai_view.is_fetching_models = true;

    Task::perform(
        async move {
            let adapter = crate::ai::service::AiService::create_adapter(
                &config,
                (!api_key.is_empty()).then_some(api_key.as_str()),
            );
            adapter.fetch_models().await.map_err(|e| e.to_string())
        },
        |result| Message::AiMsg(ai_chat_view::Message::ModelsFetched(result)),
    )
}

fn handle_save_provider(app: &mut AstraioApp) -> Task<Message> {
    let editing_id = app.ai_view.editing_provider_id;
    let existing_index = editing_id.and_then(|id| {
        app.ai_view
            .providers
            .iter()
            .position(|config| config.id == Some(id))
    });
    let existing = existing_index.and_then(|index| app.ai_view.providers.get(index).cloned());

    let name = app.ai_view.editing_provider_name.trim().to_string();
    let api_key = app.ai_view.editing_api_key.trim().to_string();
    let base_url = app.ai_view.editing_base_url.trim().to_string();
    let model = app.ai_view.editing_model.trim().to_string();
    let provider = app.ai_view.selected_provider_type.clone();

    if name.is_empty() || base_url.is_empty() || model.is_empty() {
        app.toast_manager
            .error("Name, Base URL, and Model are required");
        return Task::none();
    }

    let existing_has_key = existing.as_ref().is_some_and(|config| {
        config.provider == provider
            && app
                .secret_store
                .get_secret(
                    "ai",
                    &format!("{}_{}", config.provider, config.name),
                    "api_key",
                )
                .ok()
                .flatten()
                .is_some_and(|key| !key.trim().is_empty())
    });

    if provider.requires_api_key() && api_key.is_empty() && !existing_has_key {
        app.toast_manager
            .error(format!("An API key is required for {provider}"));
        return Task::none();
    }

    let max_tokens = app
        .ai_view
        .editing_max_tokens
        .trim()
        .parse::<u32>()
        .unwrap_or(8192)
        .clamp(1, 200_000);
    let temperature = app
        .ai_view
        .editing_temperature
        .trim()
        .parse::<f32>()
        .unwrap_or(0.7)
        .clamp(0.0, 2.0);

    if !is_secure_base_url(&base_url) {
        app.toast_manager.error(
            "Base URL must use https:// for remote hosts (the API key would be sent in plaintext).",
        );
        return Task::none();
    }

    let config = AiProviderConfig {
        id: editing_id,
        provider,
        name: name.clone(),
        base_url,
        model,
        max_tokens,
        temperature,
        is_default: existing.as_ref().is_some_and(|config| config.is_default)
            || app.ai_view.providers.is_empty(),
    };

    let new_secret_key = format!("{}_{}", config.provider, config.name);
    let old_secret_key = existing
        .as_ref()
        .map(|config| format!("{}_{}", config.provider, config.name));

    if !api_key.is_empty() {
        if let Err(e) = app
            .secret_store
            .store_secret("ai", &new_secret_key, "api_key", &api_key)
        {
            app.toast_manager
                .error(format!("Failed to store API key: {e}"));
            return Task::none();
        }

        if old_secret_key
            .as_deref()
            .is_some_and(|old| old != new_secret_key)
        {
            let _ = app
                .secret_store
                .delete_secret("ai", &old_secret_key.unwrap(), "api_key");
        }
    } else if let (Some(old_key), Some(existing)) = (&old_secret_key, &existing) {
        if *old_key != new_secret_key {
            if existing.provider == config.provider && config.provider.requires_api_key() {
                match app.secret_store.get_secret("ai", old_key, "api_key") {
                    Ok(Some(key)) => {
                        if let Err(e) =
                            app.secret_store
                                .store_secret("ai", &new_secret_key, "api_key", &key)
                        {
                            app.toast_manager
                                .error(format!("Failed to move API key: {e}"));
                            return Task::none();
                        }
                        let _ = app.secret_store.delete_secret("ai", old_key, "api_key");
                    }
                    _ => {
                        app.toast_manager
                            .error("The stored API key could not be read. Enter it again.");
                        return Task::none();
                    }
                }
            } else {
                let _ = app.secret_store.delete_secret("ai", old_key, "api_key");
            }
        }
    }

    if let Some(id) = editing_id {
        match crate::persistence::database::update_ai_provider(&app.db_conn, id, &config) {
            Ok(()) => {
                if let Some(index) = existing_index {
                    app.ai_view.providers[index] = config;
                }
                reset_provider_form(app);
                rebuild_ai_service(app);
                app.toast_manager.success("Provider updated");
            }
            Err(e) => {
                app.toast_manager
                    .error(format!("Failed to update provider: {e}"));
            }
        }
    } else {
        match crate::persistence::database::insert_ai_provider(&app.db_conn, &config) {
            Ok(id) => {
                let mut saved_config = config;
                saved_config.id = Some(id);
                app.ai_view.providers.push(saved_config);
                app.ai_view.active_provider_index = Some(app.ai_view.providers.len() - 1);
                reset_provider_form(app);
                rebuild_ai_service(app);
                app.toast_manager.success("Provider saved");
            }
            Err(e) => {
                app.toast_manager
                    .error(format!("Failed to save provider: {e}"));
            }
        }
    }

    Task::none()
}

fn reset_provider_form(app: &mut AstraioApp) {
    let provider = app.ai_view.selected_provider_type.clone();
    app.ai_view.editing_provider_id = None;
    app.ai_view.editing_api_key.clear();
    app.ai_view.editing_provider_name.clear();
    app.ai_view.editing_base_url = provider.default_base_url().to_string();
    app.ai_view.editing_model = provider.default_model().to_string();
    app.ai_view.editing_max_tokens = "8192".to_string();
    app.ai_view.editing_temperature = "0.7".to_string();
    app.ai_view.is_fetching_models = false;
    app.ai_view.available_models = provider
        .known_models()
        .iter()
        .map(|model| model.to_string())
        .collect();
}

fn persist_providers(app: &AstraioApp) {
    for config in &app.ai_view.providers {
        if let Some(id) = config.id {
            let _ = crate::persistence::database::update_ai_provider(&app.db_conn, id, config);
        }
    }
}

fn rebuild_ai_service(app: &mut AstraioApp) {
    let mut service = crate::ai::service::AiService::new();
    for config in &app.ai_view.providers {
        let secret_key = format!("{}_{}", config.provider, config.name);
        let api_key = app
            .secret_store
            .get_secret("ai", &secret_key, "api_key")
            .ok()
            .flatten();
        service.register_provider(config.clone(), api_key);
    }
    app.ai_service = std::sync::Arc::new(tokio::sync::Mutex::new(service));
}

fn handle_generate_mock_data(app: &mut AstraioApp) -> Task<Message> {
    let description = app.ai_view.mock_data.description.trim().to_string();
    if description.is_empty() || app.ai_view.mock_data.is_generating {
        return Task::none();
    }

    let count: u32 = app
        .ai_view
        .mock_data
        .count
        .trim()
        .parse()
        .unwrap_or(5)
        .clamp(1, 100);
    let format = app.ai_view.mock_data.format;

    let Some(config) = get_active_provider_config(app).cloned() else {
        app.toast_manager
            .error("No AI provider configured. Open Settings to add one.");
        return Task::none();
    };

    if !provider_has_api_key(app, &config) {
        app.toast_manager
            .error("No API key configured for this AI provider.");
        return Task::none();
    }

    let prompt = build_mock_data_prompt(count, format, &description);
    let request = AiChatRequest {
        model: config.model.clone(),
        messages: vec![AiChatMessage {
            role: AiRole::User,
            content: prompt,
        }],
        max_tokens: Some(config.max_tokens),
        temperature: Some(config.temperature),
        stream: false,
    };

    let provider_config = config;
    let ai_service = app.ai_service.clone();
    app.ai_view.mock_data.is_generating = true;

    Task::perform(
        async move {
            let adapter = {
                let service = ai_service.lock().await;
                service.adapter_for(&provider_config)
            }
            .ok_or_else(|| "Provider is not registered".to_string())?;

            adapter
                .chat(request)
                .await
                .map(|response| response.content)
                .map_err(|e| e.to_string())
        },
        |result| Message::AiMsg(ai_chat_view::Message::MockDataFinished(result)),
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
fn strip_markdown_fences(text: &str) -> String {
    let mut t = text.trim();
    if let Some(rest) = t.strip_prefix("```") {
        t = match rest.split_once('\n') {
            Some((lang, body))
                if !lang.trim().is_empty()
                    && lang.trim().chars().all(|c| c.is_ascii_alphanumeric()) =>
            {
                body
            }
            _ => rest,
        };
    }
    if let Some(end) = t.rfind("```") {
        t = &t[..end];
    }
    t.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::AiRole;
    use crate::ui::views::ai_chat_view::ChatBubble;
    use crate::ui::views::ai_chat_view::MockFormat;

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
            });
            messages.push(ChatBubble {
                role: AiRole::Assistant,
                content: format!("answer {index}"),
                timestamp: String::new(),
                tokens_used: 0,
                is_streaming: false,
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
