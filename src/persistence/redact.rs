//! Redaction of credentials before they reach persistent storage.
//!
//! Request/response history is stored as JSON in SQLite and is also indexed by
//! FTS, exported to HAR and rendered in the UI. Anything written here is
//! therefore treated as public within the machine: secrets must be replaced by
//! [`REDACTED`] before they are handed to `save_raw`.

use serde_json::{json, Value};

/// Placeholder written in place of a secret value.
pub const REDACTED: &str = "__redacted__";

/// Returns true when `value` was replaced by [`REDACTED`].
pub fn is_redacted(value: &str) -> bool {
    value == REDACTED
}

/// An entire field can refer to a variable without storing its value.
pub fn variable_reference(value: &str) -> Option<&str> {
    value
        .strip_prefix("{{")
        .and_then(|value| value.strip_suffix("}}"))
        .filter(|name| !name.trim().is_empty() && !name.contains(['{', '}']))
}

pub fn credential_reference(value: &str) -> bool {
    variable_reference(value).is_some()
        || value.split_once(' ').is_some_and(|(scheme, value)| {
            (scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("basic"))
                && variable_reference(value).is_some()
        })
        || value
            .strip_prefix(crate::services::request_restoration::SECRET_FIELD_PREFIX)
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Header names whose value is a credential.
const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "apikey",
    "x-auth-token",
    "x-access-token",
    "x-csrf-token",
    "x-session-token",
    "private-key",
    "x-secret",
];

/// Fields of an OAuth2 config that carry secrets.
const SENSITIVE_OAUTH2_FIELDS: &[&str] = &[
    "access_token",
    "refresh_token",
    "id_token",
    "client_secret",
    "pkce_verifier",
    "device_code",
    "user_code",
    "authorization_code",
    "code",
    "code_verifier",
    "password",
    "secret",
    "token",
];

fn is_sensitive_header(name: &str) -> bool {
    SENSITIVE_HEADERS.contains(&name)
}

/// Public wrapper used by the HTTP redirect logic (to strip credential
/// headers on cross-origin redirects) and by collection persistence.
pub fn is_sensitive_header_name(name: &str) -> bool {
    is_sensitive_header(&name.to_ascii_lowercase())
}

/// Values that may be echoed by the server outside a credential header.
pub fn credential_header_values(name: &str, value: &str) -> Vec<String> {
    let mut values = vec![value.to_owned()];
    if name.eq_ignore_ascii_case("cookie") || name.eq_ignore_ascii_case("set-cookie") {
        let mut pairs = value.split(';');
        let pairs: Vec<_> = if name.eq_ignore_ascii_case("set-cookie") {
            pairs.next().into_iter().collect()
        } else {
            pairs.collect()
        };
        values.extend(pairs.into_iter().filter_map(|pair| {
            pair.trim()
                .split_once('=')
                .map(|(_, value)| value.trim_matches('"').to_owned())
        }));
    } else if name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("proxy-authorization")
    {
        if let Some((scheme, credential)) = value.split_once(' ') {
            if scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("basic") {
                values.push(credential.to_owned());
            }
        }
    }
    values
}

/// Object keys whose *string* value is treated as a credential wherever they
/// appear (any nesting depth). Covers response bodies such as
/// `{"access_token":"...","refresh_token":"..."}` and proxy config
/// (`config.proxy.auth.password`), which the auth-specific paths miss.
const GENERIC_SENSITIVE_KEYS: &[&str] = &[
    "password",
    "passwd",
    "pass",
    "secret",
    "client_secret",
    "token",
    "access_token",
    "refresh_token",
    "id_token",
    "api_key",
    "apikey",
    "auth_token",
    "session_token",
    "session_id",
    "sessionid",
    "bearer_token",
    "jwt",
    "sig",
    "signature",
    "private_key",
    "secret_key",
];

fn is_generic_sensitive_key(lower_name: &str) -> bool {
    if GENERIC_SENSITIVE_KEYS.contains(&lower_name) {
        return true;
    }
    // Conservative suffix patterns: `*_token`, `*_secret`, `*_password`,
    // `*_key`. Bare `key`/`code` are intentionally excluded (too generic).
    lower_name.ends_with("_token")
        || lower_name.ends_with("_secret")
        || lower_name.ends_with("_password")
        || lower_name.ends_with("_key")
        || lower_name.ends_with("_signature")
        || lower_name.ends_with("-signature")
}

