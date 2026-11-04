use crate::error::AppError;
use crate::http_client::config::RequestConfig;
use rusqlite::params;

const SERVICE_NAME: &str = "com.astraio.client";

#[derive(Debug, Clone)]
pub struct SecretStore;

#[allow(dead_code)]
impl SecretStore {
    pub fn new() -> Self {
        Self
    }

    fn build_key(category: &str, identifier: &str, field: &str) -> String {
        format!("{category}:{identifier}:{field}")
    }

    pub fn store_secret(
        &self,
        category: &str,
        identifier: &str,
        field: &str,
        secret: &str,
    ) -> Result<(), AppError> {
        let key = Self::build_key(category, identifier, field);
        let entry = keyring::Entry::new(SERVICE_NAME, &key)
            .map_err(|e| AppError::Io(format!("Failed to create keyring entry '{key}': {e}")))?;
        entry
            .set_password(secret)
            .map_err(|e| AppError::Io(format!("Failed to store secret in keyring '{key}': {e}")))?;
        log::debug!("Stored secret: category={category}, field={field}");
        Ok(())
    }

    pub fn get_secret(
        &self,
        category: &str,
        identifier: &str,
        field: &str,
    ) -> Result<Option<String>, AppError> {
        let key = Self::build_key(category, identifier, field);
        let entry = keyring::Entry::new(SERVICE_NAME, &key)
            .map_err(|e| AppError::Io(format!("Failed to create keyring entry '{key}': {e}")))?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AppError::Io(format!(
                "Failed to read secret from keyring '{key}': {e}"
            ))),
        }
    }

    pub fn delete_secret(
        &self,
        category: &str,
        identifier: &str,
        field: &str,
    ) -> Result<bool, AppError> {
        let key = Self::build_key(category, identifier, field);
        let entry = keyring::Entry::new(SERVICE_NAME, &key)
            .map_err(|e| AppError::Io(format!("Failed to create keyring entry '{key}': {e}")))?;
        match entry.delete_credential() {
            Ok(()) => {
                log::debug!("Deleted secret: category={category}, field={field}");
                Ok(true)
            }
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(e) => Err(AppError::Io(format!(
                "Failed to delete secret from keyring '{key}': {e}"
            ))),
        }
    }

    pub fn delete_all_for_identifier(
        &self,
        category: &str,
        identifier: &str,
        fields: &[&str],
    ) -> Result<(), AppError> {
        for field in fields {
            let _ = self.delete_secret(category, identifier, field)?;
        }
        Ok(())
    }

    pub fn store_oauth2_tokens(
        &self,
        identifier: &str,
        access_token: &str,
        refresh_token: &str,
        client_secret: &str,
    ) -> Result<(), AppError> {
        self.store_secret("oauth2", identifier, "access_token", access_token)?;
        if !refresh_token.is_empty() {
            self.store_secret("oauth2", identifier, "refresh_token", refresh_token)?;
        }
        if !client_secret.is_empty() {
            self.store_secret("oauth2", identifier, "client_secret", client_secret)?;
        }
        Ok(())
    }

    pub fn get_oauth2_tokens(&self, identifier: &str) -> Result<OAuth2Secrets, AppError> {
        let access_token = self
            .get_secret("oauth2", identifier, "access_token")?
            .unwrap_or_default();
        let refresh_token = self
            .get_secret("oauth2", identifier, "refresh_token")?
            .unwrap_or_default();
        let client_secret = self
            .get_secret("oauth2", identifier, "client_secret")?
            .unwrap_or_default();
        Ok(OAuth2Secrets {
            access_token,
            refresh_token,
            client_secret,
        })
    }

    pub fn delete_oauth2_tokens(&self, identifier: &str) -> Result<(), AppError> {
        self.delete_all_for_identifier(
            "oauth2",
            identifier,
            &["access_token", "refresh_token", "client_secret"],
        )
    }

    pub fn store_basic_password(&self, identifier: &str, password: &str) -> Result<(), AppError> {
        self.store_secret("basic", identifier, "pass", password)
    }

    pub fn get_basic_password(&self, identifier: &str) -> Result<Option<String>, AppError> {
        self.get_secret("basic", identifier, "pass")
    }

    pub fn store_api_key(&self, identifier: &str, api_key: &str) -> Result<(), AppError> {
        self.store_secret("apikey", identifier, "value", api_key)
    }

    pub fn get_api_key(&self, identifier: &str) -> Result<Option<String>, AppError> {
        self.get_secret("apikey", identifier, "value")
    }

    pub fn store_bearer_token(&self, identifier: &str, token: &str) -> Result<(), AppError> {
        self.store_secret("bearer", identifier, "token", token)
    }

    pub fn get_bearer_token(&self, identifier: &str) -> Result<Option<String>, AppError> {
        self.get_secret("bearer", identifier, "token")
    }

    pub fn store_proxy_password(&self, identifier: &str, password: &str) -> Result<(), AppError> {
        self.store_secret("proxy", identifier, "pass", password)
    }

    pub fn get_proxy_password(&self, identifier: &str) -> Result<Option<String>, AppError> {
        self.get_secret("proxy", identifier, "pass")
    }

    /// Moves every proxy credential in `config` into the keyring and strips it
    /// in place, leaving a config that is safe to persist to SQLite.
    ///
    /// Covers the `proxy.auth.password` field and `user:pass@` credentials
    /// embedded in either proxy URL. Best-effort: returns how many values could
    /// not be stored.
    pub fn store_proxy_secrets(&self, identifier: &str, config: &mut RequestConfig) -> u32 {
        let mut failures = 0;

        let had_password = config.proxy_password().is_some();
        if let Some(password) = config.proxy_password() {
            // Never re-store a redaction placeholder as if it were a secret.
            if !crate::persistence::redact::is_redacted(&password) {
                if let Err(e) = self.store_proxy_password(identifier, &password) {
                    log::warn!("Failed to store proxy password for '{identifier}': {e}");
                    failures += 1;
                }
            }
        }
        config.strip_proxy_password();

        let removed = config.strip_embedded_proxy_credentials();
        for (field, original) in &removed {
            if let Err(e) = self.store_secret("proxy", identifier, field, original) {
                log::warn!("Failed to store proxy URL for '{identifier}': {e}");
                failures += 1;
            }
        }

        // Drop keyring entries that no longer apply to this config.
        if !had_password {
            if let Err(e) = self.delete_secret("proxy", identifier, "pass") {
                log::warn!("Failed to delete stale proxy password for '{identifier}': {e}");
            }
        }
        for field in ["url", "proxy_url"] {
            if !removed.iter().any(|(kept, _)| *kept == field) {
                if let Err(e) = self.delete_secret("proxy", identifier, field) {
                    log::warn!("Failed to delete stale proxy URL for '{identifier}': {e}");
                }
            }
        }

        failures
    }

    /// Re-injects proxy credentials stripped by [`Self::store_proxy_secrets`],
    /// clearing legacy redaction placeholders instead of using them.
    pub fn restore_proxy_secrets(&self, identifier: &str, config: &mut RequestConfig) {
        match self.get_proxy_password(identifier) {
            Ok(Some(password)) if !crate::persistence::redact::is_redacted(&password) => {
                config.set_proxy_password(&password);
            }
            Ok(_) => {}
            Err(e) => log::warn!("Failed to restore proxy password for '{identifier}': {e}"),
        }

        let proxy_url = self.get_proxy_secret_field(identifier, "url");
        let flat_proxy_url = self.get_proxy_secret_field(identifier, "proxy_url");
        config.restore_embedded_proxy_credentials(proxy_url, flat_proxy_url);

        if config
            .proxy_password()
            .is_some_and(|password| crate::persistence::redact::is_redacted(&password))
        {
            config.strip_proxy_password();
        }
    }

    fn get_proxy_secret_field(&self, identifier: &str, field: &str) -> Option<String> {
        match self.get_secret("proxy", identifier, field) {
            Ok(value) => value,
            Err(e) => {
                log::warn!("Failed to restore proxy '{field}' for '{identifier}': {e}");
                None
            }
        }
    }

    pub fn store_pkce_verifier(&self, identifier: &str, verifier: &str) -> Result<(), AppError> {
        self.store_secret("oauth2", identifier, "pkce_verifier", verifier)
    }

    pub fn get_pkce_verifier(&self, identifier: &str) -> Result<Option<String>, AppError> {
        self.get_secret("oauth2", identifier, "pkce_verifier")
    }

    /// Stores every non-empty `(key, value)` pair under
    /// `category:identifier:key`.
    ///
    /// Best-effort: a failing entry is logged, not fatal, so one unavailable
    /// keyring entry cannot block the rest. Returns how many values could not
    /// be stored.
    pub fn store_named_secrets(
        &self,
        category: &str,
        identifier: &str,
        secrets: &[(String, String)],
    ) -> u32 {
        let mut failures = 0;
        for (key, value) in secrets {
            if value.is_empty() {
                continue;
            }
            if let Err(e) = self.store_secret(category, identifier, key, value) {
                log::warn!("Failed to store {category} secret '{key}' for '{identifier}': {e}");
                failures += 1;
            }
        }
        failures
    }

    /// Reads the given keys back from the keyring. Missing or unreadable
    /// entries are skipped (with a log for the latter).
    pub fn load_named_secrets(
        &self,
        category: &str,
        identifier: &str,
        keys: &[String],
    ) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for key in keys {
            match self.get_secret(category, identifier, key) {
                Ok(Some(value)) if !value.is_empty() => found.push((key.clone(), value)),
                Ok(_) => {}
                Err(e) => {
                    log::warn!("Failed to read {category} secret '{key}' for '{identifier}': {e}");
                }
            }
        }
        found
    }

    /// Deletes the given secret keys for an identifier, best-effort.
    pub fn delete_named_secrets(&self, category: &str, identifier: &str, keys: &[String]) {
        for key in keys {
            if let Err(e) = self.delete_secret(category, identifier, key) {
                log::warn!("Failed to delete {category} secret '{key}' for '{identifier}': {e}");
            }
        }
    }

    /// Clears every keyring entry associated with a saved collection request
    /// (auth material plus the per-request proxy password).
    pub fn delete_request_secrets(&self, identifier: &str) {
        const AUTH_FIELDS: &[&str] = &[
            "token",
            "pass",
            "value",
            "access_token",
            "refresh_token",
            "client_secret",
        ];
        let auth_fields: Vec<String> = AUTH_FIELDS.iter().map(|f| f.to_string()).collect();
        self.delete_named_secrets("auth", identifier, &auth_fields);
        self.delete_named_secrets("proxy", identifier, &["pass".to_string()]);
    }

    /// Stores the secret values of an `Auth` under `category:identifier:*`.
    ///
    /// Structural fields (username, header/param name, location) stay in the
    /// database; only secret material goes to the keyring. Empty secrets are
    /// skipped so re-saving a stripped config never overwrites good values
    /// with blanks.
    pub fn store_auth_secrets(
        &self,
        category: &str,
        identifier: &str,
        auth: &crate::data::auth::Auth,
    ) -> Result<(), AppError> {
        use crate::data::auth::Auth;
        match auth {
            Auth::None => Ok(()),
            Auth::BearerToken(token) if !token.is_empty() => {
                self.store_secret(category, identifier, "token", token)
            }
            Auth::BearerToken(_) => Ok(()),
            Auth::Basic { pass, .. } if !pass.is_empty() => {
                self.store_secret(category, identifier, "pass", pass)
            }
            Auth::Basic { .. } => Ok(()),
            Auth::Digest { pass, .. } if !pass.is_empty() => {
                self.store_secret(category, identifier, "pass", pass)
            }
            Auth::Digest { .. } => Ok(()),
            Auth::ApiKey { value, .. } if !value.is_empty() => {
                self.store_secret(category, identifier, "value", value)
            }
            Auth::ApiKey { .. } => Ok(()),
            Auth::OAuth2(config) => {
                if !config.access_token.is_empty() {
                    self.store_secret(category, identifier, "access_token", &config.access_token)?;
                }
                if !config.refresh_token.is_empty() {
                    self.store_secret(
                        category,
                        identifier,
                        "refresh_token",
                        &config.refresh_token,
                    )?;
                }
                if !config.client_secret.is_empty() {
                    self.store_secret(
                        category,
                        identifier,
                        "client_secret",
                        &config.client_secret,
                    )?;
                }
                Ok(())
            }
        }
    }

    /// Fills the secret fields of a (stripped) `Auth` back from the keyring.
    ///
    /// Structural fields already present in the config are kept as-is; only
    /// empty secrets are looked up. `Auth::None` and configs that still carry
    /// their secrets in memory are left untouched.
    pub fn restore_auth_secrets(
        &self,
        category: &str,
        identifier: &str,
        auth: &mut crate::data::auth::Auth,
    ) -> Result<(), AppError> {
        use crate::data::auth::Auth;
        match auth {
            Auth::None => Ok(()),
            Auth::BearerToken(token) if token.is_empty() => {
                if let Some(value) = self.get_secret(category, identifier, "token")? {
                    *token = value;
                }
                Ok(())
            }
            Auth::BearerToken(_) => Ok(()),
            Auth::Basic { pass, .. } if pass.is_empty() => {
                if let Some(value) = self.get_secret(category, identifier, "pass")? {
                    *pass = value;
                }
                Ok(())
            }
            Auth::Basic { .. } => Ok(()),
            Auth::Digest { pass, .. } if pass.is_empty() => {
                if let Some(value) = self.get_secret(category, identifier, "pass")? {
                    *pass = value;
                }
                Ok(())
            }
            Auth::Digest { .. } => Ok(()),
            Auth::ApiKey { value, .. } if value.is_empty() => {
                if let Some(v) = self.get_secret(category, identifier, "value")? {
                    *value = v;
                }
                Ok(())
            }
            Auth::ApiKey { .. } => Ok(()),
            Auth::OAuth2(config) => {
                if config.access_token.is_empty() {
                    if let Some(v) = self.get_secret(category, identifier, "access_token")? {
                        config.access_token = v;
                    }
                }
                if config.refresh_token.is_empty() {
                    if let Some(v) = self.get_secret(category, identifier, "refresh_token")? {
                        config.refresh_token = v;
                    }
                }
                if config.client_secret.is_empty() {
                    if let Some(v) = self.get_secret(category, identifier, "client_secret")? {
                        config.client_secret = v;
                    }
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct OAuth2Secrets {
    pub access_token: String,
    pub refresh_token: String,
    pub client_secret: String,
}

pub fn migrate_plaintext_tokens_to_keyring(
    store: &SecretStore,
    conn: &rusqlite::Connection,
) -> Result<u32, AppError> {
    let already_migrated = crate::persistence::database::get_app_setting(conn, "keyring_migrated")
        .is_some_and(|v| v == "true");

    if already_migrated {
        log::debug!("Keyring migration already completed, skipping");
        return Ok(0);
    }

    let mut migrated = 0u32;

    match conn.prepare(
        "SELECT id, collection_id, name, auth_type, auth_data FROM collection_requests WHERE auth_type = 'oauth2' AND auth_data IS NOT NULL"
    ) {
        Ok(mut stmt) => {
            let rows: Vec<(i32, i32, String, String, String)> = stmt
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })
                .map_err(|e| AppError::Database(e.to_string()))?
                .filter_map(std::result::Result::ok)
                .collect();

            for (id, collection_id, _name, _auth_type, auth_data) in rows {
                if let Ok(crate::data::auth::Auth::OAuth2(config)) = serde_json::from_str::<crate::data::auth::Auth>(&auth_data) {
                    let identifier = format!("col_{collection_id}_{id}");

                    if !config.access_token.is_empty()
                        && store.store_secret("oauth2", &identifier, "access_token", &config.access_token).is_ok() {
                        migrated += 1;
                    }
                    if !config.refresh_token.is_empty() {
                        let _ = store.store_secret("oauth2", &identifier, "refresh_token", &config.refresh_token);
                    }
                    if !config.client_secret.is_empty() {
                        let _ = store.store_secret("oauth2", &identifier, "client_secret", &config.client_secret);
                    }
                }

                // Sanitize auth_data in DB after migrating to keyring
                if let Ok(safe_auth) = serde_json::from_str::<crate::data::auth::Auth>(&auth_data)
                    .and_then(|a| a.to_safe_json())
                {
                    if let Err(e) = conn.execute(
                        "UPDATE collection_requests SET auth_data = ?1 WHERE id = ?2",
                        params![safe_auth, id],
                    ) {
                        log::warn!("Failed to sanitize auth_data for request {id}: {e}");
                    }
                }
            }
        }
        Err(e) => {
            log::warn!("Failed to query collection_requests for migration: {e}");
        }
    }

    match conn.prepare(
        "SELECT id, method, url, request_data FROM request_history WHERE request_data IS NOT NULL",
    ) {
        Ok(mut stmt) => {
            let rows: Vec<(i32, String, String, String)> = stmt
                .query_map([], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .map_err(|e| AppError::Database(e.to_string()))?
                .filter_map(std::result::Result::ok)
                .collect();

            for (id, _method, _url, request_data) in rows {
                if let Ok(mut request) =
                    serde_json::from_str::<crate::http_client::request::HttpRequest>(&request_data)
                {
                    if let Some(crate::data::auth::Auth::OAuth2(config)) = &request.auth {
                        let identifier = format!("hist_{id}");

                        if !config.access_token.is_empty()
                            && store
                                .store_secret(
                                    "oauth2",
                                    &identifier,
                                    "access_token",
                                    &config.access_token,
                                )
                                .is_ok()
                        {
                            migrated += 1;
                        }
                        if !config.refresh_token.is_empty() {
                            let _ = store.store_secret(
                                "oauth2",
                                &identifier,
                                "refresh_token",
                                &config.refresh_token,
                            );
                        }
                    }

                    // Sanitize auth in request_data after migration
                    if request.auth.is_some() {
                        request.auth = None;
                        if let Ok(sanitized) = serde_json::to_string(&request) {
                            if let Err(e) = conn.execute(
                                "UPDATE request_history SET request_data = ?1 WHERE id = ?2",
                                params![sanitized, id],
                            ) {
                                log::warn!("Failed to sanitize request_data for history {id}: {e}");
                            }
                        }
                    }
                }
            }
        }
        Err(e) => {
            log::warn!("Failed to query request_history for migration: {e}");
        }
    }

    log::info!("Keyring migration complete: {migrated} tokens migrated");

    let _ = crate::persistence::database::set_app_setting(conn, "keyring_migrated", "true");

    Ok(migrated)
}

/// One-time move of collection-request auth secrets (Bearer, Basic, ApiKey,
/// Digest and OAuth2) from SQLite into the keyring, followed by sanitizing
/// `auth_data` via [`crate::data::auth::Auth::to_safe_json`].
///
/// Rows are only sanitized after their secrets were stored successfully, so a
/// keyring failure can never destroy credentials. Idempotent via the
/// `auth_secrets_keyring_v1` app setting.
pub fn migrate_collection_auth_to_keyring(
    store: &SecretStore,
    conn: &rusqlite::Connection,
) -> Result<u32, AppError> {
    let already = crate::persistence::database::get_app_setting(conn, "auth_secrets_keyring_v1")
        .is_some_and(|v| v == "true");
    if already {
        return Ok(0);
    }

    let mut migrated = 0u32;
    let rows: Vec<(i32, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, auth_data FROM collection_requests WHERE auth_data IS NOT NULL")?;
        let mapped = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))?
    };

    for (id, auth_data) in rows {
        let Ok(auth) = serde_json::from_str::<crate::data::auth::Auth>(&auth_data) else {
            continue; // legacy non-JSON payloads are handled by to_safe_json below
        };

        let identifier = format!("req_{id}");
        match store.store_auth_secrets("auth", &identifier, &auth) {
            Ok(()) => migrated += 1,
            Err(e) => {
                // Never sanitize a row whose secrets could not be stored.
                log::warn!("Skipping auth migration for request {id}: {e}");
                continue;
            }
        }

        if let Ok(safe) = auth.to_safe_json() {
            if let Err(e) = conn.execute(
                "UPDATE collection_requests SET auth_data = ?1 WHERE id = ?2",
                params![safe, id],
            ) {
                log::warn!("Failed to sanitize auth_data for request {id}: {e}");
            }
        }
    }

    log::info!("Collection auth migration complete: {migrated} rows migrated");
    let _ = crate::persistence::database::set_app_setting(conn, "auth_secrets_keyring_v1", "true");
    Ok(migrated)
}

/// One-time move of environment variables flagged as secret from SQLite into
/// the keyring, followed by blanking their values in the database row.
///
/// Per environment, values are only stripped after every one of them was
/// stored successfully; otherwise the plaintext row is kept so nothing is
/// lost. The `env_secrets_keyring_v1` flag is only set when no environment
/// had failures, so a temporary keyring outage is retried on the next launch
/// (already-stripped rows have no plaintext left to move and are skipped).
pub fn migrate_environment_secrets_to_keyring(
    store: &SecretStore,
    conn: &rusqlite::Connection,
) -> Result<u32, AppError> {
    let already = crate::persistence::database::get_app_setting(conn, "env_secrets_keyring_v1")
        .is_some_and(|v| v == "true");
    if already {
        return Ok(0);
    }

    let environments = crate::persistence::database::get_environments(conn)?;
    let mut migrated = 0u32;
    let mut all_ok = true;

    for env in environments {
        let secrets: Vec<(String, String)> = env
            .variables
            .iter()
            .filter(|(key, value)| !value.is_empty() && env.secret_keys.contains(key))
            .cloned()
            .collect();
        if secrets.is_empty() {
            continue;
        }

        let identifier = crate::services::environment_service::secret_identifier(env.id);
        let failures = store.store_named_secrets("env", &identifier, &secrets);
        if failures > 0 {
            all_ok = false;
            log::warn!(
                "Keeping plaintext secrets for environment {}: {failures} values could not be stored in the keyring",
                env.id
            );
            continue;
        }

        let stripped = crate::services::environment_service::stripped_for_storage(&env);
        if let Err(e) = crate::persistence::database::update_environment(conn, &stripped) {
            log::warn!(
                "Failed to strip secret variables for environment {}: {e}",
                env.id
            );
        } else {
            migrated += 1;
        }
    }

    if all_ok {
        let _ =
            crate::persistence::database::set_app_setting(conn, "env_secrets_keyring_v1", "true");
    }
    log::info!("Environment secrets migration complete: {migrated} environments migrated");
    Ok(migrated)
}

/// One-time move of the global proxy credentials (auth password and any
/// `user:pass@` embedded in the proxy URLs) from the `global_config` app
/// setting into the keyring, stripping them from SQLite.
///
/// If the keyring is unavailable the flag is not set, so the plaintext row is
/// kept and the migration retried on the next launch.
pub fn migrate_global_proxy_password_to_keyring(
    store: &SecretStore,
    conn: &rusqlite::Connection,
) -> Result<bool, AppError> {
    let already = crate::persistence::database::get_app_setting(conn, "proxy_secret_keyring_v1")
        .is_some_and(|v| v == "true");
    if already {
        return Ok(false);
    }

    let mut config = crate::http_client::config::GlobalConfig::load(conn);
    let had_credentials =
        config.proxy_password().is_some() || config.request_config.has_embedded_proxy_credentials();
    if had_credentials {
        let failures = store.store_proxy_secrets("global_config", &mut config.request_config);
        if failures > 0 {
            log::warn!(
                "Keeping plaintext global proxy credentials: {failures} values could not be stored in the keyring"
            );
            return Ok(false);
        }
        config.save(conn)?;
    }
    crate::persistence::database::set_app_setting(conn, "proxy_secret_keyring_v1", "true")?;
    Ok(had_credentials)
}

/// One-time move of per-request proxy credentials (auth password and
/// `user:pass@` inside the proxy URLs) from `collection_requests.config_json`
/// into the keyring.
///
/// Also clears legacy `__redacted__` placeholders: newer builds may have
/// redacted the password in place without storing it anywhere, and restoring
/// that placeholder as a real password would break proxy auth.
pub fn migrate_collection_proxy_passwords_to_keyring(
    store: &SecretStore,
    conn: &rusqlite::Connection,
) -> Result<u32, AppError> {
    let already =
        crate::persistence::database::get_app_setting(conn, "collection_proxy_keyring_v1")
            .is_some_and(|v| v == "true");
    if already {
        return Ok(0);
    }

    let mut rows: Vec<(i32, String)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, config_json FROM collection_requests WHERE config_json IS NOT NULL",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((row.get::<_, i32>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in mapped.flatten() {
            rows.push(row);
        }
    }

    let mut migrated = 0u32;
    let mut all_ok = true;

    for (id, json) in rows {
        let Ok(mut config) =
            serde_json::from_str::<crate::http_client::config::RequestConfig>(&json)
        else {
            continue;
        };
        if config.proxy_password().is_none() && !config.has_embedded_proxy_credentials() {
            continue;
        }

        let identifier = format!("req_{id}");
        let failures = store.store_proxy_secrets(&identifier, &mut config);
        if failures > 0 {
            log::warn!(
                "Keeping plaintext proxy credentials for request {id}: {failures} values could not be stored in the keyring"
            );
            all_ok = false;
            continue;
        }

        match serde_json::to_string(&config) {
            Ok(clean) => {
                if let Err(e) = conn.execute(
                    "UPDATE collection_requests SET config_json = ?1 WHERE id = ?2",
                    params![clean, id],
                ) {
                    log::warn!("Failed to strip proxy credentials for request {id}: {e}");
                } else {
                    migrated += 1;
                }
            }
            Err(e) => log::warn!("Failed to serialize config for request {id}: {e}"),
        }
    }

    if all_ok {
        let _ = crate::persistence::database::set_app_setting(
            conn,
            "collection_proxy_keyring_v1",
            "true",
        );
    }
    log::info!("Collection proxy password migration complete: {migrated} rows migrated");
    Ok(migrated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> SecretStore {
        SecretStore::new()
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_and_get_secret() {
        let store = test_store();
        let result = store.store_secret("test", "id1", "field1", "my_secret_value");
        if result.is_err() {
            return;
        }
        let retrieved = store.get_secret("test", "id1", "field1").unwrap();
        assert_eq!(retrieved.as_deref(), Some("my_secret_value"));
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn get_nonexistent_secret_returns_none() {
        let store = test_store();
        let result = store.get_secret("test_nonexistent", "nonexistent", "field");
        if result.is_err() {
            return;
        }
        assert!(result.unwrap().is_none());
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn delete_secret_works() {
        let store = test_store();
        let _ = store.store_secret("test_del", "id1", "field1", "value1");
        let result = store.delete_secret("test_del", "id1", "field1");
        if result.is_err() {
            return;
        }
        let retrieved = store.get_secret("test_del", "id1", "field1").unwrap();
        assert!(retrieved.is_none());
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn delete_nonexistent_returns_false() {
        let store = test_store();
        let result = store.delete_secret("test_del_ne", "nonexistent", "field");
        if result.is_err() {
            return;
        }
        assert!(!result.unwrap());
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_and_get_oauth2_tokens() {
        let store = test_store();
        let result =
            store.store_oauth2_tokens("test_oauth", "access123", "refresh456", "secret789");
        if result.is_err() {
            return;
        }
        let secrets = store.get_oauth2_tokens("test_oauth").unwrap();
        assert_eq!(secrets.access_token, "access123");
        assert_eq!(secrets.refresh_token, "refresh456");
        assert_eq!(secrets.client_secret, "secret789");
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn delete_oauth2_tokens_clears_all() {
        let store = test_store();
        let _ = store.store_oauth2_tokens("test_oauth_del", "a", "r", "c");
        let _ = store.delete_oauth2_tokens("test_oauth_del");
        let secrets = store.get_oauth2_tokens("test_oauth_del").unwrap();
        assert!(secrets.access_token.is_empty());
        assert!(secrets.refresh_token.is_empty());
        assert!(secrets.client_secret.is_empty());
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_empty_refresh_token_not_stored() {
        let store = test_store();
        let result = store.store_oauth2_tokens("test_oauth_empty", "access", "", "secret");
        if result.is_err() {
            return;
        }
        let secrets = store.get_oauth2_tokens("test_oauth_empty").unwrap();
        assert_eq!(secrets.access_token, "access");
        assert!(secrets.refresh_token.is_empty());
    }

    #[test]
    fn build_key_format() {
        let key = SecretStore::build_key("oauth2", "my_id", "access_token");
        assert_eq!(key, "oauth2:my_id:access_token");
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_and_get_bearer_token() {
        let store = test_store();
        let result = store.store_bearer_token("test_bearer", "bearer_xyz");
        if result.is_err() {
            return;
        }
        let token = store.get_bearer_token("test_bearer").unwrap();
        assert_eq!(token.as_deref(), Some("bearer_xyz"));
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_and_get_api_key() {
        let store = test_store();
        let result = store.store_api_key("test_apikey", "key_abc");
        if result.is_err() {
            return;
        }
        let key = store.get_api_key("test_apikey").unwrap();
        assert_eq!(key.as_deref(), Some("key_abc"));
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_and_get_basic_password() {
        let store = test_store();
        let result = store.store_basic_password("test_basic", "pass123");
        if result.is_err() {
            return;
        }
        let pass = store.get_basic_password("test_basic").unwrap();
        assert_eq!(pass.as_deref(), Some("pass123"));
    }

    #[test]
    #[ignore = "triggers macOS Keychain prompt - run manually"]
    fn store_and_get_proxy_password() {
        let store = test_store();
        let result = store.store_proxy_password("test_proxy", "proxy_pass");
        if result.is_err() {
            return;
        }
        let pass = store.get_proxy_password("test_proxy").unwrap();
        assert_eq!(pass.as_deref(), Some("proxy_pass"));
    }
}
