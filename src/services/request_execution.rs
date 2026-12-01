use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use crate::data::auth::{ApiKeyLocation, Auth};
use crate::error::AppError;
use crate::http_client::{
    client::{self, ClientCache},
    config::RequestConfig,
    request::{HttpRequest, MultipartField, MultipartValue},
    response::HttpResponse,
};
use crate::persistence::{
    database::{Collection, CollectionBodyType, CollectionRequest, Environment},
    redact,
};
use crate::protocols::{
    script_engine::{ScriptEngineV2, ScriptOutput},
    scripts::{RequestScripts, Script, ScriptAction, ScriptContext, ScriptEngine},
};
use crate::services::{
    request_restoration::{collection_auth, SECRET_FIELD_PREFIX},
    secret_store::SecretStore,
};

#[derive(Debug, Clone)]
pub struct RequestDraft {
    pub url: String,
    pub method: String,
    pub headers: Vec<RequestField>,
    pub params: Vec<RequestField>,
    pub body: RequestBody,
    pub auth: Auth,
    pub config: RequestConfig,
    pub scripts: RequestScripts,
}

#[derive(Debug, Clone)]
pub struct RequestField {
    pub name: String,
    pub value: String,
    pub secret: bool,
}

impl RequestField {
    fn saved(name: &str, value: &str) -> Self {
        Self {
            name: name.to_owned(),
            value: value.to_owned(),
            secret: value.starts_with(SECRET_FIELD_PREFIX) || redact::is_redacted(value),
        }
    }
}

#[derive(Debug, Clone)]
pub enum RequestBody {
    Text(Option<String>, &'static str),
    Form(Vec<(String, String)>),
    Multipart(Vec<MultipartField>),
}

#[derive(Debug, Clone, Default)]
pub struct RunVariables {
    values: HashMap<String, String>,
    secret_keys: HashSet<String>,
    secrets: Vec<String>,
}

impl RunVariables {
    pub fn new(collection: Option<&Collection>, environment: Option<&Environment>) -> Self {
        let mut vars = Self::default();
        if let Some(collection) = collection {
            vars.values.extend(collection.variables.iter().cloned());
            vars.secret_keys
                .extend(collection.secret_keys.iter().cloned());
        }
        if let Some(environment) = environment {
            vars.remember_secrets();
            vars.values.extend(environment.variables.iter().cloned());
            vars.secret_keys
                .extend(environment.secret_keys.iter().cloned());
        }
        vars.remember_secrets();
        vars
    }

    fn remember_secrets(&mut self) {
        for key in &self.secret_keys {
            if let Some(value) = self.values.get(key).filter(|value| !value.is_empty()) {
                if !self.secrets.contains(value) {
                    self.secrets.push(value.clone());
                }
            }
        }
    }

    pub fn secrets(&self) -> &[String] {
        &self.secrets
    }

    fn resolve(&self, source: &str) -> String {
        if !source.contains("{{") {
            return source.to_owned();
        }
        let mut text = source.to_owned();
        for _ in 0..10 {
            let mut result = String::new();
            let mut remaining = text.as_str();
            while let Some((before, tail)) = remaining.split_once("{{") {
                let Some((key, after)) = tail.split_once("}}") else {
                    break;
                };
                result.push_str(before);
                if let Some(value) = self
                    .values
                    .get(key)
                    .filter(|value| !self.secret_keys.contains(key) || !value.is_empty())
                {
                    result.push_str(value);
                } else {
                    result.push_str("{{");
                    result.push_str(key);
                    result.push_str("}}");
                }
                remaining = after;
            }
            result.push_str(remaining);
            if result == text {
                return result;
            }
            text = result;
        }
        text
    }
}

impl RequestDraft {
    pub fn from_saved(
        entry: &CollectionRequest,
        defaults: &RequestConfig,
        store: &SecretStore,
    ) -> Result<Self, AppError> {
        if entry.body_type == CollectionBodyType::Graphql {
            return Err(AppError::Validation(
                "Saved GraphQL operations must be run in the GraphQL view".into(),
            ));
        }

        let saved_config: Option<RequestConfig> = entry
            .config_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| AppError::Validation("Invalid saved request configuration".into()))?;
        let identifier = saved_config.as_ref().map_or_else(
            || format!("req_{}", entry.id),
            |config| config.request_keyring_id(entry.id),
        );
        let mut config = saved_config
            .as_ref()
            .map_or_else(|| defaults.clone(), |config| config.effective(defaults));
        if saved_config
            .as_ref()
            .is_some_and(|config| !config.inherit_network_settings)
        {
            store.restore_proxy_secrets(&identifier, &mut config);
        }

