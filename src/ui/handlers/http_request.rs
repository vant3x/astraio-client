use crate::http_client::client::{self, client_for_request, needs_custom_client};
use crate::persistence::redact::redact_secret_values;
use crate::protocols::script_engine::ScriptOutput;
use crate::services::request_execution::{self, RunVariables};
use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::http_request_view;
use iced::Task;
use std::sync::{Arc, Mutex};

fn report_script(
    output: &mut http_request_view::ScriptOutput,
    report: Result<ScriptOutput, crate::error::AppError>,
    secrets: &[String],
    pre: bool,
) {
    let (logs, errors) = if pre {
        (&mut output.pre_logs, &mut output.pre_errors)
    } else {
        (&mut output.post_logs, &mut output.post_errors)
    };
    let scrub = |text: &str| redact_secret_values(text, secrets);
    match report {
        Ok(report) => {
            logs.extend(report.logs.iter().map(|line| scrub(line)));
            errors.extend(report.errors.iter().map(|line| scrub(line)));
            output.extracted_vars = report
                .variables
                .into_iter()
                .map(|(key, value)| (key, scrub(&value)))
                .collect();
            output
                .test_results
                .extend(report.test_results.into_iter().map(|test| {
                    http_request_view::TestResult {
                        name: scrub(&test.name),
                        passed: test.passed,
                        message: test.message.as_deref().map(scrub),
                    }
                }));
        }
        Err(error) => errors.push(scrub(&error.to_string())),
    }
}

