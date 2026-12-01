mod schema;

use crate::data::auth::Auth;
use crate::data::auth::AuthType;
use crate::data::auth_input::AuthInput;
use crate::http_client::config::RequestConfig;
use crate::protocols::graphql::{GraphQLRequest, GraphQLResponse};
use crate::protocols::graphql_schema::{
    get_autocomplete_suggestions, get_type_by_name, GraphQLSchema, SchemaField,
};
use crate::ui::components::key_value_editor::{self, KeyValueEditor};
use crate::ui::request_status::RequestStatus;
use crate::ui::theme;
use base64::{engine::general_purpose, Engine as _};
use iced::widget::text_editor;
use iced::{
    widget::{button, column, container, pick_list, row, rule, scrollable, text, text_input},
    Alignment, Color, Element, Length, Renderer, Theme,
};
use iced_aw::{ContextMenu, TabLabel, Tabs};
use iced_fonts::lucide;

pub(crate) const SCHEMA_DETAIL_SCROLL: &str = "graphql-schema-detail";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabId {
    #[default]
    Query,
    Variables,
    Headers,
    Authorization,
    Schema,
}

impl std::fmt::Display for TabId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TabId::Query => write!(f, "Query"),
            TabId::Variables => write!(f, "Variables"),
            TabId::Headers => write!(f, "Headers"),
            TabId::Authorization => write!(f, "Authorization"),
            TabId::Schema => write!(f, "Schema"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponseTab {
    #[default]
    Body,
    Headers,
}

#[derive(Debug, Clone)]
pub struct GraphQLHttpResponse {
    pub response: GraphQLResponse,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub duration: std::time::Duration,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub enum Message {
    UrlInputChanged(String),
    QueryChanged(text_editor::Action),
    VariablesChanged(text_editor::Action),
    OperationNameChanged(String),
    TabSelected(TabId),
    ResponseTabSelected(ResponseTab),
    HeadersEditor(key_value_editor::Message),
    AuthTypeSelected(AuthType),
    AuthInputChanged(AuthInput),
    SendRequest,
    SetLoading,
    ResponseReceived(Result<GraphQLHttpResponse, crate::error::AppError>, bool),
    CopyResponse,
    #[allow(dead_code)]
    CopyHeaders,
    CopyBody,
    CopyQuery,
    CopySelection,
    ResponseContentChanged(text_editor::Action),
    ToggleWordWrap,
    ValidateQuery,
    #[allow(dead_code)]
    QueryValidated(Result<(), crate::error::AppError>),
    IntrospectSchema,
    SchemaReceived(Result<GraphQLSchema, crate::error::AppError>, bool),
    SchemaSearchChanged(String),
    SchemaTypeSelected(String),
    InsertFieldIntoQuery(SchemaField),
    ToggleSchemaResponse,
    SaveToHistory,
    SavedToHistory(Result<(), crate::error::AppError>),
    SaveToCollection(i32, Option<i32>),
    SavedToCollection(Result<(), crate::error::AppError>),
    ToggleSaveMenu,
    AutocompleteSelected(String),
    TimeoutChanged(String),
    ThemeSelected(theme::CodeTheme),
    PrettifyQuery,
    ToggleBearerTokenVisible,
    ToggleApiKeyValueVisible,
    OAuth2StartAuth,
    OAuth2RefreshToken,
    OAuth2StartDeviceAuth,
    OAuth2CopyUserCode(String),
    OAuth2CopyAccessToken(String),
    OAuth2CopyRefreshToken(String),
    OAuth2AutoPollToggle(bool),
    StartSubscription,
    StopSubscription,
    /// Internal: the server acknowledged the connection and the subscription
    /// is active.
    SubscriptionReady,
    SubscriptionDisconnected(String),
    SubscriptionDataReceived(
        Result<crate::protocols::graphql::GraphQLResponse, crate::error::AppError>,
    ),
    SubscriptionEventsDropped(u64),
    SubscriptionError(String),
}

#[derive(Debug, Clone)]
pub struct SubscriptionEvent {
    pub id: String,
    #[allow(dead_code)]
    pub data: serde_json::Value,
    /// Pretty-printed, truncated preview of `data`, formatted once when the
    /// event arrives instead of on every frame in `view()`.
    pub preview: String,
    #[allow(dead_code)]
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionStatus {
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

impl std::fmt::Display for SubscriptionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SubscriptionStatus::Disconnected => write!(f, "Disconnected"),
            SubscriptionStatus::Connecting => write!(f, "Connecting..."),
            SubscriptionStatus::Connected => write!(f, "Connected"),
            SubscriptionStatus::Error(error) => write!(f, "Error: {error}"),
        }
    }
}

#[derive(Debug)]
pub struct GraphQLView {
    pub url_input: String,
    pub query_input: text_editor::Content,
    pub variables_input: text_editor::Content,
    pub operation_name: String,
    pub headers_editor: KeyValueEditor,
    pub auth: Auth,
    pub request_config: RequestConfig,
    active_tab: TabId,
    active_response_tab: ResponseTab,
    request_status: RequestStatus,
    pub subscription_status: SubscriptionStatus,
    pub subscription_events: Vec<SubscriptionEvent>,
    pub subscription_dropped_events: u64,
    pub subscription_id: Option<String>,
    pub last_response: Option<GraphQLResponse>,
    /// Pretty-printed copy of `last_response.data`, formatted once when the
    /// response arrives instead of on every frame in `view()`.
    response_data_pretty: Option<String>,
    pub response_body_editor: text_editor::Content,
    pub highlight_content: Option<text_editor::Content>,
    pub status_code: Option<u16>,
    pub content_type: Option<String>,
    pub response_headers: Vec<(String, String)>,
    pub response_duration: Option<std::time::Duration>,
    pub response_size: Option<u64>,
    pub highlighter_theme: theme::CodeTheme,
    pub word_wrap: bool,
    pub query_validation: Option<Result<(), crate::error::AppError>>,
    pub schema: Option<GraphQLSchema>,
    pub schema_loading: bool,
    schema_error: Option<String>,
    schema_show_response: bool,
    pub schema_search: String,
    pub schema_selected_type: Option<String>,
    pub show_save_menu: bool,
    pub last_save_status: Option<String>,
    pub autocomplete_suggestions: Vec<String>,
    pub show_bearer_token: bool,
    pub show_api_key_value: bool,
}

impl Clone for GraphQLView {
    fn clone(&self) -> Self {
        Self {
            url_input: self.url_input.clone(),
            query_input: text_editor::Content::with_text(&self.query_input.text()),
            variables_input: text_editor::Content::with_text(&self.variables_input.text()),
            operation_name: self.operation_name.clone(),
            headers_editor: self.headers_editor.clone(),
            auth: self.auth.clone(),
            request_config: self.request_config.clone(),
            active_tab: self.active_tab,
            active_response_tab: self.active_response_tab,
            request_status: self.request_status.clone(),
            last_response: self.last_response.clone(),
            response_data_pretty: self.response_data_pretty.clone(),
            response_body_editor: text_editor::Content::with_text(
                &self.response_body_editor.text(),
            ),
            highlight_content: self
                .highlight_content
                .as_ref()
                .map(|c| text_editor::Content::with_text(&c.text())),
            status_code: self.status_code,
            content_type: self.content_type.clone(),
            response_headers: self.response_headers.clone(),
            response_duration: self.response_duration,
            response_size: self.response_size,
            highlighter_theme: self.highlighter_theme,
            word_wrap: self.word_wrap,
            query_validation: self.query_validation.clone(),
            schema: self.schema.clone(),
            schema_loading: self.schema_loading,
            schema_error: self.schema_error.clone(),
            schema_show_response: self.schema_show_response,
            schema_search: self.schema_search.clone(),
            schema_selected_type: self.schema_selected_type.clone(),
            show_save_menu: self.show_save_menu,
            last_save_status: self.last_save_status.clone(),
            autocomplete_suggestions: self.autocomplete_suggestions.clone(),
            show_bearer_token: self.show_bearer_token,
            show_api_key_value: self.show_api_key_value,
            subscription_status: self.subscription_status.clone(),
            subscription_events: self.subscription_events.clone(),
            subscription_dropped_events: self.subscription_dropped_events,
            subscription_id: self.subscription_id.clone(),
        }
    }
}

impl GraphQLView {
    pub fn clone_for_send(&self) -> Self {
        Self {
            url_input: self.url_input.clone(),
            query_input: text_editor::Content::with_text(&self.query_input.text()),
            variables_input: text_editor::Content::with_text(&self.variables_input.text()),
            operation_name: self.operation_name.clone(),
            headers_editor: self.headers_editor.clone(),
            auth: self.auth.clone(),
            request_config: self.request_config.clone(),
            active_tab: self.active_tab,
            active_response_tab: self.active_response_tab,
            request_status: self.request_status.clone(),
            last_response: None,
            response_data_pretty: None,
            response_body_editor: text_editor::Content::new(),
            highlight_content: None,
            status_code: None,
            content_type: None,
            response_headers: Vec::new(),
            response_duration: None,
            response_size: None,
            highlighter_theme: self.highlighter_theme,
            word_wrap: self.word_wrap,
            query_validation: None,
            schema: self.schema.clone(),
            schema_loading: false,
            schema_error: None,
            schema_show_response: false,
            schema_search: self.schema_search.clone(),
            schema_selected_type: None,
            show_save_menu: false,
            last_save_status: None,
            autocomplete_suggestions: Vec::new(),
            show_bearer_token: self.show_bearer_token,
            show_api_key_value: self.show_api_key_value,
            subscription_status: self.subscription_status.clone(),
            subscription_events: self.subscription_events.clone(),
            subscription_dropped_events: self.subscription_dropped_events,
            subscription_id: self.subscription_id.clone(),
        }
    }
}

impl Default for GraphQLView {
    fn default() -> Self {
        Self {
            url_input: "https://countries.trevorblades.com/".to_string(),
            query_input: text_editor::Content::with_text(
                r"{
  countries {
    code
    name
    emoji
  }
}",
            ),
            variables_input: text_editor::Content::new(),
            operation_name: String::new(),
            headers_editor: KeyValueEditor::new("Add Header".to_string()),
            auth: Auth::default(),
            request_config: RequestConfig::default(),
            active_tab: TabId::Query,
            active_response_tab: ResponseTab::Body,
            request_status: RequestStatus::Idle,
            last_response: None,
            response_data_pretty: None,
            response_body_editor: text_editor::Content::new(),
            highlight_content: None,
            status_code: None,
            content_type: None,
            response_headers: Vec::new(),
            response_duration: None,
            response_size: None,
            highlighter_theme: theme::CodeTheme::default(),
            word_wrap: false,
            query_validation: None,
            schema: None,
            schema_loading: false,
            schema_error: None,
            schema_show_response: false,
            schema_search: String::new(),
            schema_selected_type: None,
            show_save_menu: false,
            last_save_status: None,
            autocomplete_suggestions: Vec::new(),
            show_bearer_token: false,
            show_api_key_value: false,
            subscription_status: SubscriptionStatus::Disconnected,
            subscription_events: Vec::new(),
            subscription_dropped_events: 0,
            subscription_id: None,
        }
    }
}

