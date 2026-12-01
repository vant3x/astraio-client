use crate::data::auth::{ApiKeyLocation, Auth, OAuth2Config, OAuth2GrantType};
use crate::error::AppError;
use crate::http_client::request::{MultipartField, MultipartValue};
use crate::persistence::database::{
    Collection, CollectionAuthType, CollectionBodyType, CollectionFolder, CollectionRequest,
};
use crate::persistence::redact;
use crate::protocols::scripts::RequestScripts;
use crate::services::collection_transfer::CollectionFile;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct PostmanCollection {
    info: Info,
    item: Vec<Item>,
    auth: Option<PostmanAuth>,
    #[serde(default)]
    event: Vec<Event>,
    #[serde(default)]
    variable: Vec<Field>,
}

#[derive(Deserialize)]
struct Info {
    name: String,
    description: Option<Value>,
    schema: Option<String>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default = "unnamed_item")]
    name: String,
    item: Option<Vec<Item>>,
    request: Option<Request>,
    auth: Option<PostmanAuth>,
    #[serde(default)]
    event: Vec<Event>,
}

fn unnamed_item() -> String {
    "Unnamed item".into()
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Request {
    Url(String),
    Full(Box<RequestDetails>),
}

#[derive(Deserialize)]
struct RequestDetails {
    #[serde(default = "default_method")]
    method: String,
    #[serde(default)]
    header: Headers,
    body: Option<Body>,
    url: PostmanUrl,
    auth: Option<PostmanAuth>,
    #[serde(default)]
    event: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Headers {
    List(Vec<Field>),
    Raw(String),
}

impl Default for Headers {
    fn default() -> Self {
        Self::List(Vec::new())
    }
}

impl Headers {
    fn pairs(&self) -> Vec<(String, String)> {
        match self {
            Self::List(fields) => fields.iter().filter_map(Field::pair).collect(),
            Self::Raw(headers) => headers
                .lines()
                .filter_map(|line| {
                    line.split_once(':')
                        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
                })
                .collect(),
        }
    }
}

fn default_method() -> String {
    "GET".into()
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PostmanUrl {
    Raw(String),
    Parts(UrlParts),
}

#[derive(Deserialize)]
struct UrlParts {
    raw: Option<String>,
    protocol: Option<String>,
    host: Option<Value>,
    port: Option<String>,
    path: Option<Value>,
    hash: Option<String>,
    query: Option<Vec<Field>>,
}

#[derive(Deserialize)]
struct Body {
    mode: Option<String>,
    raw: Option<String>,
    #[serde(default)]
    formdata: Vec<Field>,
    #[serde(default)]
    urlencoded: Vec<Field>,
    options: Option<Value>,
    #[serde(default)]
    disabled: bool,
}

#[derive(Deserialize)]
struct Field {
    key: Option<String>,
    id: Option<String>,
    #[serde(default)]
    value: Value,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    src: Value,
    #[serde(rename = "contentType")]
    content_type: Option<String>,
}

impl Field {
    fn pair(&self) -> Option<(String, String)> {
        if self.disabled {
            return None;
        }
        Some((
            self.key.as_ref().or(self.id.as_ref())?.clone(),
            string_value(&self.value),
        ))
    }
}

fn string_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(value) => value.clone(),
        value => value.to_string(),
    }
}

#[derive(Deserialize)]
struct PostmanAuth {
    #[serde(rename = "type")]
    kind: String,
    #[serde(flatten)]
    fields: std::collections::HashMap<String, Value>,
}

#[derive(Deserialize)]
struct Event {
    listen: String,
    script: Option<Script>,
    #[serde(default)]
    disabled: bool,
}

#[derive(Deserialize)]
struct Script {
    #[serde(default)]
    exec: Value,
}

#[derive(Clone, Default)]
struct ScriptDrafts {
    pre: String,
    post: String,
}

impl ScriptDrafts {
    fn extend(&mut self, events: &[Event], scope: &str, warnings: &mut Vec<String>) {
        for event in events.iter().filter(|event| !event.disabled) {
            let Some(script) = &event.script else {
                continue;
            };
            let source = match &script.exec {
                Value::Array(lines) => lines
                    .iter()
                    .map(string_value)
                    .collect::<Vec<_>>()
                    .join("\n"),
                Value::String(code) => code.clone(),
                _ => String::new(),
            };
            if source.trim().is_empty() {
                continue;
            }
            let (target, phase) = match event.listen.as_str() {
                "prerequest" => (&mut self.pre, "Pre-request"),
                "test" => (&mut self.post, "Post-response/tests"),
                _ => continue,
            };
            warnings.push(format!("{scope}: {phase} Postman script needs adaptation"));
            target.push_str(&format!(
                "// Postman {phase} script from {}. Review and uncomment to enable.\n",
                one_line(scope)
            ));
            for line in source.lines() {
                // JavaScript treats these separators as line terminators too.
                for line in line.split(['\r', '\u{2028}', '\u{2029}']) {
                    target.push_str("// ");
                    target.push_str(line);
                    target.push('\n');
                }
            }
        }
    }

    fn encode(self) -> Result<Option<String>, AppError> {
        if self.pre.is_empty() && self.post.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            RequestScripts {
                js_pre_request: self.pre,
                js_post_response: self.post,
                ..Default::default()
            }
            .to_json()?,
        ))
    }
}