        let mut auth =
            collection_auth(&entry.auth_type, entry.auth_data.as_deref()).unwrap_or_default();
        store.restore_auth_secrets("auth", &identifier, &mut auth)?;
        let mut headers: Vec<_> = entry
            .headers
            .iter()
            .map(|(key, value)| RequestField::saved(key, value))
            .collect();
        let mut params: Vec<_> = entry
            .params
            .iter()
            .map(|(key, value)| RequestField::saved(key, value))
            .collect();
        for field in headers.iter_mut().chain(&mut params) {
            if let Some(reference) = field.value.strip_prefix(SECRET_FIELD_PREFIX) {
                field.value = store
                    .get_secret("request_field", &identifier, reference)?
                    .ok_or_else(|| {
                        AppError::Validation(format!(
                            "Enter a value for secret field '{}'",
                            field.name
                        ))
                    })?;
            }
        }
        let body = match &entry.body_type {
            CollectionBodyType::Multipart => RequestBody::Multipart(
                entry
                    .body
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()
                    .map_err(|_| AppError::Validation("Invalid saved multipart body".into()))?
                    .unwrap_or_default(),
            ),
            CollectionBodyType::FormUrlencoded => RequestBody::Form(
                url::form_urlencoded::parse(entry.body.as_deref().unwrap_or_default().as_bytes())
                    .into_owned()
                    .collect(),
            ),
            kind => RequestBody::Text(
                entry.body.clone(),
                match kind {
                    CollectionBodyType::Json => "application/json",
                    CollectionBodyType::Xml => "application/xml",
                    CollectionBodyType::Html => "text/html",
                    CollectionBodyType::Binary => "application/octet-stream",
                    _ => "text/plain",
                },
            ),
        };
        let scripts = entry
            .scripts
            .as_deref()
            .map(RequestScripts::from_json)
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            url: entry.url.clone(),
            method: entry.method.clone(),
            headers,
            params,
            body,
            auth,
            config,
            scripts,
        })
    }

    pub fn prepare(&self, variables: &RunVariables) -> Result<HttpRequest, AppError> {
        self.build(variables, true)
    }

    pub fn build_without_auth(&self) -> Result<HttpRequest, AppError> {
        self.build(&RunVariables::default(), false)
    }

    fn build(&self, variables: &RunVariables, sending: bool) -> Result<HttpRequest, AppError> {
        let resolve = |s: &str| variables.resolve(s);
        let mut url = resolve(self.url.trim());
        let mut existing = query_pairs(&url);
        for param in self.params.iter().filter(|field| !field.name.is_empty()) {
            let name = resolve(&param.name);
            let value = resolve(&param.value);
            if sending && (redact::is_redacted(&value) || (param.secret && value.is_empty())) {
                return Err(AppError::Validation(format!(
                    "Enter a value for query parameter '{}'",
                    param.name
                )));
            }
            if let Some(index) = existing
                .iter()
                .position(|pair| pair.0 == name && pair.1 == value)
            {
                existing.remove(index);
            } else {
                append_query(&mut url, &name, &value);
            }
        }
        let mut headers = Vec::new();
        let mut config = self.config.clone();
        for header in self.headers.iter().filter(|field| !field.name.is_empty()) {
            let name = resolve(&header.name);
            let value = resolve(&header.value);
            if sending && (redact::is_redacted(&value) || (header.secret && value.is_empty())) {
                return Err(AppError::Validation(format!(
                    "Enter a value for header '{}'",
                    header.name
                )));
            }
            if header.secret {
                config.sensitive_header_names.push(name.clone());
            }
            headers.push((name, value));
        }
        let mut auth = if sending {
            self.auth.clone()
        } else {
            Auth::None
        };
        if sending {
            resolve_auth(&mut auth, &resolve);
            match &auth {
                Auth::BearerToken(value) if !value.is_empty() => {
                    headers.push(("Authorization".into(), format!("Bearer {value}")));
                }
                Auth::OAuth2(auth) if !auth.access_token.is_empty() => {
                    headers.push((
                        "Authorization".into(),
                        format!("Bearer {}", auth.access_token),
                    ));
                }
                Auth::Basic { user, pass } if !user.is_empty() || !pass.is_empty() => {
                    use base64::Engine;
                    let encoded =
                        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                    headers.push(("Authorization".into(), format!("Basic {encoded}")));
                }
                Auth::ApiKey {
                    key,
                    value,
                    location,
                } if !key.is_empty() => match location {
                    ApiKeyLocation::Header => headers.push((key.clone(), value.clone())),
                    ApiKeyLocation::Query => append_query(&mut url, key, value),
                },
                _ => {}
            }
        }
        let (body, multipart_fields, content_type) = match &self.body {
            RequestBody::Text(body, kind) => {
                let body = body.as_deref().map(resolve);
                let kind =
                    if *kind == "text/plain" && body.as_deref().is_some_and(is_json_container) {
                        "application/json"
                    } else {
                        kind
                    };
                (body, Vec::new(), Some(kind))
            }
            RequestBody::Form(fields) => {
                let pairs = fields
                    .iter()
                    .filter(|(name, _)| !name.is_empty())
                    .map(|(key, value)| {
                        format!(
                            "{}={}",
                            urlencoding::encode(&resolve(key)),
                            urlencoding::encode(&resolve(value))
                        )
                    })
                    .collect::<Vec<_>>();
                (
                    (!pairs.is_empty()).then(|| pairs.join("&")),
                    Vec::new(),
                    Some("application/x-www-form-urlencoded"),
                )
            }
            RequestBody::Multipart(fields) => {
                let fields = fields
                    .iter()
                    .filter(|field| !field.name.is_empty())
                    .map(|field| MultipartField {
                        name: resolve(&field.name),
                        value: match &field.value {
                            MultipartValue::Text(value) => MultipartValue::Text(resolve(value)),
                            MultipartValue::File { path, filename } => MultipartValue::File {
                                path: resolve(path),
                                filename: filename.as_deref().map(resolve),
                            },
                        },
                    })
                    .collect();
                (None, fields, None)
            }
        };
        if body.is_some()
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            if let Some(content_type) = content_type {
                headers.push(("Content-Type".into(), content_type.to_owned()));
            }
        }
        Ok(HttpRequest {
            method: self
                .method
                .parse()
                .map_err(|_| AppError::Validation("Invalid HTTP method".into()))?,
            url,
            headers,
            body,
            config,
            multipart_fields,
            auth: Some(auth),
        })
    }
}

