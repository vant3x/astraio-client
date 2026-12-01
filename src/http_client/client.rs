use super::config::RequestConfig;
use super::request::{HttpMethod, HttpRequest, MultipartField, MultipartValue};
use super::response::{BodyEncoding, HttpResponse, HttpStreamEvent};
use crate::cookie::CookieJar;
use crate::data::auth::Auth;
use crate::error::AppError;
use base64::Engine;
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
const MAX_BODY_SIZE: usize = 10 * 1024 * 1024;

fn is_binary_content_type(content_type: &str) -> bool {
    content_type.contains("image/")
        || content_type.contains("application/octet-stream")
        || content_type.contains("application/pdf")
        || content_type.contains("application/protobuf")
        || content_type.contains("application/gzip")
        || content_type.contains("application/zip")
        || content_type.contains("application/wasm")
        || content_type.contains("audio/")
        || content_type.contains("video/")
        || content_type.contains("font/")
        || content_type.contains("application/x-executable")
        || content_type.contains("application/x-sharedlib")
}

pub(crate) type ClientCache = HashMap<String, (Arc<reqwest::Client>, Instant)>;

pub(crate) fn build_client_cache_key(config: &RequestConfig) -> String {
    use sha2::{Digest, Sha256};
    let fingerprint = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let proxy_part = if let Some(proxy) = &config.proxy {
        let user = proxy
            .auth
            .as_ref()
            .map_or("", |auth| auth.username.as_str());
        let password = proxy
            .auth
            .as_ref()
            .map_or("", |auth| auth.password.as_str());
        let key_material = format!("{}\0{}\0{}", proxy.url, user, password);
        format!("proxy:{}", fingerprint(key_material.as_bytes()))
    } else {
        config
            .proxy_url
            .as_deref()
            .filter(|url| !url.is_empty())
            .map_or_else(String::new, |url| {
                format!("flat:{}", fingerprint(url.as_bytes()))
            })
    };
    format!(
        "{}|{}|{}|{}|{}|{}",
        proxy_part,
        config.tls.verify_ssl,
        config.tls.ca_cert_path.as_deref().unwrap_or(""),
        config.tls.client_cert_path.as_deref().unwrap_or(""),
        config.tls.client_key_path.as_deref().unwrap_or(""),
        config.timeout.as_millis(),
    )
}

pub(crate) fn needs_custom_client(config: &RequestConfig) -> bool {
    config
        .proxy_url
        .as_deref()
        .is_some_and(|url| !url.is_empty())
        || config.proxy.is_some()
        || !config.tls.verify_ssl
        || config.tls.ca_cert_path.is_some()
        || config.tls.client_cert_path.is_some()
}