fn one_line(label: &str) -> String {
    label.replace(['\r', '\n', '\u{2028}', '\u{2029}'], " ")
}

pub(crate) fn parse_collection(value: Value) -> Result<(CollectionFile, Vec<String>), AppError> {
    let source: PostmanCollection = serde_json::from_value(value)
        .map_err(|e| AppError::Parse(format!("Invalid Postman collection: {e}")))?;
    if source
        .info
        .schema
        .as_deref()
        .is_some_and(|schema| !schema.contains("/v2.0.") && !schema.contains("/v2.1."))
    {
        return Err(AppError::Validation(
            "Only Postman collection versions 2.0 and 2.1 are supported".into(),
        ));
    }

    let mut warnings = Vec::new();
    let mut drafts = ScriptDrafts::default();
    drafts.extend(&source.event, "Collection", &mut warnings);
    let (secret_keys, variables): (Vec<_>, Vec<_>) = source
        .variable
        .iter()
        .filter_map(|field| {
            field.pair().map(|pair| {
                let secret = field.kind.as_deref() == Some("secret")
                    || redact::is_sensitive_query_name(&pair.0);
                (secret.then(|| pair.0.clone()), pair)
            })
        })
        .unzip();
    let mut file = CollectionFile {
        format_version: 1,
        collection: Collection {
            id: 0,
            name: source.info.name,
            description: source.info.description.map(|value| match value {
                Value::Object(mut fields) => fields
                    .remove("content")
                    .map_or_else(String::new, |value| string_value(&value)),
                value => string_value(&value),
            }),
            sort_order: 0,
            variables,
            secret_keys: secret_keys.into_iter().flatten().collect(),
            keyring_revision: None,
        },
        folders: Vec::new(),
        requests: Vec::new(),
    };
    import_items(
        source.item,
        None,
        source.auth.as_ref(),
        &drafts,
        &mut file,
        &mut warnings,
    )?;
    if file.requests.is_empty() {
        return Err(AppError::Validation(
            "The Postman collection contains no HTTP requests".into(),
        ));
    }
    Ok((file, warnings))
}

