use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::Duration;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const DEFAULT_MAX_REDIRECTS: u32 = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestConfig {
    pub timeout: Duration,
    pub max_redirects: u32,
    pub redirect_policy: RedirectPolicy,
    pub retry: RetryConfig,
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
    #[serde(default)]
    pub tls: TlsConfig,
    #[serde(default = "default_user_agent")]
    pub user_agent: String,
    #[serde(default = "default_true")]
    pub cookie_store: bool,
    #[serde(skip)]
    pub sensitive_header_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyring_revision: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inherit_network_settings: bool,
}

impl RequestConfig {
    /// Imported requests may need a keyring identity while still using current global settings.
    pub fn effective(&self, defaults: &Self) -> Self {
        if self.inherit_network_settings {
            let mut config = defaults.clone();
            config.keyring_revision.clone_from(&self.keyring_revision);
            config
        } else {
            self.clone()
        }
    }

    pub fn request_keyring_id(&self, request_id: i32) -> String {
        match &self.keyring_revision {
            Some(revision) => format!("req_{request_id}_{revision}"),
            None => format!("req_{request_id}"),
        }
    }
}

fn default_user_agent() -> String {
    concat!("Astraio/", env!("CARGO_PKG_VERSION")).to_string()
}

fn default_true() -> bool {
    true
}

impl Default for RequestConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            max_redirects: DEFAULT_MAX_REDIRECTS,
            redirect_policy: RedirectPolicy::Follow,
            retry: RetryConfig::default(),
            proxy_url: None,
            proxy: None,
            tls: TlsConfig::default(),
            user_agent: default_user_agent(),
            cookie_store: true,
            sensitive_header_names: Vec::new(),
            keyring_revision: None,
            inherit_network_settings: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetryConfig {
    pub max_retries: u32,
    pub backoff_ms: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_non_idempotent: bool,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 0,
            backoff_ms: 1000,
            allow_non_idempotent: false,
        }
    }
}

impl fmt::Display for RetryConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} retries, {}ms backoff",
            self.max_retries, self.backoff_ms
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RedirectPolicy {
    #[default]
    Follow,
    NoFollow,
    Limited(u32),
}