/// Returns a pooled client with the requested TLS and proxy configuration.
pub(crate) fn client_for_request(
    config: &RequestConfig,
    cache: &mut ClientCache,
) -> Result<Arc<reqwest::Client>, AppError> {
    const CLIENT_CACHE_MAX: usize = 20;

    let cache_key = build_client_cache_key(config);
    if let Some((cached, last_used)) = cache.get_mut(&cache_key) {
        *last_used = std::time::Instant::now();
        return Ok(Arc::clone(cached));
    }

    if cache.len() >= CLIENT_CACHE_MAX {
        if let Some(oldest_key) = cache
            .iter()
            .min_by_key(|(_, (_, t))| *t)
            .map(|(k, _)| k.clone())
        {
            cache.remove(&oldest_key);
        }
    }

    match build_client(config) {
        Ok(c) => {
            let c = Arc::new(c);
            cache.insert(cache_key, (Arc::clone(&c), std::time::Instant::now()));
            Ok(c)
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    // AstraIO's request loop handles redirects and owns the retry budget.
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
}

pub fn build_client(config: &RequestConfig) -> Result<reqwest::Client, AppError> {
    let mut builder = client_builder();

    // Proxy: prefer ProxyConfig (with auth) over flat proxy_url.
    // If no proxy is configured, reqwest automatically reads HTTP_PROXY/HTTPS_PROXY/NO_PROXY
    // from the environment.
    if let Some(proxy_config) = &config.proxy {
        let proxy = if let Some(auth) = &proxy_config.auth {
            let proxy_url = &proxy_config.url;
            let mut proxy = reqwest::Proxy::all(proxy_url)?;
            proxy = proxy.basic_auth(&auth.username, &auth.password);
            proxy
        } else {
            reqwest::Proxy::all(&proxy_config.url)?
        };
        builder = builder.proxy(proxy);
    } else if let Some(proxy_url) = config.proxy_url.as_deref().filter(|url| !url.is_empty()) {
        let proxy = reqwest::Proxy::all(proxy_url)?;
        builder = builder.proxy(proxy);
    }

    // TLS configuration
    let verify = config.tls.verify_ssl;
    if !verify {
        builder = builder.danger_accept_invalid_certs(true);
    }

    // CA certificate
    if let Some(ca_path) = &config.tls.ca_cert_path {
        let ca_cert = std::fs::read(ca_path)
            .map_err(|e| AppError::Http(format!("Failed to read CA cert {ca_path}: {e}")))?;
        let cert = reqwest::Certificate::from_pem(&ca_cert)
            .map_err(|e| AppError::Http(format!("Invalid CA cert: {e}")))?;
        builder = builder.add_root_certificate(cert);
    }

    // Client certificate (mTLS)
    if let Some(cert_path) = &config.tls.client_cert_path {
        let key_path = config.tls.client_key_path.as_deref().ok_or_else(|| {
            AppError::Http("Client cert provided but no client key path".to_string())
        })?;

        let cert_bytes = std::fs::read(cert_path)
            .map_err(|e| AppError::Http(format!("Failed to read client cert {cert_path}: {e}")))?;
        let key_bytes = std::fs::read(key_path)
            .map_err(|e| AppError::Http(format!("Failed to read client key {key_path}: {e}")))?;

        // Combine cert + key PEM into a single identity
        let mut combined = cert_bytes;
        combined.extend_from_slice(&key_bytes);

        let identity = reqwest::Identity::from_pem(&combined)
            .map_err(|e| AppError::Http(format!("Invalid client certificate/key: {e}")))?;
        builder = builder.identity(identity);
    }

    builder.build().map_err(|e| AppError::Http(e.to_string()))
}

async fn build_multipart_form(
    fields: &[MultipartField],
) -> Result<reqwest::multipart::Form, AppError> {
    let mut form = reqwest::multipart::Form::new();
    for field in fields {
        match &field.value {
            MultipartValue::Text(text) => {
                form = form.text(field.name.clone(), text.clone());
            }
            MultipartValue::File { path, filename } => {
                let file_path = std::path::Path::new(path);
                let file_name = filename
                    .as_deref()
                    .or_else(|| file_path.file_name().map(|f| f.to_str().unwrap_or("file")))
                    .unwrap_or("file")
                    .to_string();

                let file = tokio::fs::File::open(file_path).await.map_err(|e| {
                    AppError::Http(format!(
                        "Failed to open file {}: {}",
                        file_path.display(),
                        e
                    ))
                })?;
                let stream = tokio_util::io::ReaderStream::new(file);
                let body = reqwest::Body::wrap_stream(stream);
                let part = reqwest::multipart::Part::stream(body)
                    .file_name(file_name)
                    .mime_str("application/octet-stream")
                    .unwrap_or_else(|_| reqwest::multipart::Part::bytes(vec![]).file_name("file"));
                form = form.part(field.name.clone(), part);
            }
        }
    }
    Ok(form)
}

/// Returns true if `a` and `b` share scheme + host + (explicit or default) port.
pub(crate) fn same_origin(a: &str, b: &str) -> bool {
    match (reqwest::Url::parse(a), reqwest::Url::parse(b)) {
        (Ok(ua), Ok(ub)) => {
            ua.scheme() == ub.scheme()
                && ua.host_str() == ub.host_str()
                && ua.port_or_known_default() == ub.port_or_known_default()
        }
        // If either URL fails to parse, don't assume same-origin: fail closed.
        _ => false,
    }
}

async fn build_request_builder(
    client: &reqwest::Client,
    request: &HttpRequest,
    current_url: &str,
    original_url: &str,
    cookies: Option<&Mutex<CookieJar>>,
) -> Result<reqwest::RequestBuilder, AppError> {
    let method: reqwest::Method = request.method.to_string().parse()?;
    let mut req_builder = client.request(method, current_url.to_string());

    req_builder = req_builder.timeout(request.config.timeout);

    // Apply the configured user agent per request so shared clients and
    // settings changes cannot leave a stale client-level value in use.
    if !request.config.user_agent.is_empty()
        && !request
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
    {
        req_builder = req_builder.header(reqwest::header::USER_AGENT, &request.config.user_agent);
    }

    // If a redirect took us to a different origin, drop credential-bearing
    // headers so they aren't leaked to a host the user didn't explicitly
    // target with them. Shares the sensitive-header list with redaction.
    let cross_origin = current_url != original_url && !same_origin(original_url, current_url);

    for (key, value) in &request.headers {
        let auth_header = matches!(
            &request.auth,
            Some(Auth::ApiKey { key: name, location: crate::data::auth::ApiKeyLocation::Header, .. })
                if name.eq_ignore_ascii_case(key)
        );
        let marked_secret = request
            .config
            .sensitive_header_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(key));
        if cross_origin
            && (auth_header
                || marked_secret
                || crate::persistence::redact::is_sensitive_header_name(key))
        {
            continue;
        }
        req_builder = req_builder.header(key, value);
    }

    let manual_cookie = !cross_origin
        && request
            .headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case("cookie"));
    if !manual_cookie {
        if let Some(header) = cookies
            .and_then(|jar| jar.lock().ok())
            .and_then(|jar| jar.to_cookie_header(current_url))
        {
            req_builder = req_builder.header(reqwest::header::COOKIE, header);
        }
    }

    if !request.multipart_fields.is_empty() {
        let form = build_multipart_form(&request.multipart_fields).await?;
        req_builder = req_builder.multipart(form);
    } else if let Some(body) = &request.body {
        req_builder = req_builder.body(body.clone());
    }

    Ok(req_builder)
}

fn capture_cookies(cookies: Option<&Mutex<CookieJar>>, response: &reqwest::Response) {
    use reqwest::header::SET_COOKIE;
    if !response.headers().contains_key(SET_COOKIE) {
        return;
    }
    if let Some(mut jar) = cookies.and_then(|jar| jar.lock().ok()) {
        for header in response.headers().get_all(SET_COOKIE) {
            if let Ok(value) = header.to_str() {
                jar.insert_from_set_cookie(value, response.url().as_str());
            }
        }
    }
}

