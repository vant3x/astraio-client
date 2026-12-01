use crate::error::AppError;
use crate::persistence::database::{
    self, Collection, CollectionFolder, CollectionRequest, SaveRequestParams,
};
use crate::services::secret_store::SecretStore;
use rusqlite::Connection;

pub fn get_all(conn: &Connection) -> Result<Vec<Collection>, AppError> {
    Ok(database::get_collections(conn)?)
}

pub fn create(conn: &Connection, name: &str) -> Result<Collection, AppError> {
    Ok(database::create_collection(conn, name, None)?)
}

pub fn update(conn: &Connection, collection: &Collection) -> Result<(), AppError> {
    Ok(database::update_collection(conn, collection)?)
}

pub fn delete(conn: &Connection, id: i32) -> Result<(), AppError> {
    Ok(database::delete_collection(conn, id)?)
}

pub fn create_and_refresh(conn: &Connection, name: &str) -> Result<Vec<Collection>, AppError> {
    create(conn, name)?;
    get_all(conn)
}

#[allow(dead_code)]
pub fn delete_and_refresh(conn: &Connection, id: i32) -> Result<Vec<Collection>, AppError> {
    delete(conn, id)?;
    get_all(conn)
}

// ── Keyring-backed secret variables ──────────────────────────────────────────
//
// Variables whose key is listed in `Collection::secret_keys` never reach
// SQLite: values are stored in the OS keyring under `collection:col_vars_<id>:<key>`
// and blanked in the database row. `get_all_secure` fills them back in memory.

pub fn secret_identifier(collection: &Collection) -> String {
    let id = collection.id;
    collection.keyring_revision.as_ref().map_or_else(
        || format!("col_vars_{id}"),
        |revision| format!("col_vars_{id}_{revision}"),
    )
}

fn stripped_variables(
    variables: &[(String, String)],
    secret_keys: &[String],
) -> Vec<(String, String)> {
    variables
        .iter()
        .map(|(key, value)| {
            if secret_keys.contains(key) {
                (key.clone(), String::new())
            } else {
                (key.clone(), value.clone())
            }
        })
        .collect()
}

/// Fills blank secret variable values from the keyring (best-effort).
pub fn restore_collection_secrets(store: &SecretStore, collection: &mut Collection) {
    let missing: Vec<String> = collection
        .variables
        .iter()
        .filter(|(key, value)| value.is_empty() && collection.secret_keys.contains(key))
        .map(|(key, _)| key.clone())
        .collect();
    if missing.is_empty() {
        return;
    }
    for (key, value) in
        store.load_named_secrets("collection", &secret_identifier(collection), &missing)
    {
        if let Some((_, entry)) = collection.variables.iter_mut().find(|(k, _)| *k == key) {
            *entry = value;
        }
    }
}

/// Collections loaded from SQLite with keyring-backed secret values filled in.
pub fn get_all_secure(conn: &Connection, store: &SecretStore) -> Result<Vec<Collection>, AppError> {
    let mut collections = get_all(conn)?;
    for collection in &mut collections {
        restore_collection_secrets(store, collection);
    }
    Ok(collections)
}

/// Saves variables and the secret-key flags, keeping secret values in the OS
/// keyring and out of SQLite.
pub fn update_variables_secure(
    conn: &Connection,
    store: &SecretStore,
    collection_id: i32,
    variables: &[(String, String)],
    secret_keys: &[String],
) -> Result<(), AppError> {
    let Some(mut collection) = database::get_collection_by_id(conn, collection_id)? else {
        return Ok(());
    };
    let identifier = secret_identifier(&collection);

    let secrets: Vec<(String, String)> = variables
        .iter()
        .filter(|(key, value)| !value.is_empty() && secret_keys.contains(key))
        .cloned()
        .collect();
    store.store_named_secrets("collection", &identifier, &secrets);

    // Drop keyring entries that are no longer referenced: keys untoggled since
    // the last save plus secret keys the user emptied.
    let stale = collection
        .secret_keys
        .iter()
        .filter(|key| !secret_keys.contains(key))
        .cloned()
        .collect::<Vec<_>>();
    store.delete_named_secrets("collection", &identifier, &stale);
    let emptied: Vec<String> = variables
        .iter()
        .filter(|(key, value)| value.is_empty() && secret_keys.contains(key))
        .map(|(key, _)| key.clone())
        .collect();
    store.delete_named_secrets("collection", &identifier, &emptied);

    collection.variables = stripped_variables(variables, secret_keys);
    collection.secret_keys = secret_keys.to_vec();
    update(conn, &collection)?;
    Ok(())
}

