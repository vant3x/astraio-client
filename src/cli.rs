use crate::error::AppError;
use crate::http_client::config::RequestConfig;
use crate::http_client::request::HttpRequest;
use crate::persistence::database::{self, CollectionRequest, Environment};
use crate::services::request_execution::{self, RequestDraft, RunVariables};
use clap::{Parser, Subcommand};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "astraio-cli")]
#[command(about = "Astraio CLI - HTTP client for automation and testing")]
#[command(version)]
pub struct Cli {
    /// Path to Astraio database file (defaults to the GUI database in the
    /// platform data directory)
    #[arg(short, long)]
    pub database: Option<String>,

    /// Output format
    #[arg(short, long, default_value = "text")]
    pub format: OutputFormat,

    /// Environment name to use
    #[arg(short, long)]
    pub environment: Option<String>,

    /// Request timeout in seconds
    #[arg(short, long)]
    pub timeout: Option<u64>,

    /// Allow insecure TLS connections (skip certificate verification)
    #[arg(long)]
    pub insecure: bool,

    /// Allow configured retries for non-idempotent methods such as POST and PATCH
    #[arg(long)]
    pub retry_non_idempotent: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Clone, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
    Csv,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Run a single request by ID
    Run {
        /// Request ID from collection
        #[arg(short, long)]
        id: i32,

        /// Override URL
        #[arg(short, long)]
        url: Option<String>,

        /// Override method (GET, POST, etc.)
        #[arg(short, long)]
        method: Option<String>,

        /// Request body
        #[arg(short, long)]
        body: Option<String>,

        /// Custom headers (key:value)
        #[arg(short = 'H', long, value_delimiter = ',')]
        headers: Option<Vec<String>>,
    },

    /// Run all requests in a collection
    Collection {
        /// Collection ID or name
        #[arg(short, long)]
        id: Option<i32>,

        /// Collection name (if ID not provided)
        #[arg(short, long)]
        name: Option<String>,

        /// Stop on first failure
        #[arg(short, long)]
        stop_on_failure: bool,

        /// Delay between requests in milliseconds
        #[arg(short, long, default_value = "0")]
        delay: u64,
    },

    /// Run a request from raw parameters
    Quick {
        /// URL to request
        url: String,

        /// HTTP method
        #[arg(short, long, default_value = "GET")]
        method: String,

        /// Request body
        #[arg(short, long)]
        body: Option<String>,

        /// Custom headers (key:value)
        #[arg(short = 'H', long, value_delimiter = ',')]
        headers: Option<Vec<String>>,
    },

    /// List collections and requests
    List {
        /// List type: collections, requests, environments
        #[arg(short, long, default_value = "collections")]
        r#type: String,

        /// Filter by collection ID
        #[arg(short, long)]
        collection: Option<i32>,
    },

    /// Export a portable AstraIO collection without credentials
    Export {
        /// Collection ID
        #[arg(short, long)]
        id: i32,

        /// Output file path
        #[arg(short, long)]
        output: Option<String>,
    },

