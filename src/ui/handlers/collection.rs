use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::collection_view;
use iced::Task;

pub fn handle_message(app: &mut AstraioApp, msg: collection_view::Message) -> Task<Message> {
    match msg.clone() {
        collection_view::Message::ToggleCollection(idx) => {
            if let Some(col) = app.collection_view.collections.get(idx) {
                let col_id = col.id;
                let is_expanding = app
                    .collection_view
                    .expanded_collections
                    .get(idx)
                    .is_some_and(|e| !*e);
                app.collection_view.update(msg);
                if is_expanding {
                    refresh_collection_data(app, col_id);
                }
                return Task::none();
            }
        }
        collection_view::Message::ToggleFolder(folder_id) => {
            app.collection_view.update(msg.clone());
            if let Some(folder) = app
                .collection_view
                .folders
                .iter()
                .find(|f| f.id == folder_id)
            {
                let col_id = folder.collection_id;
                let is_expanding = app
                    .collection_view
                    .folder_index(folder_id)
                    .and_then(|f_idx| app.collection_view.expanded_folders.get(f_idx))
                    .is_some_and(|e| !*e);
                if is_expanding {
                    refresh_collection_data(app, col_id);
                }
            }
            return Task::none();
        }
        collection_view::Message::NewCollectionNameChanged(name) => {
            app.collection_view.new_collection_name = name;
        }
        collection_view::Message::CreateCollection => {
            let name = app.collection_view.new_collection_name.clone();
            if !name.is_empty() {
                match crate::services::collection_service::create_and_refresh(&app.db_conn, &name) {
                    Ok(cols) => {
                        app.collection_view.sync_collections(&cols);
                        app.collection_view.new_collection_name.clear();
                        refresh_all_data(app);
                    }
                    Err(e) => log::error!("Error creating collection: {e}"),
                }
            }
        }
        collection_view::Message::CreateFolder => {
            let name = app.collection_view.new_folder_name.clone();
            let col_id = app.collection_view.new_folder_target;
            let parent_id = app.collection_view.new_folder_parent;
            if let Some(col_id) = col_id {
                if !name.is_empty() {
                    match crate::services::collection_service::create_folder_with_parent(
                        &app.db_conn,
                        col_id,
                        &name,
                        parent_id,
                    ) {
                        Ok(_) => {
                            app.collection_view.new_folder_name.clear();
                            app.collection_view.new_folder_target = None;
                            app.collection_view.new_folder_parent = None;
                            refresh_collection_data(app, col_id);
                        }
                        Err(e) => log::error!("Error creating folder: {e}"),
                    }
                }
            }
        }
        collection_view::Message::HideNewFolderInput => {
            app.collection_view.new_folder_target = None;
            app.collection_view.new_folder_parent = None;
            app.collection_view.new_folder_name.clear();
        }
        collection_view::Message::NewFolderNameChanged(name) => {
            app.collection_view.new_folder_name = name;
        }
        collection_view::Message::ConfirmDeleteCollection(idx) => {
            if let Some(col) = app.collection_view.collections.get(idx) {
                let col_id = col.id;
                match crate::services::collection_service::delete_and_refresh_secure(
                    &app.db_conn,
                    &app.secret_store,
                    col_id,
                ) {
                    Ok(cols) => {
                        app.collection_view.sync_collections(&cols);
                        refresh_all_data(app);
                    }
                    Err(e) => log::error!("Error deleting collection: {e}"),
                }
            }
        }
        collection_view::Message::ConfirmDeleteFolder(folder_id) => {
            if let Some(folder) = app
                .collection_view
                .folders
                .iter()
                .find(|f| f.id == folder_id)
            {
                let col_id = folder.collection_id;
                match crate::services::collection_service::delete_folder_and_refresh(
                    &app.db_conn,
                    col_id,
                    folder_id,
                ) {
                    Ok(_) => {
                        refresh_collection_data(app, col_id);
                    }
                    Err(e) => log::error!("Error deleting folder: {e}"),
                }
            }
        }
        collection_view::Message::ImportCollection => {
            app.collection_view.update(msg);
            return Task::perform(
                async move {
                    let file = rfd::AsyncFileDialog::new()
                        .add_filter("AstraIO or Postman Collection", &["json"])
                        .pick_file()
                        .await;
                    if let Some(file_handle) = file {
                        let data = file_handle.read().await;
                        if let Ok(content) = std::str::from_utf8(&data) {
                            return Some(content.to_string());
                        }
                    }
                    None
                },
                |result| {
                    Message::CollectionMsg(collection_view::Message::ImportCollectionData(result))
                },
            );
        }
        collection_view::Message::ImportCollectionData(Some(json)) => {
            match crate::services::collection_transfer::import(
                &app.db_conn,
                &app.secret_store,
                &json,
                None,
            ) {
                Ok(report) => {
                    refresh_all_data(app);
                    app.toast_manager.success(format!(
                        "Imported {} requests into {}",
                        report.request_count, report.name
                    ));
                    if !report.warnings.is_empty() {
                        app.toast_manager.warning(report.warnings.join("\n"));
                    }
                }
                Err(error) => app.toast_manager.error(format!("Import failed: {error}")),
            }
        }
        collection_view::Message::ImportCollectionData(None) => {}
        collection_view::Message::ImportHar => {
            app.collection_view.update(msg);
            return Task::perform(
                async move {
                    let file = rfd::AsyncFileDialog::new()
                        .add_filter("HTTP Archive (HAR)", &["har", "json"])
                        .pick_file()
                        .await;
                    if let Some(file_handle) = file {
                        let data = file_handle.read().await;
                        if let Ok(content) = std::str::from_utf8(&data) {
                            return Some(content.to_string());
                        }
                    }
                    None
                },
                |result| Message::CollectionMsg(collection_view::Message::ImportHarData(result)),
            );
        }
        collection_view::Message::ImportHarData(Some(json)) => {
            match crate::import::har::parse_har_collection(&json) {
                Ok(imported) => {
                    match crate::services::collection_service::create_and_refresh(
                        &app.db_conn,
                        &imported.name,
                    ) {
                        Ok(cols) => {
                            if let Some(new_col) = cols.last() {
                                let mut requests_count = 0;
                                for folder in &imported.folders {
                                    match crate::services::collection_service::create_folder(
                                        &app.db_conn,
                                        new_col.id,
                                        &folder.name,
                                    ) {
                                        Ok(created_folder) => {
                                            for req in &folder.requests {
                                                let _ = crate::services::collection_service::save_request(
                                                    &app.db_conn,
                                                    &crate::persistence::database::SaveRequestParams::imported(
                                                        new_col.id,
                                                        Some(created_folder.id),
                                                        &req.name,
                                                        &req.method,
                                                        &req.url,
                                                        &req.headers,
                                                        req.body.as_deref(),
                                                        &req.params,
                                                        None,
                                                    ),
                                                );
                                                requests_count += 1;
                                            }
                                        }
                                        Err(e) => log::error!("Error creating folder: {e}"),
                                    }
                                }
                                for req in &imported.requests {
                                    let _ = crate::services::collection_service::save_request(
                                        &app.db_conn,
                                        &crate::persistence::database::SaveRequestParams::imported(
                                            new_col.id,
                                            None,
                                            &req.name,
                                            &req.method,
                                            &req.url,
                                            &req.headers,
                                            req.body.as_deref(),
                                            &req.params,
                                            None,
                                        ),
                                    );
                                    requests_count += 1;
                                }
                                refresh_all_data(app);
                                app.toast_manager.success(format!(
                                    "Imported {} requests from HAR into collection '{}'",
                                    requests_count, imported.name
                                ));
                            }
                        }
                        Err(e) => {
                            log::error!("Error creating collection: {e}");
                            app.toast_manager.error(format!("Import failed: {e}"));
                        }
                    }
                }
                Err(e) => {
                    log::error!("Error parsing HAR collection: {e}");
                    app.toast_manager.error(format!("Invalid HAR file: {e}"));
                }
            }
        }
        collection_view::Message::ImportHarData(None) => {}
        collection_view::Message::ImportOpenApi => {
            app.collection_view.update(msg);
            return Task::perform(
                async move {
                    let file = rfd::AsyncFileDialog::new()
                        .add_filter("OpenAPI / Swagger", &["json", "yaml", "yml"])
                        .pick_file()
                        .await;
                    if let Some(file_handle) = file {
                        let data = file_handle.read().await;
                        if let Ok(content) = std::str::from_utf8(&data) {
                            return Some(content.to_string());
                        }
                    }
                    None
                },
                |result| {
                    Message::CollectionMsg(collection_view::Message::ImportOpenApiData(result))
                },
            );
        }
        collection_view::Message::ImportOpenApiData(Some(content)) => {
            let parse_result = if content.trim_start().starts_with('{') {
                crate::openapi::parse_spec(&content)
            } else {
                crate::openapi::parse_spec_from_yaml(&content)
            };

            match parse_result {
                Ok(spec) => {
                    let collection_id = app
                        .db_conn
                        .query_row(
                            "SELECT COALESCE(MAX(id), 0) + 1 FROM collections",
                            [],
                            |row| row.get::<_, i32>(0),
                        )
                        .unwrap_or(1);

                    let generated = crate::openapi::generate_collection(&spec, collection_id);

                    match crate::services::collection_service::create_and_refresh(
                        &app.db_conn,
                        &generated.collection.name,
                    ) {
                        Ok(cols) => {
                            if let Some(new_col) = cols.last() {
                                let mut folder_id_map: std::collections::HashMap<String, i32> =
                                    std::collections::HashMap::new();

                                for folder in &generated.folders {
                                    match crate::services::collection_service::create_folder(
                                        &app.db_conn,
                                        new_col.id,
                                        &folder.name,
                                    ) {
                                        Ok(created_folder) => {
                                            folder_id_map
                                                .insert(folder.name.clone(), created_folder.id);
                                        }
                                        Err(e) => log::error!("Error creating folder: {e}"),
                                    }
                                }

                                for req in &generated.requests {
                                    let folder_id = req
                                        .folder_id
                                        .and_then(|fid| {
                                            generated.folders.iter().find(|f| f.id == fid).map(
                                                |f| {
                                                    folder_id_map
                                                        .get(&f.name)
                                                        .copied()
                                                        .unwrap_or(fid)
                                                },
                                            )
                                        })
                                        .or_else(|| {
                                            req.folder_name
                                                .as_ref()
                                                .and_then(|name| folder_id_map.get(name).copied())
                                        });

                                    let _ = crate::services::collection_service::save_request(
                                        &app.db_conn,
                                        &crate::persistence::database::SaveRequestParams {
                                            collection_id: new_col.id,
                                            folder_id,
                                            name: req.name.clone(),
                                            method: req.method.clone(),
                                            url: req.url.clone(),
                                            headers: req.headers.clone(),
                                            body: req.body.clone(),
                                            body_type: crate::persistence::database::CollectionBodyType::Text,
                                            auth_type: crate::persistence::database::CollectionAuthType::None,
                                            auth_data: None,
                                            params: req.params.clone(),
                                            config_json: None,
                                            scripts: None,
                                        },
                                    );
                                }
                                refresh_all_data(app);
                                app.toast_manager.success(format!(
                                    "Imported {} endpoints from OpenAPI spec",
                                    generated.requests.len()
                                ));
                            }
                        }
                        Err(e) => {
                            log::error!("Error creating collection: {e}");
                            app.toast_manager.error(format!("Import failed: {e}"));
                        }
                    }
                }
                Err(e) => {
                    log::error!("Error parsing OpenAPI spec: {e}");
                    app.toast_manager
                        .error(format!("Invalid OpenAPI spec: {e}"));
                }
            }
        }
        collection_view::Message::ImportOpenApiData(None) => {}
        collection_view::Message::ExportCollection(idx) => {
            if let Some(col) = app.collection_view.collections.get(idx) {
                let export = crate::services::collection_transfer::export(
                    &app.db_conn,
                    &app.secret_store,
                    col.id,
                )
                .and_then(|file| {
                    crate::export::postman::export_collection(
                        &file.collection,
                        &file.folders,
                        &file.requests,
                    )
                });
                match export {
                    Ok(json) => {
                        let col_name = col.name.clone();
                        app.collection_view.update(msg);
                        return Task::perform(
                            async move {
                                let file = rfd::AsyncFileDialog::new()
                                    .add_filter("Postman Collection", &["json"])
                                    .set_file_name(format!("{col_name}.json"))
                                    .save_file()
                                    .await;
                                if let Some(file_handle) = file {
                                    let path = file_handle.path().to_path_buf();
                                    let _ = tokio::fs::write(&path, json.as_bytes()).await;
                                }
                                None::<()>
                            },
                            |_: Option<_>| {
                                Message::CollectionMsg(
                                    collection_view::Message::ExportCollectionData(()),
                                )
                            },
                        );
                    }
                    Err(e) => log::error!("Error exporting collection: {e}"),
                }
            }
        }
        collection_view::Message::ExportCollectionData(()) => {}
        collection_view::Message::ExportCollectionHar(idx) => {
            if let Some(col) = app.collection_view.collections.get(idx) {
                let requests =
                    crate::services::collection_service::get_requests(&app.db_conn, col.id, None)
                        .unwrap_or_default();
                let har_json = crate::export::har::export_collection_to_har(col, &requests);
                let col_name = col.name.clone();
                app.collection_view.update(msg);
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .add_filter("HTTP Archive (HAR)", &["har"])
                            .set_file_name(format!("{col_name}.har"))
                            .save_file()
                            .await;
                        if let Some(file_handle) = file {
                            let path = file_handle.path().to_path_buf();
                            let _ = tokio::fs::write(&path, har_json.as_bytes()).await;
                        }
                        None::<()>
                    },
                    |_: Option<_>| {
                        Message::CollectionMsg(
                            collection_view::Message::ExportCollectionHarData(()),
                        )
                    },
                );
            }
        }
        collection_view::Message::ExportCollectionHarData(()) => {}
        collection_view::Message::ExportCollectionOpenApi(idx) => {
            if let Some(col) = app.collection_view.collections.get(idx) {
                let folders =
                    crate::services::collection_service::get_folders(&app.db_conn, col.id)
                        .unwrap_or_default();
                let requests =
                    crate::services::collection_service::get_requests(&app.db_conn, col.id, None)
                        .unwrap_or_default();
                match crate::export::openapi::export_collection_to_openapi(col, &folders, &requests)
                {
                    Ok(json) => {
                        let col_name = col.name.clone();
                        app.collection_view.update(msg);
                        return Task::perform(
                            async move {
                                let file = rfd::AsyncFileDialog::new()
                                    .add_filter("OpenAPI Spec", &["json"])
                                    .set_file_name(format!("{col_name}.json"))
                                    .save_file()
                                    .await;
                                if let Some(file_handle) = file {
                                    let path = file_handle.path().to_path_buf();
                                    let _ = tokio::fs::write(&path, json.as_bytes()).await;
                                }
                                None::<()>
                            },
                            |_: Option<_>| {
                                Message::CollectionMsg(
                                    collection_view::Message::ExportCollectionOpenApiData(()),
                                )
                            },
                        );
                    }
                    Err(e) => log::error!("Error exporting OpenAPI: {e}"),
                }
            }
        }
        collection_view::Message::ExportCollectionOpenApiData(()) => {}
        collection_view::Message::ConfirmRenameCollection => {
            if let Some(idx) = app.collection_view.renaming_collection {
                let new_name = app.collection_view.rename_collection_value.clone();
                if let Some(col) = app.collection_view.collections.get(idx) {
                    match crate::services::collection_service::rename(&app.db_conn, col, &new_name)
                    {
                        Ok(()) => {
                            refresh_all_data(app);
                        }
                        Err(e) => log::error!("Error renaming collection: {e}"),
                    }
                }
            }
        }
        collection_view::Message::ConfirmRenameFolder => {
            if let Some(folder_id) = app.collection_view.renaming_folder {
                let new_name = app.collection_view.rename_folder_value.clone();
                match crate::services::collection_service::rename_folder(
                    &app.db_conn,
                    folder_id,
                    &new_name,
                ) {
                    Ok(()) => {
                        if let Some(folder) = app
                            .collection_view
                            .folders
                            .iter()
                            .find(|f| f.id == folder_id)
                        {
                            let col_id = folder.collection_id;
                            refresh_collection_data(app, col_id);
                        }
                    }
                    Err(e) => log::error!("Error renaming folder: {e}"),
                }
            }
        }
        collection_view::Message::ConfirmRenameRequest => {
            if let Some(req_id) = app.collection_view.renaming_request {
                let new_name = app.collection_view.rename_request_value.clone();
                match crate::services::collection_service::rename_request(
                    &app.db_conn,
                    req_id,
                    &new_name,
                ) {
                    Ok(()) => {
                        if let Some(req) =
                            app.collection_view.requests.iter().find(|r| r.id == req_id)
                        {
                            let col_id = req.collection_id;
                            refresh_collection_data(app, col_id);
                        }
                    }
                    Err(e) => log::error!("Error renaming request: {e}"),
                }
            }
        }
        collection_view::Message::ConfirmDeleteRequest(req_id) => {
            if let Some(req) = app
                .collection_view
                .requests
                .iter()
                .find(|r| r.id == req_id)
                .cloned()
            {
                let col_id = req.collection_id;
                let folder_id = req.folder_id;
                match crate::services::collection_service::delete_request_and_refresh(
                    &app.db_conn,
                    col_id,
                    folder_id,
                    req_id,
                ) {
                    Ok(_) => {
                        crate::services::collection_service::clear_saved_request_secrets(
                            &app.secret_store,
                            &req,
                        );
                        refresh_collection_data(app, col_id);
                    }
                    Err(e) => log::error!("Error deleting request: {e}"),
                }
            }
        }
        collection_view::Message::LoadRequest(req_id) => {
            load_collection_request(app, req_id);
        }
        collection_view::Message::SaveCurrentRequest | collection_view::Message::SaveRequestAs => {
            save_current_to_collection(app, matches!(msg, collection_view::Message::SaveRequestAs));
        }
        collection_view::Message::SaveCollectionVariables(col_idx) => {
            app.collection_view.update(msg.clone());
            if let Some(col) = app.collection_view.collections.get(col_idx) {
                let col_id = col.id;
                let variables = col.variables.clone();
                let secret_keys = col.secret_keys.clone();
                if let Err(e) = crate::services::collection_service::update_variables_secure(
                    &app.db_conn,
                    &app.secret_store,
                    col_id,
                    &variables,
                    &secret_keys,
                ) {
                    log::error!("Failed to save collection variables: {e}");
                }
            }
            return Task::none();
        }
        collection_view::Message::MoveRequestUp(req_id) => {
            if let Some(req) = app.collection_view.requests.iter().find(|r| r.id == req_id) {
                let req = req.clone();
                match crate::services::collection_service::move_up(&app.db_conn, &req) {
                    Ok(()) => {
                        refresh_collection_data(app, req.collection_id);
                    }
                    Err(e) => log::error!("Error moving request up: {e}"),
                }
            }
        }
        collection_view::Message::MoveRequestDown(req_id) => {
            if let Some(req) = app.collection_view.requests.iter().find(|r| r.id == req_id) {
                let req = req.clone();
                match crate::services::collection_service::move_down(&app.db_conn, &req) {
                    Ok(()) => {
                        refresh_collection_data(app, req.collection_id);
                    }
                    Err(e) => log::error!("Error moving request down: {e}"),
                }
            }
        }
        collection_view::Message::StartMoveToFolder(_req_id) => {
            app.collection_view.update(msg.clone());
            return Task::none();
        }
        collection_view::Message::MoveToFolder(req_id, target_folder_id) => {
            match crate::services::collection_service::move_to_folder(
                &app.db_conn,
                req_id,
                target_folder_id,
            ) {
                Ok(()) => {
                    if let Some(req) = app.collection_view.requests.iter().find(|r| r.id == req_id)
                    {
                        let col_id = req.collection_id;
                        app.collection_view.update(msg.clone());
                        refresh_collection_data(app, col_id);
                        return Task::none();
                    }
                    app.collection_view.update(msg.clone());
                }
                Err(e) => {
                    log::error!("Error moving request to folder: {e}");
                    app.collection_view.update(msg.clone());
                }
            }
        }
        collection_view::Message::CancelMoveToFolder => {
            app.collection_view.update(msg.clone());
            return Task::none();
        }
        collection_view::Message::RunCollection(idx) => {
            if let Some(col) = app.collection_view.collections.get(idx) {
                let col_id = col.id;
                let col_name = col.name.clone();
                let requests = match crate::persistence::database::get_collection_run_requests(
                    &app.db_conn,
                    col_id,
                ) {
                    Ok(requests) => requests,
                    Err(error) => {
                        app.toast_manager.error(error.to_string());
                        return Task::none();
                    }
                };
                if requests.is_empty() {
                    app.toast_manager
                        .warning("Collection has no requests to run");
                    return Task::none();
                }
                app.collection_view.update(msg);
                return Task::perform(async move { Some((col_id, col_name, requests)) }, |data| {
                    if let Some((id, name, reqs)) = data {
                        Message::CollectionRunnerMsg(
                            crate::ui::views::collection_runner::Message::StartRun(id, name, reqs),
                        )
                    } else {
                        Message::NoOp
                    }
                });
            }
        }
        _ => {}
    }
    app.collection_view.update(msg);
    Task::none()
}

