use super::models::{
    OpenApiSpec, Operation, Parameter, ParsedEndpoint, ParsedParameter, ParsedSpec, PathItem,
    Schema,
};
use crate::error::AppError;
use std::collections::HashMap;

pub fn parse_spec(content: &str) -> Result<ParsedSpec, AppError> {
    let spec_value: serde_json::Value =
        serde_json::from_str(content).map_err(|e| AppError::Parse(format!("Invalid JSON: {e}")))?;

    if spec_value.get("openapi").is_some() {
        parse_openapi3(&spec_value)
    } else if spec_value.get("swagger").is_some() {
        parse_swagger2(&spec_value)
    } else {
        Err(AppError::Parse(
            "Not a valid OpenAPI or Swagger spec: missing 'openapi' or 'swagger' field".to_string(),
        ))
    }
}

pub fn parse_spec_from_yaml(content: &str) -> Result<ParsedSpec, AppError> {
    let spec_value: serde_json::Value =
        serde_yaml::from_str(content).map_err(|e| AppError::Parse(format!("Invalid YAML: {e}")))?;

    if spec_value.get("openapi").is_some() {
        parse_openapi3(&spec_value)
    } else if spec_value.get("swagger").is_some() {
        parse_swagger2(&spec_value)
    } else {
        Err(AppError::Parse(
            "Not a valid OpenAPI or Swagger spec: missing 'openapi' or 'swagger' field".to_string(),
        ))
    }
}

fn parse_openapi3(value: &serde_json::Value) -> Result<ParsedSpec, AppError> {
    let spec: OpenApiSpec = serde_json::from_value(value.clone())
        .map_err(|e| AppError::Parse(format!("Failed to parse spec: {e}")))?;

    let base_url = spec.servers.first().map(|s| s.url.clone()).or_else(|| {
        spec.info
            .description
            .as_ref()
            .map(|_| "http://localhost".to_string())
    });

    let schemas = spec.components.as_ref().and_then(|c| c.schemas.clone());
    let mut endpoints = Vec::new();

    for (path, path_item) in &spec.paths {
        let operations = extract_operations(path_item);
        for (method, op) in operations {
            let endpoint = build_endpoint(path, &method, op, &schemas, &path_item.parameters);
            endpoints.push(endpoint);
        }
    }

    Ok(ParsedSpec {
        title: spec.info.title.clone(),
        description: spec.info.description.clone(),
        version: spec.info.version.clone(),
        base_url,
        endpoints,
        tags: spec.tags,
    })
}

fn parse_swagger2(value: &serde_json::Value) -> Result<ParsedSpec, AppError> {
    let spec: OpenApiSpec = serde_json::from_value(value.clone())
        .map_err(|e| AppError::Parse(format!("Failed to parse spec: {e}")))?;

    let base_url = value.get("host").and_then(|h| h.as_str()).map(|host| {
        let scheme = value
            .get("schemes")
            .and_then(|s| s.as_array())
            .and_then(|arr| arr.first())
            .and_then(|s| s.as_str())
            .unwrap_or("https");
        let base_path = value
            .get("basePath")
            .and_then(|bp| bp.as_str())
            .unwrap_or("/");
        format!("{scheme}://{host}{base_path}")
    });

    let mut endpoints = Vec::new();

    for (path, path_item) in &spec.paths {
        let operations = extract_operations(path_item);
        for (method, op) in operations {
            let endpoint =
                build_endpoint(path, &method, op, &spec.definitions, &path_item.parameters);
            endpoints.push(endpoint);
        }
    }

    Ok(ParsedSpec {
        title: spec.info.title.clone(),
        description: spec.info.description.clone(),
        version: spec.info.version.clone(),
        base_url,
        endpoints,
        tags: spec.tags,
    })
}

fn extract_operations(path_item: &PathItem) -> Vec<(String, &Operation)> {
    let mut ops = Vec::new();
    if let Some(ref op) = path_item.get {
        ops.push(("GET".to_string(), op));
    }
    if let Some(ref op) = path_item.post {
        ops.push(("POST".to_string(), op));
    }
    if let Some(ref op) = path_item.put {
        ops.push(("PUT".to_string(), op));
    }
    if let Some(ref op) = path_item.patch {
        ops.push(("PATCH".to_string(), op));
    }
    if let Some(ref op) = path_item.delete {
        ops.push(("DELETE".to_string(), op));
    }
    if let Some(ref op) = path_item.head {
        ops.push(("HEAD".to_string(), op));
    }
    if let Some(ref op) = path_item.options {
        ops.push(("OPTIONS".to_string(), op));
    }
    ops
}

