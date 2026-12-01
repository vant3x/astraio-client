use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::http_client::config::RequestConfig;
use crate::http_client::request::{MultipartField, MultipartValue};
use crate::persistence::{
    database::{
        self, Collection, CollectionBodyType, CollectionFolder, CollectionRequest,
        SaveRequestParams,
    },
    redact,
};
use crate::services::{collection_service, request_restoration, secret_store::SecretStore};

const FORMAT_VERSION: u32 = 1;

#[derive(Deserialize, Serialize)]
pub(crate) struct CollectionFile {
    #[serde(default = "format_version")]
    pub format_version: u32,
    pub collection: Collection,
    #[serde(default)]
    pub folders: Vec<CollectionFolder>,
    pub requests: Vec<CollectionRequest>,
}

fn format_version() -> u32 {
    FORMAT_VERSION
}

pub(crate) struct ImportReport {
    pub name: String,
    pub request_count: usize,
    pub warnings: Vec<String>,
}

pub(crate) fn export(
    conn: &Connection,
    store: &SecretStore,
    id: i32,
) -> Result<CollectionFile, AppError> {
    let collection = database::get_collection_by_id(conn, id)?
        .ok_or_else(|| AppError::Validation(format!("Collection {id} not found")))?;
    let mut file = CollectionFile {
        format_version: FORMAT_VERSION,
        collection,
        folders: database::get_folders(conn, id)?,
        requests: database::get_all_collection_requests(conn, id)?,
    };
    file.redact(Some(store))?;
    Ok(file)
}

pub(crate) fn import(
    conn: &Connection,
    store: &SecretStore,
    input: &str,
    name: Option<String>,
) -> Result<ImportReport, AppError> {
    let value: serde_json::Value = serde_json::from_str(input)
        .map_err(|e| AppError::Parse(format!("Invalid collection JSON: {e}")))?;
    let postman = value.get("info").is_some() && value.get("item").is_some();
    let (mut file, warnings) = if postman {
        crate::import::postman::parse_collection(value)?
    } else if value.get("collection").is_some() && value.get("requests").is_some() {
        let file: CollectionFile = serde_json::from_value(value)
            .map_err(|e| AppError::Parse(format!("Invalid AstraIO collection: {e}")))?;
        if file.format_version != FORMAT_VERSION {
            return Err(AppError::Validation(format!(
                "Unsupported AstraIO collection version {}",
                file.format_version
            )));
        }
        (file, Vec::new())
    } else {
        return Err(AppError::Validation(
            "Unsupported collection format. Choose an AstraIO export or a Postman v2 collection."
                .into(),
        ));
    };
    if let Some(name) = name {
        file.collection.name = name;
    }
    if file.collection.name.trim().is_empty() {
        return Err(AppError::Validation("Collection name is empty".into()));
    }

    // Postman credentials can be imported into the keyring. Native files are
    // portable descriptions and never populate the destination's keyring.
    file.mark_referenced_secrets();
    let mut credentials = ImportedCredentials::default();
    if postman {
        credentials.variables.extend(
            file.collection
                .variables
                .iter()
                .filter(|(name, value)| {
                    file.collection.secret_keys.contains(name) && literal_secret(value)
                })
                .cloned(),
        );
        for (index, request) in file.requests.iter().enumerate() {
            if let Some(auth) = request_restoration::collection_auth(
                &request.auth_type,
                request.auth_data.as_deref(),
            )
            .filter(|auth| {
                auth.secret_values()
                    .iter()
                    .any(|value| literal_secret(value))
            }) {
                credentials.auth.insert(index, auth);
            }
        }
    }
    let secrets = file.redact(None)?;
    let warnings = warnings
        .into_iter()
        .map(|warning| redact::redact_secret_values(&warning, &secrets))
        .collect();
    let transaction = conn.unchecked_transaction()?;
    let mut collection = database::create_collection(
        &transaction,
        &file.collection.name,
        file.collection.description.as_deref(),
    )?;
    collection.variables = file.collection.variables;
    collection.secret_keys = file.collection.secret_keys;
    database::update_collection(&transaction, &collection)?;

    let folders = import_folders(&transaction, collection.id, file.folders)?;
    let request_count = file.requests.len();
    let mut saved_auth = Vec::new();
    let collection_identifier = collection_service::secret_identifier(&collection);
    let result = (|| -> Result<(), AppError> {
        for (key, value) in &credentials.variables {
            store.store_secret("collection", &collection_identifier, key, value)?;
        }
        for (index, request) in file.requests.into_iter().enumerate() {
            let folder_id = request
                .folder_id
                .map(|id| {
                    folders.get(&id).copied().ok_or_else(|| {
                        AppError::Validation("A request refers to a missing folder".into())
                    })
                })
                .transpose()?;
            let auth = credentials.auth.remove(&index);
            let mut config: RequestConfig = request
                .config_json
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?
                .unwrap_or_else(|| RequestConfig {
                    inherit_network_settings: true,
                    ..Default::default()
                });
            config.keyring_revision = Some(format!("{:032x}", rand::random::<u128>()));
            let config_json = Some(serde_json::to_string(&config)?);
            let row = database::save_collection_request(
                &transaction,
                &SaveRequestParams {
                    collection_id: collection.id,
                    folder_id,
                    name: request.name,
                    method: request.method,
                    url: request.url,
                    headers: request.headers,
                    body: request.body,
                    body_type: request.body_type,
                    auth_type: request.auth_type,
                    auth_data: request.auth_data,
                    params: request.params,
                    config_json,
                    scripts: request.scripts,
                },
            )?;
            transaction.execute(
                "UPDATE collection_requests SET sort_order = ?1 WHERE id = ?2",
                params![request.sort_order, row.id],
            )?;
            if let Some(auth) = auth {
                let identifier = config.request_keyring_id(row.id);
                saved_auth.push(identifier.clone());
                store.store_auth_secrets("auth", &identifier, &auth)?;
            }
        }
        transaction.commit()?;
        Ok(())
    })();
    if let Err(error) = result {
        for (key, _) in &credentials.variables {
            let _ = store.delete_secret("collection", &collection_identifier, key);
        }
        for identifier in saved_auth {
            store.delete_request_secrets(&identifier);
        }
        return Err(error);
    }
    Ok(ImportReport {
        name: collection.name,
        request_count,
        warnings,
    })
}