fn refresh_collection_data(app: &mut AstraioApp, col_id: i32) {
    let folders =
        crate::services::collection_service::get_folders(&app.db_conn, col_id).unwrap_or_default();
    app.collection_view
        .sync_folders_for_collection(col_id, &folders);
    let reqs = crate::services::collection_service::get_requests(&app.db_conn, col_id, None)
        .unwrap_or_default();
    app.collection_view
        .sync_requests_for_collection(col_id, &reqs);
}

fn refresh_all_data(app: &mut AstraioApp) {
    let cols = crate::services::collection_service::get_all_secure(&app.db_conn, &app.secret_store)
        .unwrap_or_default();
    app.collection_view.sync_collections(&cols);

    let expanded_indices: Vec<usize> = app
        .collection_view
        .expanded_collections
        .iter()
        .enumerate()
        .filter_map(|(idx, &expanded)| if expanded { Some(idx) } else { None })
        .collect();

    for idx in expanded_indices {
        if let Some(col) = app.collection_view.collections.get(idx) {
            let col_id = col.id;
            refresh_collection_data(app, col_id);
        }
    }
}

fn load_collection_request(app: &mut AstraioApp, req_id: i32) {
    let req = match app.collection_view.requests.iter().find(|r| r.id == req_id) {
        Some(r) => r.clone(),
        None => return,
    };

    if req.body_type == crate::persistence::database::CollectionBodyType::Graphql {
        load_graphql_from_collection(app, &req);
        return;
    }

    let new_view = crate::services::request_restoration::build_view_from_collection_request(&req);
    // auth_data in SQLite is stripped; pull the secrets back from the keyring.
    let mut new_view = new_view;
    let identifier = new_view.request_config.request_keyring_id(req.id);
    if let Err(e) = app
        .secret_store
        .restore_auth_secrets("auth", &identifier, &mut new_view.auth)
    {
        log::warn!("Failed to restore auth secrets for request {}: {e}", req.id);
    }
    // Proxy credentials are stripped from config_json too.
    if req.config_json.is_some() && !new_view.request_config.inherit_network_settings {
        app.secret_store
            .restore_proxy_secrets(&identifier, &mut new_view.request_config);
    }
    if let Err(error) = crate::services::request_restoration::restore_collection_fields(
        &mut new_view,
        &app.secret_store,
        req.id,
    ) {
        app.toast_manager.warning(error.to_string());
    }
    if req.config_json.is_none() {
        new_view.request_config = app.global_config.request_config.clone();
    } else {
        new_view.request_config = new_view
            .request_config
            .effective(&app.global_config.request_config);
    }
    app.request_tabs.push(new_view);
    app.active_request_tab_index = app.request_tabs.len() - 1;
}

