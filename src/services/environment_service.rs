use crate::error::AppError;
use crate::persistence::database::{self, Environment};
use crate::services::secret_store::SecretStore;
use rusqlite::Connection;

pub fn get_all(conn: &Connection) -> Result<Vec<Environment>, AppError> {
    Ok(database::get_environments(conn)?)
}

pub fn create(conn: &Connection, name: &str) -> Result<Environment, AppError> {
    Ok(database::create_environment(conn, name)?)
}

pub fn update(conn: &Connection, env: &Environment) -> Result<(), AppError> {
    Ok(database::update_environment(conn, env)?)
}

pub fn delete(conn: &Connection, id: i32) -> Result<(), AppError> {
    Ok(database::delete_environment(conn, id)?)
}

// ── Keyring-backed secret variables ──────────────────────────────────────────
//
// Values whose key is listed in `Environment::secret_keys` never reach SQLite:
// they are stored in the OS keyring under `env:env_<id>:<key>` and blanked in
// the database. `get_all_secure` fills them back in memory, so request
// substitution keeps working while the DB (and its backups) stays clean.

pub fn secret_identifier(env_id: i32) -> String {
    format!("env_{env_id}")
}

/// Non-empty values flagged as secret in `secret_keys`.
fn secret_values(env: &Environment) -> Vec<(String, String)> {
    env.variables
        .iter()
        .filter(|(key, value)| !value.is_empty() && env.secret_keys.contains(key))
        .cloned()
        .collect()
}

/// Clone of `env` with every secret value blanked, ready for SQLite.
pub fn stripped_for_storage(env: &Environment) -> Environment {
    let mut stripped = env.clone();
    for (key, value) in &mut stripped.variables {
        if stripped.secret_keys.contains(key) {
            value.clear();
        }
    }
    stripped
}

/// Fills blank secret values from the keyring (best-effort).
pub fn restore_env_secrets(store: &SecretStore, env: &mut Environment) {
    let missing: Vec<String> = env
        .variables
        .iter()
        .filter(|(key, value)| value.is_empty() && env.secret_keys.contains(key))
        .map(|(key, _)| key.clone())
        .collect();
    if missing.is_empty() {
        return;
    }
    for (key, value) in store.load_named_secrets("env", &secret_identifier(env.id), &missing) {
        if let Some((_, entry)) = env.variables.iter_mut().find(|(k, _)| *k == key) {
            *entry = value;
        }
    }
}

/// Environments loaded from SQLite with keyring-backed secret values filled in.
pub fn get_all_secure(
    conn: &Connection,
    store: &SecretStore,
) -> Result<Vec<Environment>, AppError> {
    let mut environments = get_all(conn)?;
    for env in &mut environments {
        restore_env_secrets(store, env);
    }
    Ok(environments)
}

pub fn create_and_refresh_secure(
    conn: &Connection,
    store: &SecretStore,
    name: &str,
) -> Result<(i32, Vec<Environment>), AppError> {
    let id = create(conn, name)?.id;
    Ok((id, get_all_secure(conn, store)?))
}

pub fn save_and_refresh_secure(
    conn: &Connection,
    store: &SecretStore,
    env: &Environment,
) -> Result<Vec<Environment>, AppError> {
    let identifier = secret_identifier(env.id);

    // Keyring failures are logged but not fatal: values are still stripped
    // from SQLite, matching the auth-secrets behaviour (the user can re-enter
    // them if the keyring is unavailable).
    store.store_named_secrets("env", &identifier, &secret_values(env));

    // Drop keyring entries that are no longer referenced: keys untoggled or
    // removed since the last save, plus secret keys the user emptied.
    let previous_keys: Vec<String> = database::get_environments(conn)?
        .into_iter()
        .find(|e| e.id == env.id)
        .map(|e| e.secret_keys)
        .unwrap_or_default();
    let stale: Vec<String> = previous_keys
        .into_iter()
        .filter(|key| !env.secret_keys.contains(key))
        .collect();
    store.delete_named_secrets("env", &identifier, &stale);
    let emptied: Vec<String> = env
        .variables
        .iter()
        .filter(|(key, value)| value.is_empty() && env.secret_keys.contains(key))
        .map(|(key, _)| key.clone())
        .collect();
    store.delete_named_secrets("env", &identifier, &emptied);

    update(conn, &stripped_for_storage(env))?;
    get_all_secure(conn, store)
}

