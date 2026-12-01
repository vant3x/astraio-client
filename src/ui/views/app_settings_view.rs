use crate::http_client::config::RedirectPolicy;
use crate::ui::theme;
use iced::widget::container;
use iced::{
    widget::{
        button, column, pick_list, responsive, row, rule, scrollable, text, text_input, toggler,
        Column, Space, TextInput,
    },
    Alignment, Element, Length,
};
use iced_fonts::lucide;

#[derive(Debug, Clone)]
pub enum Message {
    Close,
    // Appearance
    ToggleTheme,
    ThemeSelected(theme::CodeTheme),
    // Network
    TimeoutChanged(String),
    FollowRedirectsToggled(bool),
    MaxRedirectsChanged(String),
    RetryCountChanged(String),
    RetryBackoffChanged(String),
    ProxyUrlChanged(String),
    ProxyAuthUsernameChanged(String),
    ProxyAuthPasswordChanged(String),
    VerifySslToggled(bool),
    CookieStoreToggled(bool),
    CaCertPathChanged(String),
    ClientCertPathChanged(String),
    ClientKeyPathChanged(String),
    UserAgentChanged(String),
    MaxBodySizeChanged(String),
    // Security
    ClearKeychainSecrets,
    // AI
    ToggleShowAiButton(bool),
    OpenAiSettings,
    // Actions
    SaveSettings,
    ResetToDefaults,
}

#[derive(Debug, Clone)]
pub struct AppSettingsView {
    pub dark_mode: bool,
    pub highlighter_theme: theme::CodeTheme,
    // Network
    pub timeout: String,
    pub follow_redirects: bool,
    pub max_redirects: String,
    pub retry_count: String,
    pub retry_backoff: String,
    pub proxy_url: String,
    pub proxy_username: String,
    pub proxy_password: String,
    pub verify_ssl: bool,
    pub cookie_store: bool,
    pub ca_cert_path: String,
    pub client_cert_path: String,
    pub client_key_path: String,
    pub user_agent: String,
    pub max_body_size: String,
    pub show_ai_button: bool,
    pub saved: bool,
}

impl AppSettingsView {
    pub fn new() -> Self {
        Self {
            dark_mode: true,
            highlighter_theme: theme::CodeTheme::default(),
            timeout: "30".to_string(),
            follow_redirects: true,
            max_redirects: "10".to_string(),
            retry_count: "0".to_string(),
            retry_backoff: "1000".to_string(),
            proxy_url: String::new(),
            proxy_username: String::new(),
            proxy_password: String::new(),
            verify_ssl: true,
            cookie_store: true,
            ca_cert_path: String::new(),
            client_cert_path: String::new(),
            client_key_path: String::new(),
            user_agent: concat!("Astraio/", env!("CARGO_PKG_VERSION")).to_string(),
            max_body_size: "10".to_string(),
            show_ai_button: true,
            saved: false,
        }
    }

    pub fn sync_from_config(
        &mut self,
        config: &crate::http_client::config::GlobalConfig,
        dark_mode: bool,
    ) {
        self.dark_mode = dark_mode;
        self.timeout = config.request_config.timeout.as_secs().to_string();
        self.follow_redirects = matches!(
            config.request_config.redirect_policy,
            RedirectPolicy::Follow | RedirectPolicy::Limited(_)
        );
        self.max_redirects = match &config.request_config.redirect_policy {
            RedirectPolicy::Limited(n) => n.to_string(),
            _ => "10".to_string(),
        };
        self.retry_count = config.request_config.retry.max_retries.to_string();
        self.retry_backoff = config.request_config.retry.backoff_ms.to_string();
        self.proxy_url = config
            .request_config
            .proxy_url
            .clone()
            .or_else(|| config.request_config.proxy.as_ref().map(|p| p.url.clone()))
            .unwrap_or_default();
        self.proxy_username = config
            .request_config
            .proxy
            .as_ref()
            .and_then(|p| p.auth.as_ref())
            .map(|a| a.username.clone())
            .unwrap_or_default();
        self.proxy_password = config
            .request_config
            .proxy
            .as_ref()
            .and_then(|p| p.auth.as_ref())
            .map(|a| a.password.clone())
            .unwrap_or_default();
        self.verify_ssl = config.request_config.tls.verify_ssl;
        self.cookie_store = config.request_config.cookie_store;
        self.ca_cert_path = config
            .request_config
            .tls
            .ca_cert_path
            .clone()
            .unwrap_or_default();
        self.client_cert_path = config
            .request_config
            .tls
            .client_cert_path
            .clone()
            .unwrap_or_default();
        self.client_key_path = config
            .request_config
            .tls
            .client_key_path
            .clone()
            .unwrap_or_default();
        self.user_agent = config.request_config.user_agent.clone();
        self.max_body_size = (config.max_body_size / (1024 * 1024)).to_string();
    }