#[derive(Default)]
struct ImportedCredentials {
    variables: Vec<(String, String)>,
    auth: HashMap<usize, crate::data::auth::Auth>,
}

fn import_folders(
    conn: &Connection,
    collection_id: i32,
    folders: Vec<CollectionFolder>,
) -> Result<HashMap<i32, i32>, AppError> {
    let mut children: HashMap<Option<i32>, Vec<CollectionFolder>> = HashMap::new();
    let count = folders.len();
    for folder in folders {
        children
            .entry(folder.parent_folder_id)
            .or_default()
            .push(folder);
    }
    let mut ids = HashMap::new();
    let mut pending = vec![(None, None)];
    while let Some((old_parent, new_parent)) = pending.pop() {
        for folder in children.remove(&old_parent).unwrap_or_default() {
            let new = database::create_folder(conn, collection_id, &folder.name, new_parent)?;
            conn.execute(
                "UPDATE collection_folders SET sort_order = ?1 WHERE id = ?2",
                params![folder.sort_order, new.id],
            )?;
            if ids.insert(folder.id, new.id).is_some() {
                return Err(AppError::Validation(
                    "Duplicate collection folder ID".into(),
                ));
            }
            pending.push((Some(folder.id), Some(new.id)));
        }
    }
    if ids.len() != count {
        return Err(AppError::Validation(
            "The collection has missing or cyclic folder references".into(),
        ));
    }
    Ok(ids)
}