fn load_graphql_from_collection(
    app: &mut AstraioApp,
    req: &crate::persistence::database::CollectionRequest,
) {
    app.graphql_view.url_input = req.url.clone();

    let mut headers_editor = crate::ui::components::key_value_editor::KeyValueEditor::default();
    let entries: Vec<crate::ui::components::key_value_editor::KeyValueEntry> = req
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
    headers_editor.entries = entries;
    app.graphql_view.headers_editor = headers_editor;

    if let Some(body) = &req.body {
        if let Ok(graphql_request) =
            serde_json::from_str::<crate::protocols::graphql::GraphQLRequest>(body)
        {
            app.graphql_view.query_input =
                iced::widget::text_editor::Content::with_text(&graphql_request.query);
            if let Some(variables) = &graphql_request.variables {
                let vars_str = serde_json::to_string_pretty(variables).unwrap_or_default();
                app.graphql_view.variables_input =
                    iced::widget::text_editor::Content::with_text(&vars_str);
            }
            if let Some(op_name) = &graphql_request.operation_name {
                app.graphql_view.operation_name = op_name.clone();
            }
        } else {
            app.graphql_view.query_input = iced::widget::text_editor::Content::with_text(body);
        }
    }

    if let Some(data) = &req.auth_data {
        if data.starts_with('{') {
            if let Ok(auth) = serde_json::from_str::<crate::data::auth::Auth>(data) {
                app.graphql_view.auth = auth;
            }
        }
    }
    if let Err(e) = app.secret_store.restore_auth_secrets(
        "auth",
        &format!("req_{}", req.id),
        &mut app.graphql_view.auth,
    ) {
        log::warn!(
            "Failed to restore auth secrets for GraphQL request {}: {e}",
            req.id
        );
    }

    app.active_protocol = crate::ui::message::Protocol::GraphQL;
}