    /// Import an AstraIO or Postman v2 collection from JSON
    Import {
        /// Input file path
        file: PathBuf,

        /// Collection name
        #[arg(short, long)]
        name: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
pub struct CliResult {
    pub success: bool,
    pub request: RequestInfo,
    pub response: Option<ResponseInfo>,
    pub error: Option<String>,
    pub duration_ms: u64,
}

#[derive(Serialize, Deserialize)]
pub struct RequestInfo {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct ResponseInfo {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub size: usize,
    pub truncated: bool,
    pub body_encoding: crate::http_client::response::BodyEncoding,
}

#[derive(Clone, Copy)]
struct NetworkOverrides {
    timeout: Option<Duration>,
    insecure: bool,
    retry_non_idempotent: bool,
}

impl NetworkOverrides {
    fn apply(self, config: &mut RequestConfig) {
        if let Some(timeout) = self.timeout {
            config.timeout = timeout;
        }
        if self.insecure {
            config.tls.verify_ssl = false;
        }
        if self.retry_non_idempotent {
            config.retry.allow_non_idempotent = true;
        }
    }
}

pub fn run(cli: Cli) -> Result<(), AppError> {
    let rt = tokio::runtime::Runtime::new()
        .map_err(|e| AppError::Runtime(format!("Failed to create tokio runtime: {}", e)))?;
    rt.block_on(run_async(cli))
}

async fn run_async(cli: Cli) -> Result<(), AppError> {
    // Default to the same database the GUI uses; the old ~/.astraio/data.db
    // default pointed at an empty file the GUI never reads.
    let db_path = match cli.database.as_deref() {
        Some(path) => expand_tilde(path),
        None => crate::persistence::database::default_db_path()?
            .to_string_lossy()
            .into_owned(),
    };
    let conn = database::open_at(std::path::Path::new(&db_path))?;
    crate::persistence::database::init_schema(&conn)
        .map_err(|e| AppError::Database(format!("Failed to initialize schema: {}", e)))?;
    crate::persistence::database::restrict_db_file(std::path::Path::new(&db_path));

    let store = crate::services::secret_store::SecretStore::new();
    if let Err(error) =
        crate::services::secret_store::migrate_collection_auth_to_keyring(&store, &conn)
    {
        eprintln!("{error}");
    }
    let _ = crate::services::secret_store::migrate_environment_secrets_to_keyring(&store, &conn);
    let _ = crate::services::secret_store::migrate_global_proxy_password_to_keyring(&store, &conn);
    let _ =
        crate::services::secret_store::migrate_collection_proxy_passwords_to_keyring(&store, &conn);

    let overrides = NetworkOverrides {
        timeout: cli.timeout.map(Duration::from_secs),
        insecure: cli.insecure,
        retry_non_idempotent: cli.retry_non_idempotent,
    };
    let mut global_config = crate::http_client::config::GlobalConfig::load(&conn);
    store.restore_proxy_secrets("global_config", &mut global_config.request_config);
    overrides.apply(&mut global_config.request_config);
    let max_body_size = global_config.max_body_size;
    let request_config = global_config.request_config;
    let format = cli.format;
    let environment = cli.environment;

    match cli.command {
        Commands::Run {
            id,
            url,
            method,
            body,
            headers,
        } => {
            run_single_request(
                &conn,
                id,
                url,
                method,
                body,
                headers,
                &request_config,
                overrides,
                max_body_size,
                &format,
                environment.as_deref(),
                &store,
            )
            .await?;
        }
        Commands::Collection {
            id,
            name,
            stop_on_failure,
            delay,
        } => {
            run_collection(
                &conn,
                id,
                name,
                stop_on_failure,
                delay,
                &request_config,
                overrides,
                max_body_size,
                &format,
                environment.as_deref(),
                &store,
            )
            .await?;
        }
        Commands::Quick {
            url,
            method,
            body,
            headers,
        } => {
            run_quick_request(
                &url,
                &method,
                body,
                headers,
                &request_config,
                max_body_size,
                &format,
            )
            .await?;
        }
        Commands::List { r#type, collection } => {
            list_items(&conn, &r#type, collection)?;
        }
        Commands::Export { id, output } => {
            export_collection(&conn, id, output, &store)?;
        }
        Commands::Import { file, name } => {
            import_collection(&conn, &store, file, name)?;
        }
    }

    Ok(())
}

fn expand_tilde(path: &str) -> String {
    if path.starts_with("~/") || path.starts_with("~\\") {
        if let Some(home) = dirs::home_dir() {
            return path.replacen("~", &home.to_string_lossy(), 1);
        }
    }
    path.to_string()
}

fn parse_header(raw: &str) -> Option<(String, String)> {
    let (key, value) = raw.split_once(':')?;
    let key = key.trim().to_string();
    let value = value.trim().to_string();
    if key.is_empty() {
        return None;
    }
    Some((key, value))
}

#[allow(clippy::too_many_arguments)]
async fn run_single_request(
    conn: &Connection,
    id: i32,
    url: Option<String>,
    method: Option<String>,
    body: Option<String>,
    headers: Option<Vec<String>>,
    request_config: &RequestConfig,
    overrides: NetworkOverrides,
    max_body_size: usize,
    format: &OutputFormat,
    environment: Option<&str>,
    store: &crate::services::secret_store::SecretStore,
) -> Result<(), AppError> {
    let entry = database::get_collection_request_by_id(conn, id)?
        .ok_or_else(|| AppError::Parse(format!("Request with ID {} not found", id)))?;

    let mut variables = collection_variables(conn, store, entry.collection_id, environment)?;
    let draft = saved_draft(&entry, request_config, overrides, store)?;
    let mut request = draft.prepare(&variables)?;
    let scripts = draft.scripts;
    if let Some(url) = url {
        if !crate::http_client::client::same_origin(&request.url, &url)
            && (request
                .auth
                .as_ref()
                .is_some_and(|auth| !matches!(auth, crate::data::auth::Auth::None))
                || request
                    .headers
                    .iter()
                    .any(|(name, _)| crate::persistence::redact::is_sensitive_header_name(name))
                || !request.config.sensitive_header_names.is_empty()
                || !scripts.js_pre_request.is_empty()
                || !scripts.pre_request.actions.is_empty())
        {
            return Err(AppError::Validation(
                "Use quick for a different origin, with explicitly supplied credentials."
                    .to_owned(),
            ));
        }
        request.url = url;
        if let Some(crate::data::auth::Auth::ApiKey {
            key,
            value,
            location: crate::data::auth::ApiKeyLocation::Query,
        }) = &request.auth
        {
            let mut parsed = reqwest::Url::parse(&request.url)
                .map_err(|error| AppError::Parse(format!("Invalid URL override: {error}")))?;
            parsed.query_pairs_mut().append_pair(key, value);
            request.url = parsed.to_string();
        }
    }
    if let Some(method) = method {
        request.method = method
            .parse()
            .map_err(|_| AppError::Parse(format!("Invalid HTTP method: {method}")))?;
    }
    if let Some(body) = body {
        request.body = Some(body);
        request.multipart_fields.clear();
    }
    if let Some(headers) = headers {
        for header in headers {
            let (key, value) = parse_header(&header)
                .ok_or_else(|| AppError::Validation("Malformed request header".to_owned()))?;
            request
                .headers
                .retain(|(existing, _)| !existing.eq_ignore_ascii_case(&key));
            request.headers.push((key, value));
        }
    }

    let result = request_execution::execute_saved(
        request,
        scripts,
        &mut variables,
        &mut Default::default(),
        &Default::default(),
        max_body_size,
    )
    .await?;
    let result = saved_result(result);
    print_result(&result, format);
    require_success(&result)
}

#[allow(clippy::too_many_arguments)]
async fn run_collection(
    conn: &Connection,
    id: Option<i32>,
    name: Option<String>,
    stop_on_failure: bool,
    delay: u64,
    request_config: &RequestConfig,
    overrides: NetworkOverrides,
    max_body_size: usize,
    format: &OutputFormat,
    environment: Option<&str>,
    store: &crate::services::secret_store::SecretStore,
) -> Result<(), AppError> {
    let collection_id = if let Some(id) = id {
        id
    } else if let Some(name) = &name {
        database::get_collection_by_name(conn, name)?
            .ok_or_else(|| AppError::Parse(format!("Collection '{}' not found", name)))?
            .id
    } else {
        return Err(AppError::Validation(
            "Either --id or --name must be provided".to_string(),
        ));
    };

    let requests = database::get_collection_run_requests(conn, collection_id)?;
    if requests.is_empty() {
        return Err(AppError::Validation(
            "Collection has no requests to run".to_owned(),
        ));
    }
    let mut variables = collection_variables(conn, store, collection_id, environment)?;
    let mut clients = Default::default();
    let cookies = Default::default();
    let mut results = Vec::new();
    for (i, entry) in requests.iter().enumerate() {
        eprintln!(
            "[{}/{}] {} {}",
            i + 1,
            requests.len(),
            entry.method,
            crate::persistence::redact::redact_secret_values(&entry.name, variables.secrets())
        );
        let result = match saved_draft(entry, request_config, overrides, store).and_then(|draft| {
            draft
                .prepare(&variables)
                .map(|request| (request, draft.scripts))
        }) {
            Ok((request, scripts)) => {
                request_execution::execute_saved(
                    request,
                    scripts,
                    &mut variables,
                    &mut clients,
                    &cookies,
                    max_body_size,
                )
                .await
            }
            Err(error) => Err(error),
        }
        .map(saved_result)
        .unwrap_or_else(|error| CliResult {
            success: false,
            request: RequestInfo {
                method: entry.method.clone(),
                url: crate::persistence::redact::redact_url(&entry.url),
                headers: Vec::new(),
                body: None,
            },
            response: None,
            error: Some(error.to_string()),
            duration_ms: 0,
        });

        let failed = !result.success;
        if *format == OutputFormat::Text {
            print_result(&result, format);
        }
        results.push(result);
        if failed && stop_on_failure {
            break;
        }
        if delay > 0 && i + 1 < requests.len() {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
    }
    let passed = results.iter().filter(|result| result.success).count();
    let failed = results.len() - passed;
    let pending = requests.len() - results.len();
    eprintln!("Passed: {passed}, failed: {failed}, pending: {pending}");

    match format {
        OutputFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "total": requests.len(), "passed": passed, "failed": failed, "pending": pending, "results": results
            }))?
        ),
        OutputFormat::Csv => {
            let mut writer = csv::Writer::from_writer(std::io::stdout());
            writer
                .write_record(["method", "url", "status", "success", "duration_ms", "error"])
                .map_err(|error| AppError::Io(error.to_string()))?;
            for result in &results {
                writer
                    .write_record([
                        result.request.method.as_str(),
                        result.request.url.as_str(),
                        &result
                            .response
                            .as_ref()
                            .map(|response| response.status.to_string())
                            .unwrap_or_default(),
                        &result.success.to_string(),
                        &result.duration_ms.to_string(),
                        result.error.as_deref().unwrap_or_default(),
                    ])
                    .map_err(|error| AppError::Io(error.to_string()))?;
            }
            writer.flush()?;
        }
        OutputFormat::Text => {}
    }
    if failed > 0 {
        return Err(AppError::Validation(format!(
            "Collection run failed: {failed} request(s) failed"
        )));
    }
    Ok(())
}

async fn run_quick_request(
    url: &str,
    method: &str,
    body: Option<String>,
    headers: Option<Vec<String>>,
    request_config: &RequestConfig,
    max_body_size: usize,
    format: &OutputFormat,
) -> Result<(), AppError> {
    let mut request = HttpRequest {
        method: method
            .parse()
            .map_err(|_| AppError::Parse(format!("Invalid HTTP method: {}", method)))?,
        url: url.to_string(),
        headers: Vec::new(),
        body,
        config: request_config.clone(),
        multipart_fields: Vec::new(),
        auth: None,
    };

    if let Some(h) = headers {
        for header in h {
            if let Some((key, value)) = parse_header(&header) {
                request.headers.push((key, value));
            } else {
                return Err(AppError::Validation("Malformed request header".into()));
            }
        }
    }

    let result = execute_request(&request, max_body_size).await?;
    print_result(&result, format);
    require_success(&result)
}

fn list_items(conn: &Connection, r#type: &str, collection_id: Option<i32>) -> Result<(), AppError> {
    match r#type {
        "collections" => {
            let collections = database::get_collections(conn)?;
            println!("Collections ({}):\n", collections.len());
            for c in &collections {
                println!("  [{}] {}", c.id, c.name);
            }
        }
        "requests" => {
            let cid = collection_id.ok_or_else(|| {
                AppError::Validation("--collection required for listing requests".to_string())
            })?;
            let requests = database::get_collection_requests(conn, cid, None)?;
            println!("Requests in collection {} ({}):\n", cid, requests.len());
            for r in &requests {
                println!("  [{}] {} {} {}", r.id, r.method, r.name, r.url);
            }
        }
        "environments" => {
            let envs = database::get_environments(conn)?;
            println!("Environments ({}):\n", envs.len());
            for e in &envs {
                println!("  [{}] {}", e.id, e.name);
            }
        }
        _ => return Err(AppError::Parse(format!("Unknown list type: {}", r#type))),
    }
    Ok(())
}

fn export_collection(
    conn: &Connection,
    id: i32,
    output: Option<String>,
    store: &crate::services::secret_store::SecretStore,
) -> Result<(), AppError> {
    let export_data = crate::services::collection_transfer::export(conn, store, id)?;
    let json = serde_json::to_string_pretty(&export_data)?;

    if let Some(path) = output {
        std::fs::write(&path, &json)?;
        println!("Exported to {}", path);
    } else {
        println!("{}", json);
    }

    Ok(())
}

fn import_collection(
    conn: &Connection,
    store: &crate::services::secret_store::SecretStore,
    file: PathBuf,
    name: Option<String>,
) -> Result<(), AppError> {
    let content = std::fs::read_to_string(&file)
        .map_err(|e| AppError::Io(format!("Failed to read file {}: {}", file.display(), e)))?;
    let report = crate::services::collection_transfer::import(conn, store, &content, name)?;
    println!(
        "Imported {} requests into {}",
        report.request_count, report.name
    );
    for warning in report.warnings {
        eprintln!("Warning: {warning}");
    }
    Ok(())
}

fn require_success(result: &CliResult) -> Result<(), AppError> {
    if result.success {
        Ok(())
    } else {
        let error = result.error.clone().unwrap_or_else(|| {
            result
                .response
                .as_ref()
                .map(|response| format!("HTTP {}", response.status))
                .unwrap_or_else(|| "Request failed".to_owned())
        });
        Err(AppError::Validation(error))
    }
}

fn collection_variables(
    conn: &Connection,
    store: &crate::services::secret_store::SecretStore,
    collection_id: i32,
    environment: Option<&str>,
) -> Result<RunVariables, AppError> {
    let mut collection = database::get_collection_by_id(conn, collection_id)?;
    if let Some(collection) = &mut collection {
        crate::services::collection_service::restore_collection_secrets(store, collection);
    }
    let environment = environment
        .map(|name| {
            get_environment_by_name(conn, store, name)
                .ok_or_else(|| AppError::Validation(format!("Environment '{name}' not found")))
        })
        .transpose()?;
    Ok(RunVariables::new(collection.as_ref(), environment.as_ref()))
}

fn saved_draft(
    entry: &CollectionRequest,
    defaults: &RequestConfig,
    overrides: NetworkOverrides,
    store: &crate::services::secret_store::SecretStore,
) -> Result<RequestDraft, AppError> {
    let mut draft = RequestDraft::from_saved(entry, defaults, store)?;
    overrides.apply(&mut draft.config);
    Ok(draft)
}

fn saved_result(result: request_execution::RunResult) -> CliResult {
    let mut report = cli_response(&result.request, result.response, result.secrets);
    if let Some(error) = result.error {
        report.success = false;
        report.error = Some(error);
    }
    report
}

fn get_environment_by_name(
    conn: &Connection,
    store: &crate::services::secret_store::SecretStore,
    name: &str,
) -> Option<Environment> {
    let mut env = database::get_environments(conn)
        .ok()?
        .into_iter()
        .find(|e| e.name == name)?;
    crate::services::environment_service::restore_env_secrets(store, &mut env);
    Some(env)
}

async fn execute_request(
    request: &HttpRequest,
    max_body_size: usize,
) -> Result<CliResult, AppError> {
    let client = crate::http_client::client::build_client(&request.config)?;
    let secrets = request_execution::request_secrets(request, &RunVariables::default());
    let cookies = std::sync::Mutex::default();
    let response = crate::http_client::client::execute(
        &client,
        request.clone(),
        max_body_size,
        None,
        Some(&cookies),
    )
    .await
    .map_err(|error| request_execution::redact_error(error, &secrets))?;
    Ok(cli_response(request, response, secrets))
}

fn cli_response(
    request: &HttpRequest,
    response: crate::http_client::response::HttpResponse,
    secrets: Vec<String>,
) -> CliResult {
    use crate::persistence::redact::{is_sensitive_header_name, redact_secret_values, redact_url};
    let marked = |name: &str| {
        request
            .config
            .sensitive_header_names
            .iter()
            .any(|secret| name.eq_ignore_ascii_case(secret))
    };
    let headers = |values: &[(String, String)]| {
        values
            .iter()
            .map(|(name, value)| {
                let sensitive = is_sensitive_header_name(name)
                    || marked(name)
                    || matches!(&request.auth,
            Some(crate::data::auth::Auth::ApiKey { key, .. }) if key.eq_ignore_ascii_case(name));
                (
                    name.clone(),
                    if sensitive {
                        "__redacted__".to_owned()
                    } else {
                        redact_secret_values(value, &secrets)
                    },
                )
            })
            .collect()
    };
    CliResult {
        success: (200..300).contains(&response.status),
        request: RequestInfo {
            method: request.method.to_string(),
            url: redact_secret_values(&redact_url(&request.url), &secrets),
            headers: headers(&request.headers),
            body: request
                .body
                .as_ref()
                .map(|body| redact_secret_values(body, &secrets)),
        },
        response: Some(ResponseInfo {
            status: response.status,
            headers: headers(&response.headers),
            body: crate::persistence::redact::redact_response_body(
                &response.body,
                &response.body_encoding,
                &secrets,
            ),
            size: usize::try_from(response.size).unwrap_or(usize::MAX),
            truncated: response.truncated,
            body_encoding: response.body_encoding,
        }),
        error: None,
        duration_ms: response.duration.as_millis() as u64,
    }
}

fn print_result(result: &CliResult, format: &OutputFormat) {
    match format {
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(result).unwrap_or_default()
            );
        }
        OutputFormat::Csv => {
            if let Some(resp) = &result.response {
                println!("status,body_size,duration_ms");
                println!("{},{},{}", resp.status, resp.size, result.duration_ms);
                println!("\n{}", resp.body);
            } else if let Some(err) = &result.error {
                eprintln!("error: {}", err);
            }
        }
        OutputFormat::Text => {
            if let Some(resp) = &result.response {
                println!("Status: {}", resp.status);
                println!("Size: {} bytes", resp.size);
                println!("Duration: {}ms", result.duration_ms);
                println!("\nHeaders:");
                for (k, v) in &resp.headers {
                    println!("  {}: {}", k, v);
                }
                if resp.truncated {
                    println!("Response body truncated at the configured limit.");
                }
                println!("\nBody:");
                println!("{}", resp.body);
            } else if let Some(err) = &result.error {
                eprintln!("Error: {}", err);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn all_commands_have_distinct_argument_names() {
        Cli::command().debug_assert();
    }
}