fn build_endpoint(
    path: &str,
    method: &str,
    operation: &Operation,
    schemas: &Option<HashMap<String, Schema>>,
    path_parameters: &[Parameter],
) -> ParsedEndpoint {
    let mut all_parameters: Vec<Parameter> = path_parameters.to_vec();
    all_parameters.extend(operation.parameters.iter().cloned());

    let mut query_params: Vec<ParsedParameter> = Vec::new();
    let mut header_params: Vec<ParsedParameter> = Vec::new();
    let mut cookie_params: Vec<ParsedParameter> = Vec::new();
    let mut swagger_body: Option<String> = None;

    for p in &all_parameters {
        match p.location.as_str() {
            "query" | "path" => {
                let example = resolve_parameter_example(p, schemas);
                query_params.push(ParsedParameter {
                    name: p.name.clone(),
                    location: p.location.clone(),
                    required: p.required,
                    description: p.description.clone(),
                    example,
                });
            }
            "header" => {
                let example = resolve_parameter_example(p, schemas);
                header_params.push(ParsedParameter {
                    name: p.name.clone(),
                    location: p.location.clone(),
                    required: p.required,
                    description: p.description.clone(),
                    example,
                });
            }
            "cookie" => {
                let example = resolve_parameter_example(p, schemas);
                cookie_params.push(ParsedParameter {
                    name: p.name.clone(),
                    location: p.location.clone(),
                    required: p.required,
                    description: p.description.clone(),
                    example,
                });
            }
            "body" => {
                if let Some(ref schema) = p.schema {
                    swagger_body = generate_example_from_schema(schema, schemas);
                }
            }
            _ => {}
        }
    }

    let request_body_example = if let Some(body) = swagger_body {
        Some(body)
    } else {
        operation.request_body.as_ref().and_then(|rb| {
            rb.content
                .get("application/json")
                .or_else(|| rb.content.get("application/x-www-form-urlencoded"))
                .or_else(|| rb.content.get("multipart/form-data"))
                .or_else(|| rb.content.values().next())
                .and_then(|mt| {
                    mt.example
                        .as_ref()
                        .and_then(|v| serde_json::to_string_pretty(v).ok())
                        .or_else(|| {
                            mt.schema
                                .as_ref()
                                .and_then(|s| generate_example_from_schema(s, schemas))
                        })
                })
        })
    };

    let response_example = operation
        .responses
        .get("200")
        .or(operation.responses.get("201"))
        .or(operation.responses.values().next())
        .and_then(|resp| {
            resp.content
                .get("application/json")
                .or_else(|| resp.content.values().next())
                .and_then(|mt| {
                    mt.example
                        .as_ref()
                        .and_then(|v| serde_json::to_string_pretty(v).ok())
                        .or_else(|| {
                            mt.schema
                                .as_ref()
                                .and_then(|s| generate_example_from_schema(s, schemas))
                        })
                })
        });

    ParsedEndpoint {
        path: path.to_string(),
        method: method.to_uppercase(),
        operation_id: operation.operation_id.clone(),
        summary: operation.summary.clone(),
        description: operation.description.clone(),
        tags: operation.tags.clone(),
        parameters: query_params,
        header_parameters: header_params,
        cookie_parameters: cookie_params,
        request_body_example,
        response_example,
        deprecated: operation.deprecated,
        security: operation.security.clone(),
    }
}

fn resolve_parameter_example(
    param: &Parameter,
    schemas: &Option<HashMap<String, Schema>>,
) -> Option<String> {
    if let Some(ref example) = param.example {
        return match example {
            serde_json::Value::String(s) => Some(s.clone()),
            other => serde_json::to_string_pretty(other).ok(),
        };
    }
    if let Some(ref schema) = param.schema {
        return generate_example_from_schema(schema, schemas);
    }
    match param.param_type.as_deref() {
        Some("string") => Some("string".to_string()),
        Some("integer" | "number") => Some("0".to_string()),
        Some("boolean") => Some("false".to_string()),
        _ => None,
    }
}

fn resolve_ref<'a>(
    r#ref: &str,
    schemas: &'a Option<HashMap<String, Schema>>,
) -> Option<&'a Schema> {
    let ref_name = r#ref.split('/').next_back()?;
    schemas.as_ref()?.get(ref_name)
}

const MAX_SCHEMA_DEPTH: usize = 32;