impl GraphQLView {
    pub fn apply_environment(&mut self, env: &crate::persistence::database::Environment) {
        for (key, value) in &env.variables {
            let placeholder = format!("{{{{{key}}}}}");
            self.url_input = self.url_input.replace(&placeholder, value);

            let new_query = self.query_input.text().replace(&placeholder, value);
            self.query_input = text_editor::Content::with_text(&new_query);

            let new_vars = self.variables_input.text().replace(&placeholder, value);
            self.variables_input = text_editor::Content::with_text(&new_vars);

            self.operation_name = self.operation_name.replace(&placeholder, value);

            for entry in &mut self.headers_editor.entries {
                entry.value = entry.value.replace(&placeholder, value);
            }

            match &mut self.auth {
                Auth::BearerToken(token) => {
                    *token = token.replace(&placeholder, value);
                }
                Auth::Basic { user, pass } => {
                    *user = user.replace(&placeholder, value);
                    *pass = pass.replace(&placeholder, value);
                }
                Auth::ApiKey {
                    key, value: val, ..
                } => {
                    *key = key.replace(&placeholder, value);
                    *val = val.replace(&placeholder, value);
                }
                Auth::Digest { user, pass } => {
                    *user = user.replace(&placeholder, value);
                    *pass = pass.replace(&placeholder, value);
                }
                Auth::OAuth2(config) => {
                    config.auth_url = config.auth_url.replace(&placeholder, value);
                    config.token_url = config.token_url.replace(&placeholder, value);
                    config.device_auth_url = config.device_auth_url.replace(&placeholder, value);
                    config.client_id = config.client_id.replace(&placeholder, value);
                    config.client_secret = config.client_secret.replace(&placeholder, value);
                    config.scopes = config.scopes.replace(&placeholder, value);
                    config.redirect_uri = config.redirect_uri.replace(&placeholder, value);
                    config.access_token = config.access_token.replace(&placeholder, value);
                    config.refresh_token = config.refresh_token.replace(&placeholder, value);
                }
                Auth::None => {}
            }
        }
    }

    fn update_autocomplete(&mut self) {
        if let Some(schema) = &self.schema {
            let query = self.query_input.text();
            let cursor = query.len();
            self.autocomplete_suggestions = get_autocomplete_suggestions(schema, &query, cursor);
        }
    }

    pub fn build_request(&self) -> Result<GraphQLRequest, crate::error::AppError> {
        let query = self.query_input.text();
        crate::protocols::graphql::validate_query(&query)?;

        let variables = if self.variables_input.text().trim().is_empty() {
            None
        } else {
            Some(crate::protocols::graphql::parse_variables(
                &self.variables_input.text(),
            )?)
        };

        let operation_name = if self.operation_name.trim().is_empty() {
            None
        } else {
            Some(self.operation_name.clone())
        };

        Ok(GraphQLRequest {
            query,
            variables,
            operation_name,
        })
    }

    pub fn build_http_request(
        &self,
    ) -> Result<crate::http_client::request::HttpRequest, crate::error::AppError> {
        let graphql_request = self.build_request()?;

        let mut headers: Vec<(String, String)> = self
            .headers_editor
            .entries
            .iter()
            .filter(|h| !h.key.is_empty())
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect();

        // Add Content-Type only if not already set by user
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }

        let mut final_url = self.url_input.clone();

        match &self.auth {
            Auth::BearerToken(token) if !token.is_empty() => {
                headers.push(("Authorization".to_string(), format!("Bearer {token}")));
            }
            Auth::Basic { user, pass } if !user.is_empty() || !pass.is_empty() => {
                let encoded = general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                headers.push(("Authorization".to_string(), format!("Basic {encoded}")));
            }
            Auth::ApiKey {
                key,
                value,
                location,
            } if !key.is_empty() => match location {
                crate::data::auth::ApiKeyLocation::Header => {
                    headers.push((key.clone(), value.clone()));
                }
                crate::data::auth::ApiKeyLocation::Query => {
                    let separator = if final_url.contains('?') { "&" } else { "?" };
                    final_url = format!(
                        "{}{}{}={}",
                        final_url,
                        separator,
                        urlencoding::encode(key),
                        urlencoding::encode(value)
                    );
                }
            },
            Auth::OAuth2(config) if !config.access_token.is_empty() => {
                headers.push((
                    "Authorization".to_string(),
                    format!("Bearer {}", config.access_token),
                ));
            }
            _ => {}
        }