fn import_items(
    items: Vec<Item>,
    parent: Option<i32>,
    parent_auth: Option<&PostmanAuth>,
    parent_drafts: &ScriptDrafts,
    file: &mut CollectionFile,
    warnings: &mut Vec<String>,
) -> Result<(), AppError> {
    for (position, item) in items.into_iter().enumerate() {
        let label = one_line(&item.name);
        let mut drafts = parent_drafts.clone();
        drafts.extend(&item.event, &label, warnings);
        let auth = item
            .auth
            .as_ref()
            .filter(|auth| auth.kind != "inherit")
            .or(parent_auth);
        if let Some(children) = item.item {
            let id = (file.folders.len() + 1) as i32;
            file.folders.push(CollectionFolder {
                id,
                collection_id: 0,
                name: item.name,
                parent_folder_id: parent,
                sort_order: position as i32,
            });
            import_items(children, Some(id), auth, &drafts, file, warnings)?;
            continue;
        }
        let request = match item.request {
            Some(Request::Full(request)) => *request,
            Some(Request::Url(url)) => RequestDetails {
                method: default_method(),
                header: Headers::default(),
                body: None,
                url: PostmanUrl::Raw(url),
                auth: None,
                event: Vec::new(),
            },
            None => {
                warnings.push(format!("{label}: no HTTP request found"));
                continue;
            }
        };
        drafts.extend(&request.event, &label, warnings);
        let (url, params) = parse_url(request.url);
        if url.trim().is_empty() {
            return Err(AppError::Validation(
                "A Postman request has an empty URL".into(),
            ));
        }
        let mut headers = request.header.pairs();
        let (body_type, body) = parse_body(request.body, &label, &mut headers, warnings)?;
        let (auth_type, auth_data) = parse_auth(
            request
                .auth
                .as_ref()
                .filter(|auth| auth.kind != "inherit")
                .or(auth),
            &label,
            warnings,
        )?;
        file.requests.push(CollectionRequest {
            id: 0,
            collection_id: 0,
            folder_id: parent,
            name: item.name,
            method: request.method,
            url,
            headers,
            body,
            body_type,
            auth_type,
            auth_data,
            params,
            config_json: None,
            scripts: drafts.encode()?,
            sort_order: position as i32,
        });
    }
    Ok(())
}

fn parts(value: Option<Value>, separator: &str) -> String {
    match value {
        Some(Value::Array(parts)) => parts
            .iter()
            .map(string_value)
            .collect::<Vec<_>>()
            .join(separator),
        Some(value) => string_value(&value),
        None => String::new(),
    }
}

fn parse_url(url: PostmanUrl) -> (String, Vec<(String, String)>) {
    let PostmanUrl::Parts(url) = url else {
        let PostmanUrl::Raw(raw) = url else {
            unreachable!()
        };
        return (raw, Vec::new());
    };
    let mut raw = url.raw.unwrap_or_else(|| {
        let protocol = url.protocol.map(|s| format!("{s}://")).unwrap_or_default();
        let host = parts(url.host, ".");
        let port = url.port.map(|s| format!(":{s}")).unwrap_or_default();
        let path = parts(url.path, "/");
        let mut raw = format!("{protocol}{host}{port}");
        if !path.is_empty() {
            raw.push('/');
            raw.push_str(&path);
        }
        if let Some(hash) = url.hash {
            raw.push('#');
            raw.push_str(&hash);
        }
        raw
    });
    let Some(query) = url.query.filter(|query| !query.is_empty()) else {
        return (raw, Vec::new());
    };
    // The structured entries know which parameters were disabled in Postman.
    let fragment = raw.find('#').unwrap_or(raw.len());
    if let Some(query_start) = raw[..fragment].find('?') {
        raw.replace_range(query_start..fragment, "");
    }
    (raw, query.iter().filter_map(Field::pair).collect())
}