fn generate_example_from_schema(
    schema: &Schema,
    schemas: &Option<HashMap<String, Schema>>,
) -> Option<String> {
    generate_example_inner(schema, schemas, &mut Vec::new(), 0)
}

fn generate_example_inner(
    schema: &Schema,
    schemas: &Option<HashMap<String, Schema>>,
    visited_refs: &mut Vec<String>,
    depth: usize,
) -> Option<String> {
    if depth > MAX_SCHEMA_DEPTH {
        return None;
    }
    if let Some(ref example) = schema.example {
        return serde_json::to_string_pretty(example).ok();
    }

    if let Some(ref r#ref) = schema.r#ref {
        let ref_name = r#ref.rsplit('/').next().unwrap_or(r#ref).to_string();
        // Guard against circular $ref chains (A -> B -> A), which would
        // otherwise recurse until the stack overflows.
        if visited_refs.contains(&ref_name) {
            return None;
        }
        if let Some(resolved) = resolve_ref(r#ref, schemas) {
            visited_refs.push(ref_name);
            let result = generate_example_inner(resolved, schemas, visited_refs, depth + 1);
            visited_refs.pop();
            return result;
        }
    }

    if let Some(ref all_of) = schema.all_of {
        let mut merged = serde_json::Map::new();
        for sub_schema in all_of {
            if let Some(ex) = generate_example_inner(sub_schema, schemas, visited_refs, depth + 1) {
                if let Ok(serde_json::Value::Object(map)) =
                    serde_json::from_str::<serde_json::Value>(&ex)
                {
                    for (k, v) in map {
                        merged.insert(k, v);
                    }
                }
            }
        }
        return serde_json::to_string_pretty(&serde_json::Value::Object(merged)).ok();
    }

    if let Some(ref one_of) = schema.one_of {
        if let Some(first) = one_of.first() {
            return generate_example_inner(first, schemas, visited_refs, depth + 1);
        }
    }

    if let Some(ref any_of) = schema.any_of {
        if let Some(first) = any_of.first() {
            return generate_example_inner(first, schemas, visited_refs, depth + 1);
        }
    }

    let value = match schema.schema_type.as_deref() {
        Some("string") => {
            let s = match schema.format.as_deref() {
                Some("email") => "user@example.com",
                Some("uri" | "url") => "https://example.com",
                Some("uuid") => "550e8400-e29b-41d4-a716-446655440000",
                Some("date") => "2024-01-01",
                Some("date-time") => "2024-01-01T00:00:00Z",
                Some("binary" | "byte") => "base64EncodedString",
                _ => "string",
            };
            serde_json::Value::String(s.to_string())
        }
        Some("integer") => {
            let n = match schema.format.as_deref() {
                Some("int32") => 0,
                Some("int64") => 0,
                _ => 0,
            };
            serde_json::Value::Number(n.into())
        }
        Some("number") => {
            let n = match schema.format.as_deref() {
                Some("float") => 0.0,
                Some("double") => 0.0,
                _ => 0.0,
            };
            serde_json::json!(n)
        }
        Some("boolean") => serde_json::Value::Bool(false),
        Some("array") => {
            if let Some(ref items) = schema.items {
                if let Some(item_example) =
                    generate_example_inner(items, schemas, visited_refs, depth + 1)
                {
                    let parsed: serde_json::Value = serde_json::from_str(&item_example).ok()?;
                    serde_json::Value::Array(vec![parsed])
                } else {
                    serde_json::Value::Array(vec![])
                }
            } else {
                serde_json::Value::Array(vec![])
            }
        }
        Some("object") => {
            let mut map = serde_json::Map::new();
            if let Some(ref properties) = schema.properties {
                for (key, prop_schema) in properties {
                    if let Some(ex) =
                        generate_example_inner(prop_schema, schemas, visited_refs, depth + 1)
                    {
                        let parsed: serde_json::Value = serde_json::from_str(&ex).ok()?;
                        map.insert(key.clone(), parsed);
                    }
                }
            }
            serde_json::Value::Object(map)
        }
        _ => {
            if let Some(ref enum_vals) = schema.enum_values {
                if let Some(first) = enum_vals.first() {
                    return serde_json::to_string_pretty(first).ok();
                }
            }
            return None;
        }
    };

    serde_json::to_string_pretty(&value).ok()
}