/// Redacts credentials inside a serialized request/response.
///
/// Besides key-based redaction, string values that hold a serialized JSON
/// document themselves (`body` fields) are parsed and redacted recursively,
/// and `url`/`*_url` values plus `redirect_chain` entries go through
/// [`redact_url`] so query-string tokens never reach storage.
///
/// Falls back to the original text when it is not valid JSON, so history is
/// never dropped because of an unparsable payload.
pub fn redact_json(json: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<Value>(json) else {
        return json.to_string();
    };
    if redact_value(&mut value) {
        serde_json::to_string(&value).unwrap_or_else(|_| json.to_string())
    } else {
        json.to_string()
    }
}

/// Replaces known secret values wherever they appear.
///
/// Key-based redaction cannot catch a secret that was interpolated into a
/// plain-text/form body or a non-credential-named query parameter, so callers
/// that know the resolved secret values should also scrub them by value.
/// Values shorter than 3 bytes are skipped to avoid destroying unrelated text.
pub fn redact_secret_values(text: &str, values: &[String]) -> String {
    let mut out = text.to_string();
    for value in values {
        if value.len() < 3 {
            continue;
        }
        out = out.replace(value, REDACTED);

        // The same secret may be escaped by the JSON serializer or by URL
        // encoding before it reaches the history payload.
        if let Ok(json) = serde_json::to_string(value) {
            let escaped = &json[1..json.len() - 1];
            if escaped != value {
                out = out.replace(escaped, REDACTED);
            }
        }
        let url_encoded = urlencoding::encode(value);
        if url_encoded.as_ref() != value {
            out = out.replace(url_encoded.as_ref(), REDACTED);
        }
    }
    out
}

pub fn redact_response_body(
    body: &str,
    encoding: &crate::http_client::response::BodyEncoding,
    secrets: &[String],
) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if *encoding == crate::http_client::response::BodyEncoding::Text {
        return redact_secret_values(&redact_json(body), secrets);
    }
    if !secrets.iter().any(|secret| secret.len() >= 3) {
        return body.to_owned();
    }
    let Ok(mut bytes) = STANDARD.decode(body) else {
        return String::new();
    };
    for secret in secrets.iter().filter(|secret| secret.len() >= 3) {
        let secret = secret.as_bytes();
        let mut rest = bytes.as_slice();
        let mut result = Vec::new();
        while let Some(index) = rest.windows(secret.len()).position(|value| value == secret) {
            result.extend_from_slice(&rest[..index]);
            result.extend_from_slice(REDACTED.as_bytes());
            rest = &rest[index + secret.len()..];
        }
        if !result.is_empty() {
            result.extend_from_slice(rest);
            bytes = result;
        }
    }
    STANDARD.encode(bytes)
}

/// Redacts credentials embedded in a URL's query string.
///
/// Query parameters whose name looks like a credential (`token`, `api_key`,
/// `secret`, `password`, `sig`, ...) get their value replaced by
/// [`REDACTED`]; everything else is preserved so history and FTS stay useful.
pub fn redact_url(url: &str) -> String {
    redact_url_query(url, false)
}

pub fn redact_url_preserving_references(url: &str) -> String {
    redact_url_query(url, true)
}

fn redact_url_query(url: &str, preserve_references: bool) -> String {
    let url = redact_url_userinfo(url);
    let Some(q_pos) = url.find('?') else {
        return url;
    };
    let (base, query) = url.split_at(q_pos);
    let query = &query[1..]; // strip '?'
    let Some(hash_pos) = query.find('#') else {
        return format!("{base}?{}", redact_query(query, preserve_references));
    };
    let (query_part, fragment) = query.split_at(hash_pos);
    format!(
        "{base}?{}{fragment}",
        redact_query(query_part, preserve_references)
    )
}