impl CollectionFile {
    fn mark_referenced_secrets(&mut self) {
        let mut keys = std::collections::HashSet::new();
        let mut record = |value: &str| {
            let value = value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("Basic "))
                .unwrap_or(value);
            if let Some(key) = redact::variable_reference(value) {
                keys.insert(key.to_owned());
            }
        };
        for request in &self.requests {
            if let Some(auth) = request_restoration::collection_auth(
                &request.auth_type,
                request.auth_data.as_deref(),
            ) {
                for value in auth.secret_values() {
                    record(&value);
                }
            }
            for (name, value) in request.headers.iter().chain(&request.params) {
                if redact::is_sensitive_header_name(name) || redact::is_sensitive_query_name(name) {
                    record(value);
                }
            }
            for (name, value) in crate::services::request_execution::query_pairs(&request.url) {
                if redact::is_sensitive_query_name(&name) {
                    record(&value);
                }
            }
        }
        for (key, _) in &self.collection.variables {
            if keys.contains(key) && !self.collection.secret_keys.contains(key) {
                self.collection.secret_keys.push(key.clone());
            }
        }
    }

    fn redact(&mut self, store: Option<&SecretStore>) -> Result<Vec<String>, AppError> {
        if let Some(store) = store {
            collection_service::restore_collection_secrets(store, &mut self.collection);
        }

        self.mark_referenced_secrets();
        let mut secrets = Vec::new();
        for (key, value) in &mut self.collection.variables {
            if self.collection.secret_keys.contains(key) || redact::is_sensitive_query_name(key) {
                if literal_secret(value) {
                    secrets.push(std::mem::take(value));
                }
                if !self.collection.secret_keys.contains(key) {
                    self.collection.secret_keys.push(key.clone());
                }
            }
        }
        for request in &mut self.requests {
            collect_request_secrets(request, store, &mut secrets)?;
        }
        secrets.sort_by_key(|value| std::cmp::Reverse(value.len()));

        let scrub = |value: &mut String| *value = redact::redact_secret_values(value, &secrets);
        scrub(&mut self.collection.name);
        if let Some(description) = &mut self.collection.description {
            scrub(description);
        }
        for (_, value) in &mut self.collection.variables {
            scrub(value);
        }
        for folder in &mut self.folders {
            scrub(&mut folder.name);
        }
        for request in &mut self.requests {
            scrub(&mut request.name);
            scrub(&mut request.url);
            request.url = redact::redact_url_preserving_references(&request.url);
            for (_, value) in request.headers.iter_mut().chain(&mut request.params) {
                scrub(value);
            }
            if let Some(body) = &mut request.body {
                scrub(body);
                *body = match request.body_type {
                    CollectionBodyType::FormUrlencoded => {
                        redact::redact_url_preserving_references(&format!("?{body}"))
                            .trim_start_matches('?')
                            .to_owned()
                    }
                    CollectionBodyType::Multipart => {
                        let mut fields: Vec<MultipartField> =
                            serde_json::from_str(body).map_err(|_| {
                                AppError::Validation("Invalid collection multipart body".into())
                            })?;
                        for field in &mut fields {
                            if let MultipartValue::Text(value) = &mut field.value {
                                if redact::is_sensitive_query_name(&field.name)
                                    && literal_secret(value)
                                {
                                    *value = redact::REDACTED.to_owned();
                                }
                            }
                        }
                        serde_json::to_string(&fields)?
                    }
                    _ => redact::redact_json(body),
                };
            }
            for value in [
                &mut request.auth_data,
                &mut request.scripts,
                &mut request.config_json,
            ]
            .into_iter()
            .flatten()
            {
                scrub(value);
            }
        }
        Ok(secrets)
    }
}

fn literal_secret(value: &str) -> bool {
    !value.is_empty() && !redact::is_redacted(value) && !redact::credential_reference(value)
}

fn redact_credential_field(key: &str, value: &mut String, secrets: &mut Vec<String>) {
    if (redact::is_sensitive_header_name(key) || redact::is_sensitive_query_name(key))
        && literal_secret(value)
    {
        secrets.extend(redact::credential_header_values(key, value));
        *value = redact::REDACTED.to_owned();
    }
}