/// Deletes a collection and clears its keyring-backed secrets.
pub fn delete_and_refresh_secure(
    conn: &Connection,
    store: &SecretStore,
    id: i32,
) -> Result<Vec<Collection>, AppError> {
    let collection = database::get_collection_by_id(conn, id)?;
    let requests = database::get_collection_run_requests(conn, id)?;
    delete(conn, id)?;
    if let Some(collection) = collection {
        store.delete_named_secrets(
            "collection",
            &secret_identifier(&collection),
            &collection.secret_keys,
        );
    }
    for request in requests {
        clear_saved_request_secrets(store, &request);
    }
    get_all_secure(conn, store)
}

pub fn clear_saved_request_secrets(store: &SecretStore, request: &CollectionRequest) {
    let config: crate::http_client::config::RequestConfig = request
        .config_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    let identifier = config.request_keyring_id(request.id);
    if request.auth_data.is_some() || request.config_json.is_some() {
        store.delete_request_secrets(&identifier);
    }
    let fields: Vec<_> = request
        .headers
        .iter()
        .chain(&request.params)
        .filter_map(|(_, value)| {
            value
                .strip_prefix(crate::services::request_restoration::SECRET_FIELD_PREFIX)
                .map(str::to_owned)
        })
        .collect();
    store.delete_named_secrets("request_field", &identifier, &fields);
}

pub fn rename(conn: &Connection, collection: &Collection, new_name: &str) -> Result<(), AppError> {
    let mut updated = collection.clone();
    updated.name = new_name.to_string();
    update(conn, &updated)
}

pub fn get_folders(
    conn: &Connection,
    collection_id: i32,
) -> Result<Vec<CollectionFolder>, AppError> {
    Ok(database::get_folders(conn, collection_id)?)
}

pub fn create_folder(
    conn: &Connection,
    collection_id: i32,
    name: &str,
) -> Result<CollectionFolder, AppError> {
    Ok(database::create_folder(conn, collection_id, name, None)?)
}

pub fn delete_folder(conn: &Connection, id: i32) -> Result<(), AppError> {
    Ok(database::delete_folder(conn, id)?)
}

pub fn rename_folder(conn: &Connection, id: i32, new_name: &str) -> Result<(), AppError> {
    Ok(database::rename_folder(conn, id, new_name)?)
}

pub fn create_folder_with_parent(
    conn: &Connection,
    collection_id: i32,
    name: &str,
    parent_folder_id: Option<i32>,
) -> Result<Vec<CollectionFolder>, AppError> {
    database::create_folder(conn, collection_id, name, parent_folder_id)?;
    get_folders(conn, collection_id)
}

pub fn delete_folder_and_refresh(
    conn: &Connection,
    collection_id: i32,
    folder_id: i32,
) -> Result<Vec<CollectionFolder>, AppError> {
    delete_folder(conn, folder_id)?;
    get_folders(conn, collection_id)
}

pub fn get_requests(
    conn: &Connection,
    collection_id: i32,
    folder_id: Option<i32>,
) -> Result<Vec<CollectionRequest>, AppError> {
    Ok(database::get_collection_requests(
        conn,
        collection_id,
        folder_id,
    )?)
}

