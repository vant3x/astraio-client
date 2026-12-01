use crate::error::AppError;
use crate::http_client::request::HttpRequest;
use crate::http_client::response::HttpResponse;
use crate::persistence::database::{self, RequestHistoryEntry, RequestHistorySummary};
use crate::persistence::redact;
use rusqlite::Connection;

#[allow(dead_code)]
pub fn save(
    conn: &Connection,
    request: &HttpRequest,
    response: &HttpResponse,
) -> Result<(), AppError> {
    let request_data = redact::redact_json(&serde_json::to_string(request)?);
    let response_data = redact::redact_json(&serde_json::to_string(response)?);
    database::save_request_history(
        conn,
        &response.method.to_string(),
        &redact::redact_url(&response.url),
        Some(response.status),
        Some(response.duration.as_millis() as u64),
        Some(&request_data),
        Some(&response_data),
    )?;
    Ok(())
}

pub fn http_response_data(response: &HttpResponse, secrets: &[String]) -> String {
    let limit = database::MAX_HISTORY_RESPONSE_BYTES;
    let safe_body = redact::redact_response_body(&response.body, &response.body_encoding, secrets);
    let truncated = safe_body.len() > limit;
    let body = if !truncated {
        safe_body
    } else if response.body_encoding == crate::http_client::response::BodyEncoding::Base64 {
        safe_body[..limit / 4 * 4].to_owned()
    } else {
        format!(
            "{}\n...[body truncated]",
            crate::utils::truncate_str(&safe_body, limit)
        )
    };
    let data = serde_json::json!({
        "url": &response.url,
        "method": &response.method,
        "status": response.status,
        "headers": &response.headers,
        "body_encoding": &response.body_encoding,
        "duration": response.duration.as_millis() as u64,
        "size": response.size,
        "redirect_chain": &response.redirect_chain,
        "truncated": response.truncated || truncated,
    });
    let redacted = redact::redact_secret_values(&redact::redact_json(&data.to_string()), secrets);
    // Redact metadata and the body independently so a match in base64 text
    // cannot corrupt the encoded representation of a binary response.
    let mut data: serde_json::Value = serde_json::from_str(&redacted).unwrap_or_default();
    data["body"] = serde_json::Value::String(body);
    data.to_string()
}

/// Writes one history row, redacting credentials from both payloads first.
///
/// This is the single choke point for history writes (HTTP, GraphQL,
/// WebSocket), so a secret can never reach SQLite, the FTS index, the HAR
/// exporter or the history UI.
pub fn save_raw(
    conn: &Connection,
    method: &str,
    url: &str,
    status: Option<u16>,
    duration_ms: Option<u64>,
    request_data: Option<&str>,
    response_data: Option<&str>,
) -> Result<i32, AppError> {
    let request_data = request_data.map(redact::redact_json);
    let response_data = response_data.map(redact::redact_json);
    Ok(database::save_request_history(
        conn,
        method,
        // Tokens in the query string (`?api_key=...`) would otherwise land
        // verbatim in the url column and the FTS index.
        &redact::redact_url(url),
        status,
        duration_ms,
        request_data.as_deref(),
        response_data.as_deref(),
    )?)
}

#[allow(dead_code)]
pub fn get_all(conn: &Connection, limit: usize) -> Result<Vec<RequestHistoryEntry>, AppError> {
    Ok(database::get_request_history(conn, limit)?)
}

pub fn get_by_id(conn: &Connection, id: i32) -> Result<Option<RequestHistoryEntry>, AppError> {
    Ok(database::get_request_history_entry_by_id(conn, id)?)
}

pub fn get_summaries(
    conn: &Connection,
    limit: usize,
) -> Result<Vec<RequestHistorySummary>, AppError> {
    Ok(database::get_request_history_summaries(conn, limit)?)
}

pub fn search(
    conn: &Connection,
    query: &str,
    method_filter: &str,
    limit: usize,
) -> Result<Vec<RequestHistoryEntry>, AppError> {
    Ok(database::search_request_history(
        conn,
        query,
        method_filter,
        limit,
    )?)
}