fn collect_request_secrets(
    request: &mut CollectionRequest,
    store: Option<&SecretStore>,
    secrets: &mut Vec<String>,
) -> Result<(), AppError> {
    let config: Option<RequestConfig> = request
        .config_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| AppError::Validation("Invalid saved request configuration".into()))?;
    let identifier = config.as_ref().map_or_else(
        || format!("req_{}", request.id),
        |config| config.request_keyring_id(request.id),
    );
    if let Some(mut auth) =
        request_restoration::collection_auth(&request.auth_type, request.auth_data.as_deref())
    {
        request.auth_data = Some(auth.to_safe_json()?);
        if let Some(store) = store {
            let _ = store.restore_auth_secrets("auth", &identifier, &mut auth);
        }
        secrets.extend(
            auth.secret_values()
                .into_iter()
                .filter(|value| literal_secret(value)),
        );
    } else {
        request.auth_data = None;
    }
    if let Some(mut config) = config {
        let mut resolved = config.clone();
        if let Some(store) = store {
            store.restore_proxy_secrets(&identifier, &mut resolved);
        }
        secrets.extend(crate::services::request_execution::proxy_secrets(&resolved));
        config.strip_embedded_proxy_credentials();
        config.strip_proxy_password();
        config.keyring_revision = None;
        request.config_json = if config.inherit_network_settings {
            None
        } else {
            Some(serde_json::to_string(&config)?)
        };
    }
    secrets.extend(crate::services::request_execution::url_secrets(
        &request.url,
    ));
    for (key, value) in request.headers.iter_mut().chain(&mut request.params) {
        if let Some(reference) = value.strip_prefix(request_restoration::SECRET_FIELD_PREFIX) {
            if let Some(value) = store.and_then(|store| {
                store
                    .get_secret("request_field", &identifier, reference)
                    .ok()
                    .flatten()
            }) {
                secrets.push(value);
            }
            // Keep an explicit marker instead of the source keyring's ID.
            *value = redact::REDACTED.to_owned();
        } else {
            redact_credential_field(key, value, secrets);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::database::CollectionAuthType;
    use crate::protocols::scripts::RequestScripts;
    use serde_json::json;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        database::init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn native_round_trip_remaps_nested_folders_and_preserves_request_fields() {
        let source = db();
        let mut collection =
            database::create_collection(&source, "Portfolio", Some("Fixtures")).unwrap();
        collection
            .variables
            .push(("base".into(), "https://example.test".into()));
        database::update_collection(&source, &collection).unwrap();
        let parent = database::create_folder(&source, collection.id, "Projects", None).unwrap();
        let child =
            database::create_folder(&source, collection.id, "Create", Some(parent.id)).unwrap();
        let config = RequestConfig {
            timeout: std::time::Duration::from_secs(2),
            ..Default::default()
        };
        let scripts = RequestScripts {
            js_post_response: "pm.test('status', () => pm.response.to.have.status(201));".into(),
            ..Default::default()
        };
        let root = SaveRequestParams::new(collection.id, "Root", "GET", "{{base}}/health");
        database::save_collection_request(&source, &root).unwrap();
        let mut draft = SaveRequestParams::new(collection.id, "Nested", "POST", "{{base}}/items");
        draft.folder_id = Some(child.id);
        draft.headers = vec![("X-Example".into(), "demo".into())];
        draft.params = vec![("tag".into(), "a".into()), ("tag".into(), "b".into())];
        draft.body_type = CollectionBodyType::Multipart;
        draft.body = Some(r#"[{"name":"upload","value":{"File":{"path":"fixtures/item.dat","filename":"custom.dat"}}}]"#.into());
        draft.auth_type = CollectionAuthType::Bearer;
        draft.auth_data = Some(r#"{"BearerToken":"{{credential}}"}"#.into());
        draft.config_json = Some(serde_json::to_string(&config).unwrap());
        draft.scripts = Some(scripts.to_json().unwrap());
        let original = database::save_collection_request(&source, &draft).unwrap();

        let store = SecretStore::new();
        let file = serde_json::to_string(&export(&source, &store, collection.id).unwrap()).unwrap();
        let destination = db();
        let other = database::create_collection(&destination, "Existing", None).unwrap();
        database::create_folder(&destination, other.id, "Existing folder", None).unwrap();
        let report = import(&destination, &store, &file, None).unwrap();
        assert_eq!(report.request_count, 2);
        let imported = database::get_collection_by_name(&destination, "Portfolio")
            .unwrap()
            .unwrap();
        assert_eq!(imported.description, collection.description);
        assert_eq!(imported.variables, collection.variables);
        let requests = database::get_collection_run_requests(&destination, imported.id).unwrap();
        assert_eq!(requests[0].name, "Root");
        let folders = database::get_folders(&destination, imported.id).unwrap();
        let folder = folders
            .iter()
            .find(|f| f.id == requests[1].folder_id.unwrap())
            .unwrap();
        assert_ne!(folder.id, child.id);
        assert_eq!(folder.name, "Create");
        assert_eq!(
            folders
                .iter()
                .find(|f| Some(f.id) == folder.parent_folder_id)
                .unwrap()
                .name,
            "Projects"
        );
        let mut reexported = export(&destination, &store, imported.id)
            .unwrap()
            .requests
            .pop()
            .unwrap();
        reexported.id = original.id;
        reexported.collection_id = original.collection_id;
        reexported.folder_id = original.folder_id;
        assert_eq!(reexported, original);
    }

    #[test]
    fn retired_credentials_and_reflected_values_are_redacted_on_export() {
        let conn = db();
        let mut collection = database::create_collection(&conn, "Secrets", None).unwrap();
        collection.secret_keys = vec!["privateValue".into()];
        collection.variables = vec![
            ("privateValue".into(), "SECRET-VARIABLE-FIXTURE".into()),
            ("copy".into(), "SECRET-VARIABLE-FIXTURE".into()),
            ("public".into(), "fixture".into()),
        ];
        database::update_collection(&conn, &collection).unwrap();
        let mut request = SaveRequestParams::new(
            collection.id,
            "Request",
            "POST",
            "https://example.test?a=SECRET-VARIABLE-FIXTURE&api_key=SECRET-QUERY-FIXTURE",
        );
        request.auth_type = CollectionAuthType::Bearer;
        request.auth_data = Some(r#"{"BearerToken":"SECRET-AUTH-FIXTURE"}"#.into());
        request.body =
            Some("SECRET-VARIABLE-FIXTURE SECRET-AUTH-FIXTURE SECRET-HEADER-FIXTURE".into());
        let saved = database::save_collection_request(&conn, &request).unwrap();
        // Legacy rows can still contain headers that current saving already filters.
        conn.execute(
            "UPDATE collection_requests SET headers = ?1 WHERE id = ?2",
            params![
                r#"[["Authorization","Bearer SECRET-HEADER-FIXTURE"],["X-Label","public"]]"#,
                saved.id
            ],
        )
        .unwrap();

        let file = export(&conn, &SecretStore::new(), collection.id).unwrap();
        let output = serde_json::to_string(&file).unwrap();
        assert!(!output.contains("SECRET-"), "{output}");
        assert!(file
            .collection
            .variables
            .contains(&("privateValue".into(), String::new())));
        assert!(file
            .collection
            .variables
            .contains(&("public".into(), "fixture".into())));
        assert_eq!(file.requests[0].headers[0].1, redact::REDACTED);
    }

    #[test]
    fn import_rejects_unknown_formats_and_rolls_back_unresolved_folder_links() {
        let conn = db();
        let store = SecretStore::new();
        assert!(import(&conn, &store, r#"{"openapi":"3.1.0","paths":{}}"#, None).is_err());
        let invalid = json!({
            "collection": { "name": "Broken" },
            "folders": [{"id":1,"collection_id":1,"name":"Folder","parent_folder_id":2,"sort_order":0}],
            "requests": [{"name":"Example","method":"GET","url":"https://example.test","folder_id":1}]
        });
        assert!(import(&conn, &store, &invalid.to_string(), None).is_err());
        assert!(database::get_collections(&conn).unwrap().is_empty());

        let legacy = json!({
            "collection": {"name":"Legacy"},
            "requests": [{"name":"Example","method":"GET","url":"https://example.test"}]
        });
        assert_eq!(
            import(&conn, &store, &legacy.to_string(), None)
                .unwrap()
                .request_count,
            1
        );
    }
    #[test]
    fn native_export_infers_credential_variables_and_uses_a_fresh_keyring_identity() {
        let source = db();
        let mut collection = database::create_collection(&source, "Inferred", None).unwrap();
        collection.variables = vec![("generic".into(), "INFERRED-FIXTURE-CREDENTIAL".into())];
        database::update_collection(&source, &collection).unwrap();
        let mut request =
            SaveRequestParams::new(collection.id, "Request", "GET", "https://example.test");
        request.auth_type = CollectionAuthType::ApiKey;
        request.auth_data = Some(
            r#"{"ApiKey":{"key":"X-Custom","value":"{{generic}}","location":"Header"}}"#.into(),
        );
        database::save_collection_request(&source, &request).unwrap();

        let store = SecretStore::new();
        let file = export(&source, &store, collection.id).unwrap();
        assert_eq!(file.collection.secret_keys, vec!["generic"]);
        let encoded = serde_json::to_string(&file).unwrap();
        assert!(!encoded.contains("INFERRED-FIXTURE-CREDENTIAL"));
        assert!(!encoded.contains(collection.keyring_revision.as_deref().unwrap()));

        let other_profile = db();
        import(&other_profile, &store, &encoded, None).unwrap();
        let imported = database::get_collection_by_name(&other_profile, "Inferred")
            .unwrap()
            .unwrap();
        assert_eq!(collection.id, imported.id);
        assert_ne!(
            collection_service::secret_identifier(&collection),
            collection_service::secret_identifier(&imported)
        );
    }
}
