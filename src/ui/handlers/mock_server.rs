use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::mock_server_view;
use iced::Task;
pub fn handle_message(app: &mut AstraioApp, msg: mock_server_view::Message) -> Task<Message> {
    if matches!(
        msg,
        mock_server_view::Message::SelectServer(_)
            | mock_server_view::Message::DeleteServer(_)
            | mock_server_view::Message::CancelEndpointEdit
            | mock_server_view::Message::EditEndpoint(_)
            | mock_server_view::Message::EndpointBodyAction(_)
    ) {
        app.mock.generation = None;
        app.mock.view.ai_mock_generating = false;
    }
    match msg {
        mock_server_view::Message::ToggleAddServer => {
            app.mock.view.show_add_server = !app.mock.view.show_add_server;
            if !app.mock.view.show_add_server {
                app.mock.view.new_server_name.clear();
            }
        }
        mock_server_view::Message::NewServerNameChanged(name) => {
            app.mock.view.new_server_name = name;
        }
        mock_server_view::Message::CreateServer(name) => {
            if name.trim().is_empty() {
                return Task::none();
            }
            let Some(port) = find_free_port() else {
                app.toast_manager
                    .error("Could not find a free port. Try again.");
                return Task::none();
            };
            match crate::services::mock_server_service::create_and_refresh(
                &app.db_conn,
                name.trim(),
                port,
            ) {
                Ok(servers) => {
                    app.mock.view.sync_servers(&servers);
                    app.mock.view.new_server_name = String::new();
                    app.mock.view.show_add_server = false;
                    app.toast_manager.success(format!(
                        "Created '{}' on port {}",
                        name.trim(),
                        port
                    ));
                }
                Err(e) => {
                    log::error!("Error creating mock server: {e}");
                    app.toast_manager.error(format!("Failed to create: {e}"));
                }
            }
        }
        mock_server_view::Message::SelectServer(id) => {
            app.mock.view.selected_server_id = id;
            app.mock.view.endpoint_edit = None;
        }
        mock_server_view::Message::DeleteServer(id) => {
            if let Some(handle) = app.mock.handles.remove(&id) {
                crate::protocols::mock_server::stop_mock_server(handle);
                app.mock.view.statuses.remove(&id);
            }
            match crate::services::mock_server_service::delete_and_refresh(&app.db_conn, id) {
                Ok(servers) => {
                    app.mock.view.sync_servers(&servers);
                    if app.mock.view.selected_server_id == Some(id) {
                        app.mock.view.selected_server_id = None;
                    }
                    app.toast_manager.success("Mock server deleted");
                }
                Err(e) => log::error!("Error deleting mock server: {e}"),
            }
        }
        mock_server_view::Message::StartServer(id) => {
            let config = match app.mock.view.servers.iter().find(|s| s.id == id) {
                Some(c) => c.clone(),
                None => return Task::none(),
            };

            log::info!(
                "[Mock] Starting server '{}' on port {}",
                config.name,
                config.port
            );
            app.mock.view.statuses.insert(
                id,
                crate::protocols::mock_server::MockServerStatus::Starting,
            );

            let server_id = id;
            return Task::perform(
                async move { crate::protocols::mock_server::start_mock_server(&config).await },
                move |result| match result {
                    Ok((handle, actual_port)) => {
                        log::info!("[Mock] Server started successfully on port {actual_port}");
                        Message::MockServerStarted(server_id, handle, actual_port)
                    }
                    Err(e) => {
                        log::error!("[Mock] Failed to start server: {e}");
                        Message::MockServerStartError(server_id, e)
                    }
                },
            );
        }
        mock_server_view::Message::StopServer(id) => {
            if let Some(handle) = app.mock.handles.remove(&id) {
                crate::protocols::mock_server::stop_mock_server(handle);
            }
            app.mock
                .view
                .statuses
                .insert(id, crate::protocols::mock_server::MockServerStatus::Stopped);
            app.toast_manager.info("Mock server stopped");
        }
        mock_server_view::Message::AddEndpoint(server_id) => {
            let body = r#"{"message": "Hello, World!"}"#.to_string();
            app.mock.view.endpoint_edit = Some(mock_server_view::EndpointEditState {
                mock_server_id: server_id,
                endpoint_id: None,
                method: "GET".to_string(),
                path: "/".to_string(),
                status: "200".to_string(),
                body: iced::widget::text_editor::Content::with_text(&body),
                delay_ms: "0".to_string(),
                headers: crate::ui::components::key_value_editor::KeyValueEditor::new(
                    "Add Header".to_string(),
                ),
            });
        }
        mock_server_view::Message::EditEndpoint(endpoint_id) => {
            let server_id = app.mock.view.selected_server_id.unwrap_or(0);
            if let Some(server) = app.mock.view.servers.iter().find(|s| s.id == server_id) {
                if let Some(ep) = server.endpoints.iter().find(|e| e.id == endpoint_id) {
                    let body_text = ep.body.clone().unwrap_or_default();
                    let headers_entries = ep
                        .headers
                        .iter()
                        .enumerate()
                        .map(
                            |(i, (k, v))| crate::ui::components::key_value_editor::KeyValueEntry {
                                id: i,
                                key: k.clone(),
                                value: v.clone(),
                                secret: false,
                            },
                        )
                        .collect();
                    app.mock.view.endpoint_edit = Some(mock_server_view::EndpointEditState {
                        mock_server_id: server_id,
                        endpoint_id: Some(ep.id),
                        method: ep.method.clone(),
                        path: ep.path.clone(),
                        status: ep.status.to_string(),
                        body: iced::widget::text_editor::Content::with_text(&body_text),
                        delay_ms: ep.delay_ms.to_string(),
                        headers: {
                            let mut editor =
                                crate::ui::components::key_value_editor::KeyValueEditor::new(
                                    "Add Header".to_string(),
                                );
                            editor.entries = headers_entries;
                            editor
                        },
                    });
                }
            }
        }
        mock_server_view::Message::EndpointMethodSelected(method) => {
            if let Some(ref mut edit) = app.mock.view.endpoint_edit {
                edit.method = method;
            }
        }
        mock_server_view::Message::EndpointPathChanged(path) => {
            if let Some(ref mut edit) = app.mock.view.endpoint_edit {
                edit.path = path;
            }
        }
        mock_server_view::Message::EndpointStatusChanged(status) => {
            if let Some(ref mut edit) = app.mock.view.endpoint_edit {
                edit.status = status;
            }
        }
        mock_server_view::Message::EndpointBodyAction(action) => {
            if let Some(ref mut edit) = app.mock.view.endpoint_edit {
                edit.body.perform(action);
            }
        }
        mock_server_view::Message::EndpointDelayChanged(delay) => {
            if let Some(ref mut edit) = app.mock.view.endpoint_edit {
                edit.delay_ms = delay;
            }
        }
        mock_server_view::Message::EndpointHeadersEditor(msg) => {
            if let Some(ref mut edit) = app.mock.view.endpoint_edit {
                edit.headers.update(msg);
            }
        }
        mock_server_view::Message::SaveEndpoint => {
            if let Some(edit) = app.mock.view.endpoint_edit.take() {
                let status_code: u16 = edit.status.parse().unwrap_or(200);
                let body_text = edit.body.text();
                let body_opt = if body_text.is_empty() {
                    None
                } else {
                    Some(body_text.as_str())
                };
                let delay_ms: u64 = edit.delay_ms.parse().unwrap_or(0);
                let headers: Vec<(String, String)> = edit
                    .headers
                    .entries
                    .iter()
                    .filter(|h| !h.key.is_empty())
                    .map(|h| (h.key.clone(), h.value.clone()))
                    .collect();

                let result = if let Some(ep_id) = edit.endpoint_id {
                    crate::services::mock_server_service::update_endpoint(
                        &app.db_conn,
                        ep_id,
                        edit.mock_server_id,
                        &edit.method,
                        &edit.path,
                        status_code,
                        &headers,
                        body_opt,
                        delay_ms,
                    )
                } else {
                    crate::services::mock_server_service::add_endpoint(
                        &app.db_conn,
                        edit.mock_server_id,
                        &edit.method,
                        &edit.path,
                        status_code,
                        &headers,
                        body_opt,
                        delay_ms,
                    )
                };

                match result {
                    Ok(_) => {
                        let servers = crate::services::mock_server_service::get_all(&app.db_conn)
                            .unwrap_or_default();
                        app.mock.view.sync_servers(&servers);
                        if matches!(
                            app.mock.view.statuses.get(&edit.mock_server_id),
                            Some(crate::protocols::mock_server::MockServerStatus::Running { .. })
                        ) {
                            app.toast_manager.warning(
                                "Endpoint saved. Restart this mock server to apply the change.",
                            );
                        } else {
                            app.toast_manager.success("Endpoint saved");
                        }
                    }
                    Err(e) => {
                        log::error!("Error saving endpoint: {e}");
                        app.toast_manager.error(format!("Failed to save: {e}"));
                    }
                }
            }
        }
        mock_server_view::Message::CancelEndpointEdit => {
            app.mock.view.endpoint_edit = None;
        }
        mock_server_view::Message::DeleteEndpoint(endpoint_id, server_id) => {
            match crate::services::mock_server_service::delete_endpoint(
                &app.db_conn,
                endpoint_id,
                server_id,
            ) {
                Ok(_) => {
                    let servers = crate::services::mock_server_service::get_all(&app.db_conn)
                        .unwrap_or_default();
                    app.mock.view.sync_servers(&servers);
                    if app.mock.handles.contains_key(&server_id) {
                        app.toast_manager.warning(
                            "Endpoint deleted. Restart this mock server to apply the change.",
                        );
                    } else {
                        app.toast_manager.success("Endpoint deleted");
                    }
                }
                Err(e) => log::error!("Error deleting endpoint: {e}"),
            }
        }
        mock_server_view::Message::EndpointSearchChanged(query) => {
            app.mock.view.endpoint_search = query;
        }
        mock_server_view::Message::ClearLogs => {
            app.mock.view.logs.clear();
        }
        mock_server_view::Message::AiMockDescriptionChanged(desc) => {
            app.mock.view.ai_mock_description = desc;
        }
        mock_server_view::Message::AiMockGenerate(description) => {
            return handle_ai_mock_generate(app, &description);
        }
        mock_server_view::Message::AiMockResult(id, result) => {
            if app.mock.generation != Some(id) {
                return Task::none();
            }
            app.mock.generation = None;
            app.mock.view.ai_mock_generating = false;
            match result {
                Ok(body) => {
                    if let Some(edit) = &mut app.mock.view.endpoint_edit {
                        edit.body = iced::widget::text_editor::Content::with_text(&body);
                        app.toast_manager
                            .success("Mock proposal is ready to review");
                    }
                }
                Err(error) => app.toast_manager.error(error),
            }
        }
    }

    Task::none()
}

