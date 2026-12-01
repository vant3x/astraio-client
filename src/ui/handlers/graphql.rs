use crate::cookie::CookieJar;
use crate::error::AppError;
use crate::http_client::client::{self, client_for_request, needs_custom_client};
use crate::http_client::request::HttpRequest;
use crate::protocols::graphql::{GraphQLError, GraphQLResponse};
use crate::protocols::graphql_schema::{self, GraphQLSchema};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::graphql_view;
use iced::Task;
use std::sync::Mutex;

pub fn handle_message(app: &mut AstraioApp, msg: graphql_view::Message) -> Task<Message> {
    match msg {
        graphql_view::Message::SendRequest | graphql_view::Message::IntrospectSchema => {
            let introspection = matches!(msg, graphql_view::Message::IntrospectSchema);
            if introspection {
                if app.graphql_view.schema_loading {
                    return Task::none();
                }
                app.graphql_view
                    .update(graphql_view::Message::IntrospectSchema);
            } else {
                app.graphql_view.update(graphql_view::Message::SetLoading);
            }
            let mut view = app.graphql_view.clone_for_send();
            if let Some(env) = &app.active_environment {
                view.apply_environment(env);
            }

            let request = if introspection {
                view.build_introspection_request()
            } else {
                match view.build_http_request() {
                    Ok(request) => request,
                    Err(error) => {
                        app.graphql_view
                            .update(graphql_view::Message::ResponseReceived(Err(error), false));
                        return Task::none();
                    }
                }
            };
            let client = if needs_custom_client(&request.config) {
                match client_for_request(&request.config, &mut app.custom_clients) {
                    Ok(client) => client,
                    Err(error) => {
                        let message = if introspection {
                            graphql_view::Message::SchemaReceived(Err(error), false)
                        } else {
                            graphql_view::Message::ResponseReceived(Err(error), false)
                        };
                        app.graphql_view.update(message);
                        return Task::none();
                    }
                }
            } else {
                app.http_client.clone()
            };

            let cookie_store = request.config.cookie_store;
            let cookies = app.cookie_jar.clone();
            let limit = app.global_config.max_body_size;

            Task::perform(
                async move {
                    if introspection {
                        let result = fetch_schema(&client, request, limit, &cookies).await;
                        graphql_view::Message::SchemaReceived(result, cookie_store)
                    } else {
                        let result = send_query(&client, request, limit, &cookies).await;
                        graphql_view::Message::ResponseReceived(result, cookie_store)
                    }
                },
                Message::GraphQLMsg,
            )
        }
        graphql_view::Message::SaveToHistory => {
            let secret_values: Vec<String> = app
                .active_environment
                .as_ref()
                .map(|env| {
                    env.variables
                        .iter()
                        .filter(|(key, value)| !value.is_empty() && env.secret_keys.contains(key))
                        .map(|(_, value)| value.clone())
                        .collect()
                })
                .unwrap_or_default();

            let view = &app.graphql_view;
            let url =
                crate::persistence::redact::redact_secret_values(&view.url_input, &secret_values);
            let query = view.query_input.text();
            let variables = view.variables_input.text();
            let operation_name = view.operation_name.clone();
            let status_code = view.status_code;
            let response_duration = view.response_duration;

            let graphql_request = crate::protocols::graphql::GraphQLRequest {
                query: query.clone(),
                variables: if variables.trim().is_empty() {
                    None
                } else {
                    crate::protocols::graphql::parse_variables(&variables).ok()
                },
                operation_name: if operation_name.trim().is_empty() {
                    None
                } else {
                    Some(operation_name.clone())
                },
            };

            let request_data = serde_json::to_string(&graphql_request).ok().map(|d| {
                crate::persistence::redact::redact_secret_values(
                    &crate::persistence::redact::redact_json(&d),
                    &secret_values,
                )
            });

            let response_data = view
                .last_response
                .as_ref()
                .and_then(|r| serde_json::to_string(r).ok())
                .map(|d| {
                    crate::persistence::redact::redact_secret_values(
                        &crate::persistence::redact::redact_json(&d),
                        &secret_values,
                    )
                });

            let result = crate::services::history_service::save_raw(
                &app.db_conn,
                "GRAPHQL",
                &url,
                status_code,
                response_duration.map(|d| d.as_millis() as u64),
                request_data.as_deref(),
                response_data.as_deref(),
            );

            match result {
                Ok(id) => {
                    app.graphql_view
                        .update(graphql_view::Message::SavedToHistory(Ok(())));
                    let _ = crate::services::history_service::trim(&app.db_conn, 500);
                    // Append new entry in-memory instead of reloading 200 rows
                    let new_entry = crate::persistence::database::RequestHistoryEntry {
                        id,
                        method: "GRAPHQL".to_string(),
                        url: url.clone(),
                        status: status_code,
                        duration_ms: response_duration.map(|d| d.as_millis() as u64),
                        timestamp: crate::utils::timestamp_seconds(),
                        request_data: request_data.clone(),
                        response_data: response_data.clone(),
                    };
                    app.history_view.push_entry(new_entry);
                }
                Err(e) => {
                    app.graphql_view
                        .update(graphql_view::Message::SavedToHistory(Err(e)));
                }
            }
            Task::none()
        }
        graphql_view::Message::SaveToCollection(collection_id, folder_id) => {
            let view = &app.graphql_view;
            let url = view.url_input.clone();
            let query = view.query_input.text();
            let variables = view.variables_input.text();
            let operation_name = view.operation_name.clone();
            let headers: Vec<(String, String)> = view
                .headers_editor
                .entries
                .iter()
                .filter(|h| !h.key.is_empty())
                // Auth secrets belong in the keyring via `auth_data`, never in
                // the plain headers column.
                .filter(|h| !crate::persistence::redact::is_sensitive_header_name(&h.key))
                .map(|h| (h.key.clone(), h.value.clone()))
                .collect();

            let graphql_body = serde_json::to_string(&crate::protocols::graphql::GraphQLRequest {
                query,
                variables: if variables.trim().is_empty() {
                    None
                } else {
                    crate::protocols::graphql::parse_variables(&variables).ok()
                },
                operation_name: if operation_name.trim().is_empty() {
                    None
                } else {
                    Some(operation_name)
                },
            })
            .ok();

            let auth_json = view.auth.to_safe_json().ok();

            let resolved_collection_id = if collection_id == 0 {
                match crate::services::collection_service::get_all_secure(
                    &app.db_conn,
                    &app.secret_store,
                ) {
                    Ok(cols) => {
                        if let Some(first) = cols.first() {
                            first.id
                        } else {
                            match crate::services::collection_service::create_and_refresh(
                                &app.db_conn,
                                "My Collection",
                            ) {
                                Ok(new_cols) => {
                                    if let Some(new_col) = new_cols.last() {
                                        app.collection_view.sync_collections(&new_cols);
                                        new_col.id
                                    } else {
                                        return Task::none();
                                    }
                                }
                                Err(e) => {
                                    log::error!("Failed to create collection: {e}");
                                    return Task::none();
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::error!("Failed to load collections: {e}");
                        return Task::none();
                    }
                }
            } else {
                collection_id
            };

            let result = crate::services::collection_service::save_request(
                &app.db_conn,
                &crate::persistence::database::SaveRequestParams {
                    collection_id: resolved_collection_id,
                    folder_id,
                    name: format!(
                        "GraphQL Request - {}",
                        url.chars().take(50).collect::<String>()
                    ),
                    method: "POST".to_string(),
                    url: url.clone(),
                    headers: headers.clone(),
                    body: graphql_body,
                    body_type: crate::persistence::database::CollectionBodyType::Graphql,
                    auth_type: crate::persistence::database::CollectionAuthType::None,
                    auth_data: auth_json,
                    params: Vec::new(),
                    config_json: None,
                    scripts: None,
                },
            );

            match result {
                Ok(saved) => {
                    if let Err(e) = app.secret_store.store_auth_secrets(
                        "auth",
                        &format!("req_{}", saved.id),
                        &view.auth,
                    ) {
                        log::warn!("Failed to store auth secrets for GraphQL request: {e}");
                    }
                    app.graphql_view
                        .update(graphql_view::Message::SavedToCollection(Ok(())));
                    let cols = crate::services::collection_service::get_all_secure(
                        &app.db_conn,
                        &app.secret_store,
                    )
                    .unwrap_or_default();
                    app.collection_view.sync_collections(&cols);
                }
                Err(e) => {
                    app.graphql_view
                        .update(graphql_view::Message::SavedToCollection(Err(e)));
                }
            }
            Task::none()
        }
        graphql_view::Message::ResponseReceived(_, true)
        | graphql_view::Message::SchemaReceived(_, true) => {
            app.persist_response_cookies();
            app.graphql_view.update(msg);
            Task::none()
        }
        graphql_view::Message::OAuth2StartAuth => {
            Task::perform(async {}, |()| Message::GraphQLOAuth2StartAuth)
        }
        graphql_view::Message::OAuth2RefreshToken => {
            Task::perform(async {}, |()| Message::GraphQLOAuth2RefreshToken)
        }
        graphql_view::Message::OAuth2StartDeviceAuth => {
            Task::perform(async {}, |()| Message::GraphQLOAuth2StartDeviceAuth)
        }
        graphql_view::Message::OAuth2AutoPollToggle(enabled) => {
            Task::perform(async move {}, move |()| {
                Message::GraphQLOAuth2AutoPollToggle(enabled)
            })
        }
        graphql_view::Message::StartSubscription => {
            app.graphql_view
                .update(graphql_view::Message::StartSubscription);

            if let Some(stop) = app.graphql_sub_stop.take() {
                let _ = stop.send(());
            }
            if let Some(prev) = app.graphql_sub_abort.take() {
                prev.abort();
            }

            let mut temp_view = app.graphql_view.clone_for_send();
            if let Some(env) = &app.active_environment {
                temp_view.apply_environment(env);
            }

            let graphql_request = match temp_view.build_request() {
                Ok(request) => request,
                Err(e) => {
                    app.graphql_view
                        .update(graphql_view::Message::SubscriptionError(e.to_string()));
                    return Task::none();
                }
            };
            let mut http_request = match temp_view.build_http_request() {
                Ok(request) => request,
                Err(e) => {
                    app.graphql_view
                        .update(graphql_view::Message::SubscriptionError(e.to_string()));
                    return Task::none();
                }
            };

            let ws_url = http_to_ws_url(&http_request.url);
            let manual_cookie = http_request
                .headers
                .iter()
                .any(|(key, _)| key.eq_ignore_ascii_case("cookie"));
            if http_request.config.cookie_store && !manual_cookie {
                if let Ok(jar) = app.cookie_jar.lock() {
                    if let Some(value) = jar.to_cookie_header(&ws_url) {
                        http_request.headers.push(("cookie".to_string(), value));
                    }
                } else {
                    log::error!("Failed to acquire cookie jar for GraphQL subscription");
                }
            }

            let mut headers: Vec<(String, String)> = http_request
                .headers
                .into_iter()
                .filter(|(key, _)| !is_websocket_reserved_header(key))
                .collect();
            if !http_request.config.user_agent.is_empty()
                && !headers
                    .iter()
                    .any(|(key, _)| key.eq_ignore_ascii_case("user-agent"))
            {
                headers.push((
                    "User-Agent".to_string(),
                    http_request.config.user_agent.clone(),
                ));
            }

            let subscription_id = format!(
                "sub_{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            );
            app.graphql_view.subscription_id = Some(subscription_id.clone());

            let ws_request = crate::protocols::websocket::WsRequest {
                url: ws_url,
                headers,
                subprotocol: Some("graphql-transport-ws".to_string()),
                config: subscription_ws_config(&http_request.config),
            };

            let (updates_tx, updates_rx) = tokio::sync::mpsc::channel(128);
            let (stop_tx, stop_rx) = tokio::sync::mpsc::unbounded_channel();
            let task = tokio::spawn(crate::protocols::graphql::run_subscription(
                ws_request,
                graphql_request,
                subscription_id,
                updates_tx,
                stop_rx,
            ));
            app.graphql_sub_abort = Some(task.abort_handle());
            app.graphql_sub_stop = Some(stop_tx);

            let stream = futures::stream::unfold(updates_rx, |mut rx| async move {
                rx.recv().await.map(|update| (update, rx))
            });
            Task::run(stream, |update| {
                use crate::protocols::graphql::SubscriptionUpdate;
                let msg = match update {
                    SubscriptionUpdate::Connected => graphql_view::Message::SubscriptionReady,
                    SubscriptionUpdate::Dropped(count) => {
                        graphql_view::Message::SubscriptionEventsDropped(count)
                    }
                    SubscriptionUpdate::Data(response) => {
                        graphql_view::Message::SubscriptionDataReceived(Ok(response))
                    }
                    SubscriptionUpdate::Error(error) => {
                        graphql_view::Message::SubscriptionError(error)
                    }
                    SubscriptionUpdate::Completed => {
                        graphql_view::Message::SubscriptionDisconnected(String::new())
                    }
                };
                Message::GraphQLMsg(msg)
            })
        }
        graphql_view::Message::StopSubscription => {
            // Ask the task to send `Complete` and close the socket gracefully;
            // do not abort it, or the close frame would be lost.
            if let Some(stop) = app.graphql_sub_stop.take() {
                let _ = stop.send(());
            }
            if let Some(sub_id) = &app.graphql_view.subscription_id {
                log::info!("Stopped subscription: {sub_id}");
            }
            app.graphql_view
                .update(graphql_view::Message::StopSubscription);
            Task::none()
        }
        graphql_view::Message::SchemaTypeSelected(_) => {
            app.graphql_view.update(msg);
            iced::widget::operation::snap_to(
                graphql_view::SCHEMA_DETAIL_SCROLL,
                iced::widget::scrollable::RelativeOffset::START,
            )
        }
        other => {
            app.graphql_view.update(other);
            Task::none()
        }
    }
}

async fn send_query(
    client: &reqwest::Client,
    request: HttpRequest,
    limit: usize,
    cookies: &Mutex<CookieJar>,
) -> Result<graphql_view::GraphQLHttpResponse, AppError> {
    let http = client::execute(client, request, limit, None, Some(cookies)).await?;
    let response =
        serde_json::from_str::<GraphQLResponse>(&http.body).unwrap_or_else(|_| GraphQLResponse {
            data: None,
            errors: vec![GraphQLError {
                message: format!(
                    "Failed to parse GraphQL response: {}",
                    http.body.chars().take(200).collect::<String>()
                ),
                locations: vec![],
                path: vec![],
                extensions: None,
            }],
        });
    Ok(graphql_view::GraphQLHttpResponse {
        response,
        status: http.status,
        headers: http.headers,
        duration: http.duration,
        size: http.size,
    })
}

async fn fetch_schema(
    client: &reqwest::Client,
    request: HttpRequest,
    limit: usize,
    cookies: &Mutex<CookieJar>,
) -> Result<GraphQLSchema, AppError> {
    let response = client::execute(client, request, limit, None, Some(cookies)).await?;
    let introspection: graphql_schema::IntrospectionResponse = serde_json::from_str(&response.body)
        .map_err(|error| {
            AppError::Parse(format!("Failed to parse introspection response: {error}"))
        })?;
    graphql_schema::parse_introspection_response(&introspection)
}

fn http_to_ws_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        url.to_string()
    }
}

fn is_websocket_reserved_header(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "host"
            | "connection"
            | "upgrade"
            | "content-length"
            | "content-type"
            | "transfer-encoding"
            | "accept-encoding"
            | "sec-websocket-key"
            | "sec-websocket-version"
            | "sec-websocket-protocol"
            | "sec-websocket-extensions"
    )
}

fn subscription_ws_config(
    config: &crate::http_client::config::RequestConfig,
) -> crate::protocols::websocket::WsConfig {
    let timeout_ms = u64::try_from(config.timeout.as_millis()).unwrap_or(10_000);
    crate::protocols::websocket::WsConfig {
        connect_timeout_ms: if timeout_ms == 0 { 10_000 } else { timeout_ms },
        ping_interval_ms: 30_000,
        tls: crate::protocols::websocket::WsTlsConfig {
            skip_verify: !config.tls.verify_ssl,
            ca_cert_pem: read_pem_file(config.tls.ca_cert_path.as_deref(), "CA certificate"),
            client_cert_pem: read_pem_file(
                config.tls.client_cert_path.as_deref(),
                "client certificate",
            ),
            client_key_pem: read_pem_file(config.tls.client_key_path.as_deref(), "client key"),
        },
    }
}

fn read_pem_file(path: Option<&str>, label: &str) -> Option<String> {
    let path = path.filter(|path| !path.is_empty())?;
    match std::fs::read_to_string(path) {
        Ok(contents) => Some(contents),
        Err(e) => {
            log::warn!("Failed to read {label} from {path}: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_client::config::RequestConfig;
    use crate::http_client::request::HttpMethod;
    use crate::persistence::database;
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use serde_json::json;

    fn incoming_cookie(headers: &HeaderMap) -> &str {
        headers
            .get(header::COOKIE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    async fn check_shared_cookie_session(cookie_store: bool) {
        let app = Router::new()
            .route("/login", post(|| async {
                (StatusCode::FOUND, [
                    (header::LOCATION, "/graphql/landing"),
                    (header::SET_COOKIE, "session=fixture; Path=/graphql"),
                ])
            }))
            .route("/graphql/landing", get(|headers: HeaderMap| async move {
                incoming_cookie(&headers).to_owned()
            }))
            .route("/query", post(|headers: HeaderMap| async move {
                // The cookie path excludes the entry point, but includes its redirect.
                assert!(incoming_cookie(&headers).is_empty());
                (StatusCode::TEMPORARY_REDIRECT, [
                    (header::LOCATION, "/graphql/query"),
                    (header::SET_COOKIE, "hop=redirected; Path=/graphql"),
                ])
            }))
            .route("/graphql/query", post(|headers: HeaderMap, Json(request): Json<crate::protocols::graphql::GraphQLRequest>| async move {
                assert!(request.query.contains("viewer"));
                let cookie = incoming_cookie(&headers);
                (
                    [(header::SET_COOKIE, "query=final")],
                    Json(json!({"data":{"viewer":{
                        "session":cookie.contains("session=\"fixture\""),
                        "hop":cookie.contains("hop=\"redirected\"")
                    }}})),
                )
            }))
            .route("/schema", post(|| async {
                (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, "/graphql/schema")])
            }))
            .route("/graphql/schema", post(|headers: HeaderMap| async move {
                let cookie = incoming_cookie(&headers);
                let authenticated = cookie.contains("session=\"fixture\"") && cookie.contains("query=\"final\"");
                let body = if authenticated {
                    json!({"data":{"__schema":{"queryType":{"name":"Query"},"types":[],"directives":[]}}})
                } else {
                    assert!(cookie.is_empty());
                    json!({"errors":[{"message":"Requires a session"}]})
                };
                ([(header::SET_COOKIE, "schema=final")], Json(body))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = RequestConfig {
            cookie_store,
            timeout: std::time::Duration::from_secs(3),
            ..Default::default()
        };
        let db = rusqlite::Connection::open_in_memory().unwrap();
        database::init_schema(&db).unwrap();
        let cookies = Mutex::new(CookieJar::new());
        if !cookie_store {
            let mut jar = cookies.lock().unwrap();
            // Disabling cookies must leave an existing session intact.
            jar.insert_from_set_cookie("session=previous; Path=/graphql", &base);
            database::save_cookies(&db, &jar).unwrap();
        }
        let client = client::client_builder().no_proxy().build().unwrap();
        let login = HttpRequest {
            method: HttpMethod::Post,
            url: format!("{base}/login"),
            headers: Vec::new(),
            body: None,
            config: config.clone(),
            multipart_fields: Vec::new(),
            auth: None,
        };
        let login = client::execute(&client, login, 1024, None, Some(&cookies))
            .await
            .unwrap();
        assert_eq!(login.status, 200);
        assert_eq!(login.redirect_chain, [format!("{base}/login")]);
        let expected = if cookie_store {
            "session=\"fixture\""
        } else {
            ""
        };
        assert_eq!(login.body, expected);

        let mut view = graphql_view::GraphQLView::default();
        view.url_input = format!("{base}/query");
        view.query_input = iced::widget::text_editor::Content::with_text("{ viewer { id } }");
        view.request_config = config;
        let request = view.build_http_request().unwrap();
        let response = send_query(&client, request, 1024, &cookies).await.unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(
            response.response.data.unwrap(),
            json!({"viewer":{"session":cookie_store,"hop":cookie_store}})
        );

        view.url_input = format!("{base}/schema");
        let result =
            fetch_schema(&client, view.build_introspection_request(), 1024, &cookies).await;
        if cookie_store {
            assert_eq!(result.unwrap().query_type.as_deref(), Some("Query"));
            database::save_cookies(&db, &cookies.lock().unwrap()).unwrap();
        } else {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("Requires a session"));
            assert_eq!(cookies.lock().unwrap().total_count(), 1);
            assert_eq!(
                cookies
                    .lock()
                    .unwrap()
                    .to_cookie_header(&format!("{base}/graphql/next"))
                    .as_deref(),
                Some("session=\"previous\"")
            );
        }
        let persisted = database::load_cookies(&db).unwrap();
        let at_graphql = persisted
            .to_cookie_header(&format!("{base}/graphql/next"))
            .unwrap();
        assert!(persisted
            .to_cookie_header(&format!("{base}/outside"))
            .is_none());
        if cookie_store {
            for expected in [
                "session=\"fixture\"",
                "hop=\"redirected\"",
                "query=\"final\"",
                "schema=\"final\"",
            ] {
                assert!(at_graphql.contains(expected), "missing cookie {expected}");
            }
        } else {
            assert_eq!(at_graphql, "session=\"previous\"");
        }
        server.abort();
    }

    #[tokio::test]
    async fn graphql_and_http_share_cookies_at_the_effective_redirect_path() {
        check_shared_cookie_session(true).await;
    }

    #[tokio::test]
    async fn disabled_auto_cookies_skip_sending_and_storing_across_http_and_graphql() {
        check_shared_cookie_session(false).await;
    }
}