#[allow(dead_code)]
pub fn detect_format(content: &str) -> SpecFormat {
    if content.trim_start().starts_with('{') {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(content) {
            if value.get("openapi").is_some() {
                return SpecFormat::OpenApi3Json;
            }
            if value.get("swagger").is_some() {
                return SpecFormat::Swagger2Json;
            }
        }
    }

    if content.trim_start().starts_with("openapi:") || content.trim_start().starts_with("swagger:")
    {
        return if content.contains("openapi: 3") {
            SpecFormat::OpenApi3Yaml
        } else {
            SpecFormat::Swagger2Yaml
        };
    }

    SpecFormat::Unknown
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SpecFormat {
    OpenApi3Json,
    OpenApi3Yaml,
    Swagger2Json,
    Swagger2Yaml,
    Unknown,
}

#[allow(dead_code)]
impl SpecFormat {
    pub fn is_valid(&self) -> bool {
        !matches!(self, SpecFormat::Unknown)
    }

    pub fn label(&self) -> &str {
        match self {
            SpecFormat::OpenApi3Json => "OpenAPI 3.x (JSON)",
            SpecFormat::OpenApi3Yaml => "OpenAPI 3.x (YAML)",
            SpecFormat::Swagger2Json => "Swagger 2.0 (JSON)",
            SpecFormat::Swagger2Yaml => "Swagger 2.0 (YAML)",
            SpecFormat::Unknown => "Unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_openapi3_json() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "Test API", "version": "1.0" },
            "paths": {
                "/users": {
                    "get": {
                        "summary": "List users",
                        "operationId": "listUsers",
                        "responses": {
                            "200": { "description": "OK" }
                        }
                    }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        assert_eq!(spec.title, "Test API");
        assert_eq!(spec.endpoints.len(), 1);
        assert_eq!(spec.endpoints[0].path, "/users");
        assert_eq!(spec.endpoints[0].method, "GET");
    }

    #[test]
    fn parse_swagger2_json() {
        let json = r#"{
            "swagger": "2.0",
            "info": { "title": "Pet Store", "version": "1.0" },
            "host": "petstore.example.com",
            "basePath": "/api",
            "schemes": ["https"],
            "paths": {
                "/pets": {
                    "get": {
                        "summary": "List pets",
                        "operationId": "listPets",
                        "responses": {
                            "200": { "description": "OK" }
                        }
                    },
                    "post": {
                        "summary": "Create pet",
                        "operationId": "createPet",
                        "responses": {
                            "201": { "description": "Created" }
                        }
                    }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        assert_eq!(spec.title, "Pet Store");
        assert_eq!(
            spec.base_url,
            Some("https://petstore.example.com/api".to_string())
        );
        assert_eq!(spec.endpoints.len(), 2);
    }

    #[test]
    fn parse_openapi3_with_servers() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "servers": [
                { "url": "https://api.example.com/v1", "description": "Production" }
            ],
            "paths": {}
        }"#;
        let spec = parse_spec(json).unwrap();
        assert_eq!(
            spec.base_url,
            Some("https://api.example.com/v1".to_string())
        );
    }

    #[test]
    fn parse_openapi3_with_parameters() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "paths": {
                "/users/{id}": {
                    "get": {
                        "parameters": [
                            {
                                "name": "id",
                                "in": "path",
                                "required": true,
                                "schema": { "type": "integer" }
                            }
                        ],
                        "responses": { "200": { "description": "OK" } }
                    }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        assert_eq!(spec.endpoints[0].parameters.len(), 1);
        assert_eq!(spec.endpoints[0].parameters[0].name, "id");
        assert!(spec.endpoints[0].parameters[0].required);
    }

    #[test]
    fn parse_openapi3_with_request_body() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "paths": {
                "/users": {
                    "post": {
                        "requestBody": {
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "name": { "type": "string" },
                                            "email": { "type": "string", "format": "email" }
                                        }
                                    }
                                }
                            }
                        },
                        "responses": { "201": { "description": "Created" } }
                    }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        assert!(spec.endpoints[0].request_body_example.is_some());
        let example = spec.endpoints[0].request_body_example.as_ref().unwrap();
        assert!(example.contains("name"));
        assert!(example.contains("email"));
    }

    #[test]
    fn parse_openapi3_with_tags() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "tags": [
                { "name": "users", "description": "User operations" }
            ],
            "paths": {
                "/users": {
                    "get": {
                        "tags": ["users"],
                        "responses": { "200": { "description": "OK" } }
                    }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        assert_eq!(spec.tags.len(), 1);
        assert_eq!(spec.tags[0].name, "users");
        assert_eq!(spec.endpoints[0].tags, vec!["users"]);
    }

    #[test]
    fn parse_invalid_json_returns_error() {
        assert!(parse_spec("not json").is_err());
    }

    #[test]
    fn parse_missing_openapi_and_swagger_returns_error() {
        assert!(parse_spec(r#"{"info": {"title": "test"}}"#).is_err());
    }

    #[test]
    fn detect_format_json() {
        assert_eq!(
            detect_format(r#"{"openapi": "3.0.0", "info": {"title": "test"}}"#),
            SpecFormat::OpenApi3Json
        );
        assert_eq!(
            detect_format(r#"{"swagger": "2.0", "info": {"title": "test"}}"#),
            SpecFormat::Swagger2Json
        );
    }

    #[test]
    fn detect_format_yaml() {
        assert_eq!(
            detect_format("openapi: 3.0.0\ninfo:\n  title: test"),
            SpecFormat::OpenApi3Yaml
        );
        assert_eq!(
            detect_format("swagger: '2.0'\ninfo:\n  title: test"),
            SpecFormat::Swagger2Yaml
        );
    }

    #[test]
    fn detect_format_unknown() {
        assert_eq!(detect_format("random text"), SpecFormat::Unknown);
    }

    #[test]
    fn search_endpoints() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "paths": {
                "/users": {
                    "get": { "summary": "List users", "responses": { "200": { "description": "OK" } } }
                },
                "/posts": {
                    "get": { "summary": "List posts", "responses": { "200": { "description": "OK" } } }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        let results = spec.search_endpoints("user");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].path, "/users");
    }

    #[test]
    fn endpoints_by_tag() {
        let json = r#"{
            "openapi": "3.0.0",
            "info": { "title": "API", "version": "1.0" },
            "paths": {
                "/users": {
                    "get": { "tags": ["users"], "responses": { "200": { "description": "OK" } } }
                },
                "/posts": {
                    "get": { "tags": ["posts"], "responses": { "200": { "description": "OK" } } }
                }
            }
        }"#;
        let spec = parse_spec(json).unwrap();
        let by_tag = spec.endpoints_by_tag();
        assert_eq!(by_tag.len(), 2);
        assert!(by_tag.contains_key("users"));
        assert!(by_tag.contains_key("posts"));
    }

    #[test]
    fn generate_example_string_types() {
        let schemas = None;

        let email_schema = Schema {
            schema_type: Some("string".to_string()),
            format: Some("email".to_string()),
            ..Default::default()
        };
        let example = generate_example_from_schema(&email_schema, &schemas).unwrap();
        assert!(example.contains('@'));

        let url_schema = Schema {
            schema_type: Some("string".to_string()),
            format: Some("url".to_string()),
            ..Default::default()
        };
        let example = generate_example_from_schema(&url_schema, &schemas).unwrap();
        assert!(example.contains("https://"));
    }

    #[test]
    fn generate_example_self_referential_ref_terminates() {
        // Node.properties.child -> $ref Node (a very common recursive pattern).
        // Without a visited set this recurses until the stack overflows.
        let mut node = Schema {
            schema_type: Some("object".to_string()),
            ..Default::default()
        };
        let mut properties = std::collections::HashMap::new();
        properties.insert(
            "child".to_string(),
            Schema {
                r#ref: Some("#/components/schemas/Node".to_string()),
                ..Default::default()
            },
        );
        properties.insert(
            "name".to_string(),
            Schema {
                schema_type: Some("string".to_string()),
                ..Default::default()
            },
        );
        node.properties = Some(properties);
        let mut schemas = std::collections::HashMap::new();
        schemas.insert("Node".to_string(), node);

        // Must return without overflowing the stack.
        let example =
            generate_example_from_schema(&schemas["Node"].clone(), &Some(schemas)).unwrap();
        assert!(example.contains("name"));
    }

    #[test]
    fn generate_example_mutual_ref_cycle_terminates() {
        // A -> B -> A
        let a = Schema {
            schema_type: Some("object".to_string()),
            properties: Some(std::collections::HashMap::from([(
                "b".to_string(),
                Schema {
                    r#ref: Some("#/components/schemas/B".to_string()),
                    ..Default::default()
                },
            )])),
            ..Default::default()
        };
        let b = Schema {
            schema_type: Some("object".to_string()),
            properties: Some(std::collections::HashMap::from([(
                "a".to_string(),
                Schema {
                    r#ref: Some("#/components/schemas/A".to_string()),
                    ..Default::default()
                },
            )])),
            ..Default::default()
        };
        let schemas = std::collections::HashMap::from([("A".to_string(), a), ("B".to_string(), b)]);
        let _ = generate_example_from_schema(&schemas["A"].clone(), &Some(schemas));
    }
}