pub fn search_summaries(
    conn: &Connection,
    query: &str,
    method_filter: &str,
    limit: usize,
) -> Result<Vec<RequestHistorySummary>, AppError> {
    Ok(database::search_request_history_summaries(
        conn,
        query,
        method_filter,
        limit,
    )?)
}

pub fn clear(conn: &Connection) -> Result<(), AppError> {
    Ok(database::delete_request_history(conn)?)
}

pub fn delete_entry(conn: &Connection, id: i32) -> Result<(), AppError> {
    Ok(database::delete_request_history_by_id(conn, id)?)
}

pub fn trim(conn: &Connection, max_entries: usize) -> Result<(), AppError> {
    Ok(database::trim_request_history(conn, max_entries)?)
}

#[allow(dead_code)]
pub fn restore_request(entry: &RequestHistoryEntry) -> Option<HttpRequest> {
    entry
        .request_data
        .as_ref()
        .and_then(|data| serde_json::from_str(data).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_client::config::RequestConfig;
    use crate::http_client::request::HttpMethod;
    use std::time::Duration;

    fn setup_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS request_history (
                id INTEGER PRIMARY KEY,
                method TEXT NOT NULL,
                url TEXT NOT NULL,
                status INTEGER,
                duration_ms INTEGER,
                timestamp TEXT NOT NULL,
                request_data TEXT,
                response_data TEXT
            )",
            [],
        )
        .unwrap();
        conn
    }

    fn make_request(method: &str, url: &str) -> HttpRequest {
        HttpRequest {
            method: method.parse().unwrap(),
            url: url.to_string(),
            headers: vec![],
            body: None,
            config: RequestConfig::default(),
            multipart_fields: vec![],
            auth: None,
        }
    }

    fn make_response(method: &str, url: &str, status: u16) -> HttpResponse {
        use crate::http_client::response::BodyEncoding;
        HttpResponse {
            method: method.parse().unwrap(),
            url: url.to_string(),
            status,
            headers: vec![],
            body: "OK".to_string(),
            body_encoding: BodyEncoding::Text,
            duration: Duration::from_millis(100),
            size: 2,
            truncated: false,
            redirect_chain: vec![],
        }
    }

    #[test]
    fn save_and_get_request() {
        let conn = setup_test_db();
        let req = make_request("GET", "https://example.com");
        let resp = make_response("GET", "https://example.com", 200);

        save(&conn, &req, &resp).unwrap();

        let entries = get_all(&conn, 10).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].method, "GET");
        assert!(entries[0].request_data.is_some());
        assert!(entries[0].response_data.is_some());
    }

    #[test]
    fn restore_request_from_entry() {
        let conn = setup_test_db();
        let mut req = make_request("POST", "https://api.example.com");
        req.headers
            .push(("Content-Type".to_string(), "application/json".to_string()));
        req.body = Some(r#"{"key":"value"}"#.to_string());
        let resp = make_response("POST", "https://api.example.com", 201);

        save(&conn, &req, &resp).unwrap();

        let entries = get_all(&conn, 10).unwrap();
        let restored = restore_request(&entries[0]).unwrap();
        assert_eq!(restored.method, HttpMethod::Post);
        assert_eq!(restored.url, "https://api.example.com");
        assert_eq!(restored.headers.len(), 1);
        assert_eq!(restored.body, Some(r#"{"key":"value"}"#.to_string()));
    }

    #[test]
    fn clear_removes_all() {
        let conn = setup_test_db();
        let req = make_request("GET", "https://api.example.com");
        let resp = make_response("GET", "https://api.example.com", 200);
        save(&conn, &req, &resp).unwrap();

        clear(&conn).unwrap();
        let entries = get_all(&conn, 10).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn save_raw_redacts_credentials_and_restore_drops_them() {
        use crate::data::auth::Auth;
        let conn = setup_test_db();
        let mut req = make_request("GET", "https://api.example.com");
        req.headers
            .push(("Authorization".to_string(), "Bearer top-secret".to_string()));
        req.auth = Some(Auth::BearerToken("top-secret".to_string()));
        let request_data = serde_json::to_string(&req).unwrap();

        save_raw(
            &conn,
            "GET",
            "https://api.example.com",
            Some(200),
            Some(1),
            Some(&request_data),
            None,
        )
        .unwrap();

        let entries = get_all(&conn, 10).unwrap();
        let stored = entries[0].request_data.as_deref().unwrap();
        assert!(
            !stored.contains("top-secret"),
            "secret must not reach SQLite: {stored}"
        );
        assert!(stored.contains(crate::persistence::redact::REDACTED));

        // Restoring must not put the placeholder back into the request editor.
        let view =
            crate::services::request_restoration::build_view_from_history(&entries[0]).unwrap();
        assert!(view.headers_editor.entries.is_empty());
        assert!(matches!(view.auth, Auth::None));
    }

    #[test]
    fn save_raw_redacts_body_json_and_url_tokens() {
        let conn = setup_test_db();
        let body = serde_json::json!({
            "access_token": "eyJhbGciOi",
            "refresh_token": "rt_456",
            "user": "alice",
        })
        .to_string();
        let response_data = serde_json::json!({
            "url": "https://api.example.com/token?api_key=abc123",
            "body": body,
            "redirect_chain": ["https://api.example.com/start?token=zzz"],
        })
        .to_string();

        save_raw(
            &conn,
            "POST",
            "https://api.example.com/token?api_key=abc123",
            Some(200),
            Some(5),
            None,
            Some(&response_data),
        )
        .unwrap();

        let entries = get_all(&conn, 10).unwrap();
        let stored = entries[0].response_data.as_deref().unwrap();
        assert!(!stored.contains("eyJhbGciOi"), "{stored}");
        assert!(!stored.contains("rt_456"), "{stored}");
        assert!(!stored.contains("abc123"), "{stored}");
        assert!(!stored.contains("zzz"), "{stored}");
        assert!(stored.contains("alice"));
        assert!(!entries[0].url.contains("abc123"));
    }
}

#[cfg(test)]
mod http_history_tests {
    use super::*;
    use crate::http_client::{request::HttpMethod, response::BodyEncoding};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::time::Duration;

    #[test]
    fn binary_history_masks_echoed_credentials_without_corrupting_the_encoding() {
        let secret = "HISTORY-CREDENTIAL-FIXTURE";
        let response = HttpResponse {
            url: "https://example.test".into(),
            method: HttpMethod::Get,
            status: 200,
            headers: vec![("X-Echo".into(), secret.into())],
            body: STANDARD.encode([b"\xff".as_slice(), secret.as_bytes(), b"\xfe"].concat()),
            body_encoding: BodyEncoding::Base64,
            duration: Duration::ZERO,
            size: 26,
            truncated: false,
            redirect_chain: Vec::new(),
        };
        let json = http_response_data(&response, &[secret.into()]);
        assert!(!json.contains(secret));
        let payload: serde_json::Value = serde_json::from_str(&json).unwrap();
        let body = STANDARD.decode(payload["body"].as_str().unwrap()).unwrap();
        assert_eq!(body, b"\xff__redacted__\xfe");
    }

    #[test]
    fn history_redacts_before_truncating_at_a_utf8_boundary() {
        let secret = "HISTORY-CREDENTIAL-FIXTURE";
        let length = database::MAX_HISTORY_RESPONSE_BYTES;
        let body = "a".repeat(length - 6) + secret + " 🚀";
        let mut response = HttpResponse {
            url: "https://example.test".into(),
            method: HttpMethod::Get,
            status: 200,
            headers: Vec::new(),
            size: body.len() as u64,
            body,
            body_encoding: BodyEncoding::Text,
            duration: Duration::ZERO,
            truncated: false,
            redirect_chain: Vec::new(),
        };
        let json = http_response_data(&response, &[secret.into()]);
        assert!(!json.contains("HISTOR"));
        let payload: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(payload["truncated"], true);

        response.body = "a".repeat(length - 2) + "🚀";
        let payload: serde_json::Value =
            serde_json::from_str(&http_response_data(&response, &[])).unwrap();
        assert!(payload["body"]
            .as_str()
            .unwrap()
            .ends_with("\n...[body truncated]"));
    }
}
