use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLRequest {
    pub query: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variables: Option<serde_json::Value>,
    #[serde(rename = "operationName", skip_serializing_if = "Option::is_none")]
    pub operation_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLResponse {
    pub data: Option<serde_json::Value>,
    #[serde(default)]
    pub errors: Vec<GraphQLError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLError {
    pub message: String,
    #[serde(default)]
    pub locations: Vec<GraphQLLocation>,
    #[serde(default)]
    pub path: Vec<GraphQLPathSegment>,
    #[serde(default)]
    pub extensions: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLLocation {
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GraphQLPathSegment {
    String(String),
    Number(u32),
}

impl std::fmt::Display for GraphQLPathSegment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphQLPathSegment::String(s) => write!(f, "{s}"),
            GraphQLPathSegment::Number(n) => write!(f, "{n}"),
        }
    }
}

#[allow(dead_code)]
impl GraphQLRequest {
    pub fn new(query: &str) -> Self {
        Self {
            query: query.to_string(),
            variables: None,
            operation_name: None,
        }
    }

    pub fn with_variables(mut self, variables: serde_json::Value) -> Self {
        self.variables = Some(variables);
        self
    }

    pub fn with_operation_name(mut self, name: &str) -> Self {
        self.operation_name = Some(name.to_string());
        self
    }

    pub fn to_json(&self) -> Result<String, AppError> {
        serde_json::to_string_pretty(self).map_err(|e| AppError::Serialization(e.to_string()))
    }

    pub fn from_json(json: &str) -> Result<Self, AppError> {
        serde_json::from_str(json).map_err(|e| AppError::Validation(format!("Invalid JSON: {e}")))
    }
}

pub fn parse_variables(json_str: &str) -> Result<serde_json::Value, AppError> {
    if json_str.trim().is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_str(json_str)
        .map_err(|e| AppError::Validation(format!("Invalid variables JSON: {e}")))
}

pub fn validate_query(query: &str) -> Result<(), AppError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("Query cannot be empty".to_string()));
    }

    let has_operation = trimmed.starts_with("query ")
        || trimmed.starts_with("query{")
        || trimmed.starts_with("query(")
        || trimmed.starts_with("mutation ")
        || trimmed.starts_with("mutation{")
        || trimmed.starts_with("mutation(")
        || trimmed.starts_with("subscription ")
        || trimmed.starts_with("subscription{")
        || trimmed.starts_with("subscription(")
        || trimmed.starts_with("fragment ")
        || trimmed.starts_with('{');

    if !has_operation {
        return Err(AppError::Validation("Query must start with a valid operation: query, mutation, subscription, fragment, or shorthand { }".to_string()));
    }

    // Lightweight lexer for delimiter errors. This is intentionally not a
    // GraphQL grammar/parser; the server remains authoritative for semantics.
    let mut stack: Vec<(char, usize, usize)> = Vec::new();
    let mut chars = trimmed.char_indices().peekable();
    let (mut line, mut column) = (1usize, 1usize);
    while let Some((_, ch)) = chars.next() {
        if ch == '#' {
            for (_, rest) in chars.by_ref() {
                if rest == '\n' {
                    break;
                }
            }
            line += 1;
            column = 1;
            continue;
        }
        if ch == '"' {
            let triple = chars.peek().is_some_and(|(_, c)| *c == '"');
            if triple {
                chars.next();
                if chars.peek().is_some_and(|(_, c)| *c == '"') {
                    chars.next();
                }
                let mut closed = false;
                while let Some((_, c)) = chars.next() {
                    if c == '"'
                        && chars.next_if(|(_, next)| *next == '"').is_some()
                        && chars.next_if(|(_, next)| *next == '"').is_some()
                    {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(AppError::Validation(format!(
                        "Unterminated block string at line {line}, column {column}"
                    )));
                }
            } else {
                let mut escaped = false;
                let mut closed = false;
                for (_, c) in chars.by_ref() {
                    if c == '"' && !escaped {
                        closed = true;
                        break;
                    }
                    escaped = c == '\\' && !escaped;
                }
                if !closed {
                    return Err(AppError::Validation(format!(
                        "Unterminated string at line {line}, column {column}"
                    )));
                }
            }
            column += 1;
            continue;
        }
        if matches!(ch, '{' | '(' | '[') {
            stack.push((ch, line, column));
        } else if matches!(ch, '}' | ')' | ']') {
            let expected = match ch {
                '}' => '{',
                ')' => '(',
                ']' => '[',
                _ => unreachable!(),
            };
            match stack.pop() {
                Some((open, _, _)) if open == expected => {},
                Some((open, open_line, open_column)) => return Err(AppError::Validation(format!("Mismatched delimiter '{ch}' at line {line}, column {column}; '{open}' opened at line {open_line}, column {open_column}"))),
                None => return Err(AppError::Validation(format!("Unexpected '{ch}' at line {line}, column {column}"))),
            }
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    if let Some((open, open_line, open_column)) = stack.pop() {
        return Err(AppError::Validation(format!(
            "Unclosed '{open}' opened at line {open_line}, column {open_column}"
        )));
    }

    Ok(())
}

pub fn format_response(response: &GraphQLResponse) -> String {
    let mut parts = Vec::new();

    if let Some(data) = &response.data {
        let pretty = serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string());
        parts.push(pretty);
    }

    if !response.errors.is_empty() {
        let errors_str: Vec<String> = response
            .errors
            .iter()
            .enumerate()
            .map(|(i, err)| {
                let mut msg = format!("Error {}: {}", i + 1, err.message);
                if !err.locations.is_empty() {
                    let locs: Vec<String> = err
                        .locations
                        .iter()
                        .map(|l| format!("line {} col {}", l.line, l.column))
                        .collect();
                    let _ = write!(msg, " at {}", locs.join(", "));
                }
                if !err.path.is_empty() {
                    let path: String = err
                        .path
                        .iter()
                        .map(std::string::ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(".");
                    let _ = write!(msg, " (path: {path})");
                }
                msg
            })
            .collect();
        parts.push(errors_str.join("\n"));
    }

    if parts.is_empty() {
        "Empty response".to_string()
    } else {
        parts.join("\n\n")
    }
}

/// GraphQL WebSocket subscription protocol types (graphql-ws)
pub mod graphql_ws {
    #![allow(dead_code)]
    use serde::{Deserialize, Serialize};

    /// Client-to-server messages
    #[derive(Debug, Clone, Serialize)]
    #[serde(tag = "type")]
    pub enum ClientMessage {
        #[serde(rename = "ConnectionInit")]
        ConnectionInit { payload: Option<serde_json::Value> },
        #[serde(rename = "Subscribe")]
        Subscribe {
            id: String,
            payload: SubscribePayload,
        },
        #[serde(rename = "Complete")]
        Complete { id: String },
        #[serde(rename = "Ping")]
        Ping { payload: Option<serde_json::Value> },
        #[serde(rename = "Pong")]
        Pong { payload: Option<serde_json::Value> },
    }

    /// Server-to-client messages
    #[derive(Debug, Clone, Deserialize)]
    #[serde(tag = "type")]
    pub enum ServerMessage {
        #[serde(rename = "ConnectionAck")]
        ConnectionAck { payload: Option<serde_json::Value> },
        #[serde(rename = "Next")]
        Next { id: String, payload: NextPayload },
        #[serde(rename = "Error")]
        Error {
            id: String,
            payload: Vec<ErrorPayload>,
        },
        #[serde(rename = "Complete")]
        Complete { id: String },
        #[serde(rename = "Ping")]
        Ping { payload: Option<serde_json::Value> },
        #[serde(rename = "Pong")]
        Pong { payload: Option<serde_json::Value> },
        #[serde(rename = "ConnectionError")]
        ConnectionError { payload: ErrorPayload },
        #[serde(rename = "ServerInfo")]
        ServerInfo { payload: ServerInfoPayload },
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct SubscribePayload {
        pub query: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub variables: Option<serde_json::Value>,
        #[serde(rename = "operationName", skip_serializing_if = "Option::is_none")]
        pub operation_name: Option<String>,
    }

    #[derive(Debug, Clone, Deserialize)]
    pub struct NextPayload {
        #[serde(default)]
        pub data: Option<serde_json::Value>,
        #[serde(default)]
        pub errors: Vec<super::GraphQLError>,
    }

    impl NextPayload {
        pub fn into_response(self) -> super::GraphQLResponse {
            super::GraphQLResponse {
                data: self.data,
                errors: self.errors,
            }
        }
    }

    #[derive(Debug, Clone, Deserialize)]
    pub struct ErrorPayload {
        pub message: String,
        #[serde(default)]
        pub locations: Vec<serde_json::Value>,
        #[serde(default)]
        pub path: Vec<serde_json::Value>,
        #[serde(default)]
        pub extensions: Option<serde_json::Value>,
    }

    #[derive(Debug, Clone, Deserialize)]
    pub struct ServerInfoPayload {
        pub name: Option<String>,
        pub version: Option<String>,
    }
}

#[derive(Debug, Clone)]
pub enum SubscriptionUpdate {
    Connected,
    Dropped(u64),
    Data(GraphQLResponse),
    Error(String),
    Completed,
}

/// Drives a `graphql-transport-ws` subscription until the server completes it,
/// the connection drops or the UI asks to stop. Exactly one terminal update
/// (`Completed` or `Error`) is sent.
pub async fn run_subscription(
    request: crate::protocols::websocket::WsRequest,
    graphql_request: GraphQLRequest,
    subscription_id: String,
    updates: tokio::sync::mpsc::Sender<SubscriptionUpdate>,
    stop: tokio::sync::mpsc::UnboundedReceiver<()>,
) {
    let result =
        run_subscription_inner(request, graphql_request, &subscription_id, &updates, stop).await;

    let update = match result {
        Ok(()) => SubscriptionUpdate::Completed,
        Err(e) => SubscriptionUpdate::Error(e.to_string()),
    };
    let _ = updates.send(update).await;
}

async fn run_subscription_inner(
    request: crate::protocols::websocket::WsRequest,
    graphql_request: GraphQLRequest,
    subscription_id: &str,
    updates: &tokio::sync::mpsc::Sender<SubscriptionUpdate>,
    mut stop: tokio::sync::mpsc::UnboundedReceiver<()>,
) -> Result<(), AppError> {
    use crate::protocols::websocket::WsEvent;
    use graphql_ws::{ClientMessage, ServerMessage};

    let conn = tokio::select! {
        result = crate::protocols::websocket::connect_ws(&request) => result?,
        _ = stop.recv() => return Ok(()),
    };

    let crate::protocols::websocket::WsConnection {
        receiver,
        sender,
        shutdown_tx,
        ..
    } = conn;
    let mut receiver = receiver;

    let result = async {
        send_client_message(&sender, &ClientMessage::ConnectionInit { payload: None })?;

        let ack_deadline = tokio::time::sleep(std::time::Duration::from_secs(10));
        tokio::pin!(ack_deadline);

        loop {
            tokio::select! {
                _ = stop.recv() => {
                    let _ = sender.send_close("Subscription stopped");
                    return Ok(());
                }
                _ = &mut ack_deadline => {
                    return Err(AppError::WebSocket("Connection init timeout".to_string()));
                }
                event = receiver.recv() => {
                    match event {
                        Some(WsEvent::Dropped(count)) => { let _ = updates.send(SubscriptionUpdate::Dropped(count)).await; }
                        Some(WsEvent::Message(msg)) => {
                            match serde_json::from_str::<ServerMessage>(&msg.data) {
                                Ok(ServerMessage::ConnectionAck { .. }) => break,
                                Ok(ServerMessage::Ping { payload }) => {
                                    send_client_message(&sender, &ClientMessage::Pong { payload })?;
                                }
                                Ok(ServerMessage::ConnectionError { payload }) => {
                                    return Err(AppError::WebSocket(format!(
                                        "Connection error: {}",
                                        payload.message
                                    )));
                                }
                                Ok(ServerMessage::Error { payload, .. }) => {
                                    return Err(AppError::WebSocket(format!(
                                        "Connection error: {}",
                                        error_messages(&payload)
                                    )));
                                }
                                Ok(_) => {}
                                Err(e) => {
                                    log::debug!("Ignoring non-GraphQL WebSocket message: {e}");
                                }
                            }
                        }
                        Some(WsEvent::Disconnected(reason)) => {
                            return Err(AppError::WebSocket(reason));
                        }
                        None => {
                            return Err(AppError::WebSocket(
                                "Connection closed before ack".to_string(),
                            ));
                        }
                    }
                }
            }
        }

        send_client_message(
            &sender,
            &ClientMessage::Subscribe {
                id: subscription_id.to_string(),
                payload: graphql_ws::SubscribePayload {
                    query: graphql_request.query,
                    variables: graphql_request.variables,
                    operation_name: graphql_request.operation_name,
                },
            },
        )?;

        if updates.send(SubscriptionUpdate::Connected).await.is_err() {
            let _ = sender.send_close("UI closed");
            return Ok(());
        }

        loop {
            tokio::select! {
                _ = stop.recv() => {
                    let _ = send_client_message(
                        &sender,
                        &ClientMessage::Complete { id: subscription_id.to_string() },
                    );
                    let _ = sender.send_close("Subscription stopped");
                    return Ok(());
                }
                event = receiver.recv() => {
                    match event {
                        Some(WsEvent::Dropped(count)) => { let _ = updates.send(SubscriptionUpdate::Dropped(count)).await; }
                        Some(WsEvent::Message(msg)) => {
                            let server_msg = match serde_json::from_str::<ServerMessage>(&msg.data) {
                                Ok(server_msg) => server_msg,
                                Err(e) => {
                                    log::debug!("Ignoring non-GraphQL WebSocket message: {e}");
                                    continue;
                                }
                            };
                            match server_msg {
                                ServerMessage::Next { id, payload } if id == subscription_id => {
                                    if updates.send(SubscriptionUpdate::Data(payload.into_response())).await.is_err() {
                                        return Ok(());
                                    }
                                }
                                ServerMessage::Error { id, payload } if id == subscription_id => {
                                    return Err(AppError::WebSocket(format!(
                                        "Subscription error: {}",
                                        error_messages(&payload)
                                    )));
                                }
                                ServerMessage::Complete { id } if id == subscription_id => {
                                    return Ok(());
                                }
                                ServerMessage::Ping { payload } => {
                                    send_client_message(&sender, &ClientMessage::Pong { payload })?;
                                }
                                ServerMessage::ConnectionError { payload } => {
                                    return Err(AppError::WebSocket(format!(
                                        "Connection error: {}",
                                        payload.message
                                    )));
                                }
                                _ => {}
                            }
                        }
                        Some(WsEvent::Disconnected(reason)) => {
                            return Err(AppError::WebSocket(reason));
                        }
                        None => {
                            return Err(AppError::WebSocket("Connection closed".to_string()));
                        }
                    }
                }
            }
        }
    }
    .await;

    if let Some(tx) = shutdown_tx {
        let _ = tx.send(());
    }
    result
}

fn send_client_message(
    sender: &crate::protocols::websocket::WsSender,
    message: &graphql_ws::ClientMessage,
) -> Result<(), AppError> {
    let text = serde_json::to_string(message)
        .map_err(|e| AppError::WebSocket(format!("Failed to serialize GraphQL message: {e}")))?;
    sender.send(&text)
}

fn error_messages(payload: &[graphql_ws::ErrorPayload]) -> String {
    if payload.is_empty() {
        return "Unknown error".to_string();
    }
    payload
        .iter()
        .map(|error| error.message.clone())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphql_request_new() {
        let req = GraphQLRequest::new("{ users { id name } }");
        assert_eq!(req.query, "{ users { id name } }");
        assert!(req.variables.is_none());
        assert!(req.operation_name.is_none());
    }

    #[test]
    fn graphql_request_with_variables() {
        let vars = serde_json::json!({"id": 1});
        let req = GraphQLRequest::new("{ user(id: $id) { name } }").with_variables(vars.clone());
        assert_eq!(req.variables, Some(vars));
    }

    #[test]
    fn graphql_request_with_operation_name() {
        let req =
            GraphQLRequest::new("query GetUser { user { id } }").with_operation_name("GetUser");
        assert_eq!(req.operation_name, Some("GetUser".to_string()));
    }

    #[test]
    fn graphql_request_serialization() {
        let req = GraphQLRequest {
            query: "{ users { id } }".to_string(),
            variables: Some(serde_json::json!({"limit": 10})),
            operation_name: None,
        };
        let json = req.to_json().unwrap();
        assert!(json.contains("query"));
        assert!(json.contains("variables"));
        assert!(!json.contains("operationName"));
    }

    #[test]
    fn graphql_request_deserialization() {
        let json = r#"{
            "query": "{ users { id } }",
            "variables": {"limit": 10},
            "operationName": "GetUsers"
        }"#;
        let req: GraphQLRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.query, "{ users { id } }");
        assert_eq!(req.operation_name, Some("GetUsers".to_string()));
    }

    #[test]
    fn parse_variables_valid() {
        let vars = parse_variables(r#"{"key": "value"}"#).unwrap();
        assert_eq!(vars["key"], "value");
    }

    #[test]
    fn parse_variables_empty() {
        let vars = parse_variables("").unwrap();
        assert_eq!(vars, serde_json::Value::Null);
    }

    #[test]
    fn parse_variables_invalid() {
        let result = parse_variables("not json");
        assert!(result.is_err());
    }

    #[test]
    fn validate_query_empty() {
        assert!(validate_query("").is_err());
    }

    #[test]
    fn validate_query_shorthand() {
        assert!(validate_query("{ user { id } }").is_ok());
    }

    #[test]
    fn validate_query_with_operation() {
        assert!(validate_query("query GetUser { user { id } }").is_ok());
    }

    #[test]
    fn validate_query_mutation() {
        assert!(validate_query(
            "mutation CreateUser($name: String!) { createUser(name: $name) { id } }"
        )
        .is_ok());
    }

    #[test]
    fn validate_query_unbalanced_braces() {
        assert!(validate_query("{ user { id }").is_err());
    }

    #[test]
    fn graphql_response_with_data() {
        let json = r#"{"data": {"user": {"id": 1, "name": "John"}}}"#;
        let resp: GraphQLResponse = serde_json::from_str(json).unwrap();
        assert!(resp.data.is_some());
        assert!(resp.errors.is_empty());
    }

    #[test]
    fn graphql_response_with_errors() {
        let json = r#"{
            "data": null,
            "errors": [{
                "message": "Cannot query field 'invalid' on type 'User'",
                "locations": [{"line": 1, "column": 9}],
                "path": ["user", "invalid"]
            }]
        }"#;
        let resp: GraphQLResponse = serde_json::from_str(json).unwrap();
        assert!(resp.data.is_none());
        assert_eq!(resp.errors.len(), 1);
        assert_eq!(
            resp.errors[0].message,
            "Cannot query field 'invalid' on type 'User'"
        );
        assert_eq!(resp.errors[0].locations[0].line, 1);
        assert_eq!(resp.errors[0].path.len(), 2);
    }

    #[test]
    fn format_response_with_data() {
        let resp = GraphQLResponse {
            data: Some(serde_json::json!({"user": {"id": 1}})),
            errors: vec![],
        };
        let formatted = format_response(&resp);
        assert!(formatted.contains("user"));
        assert!(formatted.contains('1'));
    }

    #[test]
    fn format_response_with_errors() {
        let resp = GraphQLResponse {
            data: None,
            errors: vec![GraphQLError {
                message: "Field not found".to_string(),
                locations: vec![GraphQLLocation { line: 1, column: 5 }],
                path: vec![GraphQLPathSegment::String("user".to_string())],
                extensions: None,
            }],
        };
        let formatted = format_response(&resp);
        assert!(formatted.contains("Error 1: Field not found"));
        assert!(formatted.contains("line 1 col 5"));
        assert!(formatted.contains("path: user"));
    }

    #[test]
    fn format_response_empty() {
        let resp = GraphQLResponse {
            data: None,
            errors: vec![],
        };
        let formatted = format_response(&resp);
        assert_eq!(formatted, "Empty response");
    }

    #[test]
    fn graphql_path_segment_display() {
        assert_eq!(
            GraphQLPathSegment::String("users".to_string()).to_string(),
            "users"
        );
        assert_eq!(GraphQLPathSegment::Number(0).to_string(), "0");
    }

    #[test]
    fn graphql_ws_next_payload_converts_data_and_errors() {
        let payload: graphql_ws::NextPayload = serde_json::from_value(serde_json::json!({
            "data": null,
            "errors": [{"message": "Resolver failed"}]
        }))
        .unwrap();
        let response = payload.into_response();
        assert!(response.data.is_none());
        assert_eq!(response.errors.len(), 1);
        assert_eq!(response.errors[0].message, "Resolver failed");

        let payload: graphql_ws::NextPayload =
            serde_json::from_value(serde_json::json!({"data": {"count": 3}})).unwrap();
        let response = payload.into_response();
        assert_eq!(response.data.unwrap()["count"], 3);
        assert!(response.errors.is_empty());
    }

    #[test]
    fn graphql_ws_error_messages_are_joined() {
        let payload = vec![
            graphql_ws::ErrorPayload {
                message: "first".to_string(),
                locations: vec![],
                path: vec![],
                extensions: None,
            },
            graphql_ws::ErrorPayload {
                message: "second".to_string(),
                locations: vec![],
                path: vec![],
                extensions: None,
            },
        ];
        assert_eq!(error_messages(&payload), "first; second");
        assert_eq!(error_messages(&[]), "Unknown error");
    }

    #[allow(clippy::result_large_err)]
    #[tokio::test]
    async fn graphql_subscription_streams_next_and_completes() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_hdr_async(
                stream,
                |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
                 mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    if let Some(protocol) = request.headers().get("sec-websocket-protocol") {
                        response
                            .headers_mut()
                            .insert("sec-websocket-protocol", protocol.clone());
                    }
                    Ok(response)
                },
            )
            .await
            .unwrap();

            let init = ws.next().await.unwrap().unwrap();
            assert!(init.to_text().unwrap().contains("ConnectionInit"));

            ws.send(Message::Text(
                serde_json::json!({"type": "ConnectionAck"}).to_string(),
            ))
            .await
            .unwrap();

            let subscribe_msg = ws.next().await.unwrap().unwrap();
            let subscribe_text = subscribe_msg.to_text().unwrap();
            assert!(subscribe_text.contains("Subscribe"));
            assert!(subscribe_text.contains("sub_test"));

            ws.send(Message::Text(
                serde_json::json!({
                    "type": "Next",
                    "id": "sub_test",
                    "payload": {"data": {"count": 1}}
                })
                .to_string(),
            ))
            .await
            .unwrap();
            ws.send(Message::Text(
                serde_json::json!({
                    "type": "Ping",
                    "payload": {"sequence": 7}
                })
                .to_string(),
            ))
            .await
            .unwrap();

            let pong = ws.next().await.unwrap().unwrap();
            let pong_text = pong.to_text().unwrap();
            assert!(pong_text.contains("Pong"));
            assert!(pong_text.contains("\"sequence\":7"));

            ws.send(Message::Text(
                serde_json::json!({"type": "Complete", "id": "sub_test"}).to_string(),
            ))
            .await
            .unwrap();
        });

        let (updates_tx, mut updates_rx) = tokio::sync::mpsc::channel(128);
        let (stop_tx, stop_rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = tokio::spawn(run_subscription(
            crate::protocols::websocket::WsRequest {
                url: format!("ws://{addr}"),
                headers: Vec::new(),
                subprotocol: Some("graphql-transport-ws".to_string()),
                config: crate::protocols::websocket::WsConfig {
                    connect_timeout_ms: 5_000,
                    ping_interval_ms: 0,
                    tls: crate::protocols::websocket::WsTlsConfig::default(),
                },
            },
            GraphQLRequest::new("subscription { count }"),
            "sub_test".to_string(),
            updates_tx,
            stop_rx,
        ));

        let mut received = Vec::new();
        loop {
            match tokio::time::timeout(std::time::Duration::from_secs(5), updates_rx.recv()).await {
                Ok(Some(update)) => received.push(update),
                Ok(None) => break,
                Err(_) => panic!("timed out waiting for subscription updates"),
            }
        }

        assert!(
            matches!(received.first(), Some(SubscriptionUpdate::Connected)),
            "{received:?}"
        );
        match &received[1] {
            SubscriptionUpdate::Data(response) => {
                assert_eq!(response.data.as_ref().unwrap()["count"], 1);
                assert!(response.errors.is_empty());
            }
            other => panic!("expected data update, got {other:?}"),
        }
        assert!(matches!(
            received.last(),
            Some(SubscriptionUpdate::Completed)
        ));
        assert!(!received
            .iter()
            .any(|update| matches!(update, SubscriptionUpdate::Error(_))));

        drop(stop_tx);
        handle.await.unwrap();
        server.await.unwrap();
    }

    #[allow(clippy::result_large_err)]
    #[tokio::test]
    async fn graphql_subscription_stop_sends_complete() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_hdr_async(
                stream,
                |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
                 mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    if let Some(protocol) = request.headers().get("sec-websocket-protocol") {
                        response
                            .headers_mut()
                            .insert("sec-websocket-protocol", protocol.clone());
                    }
                    Ok(response)
                },
            )
            .await
            .unwrap();

            let init = ws.next().await.unwrap().unwrap();
            assert!(init.to_text().unwrap().contains("ConnectionInit"));
            ws.send(Message::Text(
                serde_json::json!({"type": "ConnectionAck"}).to_string(),
            ))
            .await
            .unwrap();
            let subscribe = ws.next().await.unwrap().unwrap();
            assert!(subscribe.to_text().unwrap().contains("Subscribe"));

            let complete = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
                .await
                .expect("client did not send Complete")
                .unwrap()
                .unwrap();
            let text = complete.to_text().unwrap();
            assert!(text.contains("Complete"));
            assert!(text.contains("sub_test"));
        });

        let (updates_tx, mut updates_rx) = tokio::sync::mpsc::channel(128);
        let (stop_tx, stop_rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = tokio::spawn(run_subscription(
            crate::protocols::websocket::WsRequest {
                url: format!("ws://{addr}"),
                headers: Vec::new(),
                subprotocol: Some("graphql-transport-ws".to_string()),
                config: crate::protocols::websocket::WsConfig {
                    connect_timeout_ms: 5_000,
                    ping_interval_ms: 0,
                    tls: crate::protocols::websocket::WsTlsConfig::default(),
                },
            },
            GraphQLRequest::new("subscription { count }"),
            "sub_test".to_string(),
            updates_tx,
            stop_rx,
        ));

        let connected = tokio::time::timeout(std::time::Duration::from_secs(5), updates_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(connected, SubscriptionUpdate::Connected));

        stop_tx.send(()).unwrap();

        let mut terminal = None;
        while let Some(update) = updates_rx.recv().await {
            if !matches!(
                update,
                SubscriptionUpdate::Connected | SubscriptionUpdate::Data(_)
            ) {
                terminal = Some(update);
                break;
            }
        }
        assert!(
            matches!(terminal, Some(SubscriptionUpdate::Completed)),
            "{terminal:?}"
        );

        handle.await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), server)
            .await
            .expect("server did not observe Complete")
            .unwrap();
    }
}
