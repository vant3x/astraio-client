use crate::ui::app::AstraioApp;
use crate::ui::message::Message;
use crate::ui::views::environment_manager;
use iced::Task;
use std::fmt::Write;

pub fn handle_message(app: &mut AstraioApp, msg: environment_manager::Message) -> Task<Message> {
    if let environment_manager::Message::ConfirmDeleteEnvironment(id) = msg {
        if app.env_manager_view.pending_delete_environment != Some(id) {
            return Task::none();
        }
    }
    app.env_manager_view.update(msg.clone());
    match msg {
        environment_manager::Message::CreateEnvironment => {
            let name = app.env_manager_view.new_environment_name.trim();
            if name.is_empty() {
                return Task::none();
            }
            match crate::services::environment_service::create_and_refresh_secure(
                &app.db_conn,
                &app.secret_store,
                name,
            ) {
                Ok((id, environments)) => {
                    refresh_environments(app, environments);
                    app.env_manager_view.new_environment_name.clear();
                    app.env_manager_view
                        .update(environment_manager::Message::SelectEnvironment(id));
                    app.toast_manager.success("Environment created");
                }
                Err(e) => app
                    .toast_manager
                    .error(format!("Could not create environment: {e}")),
            }
        }
        environment_manager::Message::SaveEnvironment => {
            if let Some(env) = &app.env_manager_view.selected_environment {
                match crate::services::environment_service::save_and_refresh_secure(
                    &app.db_conn,
                    &app.secret_store,
                    env,
                ) {
                    Ok(environments) => {
                        let id = env.id;
                        refresh_environments(app, environments);
                        app.env_manager_view
                            .update(environment_manager::Message::SelectEnvironment(id));
                        app.toast_manager.success("Environment saved");
                    }
                    Err(e) => app
                        .toast_manager
                        .error(format!("Could not save environment: {e}")),
                }
            }
        }
        environment_manager::Message::ConfirmDeleteEnvironment(id) => {
            match crate::services::environment_service::delete_and_refresh_secure(
                &app.db_conn,
                &app.secret_store,
                id,
            ) {
                Ok(environments) => {
                    refresh_environments(app, environments);
                    app.env_manager_view
                        .update(environment_manager::Message::SelectEnvironment(id));
                    app.toast_manager.success("Environment deleted");
                }
                Err(e) => app
                    .toast_manager
                    .error(format!("Could not delete environment: {e}")),
            }
        }
        environment_manager::Message::LoadEnvFile => {
            return Task::perform(
                async {
                    let file = rfd::AsyncFileDialog::new().pick_file().await;
                    if let Some(file_handle) = file {
                        let data = file_handle.read().await;
                        let mut vars = Vec::new();
                        if let Ok(content) = std::str::from_utf8(&data) {
                            for line in content.lines() {
                                let trimmed_line = line.trim();
                                if trimmed_line.starts_with('#') || trimmed_line.is_empty() {
                                    continue;
                                }
                                if let Some((key, value)) = trimmed_line.split_once('=') {
                                    vars.push((key.trim().to_string(), value.trim().to_string()));
                                }
                            }
                        }
                        Some(vars)
                    } else {
                        None
                    }
                },
                Message::EnvFileLoaded,
            );
        }
        environment_manager::Message::ExportEnvFile => {
            if let Some(env) = &app.env_manager_view.selected_environment {
                let mut content = String::new();
                let _ = writeln!(content, "# Environment: {}", env.name);
                if let Some(endpoint) = &env.default_endpoint {
                    let _ = writeln!(content, "BASE_URL={endpoint}");
                }
                content.push('\n');
                for (key, value) in &env.variables {
                    let _ = writeln!(content, "{key}={value}");
                }
                let env_name = env.name.clone();
                let content_clone = content.clone();
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .add_filter("Env file", &["env"])
                            .set_file_name(format!("{env_name}.env"))
                            .save_file()
                            .await;
                        if let Some(file_handle) = file {
                            let path = file_handle.path().to_path_buf();
                            let _ = tokio::fs::write(&path, content_clone.as_bytes()).await;
                            Some(content_clone)
                        } else {
                            None
                        }
                    },
                    Message::EnvFileExported,
                );
            }
            return Task::none();
        }
        environment_manager::Message::Close => {
            app.current_view = crate::ui::message::View::Main;
        }
        _ => (),
    }
    Task::none()
}

pub fn handle_file_loaded(
    app: &mut AstraioApp,
    vars: Option<Vec<(String, String)>>,
) -> Task<Message> {
    if let Some(vars) = vars {
        app.env_manager_view
            .update(environment_manager::Message::UpdateVariables(vars));
    }
    Task::none()
}

fn refresh_environments(
    app: &mut AstraioApp,
    environments: Vec<crate::persistence::database::Environment>,
) {
    if let Some(active) = &app.active_environment {
        app.active_environment = environments.iter().find(|env| env.id == active.id).cloned();
    }
    app.env_manager_view.environments = environments.clone();
    app.environments = environments;
}