pub fn save_request(
    conn: &Connection,
    params: &SaveRequestParams,
) -> Result<CollectionRequest, AppError> {
    Ok(database::save_collection_request(conn, params)?)
}

pub fn rename_request(conn: &Connection, id: i32, new_name: &str) -> Result<(), AppError> {
    Ok(database::rename_collection_request(conn, id, new_name)?)
}

pub fn delete_request(conn: &Connection, id: i32) -> Result<(), AppError> {
    Ok(database::delete_collection_request(conn, id)?)
}

pub fn move_to_folder(
    conn: &Connection,
    req_id: i32,
    target_folder_id: Option<i32>,
) -> Result<(), AppError> {
    Ok(database::move_collection_request(
        conn,
        req_id,
        target_folder_id,
    )?)
}

pub fn move_up(conn: &Connection, req: &CollectionRequest) -> Result<(), AppError> {
    let (prev_id, _) =
        database::get_adjacent_requests(conn, req.collection_id, req.folder_id, req.sort_order)?;
    if let Some(prev_id) = prev_id {
        database::swap_request_sort_order(conn, req.id, prev_id)?;
    }
    Ok(())
}

pub fn move_down(conn: &Connection, req: &CollectionRequest) -> Result<(), AppError> {
    let (_, next_id) =
        database::get_adjacent_requests(conn, req.collection_id, req.folder_id, req.sort_order)?;
    if let Some(next_id) = next_id {
        database::swap_request_sort_order(conn, req.id, next_id)?;
    }
    Ok(())
}

