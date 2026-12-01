use crate::persistence::database::Environment;
use crate::ui::components::key_value_editor::{self, KeyValueEditor};
use crate::ui::theme;
use iced::{
    widget::{
        button, column, container, pick_list, responsive, row, rule, scrollable, text, text_input,
        Space,
    },
    Alignment, Element, Length,
};
use iced_fonts::lucide;

#[derive(Debug, Clone)]
pub enum Message {
    SelectEnvironment(i32),
    EnvironmentNameChanged(String),
    DefaultEndpointChanged(String),
    NewEnvironmentNameChanged(String),
    VariablesEditor(key_value_editor::Message),
    UpdateVariables(Vec<(String, String)>),
    CreateEnvironment,
    SaveEnvironment,
    RequestDeleteEnvironment(i32),
    ConfirmDeleteEnvironment(i32),
    CancelDeleteEnvironment,
    LoadEnvFile,
    ExportEnvFile,
    Close,
}

#[derive(Debug, Clone)]
pub struct EnvironmentManagerView {
    pub environments: Vec<Environment>,
    pub selected_environment: Option<Environment>,
    pub new_environment_name: String,
    pub variables_editor: KeyValueEditor,
    pub pending_delete_environment: Option<i32>,
}

impl EnvironmentManagerView {
    pub fn new(environments: Vec<Environment>) -> Self {
        Self {
            environments,
            selected_environment: None,
            new_environment_name: String::new(),
            variables_editor: KeyValueEditor::new("Add Variable".to_string()),
            pending_delete_environment: None,
        }
    }