    pub fn build_config(&self) -> crate::http_client::config::GlobalConfig {
        let timeout_secs: u64 = self.timeout.parse().unwrap_or(30);
        let max_redirects: u32 = self.max_redirects.parse().unwrap_or(10);
        let max_retries: u32 = self.retry_count.parse().unwrap_or(0);
        let backoff_ms: u64 = self.retry_backoff.parse().unwrap_or(1000);
        let max_body_mb: usize = self.max_body_size.parse().unwrap_or(10);
        let max_body_size = max_body_mb.saturating_mul(1024 * 1024);

        let redirect_policy = if self.follow_redirects {
            if max_redirects == 0 {
                RedirectPolicy::Follow
            } else {
                RedirectPolicy::Limited(max_redirects)
            }
        } else {
            RedirectPolicy::NoFollow
        };

        let proxy = if !self.proxy_url.is_empty() {
            Some(crate::http_client::config::ProxyConfig {
                url: self.proxy_url.clone(),
                auth: if !self.proxy_username.is_empty() {
                    Some(crate::http_client::config::ProxyAuth {
                        username: self.proxy_username.clone(),
                        password: self.proxy_password.clone(),
                    })
                } else {
                    None
                },
            })
        } else {
            None
        };

        crate::http_client::config::GlobalConfig {
            request_config: crate::http_client::config::RequestConfig {
                timeout: std::time::Duration::from_secs(timeout_secs),
                max_redirects,
                redirect_policy,
                retry: crate::http_client::config::RetryConfig {
                    max_retries,
                    backoff_ms,
                    ..Default::default()
                },
                proxy_url: if proxy.is_some() || self.proxy_url.is_empty() {
                    None
                } else {
                    Some(self.proxy_url.clone())
                },
                proxy,
                tls: crate::http_client::config::TlsConfig {
                    ca_cert_path: if self.ca_cert_path.is_empty() {
                        None
                    } else {
                        Some(self.ca_cert_path.clone())
                    },
                    client_cert_path: if self.client_cert_path.is_empty() {
                        None
                    } else {
                        Some(self.client_cert_path.clone())
                    },
                    client_key_path: if self.client_key_path.is_empty() {
                        None
                    } else {
                        Some(self.client_key_path.clone())
                    },
                    verify_ssl: self.verify_ssl,
                },
                user_agent: self.user_agent.clone(),
                cookie_store: self.cookie_store,
                sensitive_header_names: Vec::new(),
                keyring_revision: None,
                inherit_network_settings: false,
            },
            max_body_size,
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let header = container(
            row![
                button(
                    row![lucide::arrow_left().size(14), text("Back").size(13)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .padding([7, 10])
                .style(theme::secondary_button)
                .on_press(Message::Close),
                text("Settings").size(20).font(theme::heading_font()),
                Space::new().width(Length::Fill),
                button(text("Reset defaults").size(13))
                    .padding([7, 10])
                    .style(theme::secondary_button)
                    .on_press(Message::ResetToDefaults),
                button(
                    row![lucide::save().size(14), text("Save settings").size(13)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .padding([7, 11])
                .style(theme::action_button)
                .on_press(Message::SaveSettings),
            ]
            .spacing(9)
            .align_y(Alignment::Center),
        )
        .padding([10, 16])
        .width(Length::Fill)
        .style(theme::chrome);

        column![
            header,
            rule::horizontal(1).style(theme::divider),
            responsive(|size| self.sections(size.width)),
        ]
        .height(Length::Fill)
        .into()
    }

    fn sections(&self, width: f32) -> Element<'_, Message> {
        let appearance = section(
            "Appearance",
            column![
                switch("Dark mode", self.dark_mode, |_| Message::ToggleTheme),
                label("Code highlighting"),
                pick_list(
                    theme::CodeTheme::ALL,
                    Some(self.highlighter_theme),
                    Message::ThemeSelected,
                )
                .text_size(13)
                .padding([7, 9])
                .width(Length::Fill)
                .style(theme::picker),
            ]
            .spacing(8),
        );

        let ai = section(
            "AI",
            column![
                switch(
                    "Show AI in the toolbar",
                    self.show_ai_button,
                    Message::ToggleShowAiButton
                ),
                button(
                    row![
                        lucide::sparkles().size(14),
                        text("Configure AI providers").size(13)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 9])
                .style(theme::secondary_button)
                .on_press(Message::OpenAiSettings),
            ]
            .spacing(8),
        );

        let network = section(
            "Network defaults",
            column![
                row![
                    field("Timeout (s)", "30", &self.timeout, Message::TimeoutChanged).width(130),
                    field(
                        "Max redirects",
                        "10",
                        &self.max_redirects,
                        Message::MaxRedirectsChanged
                    )
                    .width(130),
                    field(
                        "Max body size (MB)",
                        "10",
                        &self.max_body_size,
                        Message::MaxBodySizeChanged
                    )
                    .width(130),
                ]
                .spacing(8)
                .width(Length::Fill)
                .wrap(),
                switch(
                    "Follow redirects",
                    self.follow_redirects,
                    Message::FollowRedirectsToggled
                ),
                switch(
                    "Enable cookie store",
                    self.cookie_store,
                    Message::CookieStoreToggled
                ),
                field(
                    "User-Agent",
                    "User-Agent",
                    &self.user_agent,
                    Message::UserAgentChanged
                ),
                rule::horizontal(1).style(theme::divider),
                text("Retries").size(13).font(theme::heading_font()),
                row![
                    field(
                        "Retry count",
                        "0",
                        &self.retry_count,
                        Message::RetryCountChanged
                    )
                    .width(130),
                    field(
                        "Backoff (ms)",
                        "1000",
                        &self.retry_backoff,
                        Message::RetryBackoffChanged
                    )
                    .width(130),
                ]
                .spacing(8)
                .width(Length::Fill)
                .wrap(),
                text("Enable retries for POST and PATCH in the request settings.")
                    .size(12)
                    .style(theme::muted_text),
            ]
            .spacing(10),
        );

        let proxy = section(
            "Proxy",
            column![
                field(
                    "URL",
                    "http://proxy:8080",
                    &self.proxy_url,
                    Message::ProxyUrlChanged
                ),
                row![
                    field(
                        "Username",
                        "Optional",
                        &self.proxy_username,
                        Message::ProxyAuthUsernameChanged
                    ),
                    column![
                        label("Password"),
                        input(
                            "Optional",
                            &self.proxy_password,
                            Message::ProxyAuthPasswordChanged
                        )
                        .secure(true),
                    ]
                    .spacing(4),
                ]
                .spacing(8),
            ]
            .spacing(8),
        );

        let mut tls_fields = column![switch(
            "Verify TLS certificates",
            self.verify_ssl,
            Message::VerifySslToggled
        )]
        .spacing(8);
        if !self.verify_ssl {
            tls_fields = tls_fields.push(theme::notice(
                "Certificate verification is disabled. Connections may be intercepted.",
            ));
        }
        let tls = section(
            "TLS / mTLS",
            tls_fields
                .push(field(
                    "CA certificate path",
                    "Optional",
                    &self.ca_cert_path,
                    Message::CaCertPathChanged,
                ))
                .push(field(
                    "Client certificate path",
                    "Optional",
                    &self.client_cert_path,
                    Message::ClientCertPathChanged,
                ))
                .push(field(
                    "Client key path",
                    "Optional",
                    &self.client_key_path,
                    Message::ClientKeyPathChanged,
                )),
        );

        let security = section(
            "Security",
            column![
                text("OAuth tokens, passwords, and API keys are stored in the system keychain.")
                    .size(12)
                    .style(theme::muted_text),
                button(
                    row![
                        lucide::trash().size(13),
                        text("Clear keychain secrets").size(13)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 9])
                .style(theme::secondary_button)
                .on_press(Message::ClearKeychainSecrets),
            ]
            .spacing(8),
        );

        let about = section(
            "About",
            column![
                text(concat!("Astraio ", env!("CARGO_PKG_VERSION"))).size(13),
                text("MIT").size(12).style(theme::muted_text),
            ]
            .spacing(5),
        );

        let form: Element<'_, Message> = if width >= 1060.0 {
            row![
                column![appearance, ai, security, about]
                    .spacing(12)
                    .width(304),
                column![network, proxy, tls].spacing(12).width(Length::Fill),
            ]
            .spacing(12)
            .into()
        } else {
            column![appearance, ai, network, proxy, tls, security, about]
                .spacing(12)
                .into()
        };

        scrollable(
            container(
                container(form)
                    .width(Length::Fill)
                    .max_width(if width >= 1060.0 { 1180 } else { 780 })
                    .padding(16),
            )
            .center_x(Length::Fill),
        )
        .height(Length::Fill)
        .into()
    }
}

fn section<'a>(title: &'a str, content: Column<'a, Message>) -> Element<'a, Message> {
    container(column![text(title).size(15).font(theme::heading_font()), content].spacing(10))
        .width(Length::Fill)
        .padding(14)
        .style(theme::card)
        .into()
}

fn label(text_label: &str) -> iced::widget::Text<'_> {
    text(text_label).size(12).style(theme::muted_text)
}

fn input<'a>(
    placeholder: &str,
    value: &'a str,
    on_input: fn(String) -> Message,
) -> TextInput<'a, Message> {
    text_input(placeholder, value)
        .on_input(on_input)
        .size(13)
        .padding([7, 9])
        .style(theme::field)
}

fn field<'a>(
    name: &'a str,
    placeholder: &str,
    value: &'a str,
    on_input: fn(String) -> Message,
) -> Column<'a, Message> {
    column![label(name), input(placeholder, value, on_input)].spacing(4)
}

fn switch(
    name: &str,
    enabled: bool,
    on_toggle: fn(bool) -> Message,
) -> iced::widget::Toggler<'_, Message> {
    toggler(enabled)
        .label(name)
        .text_size(13)
        .style(theme::toggle)
        .on_toggle(on_toggle)
}