fn parse_body(
    body: Option<Body>,
    label: &str,
    headers: &mut Vec<(String, String)>,
    warnings: &mut Vec<String>,
) -> Result<(CollectionBodyType, Option<String>), AppError> {
    let Some(body) = body.filter(|body| !body.disabled) else {
        return Ok((CollectionBodyType::None, None));
    };
    let result = match body.mode.as_deref() {
        Some("raw") => {
            let language = body
                .options
                .as_ref()
                .and_then(|options| options.pointer("/raw/language"))
                .and_then(Value::as_str);
            let kind = match language {
                Some("json") => CollectionBodyType::Json,
                Some("xml") => CollectionBodyType::Xml,
                Some("html") => CollectionBodyType::Html,
                _ => CollectionBodyType::Text,
            };
            (kind, body.raw)
        }
        Some("urlencoded") => {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            serializer.extend_pairs(body.urlencoded.iter().filter_map(Field::pair));
            (
                CollectionBodyType::FormUrlencoded,
                Some(serializer.finish()),
            )
        }
        Some("formdata") => {
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("content-length")
            });
            let mut fields = Vec::new();
            for field in &body.formdata {
                let Some((name, value)) = field.pair() else {
                    continue;
                };
                if field.content_type.is_some() {
                    warnings.push(format!(
                        "{label}: multipart content type for {} needs review",
                        one_line(&name)
                    ));
                }
                if field.kind.as_deref() == Some("file") {
                    warnings.push(format!(
                        "{label}: reselect the file for multipart field {}",
                        one_line(&name)
                    ));
                    let filenames = match &field.src {
                        Value::Array(values) if !values.is_empty() => {
                            values.iter().collect::<Vec<_>>()
                        }
                        value => vec![value],
                    };
                    for source in filenames {
                        let filename = source
                            .as_str()
                            .and_then(|s| s.rsplit(['/', '\\']).next())
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned);
                        fields.push(MultipartField {
                            name: name.clone(),
                            value: MultipartValue::File {
                                path: String::new(),
                                filename,
                            },
                        });
                    }
                } else {
                    fields.push(MultipartField {
                        name,
                        value: MultipartValue::Text(value),
                    });
                }
            }
            (
                CollectionBodyType::Multipart,
                Some(serde_json::to_string(&fields)?),
            )
        }
        None => (CollectionBodyType::None, None),
        Some(_) => {
            warnings.push(format!("{label}: body mode needs manual adaptation"));
            (CollectionBodyType::None, None)
        }
    };
    Ok(result)
}