pub fn delete_and_refresh_secure(
    conn: &Connection,
    store: &SecretStore,
    id: i32,
) -> Result<Vec<Environment>, AppError> {
    let secret_keys = database::get_environments(conn)?
        .into_iter()
        .find(|e| e.id == id)
        .map(|e| e.secret_keys)
        .unwrap_or_default();
    store.delete_named_secrets("env", &secret_identifier(id), &secret_keys);
    delete(conn, id)?;
    get_all_secure(conn, store)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS environments (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                variables TEXT NOT NULL
            )",
            [],
        )
        .unwrap();
        conn.execute(
            "ALTER TABLE environments ADD COLUMN default_endpoint TEXT",
            [],
        )
        .ok();
        conn.execute(
            "ALTER TABLE environments ADD COLUMN secret_keys TEXT NOT NULL DEFAULT '[]'",
            [],
        )
        .ok();
        conn
    }

    #[test]
    fn create_and_list_environment() {
        let conn = setup_test_db();
        let env = create(&conn, "dev").unwrap();
        assert_eq!(env.name, "dev");

        let envs = get_all(&conn).unwrap();
        assert_eq!(envs.len(), 1);
    }

    #[test]
    fn update_environment() {
        let conn = setup_test_db();
        let mut env = create(&conn, "dev").unwrap();
        env.variables = vec![("URL".to_string(), "http://localhost".to_string())];
        update(&conn, &env).unwrap();

        let envs = get_all(&conn).unwrap();
        assert_eq!(envs[0].variables.len(), 1);
    }

    #[test]
    fn delete_environment() {
        let conn = setup_test_db();
        let env = create(&conn, "dev").unwrap();
        delete(&conn, env.id).unwrap();

        let envs = get_all(&conn).unwrap();
        assert!(envs.is_empty());
    }

    #[test]
    fn create_and_refresh_returns_full_list() {
        let conn = setup_test_db();
        create(&conn, "dev").unwrap();
        let envs = get_all(&conn).unwrap();
        assert_eq!(envs.len(), 1);
        assert_eq!(envs[0].name, "dev");

        create(&conn, "prod").unwrap();
        assert_eq!(get_all(&conn).unwrap().len(), 2);
    }

    #[test]
    fn save_and_refresh_reflects_changes() {
        let conn = setup_test_db();
        let mut env = create(&conn, "dev").unwrap();
        env.name = "development".to_string();
        update(&conn, &env).unwrap();
        let envs = get_all(&conn).unwrap();
        assert_eq!(envs[0].name, "development");
    }

    #[test]
    fn delete_and_refresh_removes_entry() {
        let conn = setup_test_db();
        let env = create(&conn, "dev").unwrap();
        create(&conn, "prod").unwrap();
        delete(&conn, env.id).unwrap();
        let envs = get_all(&conn).unwrap();
        assert_eq!(envs.len(), 1);
        assert_eq!(envs[0].name, "prod");
    }

    #[test]
    fn stripped_for_storage_blanks_only_secret_values() {
        let env = Environment {
            id: 1,
            name: "dev".to_string(),
            variables: vec![
                ("TOKEN".to_string(), "secret-value".to_string()),
                ("HOST".to_string(), "example.com".to_string()),
            ],
            secret_keys: vec!["TOKEN".to_string()],
            default_endpoint: None,
        };
        let stripped = stripped_for_storage(&env);
        assert_eq!(stripped.variables[0], ("TOKEN".to_string(), String::new()));
        assert_eq!(
            stripped.variables[1],
            ("HOST".to_string(), "example.com".to_string())
        );
        // The original is left untouched.
        assert_eq!(env.variables[0].1, "secret-value");
    }
}
