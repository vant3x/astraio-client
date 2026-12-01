mod auth_tab;
mod body_tab;
pub(crate) mod builders;
mod cookies_tab;
mod helpers;
mod json_highlighter;
mod response_area;
mod response_preview;
mod scripts_tab;
mod settings_tab;
mod snippets_panel;
mod tests;
mod views;

pub use response_preview::ResponsePreview;

use crate::data::auth::{Auth, AuthType};
use crate::data::auth_input::AuthInput;
use crate::http_client::config::RequestConfig;
use crate::http_client::response::HttpResponse;
use crate::http_client::snippets::SnippetFormat;
use crate::protocols::scripts::RequestScripts;
use crate::ui::components::key_value_editor::{self, KeyValueEditor};
use crate::ui::request_status::RequestStatus;
use crate::ui::theme::CodeTheme;
use iced::widget::image::Handle as ImageHandle;
use iced::widget::text_editor;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub(crate) const LOGO_BG_BYTES: &[u8] = include_bytes!("../../../../assets/astra-bg.png");

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CookieSnapshot {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: String,
    pub expires: Option<String>,
}

pub(crate) static HTTP_METHODS: [&str; 7] =
    ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentType {
    Json,
    Text,
    Html,
    Xml,
}

impl ContentType {
    pub const ALL: [ContentType; 4] = [
        ContentType::Json,
        ContentType::Text,
        ContentType::Html,
        ContentType::Xml,
    ];
}

impl std::fmt::Display for ContentType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                ContentType::Json => "JSON",
                ContentType::Text => "Text",
                ContentType::Html => "HTML",
                ContentType::Xml => "XML",
            }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BodyType {
    #[default]
    Text,
    Multipart,
    FormUrlencoded,
}

impl BodyType {
    pub const ALL: [BodyType; 3] = [
        BodyType::Text,
        BodyType::Multipart,
        BodyType::FormUrlencoded,
    ];
}