fn parse_auth(
    auth: Option<&PostmanAuth>,
    label: &str,
    warnings: &mut Vec<String>,
) -> Result<(CollectionAuthType, Option<String>), AppError> {
    let Some(auth) = auth else {
        return Ok((CollectionAuthType::None, None));
    };
    let fields: std::collections::HashMap<_, _> = match auth.fields.get(&auth.kind) {
        Some(Value::Array(fields)) => fields
            .iter()
            .filter_map(|field| {
                serde_json::from_value::<Field>(field.clone())
                    .ok()
                    .and_then(|field| field.pair())
            })
            .collect(),
        Some(Value::Object(fields)) => fields
            .iter()
            .map(|(key, value)| (key.clone(), string_value(value)))
            .collect(),
        _ => Default::default(),
    };
    let get = |key: &str| fields.get(key).cloned().unwrap_or_default();
    let (kind, auth) = match auth.kind.as_str() {
        "noauth" => return Ok((CollectionAuthType::None, None)),
        "bearer" => (CollectionAuthType::Bearer, Auth::BearerToken(get("token"))),
        "basic" => (
            CollectionAuthType::Basic,
            Auth::Basic {
                user: get("username"),
                pass: get("password"),
            },
        ),
        "digest" => (
            CollectionAuthType::Digest,
            Auth::Digest {
                user: get("username"),
                pass: get("password"),
            },
        ),
        "apikey" => (
            CollectionAuthType::ApiKey,
            Auth::ApiKey {
                key: get("key"),
                value: get("value"),
                location: if get("in") == "query" {
                    ApiKeyLocation::Query
                } else {
                    ApiKeyLocation::Header
                },
            },
        ),
        "oauth2" => {
            let grant_type = match get("grant_type").as_str() {
                "client_credentials" => OAuth2GrantType::ClientCredentials,
                "implicit" => OAuth2GrantType::Implicit,
                _ => OAuth2GrantType::AuthorizationCode,
            };
            warnings.push(format!(
                "{label}: review imported OAuth2 settings and authenticate again if needed"
            ));
            (
                CollectionAuthType::Oauth2,
                Auth::OAuth2(Box::new(OAuth2Config {
                    grant_type,
                    auth_url: get("authUrl"),
                    token_url: get("accessTokenUrl"),
                    client_id: get("clientId"),
                    client_secret: get("clientSecret"),
                    redirect_uri: get("redirect_uri"),
                    scopes: get("scope"),
                    access_token: get("accessToken"),
                    ..OAuth2Config::default()
                })),
            )
        }
        _ => {
            warnings.push(format!(
                "{label}: authentication type needs manual adaptation"
            ));
            return Ok((CollectionAuthType::None, None));
        }
    };
    Ok((kind, Some(serde_json::to_string(&auth)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::request_execution::{self, RequestDraft, RunVariables};
    use crate::services::secret_store::SecretStore;
    use serde_json::json;

    #[test]
    fn imports_nested_folders_and_auth_inheritance_with_forms_and_script_drafts() {
        let source = json!({
            "info":{"name":"Source","description":{"content":"API"},"schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
            "variable":[{"key":"base","value":"https://example.test"},{"key":"demo","value":""},{"key":"disabled","value":123,"disabled":true}],
            "auth":{"type":"bearer","bearer":[{"key":"token","value":"{{demo}}","type":"string"}]},
            "event":[{"listen":"prerequest","script":{"exec":"pm.environment.set('base', 'somewhere');"}}],
            "item":[{"name":"Root","item":[{"name":"Nested","item":[{"name":"More","item":[
                {"name":"URL encoded","event":[{"listen":"test","script":{"exec":["pm.test('check status', () => pm.response.to.have.status(200));"]}}],
                    "request":{"method":"POST","url":{"raw":"{{base}}/form?enabled=a&skip=b","query":[{"key":"enabled","value":"a"},{"key":"skip","value":"b","disabled":true}]},
                    "header":[{"key":"X-Enabled","value":"true"},{"key":"X-Disabled","value":"true","disabled":true}],
                    "body":{"mode":"urlencoded","urlencoded":[{"key":"q","value":"{{demo}}"},{"key":"q","value":"B C"},{"key":"skip","value":"unused","disabled":true}]}}},
                {"name":"Multipart","request":{"method":"POST","url":"{{base}}/upload","auth":{"type":"noauth"},
                    "body":{"mode":"formdata","formdata":[{"key":"text","value":"{{demo}}"},{"key":"file","type":"file","src":"/tmp/doc.txt"}]}}}
            ]}]}]}]
        });
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::persistence::database::init_schema(&conn).unwrap();
        let store = SecretStore::new();
        let imported =
            crate::services::collection_transfer::import(&conn, &store, &source.to_string(), None)
                .unwrap();
        assert_eq!(imported.request_count, 2);
        assert!(imported
            .warnings
            .iter()
            .any(|warning| warning.contains("URL encoded: Post-response/tests")));
        assert!(imported
            .warnings
            .iter()
            .any(|warning| warning.contains("reselect the file")));
        let collection = crate::persistence::database::get_collection_by_name(&conn, "Source")
            .unwrap()
            .unwrap();
        let requests =
            crate::persistence::database::get_collection_run_requests(&conn, collection.id)
                .unwrap();
        assert!(collection.secret_keys.iter().any(|key| key == "demo"));
        let environment = crate::persistence::database::Environment {
            id: 0,
            name: "Fixture".into(),
            variables: vec![("demo".into(), "value from environment".into())],
            secret_keys: vec!["demo".into()],
            default_endpoint: None,
        };
        let vars = RunVariables::new(Some(&collection), Some(&environment));
        let draft = RequestDraft::from_saved(&requests[0], &Default::default(), &store).unwrap();
        assert!(!request_execution::has_pre_script(&draft.scripts));
        assert!(!request_execution::has_post_script(&draft.scripts));
        assert!(draft
            .scripts
            .js_post_response
            .contains("// pm.test('check status'"));
        let request = draft.prepare(&vars).unwrap();
        assert_eq!(request.url, "https://example.test/form?enabled=a");
        assert_eq!(
            request.body.as_deref(),
            Some("q=value%20from%20environment&q=B%20C")
        );
        assert!(request.headers.contains(&(
            "Authorization".into(),
            "Bearer value from environment".into()
        )));
        assert!(request
            .headers
            .contains(&("X-Enabled".into(), "true".into())));
        assert!(!request.headers.iter().any(|(name, _)| name == "X-Disabled"));

        let draft = RequestDraft::from_saved(&requests[1], &Default::default(), &store).unwrap();
        let request = draft.prepare(&vars).unwrap();
        assert_eq!(request.auth, Some(Auth::None));
        assert!(
            matches!(&request.multipart_fields[0].value, MultipartValue::Text(value) if value == "value from environment")
        );
        assert!(
            matches!(&request.multipart_fields[1].value, MultipartValue::File { path, filename } if path.is_empty() && filename.as_deref() == Some("doc.txt"))
        );
    }

    #[test]
    fn preserves_raw_body_and_component_url() {
        let (file, warnings) = parse_collection(json!({
            "info":{"name":"JSON"},
            "item":[{"name":"Raw","request":{"method":"PUT","url":{"protocol":"https","host":["api","example","test"],"port":"8080","path":["v1","items"]},
                "body":{"mode":"raw","raw":"{\"id\":1}","options":{"raw":{"language":"json"}}}}},
                {"name":"Simple","request":"https://example.test"}]
        })).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(
            file.requests[0].url,
            "https://api.example.test:8080/v1/items"
        );
        assert_eq!(file.requests[0].body.as_deref(), Some(r#"{"id":1}"#));
        assert_eq!(file.requests[0].body_type, CollectionBodyType::Json);
        assert_eq!(file.requests[1].method, "GET");
    }

    #[test]
    fn postman_drafts_cannot_escape_comments_with_line_terminators() {
        let (file, _) = parse_collection(json!({
            "info":{"name":"Scripts"},
            "event":[{"listen":"test","script":{"exec":["first\rsecond\u{2028}third\u{2029}fourth"]}}],
            "item":[{"name":"Request","request":"https://example.test"}]
        })).unwrap();
        let scripts =
            RequestScripts::from_json(file.requests[0].scripts.as_deref().unwrap()).unwrap();
        assert!(scripts
            .js_post_response
            .lines()
            .all(|line| line.starts_with("//")));
        assert!(!request_execution::has_post_script(&scripts));
    }
    #[test]
    fn supports_legacy_postman_credentials_and_raw_header_lists() {
        let (file, warnings) = parse_collection(json!({
            "info":{"name":"Legacy","schema":"https://schema.postman.com/collection/json/v2.0.0/draft-07/collection.json"},
            "auth":{"type":"basic","basic":{"username":"example","password":"{{password}}"}},
            "item":[{"request":{"url":"https://example.test","header":"X-One: a\r\nX-Two: b"}}]
        })).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(
            file.requests[0].headers,
            vec![("X-One".into(), "a".into()), ("X-Two".into(), "b".into())]
        );
        assert_eq!(file.requests[0].auth_type, CollectionAuthType::Basic);
        assert!(file.requests[0]
            .auth_data
            .as_deref()
            .unwrap()
            .contains("{{password}}"));
    }
}