pub fn handle_http_request_msg(
    app: &mut AstraioApp,
    index: usize,
    msg: http_request_view::Message,
) -> Task<Message> {
    // Central index guard: tab indices are captured by menus, keyboard
    // shortcuts and in-flight tasks, so they can be stale by the time the
    // message arrives.
    if index >= app.request_tabs.len() {
        log::debug!("Dropping request-view message for out-of-range tab {index}");
        return Task::none();
    }

    if matches!(msg, http_request_view::Message::ExplainWithAi) {
        return super::ai::explain_http_response(app, index);
    }

    // Handle SessionLoad separately to avoid borrow conflicts with app.sync_cookie_data_to_tabs
    if let http_request_view::Message::SessionLoad(session_id) = &msg {
        let session_data = app
            .request_tabs
            .get(index)
            .and_then(|v| v.sessions.iter().find(|s| s.id == *session_id))
            .map(|s| {
                (
                    s.cookies_json.clone(),
                    s.headers_json.clone(),
                    s.auth_json.clone(),
                )
            });

        if let Some((cookies_json, headers_json, auth_json)) = session_data {
            // Load cookies into jar (app-level)
            if let Ok(jar) = crate::cookie::CookieJar::from_json(&cookies_json) {
                {
                    if let Ok(mut app_jar) = app.cookie_jar.lock() {
                        *app_jar = jar;
                    } else {
                        log::error!("Failed to acquire cookie_jar lock for session load");
                    }
                }
                if let Ok(jar) = app.cookie_jar.lock() {
                    if let Err(e) = crate::persistence::database::save_cookies(&app.db_conn, &jar) {
                        log::warn!("Failed to persist loaded cookies: {e}");
                    }
                }
                app.sync_cookie_data_to_tabs();
            }

            // Re-acquire view to load headers/auth
            if let Some(view) = app.request_tabs.get_mut(index) {
                if let Ok(headers) = serde_json::from_str::<Vec<serde_json::Value>>(&headers_json) {
                    view.headers_editor.entries.clear();
                    for (i, h) in headers.iter().enumerate() {
                        view.headers_editor.entries.push(
                            crate::ui::components::key_value_editor::KeyValueEntry {
                                id: i,
                                key: h["key"].as_str().unwrap_or("").to_string(),
                                value: h["value"].as_str().unwrap_or("").to_string(),
                                secret: h["secret"].as_bool().unwrap_or(false),
                            },
                        );
                    }
                }
                if let Some(auth_json) = &auth_json {
                    if let Ok(mut auth) = serde_json::from_str::<crate::data::auth::Auth>(auth_json)
                    {
                        // auth_json is stripped; pull secrets from the keyring.
                        if let Err(e) = app.secret_store.restore_auth_secrets(
                            "auth",
                            &format!("sess_{}", session_id),
                            &mut auth,
                        ) {
                            log::warn!("Failed to restore session auth secrets: {e}");
                        }
                        view.auth = auth;
                    }
                }
                view.selected_session = Some(session_id.clone());
            }
        }
        return Task::none();
    }

    let view = match app.request_tabs.get_mut(index) {
        Some(v) => v,
        None => return Task::none(),
    };

    match msg {
        http_request_view::Message::PreRequestScriptCompleted(prepared) => {
            view.prepared_pre_request = Some(*prepared);
            handle_http_request_msg(app, index, http_request_view::Message::SendRequest)
        }
        http_request_view::Message::SendRequest => {
            let prepared = if let Some(prepared) = view.prepared_pre_request.take() {
                prepared
            } else {
                if let Some(handle) = view.abort_handle.take() {
                    handle.abort();
                }
                if let Some(handle) = view.stream_abort_handle.take() {
                    handle.abort();
                }
                app.http_stream.receivers.remove(&index);
                let operation_id = app.http_stream.next_stream_id();
                view.operation_id = Some(operation_id);
                view.pending_cookies = false;
                view.update(http_request_view::Message::SetIdle);

                let collection_id = if let Some(id) = view.collection_request_id {
                    crate::persistence::database::get_collection_request_by_id(&app.db_conn, id)
                        .ok()
                        .flatten()
                        .map(|request| request.collection_id)
                } else {
                    use crate::ui::views::collection_view::TreeItemId;
                    match app.collection_view.selected_item.as_ref() {
                        Some(TreeItemId::Collection(idx)) => {
                            app.collection_view.collections.get(*idx).map(|c| c.id)
                        }
                        Some(TreeItemId::Folder(id)) => app
                            .collection_view
                            .folders
                            .iter()
                            .find(|f| f.id == *id)
                            .map(|f| f.collection_id),
                        Some(TreeItemId::Request(id)) => app
                            .collection_view
                            .requests
                            .iter()
                            .find(|r| r.id == *id)
                            .map(|r| r.collection_id),
                        None => None,
                    }
                };
                let collection = collection_id
                    .and_then(|id| app.collection_view.collections.iter().find(|c| c.id == id));
                let mut draft = view.clone_for_send();
                if let Ok(scripts) = view.parse_scripts_from_editors() {
                    draft.scripts = scripts;
                }
                let variables = RunVariables::new(collection, app.active_environment.as_ref());
                let request = match draft.prepare(&variables) {
                    Ok(request) => request,
                    Err(error) => {
                        app.toast_manager.error(error.to_string());
                        return Task::none();
                    }
                };
                let mut prepared = http_request_view::PreparedPreRequest {
                    secrets: request_execution::request_secrets(&request, &variables),
                    request,
                    variables,
                    scripts: draft.scripts,
                    output: Default::default(),
                    delay_ms: 0,
                };
                if request_execution::has_pre_script(&prepared.scripts) {
                    view.update(http_request_view::Message::SetLoading);
                    let (task, handle) = Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                let result = request_execution::run_pre_script(
                                    &prepared.scripts,
                                    &mut prepared.request,
                                    &mut prepared.variables,
                                );
                                prepared.secrets.extend(request_execution::request_secrets(
                                    &prepared.request,
                                    &prepared.variables,
                                ));
                                let output = result.map(|(output, delay)| {
                                    prepared.delay_ms = delay;
                                    output
                                });
                                report_script(
                                    &mut prepared.output,
                                    output,
                                    &prepared.secrets,
                                    true,
                                );
                                prepared
                            })
                            .await
                        },
                        move |result| {
                            let message = match result {
                                Ok(prepared) => {
                                    http_request_view::Message::PreRequestScriptCompleted(Box::new(
                                        prepared,
                                    ))
                                }
                                Err(_) => http_request_view::Message::ResponseReceived(
                                    Err(crate::error::AppError::Runtime(
                                        "Pre-request script worker stopped".into(),
                                    )),
                                    Vec::new(),
                                ),
                            };
                            Message::HttpOperationFinished(operation_id, message)
                        },
                    )
                    .abortable();
                    view.abort_handle = Some(handle);
                    return task;
                }
                prepared
            };

            let http_request_view::PreparedPreRequest {
                request,
                mut variables,
                scripts,
                mut output,
                delay_ms,
                secrets,
            } = prepared;
            let operation_id = view.operation_id.expect("active HTTP operation");
            if !output.pre_errors.is_empty() || output.test_results.iter().any(|test| !test.passed)
            {
                app.toast_manager
                    .error("Pre-request script failed. See the script output for details.");
                view.update(http_request_view::Message::SetIdle);
                view.update(http_request_view::Message::ScriptOutputUpdated(output));
                return Task::none();
            }
            if let Err(error) = request_execution::validate_request(&request) {
                view.update(http_request_view::Message::SetIdle);
                app.toast_manager.error(error.to_string());
                return Task::none();
            }
            for log in &output.pre_logs {
                app.toast_manager.info(format!("[Pre-request] {log}"));
            }

            let cookies = app.cookie_jar.clone();
            view.pending_request_data = serde_json::to_string(&request).ok();
            view.pending_secret_values.clone_from(&secrets);
            let http_client = if needs_custom_client(&request.config) {
                match client_for_request(&request.config, &mut app.custom_clients) {
                    Ok(client) => client,
                    Err(error) => {
                        view.update(http_request_view::Message::SetIdle);
                        app.toast_manager
                            .error(request_execution::redact_error(error, &secrets).to_string());
                        view.pending_request_data = None;
                        return Task::none();
                    }
                }
            } else {
                Arc::clone(&app.http_client)
            };
            let max_response_bytes = app.global_config.max_body_size;
            view.pending_cookies = request.config.cookie_store;
            view.update(http_request_view::Message::SetLoading);
            view.update(http_request_view::Message::ScriptOutputUpdated(
                output.clone(),
            ));

            if request_execution::has_post_script(&scripts) {
                let (task, handle) = Task::perform(
                    async move {
                        if delay_ms != 0 {
                            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                        }
                        let response = client::execute(
                            &http_client,
                            request,
                            max_response_bytes,
                            None,
                            Some(&cookies),
                        )
                        .await
                        .map_err(|error| request_execution::redact_error(error, &secrets));
                        let mut warnings = Vec::new();
                        if let Ok(response) = &response {
                            let response = response.clone();
                            let script_report = tokio::task::spawn_blocking(move || {
                                let report = request_execution::run_post_script(
                                    &scripts,
                                    &response,
                                    &mut variables,
                                );
                                (report, variables)
                            })
                            .await;
                            let mut secrets = secrets;
                            let report = match script_report {
                                Ok((report, variables)) => {
                                    secrets.extend(variables.secrets().iter().cloned());
                                    report
                                }
                                Err(_) => Err(crate::error::AppError::Runtime(
                                    "Post-response script worker stopped".into(),
                                )),
                            };
                            report_script(&mut output, report, &secrets, false);
                            warnings.extend(output.post_logs.iter().cloned());
                            warnings.push(format!(
                                "__SCRIPT_OUTPUT__{}",
                                serde_json::to_string(&output).unwrap_or_default()
                            ));
                        }
                        (response, warnings)
                    },
                    move |(result, warnings)| {
                        Message::HttpOperationFinished(
                            operation_id,
                            http_request_view::Message::ResponseReceived(result, warnings),
                        )
                    },
                )
                .abortable();
                view.abort_handle = Some(handle);
                task
            } else {
                let (tx, rx) = tokio::sync::mpsc::channel(16);
                app.http_stream
                    .receivers
                    .insert(index, (operation_id, Arc::new(Mutex::new(Some(rx)))));
                let stream_task = tokio::spawn(async move {
                    if delay_ms != 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    }
                    let result = client::execute(
                        &http_client,
                        request,
                        max_response_bytes,
                        Some(&tx),
                        Some(&cookies),
                    )
                    .await
                    .map_err(|error| request_execution::redact_error(error, &secrets));
                    let _ = tx
                        .send(crate::http_client::response::HttpStreamEvent::Finished(
                            Box::new(result),
                        ))
                        .await;
                });
                view.stream_abort_handle = Some(stream_task.abort_handle());
                Task::none()
            }
        }
        http_request_view::Message::ResponseReceived(result, warnings) => {
            let response = match result {
                Ok(response) => response,
                Err(error) => {
                    return handle_http_request_msg(
                        app,
                        index,
                        http_request_view::Message::ResponsePrepared(Err(error), warnings),
                    );
                }
            };
            let Some(operation_id) = view.operation_id else {
                return Task::none();
            };
            let request_data = view.pending_request_data.take();
            let secrets = std::mem::take(&mut view.pending_secret_values);
            view.prepare_response();
            let (task, handle) = Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        use crate::persistence::redact::{
                            redact_json, redact_secret_values, redact_url,
                        };

                        let request_data = request_data
                            .map(|data| redact_secret_values(&redact_json(&data), &secrets));
                        let response_data = crate::services::history_service::http_response_data(
                            &response, &secrets,
                        );
                        let history_url =
                            redact_secret_values(&redact_url(&response.url), &secrets);
                        let preview = http_request_view::ResponsePreview::new(&response);
                        Box::new(http_request_view::PreparedResponse {
                            response,
                            preview,
                            history_url,
                            request_data,
                            response_data,
                        })
                    })
                    .await
                    .map_err(|_| {
                        crate::error::AppError::Runtime(
                            "Response preparation worker stopped".into(),
                        )
                    })
                },
                move |result| {
                    Message::HttpOperationFinished(
                        operation_id,
                        http_request_view::Message::ResponsePrepared(result, warnings.clone()),
                    )
                },
            )
            .abortable();
            view.abort_handle = Some(handle);
            task
        }
        http_request_view::Message::ResponsePrepared(result, warnings) => {
            let Some(view) = app.request_tabs.get_mut(index) else {
                return Task::none();
            };
            let persist_cookies = std::mem::take(&mut view.pending_cookies);
            view.operation_id = None;
            view.abort_handle = None;
            view.stream_abort_handle = None;
            for warning in &warnings {
                if let Some(json) = warning.strip_prefix("__SCRIPT_OUTPUT__") {
                    if let Ok(output) =
                        serde_json::from_str::<http_request_view::ScriptOutput>(json)
                    {
                        view.script_output = output;
                    }
                } else {
                    app.toast_manager
                        .warning(format!("[Post-response] {warning}"));
                }
            }
            let mut history_task = Task::none();
            match result {
                Ok(prepared) => {
                    let http_request_view::PreparedResponse {
                        response,
                        preview,
                        history_url: url,
                        request_data,
                        response_data,
                    } = *prepared;
                    let response_data = Some(response_data);
                    let method = response.method.to_string();
                    let status = Some(response.status);
                    let duration_ms = Some(response.duration.as_millis() as u64);

                    history_task = if let Some(db_path) = app.db_path.clone() {
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || {
                                    let conn = crate::persistence::database::open_at(&db_path)
                                        .map_err(|e| e.to_string())?;
                                    let id = crate::services::history_service::save_raw(
                                        &conn,
                                        &method,
                                        &url,
                                        status,
                                        duration_ms,
                                        request_data.as_deref(),
                                        response_data.as_deref(),
                                    )
                                    .map_err(|e| e.to_string())?;
                                    if let Err(e) = crate::services::history_service::trim(
                                        &conn,
                                        crate::persistence::database::DEFAULT_HISTORY_LIMIT,
                                    ) {
                                        log::warn!("Failed to trim history: {e}");
                                    }
                                    Ok(crate::persistence::database::RequestHistoryEntry {
                                        id,
                                        method,
                                        url,
                                        status,
                                        duration_ms,
                                        timestamp: crate::utils::timestamp_seconds(),
                                        request_data,
                                        response_data,
                                    })
                                })
                                .await
                                .map_err(|e| format!("history task failed: {e}"))?
                            },
                            Message::HistorySaved,
                        )
                    } else {
                        match crate::services::history_service::save_raw(
                            &app.db_conn,
                            &method,
                            &url,
                            status,
                            duration_ms,
                            request_data.as_deref(),
                            response_data.as_deref(),
                        ) {
                            Ok(id) => {
                                if let Err(e) = crate::services::history_service::trim(
                                    &app.db_conn,
                                    crate::persistence::database::DEFAULT_HISTORY_LIMIT,
                                ) {
                                    log::warn!("Failed to trim history: {e}");
                                }
                                app.history_view.push_entry(
                                    crate::persistence::database::RequestHistoryEntry {
                                        id,
                                        method,
                                        url,
                                        status,
                                        duration_ms,
                                        timestamp: crate::utils::timestamp_seconds(),
                                        request_data,
                                        response_data,
                                    },
                                );
                            }
                            Err(e) => {
                                log::error!("Failed to save history entry: {e}");
                                app.toast_manager.warning(format!("History not saved: {e}"));
                            }
                        }
                        Task::none()
                    };

                    if response.status >= 400 {
                        app.toast_manager
                            .warning(format!("{} {}", response.status, response.url));
                    } else {
                        app.toast_manager.success(format!(
                            "{} {} - {}ms",
                            response.status,
                            response.url,
                            response.duration.as_millis()
                        ));
                    }
                    view.show_response(response, preview);
                }
                Err(e) => {
                    view.pending_request_data = None;
                    view.pending_secret_values.clear();
                    view.show_response_error(&e);
                    app.toast_manager.error(format!("Request failed: {e}"));
                }
            }
            if persist_cookies {
                app.persist_response_cookies();
            } else {
                app.sync_cookie_data_to_tabs();
            }
            history_task
        }
        http_request_view::Message::MultipartBrowseFile(entry_id) => {
            let tab_index = index;
            Task::perform(
                async {
                    let file = rfd::AsyncFileDialog::new().pick_file().await;
                    file.map(|f| f.path().to_string_lossy().to_string())
                },
                move |path| {
                    Message::HttpRequestViewMsg(
                        tab_index,
                        http_request_view::Message::MultipartFilePicked(entry_id, path),
                    )
                },
            )
        }
        http_request_view::Message::OAuth2StartAuth => {
            Task::perform(async {}, move |()| Message::OAuth2StartAuth(index))
        }
        http_request_view::Message::OAuth2RefreshToken => {
            Task::perform(async {}, move |()| Message::OAuth2RefreshToken(index))
        }
        http_request_view::Message::OAuth2StartDeviceAuth => {
            Task::perform(async {}, move |()| Message::OAuth2StartDeviceAuth(index))
        }
        http_request_view::Message::OAuth2AutoPollToggle(enabled) => {
            Task::perform(async {}, move |()| {
                Message::OAuth2AutoPollToggle(index, enabled)
            })
        }
        http_request_view::Message::DownloadResponse => {
            let response = view.last_response.clone();
            Task::perform(
                async move {
                    let response = response.ok_or_else(|| "No response".to_string())?;
                    let content_type = response
                        .headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                        .map_or_else(
                            || "application/octet-stream".to_string(),
                            |(_, v)| v.clone(),
                        );

                    let ext = if content_type.contains("image/png") {
                        "png"
                    } else if content_type.contains("image/jpeg")
                        || content_type.contains("image/jpg")
                    {
                        "jpg"
                    } else if content_type.contains("image/gif") {
                        "gif"
                    } else if content_type.contains("image/svg") {
                        "svg"
                    } else if content_type.contains("image/webp") {
                        "webp"
                    } else if content_type.contains("application/pdf") {
                        "pdf"
                    } else if content_type.contains("application/zip") {
                        "zip"
                    } else if content_type.contains("application/gzip")
                        || content_type.contains("application/x-gzip")
                    {
                        "gz"
                    } else if content_type.contains("application/json") {
                        "json"
                    } else if content_type.contains("application/xml")
                        || content_type.contains("text/xml")
                    {
                        "xml"
                    } else if content_type.contains("text/html") {
                        "html"
                    } else {
                        "bin"
                    };

                    let stem = if response.truncated {
                        "response-partial"
                    } else {
                        "response"
                    };
                    let suggested_name = format!("{stem}.{ext}");

                    let save_dialog = rfd::AsyncFileDialog::new()
                        .set_file_name(suggested_name)
                        .save_file()
                        .await;

                    let file_handle = match save_dialog {
                        Some(h) => h,
                        None => return Err("Cancelled".to_string()),
                    };

                    let bytes = if response.body_encoding
                        == crate::http_client::response::BodyEncoding::Base64
                    {
                        use base64::Engine;
                        base64::engine::general_purpose::STANDARD
                            .decode(&response.body)
                            .unwrap_or_default()
                    } else {
                        response.body.into_bytes()
                    };

                    let path = file_handle.path().to_path_buf();
                    tokio::fs::write(&path, &bytes)
                        .await
                        .map_err(|e| format!("Write error: {e}"))?;

                    Ok(path.to_string_lossy().to_string())
                },
                move |result| {
                    Message::HttpRequestViewMsg(
                        index,
                        http_request_view::Message::ResponseFileSaved(result),
                    )
                },
            )
        }
        http_request_view::Message::ResponseFileSaved(result) => {
            match result {
                Ok(path) => {
                    app.toast_manager.success(format!("Saved: {path}"));
                }
                Err(e) => {
                    if e != "Cancelled" {
                        app.toast_manager.error(e);
                    }
                }
            }
            Task::none()
        }
        http_request_view::Message::CancelRequest => {
            let Some(view) = app.request_tabs.get_mut(index) else {
                return Task::none();
            };
            if let Some(handle) = view.abort_handle.take() {
                handle.abort();
            }
            if let Some(handle) = view.stream_abort_handle.take() {
                handle.abort();
            }
            app.http_stream.receivers.remove(&index);
            view.operation_id = None;
            view.pending_request_data = None;
            view.pending_secret_values.clear();
            view.update(http_request_view::Message::SetIdle);
            app.toast_manager.warning("Request cancelled".to_string());
            Task::none()
        }
        http_request_view::Message::SaveScripts => {
            let Some(view) = app.request_tabs.get_mut(index) else {
                return Task::none();
            };
            match view.parse_scripts_from_editors() {
                Ok(scripts) => {
                    view.scripts = scripts;
                    app.toast_manager.success("Scripts saved".to_string());
                    Task::perform(async move { Ok::<(), String>(()) }, move |_| {
                        Message::HttpRequestViewMsg(
                            index,
                            http_request_view::Message::ScriptsSaved(Ok(())),
                        )
                    })
                }
                Err(e) => {
                    app.toast_manager.error(format!("Invalid scripts: {e}"));
                    Task::none()
                }
            }
        }
        http_request_view::Message::ScriptsSaved(_) => Task::none(),
        http_request_view::Message::ClearKeychainSecrets => {
            if let Some(view) = app.request_tabs.get_mut(index) {
                view.update(http_request_view::Message::ClearKeychainSecrets);
            }
            Task::perform(async { Ok::<(), crate::error::AppError>(()) }, |_| {
                Message::ClearKeychainSecrets
            })
        }
        http_request_view::Message::ClearCookies => {
            Task::perform(async {}, |()| Message::ClearCookies)
        }
        http_request_view::Message::CookieManagerMsg(cm_msg) => {
            use crate::ui::views::cookie_manager::Message as CmMsg;
            match cm_msg {
                CmMsg::DeleteCookie(d, n, p) => {
                    Task::perform(async {}, move |()| Message::DeleteCookie(d, n, p))
                }
                CmMsg::ClearDomain(d) => {
                    Task::perform(async {}, move |()| Message::ClearDomainCookies(d))
                }
                CmMsg::ClearAll => Task::perform(async {}, |()| Message::ClearCookies),
                CmMsg::SaveEdit => {
                    let edit = app
                        .request_tabs
                        .get(index)
                        .and_then(|v| v.cookie_manager.editing_cookie.clone());
                    let value = app
                        .request_tabs
                        .get(index)
                        .map(|v| v.cookie_manager.edit_value.clone())
                        .unwrap_or_default();
                    if let Some((d, n, p)) = edit {
                        if let Some(view) = app.request_tabs.get_mut(index) {
                            view.update(http_request_view::Message::CookieManagerMsg(
                                CmMsg::SaveEdit,
                            ));
                        }
                        Task::perform(async {}, move |()| Message::SaveCookieEdit(d, n, p, value))
                    } else {
                        if let Some(view) = app.request_tabs.get_mut(index) {
                            view.update(http_request_view::Message::CookieManagerMsg(
                                CmMsg::SaveEdit,
                            ));
                        }
                        Task::none()
                    }
                }
                CmMsg::ImportCookies => Task::perform(async {}, |()| Message::ImportCookies),
                CmMsg::ExportCookies => Task::perform(async {}, |()| Message::ExportCookies),
                other => {
                    if let Some(view) = app.request_tabs.get_mut(index) {
                        view.update(http_request_view::Message::CookieManagerMsg(other));
                    }
                    Task::none()
                }
            }
        }
        http_request_view::Message::SessionSave(name) => {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Task::none();
            }
            let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
            let cookies_json = app
                .cookie_jar
                .lock()
                .map_or_else(|_| Ok("{}".to_string()), |jar| jar.to_json_pretty())
                .unwrap_or_else(|_| "{}".to_string());
            let headers_json = serde_json::to_string(
                &view
                    .headers_editor
                    .entries
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "key": e.key,
                            "value": e.value,
                            "secret": e.secret,
                        })
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_else(|_| "[]".to_string());
            let auth_json = view.auth.to_safe_json().ok();
            let id = format!(
                "{}-{}",
                chrono::Utc::now().timestamp_millis(),
                crate::utils::truncate_str(&name, 8)
            );
            let session = crate::persistence::database::Session {
                id: id.clone(),
                name: name.clone(),
                cookies_json,
                headers_json,
                auth_json,
                created_at: now.clone(),
                updated_at: now,
            };
            if let Err(e) = crate::persistence::database::save_session(&app.db_conn, &session) {
                app.toast_manager
                    .error(format!("Failed to save session: {e}"));
            } else {
                // auth_json is stripped; keep the secrets in the keyring.
                if let Err(e) = app.secret_store.store_auth_secrets(
                    "auth",
                    &format!("sess_{}", session.id),
                    &view.auth,
                ) {
                    log::warn!("Failed to store session auth secrets: {e}");
                }
                view.sessions.insert(0, session);
                view.new_session_name.clear();
                app.toast_manager.success(format!("Session saved: {name}"));
            }
            Task::none()
        }
        http_request_view::Message::SessionConfirmDelete(session_id) => {
            if let Err(e) = crate::persistence::database::delete_session(&app.db_conn, &session_id)
            {
                log::error!("Failed to delete session: {e}");
            }
            view.update(http_request_view::Message::SessionConfirmDelete(session_id));
            Task::none()
        }
        http_request_view::Message::SessionRenameConfirm => {
            if let Some(ref session_id) = view.renaming_session.clone() {
                let new_name = view.rename_value.trim().to_string();
                if !new_name.is_empty() {
                    if let Err(e) = crate::persistence::database::rename_session(
                        &app.db_conn,
                        session_id,
                        &new_name,
                    ) {
                        log::error!("Failed to rename session: {e}");
                    }
                }
            }
            view.update(http_request_view::Message::SessionRenameConfirm);
            Task::none()
        }
        http_request_view::Message::ImportCurlConfirmFiles => {
            // Reading the `@path` payloads can take an unbounded amount of
            // time (arbitrary user-chosen files), so it runs on the blocking
            // pool instead of the UI thread. The command is echoed back in the
            // result: if the panel changed while the read ran, the result is
            // dropped rather than applied to the wrong command.
            let curl = {
                let Some(view) = app.request_tabs.get_mut(index) else {
                    return Task::none();
                };
                view.import_curl_input.clone()
            };
            let curl_for_task = curl.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::import::curl::parse_curl_reading_files(&curl_for_task)
                    })
                    .await
                    .unwrap_or_else(|e| {
                        Err(crate::error::AppError::Parse(format!(
                            "cURL import task failed: {e}"
                        )))
                    })
                },
                move |result| {
                    Message::HttpRequestViewMsg(
                        index,
                        http_request_view::Message::CurlImportResult { curl, result },
                    )
                },
            )
        }
        other => {
            if let Some(view) = app.request_tabs.get_mut(index) {
                view.update(other);
            }
            Task::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_client::client::build_client_cache_key;
    use crate::http_client::config::{RequestConfig, TlsConfig};
    use std::collections::HashMap;

    #[test]
    fn default_config_reuses_the_shared_client() {
        assert!(!needs_custom_client(&RequestConfig::default()));

        let no_tls_verify = RequestConfig {
            tls: TlsConfig {
                verify_ssl: false,
                ..TlsConfig::default()
            },
            ..RequestConfig::default()
        };
        assert!(needs_custom_client(&no_tls_verify));

        let no_cookie_store = RequestConfig {
            cookie_store: false,
            ..RequestConfig::default()
        };
        assert!(!needs_custom_client(&no_cookie_store));
    }

    #[test]
    fn client_cache_evicts_the_least_recently_used_entry() {
        let mut cache = HashMap::new();
        let mut last_key = String::new();

        // `timeout` is part of the cache key, so each config misses.
        for i in 0..25u64 {
            let config = RequestConfig {
                timeout: std::time::Duration::from_millis(i + 1),
                ..RequestConfig::default()
            };
            last_key = build_client_cache_key(&config);
            let client = client_for_request(&config, &mut cache).unwrap();
            assert!(Arc::ptr_eq(&client, &cache.get(&last_key).unwrap().0));
        }

        // The cap holds, and it is the oldest entries that went.
        assert_eq!(cache.len(), 20);

        let oldest = RequestConfig {
            timeout: std::time::Duration::from_millis(1),
            ..RequestConfig::default()
        };
        assert!(!cache.contains_key(&build_client_cache_key(&oldest)));
        assert!(cache.contains_key(&last_key));
    }
    #[test]
    fn script_display_redacts_fixture_credentials_from_logs_and_assertions() {
        let secret = "SCRIPT-CREDENTIAL-FIXTURE";
        let mut output = http_request_view::ScriptOutput::default();
        report_script(
            &mut output,
            Ok(ScriptOutput {
                variables: HashMap::from([("input".into(), secret.into())]),
                logs: vec![format!("header value {secret}")],
                errors: vec![format!("script error {secret}")],
                test_results: vec![crate::protocols::script_engine::TestResult {
                    name: "failed test".into(),
                    passed: false,
                    message: Some(secret.into()),
                }],
            }),
            &[secret.into()],
            true,
        );
        let serialized = serde_json::to_string(&output).unwrap();
        assert!(!serialized.contains(secret));
        assert!(serialized.contains("header value __redacted__"));
        assert!(!output.test_results[0].passed);
    }
}
