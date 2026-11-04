use super::config::RequestConfig;
use super::request::{HttpMethod, HttpRequest, MultipartField, MultipartValue};
use super::response::{BodyEncoding, HttpResponse, HttpStreamEvent};
use crate::data::auth::Auth;
use crate::error::AppError;
use base64::Engine;
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::time::{Duration, Instant};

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

async fn read_response_body(
    mut res: reqwest::Response,
) -> Result<(String, BodyEncoding, u64), AppError> {
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let declared_size = res.content_length();
    let binary = is_binary_content_type(&content_type);

    // Read incrementally and retain at most MAX_BODY_SIZE bytes. A huge
    // response used to be fully buffered by `res.bytes()`/`res.text()` and
    // only then truncated, which could exhaust memory.
    let mut retained = Vec::new();
    let mut total_size = 0u64;
    while let Some(chunk) = res.chunk().await? {
        total_size += chunk.len() as u64;
        if retained.len() < MAX_BODY_SIZE {
            let remaining = MAX_BODY_SIZE - retained.len();
            let take = remaining.min(chunk.len());
            retained.extend_from_slice(&chunk[..take]);
        }
        // If the server declared a body larger than the cap, we already have
        // everything we need and can stop reading early.
        if declared_size.is_some_and(|len| len as usize > MAX_BODY_SIZE)
            && retained.len() >= MAX_BODY_SIZE
        {
            break;
        }
    }

    let size = declared_size.unwrap_or(total_size).max(total_size);
    if binary {
        let encoded = base64::engine::general_purpose::STANDARD.encode(&retained);
        Ok((encoded, BodyEncoding::Base64, size))
    } else {
        let text = String::from_utf8_lossy(&retained);
        if size > MAX_BODY_SIZE as u64 {
            let truncated = crate::utils::truncate_str(&text, MAX_BODY_SIZE);
            let display = format!(
                "{truncated}\n\n--- Response truncated ({size} bytes total, showing first {MAX_BODY_SIZE} bytes) ---"
            );
            Ok((display, BodyEncoding::Text, size))
        } else {
            Ok((text.into_owned(), BodyEncoding::Text, size))
        }
    }
}

pub fn build_client(config: &RequestConfig) -> Result<reqwest::Client, AppError> {
    let mut builder = reqwest::Client::builder();

    // User-Agent
    if !config.user_agent.is_empty() {
        builder = builder.user_agent(&config.user_agent);
    }

    // Cookie store
    if config.cookie_store {
        builder = builder.cookie_store(true);
    }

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
    } else if let Some(proxy_url) = &config.proxy_url {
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

    builder
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| AppError::Http(e.to_string()))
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
fn same_origin(a: &str, b: &str) -> bool {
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
) -> Result<reqwest::RequestBuilder, AppError> {
    let method: reqwest::Method = request.method.to_string().parse()?;
    let mut req_builder = client.request(method, current_url.to_string());

    req_builder = req_builder.timeout(request.config.timeout);

    // If a redirect took us to a different origin, drop credential-bearing
    // headers so they aren't leaked to a host the user didn't explicitly
    // target with them. Shares the sensitive-header list with redaction.
    let cross_origin = current_url != original_url && !same_origin(original_url, current_url);

    for (key, value) in &request.headers {
        if cross_origin && crate::persistence::redact::is_sensitive_header_name(key) {
            log::warn!(
                "Stripping '{key}' header on cross-origin redirect ({original_url} -> {current_url})"
            );
            continue;
        }
        req_builder = req_builder.header(key, value);
    }

    if !request.multipart_fields.is_empty() {
        let form = build_multipart_form(&request.multipart_fields).await?;
        req_builder = req_builder.multipart(form);
    } else if let Some(body) = &request.body {
        req_builder = req_builder.body(body.clone());
    }

    Ok(req_builder)
}

async fn attempt_digest_auth(
    client: &reqwest::Client,
    request: &HttpRequest,
    current_url: &str,
    www_auth: &str,
    user: &str,
    pass: &str,
) -> Result<Option<(u16, Vec<(String, String)>, String, BodyEncoding, u64)>, AppError> {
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
            build_request_builder(client, &retry_request, current_url, &request.url).await?;

        let retry_res = retry_builder.send().await.map_err(AppError::from)?;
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

        let response_headers = retry_res
            .headers()
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_str().unwrap_or("").to_string()))
            .collect();
        let (body, encoding, size) = read_response_body(retry_res).await?;
        return Ok(Some((
            response_status,
            response_headers,
            body,
            encoding,
            size,
        )));
    }

    Ok(None)
}