fn resolve_auth(auth: &mut Auth, resolve: &impl Fn(&str) -> String) {
    match auth {
        Auth::BearerToken(token) => *token = resolve(token),
        Auth::Basic { user, pass } | Auth::Digest { user, pass } => {
            *user = resolve(user);
            *pass = resolve(pass);
        }
        Auth::ApiKey { key, value, .. } => {
            *key = resolve(key);
            *value = resolve(value);
        }
        Auth::OAuth2(config) => {
            for field in [
                &mut config.auth_url,
                &mut config.token_url,
                &mut config.device_auth_url,
                &mut config.client_id,
                &mut config.client_secret,
                &mut config.scopes,
                &mut config.redirect_uri,
                &mut config.access_token,
                &mut config.refresh_token,
            ] {
                *field = resolve(field);
            }
        }
        Auth::None => {}
    }
}

fn is_json_container(body: &str) -> bool {
    matches!(body.trim_start().as_bytes().first(), Some(b'{' | b'['))
        && serde_json::from_str::<serde_json::Value>(body).is_ok()
}

pub(crate) fn validate_request(request: &HttpRequest) -> Result<(), AppError> {
    let url = reqwest::Url::parse(&request.url)
        .map_err(|_| AppError::Validation("Enter a valid HTTP or HTTPS URL".into()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::Validation(
            "Enter a valid HTTP or HTTPS URL".into(),
        ));
    }
    if url
        .query_pairs()
        .any(|(_, value)| redact::is_redacted(&value))
    {
        return Err(AppError::Validation(
            "Replace the redacted query value before sending".into(),
        ));
    }
    if request.auth.as_ref().is_some_and(|auth| match auth {
        Auth::BearerToken(value) | Auth::ApiKey { value, .. } => {
            value.contains("{{") || redact::is_redacted(value)
        }
        Auth::Basic { user, pass } | Auth::Digest { user, pass } => {
            user.contains("{{") || pass.contains("{{") || redact::is_redacted(pass)
        }
        Auth::OAuth2(config) => {
            config.access_token.contains("{{") || redact::is_redacted(&config.access_token)
        }
        Auth::None => false,
    }) {
        return Err(AppError::Validation(
            "Resolve the authentication credentials before sending".into(),
        ));
    }
    if request.headers.iter().any(|(name, value)| {
        (redact::is_sensitive_header_name(name)
            || request
                .config
                .sensitive_header_names
                .iter()
                .any(|secret| secret.eq_ignore_ascii_case(name)))
            && (value.contains("{{") || redact::is_redacted(value))
    }) {
        return Err(AppError::Validation(
            "Resolve the credential headers before sending".into(),
        ));
    }
    if request
        .multipart_fields
        .iter()
        .any(|field| matches!(&field.value, MultipartValue::File { path, .. } if path.is_empty()))
    {
        return Err(AppError::Validation(
            "Select the local files for this multipart request".into(),
        ));
    }
    Ok(())
}

