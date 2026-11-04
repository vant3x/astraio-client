use super::http_request::{client_for_request, needs_custom_client};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::graphql_view;
use iced::Task;

pub fn handle_message(app: &mut AstraioApp, msg: graphql_view::Message) -> Task<Message> {
    match msg {
        graphql_view::Message::SendRequest => {
            let mut temp_view = app.graphql_view.clone_for_send();

            // Apply collection variables if available
            if let Some(env) = &app.active_environment {
                temp_view.apply_environment(env);
            }

            match temp_view.build_request() {
                Ok(_graphql_request) => {
                    let mut http_request = match temp_view.build_http_request() {
                        Ok(r) => r,
                        Err(e) => {
                            app.graphql_view
                                .update(graphql_view::Message::ResponseReceived(Err(e)));
                            return Task::none();
                        }
                    };
                    app.graphql_view.update(graphql_view::Message::SetLoading);

                    if http_request.config.cookie_store {
                        if let Ok(jar) = app.cookie_jar.lock() {
                            if let Some(cookie_header) = jar.to_cookie_header(&http_request.url) {
                                http_request
                                    .headers
                                    .retain(|(k, _)| !k.eq_ignore_ascii_case("cookie"));
                                http_request
                                    .headers
                                    .push(("cookie".to_string(), cookie_header));
                            }
                        } else {
                            log::error!(
                                "Failed to acquire cookie_jar lock for GraphQL cookie injection"
                            );
                        }
                    }

                    let http_client = if needs_custom_client(&http_request.config) {
                        client_for_request(
                            &http_request.config,
                            &mut app.custom_clients,
                            &app.http_client,
                        )
                    } else {
                        std::sync::Arc::clone(&app.http_client)
                    };

                    let request_url = http_request.url.clone();

                    Task::perform(
                        async move {
                            let response = crate::http_client::client::send_request(
                                &http_client,
                                http_request,
                            )
                            .await;

                            match response {
                                Ok(http_response) => {
                                    let graphql_response: crate::protocols::graphql::GraphQLResponse =
                                        serde_json::from_str(&http_response.body)
                                            .unwrap_or_else(|_| crate::protocols::graphql::GraphQLResponse {
                                                data: None,
                                                errors: vec![crate::protocols::graphql::GraphQLError {
                                                    message: format!(
                                                        "Failed to parse GraphQL response: {}",
                                                        http_response.body.chars().take(200).collect::<String>()
                                                    ),
                                                    locations: vec![],
                                                    path: vec![],
                                                    extensions: None,
                                                }],
                                            });

                                    Ok((
                                        graphql_response,
                                        http_response.status,
                                        http_response.headers,
                                        http_response.duration,
                                        http_response.size,
                                        request_url,
                                    ))
                                }
                                Err(e) => Err(e),
                            }
                        },
                        move |result| {
                            Message::GraphQLMsg(graphql_view::Message::ResponseReceived(result))
                        },
                    )
                }
                Err(e) => {
                    app.graphql_view
                        .update(graphql_view::Message::ResponseReceived(Err(e)));
                    Task::none()
                }
            }
        }
        graphql_view::Message::IntrospectSchema => {
            let mut temp_view = app.graphql_view.clone_for_send();
            if let Some(env) = &app.active_environment {
                temp_view.apply_environment(env);
            }
            let http_request = temp_view.build_introspection_request();

            let http_client = if needs_custom_client(&http_request.config) {
                client_for_request(
                    &http_request.config,
                    &mut app.custom_clients,
                    &app.http_client,
                )
            } else {
                std::sync::Arc::clone(&app.http_client)
            };

            Task::perform(
                async move {
                    let response =
                        crate::http_client::client::send_request(&http_client, http_request)
                            .await?;

                    let introspection: crate::protocols::graphql_schema::IntrospectionResponse =
                        serde_json::from_str(&response.body).map_err(|e| {
                            crate::error::AppError::Parse(format!(
                                "Failed to parse introspection response: {e}"
                            ))
                        })?;

                    crate::protocols::graphql_schema::parse_introspection_response(&introspection)
                },
                move |result| Message::GraphQLMsg(graphql_view::Message::SchemaReceived(result)),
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
        graphql_view::Message::ResponseReceived(Ok(_)) => {
            if let graphql_view::Message::ResponseReceived(Ok((
                _,
                _,
                ref headers,
                _,
                _,
                ref request_url,
            ))) = msg
            {
                let mut captured_cookies = false;
                if let Ok(mut jar) = app.cookie_jar.lock() {
                    for (key, value) in headers {
                        if key.eq_ignore_ascii_case("set-cookie") {
                            jar.insert_from_set_cookie(value, request_url);
                            captured_cookies = true;
                        }
                    }
                    if captured_cookies {
                        if let Err(e) =
                            crate::persistence::database::save_cookies(&app.db_conn, &jar)
                        {
                            log::warn!("Failed to persist GraphQL cookies: {e}");
                        }
                    }
                } else {
                    log::error!("Failed to acquire cookie_jar lock for GraphQL Set-Cookie capture");
                }
                if captured_cookies {
                    app.sync_cookie_data_to_tabs();
                }
            }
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

            if http_request.config.cookie_store {
                if let Ok(jar) = app.cookie_jar.lock() {
                    if let Some(cookie_header) = jar.to_cookie_header(&http_request.url) {
                        http_request
                            .headers
                            .retain(|(k, _)| !k.eq_ignore_ascii_case("cookie"));
                        http_request
                            .headers
                            .push(("cookie".to_string(), cookie_header));
                    }
                } else {
                    log::error!(
                        "Failed to acquire cookie_jar lock for GraphQL subscription cookie injection"
                    );
                }
            }

            let ws_url = http_to_ws_url(&http_request.url);
            let mut headers: Vec<(String, String)> = http_request
                .headers
                .into_iter()
                .filter(|(key, _)| !is_websocket_reserved_header(key))
                .collect();
            if !headers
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

            let (updates_tx, updates_rx) = tokio::sync::mpsc::unbounded_channel();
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
        other => {
            app.graphql_view.update(other);
            Task::none()
        }
    }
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