async fn attempt_digest_auth(
    client: &reqwest::Client,
    request: &HttpRequest,
    current_url: &str,
    www_auth: &str,
    user: &str,
    pass: &str,
    cookies: Option<&Mutex<CookieJar>>,
) -> Result<Option<reqwest::Response>, AppError> {
    let mut challenge = www_auth.to_string();
    let mut nonce_count = 1u32;

    // A server may answer 401 with `stale=true` after the nonce expires.
    // Retry once with the fresh challenge instead of surfacing the 401.
    for _ in 0..2 {
        let Some(digest_header) = compute_digest_auth(
            &challenge,
            user,
            pass,
            &request.method.to_string(),
            current_url,
            request.body.as_deref(),
            !request.multipart_fields.is_empty(),
            nonce_count,
        ) else {
            return Ok(None);
        };

        // Reuse the normal builder so the retry keeps the body, multipart
        // fields, timeout and cross-origin header filtering.
        let mut retry_request = request.clone();
        retry_request
            .headers
            .retain(|(key, _)| !key.eq_ignore_ascii_case("authorization"));
        retry_request
            .headers
            .push(("Authorization".to_string(), digest_header));
        let retry_builder =
            build_request_builder(client, &retry_request, current_url, &request.url, cookies)
                .await?;

        let retry_res = retry_builder
            .send()
            .await
            .map_err(reqwest::Error::without_url)?;
        capture_cookies(cookies, &retry_res);
        let response_status = retry_res.status().as_u16();

        if response_status == 401
            && nonce_count == 1
            && retry_res
                .headers()
                .get("www-authenticate")
                .and_then(|value| value.to_str().ok())
                .is_some_and(digest_challenge_is_stale)
        {
            if let Some(next_challenge) = retry_res
                .headers()
                .get("www-authenticate")
                .and_then(|value| value.to_str().ok())
            {
                challenge = next_challenge.to_string();
                nonce_count += 1;
                continue;
            }
        }

        return Ok(Some(retry_res));
    }

    Ok(None)
}

#[cfg(test)]
pub async fn send_request(
    client: &reqwest::Client,
    request: HttpRequest,
) -> Result<HttpResponse, AppError> {
    execute(
        client,
        request,
        MAX_BODY_SIZE,
        None,
        Some(&Mutex::default()),
    )
    .await
}

pub async fn execute(
    client: &reqwest::Client,
    request: HttpRequest,
    max_body_size: usize,
    progress: Option<&tokio::sync::mpsc::Sender<HttpStreamEvent>>,
    cookies: Option<&Mutex<CookieJar>>,
) -> Result<HttpResponse, AppError> {
    use crate::http_client::config::RedirectPolicy;

    let cookies = cookies.filter(|_| request.config.cookie_store);
    let start = Instant::now();
    let max_redirects = match request.config.redirect_policy {
        RedirectPolicy::NoFollow => 0,
        RedirectPolicy::Limited(limit) => limit as usize,
        RedirectPolicy::Follow => request.config.max_redirects as usize,
    };
    // Each retry starts at the original URL, even after a redirect changed
    // the method. Decide using the original request to avoid replaying a write.
    let max_retries = if request.config.retry.allow_non_idempotent
        || matches!(
            request.method,
            HttpMethod::Get
                | HttpMethod::Head
                | HttpMethod::Options
                | HttpMethod::Trace
                | HttpMethod::Put
                | HttpMethod::Delete
        ) {
        request.config.retry.max_retries
    } else {
        0
    };
    let mut retry_after = Duration::ZERO;
    let mut attempt = 0;
    let (mut response, redirect_chain) = 'attempts: loop {
        if attempt > 0 {
            let delay = Duration::from_millis(
                request
                    .config
                    .retry
                    .backoff_ms
                    .saturating_mul(u64::from(attempt)),
            );
            tokio::time::sleep(delay.max(retry_after)).await;
        }
        let mut current_request = request.clone();
        let mut current_url = request.url.clone();
        let mut redirects = Vec::new();

        loop {
            let builder = build_request_builder(
                client,
                &current_request,
                &current_url,
                &request.url,
                cookies,
            )
            .await?;
            let mut response = match builder.send().await {
                Ok(response) => response,
                Err(error)
                    if attempt < max_retries
                        && (error.is_connect() || error.is_timeout() || error.is_request()) =>
                {
                    attempt += 1;
                    retry_after = Duration::ZERO;
                    continue 'attempts;
                }
                Err(error) => return Err(error.without_url().into()),
            };
            capture_cookies(cookies, &response);
            if response.status().as_u16() == 401 && same_origin(&request.url, &current_url) {
                if let Some(Auth::Digest { user, pass }) = &current_request.auth {
                    if let Some(challenge) = response
                        .headers()
                        .get("www-authenticate")
                        .and_then(|value| value.to_str().ok())
                        .filter(|value| value.starts_with("Digest "))
                    {
                        if let Some(authenticated) = attempt_digest_auth(
                            client,
                            &current_request,
                            &current_url,
                            challenge,
                            user,
                            pass,
                            cookies,
                        )
                        .await?
                        {
                            response = authenticated;
                        }
                    }
                }
            }
            let status = response.status().as_u16();
            if attempt < max_retries && is_retryable_status(status) {
                retry_after = retry_after_delay(&response_headers(&response)).unwrap_or_default();
                attempt += 1;
                continue 'attempts;
            }
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty());
            if redirects.len() < max_redirects && matches!(status, 301 | 302 | 303 | 307 | 308) {
                if let Some(location) = location {
                    let next = response.url().join(location).map_err(|error| {
                        AppError::Http(format!("Invalid redirect location: {error}"))
                    })?;
                    if !matches!(next.scheme(), "https" | "http") {
                        return Err(AppError::Http("Unsupported redirect scheme".to_string()));
                    }
                    if current_request.method != HttpMethod::Head
                        && (status == 303
                            || (matches!(status, 301 | 302)
                                && current_request.method == HttpMethod::Post))
                    {
                        current_request.method = HttpMethod::Get;
                        current_request.body = None;
                        current_request.multipart_fields.clear();
                        current_request
                            .headers
                            .retain(|(name, _)| !is_body_header(name));
                    }
                    redirects.push(current_url);
                    current_url = next.into();
                    continue;
                }
            }
            break 'attempts (response, redirects);
        }
    };

    let status = response.status().as_u16();
    let url = response.url().to_string();
    let headers = response_headers(&response);
    let binary = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(is_binary_content_type);
    if let Some(progress) = progress {
        send_progress(
            progress,
            HttpStreamEvent::HeadersReceived {
                status,
                headers: headers.clone(),
            },
        )
        .await?;
    }

    let declared_size = response.content_length();
    let mut retained = Vec::new();
    let mut received = 0u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        received += chunk.len() as u64;
        let take = (max_body_size - retained.len()).min(chunk.len());
        retained.extend_from_slice(&chunk[..take]);
        if let Some(progress) = progress.filter(|_| !binary && take > 0) {
            send_progress(progress, HttpStreamEvent::BodyChunk(chunk.slice(..take))).await?;
        }
        if received > max_body_size as u64
            || (retained.len() == max_body_size
                && declared_size.is_some_and(|size| size > received))
        {
            break;
        }
    }

    let (body, body_encoding) = if binary {
        (
            base64::engine::general_purpose::STANDARD.encode(retained),
            BodyEncoding::Base64,
        )
    } else {
        (
            String::from_utf8_lossy(&retained).into_owned(),
            BodyEncoding::Text,
        )
    };
    Ok(HttpResponse {
        url,
        method: request.method,
        status,
        headers,
        body,
        body_encoding,
        duration: start.elapsed(),
        size: declared_size.unwrap_or(received).max(received),
        truncated: received > max_body_size as u64
            || (received == max_body_size as u64
                && declared_size.is_some_and(|size| size > received)),
        redirect_chain,
    })
}