pub(crate) fn query_pairs(url: &str) -> Vec<(String, String)> {
    url.split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map_or_else(Vec::new, |(_, query)| {
            url::form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect()
        })
}

pub(crate) fn append_query(url: &mut String, key: &str, value: &str) {
    let index = url.find('#').unwrap_or(url.len());
    let base = &url[..index];
    let separator = if base.ends_with(['?', '&']) {
        ""
    } else if base.contains('?') {
        "&"
    } else {
        "?"
    };
    let pair = format!(
        "{separator}{}={}",
        urlencoding::encode(key),
        urlencoding::encode(value)
    );
    url.insert_str(index, &pair);
}

fn is_javascript(source: &str) -> bool {
    let source = source.trim();
    !source.is_empty()
        && source
            .lines()
            .any(|line| !line.trim_start().starts_with("//"))
        && serde_json::from_str::<Script>(source).is_err()
}

pub(crate) fn has_pre_script(scripts: &RequestScripts) -> bool {
    is_javascript(&scripts.js_pre_request) || !scripts.pre_request.actions.is_empty()
}

pub(crate) fn has_post_script(scripts: &RequestScripts) -> bool {
    is_javascript(&scripts.js_post_response) || !scripts.post_response.actions.is_empty()
}

pub(crate) fn run_pre_script(
    scripts: &RequestScripts,
    request: &mut HttpRequest,
    variables: &mut RunVariables,
) -> Result<(ScriptOutput, u64), AppError> {
    let (output, delay) = if is_javascript(&scripts.js_pre_request) {
        (
            ScriptEngineV2::execute_pre_request(
                &scripts.js_pre_request,
                request,
                &mut variables.values,
            )?,
            0,
        )
    } else {
        let mut context = ScriptContext::new();
        context.variables.clone_from(&variables.values);
        ScriptEngine::execute_pre_request(&scripts.pre_request, request, &mut context)?;
        let delay = scripts
            .pre_request
            .actions
            .iter()
            .filter_map(|action| match action {
                ScriptAction::Delay { ms } => Some(*ms),
                _ => None,
            })
            .fold(0, u64::saturating_add);
        (from_legacy(context), delay)
    };
    variables.values.clone_from(&output.variables);
    variables.remember_secrets();
    Ok((output, delay))
}

pub(crate) fn run_post_script(
    scripts: &RequestScripts,
    response: &HttpResponse,
    variables: &mut RunVariables,
) -> Result<ScriptOutput, AppError> {
    let output = if is_javascript(&scripts.js_post_response) {
        ScriptEngineV2::execute_post_response(
            &scripts.js_post_response,
            response,
            &mut variables.values,
        )?
    } else {
        let mut context = ScriptContext::new();
        context.variables.clone_from(&variables.values);
        ScriptEngine::execute_post_response(&scripts.post_response, response, &mut context)?;
        from_legacy(context)
    };
    variables.values.clone_from(&output.variables);
    variables.remember_secrets();
    Ok(output)
}