pub fn delete_request_and_refresh(
    conn: &Connection,
    collection_id: i32,
    folder_id: Option<i32>,
    request_id: i32,
) -> Result<Vec<CollectionRequest>, AppError> {
    delete_request(conn, request_id)?;
    get_requests(conn, collection_id, folder_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS collections (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT,
                sort_order INTEGER NOT NULL DEFAULT 0,
                variables TEXT NOT NULL DEFAULT '[]',
                secret_keys TEXT NOT NULL DEFAULT '[]',
                keyring_revision TEXT
            )",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS collection_folders (
                id INTEGER PRIMARY KEY,
                collection_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                parent_folder_id INTEGER,
                sort_order INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS collection_requests (
                id INTEGER PRIMARY KEY,
                collection_id INTEGER NOT NULL,
                folder_id INTEGER,
                name TEXT NOT NULL,
                method TEXT NOT NULL,
                url TEXT NOT NULL,
                headers TEXT NOT NULL DEFAULT '[]',
                body TEXT,
                body_type TEXT NOT NULL DEFAULT 'text',
                auth_type TEXT NOT NULL DEFAULT 'none',
                auth_data TEXT,
                params TEXT NOT NULL DEFAULT '[]',
                config_json TEXT,
                scripts TEXT,
                sort_order INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn create_and_list_collection() {
        let conn = setup_test_db();
        let col = create(&conn, "My API").unwrap();
        assert_eq!(col.name, "My API");

        let cols = get_all(&conn).unwrap();
        assert_eq!(cols.len(), 1);
    }

    #[test]
    fn create_and_list_folder() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let folder = create_folder(&conn, col.id, "Auth").unwrap();
        assert_eq!(folder.name, "Auth");

        let folders = get_folders(&conn, col.id).unwrap();
        assert_eq!(folders.len(), 1);
    }

    #[test]
    fn save_and_get_request() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let req = save_request(
            &conn,
            &SaveRequestParams::new(col.id, "Get Todos", "GET", "https://api.example.com/todos"),
        )
        .unwrap();
        assert_eq!(req.name, "Get Todos");

        let reqs = get_requests(&conn, col.id, None).unwrap();
        assert_eq!(reqs.len(), 1);
    }

    #[test]
    fn rename_collection_test() {
        let conn = setup_test_db();
        let col = create(&conn, "Old").unwrap();
        rename(&conn, &col, "New").unwrap();

        let cols = get_all(&conn).unwrap();
        assert_eq!(cols[0].name, "New");
    }

    #[test]
    fn rename_folder_test() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let folder = create_folder(&conn, col.id, "Old").unwrap();
        rename_folder(&conn, folder.id, "New").unwrap();

        let folders = get_folders(&conn, col.id).unwrap();
        assert_eq!(folders[0].name, "New");
    }

    #[test]
    fn rename_request_test() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let req = save_request(
            &conn,
            &SaveRequestParams::new(col.id, "Old", "GET", "https://example.com"),
        )
        .unwrap();
        rename_request(&conn, req.id, "New").unwrap();

        let reqs = get_requests(&conn, col.id, None).unwrap();
        assert_eq!(reqs[0].name, "New");
    }

    #[test]
    fn delete_request_test() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let req = save_request(
            &conn,
            &SaveRequestParams::new(col.id, "To Delete", "DELETE", "https://example.com/1"),
        )
        .unwrap();

        delete_request(&conn, req.id).unwrap();
        let reqs = get_requests(&conn, col.id, None).unwrap();
        assert!(reqs.is_empty());
    }

    #[test]
    fn move_request_test() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let folder = create_folder(&conn, col.id, "Auth").unwrap();
        let req = save_request(
            &conn,
            &SaveRequestParams::new(col.id, "Login", "POST", "https://api.example.com/login"),
        )
        .unwrap();

        move_to_folder(&conn, req.id, Some(folder.id)).unwrap();
        let root_reqs = get_requests(&conn, col.id, None).unwrap();
        assert!(root_reqs.is_empty());
        let folder_reqs = get_requests(&conn, col.id, Some(folder.id)).unwrap();
        assert_eq!(folder_reqs.len(), 1);
    }

    #[test]
    fn create_and_refresh_returns_full_list() {
        let conn = setup_test_db();
        let cols = create_and_refresh(&conn, "API v1").unwrap();
        assert_eq!(cols.len(), 1);

        let cols = create_and_refresh(&conn, "API v2").unwrap();
        assert_eq!(cols.len(), 2);
    }

    #[test]
    fn delete_and_refresh_removes_entry() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        create(&conn, "Auth").unwrap();
        let cols = delete_and_refresh(&conn, col.id).unwrap();
        assert_eq!(cols.len(), 1);
    }

    #[test]
    fn stripped_variables_blanks_flagged_keys() {
        let variables = vec![
            ("TOKEN".to_string(), "secret-value".to_string()),
            ("HOST".to_string(), "example.com".to_string()),
        ];
        let secret_keys = vec!["TOKEN".to_string()];
        let stripped = stripped_variables(&variables, &secret_keys);
        assert_eq!(stripped[0], ("TOKEN".to_string(), String::new()));
        assert_eq!(stripped[1], ("HOST".to_string(), "example.com".to_string()));
        assert_eq!(variables[0].1, "secret-value");
    }

    #[test]
    fn create_folder_with_parent_returns_folders() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let folders = create_folder_with_parent(&conn, col.id, "Auth", None).unwrap();
        assert_eq!(folders.len(), 1);
    }

    #[test]
    fn delete_folder_and_refresh_removes_folder() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let folder = create_folder(&conn, col.id, "ToDelete").unwrap();
        let folders = delete_folder_and_refresh(&conn, col.id, folder.id).unwrap();
        assert!(folders.is_empty());
    }

    #[test]
    fn delete_request_and_refresh_removes_request() {
        let conn = setup_test_db();
        let col = create(&conn, "API").unwrap();
        let req = save_request(
            &conn,
            &SaveRequestParams::new(col.id, "To Delete", "DELETE", "https://example.com/1"),
        )
        .unwrap();
        let reqs = delete_request_and_refresh(&conn, col.id, None, req.id).unwrap();
        assert!(reqs.is_empty());
    }
}