fn response_headers(response: &reqwest::Response) -> Vec<(String, String)> {
    response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

async fn send_progress(
    progress: &tokio::sync::mpsc::Sender<HttpStreamEvent>,
    event: HttpStreamEvent,
) -> Result<(), AppError> {
    progress
        .send(event)
        .await
        .map_err(|_| AppError::Http("Response consumer closed".to_string()))
}

fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

fn retry_after_delay(headers: &[(String, String)]) -> Option<Duration> {
    let value = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        .map(|(_, value)| value.trim())?;

    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds.min(60)));
    }

    let at = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    let delay = at.with_timezone(&chrono::Utc) - chrono::Utc::now();
    delay
        .to_std()
        .ok()
        .map(|delay| delay.min(Duration::from_secs(60)))
}

fn is_body_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "content-type" | "content-length" | "content-encoding" | "transfer-encoding"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DigestAlgorithm {
    Md5,
    Md5Sess,
    Sha256,
    Sha256Sess,
}

impl DigestAlgorithm {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "MD5" => Some(Self::Md5),
            "MD5-SESS" => Some(Self::Md5Sess),
            "SHA-256" => Some(Self::Sha256),
            "SHA-256-SESS" => Some(Self::Sha256Sess),
            _ => None,
        }
    }

    fn is_session(self) -> bool {
        matches!(self, Self::Md5Sess | Self::Sha256Sess)
    }

    fn hash(self, input: &str) -> String {
        match self {
            Self::Md5 | Self::Md5Sess => md5_hex(input),
            Self::Sha256 | Self::Sha256Sess => sha256_hex(input),
        }
    }
}

fn digest_uri(url: &str) -> String {
    reqwest::Url::parse(url).ok().map_or_else(
        || "/".to_string(),
        |parsed| {
            let mut uri = parsed.path().to_string();
            if uri.is_empty() {
                uri.push('/');
            }
            if let Some(query) = parsed.query() {
                uri.push('?');
                uri.push_str(query);
            }
            uri
        },
    )
}