fn from_legacy(context: ScriptContext) -> ScriptOutput {
    ScriptOutput {
        variables: context.variables,
        logs: context.logs,
        errors: context.errors,
        test_results: Vec::new(),
    }
}

pub(crate) fn script_failure(output: &ScriptOutput) -> Option<String> {
    let errors = output
        .errors
        .iter()
        .cloned()
        .chain(
            output
                .test_results
                .iter()
                .filter(|test| !test.passed)
                .map(|test| {
                    format!(
                        "{}: {}",
                        test.name,
                        test.message.as_deref().unwrap_or("assertion failed")
                    )
                }),
        )
        .collect::<Vec<_>>();
    (!errors.is_empty()).then(|| errors.join("; "))
}

pub(crate) fn request_secrets(request: &HttpRequest, variables: &RunVariables) -> Vec<String> {
    let mut values = variables.secrets().to_vec();
    values.extend(
        request
            .auth
            .as_ref()
            .into_iter()
            .flat_map(Auth::secret_values),
    );
    values.extend(
        request
            .headers
            .iter()
            .filter_map(|(name, value)| {
                let sensitive = redact::is_sensitive_header_name(name)
                    || request
                        .config
                        .sensitive_header_names
                        .iter()
                        .any(|secret| secret.eq_ignore_ascii_case(name));
                sensitive.then(|| redact::credential_header_values(name, value))
            })
            .flatten(),
    );
    values.extend(
        query_pairs(&request.url)
            .into_iter()
            .filter(|(name, _)| redact::is_sensitive_query_name(name))
            .map(|(_, value)| value),
    );
    values.extend(proxy_secrets(&request.config));
    values.extend(url_secrets(&request.url));
    values.retain(|value| !value.is_empty());
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values.dedup();
    values
}

pub(crate) fn url_secrets(url: &str) -> Vec<String> {
    let Some(url) = reqwest::Url::parse(url).ok() else {
        return Vec::new();
    };
    url.password()
        .into_iter()
        .filter_map(|password| {
            urlencoding::decode(password)
                .ok()
                .map(|value| value.into_owned())
        })
        .collect()
}

pub(crate) fn proxy_secrets(config: &RequestConfig) -> Vec<String> {
    let mut values: Vec<String> = config.proxy_password().into_iter().collect();
    for url in config
        .proxy_url
        .iter()
        .chain(config.proxy.iter().map(|proxy| &proxy.url))
    {
        values.extend(url_secrets(url));
    }
    values
}

pub(crate) struct RunResult {
    pub request: HttpRequest,
    pub response: HttpResponse,
    pub error: Option<String>,
    pub secrets: Vec<String>,
}

pub(crate) async fn execute_saved(
    mut request: HttpRequest,
    scripts: RequestScripts,
    variables: &mut RunVariables,
    clients: &mut ClientCache,
    cookies: &Mutex<crate::cookie::CookieJar>,
    limit: usize,
) -> Result<RunResult, AppError> {
    let mut secrets = request_secrets(&request, variables);
    let mut delay = 0;
    if has_pre_script(&scripts) {
        let mut vars = variables.clone();
        let pre = scripts.clone();
        let mut draft = request.clone();
        let (prepared, vars, output) = tokio::task::spawn_blocking(move || {
            let output = run_pre_script(&pre, &mut draft, &mut vars);
            (draft, vars, output)
        })
        .await
        .map_err(|_| AppError::Runtime("Pre-request script worker stopped".into()))?;
        request = prepared;
        secrets.extend(request_secrets(&request, &vars));
        let (output, script_delay) = output.map_err(|error| redact_error(error, &secrets))?;
        if let Some(error) = script_failure(&output) {
            return Err(AppError::Validation(redact::redact_secret_values(
                &error, &secrets,
            )));
        }
        *variables = vars;
        delay = script_delay;
    }
    validate_request(&request)?;
    let client = client::client_for_request(&request.config, clients)
        .map_err(|e| redact_error(e, &secrets))?;
    if delay != 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
    let response = client::execute(&client, request.clone(), limit, None, Some(cookies))
        .await
        .map_err(|e| redact_error(e, &secrets))?;
    let error = if has_post_script(&scripts) {
        let mut vars = variables.clone();
        let response_for_script = response.clone();
        let (vars, output) = tokio::task::spawn_blocking(move || {
            let output = run_post_script(&scripts, &response_for_script, &mut vars);
            (vars, output)
        })
        .await
        .map_err(|_| AppError::Runtime("Post-response script worker stopped".into()))?;
        secrets.extend(vars.secrets().iter().cloned());
        match output {
            Ok(output) => {
                let error = script_failure(&output);
                if error.is_none() {
                    *variables = vars;
                }
                error
            }
            Err(error) => Some(error.to_string()),
        }
    } else {
        None
    }
    .map(|error| redact::redact_secret_values(&error, &secrets));
    Ok(RunResult {
        request,
        response,
        error,
        secrets,
    })
}