impl std::fmt::Display for BodyType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BodyType::Text => write!(f, "Text"),
            BodyType::Multipart => write!(f, "Multipart/Form-Data"),
            BodyType::FormUrlencoded => write!(f, "Form URL-Encoded"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MultipartEntry {
    pub id: usize,
    pub name: String,
    pub value: String,
    pub is_file: bool,
    pub filename: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultipartFieldType {
    Text,
    File,
}

impl MultipartFieldType {
    pub const ALL: [MultipartFieldType; 2] = [MultipartFieldType::Text, MultipartFieldType::File];
}

impl std::fmt::Display for MultipartFieldType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MultipartFieldType::Text => write!(f, "Text"),
            MultipartFieldType::File => write!(f, "File"),
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Message {
    UrlInputChanged(String),
    MethodSelected(String),
    TabSelected(TabId),
    ResponseTabSelected(ResponseTab),
    AuthTypeSelected(AuthType),
    AuthInputChanged(AuthInput),
    HeadersEditor(key_value_editor::Message),
    ParamsEditor(key_value_editor::Message),
    BodyInputChanged(text_editor::Action),
    RequestContentTypeSelected(ContentType),
    SendRequest,
    PreRequestScriptCompleted(Box<PreparedPreRequest>),
    SetLoading,
    ResponseReceived(Result<HttpResponse, crate::error::AppError>, Vec<String>),
    ResponsePrepared(
        Result<Box<PreparedResponse>, crate::error::AppError>,
        Vec<String>,
    ),
    PopulateResponseEditor {
        tab_id: usize,
        revision: u64,
    },
    CopyResponse,
    CopyHeaders,
    CopyBody,
    ExplainWithAi,
    CopyError(String),
    ResponseContentChanged(text_editor::Action),
    CopySelection,
    TimeoutChanged(String),
    FollowRedirectsToggled(bool),
    MaxRedirectsChanged(String),
    BodyTypeSelected(BodyType),
    MultipartNameChanged(usize, String),
    MultipartValueChanged(usize, String),
    MultipartFieldTypeChanged(usize, MultipartFieldType),
    AddMultipartEntry,
    RemoveMultipartEntry(usize),
    MultipartFilePicked(usize, Option<String>),
    MultipartBrowseFile(usize),
    FormNameChanged(usize, String),
    FormValueChanged(usize, String),
    AddFormEntry,
    RemoveFormEntry(usize),
    RetryCountChanged(String),
    RetryBackoffChanged(String),
    RetryNonIdempotentToggled(bool),
    ProxyUrlChanged(String),
    ProxyAuthUsernameChanged(String),
    ProxyAuthPasswordChanged(String),
    VerifySslToggled(bool),
    CookieStoreToggled(bool),
    CaCertPathChanged(String),
    ClientCertPathChanged(String),
    ClientKeyPathChanged(String),
    ThemeSelected(CodeTheme),
    ShowSnippets,
    HideSnippets,
    SnippetFormatSelected(SnippetFormat),
    CopySnippet,
    ImportCurlToggle,
    ImportCurlChanged(String),
    ImportCurlSubmit,
    /// Explicit user confirmation to read the local files referenced with `@path`.
    ///
    /// The read itself runs off the UI thread in `handle_http_request_msg`, so
    /// this variant never reaches `HttpRequestView::update`.
    ImportCurlConfirmFiles,
    /// Result of the off-thread `@path` read started by
    /// [`ImportCurlConfirmFiles`]. `curl` echoes the command that was read, so
    /// a panel the user edited or closed in the meantime can be detected.
    CurlImportResult {
        curl: String,
        result: Result<crate::import::curl::CurlParseResult, crate::error::AppError>,
    },
    ResetSettings,
    ToggleWordWrap,
    OAuth2StartAuth,
    OAuth2RefreshToken,
    OAuth2StartDeviceAuth,
    OAuth2CopyUserCode(String),
    OAuth2CopyAccessToken(String),
    OAuth2CopyRefreshToken(String),
    OAuth2AutoPollToggle(bool),
    CurlImported,
    ToggleResponseSearch,
    ResponseSearchChanged(String),
    SearchNext,
    SearchPrev,
    DownloadResponse,
    ResponseFileSaved(Result<String, String>),
    ToggleImagePreview,
    CancelRequest,
    StreamEvent(crate::http_client::response::HttpStreamEvent),
    ToggleBearerTokenVisible,
    ToggleApiKeyValueVisible,
    SetIdle,
    ClearKeychainSecrets,
    ClearCookies,
    CookieManagerMsg(crate::ui::views::cookie_manager::Message),
    ScriptTabSelected(ScriptTab),
    PreRequestScriptChanged(text_editor::Action),
    PostResponseScriptChanged(text_editor::Action),
    SaveScripts,
    ScriptsSaved(Result<(), String>),
    CopyScripts,
    PasteScripts,
    ScriptOutputUpdated(crate::ui::views::http_request_view::ScriptOutput),
    SessionNewNameChanged(String),
    SessionSave(String),
    SessionLoad(String),
    SessionDelete(String),
    SessionConfirmDelete(String),
    SessionCancelDelete,
    SessionRenameStart(String),
    SessionRenameValueChanged(String),
    SessionRenameConfirm,
    SessionRenameCancel,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TabId {
    #[default]
    Body,
    Headers,
    Params,
    Authorization,
    Cookies,
    Scripts,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ResponseTab {
    #[default]
    Body,
    Headers,
    Timeline,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ScriptTab {
    #[default]
    PreRequest,
    PostResponse,
    Output,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ScriptOutput {
    pub pre_logs: Vec<String>,
    pub pre_errors: Vec<String>,
    pub post_logs: Vec<String>,
    pub post_errors: Vec<String>,
    pub extracted_vars: Vec<(String, String)>,
    #[serde(default)]
    pub test_results: Vec<TestResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PreparedPreRequest {
    pub request: crate::http_client::request::HttpRequest,
    pub variables: crate::services::request_execution::RunVariables,
    pub scripts: RequestScripts,
    pub output: ScriptOutput,
    pub delay_ms: u64,
    pub secrets: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PreparedResponse {
    pub response: HttpResponse,
    pub preview: ResponsePreview,
    pub history_url: String,
    pub request_data: Option<String>,
    pub response_data: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ResponseState {
    pub last_response: Option<HttpResponse>,
    pub response_body_editor: text_editor::Content,
    pub status_code: Option<u16>,
    pub content_type: Option<String>,
    pub response_duration: Option<Duration>,
    pub response_size: Option<u64>,
    pub streaming_chunks_count: u32,
    pub show_image_preview: bool,
    pub image_preview_handle: Option<ImageHandle>,
}

impl Default for ResponseState {
    fn default() -> Self {
        Self {
            last_response: None,
            response_body_editor: text_editor::Content::new(),
            status_code: None,
            content_type: None,
            response_duration: None,
            response_size: None,
            streaming_chunks_count: 0,
            show_image_preview: false,
            image_preview_handle: None,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ScriptState {
    pub scripts: RequestScripts,
    pub pre_request_script_editor: text_editor::Content,
    pub post_response_script_editor: text_editor::Content,
    pub active_script_tab: ScriptTab,
    pub script_output: ScriptOutput,
}

impl Default for ScriptState {
    fn default() -> Self {
        Self {
            scripts: RequestScripts::default(),
            pre_request_script_editor: text_editor::Content::new(),
            post_response_script_editor: text_editor::Content::new(),
            active_script_tab: ScriptTab::default(),
            script_output: ScriptOutput::default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct SearchState {
    pub show_response_search: bool,
    pub response_search_query: String,
    pub response_search_matches: Vec<(usize, usize)>,
    pub response_search_index: usize,
    pub last_search_instant: Option<std::time::Instant>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct CookieTabState {
    pub cookie_count: usize,
    pub cookie_domain_count: usize,
    pub cookie_manager: crate::ui::views::cookie_manager::CookieManagerView,
    pub cookie_domains: Vec<(String, usize)>,
    pub cookie_domain_cookies: Vec<CookieSnapshot>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct SessionState {
    pub sessions: Vec<crate::persistence::database::Session>,
    pub new_session_name: String,
    pub selected_session: Option<String>,
    pub pending_delete_session: Option<String>,
    pub renaming_session: Option<String>,
    pub rename_value: String,
}

#[derive(Debug)]
pub struct HttpRequestView {
    pub url_input: String,
    pub method: String,
    pub body_input: text_editor::Content,
    pub auth: Auth,
    pub headers_editor: KeyValueEditor,
    pub params_editor: KeyValueEditor,
    pub(crate) active_tab: TabId,
    pub(crate) active_response_tab: ResponseTab,
    pub(crate) request_status: RequestStatus,
    pub last_response: Option<HttpResponse>,
    pub response_body_editor: text_editor::Content,
    pub status_code: Option<u16>,
    pub content_type: Option<String>,
    pub response_duration: Option<Duration>,
    pub response_size: Option<u64>,
    pub request_content_type: ContentType,
    pub request_config: RequestConfig,
    pub body_type: BodyType,
    pub multipart_entries: Vec<MultipartEntry>,
    pub(crate) multipart_next_id: usize,
    pub form_entries: Vec<MultipartEntry>,
    pub(crate) form_next_id: usize,
    pub highlighter_theme: CodeTheme,
    pub show_snippets: bool,
    pub show_import_curl: bool,
    pub import_curl_input: String,
    pub snippet_format: SnippetFormat,
    pub snippet_content: text_editor::Content,
    pub word_wrap: bool,
    pub collection_request_id: Option<i32>,
    pub tab_id: usize,
    pub operation_id: Option<u64>,
    pub pending_cookies: bool,
    pub pending_request_data: Option<String>,
    pub pending_secret_values: Vec<String>,
    pub(crate) logo_handle: ImageHandle,
    pub(crate) streaming_received_bytes: usize,
    pub(crate) preparing_response: bool,
    pub(crate) preview_limited: bool,
    pub(crate) preview_highlight: response_preview::ResponseHighlight,
    pub(crate) pending_response_preview: Option<String>,
    pub(crate) response_preview_revision: u64,
    pub show_response_search: bool,
    pub response_search_query: String,
    pub response_search_matches: Vec<(usize, usize)>,
    pub response_search_index: usize,
    pub show_image_preview: bool,
    pub image_preview_handle: Option<ImageHandle>,
    pub show_bearer_token: bool,
    pub show_api_key_value: bool,
    pub abort_handle: Option<iced::task::Handle>,
    /// Abort handle for the streaming download task (tokio), so CancelRequest
    /// can stop it instead of letting it run until the socket dies.
    pub stream_abort_handle: Option<tokio::task::AbortHandle>,
    pub scripts: RequestScripts,
    pub(crate) prepared_pre_request: Option<PreparedPreRequest>,
    pub pre_request_script_editor: text_editor::Content,
    pub post_response_script_editor: text_editor::Content,
    pub active_script_tab: ScriptTab,
    pub script_output: ScriptOutput,
    pub cookie_count: usize,
    pub cookie_domain_count: usize,
    pub cookie_manager: crate::ui::views::cookie_manager::CookieManagerView,
    pub cookie_domains: Vec<(String, usize)>,
    pub cookie_domain_cookies: Vec<CookieSnapshot>,
    pub sessions: Vec<crate::persistence::database::Session>,
    pub new_session_name: String,
    pub selected_session: Option<String>,
    pub pending_delete_session: Option<String>,
    pub renaming_session: Option<String>,
    pub rename_value: String,
    pub last_search_instant: Option<std::time::Instant>,
}

impl Clone for HttpRequestView {
    fn clone(&self) -> Self {
        Self {
            url_input: self.url_input.clone(),
            method: self.method.clone(),
            body_input: text_editor::Content::with_text(&self.body_input.text()),
            auth: self.auth.clone(),
            headers_editor: self.headers_editor.clone(),
            params_editor: self.params_editor.clone(),
            active_tab: self.active_tab.clone(),
            active_response_tab: self.active_response_tab.clone(),
            request_status: self.request_status.clone(),
            last_response: self.last_response.clone(),
            response_body_editor: text_editor::Content::new(),
            status_code: self.status_code,
            content_type: self.content_type.clone(),
            response_duration: self.response_duration,
            response_size: self.response_size,
            request_content_type: self.request_content_type,
            request_config: self.request_config.clone(),
            body_type: self.body_type,
            multipart_entries: self.multipart_entries.clone(),
            multipart_next_id: self.multipart_next_id,
            form_entries: self.form_entries.clone(),
            form_next_id: self.form_next_id,
            highlighter_theme: self.highlighter_theme,
            show_snippets: self.show_snippets,
            show_import_curl: self.show_import_curl,
            import_curl_input: self.import_curl_input.clone(),
            snippet_format: self.snippet_format,
            snippet_content: text_editor::Content::with_text(&self.snippet_content.text()),
            word_wrap: self.word_wrap,
            collection_request_id: self.collection_request_id,
            tab_id: rand::random(),
            operation_id: None,
            pending_cookies: false,
            pending_request_data: self.pending_request_data.clone(),
            pending_secret_values: self.pending_secret_values.clone(),
            logo_handle: self.logo_handle.clone(),
            streaming_received_bytes: 0,
            preparing_response: false,
            preview_limited: self.preview_limited,
            preview_highlight: self.preview_highlight.clone(),
            pending_response_preview: self.pending_response_preview.clone().or_else(|| {
                (!self.response_body_editor.is_empty()).then(|| self.response_body_editor.text())
            }),
            response_preview_revision: 0,
            show_response_search: self.show_response_search,
            response_search_query: self.response_search_query.clone(),
            response_search_matches: self.response_search_matches.clone(),
            response_search_index: self.response_search_index,
            show_image_preview: self.show_image_preview,
            image_preview_handle: self.image_preview_handle.clone(),
            show_bearer_token: self.show_bearer_token,
            show_api_key_value: self.show_api_key_value,
            abort_handle: None,
            stream_abort_handle: None,
            scripts: self.scripts.clone(),
            prepared_pre_request: self.prepared_pre_request.clone(),
            pre_request_script_editor: text_editor::Content::with_text(
                &self.pre_request_script_editor.text(),
            ),
            post_response_script_editor: text_editor::Content::with_text(
                &self.post_response_script_editor.text(),
            ),
            active_script_tab: self.active_script_tab.clone(),
            script_output: self.script_output.clone(),
            cookie_count: self.cookie_count,
            cookie_domain_count: self.cookie_domain_count,
            cookie_manager: self.cookie_manager.clone(),
            cookie_domains: self.cookie_domains.clone(),
            cookie_domain_cookies: self.cookie_domain_cookies.clone(),
            sessions: self.sessions.clone(),
            new_session_name: self.new_session_name.clone(),
            selected_session: self.selected_session.clone(),
            pending_delete_session: self.pending_delete_session.clone(),
            renaming_session: self.renaming_session.clone(),
            rename_value: self.rename_value.clone(),
            last_search_instant: None,
        }
    }
}

impl Default for HttpRequestView {
    fn default() -> Self {
        Self {
            url_input: "https://jsonplaceholder.typicode.com/todos/1".to_string(),
            method: "GET".to_string(),
            body_input: text_editor::Content::new(),
            auth: Auth::default(),
            headers_editor: KeyValueEditor::new("Add Header".to_string()),
            params_editor: KeyValueEditor::new("Add Param".to_string()),
            active_tab: TabId::Body,
            active_response_tab: ResponseTab::Body,
            request_status: RequestStatus::Idle,
            last_response: None,
            response_body_editor: text_editor::Content::new(),
            status_code: None,
            content_type: None,
            response_duration: None,
            response_size: None,
            request_content_type: ContentType::Json,
            request_config: RequestConfig::default(),
            body_type: BodyType::Text,
            multipart_entries: vec![MultipartEntry {
                id: 0,
                name: String::new(),
                value: String::new(),
                is_file: false,
                filename: None,
            }],
            multipart_next_id: 1,
            form_entries: vec![MultipartEntry {
                id: 0,
                name: String::new(),
                value: String::new(),
                is_file: false,
                filename: None,
            }],
            form_next_id: 1,
            highlighter_theme: CodeTheme::default(),
            show_snippets: false,
            show_import_curl: false,
            import_curl_input: String::new(),
            snippet_format: SnippetFormat::Curl,
            snippet_content: text_editor::Content::new(),
            word_wrap: true,
            collection_request_id: None,
            tab_id: rand::random(),
            operation_id: None,
            pending_cookies: false,
            pending_request_data: None,
            pending_secret_values: Vec::new(),
            logo_handle: ImageHandle::from_bytes(bytes::Bytes::from_static(LOGO_BG_BYTES)),
            streaming_received_bytes: 0,
            preparing_response: false,
            preview_limited: false,
            preview_highlight: Default::default(),
            pending_response_preview: None,
            response_preview_revision: 0,
            show_response_search: false,
            response_search_query: String::new(),
            response_search_matches: Vec::new(),
            response_search_index: 0,
            show_image_preview: false,
            image_preview_handle: None,
            show_bearer_token: false,
            show_api_key_value: false,
            abort_handle: None,
            stream_abort_handle: None,
            scripts: RequestScripts::default(),
            prepared_pre_request: None,
            pre_request_script_editor: text_editor::Content::new(),
            post_response_script_editor: text_editor::Content::new(),
            active_script_tab: ScriptTab::default(),
            script_output: ScriptOutput::default(),
            cookie_count: 0,
            cookie_domain_count: 0,
            cookie_manager: crate::ui::views::cookie_manager::CookieManagerView::default(),
            cookie_domains: Vec::new(),
            cookie_domain_cookies: Vec::new(),
            sessions: Vec::new(),
            new_session_name: String::new(),
            selected_session: None,
            pending_delete_session: None,
            renaming_session: None,
            rename_value: String::new(),
            last_search_instant: None,
        }
    }
}

impl HttpRequestView {
    pub(crate) fn prepare_response(&mut self) {
        self.preparing_response = true;
    }

    pub(crate) fn show_response(&mut self, response: HttpResponse, preview: ResponsePreview) {
        self.preparing_response = false;
        self.status_code = Some(response.status);
        self.response_duration = Some(response.duration);
        self.response_size = Some(response.size);
        self.content_type = Some(preview.media_type);
        self.pending_response_preview = Some(preview.body);
        self.preview_limited = preview.limited;
        self.preview_highlight = preview.highlight;
        self.show_image_preview = preview.image.is_some();
        self.image_preview_handle = preview.image;
        self.last_response = Some(response);
        self.request_status = RequestStatus::Success;
        if self.show_response_search {
            self.update_search_matches();
        }
    }

    pub(crate) fn show_response_error(&mut self, error: &crate::error::AppError) {
        self.update(Message::SetLoading);
        self.request_status = RequestStatus::Error(format!("Error: {error}"));
    }

    fn copyable_response_body(&self) -> String {
        if let Some(response) = &self.last_response {
            if self.preview_limited || self.image_preview_handle.is_some() {
                return response.body.clone();
            }
        }
        self.pending_response_preview
            .clone()
            .unwrap_or_else(|| self.response_body_editor.text())
    }

    /// Applies a parsed cURL command to this tab.
    ///
    /// `result` must come from a parse where local file reads were already
    /// confirmed by the user (see `crate::import::curl`).
    fn apply_curl_result(&mut self, result: crate::import::curl::CurlParseResult) {
        self.params_editor
            .set_pairs(builders::query_pairs(&result.url));
        self.url_input = result.url;
        self.method = result.method;
        if let Some(body) = result.body {
            self.body_input = text_editor::Content::with_text(&body);
        }

        self.headers_editor.entries.clear();
        for (key, value) in result.headers {
            self.headers_editor.entries.push(
                crate::ui::components::key_value_editor::KeyValueEntry {
                    id: self.headers_editor.entries.len(),
                    key,
                    value,
                    secret: false,
                },
            );
        }

        if let (Some(user), Some(pass)) = (result.auth_user, result.auth_pass) {
            self.auth = Auth::Basic { user, pass };
        }
        if result.insecure {
            self.request_config.tls.verify_ssl = false;
        }
        if !result.form_fields.is_empty() {
            self.body_type = BodyType::Multipart;
            self.multipart_entries.clear();
            for (i, (name, value)) in result.form_fields.into_iter().enumerate() {
                let is_file = value.starts_with('@');
                let file_value = if is_file {
                    value[1..].to_string()
                } else {
                    value
                };
                self.multipart_entries.push(MultipartEntry {
                    id: i,
                    name,
                    value: file_value,
                    is_file,
                    filename: None,
                });
            }
            self.multipart_next_id = self.multipart_entries.len();
        }

        self.show_import_curl = false;
        self.import_curl_input.clear();
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::PreRequestScriptCompleted(_) | Message::ExplainWithAi => {}
            Message::UrlInputChanged(url) => {
                if url.trim_start().starts_with("curl ") {
                    match crate::import::curl::parse_curl(&url) {
                        // The snippet references local files with `@path`.
                        // Don't touch the request yet: move the command into the
                        // import panel and let the user confirm the file reads.
                        Ok(parsed) if !parsed.file_refs.is_empty() => {
                            self.show_snippets = true;
                            self.show_import_curl = true;
                            self.import_curl_input = url;
                        }
                        Ok(parsed) => self.apply_curl_result(parsed),
                        Err(_) => self.url_input = url,
                    }
                } else {
                    let marked: Vec<_> = self
                        .params_editor
                        .entries
                        .iter()
                        .filter(|entry| entry.secret)
                        .map(|entry| entry.key.clone())
                        .collect();
                    self.params_editor.set_pairs(builders::query_pairs(&url));
                    for entry in &mut self.params_editor.entries {
                        entry.secret |= marked.contains(&entry.key)
                            || crate::persistence::redact::is_sensitive_query_name(&entry.key);
                    }
                    self.url_input = url;
                }
            }
            Message::MethodSelected(method) => self.method = method,
            Message::TabSelected(tab_id) => self.active_tab = tab_id,
            Message::ResponseTabSelected(tab_id) => self.active_response_tab = tab_id,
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
            Message::HeadersEditor(msg) => self.headers_editor.update(msg),
            Message::ParamsEditor(msg) => {
                self.params_editor.update(msg);
                let (current, fragment) = self
                    .url_input
                    .split_once('#')
                    .unwrap_or((&self.url_input, ""));
                if let Some((base, _)) = current.split_once('?') {
                    let mut url = base.to_owned();
                    for param in &self.params_editor.entries {
                        if !param.key.is_empty() {
                            builders::append_query(&mut url, &param.key, &param.value);
                        }
                    }
                    if self.url_input.contains('#') {
                        url.push('#');
                        url.push_str(fragment);
                    }
                    self.url_input = url;
                }
            }
            Message::BodyInputChanged(action) => self.body_input.perform(action),
            Message::RequestContentTypeSelected(content_type) => {
                self.request_content_type = content_type;
            }
            Message::SendRequest => {}
            Message::SetLoading => {
                self.request_status = RequestStatus::Loading {
                    started_at: std::time::Instant::now(),
                };
                self.last_response = None;
                self.response_body_editor = text_editor::Content::new();
                self.streaming_received_bytes = 0;
                self.preparing_response = false;
                self.preview_limited = false;
                self.preview_highlight = Default::default();
                self.pending_response_preview = None;
                self.response_preview_revision = self.response_preview_revision.wrapping_add(1);
                self.response_search_matches.clear();
                self.response_search_index = 0;
                self.status_code = None;
                self.content_type = None;
                self.response_duration = None;
                self.response_size = None;
                self.show_image_preview = false;
                self.image_preview_handle = None;
            }
            Message::SetIdle => {
                self.request_status = RequestStatus::Idle;
            }
            Message::StreamEvent(event) => {
                use crate::http_client::response::HttpStreamEvent;
                match event {
                    HttpStreamEvent::HeadersReceived { status, headers } => {
                        self.status_code = Some(status);
                        self.content_type = headers
                            .into_iter()
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                            .map(|(_, value)| value);
                    }
                    HttpStreamEvent::BodyChunk(chunk) => {
                        self.streaming_received_bytes += chunk.len();
                    }
                    HttpStreamEvent::Finished(_) => {}
                }
            }
            Message::ResponseReceived(..) | Message::ResponsePrepared(..) => {}
            Message::PopulateResponseEditor { tab_id, revision } => {
                if tab_id == self.tab_id && revision == self.response_preview_revision {
                    if let Some(preview) = self.pending_response_preview.take() {
                        response_preview::populate_editor(&mut self.response_body_editor, &preview);
                    }
                }
            }
            Message::CopyResponse => {
                let text_to_copy = match &self.request_status {
                    RequestStatus::Success => Some(self.copyable_response_body()),
                    RequestStatus::Error(error_message) => Some(error_message.clone()),
                    _ => None,
                };

                if let Some(text) = text_to_copy {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(text);
                    }
                }
            }
            Message::CopyHeaders => {
                if let Some(response) = &self.last_response {
                    let headers_text = response
                        .headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(headers_text);
                    }
                }
            }
            Message::CopyBody => {
                let text_to_copy = self.copyable_response_body();
                if !text_to_copy.is_empty() {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(text_to_copy);
                    }
                }
            }
            Message::CopyError(error_text) => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(error_text);
                }
            }
            Message::ResponseContentChanged(action) => {
                if !action.is_edit() {
                    self.response_body_editor.perform(action);
                }
            }
            Message::CopySelection => {
                if let Some(selection) = self.response_body_editor.selection() {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(selection);
                    }
                }
            }
            Message::TimeoutChanged(secs) => {
                if let Ok(s) = secs.parse::<u64>() {
                    self.request_config.timeout = std::time::Duration::from_secs(s);
                }
            }
            Message::FollowRedirectsToggled(follow) => {
                use crate::http_client::config::RedirectPolicy;
                self.request_config.redirect_policy = if follow {
                    RedirectPolicy::Follow
                } else {
                    RedirectPolicy::NoFollow
                };
            }
            Message::MaxRedirectsChanged(max) => {
                if let Ok(n) = max.parse::<u32>() {
                    self.request_config.redirect_policy =
                        crate::http_client::config::RedirectPolicy::Limited(n);
                }
            }
            Message::RetryCountChanged(count) => {
                if let Ok(n) = count.parse::<u32>() {
                    self.request_config.retry.max_retries = n;
                }
            }
            Message::RetryBackoffChanged(ms) => {
                if let Ok(n) = ms.parse::<u64>() {
                    self.request_config.retry.backoff_ms = n;
                }
            }
            Message::RetryNonIdempotentToggled(allowed) => {
                self.request_config.retry.allow_non_idempotent = allowed;
            }
            Message::ProxyUrlChanged(url) => {
                if url.is_empty() {
                    self.request_config.proxy_url = None;
                } else {
                    self.request_config.proxy_url = Some(url);
                }
            }
            Message::ProxyAuthUsernameChanged(username) => {
                let url = self
                    .request_config
                    .proxy_url
                    .clone()
                    .or_else(|| self.request_config.proxy.as_ref().map(|p| p.url.clone()))
                    .unwrap_or_default();
                let password = self
                    .request_config
                    .proxy
                    .as_ref()
                    .and_then(|p| p.auth.as_ref())
                    .map(|a| a.password.clone())
                    .unwrap_or_default();
                self.request_config.proxy = Some(crate::http_client::config::ProxyConfig {
                    url,
                    auth: Some(crate::http_client::config::ProxyAuth { username, password }),
                });
            }
            Message::ProxyAuthPasswordChanged(password) => {
                let url = self
                    .request_config
                    .proxy_url
                    .clone()
                    .or_else(|| self.request_config.proxy.as_ref().map(|p| p.url.clone()))
                    .unwrap_or_default();
                let username = self
                    .request_config
                    .proxy
                    .as_ref()
                    .and_then(|p| p.auth.as_ref())
                    .map(|a| a.username.clone())
                    .unwrap_or_default();
                self.request_config.proxy = Some(crate::http_client::config::ProxyConfig {
                    url,
                    auth: Some(crate::http_client::config::ProxyAuth { username, password }),
                });
            }
            Message::VerifySslToggled(verify) => {
                self.request_config.tls.verify_ssl = verify;
            }
            Message::CookieStoreToggled(enabled) => {
                self.request_config.cookie_store = enabled;
            }
            Message::CaCertPathChanged(path) => {
                self.request_config.tls.ca_cert_path =
                    if path.is_empty() { None } else { Some(path) };
            }
            Message::ClientCertPathChanged(path) => {
                self.request_config.tls.client_cert_path =
                    if path.is_empty() { None } else { Some(path) };
            }
            Message::ClientKeyPathChanged(path) => {
                self.request_config.tls.client_key_path =
                    if path.is_empty() { None } else { Some(path) };
            }
            Message::ThemeSelected(theme) => {
                self.highlighter_theme = theme;
            }
            Message::BodyTypeSelected(body_type) => {
                self.body_type = body_type;
            }
            Message::MultipartNameChanged(id, name) => {
                if let Some(entry) = self.multipart_entries.iter_mut().find(|e| e.id == id) {
                    entry.name = name;
                }
            }
            Message::MultipartValueChanged(id, value) => {
                if let Some(entry) = self.multipart_entries.iter_mut().find(|e| e.id == id) {
                    entry.value = value;
                }
            }
            Message::MultipartFieldTypeChanged(id, field_type) => {
                if let Some(entry) = self.multipart_entries.iter_mut().find(|e| e.id == id) {
                    entry.filename = None;
                    entry.is_file = matches!(field_type, MultipartFieldType::File);
                    if !entry.is_file {
                        entry.value.clear();
                    }
                }
            }
            Message::AddMultipartEntry => {
                self.multipart_entries.push(MultipartEntry {
                    id: self.multipart_next_id,
                    name: String::new(),
                    value: String::new(),
                    is_file: false,
                    filename: None,
                });
                self.multipart_next_id += 1;
            }
            Message::RemoveMultipartEntry(id) => {
                self.multipart_entries.retain(|e| e.id != id);
            }
            Message::FormNameChanged(id, name) => {
                if let Some(entry) = self.form_entries.iter_mut().find(|e| e.id == id) {
                    entry.name = name;
                }
            }
            Message::FormValueChanged(id, value) => {
                if let Some(entry) = self.form_entries.iter_mut().find(|e| e.id == id) {
                    entry.value = value;
                }
            }
            Message::AddFormEntry => {
                self.form_entries.push(MultipartEntry {
                    id: self.form_next_id,
                    name: String::new(),
                    value: String::new(),
                    is_file: false,
                    filename: None,
                });
                self.form_next_id += 1;
            }
            Message::RemoveFormEntry(id) => {
                self.form_entries.retain(|e| e.id != id);
            }
            Message::ShowSnippets => {
                self.show_snippets = true;
                if let Ok(request) = self.build_request() {
                    let code =
                        crate::http_client::snippets::generate(&request, self.snippet_format);
                    self.snippet_content = text_editor::Content::with_text(&code);
                }
            }
            Message::HideSnippets => {
                self.show_snippets = false;
            }
            Message::SnippetFormatSelected(format) => {
                self.snippet_format = format;
                if let Ok(request) = self.build_request() {
                    let code =
                        crate::http_client::snippets::generate(&request, self.snippet_format);
                    self.snippet_content = text_editor::Content::with_text(&code);
                }
            }
            Message::CopySnippet => {
                let text = self.snippet_content.text();
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(text);
                }
            }
            Message::ImportCurlToggle => {
                self.show_import_curl = !self.show_import_curl;
                if self.show_import_curl {
                    self.import_curl_input.clear();
                    self.show_snippets = true;
                }
            }
            Message::ImportCurlChanged(input) => {
                self.import_curl_input = input;
            }
            Message::ImportCurlSubmit => {
                let curl_input = self.import_curl_input.clone();
                match crate::import::curl::parse_curl(&curl_input) {
                    // Refuse to silently pull local files into the request:
                    // the panel shows an explicit confirmation instead.
                    Ok(result) if !result.file_refs.is_empty() => {
                        log::info!(
                            "cURL import blocked: references {} local file(s)",
                            result.file_refs.len()
                        );
                    }
                    Ok(result) => self.apply_curl_result(result),
                    Err(e) => {
                        log::error!("Failed to parse cURL: {e}");
                    }
                }
            }
            Message::ImportCurlConfirmFiles => {
                // The `@path` read runs off the UI thread in
                // `handle_http_request_msg`, which turns the result into a
                // `CurlImportResult`. Reaching this arm means some other call
                // site dispatched it directly, so do nothing rather than
                // block the UI here.
                log::debug!("ImportCurlConfirmFiles bypassed the request handler");
            }
            Message::CurlImportResult { curl, result } => {
                // The panel can be edited or closed while the read runs
                // off-thread: only apply if it still holds that command.
                if self.import_curl_input != curl {
                    log::debug!("Discarding cURL import result for a changed panel");
                    return;
                }
                match result {
                    Ok(parsed) => self.apply_curl_result(parsed),
                    Err(e) => {
                        log::error!("Failed to parse cURL: {e}");
                    }
                }
            }
            Message::MultipartBrowseFile(_) => {
                // Handled in app.rs
            }
            Message::MultipartFilePicked(id, path) => {
                if let Some(value) = path {
                    if let Some(entry) = self.multipart_entries.iter_mut().find(|e| e.id == id) {
                        entry.value = value;
                        entry.filename = None;
                    }
                }
            }
            Message::ResetSettings => {
                self.request_config = RequestConfig::default();
            }
            Message::ToggleWordWrap => {
                self.word_wrap = !self.word_wrap;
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
            Message::CurlImported => {
                // Handled in app.rs to show toast
            }
            Message::ToggleResponseSearch => {
                self.show_response_search = !self.show_response_search;
                if self.show_response_search {
                    self.last_search_instant = None;
                    self.update_search_matches();
                } else {
                    self.response_search_query.clear();
                    self.response_search_matches.clear();
                    self.response_search_index = 0;
                }
            }
            Message::ResponseSearchChanged(query) => {
                let query_len = query.len();
                self.response_search_query = query;
                let now = std::time::Instant::now();
                let should_search = self
                    .last_search_instant
                    .is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(150))
                    || query_len < self.response_search_matches.len();
                if should_search {
                    self.update_search_matches();
                    self.last_search_instant = Some(now);
                }
            }
            Message::SearchNext => {
                if self.response_search_matches.is_empty() && !self.response_search_query.is_empty()
                {
                    self.update_search_matches();
                    self.last_search_instant = Some(std::time::Instant::now());
                }
                if !self.response_search_matches.is_empty() {
                    self.response_search_index =
                        (self.response_search_index + 1) % self.response_search_matches.len();
                }
            }
            Message::SearchPrev => {
                if self.response_search_matches.is_empty() && !self.response_search_query.is_empty()
                {
                    self.update_search_matches();
                    self.last_search_instant = Some(std::time::Instant::now());
                }
                if !self.response_search_matches.is_empty() {
                    self.response_search_index = if self.response_search_index == 0 {
                        self.response_search_matches.len() - 1
                    } else {
                        self.response_search_index - 1
                    };
                }
            }
            Message::DownloadResponse => {
                // Handled in app.rs to use async file dialog
            }
            Message::ResponseFileSaved(_result) => {
                // Toast is handled in app.rs
            }
            Message::ToggleImagePreview => {
                self.show_image_preview = !self.show_image_preview;
            }
            Message::CancelRequest => {
                // Handled in app.rs via handle_http_request_msg:
                // aborts the in-flight Task and resets status to Idle.
            }
            Message::ToggleBearerTokenVisible => {
                self.show_bearer_token = !self.show_bearer_token;
            }
            Message::ToggleApiKeyValueVisible => {
                self.show_api_key_value = !self.show_api_key_value;
            }
            Message::ClearKeychainSecrets => {
                // Handled at app level - no view state change needed.
            }
            Message::ClearCookies => {
                // Handled at app level - no view state change needed.
            }
            Message::CookieManagerMsg(msg) => {
                use crate::ui::views::cookie_manager::Message as CmMsg;
                match msg {
                    CmMsg::DomainSelected(domain) => {
                        self.cookie_manager.selected_domain = Some(domain);
                    }
                    CmMsg::CookieSearchChanged(q) => {
                        self.cookie_manager.search_query = q;
                    }
                    CmMsg::StartEdit(domain, name, path) => {
                        let value = self
                            .cookie_domain_cookies
                            .iter()
                            .find(|c| c.domain == domain && c.name == name && c.path == path)
                            .map(|c| c.value.clone())
                            .unwrap_or_default();
                        self.cookie_manager.editing_cookie = Some((domain, name, path));
                        self.cookie_manager.edit_value = value;
                    }
                    CmMsg::EditValueChanged(v) => {
                        self.cookie_manager.edit_value = v;
                    }
                    CmMsg::SaveEdit | CmMsg::CancelEdit => {
                        self.cookie_manager.editing_cookie = None;
                        self.cookie_manager.edit_value.clear();
                    }
                    CmMsg::DeleteCookie(..)
                    | CmMsg::ClearDomain(..)
                    | CmMsg::ClearAll
                    | CmMsg::ImportCookies
                    | CmMsg::ImportData(_)
                    | CmMsg::ExportCookies
                    | CmMsg::ExportComplete(_)
                    | CmMsg::DeselectDomain
                    | CmMsg::RequestDeleteCookie(..)
                    | CmMsg::ConfirmDeleteCookie(..)
                    | CmMsg::CancelDeleteCookie
                    | CmMsg::RequestClearAll
                    | CmMsg::ConfirmClearAll
                    | CmMsg::CancelClearAll
                    | CmMsg::Close => {}
                }
            }
            Message::ScriptTabSelected(tab) => {
                self.active_script_tab = tab;
            }
            Message::PreRequestScriptChanged(action) => {
                self.pre_request_script_editor.perform(action);
            }
            Message::PostResponseScriptChanged(action) => {
                self.post_response_script_editor.perform(action);
            }
            Message::SaveScripts => {
                // Handled in app.rs
            }
            Message::ScriptsSaved(_) => {
                // Handled in app.rs
            }
            Message::CopyScripts => {
                if let Ok(scripts) = self.parse_scripts_from_editors() {
                    if let Ok(json) = scripts.to_json() {
                        if let Ok(mut clipboard) = arboard::Clipboard::new() {
                            let _ = clipboard.set_text(json);
                        }
                    }
                }
            }
            Message::PasteScripts => {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    if let Ok(text) = clipboard.get_text() {
                        if let Ok(scripts) =
                            crate::protocols::scripts::RequestScripts::from_json(&text)
                        {
                            self.load_scripts(&scripts);
                        }
                    }
                }
            }
            Message::ScriptOutputUpdated(output) => {
                self.script_output = output;
            }
            Message::SessionNewNameChanged(name) => {
                self.new_session_name = name;
            }
            Message::SessionSave(name) => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return;
                }
                self.new_session_name.clear();
                // Actual DB save handled in app.rs
            }
            Message::SessionLoad(session_id) => {
                // Actual data loading (cookies, headers, auth) handled in app.rs
                self.selected_session = Some(session_id);
            }
            Message::SessionDelete(session_id) => {
                self.pending_delete_session = Some(session_id);
            }
            Message::SessionConfirmDelete(session_id) => {
                self.sessions.retain(|s| s.id != session_id);
                self.pending_delete_session = None;
                if self.selected_session.as_ref() == Some(&session_id) {
                    self.selected_session = None;
                }
                // Persistence handled in app.rs
            }
            Message::SessionCancelDelete => {
                self.pending_delete_session = None;
            }
            Message::SessionRenameStart(session_id) => {
                if let Some(session) = self.sessions.iter().find(|s| s.id == session_id) {
                    self.rename_value = session.name.clone();
                }
                self.renaming_session = Some(session_id);
            }
            Message::SessionRenameValueChanged(value) => {
                self.rename_value = value;
            }
            Message::SessionRenameConfirm => {
                if let Some(ref session_id) = self.renaming_session.clone() {
                    let new_name = self.rename_value.trim().to_string();
                    if !new_name.is_empty() {
                        if let Some(session) =
                            self.sessions.iter_mut().find(|s| &s.id == session_id)
                        {
                            session.name = new_name;
                        }
                    }
                }
                self.renaming_session = None;
                self.rename_value.clear();
                // Persistence handled in app.rs
            }
            Message::SessionRenameCancel => {
                self.renaming_session = None;
                self.rename_value.clear();
            }
        }
    }

    fn update_search_matches(&mut self) {
        self.response_search_matches.clear();
        self.response_search_index = 0;
        let query_lower = self.response_search_query.to_lowercase();
        if query_lower.is_empty() {
            return;
        }
        // Search over the lowercased body so matching is case-insensitive.
        // Working on the lowercased text (instead of indexing the original with
        // lowercased offsets) keeps every index a valid char boundary even when
        // lowercasing changes byte lengths (e.g. 'İ' -> 2 chars), and using
        // `query.len()` to advance avoids slicing inside a multibyte char.
        let body_lower = match &self.pending_response_preview {
            Some(preview) => preview.to_lowercase(),
            None => self.response_body_editor.text().to_lowercase(),
        };
        const MAX_MATCHES: usize = 1000;
        let mut start = 0;
        let mut scanned_to = 0;
        let mut line = 1;
        while self.response_search_matches.len() < MAX_MATCHES {
            let Some(pos) = body_lower[start..].find(&query_lower) else {
                break;
            };
            let absolute_pos = start + pos;
            line += body_lower[scanned_to..absolute_pos]
                .bytes()
                .filter(|&b| b == b'\n')
                .count();
            scanned_to = absolute_pos;
            let line_start = body_lower[..absolute_pos].rfind('\n').map_or(0, |p| p + 1);
            let col = absolute_pos - line_start + 1;
            self.response_search_matches.push((line, col));
            // `find` guarantees `absolute_pos` is a char boundary and the matched
            // bytes equal `query_lower`, so `absolute_pos + query.len()` is too.
            start = absolute_pos + query_lower.len();
        }
    }

    pub fn load_scripts(&mut self, scripts: &RequestScripts) {
        self.scripts = scripts.clone();
        let pre_text = if scripts.js_pre_request.trim().is_empty() {
            scripts.pre_request.to_json().unwrap_or_default()
        } else {
            scripts.js_pre_request.clone()
        };
        let post_text = if scripts.js_post_response.trim().is_empty() {
            scripts.post_response.to_json().unwrap_or_default()
        } else {
            scripts.js_post_response.clone()
        };
        self.pre_request_script_editor = text_editor::Content::with_text(&pre_text);
        self.post_response_script_editor = text_editor::Content::with_text(&post_text);
    }

    pub fn parse_scripts_from_editors(&self) -> Result<RequestScripts, crate::error::AppError> {
        let pre_text = self.pre_request_script_editor.text();
        let post_text = self.post_response_script_editor.text();
        let pre_json = crate::protocols::scripts::Script::from_json(&pre_text).unwrap_or_default();
        let post_json =
            crate::protocols::scripts::Script::from_json(&post_text).unwrap_or_default();
        Ok(RequestScripts {
            pre_request: pre_json,
            post_response: post_json,
            js_pre_request: pre_text,
            js_post_response: post_text,
        })
    }
}