impl fmt::Display for RedirectPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RedirectPolicy::Follow => write!(f, "Follow"),
            RedirectPolicy::NoFollow => write!(f, "No Follow"),
            RedirectPolicy::Limited(n) => write!(f, "Limited ({n})"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub url: String,
    pub auth: Option<ProxyAuth>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProxyAuth {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TlsConfig {
    pub ca_cert_path: Option<String>,
    pub client_cert_path: Option<String>,
    pub client_key_path: Option<String>,
    pub verify_ssl: bool,
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            ca_cert_path: None,
            client_cert_path: None,
            client_key_path: None,
            verify_ssl: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalConfig {
    pub request_config: RequestConfig,
    pub max_body_size: usize,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            request_config: RequestConfig::default(),
            max_body_size: 10 * 1024 * 1024,
        }
    }
}

impl GlobalConfig {
    const SETTINGS_KEY: &'static str = "global_config";

    pub fn load(conn: &rusqlite::Connection) -> Self {
        crate::persistence::database::get_app_setting(conn, Self::SETTINGS_KEY)
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn save(&self, conn: &rusqlite::Connection) -> Result<(), crate::error::AppError> {
        let json = serde_json::to_string(self)
            .map_err(|e| crate::error::AppError::Serialization(e.to_string()))?;
        crate::persistence::database::set_app_setting(conn, Self::SETTINGS_KEY, &json)?;
        Ok(())
    }

    /// Proxy password for the global config, if one is set.
    pub fn proxy_password(&self) -> Option<String> {
        self.request_config.proxy_password()
    }
}

impl RequestConfig {
    /// Proxy password, if any (an empty password counts as absent).
    pub fn proxy_password(&self) -> Option<String> {
        self.proxy
            .as_ref()
            .and_then(|p| p.auth.as_ref())
            .map(|a| a.password.clone())
            .filter(|p| !p.is_empty())
    }

    pub fn set_proxy_password(&mut self, password: &str) {
        if let Some(auth) = self.proxy.as_mut().and_then(|p| p.auth.as_mut()) {
            auth.password = password.to_string();
        }
    }

    /// Blanks the proxy password. Call before persisting the config to SQLite:
    /// the password lives in the OS keyring instead.
    pub fn strip_proxy_password(&mut self) {
        if let Some(auth) = self.proxy.as_mut().and_then(|p| p.auth.as_mut()) {
            auth.password.clear();
        }
    }

    /// True when a proxy URL carries `user:pass@` credentials.
    pub fn has_embedded_proxy_credentials(&self) -> bool {
        let has_userinfo = |url: &str| {
            url::Url::parse(url)
                .ok()
                .is_some_and(|parsed| !parsed.username().is_empty() || parsed.password().is_some())
        };
        self.proxy.as_ref().is_some_and(|p| has_userinfo(&p.url))
            || self.proxy_url.as_deref().is_some_and(has_userinfo)
    }

    /// Removes `user:pass@` from every proxy URL, returning the original URLs
    /// with the keyring field they correspond to (`"url"` / `"proxy_url"`).
    ///
    /// Call before persisting the config: those credentials belong in the OS
    /// keyring. Malformed URLs are left untouched.
    pub fn strip_embedded_proxy_credentials(&mut self) -> Vec<(&'static str, String)> {
        let mut removed = Vec::new();
        if let Some(proxy) = self.proxy.as_mut() {
            if let Some(original) = strip_url_userinfo(&mut proxy.url) {
                removed.push(("url", original));
            }
        }
        if let Some(proxy_url) = self.proxy_url.as_mut() {
            if let Some(original) = strip_url_userinfo(proxy_url) {
                removed.push(("proxy_url", original));
            }
        }
        removed
    }

    /// Re-injects proxy URLs previously removed by
    /// [`Self::strip_embedded_proxy_credentials`].
    pub fn restore_embedded_proxy_credentials(
        &mut self,
        proxy_url: Option<String>,
        flat_proxy_url: Option<String>,
    ) {
        if let (Some(proxy), Some(original)) = (self.proxy.as_mut(), proxy_url) {
            proxy.url = original;
        }
        if let Some(original) = flat_proxy_url {
            self.proxy_url = Some(original);
        }
    }
}

/// Strips the `user:pass@` portion of a URL in place. Returns the original URL
/// when credentials were present, `None` otherwise (or when it cannot parse).
fn strip_url_userinfo(value: &mut String) -> Option<String> {
    let mut parsed = url::Url::parse(value).ok()?;
    if parsed.username().is_empty() && parsed.password().is_none() {
        return None;
    }
    let original = value.clone();
    if parsed.set_username("").is_err() {
        return None;
    }
    if parsed.set_password(None).is_err() {
        return None;
    }
    *value = parsed.to_string();
    Some(original)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_retry_config() {
        let config = RetryConfig::default();
        assert_eq!(config.max_retries, 0);
        assert_eq!(config.backoff_ms, 1000);
    }

    #[test]
    fn a_saved_retry_count_does_not_opt_in_to_non_idempotent_retries() {
        let legacy = r#"{"max_retries":2,"backoff_ms":50}"#;
        let mut config: RetryConfig = serde_json::from_str(legacy).unwrap();
        assert_eq!(config.max_retries, 2);
        assert!(!config.allow_non_idempotent);

        config.allow_non_idempotent = true;
        let json = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<RetryConfig>(&json).unwrap(), config);
    }

    #[test]
    fn retry_config_display() {
        let config = RetryConfig {
            max_retries: 3,
            backoff_ms: 500,
            ..Default::default()
        };
        assert_eq!(config.to_string(), "3 retries, 500ms backoff");
    }

    #[test]
    fn default_request_config() {
        let config = RequestConfig::default();
        assert_eq!(config.timeout, Duration::from_secs(30));
        assert_eq!(config.redirect_policy, RedirectPolicy::Follow);
        assert_eq!(config.max_redirects, 10);
        assert_eq!(config.retry.max_retries, 0);
        assert!(config.proxy_url.is_none());
        assert!(config.proxy.is_none());
        assert_eq!(config.tls, TlsConfig::default());
    }

    #[test]
    fn proxy_config_stores_credentials() {
        let config = ProxyConfig {
            url: "http://proxy:8080".to_string(),
            auth: Some(ProxyAuth {
                username: "user".to_string(),
                password: "pass".to_string(),
            }),
        };
        assert_eq!(config.url, "http://proxy:8080");
        assert!(config.auth.is_some());
        let auth = config.auth.unwrap();
        assert_eq!(auth.username, "user");
        assert_eq!(auth.password, "pass");
    }

    #[test]
    fn tls_config_default() {
        let config = TlsConfig::default();
        assert!(config.ca_cert_path.is_none());
        assert!(config.client_cert_path.is_none());
        assert!(config.client_key_path.is_none());
        assert!(config.verify_ssl);
    }

    #[test]
    fn redirect_policy_display() {
        assert_eq!(RedirectPolicy::Follow.to_string(), "Follow");
        assert_eq!(RedirectPolicy::NoFollow.to_string(), "No Follow");
        assert_eq!(RedirectPolicy::Limited(5).to_string(), "Limited (5)");
    }

    #[test]
    fn redirect_policy_default_is_follow() {
        assert_eq!(RedirectPolicy::default(), RedirectPolicy::Follow);
    }

    fn config_with_proxy_password() -> GlobalConfig {
        GlobalConfig {
            request_config: RequestConfig {
                proxy: Some(ProxyConfig {
                    url: "http://proxy:8080".to_string(),
                    auth: Some(ProxyAuth {
                        username: "user".to_string(),
                        password: "secret".to_string(),
                    }),
                }),
                ..RequestConfig::default()
            },
            ..GlobalConfig::default()
        }
    }

    #[test]
    fn proxy_password_round_trip() {
        let mut config = config_with_proxy_password();
        assert_eq!(config.proxy_password().as_deref(), Some("secret"));

        let mut stripped = config.clone();
        stripped.request_config.strip_proxy_password();
        assert!(stripped.proxy_password().is_none());
        assert_eq!(
            stripped.request_config.proxy.unwrap().url,
            "http://proxy:8080"
        );

        config.request_config.set_proxy_password("restored");
        assert_eq!(config.proxy_password().as_deref(), Some("restored"));
    }

    #[test]
    fn strip_proxy_password_without_auth_is_noop() {
        let mut config = RequestConfig {
            proxy: Some(ProxyConfig {
                url: "http://proxy:8080".to_string(),
                auth: None,
            }),
            ..RequestConfig::default()
        };
        config.strip_proxy_password();
        assert!(config.proxy_password().is_none());
        config.set_proxy_password("ignored");
        assert!(config.proxy_password().is_none());
    }

    #[test]
    fn strips_and_restores_embedded_proxy_credentials() {
        let mut config = RequestConfig {
            proxy_url: Some("http://flat:flatpass@flat-proxy:8080".to_string()),
            proxy: Some(ProxyConfig {
                url: "socks5://user:secret@proxy:1080".to_string(),
                auth: None,
            }),
            ..RequestConfig::default()
        };
        assert!(config.has_embedded_proxy_credentials());

        let removed = config.strip_embedded_proxy_credentials();
        assert_eq!(removed.len(), 2);
        assert!(removed.contains(&("url", "socks5://user:secret@proxy:1080".to_string())));
        assert!(removed.contains(&(
            "proxy_url",
            "http://flat:flatpass@flat-proxy:8080".to_string()
        )));
        assert_eq!(config.proxy.as_ref().unwrap().url, "socks5://proxy:1080");
        assert_eq!(config.proxy_url.as_deref(), Some("http://flat-proxy:8080/"));
        assert!(!config.has_embedded_proxy_credentials());

        config.restore_embedded_proxy_credentials(
            Some("socks5://user:secret@proxy:1080".to_string()),
            Some("http://flat:flatpass@flat-proxy:8080".to_string()),
        );
        assert_eq!(
            config.proxy.as_ref().unwrap().url,
            "socks5://user:secret@proxy:1080"
        );
        assert_eq!(
            config.proxy_url.as_deref(),
            Some("http://flat:flatpass@flat-proxy:8080")
        );
    }

    #[test]
    fn strip_embedded_proxy_credentials_ignores_plain_urls() {
        let mut config = RequestConfig {
            proxy_url: Some("http://proxy:8080".to_string()),
            ..RequestConfig::default()
        };
        assert!(!config.has_embedded_proxy_credentials());
        assert!(config.strip_embedded_proxy_credentials().is_empty());
        assert_eq!(config.proxy_url.as_deref(), Some("http://proxy:8080"));
    }
}
