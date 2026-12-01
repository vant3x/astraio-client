use super::{BodyType, ContentType, HttpRequestView, MultipartEntry};
#[cfg(test)]
use crate::data::auth::Auth;
use crate::error::AppError;
use crate::http_client::request::{MultipartField, MultipartValue};
#[cfg(test)]
use crate::persistence::database::Environment;
use crate::services::request_execution::{RequestBody, RequestDraft, RequestField, RunVariables};
#[cfg(test)]
use iced::widget::text_editor;

pub(crate) use crate::services::request_execution::{append_query, query_pairs};

impl HttpRequestView {
    pub fn clone_for_send(&self) -> RequestDraft {
        let field = |entry: &crate::ui::components::key_value_editor::KeyValueEntry| RequestField {
            name: entry.key.clone(),
            value: entry.value.clone(),
            secret: entry.secret,
        };
        let body = match self.body_type {
            BodyType::Text => {
                let content_type = match self.request_content_type {
                    ContentType::Json => "application/json",
                    ContentType::Text => "text/plain",
                    ContentType::Html => "text/html",
                    ContentType::Xml => "application/xml",
                };
                let text = self.body_input.text();
                RequestBody::Text((!text.trim().is_empty()).then_some(text), content_type)
            }
            BodyType::FormUrlencoded => RequestBody::Form(
                self.form_entries
                    .iter()
                    .map(|entry| (entry.name.clone(), entry.value.clone()))
                    .collect(),
            ),
            BodyType::Multipart => RequestBody::Multipart(
                self.multipart_entries
                    .iter()
                    .map(|entry| MultipartField {
                        name: entry.name.clone(),
                        value: if entry.is_file {
                            MultipartValue::File {
                                path: entry.value.clone(),
                                filename: entry.filename.clone(),
                            }
                        } else {
                            MultipartValue::Text(entry.value.clone())
                        },
                    })
                    .collect(),
            ),
        };
        RequestDraft {
            url: self.url_input.clone(),
            method: self.method.clone(),
            body,
            auth: self.auth.clone(),
            headers: self.headers_editor.entries.iter().map(field).collect(),
            params: self.params_editor.entries.iter().map(field).collect(),
            config: self.request_config.clone(),
            scripts: self.scripts.clone(),
        }
    }
}

impl HttpRequestView {
    pub fn restore_multipart(&mut self, fields: &[MultipartField]) {
        self.multipart_entries = fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let (value, is_file, filename) = match &field.value {
                    MultipartValue::Text(t) => (t.clone(), false, None),
                    MultipartValue::File { path, filename } => {
                        (path.clone(), true, filename.clone())
                    }
                };
                MultipartEntry {
                    id: i,
                    name: field.name.clone(),
                    value,
                    is_file,
                    filename,
                }
            })
            .collect();
        self.multipart_next_id = fields.len();
    }

    #[cfg(test)]
    pub fn apply_environment(&mut self, env: &Environment) {
        for (key, value) in &env.variables {
            let placeholder = format!("{{{{{key}}}}}");
            self.url_input = self.url_input.replace(&placeholder, value);

            let new_body = self.body_input.text().replace(&placeholder, value);
            self.body_input = text_editor::Content::with_text(&new_body);

            for entry in &mut self.headers_editor.entries {
                entry.value = entry.value.replace(&placeholder, value);
            }
            for entry in &mut self.params_editor.entries {
                entry.value = entry.value.replace(&placeholder, value);
            }

            match &mut self.auth {
                Auth::BearerToken(token) => {
                    *token = token.replace(&placeholder, value);
                }
                Auth::Basic { user, pass } => {
                    *user = user.replace(&placeholder, value);
                    *pass = pass.replace(&placeholder, value);
                }
                Auth::ApiKey {
                    key, value: val, ..
                } => {
                    *key = key.replace(&placeholder, value);
                    *val = val.replace(&placeholder, value);
                }
                Auth::Digest { user, pass } => {
                    *user = user.replace(&placeholder, value);
                    *pass = pass.replace(&placeholder, value);
                }
                Auth::OAuth2(config) => {
                    config.auth_url = config.auth_url.replace(&placeholder, value);
                    config.token_url = config.token_url.replace(&placeholder, value);
                    config.device_auth_url = config.device_auth_url.replace(&placeholder, value);
                    config.client_id = config.client_id.replace(&placeholder, value);
                    config.client_secret = config.client_secret.replace(&placeholder, value);
                    config.scopes = config.scopes.replace(&placeholder, value);
                    config.redirect_uri = config.redirect_uri.replace(&placeholder, value);
                    config.access_token = config.access_token.replace(&placeholder, value);
                    config.refresh_token = config.refresh_token.replace(&placeholder, value);
                }
                Auth::None => {}
            }
        }
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub fn has_unresolved_variables(&self) -> Vec<String> {
        let mut unresolved = Vec::new();
        let check = |s: &str| -> Vec<String> {
            let mut vars = Vec::new();
            let mut remaining = s;
            while let Some(start) = remaining.find("{{") {
                if let Some(end) = remaining[start + 2..].find("}}") {
                    let var_name = &remaining[start + 2..start + 2 + end];
                    vars.push(var_name.to_string());
                    remaining = &remaining[start + 2 + end + 2..];
                } else {
                    break;
                }
            }
            vars
        };

        unresolved.extend(check(&self.url_input));
        for entry in &self.headers_editor.entries {
            unresolved.extend(check(&entry.value));
        }
        for entry in &self.params_editor.entries {
            unresolved.extend(check(&entry.value));
        }
        unresolved.sort();
        unresolved.dedup();
        unresolved
    }

    pub fn build_request(&self) -> Result<crate::http_client::request::HttpRequest, AppError> {
        self.clone_for_send().prepare(&RunVariables::default())
    }
}