        let body = graphql_request.to_json().unwrap_or_default();

        Ok(crate::http_client::request::HttpRequest {
            method: crate::http_client::request::HttpMethod::Post,
            url: final_url,
            headers,
            body: Some(body),
            config: self.request_config.clone(),
            multipart_fields: vec![],
            auth: Some(self.auth.clone()),
        })
    }

    pub fn build_introspection_request(&self) -> crate::http_client::request::HttpRequest {
        let graphql_request =
            GraphQLRequest::new(crate::protocols::graphql_schema::INTROSPECTION_QUERY);

        let mut headers: Vec<(String, String)> = self
            .headers_editor
            .entries
            .iter()
            .filter(|h| !h.key.is_empty())
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect();

        // Add Content-Type only if not already set by user
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }

        let mut final_url = self.url_input.clone();

        match &self.auth {
            Auth::BearerToken(token) if !token.is_empty() => {
                headers.push(("Authorization".to_string(), format!("Bearer {token}")));
            }
            Auth::Basic { user, pass } if !user.is_empty() || !pass.is_empty() => {
                let encoded = general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                headers.push(("Authorization".to_string(), format!("Basic {encoded}")));
            }
            Auth::ApiKey {
                key,
                value,
                location,
            } if !key.is_empty() => match location {
                crate::data::auth::ApiKeyLocation::Header => {
                    headers.push((key.clone(), value.clone()));
                }
                crate::data::auth::ApiKeyLocation::Query => {
                    let separator = if final_url.contains('?') { "&" } else { "?" };
                    final_url = format!(
                        "{}{}{}={}",
                        final_url,
                        separator,
                        urlencoding::encode(key),
                        urlencoding::encode(value)
                    );
                }
            },
            Auth::OAuth2(config) if !config.access_token.is_empty() => {
                headers.push((
                    "Authorization".to_string(),
                    format!("Bearer {}", config.access_token),
                ));
            }
            _ => {}
        }

        let body = graphql_request.to_json().unwrap_or_default();

        crate::http_client::request::HttpRequest {
            method: crate::http_client::request::HttpMethod::Post,
            url: final_url,
            headers,
            body: Some(body),
            config: self.request_config.clone(),
            multipart_fields: vec![],
            auth: Some(self.auth.clone()),
        }
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::UrlInputChanged(url) => self.url_input = url,
            Message::QueryChanged(action) => {
                self.query_input.perform(action);
                self.update_autocomplete();
            }
            Message::VariablesChanged(action) => self.variables_input.perform(action),
            Message::OperationNameChanged(name) => self.operation_name = name,
            Message::TabSelected(tab) => self.active_tab = tab,
            Message::ResponseTabSelected(tab) => self.active_response_tab = tab,
            Message::HeadersEditor(msg) => self.headers_editor.update(msg),
            Message::AuthTypeSelected(auth_type) => {
                self.auth = match auth_type {
                    AuthType::NoAuth => Auth::None,
                    AuthType::BearerToken => Auth::BearerToken(String::new()),
                    AuthType::BasicAuth => Auth::Basic {
                        user: String::new(),
                        pass: String::new(),
                    },
                    AuthType::ApiKey => Auth::ApiKey {
                        key: String::new(),
                        value: String::new(),
                        location: crate::data::auth::ApiKeyLocation::Header,
                    },
                    AuthType::Digest => Auth::Digest {
                        user: String::new(),
                        pass: String::new(),
                    },
                    AuthType::OAuth2 => Auth::OAuth2(Box::default()),
                };
            }
            Message::AuthInputChanged(input) => {
                self.auth.apply_input(input);
            }
            Message::SendRequest => {}
            Message::SetLoading => {
                if self.active_tab == TabId::Schema {
                    self.schema_show_response = true;
                }
                self.request_status = RequestStatus::Loading {
                    started_at: std::time::Instant::now(),
                };
                self.last_response = None;
                self.response_data_pretty = None;
                self.response_body_editor = text_editor::Content::new();
                self.highlight_content = None;
                self.status_code = None;
                self.content_type = None;
                self.response_duration = None;
                self.response_size = None;
            }
            Message::ResponseReceived(result, _) => match result {
                Ok(GraphQLHttpResponse {
                    response,
                    status,
                    headers,
                    duration,
                    size,
                }) => {
                    self.status_code = Some(status);
                    self.response_duration = Some(duration);
                    self.response_size = Some(size);
                    self.response_headers = headers.clone();
                    let ct = headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                        .map_or_else(|| "application/json".to_string(), |(_, v)| v.clone());
                    self.content_type = Some(ct);

                    let formatted = crate::protocols::graphql::format_response(&response);
                    self.response_body_editor = text_editor::Content::with_text(&formatted);
                    let fmt_len = formatted.len();
                    self.highlight_content = if fmt_len > 500_000 {
                        // Safe truncation at char boundary to avoid UTF-8 panic
                        let truncated = if let Some(idx) = formatted
                            .char_indices()
                            .map(|(i, _)| i)
                            .find(|&i| i >= 500_000)
                        {
                            &formatted[..idx]
                        } else {
                            &formatted
                        };
                        Some(text_editor::Content::with_text(truncated))
                    } else {
                        None
                    };
                    self.response_data_pretty = response
                        .data
                        .as_ref()
                        .and_then(|d| serde_json::to_string_pretty(d).ok());
                    let graphql_error_count = response.errors.len();
                    self.last_response = Some(response);
                    self.request_status = if !(200..300).contains(&status) {
                        RequestStatus::Error(format!("HTTP {status}"))
                    } else if graphql_error_count > 0 {
                        RequestStatus::Error(format!(
                            "GraphQL returned {graphql_error_count} error(s)"
                        ))
                    } else {
                        RequestStatus::Success
                    };
                }
                Err(e) => {
                    self.request_status = RequestStatus::Error(format!("Error: {e}"));
                    self.last_response = None;
                    self.response_data_pretty = None;
                    self.response_body_editor = text_editor::Content::new();
                    self.highlight_content = None;
                    self.status_code = None;
                    self.content_type = None;
                    self.response_duration = None;
                    self.response_size = None;
                }
            },
            Message::CopyResponse => {
                let text = self.response_body_editor.text();
                if !text.is_empty() {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(text);
                    }
                }
            }
            Message::CopyHeaders => {
                if !self.response_headers.is_empty() {
                    let text: String = self
                        .response_headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(&text);
                    }
                }
            }
            Message::CopyBody | Message::CopyQuery => {
                let text = match message {
                    Message::CopyQuery => self.query_input.text(),
                    _ => self.response_body_editor.text(),
                };
                if !text.is_empty() {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(text);
                    }
                }
            }
            Message::CopySelection => {
                if let Some(selection) = self
                    .highlight_content
                    .as_ref()
                    .unwrap_or(&self.response_body_editor)
                    .selection()
                {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(selection);
                    }
                }
            }
            Message::ResponseContentChanged(action) => {
                if !action.is_edit() {
                    self.highlight_content
                        .as_mut()
                        .unwrap_or(&mut self.response_body_editor)
                        .perform(action);
                }
            }
            Message::ToggleWordWrap => {
                self.word_wrap = !self.word_wrap;
            }
            Message::ValidateQuery => {
                self.query_validation = Some(crate::protocols::graphql::validate_query(
                    &self.query_input.text(),
                ));
            }
            Message::QueryValidated(result) => {
                self.query_validation = Some(result);
            }
            Message::IntrospectSchema => {
                self.active_tab = TabId::Schema;
                self.schema_loading = true;
                self.schema_error = None;
            }
            Message::SchemaReceived(result, _) => {
                self.schema_loading = false;
                match result {
                    Ok(schema) => {
                        let selected = self
                            .schema_selected_type
                            .as_ref()
                            .filter(|name| get_type_by_name(&schema, name).is_some())
                            .or_else(|| {
                                schema
                                    .query_type
                                    .as_ref()
                                    .filter(|name| get_type_by_name(&schema, name).is_some())
                            });
                        self.schema_selected_type = selected.cloned();
                        self.schema = Some(schema);
                        self.schema_error = None;
                    }
                    Err(error) => self.schema_error = Some(error.to_string()),
                }
            }
            Message::SchemaSearchChanged(search) => {
                self.schema_search = search;
            }
            Message::SchemaTypeSelected(type_name) => {
                self.schema_selected_type = Some(type_name);
            }
            Message::ToggleSchemaResponse => {
                self.schema_show_response = !self.schema_show_response;
            }
            Message::SaveToHistory => {
                self.show_save_menu = false;
            }
            Message::SavedToHistory(result) => match result {
                Ok(()) => {
                    self.last_save_status = Some("Saved to history".to_string());
                }
                Err(e) => {
                    self.last_save_status = Some(format!("Failed to save: {e}"));
                }
            },
            Message::SaveToCollection(_, _) => {
                self.show_save_menu = false;
            }
            Message::SavedToCollection(result) => match result {
                Ok(()) => {
                    self.last_save_status = Some("Saved to collection".to_string());
                }
                Err(e) => {
                    self.last_save_status = Some(format!("Failed to save: {e}"));
                }
            },
            Message::ToggleSaveMenu => {
                self.show_save_menu = !self.show_save_menu;
            }
            Message::AutocompleteSelected(suggestion) => {
                let query = self.query_input.text();
                let last_word_start = query
                    .rfind(|c: char| c.is_whitespace() || c == '{' || c == '(' || c == ':')
                    .map_or(0, |p| p + 1);
                let prefix = &query[..last_word_start];
                let new_query = format!("{prefix}{suggestion}");
                self.query_input = text_editor::Content::with_text(&new_query);
                self.autocomplete_suggestions.clear();
            }
            Message::InsertFieldIntoQuery(field) => {
                let selection = schema::field_selection(self.schema.as_ref(), &field);
                let query = self.query_input.text();
                if query.trim().is_empty() {
                    self.query_input =
                        text_editor::Content::with_text(&format!("{{\n  {selection}\n}}"));
                } else {
                    let mut cursor = self.query_input.cursor();
                    if cursor.position.line == 0 && cursor.position.column == 0 {
                        if let Some(first_line) = query.lines().next() {
                            let opening = first_line.trim_start();
                            if opening.starts_with('{') {
                                cursor.position.column = first_line.len() - opening.len() + 1;
                            }
                        }
                    }
                    cursor.selection = None;
                    self.query_input.move_to(cursor);
                    self.query_input
                        .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                            std::sync::Arc::new(format!("\n  {selection}\n")),
                        )));
                }
                self.query_validation = None;
                self.autocomplete_suggestions.clear();
                self.active_tab = TabId::Query;
            }
            Message::TimeoutChanged(secs) => {
                if let Ok(s) = secs.parse::<u64>() {
                    self.request_config.timeout = std::time::Duration::from_secs(s);
                }
            }
            Message::ThemeSelected(theme) => {
                self.highlighter_theme = theme;
            }
            Message::PrettifyQuery => {
                let query = self.query_input.text();
                let formatted = prettify_graphql(&query);
                self.query_input = text_editor::Content::with_text(&formatted);
            }
            Message::ToggleBearerTokenVisible => {
                self.show_bearer_token = !self.show_bearer_token;
            }
            Message::ToggleApiKeyValueVisible => {
                self.show_api_key_value = !self.show_api_key_value;
            }
            Message::OAuth2StartAuth => {
                // Handled in app.rs
            }
            Message::OAuth2RefreshToken => {
                // Handled in app.rs
            }
            Message::OAuth2StartDeviceAuth => {
                // Handled in app.rs
            }
            Message::OAuth2CopyUserCode(code) => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(code);
                }
            }
            Message::OAuth2CopyAccessToken(token) => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(token);
                }
            }
            Message::OAuth2CopyRefreshToken(token) => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(token);
                }
            }
            Message::OAuth2AutoPollToggle(_) => {
                // Handled in app.rs
            }
            Message::StartSubscription => {
                self.subscription_status = SubscriptionStatus::Connecting;
                self.subscription_events.clear();
                self.subscription_dropped_events = 0;
            }
            Message::StopSubscription => {
                self.subscription_status = SubscriptionStatus::Disconnected;
                self.subscription_id = None;
            }
            Message::SubscriptionReady => {
                self.subscription_status = SubscriptionStatus::Connected;
            }
            Message::SubscriptionEventsDropped(count) => {
                self.subscription_dropped_events =
                    self.subscription_dropped_events.saturating_add(count);
            }
            Message::SubscriptionDisconnected(reason) => {
                self.subscription_status = SubscriptionStatus::Disconnected;
                self.subscription_id = None;
                if !reason.is_empty() {
                    log::warn!("GraphQL subscription disconnected: {reason}");
                }
            }
            Message::SubscriptionDataReceived(result) => {
                match result {
                    Ok(response) => {
                        let data_value = serde_json::to_value(&response).unwrap_or_default();
                        let preview = {
                            let pretty = serde_json::to_string_pretty(&data_value)
                                .unwrap_or_else(|_| data_value.to_string());
                            let truncated: String = pretty.chars().take(100).collect();
                            if pretty.chars().count() > 100 {
                                format!("{truncated}...")
                            } else {
                                truncated
                            }
                        };
                        let event = SubscriptionEvent {
                            id: format!(
                                "evt_{}",
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis()
                            ),
                            data: data_value,
                            preview,
                            timestamp: crate::utils::timestamp_seconds(),
                        };
                        self.subscription_events.push(event);
                        // Keep last 1000 events
                        if self.subscription_events.len() > 1000 {
                            let excess = self.subscription_events.len() - 1000;
                            self.subscription_events.drain(..excess);
                        }
                        // Update response display with latest data
                        self.last_response = Some(response.clone());
                        self.response_data_pretty = response
                            .data
                            .as_ref()
                            .and_then(|d| serde_json::to_string_pretty(d).ok());
                        let formatted = crate::protocols::graphql::format_response(&response);
                        self.response_body_editor = text_editor::Content::with_text(&formatted);
                    }
                    Err(e) => {
                        log::error!("GraphQL subscription error: {e}");
                    }
                }
            }
            Message::SubscriptionError(e) => {
                log::error!("GraphQL subscription error: {e}");
                self.subscription_status = SubscriptionStatus::Error(e);
                self.subscription_id = None;
            }
        }
    }

    pub fn view(&self, dark_mode: bool, size: iced::Size) -> Element<'_, Message, Theme, Renderer> {
        let highlight = self.highlighter_theme.resolve(dark_mode);
        let timeout_value = self.request_config.timeout.as_secs().to_string();
        let is_loading = matches!(self.request_status, RequestStatus::Loading { .. });

        let url_bar = row![
            text("POST")
                .size(12)
                .font(theme::heading_font())
                .style(|theme| iced::widget::text::Style {
                    color: Some(theme::palette(theme).method_color("POST"))
                }),
            text_input("GraphQL endpoint URL", &self.url_input)
                .on_input(Message::UrlInputChanged)
                .on_submit_maybe(
                    (!is_loading && !self.url_input.trim().is_empty())
                        .then_some(Message::SendRequest)
                )
                .font(iced::Font::MONOSPACE)
                .size(13)
                .padding([8, 10])
                .style(theme::field),
            button(
                row![
                    if is_loading {
                        lucide::loader().size(14)
                    } else {
                        lucide::send().size(14)
                    },
                    text(if is_loading { "Sending…" } else { "Send" })
                        .size(13)
                        .font(theme::heading_font())
                ]
                .spacing(6)
                .align_y(Alignment::Center)
            )
            .padding([8, 12])
            .style(theme::action_button)
            .on_press_maybe(
                (!is_loading && !self.url_input.trim().is_empty()).then_some(Message::SendRequest)
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([10, 12]);

        let save_button = button(text("Save").size(13))
            .style(theme::secondary_button)
            .on_press(Message::ToggleSaveMenu);
        let save_menu: Element<'_, Message> = if self.show_save_menu {
            row![
                button(text("Save to History").size(12))
                    .style(theme::secondary_button)
                    .on_press(Message::SaveToHistory),
                button(text("Save to Collection").size(12))
                    .style(theme::secondary_button)
                    .on_press(Message::SaveToCollection(0, None)),
            ]
            .spacing(6)
            .into()
        } else {
            iced::widget::Space::new().into()
        };

        let (sub_label, sub_message) = match &self.subscription_status {
            SubscriptionStatus::Disconnected | SubscriptionStatus::Error(_) => {
                ("Subscribe", Some(Message::StartSubscription))
            }
            SubscriptionStatus::Connecting => ("Connecting…", None),
            SubscriptionStatus::Connected => ("Unsubscribe", Some(Message::StopSubscription)),
        };

        let is_schema = self.active_tab == TabId::Schema;
        let introspect: Element<'_, Message> = if is_schema {
            iced::widget::Space::new().into()
        } else {
            button(text("Introspect").size(13))
                .style(theme::secondary_button)
                .on_press_maybe(
                    (!self.schema_loading && !self.url_input.trim().is_empty())
                        .then_some(Message::IntrospectSchema),
                )
                .into()
        };
        let mut operation_controls = row![
            text_input("Operation name (optional)", &self.operation_name)
                .on_input(Message::OperationNameChanged)
                .padding([6, 8])
                .size(13)
                .width(188)
                .style(theme::field),
            row![
                text("Timeout (s)").size(12),
                text_input("30", &timeout_value)
                    .on_input(Message::TimeoutChanged)
                    .width(46)
                    .size(13)
                    .padding([6, 7])
                    .style(theme::field),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            introspect,
            save_button,
            button(
                row![lucide::radio().size(13), text(sub_label).size(13)]
                    .spacing(5)
                    .align_y(Alignment::Center)
            )
            .style(theme::secondary_button)
            .on_press_maybe(sub_message),
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        if !is_schema {
            operation_controls = operation_controls
                .push(
                    button(text("Prettify").size(13))
                        .style(theme::secondary_button)
                        .on_press(Message::PrettifyQuery),
                )
                .push(
                    pick_list(
                        theme::CodeTheme::ALL,
                        Some(self.highlighter_theme),
                        Message::ThemeSelected,
                    )
                    .text_size(12)
                    .padding([6, 7])
                    .style(theme::picker),
                );
        }

        let query_tab = {
            let editor = text_editor(&self.query_input)
                .on_action(Message::QueryChanged)
                .highlight("graphql", highlight)
                .font(iced::Font::MONOSPACE)
                .size(13)
                .padding(10)
                .style(theme::code_editor(highlight))
                .height(Length::Fill);
            let context_menu = ContextMenu::new(editor, || {
                column![
                    button(row![lucide::copy().size(12), text(" Copy Query")].spacing(4))
                        .on_press(Message::CopyQuery),
                    button(row![lucide::check().size(12), text(" Validate")].spacing(4))
                        .on_press(Message::ValidateQuery),
                ]
                .into()
            });

            let editor_with_autocomplete: Element<'_, Message, Theme, Renderer> =
                if self.autocomplete_suggestions.is_empty() {
                    container(context_menu)
                        .padding(5)
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into()
                } else {
                    let mut suggestions_list = column![].spacing(2);
                    for suggestion in &self.autocomplete_suggestions {
                        let s = suggestion.clone();
                        suggestions_list = suggestions_list.push(
                            button(text(suggestion.clone()).size(12))
                                .style(theme::selectable_button(false))
                                .on_press(Message::AutocompleteSelected(s))
                                .width(Length::Fill),
                        );
                    }
                    let suggestions_popup =
                        container(scrollable(suggestions_list).height(Length::Shrink))
                            .max_height((size.height * 0.15).clamp(55.0, 128.0))
                            .padding(4)
                            .width(Length::Fill)
                            .style(theme::card);

                    column![context_menu, suggestions_popup]
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .into()
                };

            container(editor_with_autocomplete)
                .padding(5)
                .width(Length::Fill)
                .height(Length::Fill)
        };

        let variables_tab = {
            let editor = text_editor(&self.variables_input)
                .on_action(Message::VariablesChanged)
                .highlight("json", highlight)
                .font(iced::Font::MONOSPACE)
                .size(13)
                .padding(10)
                .style(theme::code_editor(highlight))
                .height(Length::Fill);
            container(editor)
                .padding(5)
                .width(Length::Fill)
                .height(Length::Fill)
        };

        let headers_tab = container(
            scrollable(self.headers_editor.view().map(Message::HeadersEditor)).height(Length::Fill),
        )
        .padding(10)
        .width(Length::Fill)
        .height(Length::Fill);

        let auth_tab = container(self.create_auth_tab_content())
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill);

        let schema_tab = if is_schema {
            self.create_schema_tab(size.width)
        } else {
            iced::widget::Space::new().into()
        };
        let tabs = Tabs::new(Message::TabSelected)
            .push(TabId::Query, TabLabel::Text("Query".to_string()), query_tab)
            .push(
                TabId::Variables,
                TabLabel::Text("Variables".to_string()),
                variables_tab,
            )
            .push(
                TabId::Headers,
                TabLabel::Text("Headers".to_string()),
                headers_tab,
            )
            .push(
                TabId::Authorization,
                TabLabel::Text("Auth".to_string()),
                auth_tab,
            )
            .push(
                TabId::Schema,
                TabLabel::Text("Schema".to_string()),
                schema_tab,
            )
            .set_active_tab(&self.active_tab)
            .tab_bar_style(theme::tabs)
            .tab_bar_width(Length::Fixed(430.0))
            .tab_label_padding([7, 5])
            .tab_label_spacing(4)
            .text_size(12.0)
            .width(Length::Fill)
            .height(Length::FillPortion(if is_schema { 8 } else { 5 }));

        let validation_indicator: Element<'_, Message, Theme, Renderer> =
            match &self.query_validation {
                Some(Ok(())) => text("Valid")
                    .size(12)
                    .color(Color::from_rgb(0.2, 0.7, 0.3))
                    .into(),
                Some(Err(e)) => text(e.to_string())
                    .size(12)
                    .color(Color::from_rgb(0.8, 0.2, 0.2))
                    .into(),
                None => column![].into(),
            };

        let graphql_warning: Element<'_, Message, Theme, Renderer> = {
            let has_auth = !matches!(self.auth, crate::data::auth::Auth::None);
            let is_http = self.url_input.starts_with("http://");
            if is_http && has_auth {
                container(
                    row![
                        lucide::triangle_alert()
                            .size(14)
                            .color(Color::from_rgb(1.0, 0.8, 0.0)),
                        text("Warning: Sending credentials over plaintext HTTP")
                            .size(12)
                            .color(Color::from_rgb(1.0, 0.8, 0.0)),
                    ]
                    .spacing(8),
                )
                .padding(8)
                .style(|_theme: &Theme| iced::widget::container::Style {
                    background: Some(iced::Color::from_rgba(1.0, 0.8, 0.0, 0.15).into()),
                    border: iced::Border::default()
                        .color(iced::Color::from_rgba(1.0, 0.8, 0.0, 0.4))
                        .width(1)
                        .rounded(4),
                    ..Default::default()
                })
                .into()
            } else {
                column![].into()
            }
        };

        let main_column = column![
            url_bar,
            graphql_warning,
            container(
                operation_controls
                    .push(save_menu)
                    .push(validation_indicator)
                    .width(Length::Fill)
                    .wrap()
            )
            .padding(iced::Padding {
                top: 0.0,
                right: 12.0,
                bottom: 7.0,
                left: 12.0
            }),
            tabs,
        ];
        if is_schema && !self.schema_show_response {
            return main_column.width(Length::Fill).height(Length::Fill).into();
        }

        let response_area: Element<Message> = match &self.request_status {
            RequestStatus::Idle => {
                let placeholder = if let Some(Err(e)) = &self.query_validation {
                    container(
                        column![
                            text("Send a query to see the response.").size(13),
                            text(e.to_string())
                                .size(12)
                                .color(Color::from_rgb(0.8, 0.2, 0.2)),
                        ]
                        .spacing(5),
                    )
                } else {
                    container(text("Send a query to see the response.").size(13))
                };
                placeholder
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .into()
            }
            RequestStatus::Loading { started_at } => {
                let elapsed = started_at.elapsed().as_millis();
                let elapsed_text = if elapsed < 1000 {
                    format!("{elapsed}ms")
                } else {
                    format!("{:.1}s", elapsed as f64 / 1000.0)
                };
                container(
                    column![
                        iced_aw::Spinner::new().width(32).height(32),
                        text(format!("Sending request... ({elapsed_text})")).size(14),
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
                let response_tabs = Tabs::new(Message::ResponseTabSelected)
                    .push(ResponseTab::Body, TabLabel::Text("Body".to_string()), {
                        if self.word_wrap {
                            let body_text = self.response_body_editor.text();
                            let wrapped = text(body_text).size(13).font(iced::Font::MONOSPACE);
                            let context_menu = ContextMenu::new(scrollable(wrapped), || {
                                column![button(
                                    row![lucide::copy().size(12), text(" Copy Body")].spacing(4)
                                )
                                .on_press(Message::CopyBody)]
                                .into()
                            });
                            container(context_menu)
                        } else {
                            let body_len = self.response_body_editor.text().len();
                            let is_truncated = self.highlight_content.is_some();
                            let highlight_ref = self.highlight_content.as_ref()
                                .unwrap_or(&self.response_body_editor);

                            let editor = text_editor(highlight_ref)
                                .on_action(Message::ResponseContentChanged)
                                .wrapping(iced::widget::text::Wrapping::None)
                                .highlight("json", highlight)
                .font(iced::Font::MONOSPACE)
                .size(13)
                .padding(10)
                .style(theme::code_editor(highlight))
                .height(Length::Fill);

                            let truncated_banner = if is_truncated {
                                Some(
                                    container(
                                        row![
                                            lucide::info().size(12).color(Color::from_rgb(0.3, 0.6, 0.9)),
                                            text(format!(
                                                "Showing first {:.0} KB of {:.0} KB with syntax highlighting. Full response available via Copy.",
                                                500_000.0 / 1024.0,
                                                body_len as f64 / 1024.0
                                            ))
                                            .size(11)
                                            .color(Color::from_rgb(0.5, 0.6, 0.8)),
                                        ]
                                        .spacing(6)
                                        .align_y(Alignment::Center),
                                    )
                                    .padding(iced::Padding::from([6, 10]))
                                    .style(|_: &Theme| iced::widget::container::Style {
                                        background: Some(Color::from_rgb(0.12, 0.15, 0.22).into()),
                                        border: iced::Border::default()
                                            .rounded(4)
                                            .color(Color::from_rgb(0.2, 0.3, 0.5))
                                            .width(1),
                                        ..iced::widget::container::Style::default()
                                    })
                                )
                            } else {
                                None
                            };

                            let context_menu = ContextMenu::new(editor, || {
                                column![
                                    button(
                                        row![lucide::copy().size(12), text(" Copy Selection")]
                                            .spacing(4)
                                    )
                                    .on_press(Message::CopySelection),
                                    button(
                                        row![lucide::copy().size(12), text(" Copy Body")]
                                            .spacing(4)
                                    )
                                    .on_press(Message::CopyBody),
                                ]
                                .into()
                            });

                            if let Some(banner) = truncated_banner {
                                container(column![banner, context_menu])
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                            } else {
                                container(context_menu)
                                    .width(Length::Fill)
                                    .height(Length::Fill)
                            }
                        }
                    })
                    .push(
                        ResponseTab::Headers,
                        TabLabel::Text("Headers".to_string()),
                        self.create_response_data_view(),
                    )
                    .set_active_tab(&self.active_response_tab)
                    .tab_bar_style(theme::tabs)
                    .tab_bar_width(Length::Fixed(225.0))
                    .tab_label_padding([7, 5])
                    .tab_label_spacing(4)
                    .text_size(12.0)
                    .width(Length::Fill)
                    .height(Length::Fill);

                container(response_tabs)
                    .padding([6, 12])
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
            RequestStatus::Error(error_message) => {
                container(text(format!("Error: {error_message}")))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .into()
            }
        };

        let status_text: Element<'_, Message> = if let Some(status) = self.status_code {
            container(text(format!("{status} {}", theme::status_label(status))).size(12))
                .padding([4, 6])
                .style(move |theme| {
                    let palette = theme::palette(theme);
                    container::Style::default()
                        .background(palette.status_badge_bg(status))
                        .color(palette.status_color(status))
                        .border(iced::Border::default().rounded(4))
                })
                .into()
        } else {
            iced::widget::Space::new().into()
        };

        let save_status: Element<'_, Message, Theme, Renderer> =
            if let Some(msg) = &self.last_save_status {
                text(msg.clone())
                    .size(11)
                    .color(Color::from_rgb(0.2, 0.7, 0.3))
                    .into()
            } else {
                column![].into()
            };

        let duration_text = text(
            self.response_duration
                .map_or_else(String::new, |d| format!("{d:.2?}")),
        )
        .size(12);

        let size_text = text(self.response_size.map_or_else(String::new, |s| {
            if s > 1024 {
                format!("{:.1} KB", s as f64 / 1024.0)
            } else {
                format!("{s} B")
            }
        }))
        .size(14);

        let response_label = text("Response").size(13).font(theme::heading_font());

        let copy_button = if matches!(
            self.request_status,
            RequestStatus::Success | RequestStatus::Error(_)
        ) {
            Element::from(
                button(row![lucide::copy().size(14), text(" Copy")].spacing(4))
                    .style(theme::secondary_button)
                    .on_press(Message::CopyResponse),
            )
        } else {
            Element::from(column![])
        };

        let wrap_toggle: Element<'_, Message, Theme, Renderer> =
            if matches!(self.request_status, RequestStatus::Success) {
                Element::from(
                    button(row![lucide::wrap_text().size(14), text("Wrap").size(12),].spacing(4))
                        .style(theme::selectable_button(self.word_wrap))
                        .on_press(Message::ToggleWordWrap),
                )
            } else {
                Element::from(column![])
            };

        main_column
            .push(rule::horizontal(1).style(theme::divider))
            .push({
                let sub_status_text: Element<'_, Message, Theme, Renderer> =
                    match &self.subscription_status {
                        SubscriptionStatus::Disconnected => iced::widget::Space::new().into(),
                        SubscriptionStatus::Connecting => text("Subscription: Connecting...")
                            .size(12)
                            .color(Color::from_rgb(0.8, 0.7, 0.1))
                            .into(),
                        SubscriptionStatus::Connected => text(format!(
                            "Subscription: Connected ({} events)",
                            self.subscription_events.len()
                        ))
                        .size(12)
                        .color(Color::from_rgb(0.2, 0.7, 0.3))
                        .into(),
                        SubscriptionStatus::Error(error) => {
                            text(format!("Subscription error: {error}"))
                                .size(12)
                                .color(Color::from_rgb(0.8, 0.2, 0.2))
                                .into()
                        }
                    };
                let sub_status_text = if self.subscription_dropped_events > 0 {
                    row![
                        sub_status_text,
                        text(format!("Dropped: {}", self.subscription_dropped_events))
                            .size(11)
                            .color(Color::from_rgb(0.95, 0.65, 0.15))
                    ]
                    .spacing(10)
                    .into()
                } else {
                    sub_status_text
                };
                let event_count = self.subscription_events.len();
                let sub_events_display: Element<'_, Message, Theme, Renderer> = if event_count > 0 {
                    let mut events_list = column![].spacing(2);
                    // Show last 10 events
                    let start = event_count.saturating_sub(10);
                    for event in &self.subscription_events[start..] {
                        events_list = events_list.push(
                            text(format!(
                                "{}: {}",
                                crate::utils::truncate_str(&event.id, 8),
                                event.preview
                            ))
                            .size(10)
                            .color(Color::from_rgb(0.6, 0.6, 0.6)),
                        );
                    }
                    scrollable(events_list).height(Length::Fixed(66.0)).into()
                } else {
                    column![].into()
                };
                column![sub_status_text, sub_events_display].spacing(4)
            })
            .push(
                column![
                    container(
                        row![
                            response_label,
                            status_text,
                            duration_text,
                            size_text,
                            save_status,
                            copy_button,
                            wrap_toggle
                        ]
                        .spacing(8)
                        .width(Length::Fill)
                        .align_y(Alignment::Center)
                        .wrap()
                    )
                    .width(Length::Fill)
                    .padding([7, 12])
                    .style(theme::chrome),
                    response_area,
                ]
                .height(Length::FillPortion(if is_schema { 4 } else { 6 })),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn create_auth_tab_content(&self) -> Element<'_, Message, Theme, Renderer> {
        let oauth2_content: Element<'_, Message, Theme, Renderer> = match &self.auth {
            Auth::OAuth2(config) => {
                let grant_type_fields = match config.grant_type {
                    crate::data::auth::OAuth2GrantType::AuthorizationCode => column![
                        text_input("Authorization URL", &config.auth_url)
                            .on_input(|u| Message::AuthInputChanged(AuthInput::OAuth2AuthUrl(u)))
                            .padding(10),
                        text_input("Token URL", &config.token_url)
                            .on_input(|u| Message::AuthInputChanged(AuthInput::OAuth2TokenUrl(u)))
                            .padding(10),
                        text_input("Redirect URI", &config.redirect_uri)
                            .on_input(|u| Message::AuthInputChanged(AuthInput::OAuth2RedirectUri(
                                u
                            )))
                            .padding(10),
                        row![
                            text("PKCE:"),
                            button(if config.pkce_enabled { "ON" } else { "OFF" }).on_press(
                                Message::AuthInputChanged(AuthInput::OAuth2PkceEnabled(
                                    !config.pkce_enabled
                                ))
                            ),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                        button(row![lucide::key().size(14), text(" Get Authorization")].spacing(4))
                            .on_press(Message::OAuth2StartAuth),
                    ]
                    .spacing(10),
                    crate::data::auth::OAuth2GrantType::ClientCredentials => column![
                        text_input("Token URL", &config.token_url)
                            .on_input(|u| Message::AuthInputChanged(AuthInput::OAuth2TokenUrl(u)))
                            .padding(10),
                        text_input("Scopes (space-separated)", &config.scopes)
                            .on_input(|s| Message::AuthInputChanged(AuthInput::OAuth2Scopes(s)))
                            .padding(10),
                        button(row![lucide::key().size(14), text(" Get Token")].spacing(4))
                            .on_press(Message::OAuth2RefreshToken),
                    ]
                    .spacing(10),
                    crate::data::auth::OAuth2GrantType::DeviceCode => column![
                        text_input("Device Auth URL", &config.device_auth_url)
                            .on_input(|u| Message::AuthInputChanged(
                                AuthInput::OAuth2DeviceAuthUrl(u)
                            ))
                            .padding(10),
                        if config.user_code.is_empty() {
                            Element::from(
                                button(
                                    row![
                                        lucide::smartphone().size(14),
                                        text(" Start Device Authorization")
                                    ]
                                    .spacing(4),
                                )
                                .on_press(Message::OAuth2StartDeviceAuth),
                            )
                        } else {
                            let poll_button_text = if config.auto_polling {
                                "Stop Auto-Polling"
                            } else {
                                "Start Auto-Polling"
                            };
                            let poll_button_icon = if config.auto_polling {
                                lucide::square().size(12)
                            } else {
                                lucide::refresh_cw().size(12)
                            };
                            Element::from(
                                column![
                                    container(
                                        text(format!("  {}  ", config.user_code))
                                            .size(24)
                                            .color(Color::from_rgb(0.0, 0.5, 1.0))
                                    )
                                    .padding(15)
                                    .center_x(Length::Fill)
                                    .style(iced::widget::container::rounded_box),
                                    text(format!("Open: {}", config.verification_uri)).size(12),
                                    button(
                                        row![lucide::copy().size(12), text(" Copy User Code")]
                                            .spacing(4)
                                    )
                                    .on_press({
                                        let code = config.user_code.clone();
                                        Message::OAuth2CopyUserCode(code)
                                    }),
                                    button(
                                        row![poll_button_icon, text(poll_button_text)].spacing(4)
                                    )
                                    .on_press(Message::OAuth2AutoPollToggle(!config.auto_polling)),
                                    if config.auto_polling {
                                        Element::from(
                                            text("Polling...")
                                                .size(11)
                                                .color(Color::from_rgb(0.2, 0.7, 0.3)),
                                        )
                                    } else {
                                        Element::from(column![])
                                    },
                                ]
                                .spacing(8),
                            )
                        },
                    ]
                    .spacing(10),
                    crate::data::auth::OAuth2GrantType::Implicit => column![
                        text_input("Authorization URL", &config.auth_url)
                            .on_input(|u| Message::AuthInputChanged(AuthInput::OAuth2AuthUrl(u)))
                            .padding(10),
                        text_input("Redirect URI", &config.redirect_uri)
                            .on_input(|u| Message::AuthInputChanged(AuthInput::OAuth2RedirectUri(
                                u
                            )))
                            .padding(10),
                        text_input("Scopes (space-separated)", &config.scopes)
                            .on_input(|s| Message::AuthInputChanged(AuthInput::OAuth2Scopes(s)))
                            .padding(10),
                        button(row![lucide::key().size(14), text(" Get Authorization")].spacing(4))
                            .on_press(Message::OAuth2StartAuth),
                    ]
                    .spacing(10),
                };

                column![
                    row![
                        text("OAuth 2.0").size(16),
                        pick_list(
                            &crate::data::auth::OAuth2GrantType::ALL[..],
                            Some(config.grant_type.clone()),
                            |gt| Message::AuthInputChanged(AuthInput::OAuth2GrantType(gt)),
                        )
                        .padding(10),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    text_input("Client ID", &config.client_id)
                        .on_input(|id| Message::AuthInputChanged(AuthInput::OAuth2ClientId(id)))
                        .padding(10),
                    text_input("Client Secret", &config.client_secret)
                        .on_input(|s| Message::AuthInputChanged(AuthInput::OAuth2ClientSecret(s)))
                        .padding(10)
                        .secure(true),
                    grant_type_fields,
                    rule::horizontal(10),
                    text("Tokens").size(14),
                    row![
                        text_input("Access Token", &config.access_token)
                            .on_input(|t| Message::AuthInputChanged(AuthInput::OAuth2AccessToken(
                                t
                            )))
                            .padding(10)
                            .secure(true),
                        button(lucide::copy().size(14)).on_press({
                            let token = config.access_token.clone();
                            Message::OAuth2CopyAccessToken(token)
                        }),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                    row![
                        text_input("Refresh Token", &config.refresh_token)
                            .on_input(|t| Message::AuthInputChanged(AuthInput::OAuth2RefreshToken(
                                t
                            )))
                            .padding(10)
                            .secure(true),
                        button(lucide::copy().size(14)).on_press({
                            let token = config.refresh_token.clone();
                            Message::OAuth2CopyRefreshToken(token)
                        }),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                    if config.status.to_string().is_empty() {
                        Element::from(column![])
                    } else {
                        Element::from(text(config.status.to_string()).size(12).color(
                            match &config.status {
                                crate::data::auth::OAuth2Status::Error(_) => {
                                    Color::from_rgb(0.8, 0.2, 0.2)
                                }
                                crate::data::auth::OAuth2Status::Success(_) => {
                                    Color::from_rgb(0.2, 0.7, 0.3)
                                }
                                crate::data::auth::OAuth2Status::Loading => {
                                    Color::from_rgb(0.8, 0.7, 0.1)
                                }
                                _ => Color::from_rgb(0.5, 0.5, 0.5),
                            },
                        ))
                    },
                ]
                .spacing(10)
                .into()
            }
            _ => column![].into(),
        };

        crate::ui::components::auth_panel::auth_panel(
            &self.auth,
            self.show_bearer_token,
            self.show_api_key_value,
            Message::AuthTypeSelected,
            |t| Message::AuthInputChanged(AuthInput::BearerToken(t)),
            |_| Message::ToggleBearerTokenVisible,
            |u| Message::AuthInputChanged(AuthInput::BasicUser(u)),
            |p| Message::AuthInputChanged(AuthInput::BasicPass(p)),
            |k| Message::AuthInputChanged(AuthInput::ApiKeyKey(k)),
            |v| Message::AuthInputChanged(AuthInput::ApiKeyValue(v)),
            |loc| Message::AuthInputChanged(AuthInput::ApiKeyLocation(loc)),
            |_| Message::ToggleApiKeyValueVisible,
            |u| Message::AuthInputChanged(AuthInput::DigestUser(u)),
            |p| Message::AuthInputChanged(AuthInput::DigestPass(p)),
            oauth2_content,
        )
    }

    fn create_response_data_view(&self) -> Element<'_, Message, Theme, Renderer> {
        if let Some(response) = &self.last_response {
            let mut items = column![].spacing(8);

            if let Some(data_str) = &self.response_data_pretty {
                items = items.push(
                    row![text("Data:").size(14).color(Color::from_rgb(0.5, 0.5, 0.5)),].spacing(8),
                );
                items = items.push(text(data_str.clone()).size(13).font(iced::Font::MONOSPACE));
            }

            if !response.errors.is_empty() {
                items = items.push(rule::horizontal(5));
                items = items.push(
                    text(format!("Errors ({}):", response.errors.len()))
                        .size(14)
                        .color(Color::from_rgb(0.8, 0.3, 0.3)),
                );
                for (i, err) in response.errors.iter().enumerate() {
                    let mut err_col = column![].spacing(2);

                    err_col = err_col.push(
                        text(format!("{}. {}", i + 1, err.message))
                            .size(13)
                            .color(Color::from_rgb(0.8, 0.3, 0.3)),
                    );

                    if !err.locations.is_empty() {
                        let locs: Vec<String> = err
                            .locations
                            .iter()
                            .map(|l| format!("line {} col {}", l.line, l.column))
                            .collect();
                        err_col = err_col.push(
                            text(format!("  at {}", locs.join(", ")))
                                .size(11)
                                .color(Color::from_rgb(0.6, 0.4, 0.4)),
                        );
                    }

                    if !err.path.is_empty() {
                        let path: String = err
                            .path
                            .iter()
                            .map(std::string::ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(".");
                        err_col = err_col.push(
                            row![
                                text("  path: ")
                                    .size(11)
                                    .color(Color::from_rgb(0.5, 0.5, 0.5)),
                                text(path)
                                    .size(11)
                                    .color(Color::from_rgb(0.9, 0.7, 0.3))
                                    .font(iced::Font::MONOSPACE),
                            ]
                            .spacing(2),
                        );
                    }

                    if let Some(extensions) = &err.extensions {
                        if let Some(code) = extensions.get("code").and_then(|v| v.as_str()) {
                            err_col = err_col.push(
                                row![
                                    text("  code: ")
                                        .size(11)
                                        .color(Color::from_rgb(0.5, 0.5, 0.5)),
                                    text(code.to_string())
                                        .size(11)
                                        .color(Color::from_rgb(0.8, 0.6, 0.2))
                                        .font(iced::Font::MONOSPACE),
                                ]
                                .spacing(2),
                            );
                        }
                    }

                    items = items.push(
                        container(err_col)
                            .padding(iced::Padding::from([4, 8]))
                            .style(move |_: &Theme| iced::widget::container::Style {
                                background: Some(iced::Color::from_rgba(0.8, 0.1, 0.1, 0.1).into()),
                                border: iced::Border::default()
                                    .rounded(4)
                                    .color(iced::Color::from_rgba(0.8, 0.2, 0.2, 0.3)),
                                ..iced::widget::container::Style::default()
                            }),
                    );
                }
            }

            container(scrollable(items))
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            container(text("No response data available."))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
        }
    }
}

fn prettify_graphql(query: &str) -> String {
    let mut result = String::new();
    let mut indent = 0;
    let chars: Vec<char> = query.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let c = chars[i];

        match c {
            '{' | '(' => {
                result.push(c);
                indent += 1;
                result.push('\n');
                result.push_str(&"  ".repeat(indent));
            }
            '}' | ')' => {
                indent = indent.saturating_sub(1);
                result.push('\n');
                result.push_str(&"  ".repeat(indent));
                result.push(c);
            }
            ',' => {
                result.push(c);
                result.push('\n');
                result.push_str(&"  ".repeat(indent));
            }
            '"' => {
                result.push(c);
                i += 1;
                while i < len && chars[i] != '"' {
                    if chars[i] == '\\' {
                        result.push(chars[i]);
                        i += 1;
                        if i < len {
                            result.push(chars[i]);
                        }
                    } else {
                        result.push(chars[i]);
                    }
                    i += 1;
                }
                if i < len {
                    result.push('"');
                }
            }
            '#' => {
                while i < len && chars[i] != '\n' {
                    result.push(chars[i]);
                    i += 1;
                }
                continue;
            }
            '.' if i + 2 < len && chars[i + 1] == '.' && chars[i + 2] == '.' => {
                result.push_str("...");
                i += 2;
                while i < len && chars[i] == ' ' {
                    result.push(chars[i]);
                    i += 1;
                }
                continue;
            }
            '@' => {
                result.push('@');
                i += 1;
                while i < len && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    result.push(chars[i]);
                    i += 1;
                }
                continue;
            }
            ' ' | '\t' | '\r' => {
                if !result.ends_with('\n') && !result.ends_with(' ') && !result.is_empty() {
                    result.push(' ');
                }
            }
            '\n' => {
                if !result.ends_with('\n') && !result.is_empty() {
                    result.push('\n');
                    result.push_str(&"  ".repeat(indent));
                }
            }
            _ => {
                result.push(c);
            }
        }
        i += 1;
    }

    result.trim().to_string()
}