fn save_current_to_collection(app: &mut AstraioApp, save_as: bool) {
    use crate::persistence::database as db;
    let saved = if save_as {
        None
    } else if let Some(id) = app
        .request_tabs
        .get(app.active_request_tab_index)
        .and_then(|view| view.collection_request_id)
    {
        match db::get_collection_request_by_id(&app.db_conn, id) {
            Ok(Some(existing)) => Some(existing),
            Ok(None) => {
                app.toast_manager.warning(
                    "The original request was deleted. Select a destination and use Save As.",
                );
                return;
            }
            Err(error) => {
                app.toast_manager.error(error.to_string());
                return;
            }
        }
    } else {
        None
    };
    if saved.is_none() && app.collection_view.selected_item.is_none() {
        app.toast_manager
            .warning("Select a collection or folder to save this request.");
        return;
    }
    let col_id = match &app.collection_view.selected_item {
        Some(collection_view::TreeItemId::Collection(idx)) => {
            app.collection_view.collections.get(*idx).map(|c| c.id)
        }
        Some(collection_view::TreeItemId::Folder(folder_id)) => app
            .collection_view
            .folders
            .iter()
            .find(|f| f.id == *folder_id)
            .map(|f| f.collection_id),
        Some(collection_view::TreeItemId::Request(req_id)) => app
            .collection_view
            .requests
            .iter()
            .find(|r| r.id == *req_id)
            .map(|r| r.collection_id),
        None => app.collection_view.collections.first().map(|c| c.id),
    };

    let col_id = match saved.as_ref().map(|row| row.collection_id).or(col_id) {
        Some(id) => id,
        None => {
            match crate::services::collection_service::create_and_refresh(
                &app.db_conn,
                "My Collection",
            ) {
                Ok(cols) => {
                    if let Some(new_col) = cols.last() {
                        let new_id = new_col.id;
                        refresh_all_data(app);
                        new_id
                    } else {
                        return;
                    }
                }
                Err(e) => {
                    log::error!("Failed to create default collection: {e}");
                    return;
                }
            }
        }
    };

    let folder_id = match &app.collection_view.selected_item {
        Some(collection_view::TreeItemId::Folder(folder_id)) => Some(*folder_id),
        Some(collection_view::TreeItemId::Request(req_id)) => app
            .collection_view
            .requests
            .iter()
            .find(|r| r.id == *req_id)
            .and_then(|r| r.folder_id),
        _ => None,
    };

    let view = match app.request_tabs.get(app.active_request_tab_index) {
        Some(v) => v,
        None => return,
    };

    let request = match view.clone_for_send().build_without_auth() {
        Ok(r) => r,
        Err(_) => return,
    };
    let auth_type = match &view.auth {
        crate::data::auth::Auth::BearerToken(_) => {
            crate::persistence::database::CollectionAuthType::Bearer
        }
        crate::data::auth::Auth::Basic { .. } => {
            crate::persistence::database::CollectionAuthType::Basic
        }
        crate::data::auth::Auth::ApiKey { .. } => {
            crate::persistence::database::CollectionAuthType::ApiKey
        }
        crate::data::auth::Auth::Digest { .. } => {
            crate::persistence::database::CollectionAuthType::Digest
        }
        crate::data::auth::Auth::OAuth2(_) => {
            crate::persistence::database::CollectionAuthType::Oauth2
        }
        crate::data::auth::Auth::None => crate::persistence::database::CollectionAuthType::None,
    };
    let auth_data = match &view.auth {
        crate::data::auth::Auth::None => None,
        auth => auth.to_safe_json().ok(),
    };

    if reqwest::Url::parse(&request.url)
        .is_ok_and(|url| !url.username().is_empty() || url.password().is_some())
    {
        app.toast_manager
            .warning("Move credentials from the URL to the Auth tab before saving this request.");
        return;
    }
    let mut params = crate::ui::views::http_request_view::builders::query_pairs(&request.url);

    let body_type = match view.body_type {
        crate::ui::views::http_request_view::BodyType::Multipart => {
            crate::persistence::database::CollectionBodyType::Multipart
        }
        crate::ui::views::http_request_view::BodyType::FormUrlencoded => {
            crate::persistence::database::CollectionBodyType::FormUrlencoded
        }
        crate::ui::views::http_request_view::BodyType::Text => match view.request_content_type {
            crate::ui::views::http_request_view::ContentType::Json => db::CollectionBodyType::Json,
            crate::ui::views::http_request_view::ContentType::Xml => db::CollectionBodyType::Xml,
            crate::ui::views::http_request_view::ContentType::Html => db::CollectionBodyType::Html,
            crate::ui::views::http_request_view::ContentType::Text => db::CollectionBodyType::Text,
        },
    };

    let redacted_url = crate::persistence::redact::redact_url(&view.url_input);
    let name = format!(
        "{} {}",
        request.method,
        redacted_url.chars().take(40).collect::<String>()
    );

    let scripts_json = view
        .parse_scripts_from_editors()
        .ok()
        .and_then(|s| s.to_json().ok());

    // Proxy credentials (auth password and user:pass@ URLs) live in the OS
    // keyring; never let them reach SQLite. `redact_json` is a backstop.
    let mut proxy_secrets = view.request_config.clone();
    let mut stored_config = view.request_config.clone();
    stored_config.inherit_network_settings = false;
    stored_config.keyring_revision = Some(format!("{:032x}", rand::random::<u128>()));
    stored_config.strip_embedded_proxy_credentials();
    stored_config.strip_proxy_password();
    let config_json = match serde_json::to_string(&stored_config) {
        Ok(config) => Some(crate::persistence::redact::redact_json(&config)),
        Err(error) => {
            app.toast_manager
                .error(format!("Request could not be saved: {error}"));
            return;
        }
    };

    let mut secret_fields = Vec::new();
    let mut put_secret = |value: &str| {
        let key = format!("{:032x}", rand::random::<u128>());
        secret_fields.push((key.clone(), value.to_owned()));
        format!(
            "{}{key}",
            crate::services::request_restoration::SECRET_FIELD_PREFIX
        )
    };
    let mut editable_url = view.url_input.clone();
    let sensitive_keys: Vec<_> = params
        .iter()
        .map(|(key, _)| key.as_str())
        .filter(|key| {
            crate::persistence::redact::is_sensitive_query_name(key)
                || view
                    .params_editor
                    .entries
                    .iter()
                    .any(|entry| entry.secret && entry.key == *key)
        })
        .map(str::to_owned)
        .collect();
    if !sensitive_keys.is_empty() {
        let (address, fragment) = editable_url.split_once('#').unwrap_or((&editable_url, ""));
        if let Some((base, _)) = address.split_once('?') {
            let mut value = base.to_string();
            if editable_url.contains('#') {
                value.push('#');
                value.push_str(fragment);
            }
            editable_url = value;
        }
        for (key, value) in &mut params {
            if sensitive_keys.contains(key) {
                *value = put_secret(value);
            }
        }
    }
    let mut headers = request.headers;
    for header in view
        .headers_editor
        .entries
        .iter()
        .filter(|header| header.secret && !header.key.is_empty())
    {
        if let Some((_, value)) = headers
            .iter_mut()
            .find(|(name, value)| name.eq_ignore_ascii_case(&header.key) && *value == header.value)
        {
            *value = put_secret(value);
        }
    }
    let fields = db::SaveRequestParams {
        collection_id: col_id,
        folder_id,
        name,
        method: request.method.to_string(),
        url: editable_url,
        // `build_request()` injects Authorization / X-Api-Key headers from
        // the auth panel. The auth secret itself is persisted separately
        // (keyring) and re-injected on load, so the derived header must not
        // be stored in SQLite.
        headers,
        body: if matches!(
            body_type,
            crate::persistence::database::CollectionBodyType::Multipart
        ) {
            serde_json::to_string(&request.multipart_fields).ok()
        } else {
            request.body
        },
        body_type,
        auth_type,
        auth_data,
        params,
        config_json,
        scripts: scripts_json,
    };
    let result = (|| -> Result<i32, crate::error::AppError> {
        let transaction = app.db_conn.unchecked_transaction()?;
        let id = if let Some(previous) = &saved {
            db::update_collection_request(&transaction, previous.id, &fields)?;
            previous.id
        } else {
            db::save_collection_request(&transaction, &fields)?.id
        };
        let identifier = stored_config.request_keyring_id(id);
        let write_secrets = (|| -> Result<(), crate::error::AppError> {
            app.secret_store
                .store_auth_secrets("auth", &identifier, &view.auth)?;
            if (proxy_secrets.proxy_password().is_some()
                || proxy_secrets.has_embedded_proxy_credentials())
                && app
                    .secret_store
                    .store_proxy_secrets(&identifier, &mut proxy_secrets)
                    != 0
            {
                return Err(crate::error::AppError::Io(
                    "Could not save the proxy credentials to the system keyring.".to_owned(),
                ));
            }
            for (key, value) in &secret_fields {
                app.secret_store
                    .store_secret("request_field", &identifier, key, value)?;
            }
            transaction.commit()?;
            Ok(())
        })();
        if let Err(error) = write_secrets {
            let keys: Vec<_> = secret_fields.into_iter().map(|(key, _)| key).collect();
            app.secret_store
                .delete_named_secrets("request_field", &identifier, &keys);
            app.secret_store.delete_request_secrets(&identifier);
            return Err(error);
        }
        Ok(id)
    })();

    match result {
        Ok(id) => {
            if let Some(previous) = &saved {
                crate::services::collection_service::clear_saved_request_secrets(
                    &app.secret_store,
                    previous,
                );
            }
            if let Some(view) = app.request_tabs.get_mut(app.active_request_tab_index) {
                view.collection_request_id = Some(id);
            }
            app.toast_manager.success("Request saved");
            refresh_collection_data(app, col_id);
        }
        Err(error) => {
            app.toast_manager
                .error(format!("Request could not be saved: {error}"));
        }
    }
}