fn find_free_port() -> Option<u16> {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    listener.local_addr().ok().map(|addr| addr.port())
}

fn handle_ai_mock_generate(app: &mut AstraioApp, description: &str) -> Task<Message> {
    let (config, adapter) = match super::ai::active_provider(app) {
        Ok(provider) => provider,
        Err(error) => {
            app.toast_manager.error(error);
            return Task::none();
        }
    };

    let generation = app.http_stream.next_stream_id();
    app.mock.generation = Some(generation);
    app.mock.view.ai_mock_generating = true;

    let prompt = format!(
        "Generate a realistic JSON mock response for an API endpoint. \
         Description: {description}\n\n\
         Return ONLY valid JSON, no explanation, no markdown code fences. \
         The JSON should be a realistic example response matching the description."
    );

    Task::perform(
        async move {
            let request = crate::ai::types::AiChatRequest {
                model: config.model.clone(),
                messages: vec![crate::ai::types::AiChatMessage {
                    role: crate::ai::types::AiRole::User,
                    content: prompt,
                }],
                max_tokens: Some(config.max_tokens),
                temperature: Some(config.temperature),
                stream: false,
            };
            adapter.chat(request).await
        },
        move |result| {
            let body = result.map_err(|error| error.to_string()).and_then(|response| {
                let body = super::ai::strip_markdown_fences(&response.content);
                serde_json::from_str::<serde_json::Value>(&body).map(|_| body)
                    .map_err(|_| "The provider returned an invalid JSON mock. Try a more specific description.".to_owned())
            });
            Message::MockServerMsg(mock_server_view::Message::AiMockResult(generation, body))
        },
    )
}