pub async fn send_request(
    client: &reqwest::Client,
    request: HttpRequest,
) -> Result<HttpResponse, AppError> {
    let url_for_log = request.url.clone();
    let method_for_log = request.method.clone();
    let max_retries = request.config.retry.max_retries;
    let backoff_ms = request.config.retry.backoff_ms;
    let max_redirects = match request.config.redirect_policy {
        crate::http_client::config::RedirectPolicy::NoFollow => 0,
        crate::http_client::config::RedirectPolicy::Limited(limit) => limit as usize,
        crate::http_client::config::RedirectPolicy::Follow => request.config.max_redirects as usize,
    };

    let mut last_error = String::new();
    let mut retry_delay_override: Option<Duration> = None;

    for attempt in 0..=max_retries {
        last_error.clear();
        if attempt > 0 {
            let default_delay =
                Duration::from_millis(backoff_ms.saturating_mul(u64::from(attempt)));
            let delay = retry_delay_override
                .take()
                .map_or(default_delay, |delay| delay.max(default_delay));
            log::info!(
                "Retry attempt {attempt}/{max_retries} after {}ms backoff",
                delay.as_millis()
            );
            tokio::time::sleep(delay).await;
        }

        let mut redirect_chain: Vec<String> = Vec::new();
        let mut current_url = request.url.clone();
        let mut current_request = request.clone();
        let mut response_status = 0u16;
        let mut response_headers = Vec::new();
        let mut response_body = String::new();
        let mut response_body_encoding = BodyEncoding::Text;
        let mut response_size = 0u64;
        let total_start = Instant::now();

        loop {
            let req_builder =
                match build_request_builder(client, &current_request, &current_url, &request.url)
                    .await
                {
                    Ok(b) => b,
                    Err(e) => {
                        last_error = e.to_string();
                        break;
                    }
                };

            log::info!(
                "Sending {} request to: {} (attempt {}/{})",
                current_request.method,
                current_url,
                attempt + 1,
                max_retries + 1
            );

            match req_builder.send().await {
                Ok(res) => {
                    let status = res.status().as_u16();
                    let res_headers: Vec<(String, String)> = res
                        .headers()
                        .iter()
                        .map(|(name, value)| {
                            (name.to_string(), value.to_str().unwrap_or("").to_string())
                        })
                        .collect();

                    if status == 401 {
                        if let Some(Auth::Digest { user, pass }) = &current_request.auth {
                            if !same_origin(&request.url, &current_url) {
                                log::warn!(
                                    "Refusing to send Digest credentials across origins ({} -> {current_url})",
                                    request.url
                                );
                            } else if let Some(www_auth) = res
                                .headers()
                                .get("www-authenticate")
                                .and_then(|v| v.to_str().ok())
                            {
                                if www_auth.starts_with("Digest ") {
                                    match attempt_digest_auth(
                                        client,
                                        &current_request,
                                        &current_url,
                                        www_auth,
                                        user,
                                        pass,
                                    )
                                    .await
                                    {
                                        Ok(Some((status, headers, body, encoding, size))) => {
                                            response_status = status;
                                            response_headers = headers;
                                            response_body = body;
                                            response_body_encoding = encoding;
                                            response_size = size;
                                            break;
                                        }
                                        Ok(None) => {}
                                        Err(e) => {
                                            last_error = e.to_string();
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let is_redirect = matches!(
                        request.config.redirect_policy,
                        crate::http_client::config::RedirectPolicy::Follow
                            | crate::http_client::config::RedirectPolicy::Limited(_)
                    ) && (status == 301
                        || status == 302
                        || status == 303
                        || status == 307
                        || status == 308);

                    if is_redirect && redirect_chain.len() < max_redirects {
                        let location = res
                            .headers()
                            .get("location")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");

                        if location.is_empty() {
                            response_status = status;
                            response_headers = res_headers;
                            match read_response_body(res).await {
                                Ok((body, encoding, size)) => {
                                    response_body = body;
                                    response_body_encoding = encoding;
                                    response_size = size;
                                }
                                Err(e) => {
                                    last_error = e.to_string();
                                    break;
                                }
                            }
                            break;
                        }

                        redirect_chain.push(current_url.clone());
                        log::debug!("Redirect {status} -> {location}");

                        // 303 always switches to GET (except HEAD). 301/302
                        // are widely treated as POST -> GET. 307/308 preserve
                        // both method and body.
                        let switch_to_get = (status == 303
                            && current_request.method != HttpMethod::Head)
                            || (matches!(status, 301 | 302)
                                && current_request.method == HttpMethod::Post);
                        if switch_to_get {
                            current_request.method = HttpMethod::Get;
                            current_request.body = None;
                            current_request.multipart_fields.clear();
                            current_request
                                .headers
                                .retain(|(name, _)| !is_body_header(name));
                        }

                        current_url = if location.starts_with("http://")
                            || location.starts_with("https://")
                        {
                            location.to_string()
                        } else {
                            match reqwest::Url::parse(&current_url) {
                                Ok(base) => match base.join(location) {
                                    Ok(joined) => joined.to_string(),
                                    Err(e) => {
                                        last_error = e.to_string();
                                        break;
                                    }
                                },
                                Err(e) => {
                                    last_error = e.to_string();
                                    break;
                                }
                            }
                        };
                        continue;
                    }

                    response_status = status;
                    response_headers = res_headers;
                    match read_response_body(res).await {
                        Ok((body, encoding, size)) => {
                            response_body = body;
                            response_body_encoding = encoding;
                            response_size = size;
                        }
                        Err(e) => {
                            last_error = e.to_string();
                            break;
                        }
                    }
                    break;
                }
                Err(e) => {
                    last_error = e.to_string();
                    log::warn!(
                        "Request failed (attempt {}/{}): {}",
                        attempt + 1,
                        max_retries + 1,
                        last_error
                    );
                    break;
                }
            }
        }

        if last_error.is_empty() {
            let total_duration = total_start.elapsed();
            log::debug!("Total request completed in: {total_duration:?}");

            let response = HttpResponse {
                url: url_for_log.clone(),
                method: method_for_log.clone(),
                status: response_status,
                headers: response_headers,
                body: response_body,
                body_encoding: response_body_encoding,
                duration: total_duration,
                size: response_size,
                redirect_chain,
            };

            // Retry retryable statuses only when the user configured retries.
            if attempt < max_retries && is_retryable_status(response.status) {
                let default_delay =
                    Duration::from_millis(backoff_ms.saturating_mul(u64::from(attempt + 1)));
                retry_delay_override = Some(
                    retry_after_delay(&response.headers)
                        .map_or(default_delay, |delay| delay.max(default_delay)),
                );
                log::warn!(
                    "Retrying after HTTP {} (attempt {}/{})",
                    response.status,
                    attempt + 1,
                    max_retries + 1
                );
                continue;
            }

            return Ok(response);
        }

        if attempt == max_retries {
            return Err(AppError::Http(last_error));
        }
    }

    Err(AppError::Http(last_error))
}

/// Stream an HTTP response, sending events as headers and body chunks arrive.
/// This keeps the UI responsive for large responses.
pub async fn send_request_stream(
    client: &reqwest::Client,
    request: HttpRequest,
    tx: tokio::sync::mpsc::UnboundedSender<HttpStreamEvent>,
) -> Result<(), AppError> {
    let method_str = request.method.to_string();

    let req_builder = build_request_builder(client, &request, &request.url, &request.url).await?;

    log::info!("Streaming {} request to: {}", method_str, request.url);

    let res = req_builder.send().await.map_err(|e| {
        let _ = tx.send(HttpStreamEvent::StreamError(e.to_string()));
        AppError::from(e)
    })?;

    let status = res.status().as_u16();
    let headers: Vec<(String, String)> = res
        .headers()
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap_or("").to_string()))
        .collect();

    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let binary = is_binary_content_type(&content_type);

    let _ = tx.send(HttpStreamEvent::HeadersReceived {
        status,
        headers,
        url: request.url.clone(),
        method: method_str.clone(),
    });

    let mut total_size: u64 = 0;
    let mut res = res;

    while let Some(chunk_result) = res.chunk().await.transpose() {
        match chunk_result {
            Ok(chunk) => {
                total_size += chunk.len() as u64;
                let event = if binary {
                    HttpStreamEvent::BodyChunkBinary(chunk.to_vec())
                } else {
                    HttpStreamEvent::BodyChunk(chunk.to_vec())
                };
                if tx.send(event).is_err() {
                    break;
                }
            }
            Err(e) => {
                let _ = tx.send(HttpStreamEvent::StreamError(e.to_string()));
                return Err(AppError::Http(e.to_string()));
            }
        }
    }

    let _ = tx.send(HttpStreamEvent::StreamComplete { total_size });

    Ok(())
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