pub(crate) fn redact_error(error: AppError, secrets: &[String]) -> AppError {
    AppError::Validation(redact::redact_secret_values(&error.to_string(), secrets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::database::{CollectionAuthType, SaveRequestParams};
    use crate::services::request_restoration::build_view_from_collection_request;

    #[test]
    fn saved_draft_and_editor_agree_on_resolved_http_request() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::persistence::database::init_schema(&db).unwrap();
        let mut collection =
            crate::persistence::database::create_collection(&db, "Example", None).unwrap();
        collection.variables = vec![
            ("base".into(), "https://example.test".into()),
            ("authValue".into(), "collection-value".into()),
        ];
        let environment = Environment {
            id: 1,
            name: "Local".into(),
            variables: vec![("authValue".into(), "environment-value".into())],
            secret_keys: vec!["authValue".into()],
            default_endpoint: None,
        };
        let mut fields = SaveRequestParams::new(collection.id, "Form", "POST", "{{base}}/form");
        fields.auth_type = CollectionAuthType::ApiKey;
        fields.auth_data = Some(
            r#"{"ApiKey":{"key":"X-Custom","value":"{{authValue}}","location":"Header"}}"#.into(),
        );
        fields.body_type = CollectionBodyType::FormUrlencoded;
        fields.body = Some("q=%7B%7BauthValue%7D%7D&tag=one&tag=two".into());
        fields.params = vec![("q".into(), "{{authValue}}".into())];
        let config = RequestConfig {
            timeout: Duration::from_secs(2),
            cookie_store: false,
            ..Default::default()
        };
        fields.config_json = Some(serde_json::to_string(&config).unwrap());
        let scripts = RequestScripts {
            js_pre_request: "pm.request.setHeader('X-Script', pm.environment.get('authValue'));"
                .into(),
            ..Default::default()
        };
        fields.scripts = Some(scripts.to_json().unwrap());
        let entry = crate::persistence::database::save_collection_request(&db, &fields).unwrap();

        let editor = build_view_from_collection_request(&entry);
        let saved =
            RequestDraft::from_saved(&entry, &RequestConfig::default(), &SecretStore::new())
                .unwrap();
        let mut variables = RunVariables::new(Some(&collection), Some(&environment));
        let mut prepared = saved.prepare(&variables).unwrap();
        assert_eq!(
            serde_json::to_value(&prepared).unwrap(),
            serde_json::to_value(editor.clone_for_send().prepare(&variables).unwrap()).unwrap()
        );
        assert_eq!(
            prepared.url,
            "https://example.test/form?q=environment-value"
        );
        assert_eq!(
            prepared.body.as_deref(),
            Some("q=environment-value&tag=one&tag=two")
        );
        assert_eq!(prepared.config.timeout, Duration::from_secs(2));
        let (output, _) = run_pre_script(&saved.scripts, &mut prepared, &mut variables).unwrap();
        assert!(script_failure(&output).is_none());
        assert!(prepared
            .headers
            .contains(&("X-Script".into(), "environment-value".into())));
        assert!(request_secrets(&prepared, &variables).contains(&"environment-value".into()));
    }
}
