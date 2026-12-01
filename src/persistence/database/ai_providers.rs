use crate::ai::types::AiProviderConfig;
use rusqlite::{params, Connection, Result};

pub fn get_all_ai_providers(conn: &Connection) -> Result<Vec<AiProviderConfig>> {
    let mut stmt = conn.prepare(
        "SELECT id, provider, name, base_url, model, max_tokens, temperature, is_default
         FROM ai_provider_configs ORDER BY is_default DESC, name ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        let provider_str: String = row.get(1)?;
        let provider = crate::ai::types::AiProvider::parse(&provider_str);
        Ok(AiProviderConfig {
            id: Some(row.get(0)?),
            provider,
            name: row.get(2)?,
            base_url: row.get(3)?,
            model: row.get(4)?,
            max_tokens: row.get::<_, i64>(5)? as u32,
            temperature: row.get(6)?,
            is_default: row.get::<_, i64>(7)? != 0,
        })
    })?;
    rows.collect()
}

pub fn insert_ai_provider(conn: &Connection, config: &AiProviderConfig) -> Result<i32> {
    let now = chrono::Utc::now().to_rfc3339();
    let provider_str = config.provider.to_string();
    let mut stmt = conn.prepare(
        "INSERT INTO ai_provider_configs (provider, name, base_url, model, max_tokens, temperature, is_default, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    stmt.execute(params![
        provider_str,
        config.name,
        config.base_url,
        config.model,
        config.max_tokens as i64,
        config.temperature,
        config.is_default as i64,
        now,
        now,
    ])?;
    Ok(conn.last_insert_rowid() as i32)
}

pub fn update_ai_provider(conn: &Connection, id: i32, config: &AiProviderConfig) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let provider_str = config.provider.to_string();
    conn.execute(
        "UPDATE ai_provider_configs SET provider=?1, name=?2, base_url=?3, model=?4,
         max_tokens=?5, temperature=?6, is_default=?7, updated_at=?8 WHERE id=?9",
        params![
            provider_str,
            config.name,
            config.base_url,
            config.model,
            config.max_tokens as i64,
            config.temperature,
            config.is_default as i64,
            now,
            id,
        ],
    )?;
    Ok(())
}

pub fn delete_ai_provider(conn: &Connection, id: i32) -> Result<()> {
    conn.execute("DELETE FROM ai_provider_configs WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_default_ai_provider(conn: &Connection, id: i32) -> Result<()> {
    conn.execute(
        "UPDATE ai_provider_configs SET is_default = (id = ?1)",
        [id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::types::AiProvider;

    fn test_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::persistence::database::init_schema(&conn).unwrap();
        conn
    }

    fn make_config(provider: AiProvider, name: &str) -> AiProviderConfig {
        AiProviderConfig {
            id: None,
            provider,
            name: name.to_string(),
            base_url: "https://example.com/v1".to_string(),
            model: "test-model".to_string(),
            max_tokens: 1024,
            temperature: 0.5,
            is_default: false,
        }
    }

    #[test]
    fn roundtrip_preserves_all_provider_variants() {
        let conn = test_conn();
        for provider in AiProvider::all() {
            let config = make_config(provider.clone(), &format!("test-{provider}"));
            let id = insert_ai_provider(&conn, &config).unwrap();
            let loaded = get_all_ai_providers(&conn).unwrap();
            let found = loaded
                .iter()
                .find(|c| c.name == config.name)
                .unwrap_or_else(|| panic!("provider row for {provider} not found"));
            assert_eq!(found.id, Some(id));
            assert_eq!(
                found.provider, *provider,
                "roundtrip corrupted provider type for {provider}"
            );
            assert_eq!(found.model, config.model);
            assert_eq!(found.base_url, config.base_url);
        }
    }

    #[test]
    fn reads_legacy_display_strings_written_by_older_versions() {
        let conn = test_conn();
        conn.execute(
            "INSERT INTO ai_provider_configs
             (provider, name, base_url, model, max_tokens, temperature, is_default, created_at, updated_at)
             VALUES
             ('OpenAI', 'legacy-openai', 'https://api.openai.com/v1', 'gpt-4o', 4096, 0.7, 0, 'now', 'now'),
             ('Google Gemini', 'legacy-gemini', 'https://gemini.example', 'gemini-2.0-flash', 4096, 0.7, 0, 'now', 'now'),
             ('OpenRouter', 'legacy-openrouter', 'https://openrouter.ai', 'openai/gpt-4o', 4096, 0.7, 0, 'now', 'now')",
            [],
        )
        .unwrap();

        let loaded = get_all_ai_providers(&conn).unwrap();
        let by_name = |n: &str| {
            loaded
                .iter()
                .find(|c| c.name == n)
                .unwrap_or_else(|| panic!("missing row {n}"))
        };
        assert_eq!(by_name("legacy-openai").provider, AiProvider::OpenAi);
        assert_eq!(by_name("legacy-gemini").provider, AiProvider::Gemini);
        assert_eq!(
            by_name("legacy-openrouter").provider,
            AiProvider::OpenRouter
        );
    }

    #[test]
    fn update_preserves_provider_type() {
        let conn = test_conn();
        let mut config = make_config(AiProvider::Gemini, "gemini-main");
        config.is_default = true;
        let id = insert_ai_provider(&conn, &config).unwrap();
        config.id = Some(id);
        config.model = "gemini-1.5-pro".to_string();
        update_ai_provider(&conn, id, &config).unwrap();

        let loaded = get_all_ai_providers(&conn).unwrap();
        let found = loaded.iter().find(|c| c.id == Some(id)).unwrap();
        assert_eq!(found.provider, AiProvider::Gemini);
        assert_eq!(found.model, "gemini-1.5-pro");
        assert!(found.is_default);
    }
}
