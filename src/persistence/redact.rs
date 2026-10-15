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

/// Redacts credentials inside a serialized request/response.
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

fn redact_value(value: &mut Value) -> bool {
    let mut changed = false;
    match value {
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                let entry_changed = match lower.as_str() {
                    "auth" => redact_auth(entry),
                    "headers" if is_header_collection(entry) => redact_header_collection(entry),
                    _ if is_sensitive_header(&lower) && entry.is_string() => {
                        *entry = json!(REDACTED);
                        true
                    }
                    _ => redact_value(entry),
                };
                changed |= entry_changed;
            }
        }
        Value::Array(items) => {
            for item in items {
                changed |= redact_value(item);
            }
        }
        _ => {}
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
                    _ => redact_value(inner),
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
}