fn redact_url_userinfo(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_string();
    };
    let authority_start = scheme_end + 3;
    let authority_end = url[authority_start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |offset| authority_start + offset);
    let authority = &url[authority_start..authority_end];
    let Some(at) = authority.rfind('@') else {
        return url.to_string();
    };

    format!(
        "{}{}{}",
        &url[..authority_start],
        REDACTED,
        &url[authority_start + at..]
    )
}

pub fn is_sensitive_query_name(name: &str) -> bool {
    let decoded = urlencoding::decode(name).unwrap_or_else(|_| name.into());
    is_generic_sensitive_key(&decoded.to_ascii_lowercase())
}

fn redact_query(query: &str, preserve_references: bool) -> String {
    query
        .split('&')
        .map(|pair| {
            let Some(eq) = pair.find('=') else {
                return pair.to_string();
            };
            let (name, value) = pair.split_at(eq);
            let value = &value[1..]; // strip '='
            let reference = preserve_references
                && urlencoding::decode(value).is_ok_and(|value| credential_reference(&value));
            if !reference
                && is_sensitive_query_name(name.trim_start_matches(';'))
                && !value.is_empty()
            {
                format!("{name}={REDACTED}")
            } else {
                pair.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Maximum nesting of JSON documents stored inside strings (e.g. a response
/// body that is itself a JSON document containing another stringified JSON
/// blob). Each level re-parses the payload, so the recursion is bounded to
/// keep redaction cost predictable on adversarial inputs.
const MAX_EMBEDDED_JSON_DEPTH: u8 = 4;

fn redact_value(value: &mut Value) -> bool {
    redact_value_inner(value, MAX_EMBEDDED_JSON_DEPTH)
}

fn redact_value_inner(value: &mut Value, embedded_depth: u8) -> bool {
    let mut changed = false;
    match value {
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                let entry_changed = match lower.as_str() {
                    "auth" => redact_auth(entry),
                    "headers" if is_header_collection(entry) => redact_header_collection(entry),
                    "url" => redact_url_string(entry),
                    "redirect_chain" | "redirect_chain_urls" => redact_url_list(entry),
                    _ if lower.ends_with("_url") => redact_url_string(entry),
                    _ if is_sensitive_header(&lower) && entry.is_string() => {
                        *entry = json!(REDACTED);
                        true
                    }
                    _ if is_generic_sensitive_key(&lower) && entry.is_string() => {
                        let s = entry.as_str().unwrap_or_default();
                        // Only redact non-empty strings so flags/ids stay intact.
                        if s.is_empty() {
                            false
                        } else {
                            *entry = json!(REDACTED);
                            true
                        }
                    }
                    _ => redact_embedded_json_or_recurse(entry, embedded_depth),
                };
                changed |= entry_changed;
            }
        }
        Value::Array(items) => {
            for item in items {
                changed |= redact_embedded_json_or_recurse(item, embedded_depth);
            }
        }
        _ => {}
    }
    changed
}

/// Strings holding a JSON document (`{"access_token":"..."}` in a `body`
/// field) are parsed and redacted recursively; anything else is skipped or
/// recursed into as usual.
fn redact_embedded_json_or_recurse(entry: &mut Value, embedded_depth: u8) -> bool {
    if let Value::String(s) = entry {
        if embedded_depth == 0 {
            return false;
        }
        if let Some(redacted) = redact_embedded_json(s, embedded_depth - 1) {
            *s = redacted;
            return true;
        }
        return false;
    }
    redact_value_inner(entry, embedded_depth)
}

fn redact_embedded_json(s: &str, embedded_depth: u8) -> Option<String> {
    let trimmed = s.trim_start();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }
    let mut value: Value = serde_json::from_str(s).ok()?;
    if !redact_value_inner(&mut value, embedded_depth) {
        return None;
    }
    serde_json::to_string(&value).ok()
}

fn redact_url_string(entry: &mut Value) -> bool {
    let Value::String(url) = entry else {
        return false;
    };
    let redacted = redact_url(url);
    if redacted == *url {
        false
    } else {
        *url = redacted;
        true
    }
}

fn redact_url_list(entry: &mut Value) -> bool {
    let Value::Array(items) = entry else {
        return false;
    };
    let mut changed = false;
    for item in items.iter_mut() {
        changed |= redact_url_string(item);
    }
    changed
}

/// `headers` may be a list of pairs (`[["authorization", "..."]]`) or a map.
fn is_header_collection(value: &Value) -> bool {
    match value {
        Value::Array(items) => {
            items.iter().all(|item| match item {
                Value::Array(pair) => pair.first().is_some_and(Value::is_string),
                Value::Object(_) => true,
                _ => false,
            }) && !items.is_empty()
        }
        Value::Object(_) => true,
        _ => false,
    }
}

fn redact_header_collection(value: &mut Value) -> bool {
    let mut changed = false;
    match value {
        Value::Array(pairs) => {
            for pair in pairs.iter_mut() {
                if let Value::Array(kv) = pair {
                    let sensitive = kv
                        .first()
                        .and_then(Value::as_str)
                        .is_some_and(|name| is_sensitive_header(&name.to_ascii_lowercase()));
                    if sensitive && kv.len() == 2 && kv[1].is_string() {
                        kv[1] = json!(REDACTED);
                        changed = true;
                    }
                }
            }
        }
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if is_sensitive_header(&key.to_ascii_lowercase()) && entry.is_string() {
                    *entry = json!(REDACTED);
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

/// `Auth` serializes as a serde externally tagged enum, e.g.
/// `{"BearerToken":"tok"}` or `{"Basic":{"user":"u","pass":"p"}}`.
fn redact_auth(value: &mut Value) -> bool {
    match value {
        Value::String(s) => {
            if s == "None" {
                false
            } else {
                *s = REDACTED.to_string();
                true
            }
        }
        Value::Object(map) => {
            let mut changed = false;
            for (variant, inner) in map.iter_mut() {
                changed |= match variant.as_str() {
                    "None" => false,
                    "BearerToken" => {
                        if inner.is_string() {
                            *inner = json!(REDACTED);
                            true
                        } else {
                            false
                        }
                    }
                    "Basic" | "Digest" => redact_fields(inner, &["pass", "password", "secret"]),
                    "ApiKey" => redact_fields(inner, &["value"]),
                    "OAuth2" => redact_fields(inner, SENSITIVE_OAUTH2_FIELDS),
                    // Unknown variant: proxy auth looks like
                    // `{"user":"u","password":"p"}`, so treat credential-ish
                    // keys generically instead of recursing blindly.
                    other => {
                        if is_generic_sensitive_key(&other.to_ascii_lowercase())
                            && inner.is_string()
                        {
                            *inner = json!(REDACTED);
                            true
                        } else {
                            redact_value(inner)
                        }
                    }
                };
            }
            changed
        }
        _ => false,
    }
}

fn redact_fields(value: &mut Value, fields: &[&str]) -> bool {
    let Value::Object(map) = value else {
        return false;
    };
    let mut changed = false;
    for field in fields {
        if let Some(entry) = map.get_mut(*field) {
            if entry.is_string() && entry.as_str().is_some_and(|s| !s.is_empty()) {
                *entry = json!(REDACTED);
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request_json(auth: &str, headers: &[(&str, &str)]) -> String {
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        // `auth` is given as JSON source so it lands as an object exactly like
        // `HttpRequest.auth` does; plain words such as `None` stay strings.
        let auth: Value =
            serde_json::from_str(auth).unwrap_or_else(|_| Value::String(auth.to_string()));
        serde_json::json!({
            "method": "GET",
            "url": "https://api.example.com/users",
            "headers": headers,
            "body": null,
            "auth": auth,
        })
        .to_string()
    }

    #[test]
    fn redacts_bearer_token() {
        let input = request_json(r#"{"BearerToken":"super-secret"}"#, &[]);
        let out = redact_json(&input);
        assert!(!out.contains("super-secret"));
        assert!(out.contains(REDACTED));
        assert!(out.contains("https://api.example.com/users"));
    }

    #[test]
    fn redacts_basic_password_but_keeps_user() {
        let input = request_json(r#"{"Basic":{"user":"alice","pass":"hunter2"}}"#, &[]);
        let out = redact_json(&input);
        assert!(!out.contains("hunter2"));
        assert!(out.contains("alice"));
    }

    #[test]
    fn redacts_api_key_value_but_keeps_key_name() {
        let input = request_json(
            r#"{"ApiKey":{"key":"X-API-Key","value":"abc123","location":"Header"}}"#,
            &[],
        );
        let out = redact_json(&input);
        assert!(!out.contains("abc123"));
        assert!(out.contains("X-API-Key"));
    }

    #[test]
    fn redacts_sensitive_headers_and_keeps_the_rest() {
        let input = request_json(
            "None",
            &[
                ("Authorization", "Bearer abc"),
                ("X-Api-Key", "xyz"),
                ("Content-Type", "application/json"),
            ],
        );
        let out = redact_json(&input);
        assert!(!out.contains("Bearer abc"));
        assert!(!out.contains("xyz"));
        assert!(out.contains("application/json"));
    }

    #[test]
    fn redacts_set_cookie_in_response_headers() {
        let input = serde_json::json!({
            "status": 200,
            "headers": [["set-cookie", "session=deadbeef"], ["content-type", "application/json"]],
        })
        .to_string();
        let out = redact_json(&input);
        assert!(!out.contains("deadbeef"));
        assert!(out.contains("application/json"));
    }

    #[test]
    fn keeps_oauth2_config_shape_but_strips_tokens() {
        let input = request_json(
            r#"{"OAuth2":{"client_id":"app","client_secret":"shh","access_token":"at","token_url":"https://idp/token"}}"#,
            &[],
        );
        let out = redact_json(&input);
        assert!(!out.contains("shh"));
        assert!(!out.contains("\"at\""));
        assert!(out.contains("app"));
        assert!(out.contains("https://idp/token"));
    }

    #[test]
    fn leaves_invalid_json_untouched() {
        assert_eq!(redact_json("not json"), "not json");
    }

    #[test]
    fn is_idempotent() {
        let input = request_json(r#"{"BearerToken":"super-secret"}"#, &[]);
        let once = redact_json(&input);
        let twice = redact_json(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn redacts_token_query_params_in_urls() {
        let out = redact_url("https://api.example.com/v1/data?api_key=abc123&page=2&token=zzz");
        assert!(!out.contains("abc123"));
        assert!(!out.contains("zzz"));
        assert!(out.contains("page=2"));
        assert!(out.contains("https://api.example.com/v1/data"));
        assert!(out.contains(REDACTED));
    }

    #[test]
    fn redacts_signature_query_params() {
        let out = redact_url("https://cdn.example.com/file?X-Amz-Signature=deadbeef&sig=cafe");
        assert!(!out.contains("deadbeef"));
        assert!(!out.contains("cafe"));
    }

    #[test]
    fn redact_url_preserves_fragment_and_plain_urls() {
        assert_eq!(
            redact_url("https://example.com/path"),
            "https://example.com/path"
        );
        let out = redact_url("https://example.com/?secret=s3cr3t#section");
        assert!(!out.contains("s3cr3t"));
        assert!(out.contains("#section"));
    }

    #[test]
    fn redacts_userinfo_credentials_in_urls() {
        let out = redact_url("https://alice:secret@example.com/path?token=abc#section");
        assert!(!out.contains("alice"));
        assert!(!out.contains("secret"));
        assert!(!out.contains("abc"));
        assert!(out.contains("__redacted__@example.com/path"));
        assert!(out.contains("#section"));
    }

    #[test]
    fn redact_url_is_idempotent() {
        let once = redact_url("https://api.example.com/?access_token=tok123");
        let twice = redact_url(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn redacts_tokens_in_response_bodies() {
        let input = serde_json::json!({
            "access_token": "eyJhbGciOi",
            "refresh_token": "rt_456",
            "token_type": "Bearer",
            "expires_in": 3600,
            "user": { "name": "alice", "password": "hunter2" },
        })
        .to_string();
        let out = redact_json(&input);
        assert!(!out.contains("eyJhbGciOi"));
        assert!(!out.contains("rt_456"));
        assert!(!out.contains("hunter2"));
        assert!(out.contains("alice"));
        assert!(out.contains("Bearer")); // token_type value kept
        assert!(out.contains("3600")); // numeric value kept
    }

    #[test]
    fn redacts_tokens_inside_serialized_body_strings() {
        let body = serde_json::json!({
            "access_token": "eyJhbGciOi",
            "user": "alice",
            "nested": "{\"refresh_token\":\"rt_456\"}",
        })
        .to_string();
        let input = serde_json::json!({ "status": 200, "body": body }).to_string();
        let out = redact_json(&input);
        assert!(!out.contains("eyJhbGciOi"), "{out}");
        assert!(!out.contains("rt_456"), "{out}");
        assert!(out.contains("alice"));
    }

    #[test]
    fn redacts_url_and_redirect_chain_fields() {
        let input = serde_json::json!({
            "url": "https://api.example.com/v1/data?api_key=abc123&page=2",
            "redirect_chain": [
                "https://api.example.com/login?token=zzz",
                "https://api.example.com/plain",
            ],
        })
        .to_string();
        let out = redact_json(&input);
        assert!(!out.contains("abc123"), "{out}");
        assert!(!out.contains("zzz"), "{out}");
        assert!(out.contains("page=2"));
        assert!(out.contains("https://api.example.com/plain"));
    }

    #[test]
    fn keeps_non_json_string_bodies_untouched() {
        let input = serde_json::json!({ "body": "hello=world&page=1" }).to_string();
        assert_eq!(redact_json(&input), input);
    }

    #[test]
    fn redaction_is_idempotent_with_embedded_json() {
        let body = serde_json::json!({
            "password": "hunter2",
            "url": "https://api.example.com/?secret=xyz",
        })
        .to_string();
        let input = serde_json::json!({ "body": body }).to_string();
        let once = redact_json(&input);
        let twice = redact_json(&once);
        assert_eq!(once, twice);
        assert!(!once.contains("hunter2"));
        assert!(!once.contains("xyz"));
    }

    #[test]
    fn redacts_proxy_password_in_config() {
        let input = serde_json::json!({
            "config": {
                "proxy": {
                    "enabled": true,
                    "url": "http://proxy:8080",
                    "auth": { "user": "bob", "password": "proxypass" },
                },
            },
        })
        .to_string();
        let out = redact_json(&input);
        assert!(!out.contains("proxypass"));
        assert!(out.contains("bob"));
        assert!(out.contains("http://proxy:8080"));
    }

    #[test]
    fn keeps_generic_keys_like_country_code_and_keyboard() {
        let input = serde_json::json!({
            "country_code": "ES",
            "error_code": 500,
            "keyboard": "es",
        })
        .to_string();
        let out = redact_json(&input);
        assert!(out.contains("ES"));
        assert!(out.contains("500"));
        assert!(out.contains("es"));
    }

    #[test]
    fn is_sensitive_header_name_matches_known_credentials() {
        assert!(is_sensitive_header_name("Authorization"));
        assert!(is_sensitive_header_name("x-api-key"));
        assert!(is_sensitive_header_name("COOKIE"));
        assert!(!is_sensitive_header_name("content-type"));
        assert!(!is_sensitive_header_name("accept"));
    }

    #[test]
    fn redacts_known_secret_values_in_non_json_bodies() {
        let secret = "s3cr3t-value".to_string();
        let input = "user=bob&password=s3cr3t-value&note=hello";
        let out = redact_secret_values(input, std::slice::from_ref(&secret));
        assert!(!out.contains(&secret));
        assert!(out.contains(REDACTED));
        assert!(out.contains("user=bob"));
    }

    #[test]
    fn redacts_json_escaped_secret_values() {
        let secret = "p@ss\"word\\with\\slashes".to_string();
        let input = serde_json::json!({ "note": secret.clone() }).to_string();
        assert!(input.contains("p@ss\\\"word"));
        let out = redact_secret_values(&input, std::slice::from_ref(&secret));
        assert!(!out.contains("p@ss"));
        assert!(out.contains(REDACTED));
    }

    #[test]
    fn redacts_url_encoded_secret_values() {
        let secret = "a b/c".to_string();
        let input = "token=a%20b%2Fc";
        let out = redact_secret_values(input, std::slice::from_ref(&secret));
        assert_eq!(out, "token=__redacted__");
    }
}