fn escape_digest_value(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[allow(clippy::too_many_arguments)]
fn compute_digest_auth(
    www_authenticate: &str,
    username: &str,
    password: &str,
    method: &str,
    url: &str,
    body: Option<&str>,
    has_multipart: bool,
    nonce_count: u32,
) -> Option<String> {
    let params = parse_digest_params(www_authenticate);
    let realm = params.get("realm")?.clone();
    let nonce = params.get("nonce")?.clone();
    let opaque = params.get("opaque").cloned();
    let algorithm_name = params
        .get("algorithm")
        .cloned()
        .unwrap_or_else(|| "MD5".to_string());
    let algorithm = DigestAlgorithm::parse(&algorithm_name)?;

    let qop = match params.get("qop") {
        None => None,
        Some(options) => {
            let has_auth = options
                .split(',')
                .any(|option| option.trim().eq_ignore_ascii_case("auth"));
            let has_auth_int = options
                .split(',')
                .any(|option| option.trim().eq_ignore_ascii_case("auth-int"));
            if has_auth {
                Some("auth")
            } else if has_auth_int && !has_multipart {
                Some("auth-int")
            } else {
                return None;
            }
        }
    };

    let uri = digest_uri(url);
    let cnonce = format!(
        "{:x}{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        nonce_count
    );
    let nc = format!("{nonce_count:08x}");

    let mut ha1 = algorithm.hash(&format!("{username}:{realm}:{password}"));
    if algorithm.is_session() {
        ha1 = algorithm.hash(&format!("{ha1}:{nonce}:{cnonce}"));
    }

    let ha2 = match qop {
        Some("auth-int") => {
            let entity_hash = algorithm.hash(body.unwrap_or(""));
            algorithm.hash(&format!("{method}:{uri}:{entity_hash}"))
        }
        _ => algorithm.hash(&format!("{method}:{uri}")),
    };

    let response_hash = if let Some(qop_value) = qop {
        algorithm.hash(&format!("{ha1}:{nonce}:{nc}:{cnonce}:{qop_value}:{ha2}"))
    } else {
        algorithm.hash(&format!("{ha1}:{nonce}:{ha2}"))
    };

    let mut parts = vec![
        format!("username=\"{}\"", escape_digest_value(username)),
        format!("realm=\"{}\"", escape_digest_value(&realm)),
        format!("nonce=\"{}\"", escape_digest_value(&nonce)),
        format!("uri=\"{}\"", escape_digest_value(&uri)),
        format!("response=\"{response_hash}\""),
    ];

    if let Some(qop_value) = qop {
        parts.push(format!("qop={qop_value}"));
        parts.push(format!("nc={nc}"));
        parts.push(format!("cnonce=\"{cnonce}\""));
    }
    if let Some(opaque_value) = &opaque {
        parts.push(format!("opaque=\"{}\"", escape_digest_value(opaque_value)));
    }
    if params.contains_key("algorithm") {
        parts.push(format!("algorithm={algorithm_name}"));
    }

    Some(format!("Digest {}", parts.join(", ")))
}

fn parse_digest_params(header: &str) -> HashMap<String, String> {
    let mut params = HashMap::new();
    let header = header.strip_prefix("Digest ").unwrap_or(header);

    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;

    for ch in header.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    parts.push(current);

    for part in parts {
        let part = part.trim();
        if let Some((key, value)) = part.split_once('=') {
            params.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    params
}

fn digest_challenge_is_stale(header: &str) -> bool {
    parse_digest_params(header)
        .get("stale")
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn md5_hex(input: &str) -> String {
    let hash = md5::compute(input.as_bytes());
    format!("{hash:x}")
}

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::auth::Auth;
    use crate::http_client::config::RetryConfig;
    use crate::http_client::request::HttpMethod;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> (String, Vec<u8>) {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        let header_end = loop {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "connection closed before request headers");
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                break position;
            }
        };

        let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
        let mut body = buffer[header_end + 4..].to_vec();
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if name.eq_ignore_ascii_case("content-length") {
                    value.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while body.len() < content_length {
            let read = stream.read(&mut chunk).await.unwrap();
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
        }

        (headers, body)
    }

    async fn write_response(
        stream: &mut tokio::net::TcpStream,
        status: &str,
        extra_headers: &[(&str, &str)],
        body: &str,
    ) {
        let mut response = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
        for (name, value) in extra_headers {
            response.push_str(&format!("{name}: {value}\r\n"));
        }
        response.push_str("Connection: close\r\n\r\n");
        response.push_str(body);
        stream.write_all(response.as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn streamed_binary_preserves_fragments_and_matches_buffered_mode() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                read_http_request(&mut stream).await;
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n1\r\n\x00\r\n").await.unwrap();
                tokio::task::yield_now().await;
                stream
                    .write_all(b"2\r\n\xFE\xFF\r\n0\r\n\r\n")
                    .await
                    .unwrap();
            }
        });
        let request = HttpRequest {
            url,
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: None,
            multipart_fields: Vec::new(),
            config: RequestConfig::default(),
            auth: None,
        };
        let client = build_client(&request.config).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let streamed = execute(&client, request.clone(), 3, Some(&tx), None)
            .await
            .unwrap();
        assert!(matches!(
            rx.recv().await,
            Some(HttpStreamEvent::HeadersReceived { status: 200, .. })
        ));
        assert!(!streamed.truncated);
        assert_eq!(streamed.body_encoding, BodyEncoding::Base64);
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(&streamed.body)
                .unwrap(),
            [0, 254, 255]
        );
        let buffered = execute(&client, request, 2, None, None).await.unwrap();
        assert!(buffered.truncated);
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(&buffered.body)
                .unwrap(),
            [0, 254]
        );
        server.await.unwrap();
    }

    #[test]
    fn parse_digest_params_extracts_realm_and_nonce() {
        let header = r#"Digest realm="test@example.com", nonce="abc123", qop="auth""#;
        let params = parse_digest_params(header);
        assert_eq!(params.get("realm").unwrap(), "test@example.com");
        assert_eq!(params.get("nonce").unwrap(), "abc123");
        assert_eq!(params.get("qop").unwrap(), "auth");
    }

    #[test]
    fn parse_digest_params_extracts_opaque() {
        let header = r#"Digest realm="test", nonce="abc", opaque="xyz""#;
        let params = parse_digest_params(header);
        assert_eq!(params.get("opaque").unwrap(), "xyz");
    }

    #[test]
    fn parse_digest_params_handles_quoted_commas() {
        let header = r#"Digest realm="test", nonce="abc", qop="auth,auth-int""#;
        let params = parse_digest_params(header);
        assert_eq!(params.get("qop").unwrap(), "auth,auth-int");
    }

    #[test]
    fn md5_hex_produces_correct_hash() {
        let hash = md5_hex("hello");
        assert_eq!(hash, "5d41402abc4b2a76b9719d911017c592");
    }

    #[test]
    fn compute_digest_auth_returns_none_without_realm() {
        let result = compute_digest_auth(
            "Bearer token",
            "user",
            "pass",
            "GET",
            "https://example.com/",
            None,
            false,
            1,
        );
        assert!(result.is_none());
    }

    #[test]
    fn compute_digest_auth_returns_header_with_valid_input() {
        let header = r#"Digest realm="test@example.com", nonce="nonce123", qop="auth""#;
        let result = compute_digest_auth(
            header,
            "admin",
            "secret",
            "GET",
            "https://example.com/api",
            None,
            false,
            1,
        );
        assert!(result.is_some());
        let auth_header = result.unwrap();
        assert!(auth_header.starts_with("Digest "));
        assert!(auth_header.contains("username=\"admin\""));
        assert!(auth_header.contains("realm=\"test@example.com\""));
        assert!(auth_header.contains("nonce=\"nonce123\""));
        assert!(auth_header.contains("qop=auth"));
    }

    #[test]
    fn digest_uri_includes_the_query_string() {
        let header = r#"Digest realm="test", nonce="abc", qop="auth""#;
        let auth_header = compute_digest_auth(
            header,
            "admin",
            "secret",
            "POST",
            "https://example.com/api/items?page=2&q=x",
            Some("{}"),
            false,
            1,
        )
        .unwrap();
        assert!(auth_header.contains("uri=\"/api/items?page=2&q=x\""));
    }

    #[test]
    fn digest_supports_sha256_and_auth_int() {
        let header = r#"Digest realm="test", nonce="abc", qop="auth-int", algorithm=SHA-256"#;
        let auth_header = compute_digest_auth(
            header,
            "admin",
            "secret",
            "POST",
            "https://example.com/api",
            Some("{\"hello\":\"world\"}"),
            false,
            1,
        )
        .unwrap();
        assert!(auth_header.contains("qop=auth-int"));
        assert!(auth_header.contains("algorithm=SHA-256"));
    }

    #[test]
    fn digest_without_qop_omits_qop_fields() {
        let header = r#"Digest realm="test", nonce="abc""#;
        let auth_header = compute_digest_auth(
            header,
            "admin",
            "secret",
            "GET",
            "https://example.com/",
            None,
            false,
            1,
        )
        .unwrap();
        assert!(!auth_header.contains("qop="));
        assert!(!auth_header.contains("cnonce="));
    }

    #[test]
    fn digest_challenge_stale_is_detected() {
        assert!(digest_challenge_is_stale(
            r#"Digest realm="test", nonce="abc", stale=true"#
        ));
        assert!(!digest_challenge_is_stale(
            r#"Digest realm="test", nonce="abc", stale=false"#
        ));
    }

    #[tokio::test]
    async fn retry_returns_response_after_transport_error() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            // First connection is dropped without a response, forcing a
            // transport error on the initial attempt.
            let (first, _) = listener.accept().await.unwrap();
            drop(first);

            let (mut second, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut second).await;
            write_response(&mut second, "200 OK", &[], "ok").await;
        });

        let request = HttpRequest {
            method: HttpMethod::Get,
            url: format!("http://{addr}/"),
            headers: vec![],
            body: None,
            config: RequestConfig {
                retry: RetryConfig {
                    max_retries: 1,
                    backoff_ms: 1,
                    ..Default::default()
                },
                ..Default::default()
            },
            multipart_fields: vec![],
            auth: None,
        };
        let client = build_client(&RequestConfig::default()).unwrap();

        let response = send_request(&client, request).await.unwrap();

        assert_eq!(response.status, 200);
        assert_eq!(response.body, "ok");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn retry_retries_retryable_statuses() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut first).await;
            write_response(
                &mut first,
                "503 Service Unavailable",
                &[("Retry-After", "0")],
                "",
            )
            .await;

            let (mut second, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut second).await;
            write_response(&mut second, "200 OK", &[], "ok").await;
        });

        let request = HttpRequest {
            method: HttpMethod::Get,
            url: format!("http://{addr}/"),
            headers: vec![],
            body: None,
            config: RequestConfig {
                retry: RetryConfig {
                    max_retries: 1,
                    backoff_ms: 1,
                    ..Default::default()
                },
                ..Default::default()
            },
            multipart_fields: vec![],
            auth: None,
        };
        let client = build_client(&RequestConfig::default()).unwrap();

        let response = send_request(&client, request).await.unwrap();

        assert_eq!(response.status, 200);
        assert_eq!(response.body, "ok");
        server.await.unwrap();
    }

    #[derive(Clone, Copy)]
    enum WriteFailure {
        ServiceUnavailable,
        Disconnect,
    }

    async fn check_write_retry(method: HttpMethod, failure: WriteFailure, allow: bool) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (done, mut done_rx) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let mut writes = Vec::new();
            loop {
                let mut socket = tokio::select! {
                    accepted = listener.accept() => accepted.unwrap().0,
                    _ = &mut done_rx => break,
                };
                let (headers, body) = read_http_request(&mut socket).await;
                writes.push((headers.lines().next().unwrap().to_string(), body));

                if writes.len() > 1 {
                    write_response(&mut socket, "200 OK", &[], "written").await;
                } else if matches!(failure, WriteFailure::ServiceUnavailable) {
                    write_response(
                        &mut socket,
                        "503 Service Unavailable",
                        &[("Retry-After", "0")],
                        "unavailable after write",
                    )
                    .await;
                }
                // Dropping the socket here closes it after reading the complete write.
            }
            writes
        });
        let request_line = format!("{method} /write HTTP/1.1");
        let request = HttpRequest {
            method,
            url: format!("http://{addr}/write"),
            headers: vec![],
            body: Some("fixture".to_string()),
            config: RequestConfig {
                timeout: Duration::from_secs(2),
                retry: RetryConfig {
                    max_retries: 1,
                    backoff_ms: 1,
                    allow_non_idempotent: allow,
                },
                ..Default::default()
            },
            multipart_fields: vec![],
            auth: None,
        };
        let client = build_client(&request.config).unwrap();
        let result = send_request(&client, request).await;
        done.send(()).unwrap();
        let writes = server.await.unwrap();

        let expected_writes = if allow { 2 } else { 1 };
        assert_eq!(
            writes,
            vec![(request_line, b"fixture".to_vec()); expected_writes]
        );
        if allow {
            let response = result.unwrap();
            assert_eq!(response.status, 200);
            assert_eq!(response.body, "written");
        } else {
            match failure {
                WriteFailure::ServiceUnavailable => {
                    let response = result.unwrap();
                    assert_eq!(response.status, 503);
                    assert_eq!(response.body, "unavailable after write");
                }
                WriteFailure::Disconnect => {
                    assert!(matches!(result, Err(AppError::HttpTransport(_))))
                }
            }
        }
    }

    #[tokio::test]
    async fn retry_does_not_repeat_writes_without_opt_in() {
        for method in [HttpMethod::Post, HttpMethod::Patch] {
            check_write_retry(method.clone(), WriteFailure::ServiceUnavailable, false).await;
            check_write_retry(method, WriteFailure::Disconnect, false).await;
        }
    }

    #[tokio::test]
    async fn retry_repeats_writes_with_explicit_opt_in() {
        for method in [HttpMethod::Post, HttpMethod::Patch] {
            check_write_retry(method.clone(), WriteFailure::ServiceUnavailable, true).await;
            check_write_retry(method, WriteFailure::Disconnect, true).await;
        }
    }

    #[tokio::test]
    async fn retry_does_not_replay_post_after_redirect_turns_it_into_get() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut first).await;
            assert!(headers.starts_with("POST /write HTTP/1.1"));
            assert_eq!(body, b"fixture");
            write_response(&mut first, "303 See Other", &[("Location", "/result")], "").await;

            let (mut second, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut second).await;
            assert!(headers.starts_with("GET /result HTTP/1.1"));
            assert!(body.is_empty());
            write_response(&mut second, "503 Service Unavailable", &[], "unavailable").await;
        });

        let request = HttpRequest {
            method: HttpMethod::Post,
            url: format!("http://{addr}/write"),
            headers: vec![],
            body: Some("fixture".to_owned()),
            config: RequestConfig {
                timeout: Duration::from_secs(2),
                retry: RetryConfig {
                    max_retries: 1,
                    backoff_ms: 1,
                    ..Default::default()
                },
                ..Default::default()
            },
            multipart_fields: vec![],
            auth: None,
        };
        let client = build_client(&request.config).unwrap();
        let response = send_request(&client, request).await.unwrap();
        server.await.unwrap();
        assert_eq!(response.status, 503);
        assert_eq!(response.url, format!("http://{addr}/result"));
    }

    #[tokio::test]
    async fn digest_retry_preserves_query_and_body() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = r#"{"hello":"world"}"#;
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let (headers, request_body) = read_http_request(&mut first).await;
            assert!(headers.starts_with("POST /digest?x=1 HTTP/1.1"));
            assert_eq!(request_body, body.as_bytes());
            write_response(
                &mut first,
                "401 Unauthorized",
                &[(
                    "WWW-Authenticate",
                    r#"Digest realm="test", nonce="abc", qop="auth", algorithm=MD5, opaque="op""#,
                )],
                "",
            )
            .await;

            let (mut second, _) = listener.accept().await.unwrap();
            let (headers, request_body) = read_http_request(&mut second).await;
            assert!(headers
                .to_ascii_lowercase()
                .contains("authorization: digest "));
            assert!(headers.contains("uri=\"/digest?x=1\""));
            assert!(headers.contains("qop=auth"));
            assert!(headers.contains("opaque=\"op\""));
            assert_eq!(request_body, body.as_bytes());
            write_response(&mut second, "200 OK", &[], "ok").await;
        });

        let request = HttpRequest {
            method: HttpMethod::Post,
            url: format!("http://{addr}/digest?x=1"),
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: Some(body.to_string()),
            config: RequestConfig::default(),
            multipart_fields: vec![],
            auth: Some(Auth::Digest {
                user: "admin".to_string(),
                pass: "secret".to_string(),
            }),
        };
        let client = build_client(&RequestConfig::default()).unwrap();

        let response = send_request(&client, request).await.unwrap();

        assert_eq!(response.status, 200);
        assert_eq!(response.body, "ok");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn redirect_303_switches_post_to_get() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut first).await;
            assert!(headers.starts_with("POST /start HTTP/1.1"));
            assert_eq!(body, b"payload");
            write_response(&mut first, "303 See Other", &[("Location", "/final")], "").await;

            let (mut second, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut second).await;
            assert!(headers.starts_with("GET /final HTTP/1.1"));
            assert!(!headers.to_ascii_lowercase().contains("content-type:"));
            assert!(body.is_empty());
            write_response(&mut second, "200 OK", &[], "ok").await;
        });

        let request = HttpRequest {
            method: HttpMethod::Post,
            url: format!("http://{addr}/start"),
            headers: vec![("Content-Type".to_string(), "text/plain".to_string())],
            body: Some("payload".to_string()),
            config: RequestConfig::default(),
            multipart_fields: vec![],
            auth: None,
        };
        let client = build_client(&RequestConfig::default()).unwrap();

        let response = send_request(&client, request).await.unwrap();

        assert_eq!(response.status, 200);
        assert_eq!(response.redirect_chain.len(), 1);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn redirect_selects_cookies_for_the_destination_host() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://origin.test:{}", addr.port());
        let destination = format!("http://destination.test:{}", addr.port());
        let location = format!("{destination}/area/finish");
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut first).await;
            assert!(headers.lines().any(|line| line == "cookie: manual=fixture"));
            write_response(
                &mut first,
                "302 Found",
                &[
                    ("Location", &location),
                    ("Set-Cookie", "origin=only; Path=/"),
                ],
                "",
            )
            .await;

            let (mut second, _) = listener.accept().await.unwrap();
            let (headers, _) = read_http_request(&mut second).await;
            assert!(headers.starts_with("GET /area/finish HTTP/1.1"));
            let cookie = headers.lines().find(|line| line.starts_with("cookie:"));
            assert_eq!(cookie, Some("cookie: existing=\"destination\""));
            write_response(
                &mut second,
                "200 OK",
                &[("Set-Cookie", "final=destination")],
                "ok",
            )
            .await;
        });

        let jar = Mutex::new(CookieJar::new());
        jar.lock()
            .unwrap()
            .insert_from_set_cookie("existing=destination; Path=/", &destination);
        let request = HttpRequest {
            method: HttpMethod::Get,
            url: format!("{origin}/start"),
            headers: vec![("Cookie".into(), "manual=fixture".into())],
            body: None,
            config: RequestConfig {
                timeout: Duration::from_secs(3),
                ..Default::default()
            },
            multipart_fields: vec![],
            auth: None,
        };
        let client = client_builder()
            .no_proxy()
            .resolve("origin.test", addr)
            .resolve("destination.test", addr)
            .build()
            .unwrap();
        let response = execute(&client, request, 1024, None, Some(&jar))
            .await
            .unwrap();
        assert_eq!(response.status, 200);
        server.await.unwrap();

        let jar = jar.lock().unwrap();
        assert_eq!(
            jar.to_cookie_header(&origin).as_deref(),
            Some("origin=\"only\"")
        );
        assert_eq!(
            jar.to_cookie_header(&destination).as_deref(),
            Some("existing=\"destination\"")
        );
        assert_eq!(
            jar.to_cookie_header(&format!("{destination}/area/other"))
                .as_deref(),
            Some("final=\"destination\"; existing=\"destination\"")
        );
    }

    #[tokio::test]
    async fn redirect_307_preserves_method_and_body() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut first, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut first).await;
            write_response(
                &mut first,
                "307 Temporary Redirect",
                &[("Location", "/final")],
                "",
            )
            .await;

            let (mut second, _) = listener.accept().await.unwrap();
            let (headers, body) = read_http_request(&mut second).await;
            assert!(headers.starts_with("POST /final HTTP/1.1"));
            assert_eq!(body, b"payload");
            write_response(&mut second, "200 OK", &[], "ok").await;
        });

        let request = HttpRequest {
            method: HttpMethod::Post,
            url: format!("http://{addr}/start"),
            headers: vec![("Content-Type".to_string(), "text/plain".to_string())],
            body: Some("payload".to_string()),
            config: RequestConfig::default(),
            multipart_fields: vec![],
            auth: None,
        };
        let client = build_client(&RequestConfig::default()).unwrap();

        let response = send_request(&client, request).await.unwrap();

        assert_eq!(response.status, 200);
        server.await.unwrap();
    }
}