    pub fn update(&mut self, message: Message) {
        match message {
            Message::SelectEnvironment(id) => {
                self.selected_environment =
                    self.environments.iter().find(|env| env.id == id).cloned();
                self.pending_delete_environment = None;
                self.variables_editor
                    .replace_entries(self.selected_environment.iter().flat_map(|env| {
                        env.variables.iter().map(|(key, value)| {
                            (key.clone(), value.clone(), env.secret_keys.contains(key))
                        })
                    }));
            }
            Message::EnvironmentNameChanged(name) => {
                if let Some(env) = &mut self.selected_environment {
                    env.name = name;
                }
            }
            Message::DefaultEndpointChanged(url) => {
                if let Some(env) = &mut self.selected_environment {
                    env.default_endpoint = Some(url);
                }
            }
            Message::NewEnvironmentNameChanged(name) => {
                self.new_environment_name = name;
            }
            Message::UpdateVariables(new_vars) => {
                for (key, value) in new_vars {
                    if let Some(entry) = self
                        .variables_editor
                        .entries
                        .iter_mut()
                        .find(|e| e.key == key)
                    {
                        entry.value = value;
                    } else {
                        self.variables_editor.push_entry(key, value, false);
                    }
                }
            }
            Message::VariablesEditor(msg) => self.variables_editor.update(msg),
            Message::CreateEnvironment => {
                // This message is handled in app.rs
            }
            Message::SaveEnvironment => {
                if let Some(env) = &mut self.selected_environment {
                    env.variables = self
                        .variables_editor
                        .entries
                        .iter()
                        .map(|e| (e.key.clone(), e.value.clone()))
                        .collect();
                    env.secret_keys = self
                        .variables_editor
                        .entries
                        .iter()
                        .filter(|e| e.secret && !e.key.is_empty())
                        .map(|e| e.key.clone())
                        .collect();
                }
            }
            Message::RequestDeleteEnvironment(env_id) => {
                self.pending_delete_environment = Some(env_id);
            }
            Message::ConfirmDeleteEnvironment(_) => {}
            Message::CancelDeleteEnvironment => {
                self.pending_delete_environment = None;
            }
            Message::LoadEnvFile => {
                // This message is handled in app.rs
            }
            Message::ExportEnvFile => {
                // This message is handled in app.rs
            }
            Message::Close => {}
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let header = container(
            row![
                button(
                    row![lucide::arrow_left().size(14), text("Back").size(13)]
                        .spacing(6)
                        .align_y(Alignment::Center)
                )
                .padding([7, 10])
                .style(theme::secondary_button)
                .on_press(Message::Close),
                text("Environments").size(20).font(theme::heading_font()),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([10, 16])
        .style(theme::chrome);

        column![
            header,
            rule::horizontal(1).style(theme::divider),
            responsive(|size| self.workspace(size.width)),
        ]
        .height(Length::Fill)
        .into()
    }

    fn workspace(&self, width: f32) -> Element<'_, Message> {
        let environments = pick_list(
            &self.environments[..],
            self.selected_environment.as_ref(),
            |environment| Message::SelectEnvironment(environment.id),
        )
        .placeholder("Select an environment")
        .text_size(13)
        .width(Length::Fill)
        .padding([8, 10])
        .style(theme::picker);

        let can_create = !self.new_environment_name.trim().is_empty();
        let create = container(
            column![
                text("New environment").size(15).font(theme::heading_font()),
                row![
                    text_input("Environment name", &self.new_environment_name)
                        .on_input(Message::NewEnvironmentNameChanged)
                        .on_submit_maybe(can_create.then_some(Message::CreateEnvironment))
                        .size(13)
                        .padding([8, 10])
                        .style(theme::field),
                    button(text("Create").size(13))
                        .on_press_maybe(can_create.then_some(Message::CreateEnvironment))
                        .padding([8, 13])
                        .style(theme::action_button),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(14)
        .style(theme::card);

        let selector = container(
            column![
                text("Saved environments")
                    .size(15)
                    .font(theme::heading_font()),
                environments,
            ]
            .spacing(8),
        )
        .padding(14)
        .width(Length::Fill)
        .style(theme::card);
        let mut sidebar = column![].spacing(12).width(Length::Fill);
        if !self.environments.is_empty() {
            sidebar = sidebar.push(selector);
        }
        sidebar = sidebar.push(create);

        let editor = if self.selected_environment.is_some() {
            container(self.environment_details()).padding(14)
        } else {
            let detail = if self.environments.is_empty() {
                "Create an environment to reuse variables across requests."
            } else {
                "Choose a saved environment to edit its endpoint and variables."
            };
            container(
                column![
                    lucide::layers().size(20),
                    text(if self.environments.is_empty() {
                        "No environments yet"
                    } else {
                        "No environment selected"
                    })
                    .size(14)
                    .font(theme::heading_font()),
                    text(detail).size(12).style(theme::muted_text),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .padding(22)
            .center_x(Length::Fill)
        }
        .width(Length::Fill)
        .style(theme::card);

        let body: Element<'_, Message> = if width >= 940.0 {
            row![sidebar.width(286), editor].spacing(12).into()
        } else {
            column![sidebar, editor].spacing(12).into()
        };
        scrollable(
            container(
                container(body)
                    .width(Length::Fill)
                    .max_width(if width >= 940.0 { 1140 } else { 780 })
                    .padding(16),
            )
            .center_x(Length::Fill),
        )
        .height(Length::Fill)
        .into()
    }

    fn environment_details(&self) -> Element<'_, Message> {
        let Some(env) = &self.selected_environment else {
            return Space::new().into();
        };
        let delete: Element<'_, Message> = if self.pending_delete_environment == Some(env.id) {
            row![
                button(text("Confirm delete").size(13))
                    .style(button::danger)
                    .on_press(Message::ConfirmDeleteEnvironment(env.id)),
                button(text("Cancel").size(13))
                    .style(theme::secondary_button)
                    .on_press(Message::CancelDeleteEnvironment),
            ]
            .spacing(6)
            .into()
        } else {
            button(
                row![lucide::trash().size(13), text("Delete").size(13)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .style(theme::secondary_button)
            .on_press(Message::RequestDeleteEnvironment(env.id))
            .into()
        };

        column![
            text("Edit environment")
                .size(15)
                .font(theme::heading_font()),
            column![
                text("Name").size(12).style(theme::muted_text),
                text_input("Environment name", &env.name)
                    .on_input(Message::EnvironmentNameChanged)
                    .size(13)
                    .padding([8, 10])
                    .style(theme::field),
            ]
            .spacing(5),
            column![
                text("Default endpoint URL")
                    .size(12)
                    .style(theme::muted_text),
                text_input(
                    "https://api.example.com",
                    env.default_endpoint.as_deref().unwrap_or("")
                )
                .on_input(Message::DefaultEndpointChanged)
                .size(13)
                .padding([8, 10])
                .style(theme::field),
            ]
            .spacing(5),
            rule::horizontal(1).style(theme::divider),
            text("Variables").size(14).font(theme::heading_font()),
            text("Reference a variable with {{name}}.")
                .size(12)
                .style(theme::muted_text),
            self.variables_editor.view().map(Message::VariablesEditor),
            row![
                button(text("Save").size(13))
                    .style(theme::action_button)
                    .on_press_maybe(
                        (!env.name.trim().is_empty()).then_some(Message::SaveEnvironment)
                    ),
                button(text("Load .env").size(13))
                    .style(theme::secondary_button)
                    .on_press(Message::LoadEnvFile),
                button(text("Export .env").size(13))
                    .style(theme::secondary_button)
                    .on_press(Message::ExportEnvFile),
                delete,
            ]
            .width(Length::Fill)
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ]
        .spacing(10)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_imported_and_new_variables_have_independent_rows() {
        let mut view = EnvironmentManagerView::new(vec![Environment {
            id: 1,
            name: "Development".to_owned(),
            variables: vec![("token".to_owned(), "existing".to_owned())],
            secret_keys: vec!["token".to_owned()],
            default_endpoint: None,
        }]);
        view.update(Message::SelectEnvironment(1));
        view.update(Message::UpdateVariables(vec![(
            "region".to_owned(),
            "imported".to_owned(),
        )]));
        view.update(Message::VariablesEditor(
            key_value_editor::Message::AddEntry,
        ));

        let entries = &view.variables_editor.entries;
        assert!(entries[0].secret);
        let new_id = entries[2].id;
        view.update(Message::VariablesEditor(
            key_value_editor::Message::EntryValueChanged(new_id, "new".to_owned()),
        ));
        let entries = &view.variables_editor.entries;
        assert_eq!(entries[0].value, "existing");
        assert_eq!(entries[1].value, "imported");
        assert_eq!(entries[2].value, "new");
    }
}
