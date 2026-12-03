//! The four tools of `wrapper` mode, as Restify for PHP's `DiscoverRepositoriesTool`,
//! `GetRepositoryOperationsTool`, `GetOperationDetailsTool` and `ExecuteOperationTool`.
//!
//! An agent finds the repositories, then their operations, then one operation's arguments, and
//! runs it. Each step reads the same tools `direct` mode lists, so both modes serve the same
//! operations to the same users. The texts, codes and shapes are PHP's, since agents parse them.

use std::sync::Arc;

use laravel::prelude::*;
use rmcp::model::{CallToolResult, ContentBlock, ToolAnnotations};
use serde_json::{Map, Value, json};

use super::tools::{Operation, Tool};
use super::{Server, read_only, validation_messages};
use crate::schema::into_object;

/// Returns the four tools as `tools/list` describes them.
pub(super) fn definitions() -> Vec<rmcp::model::Tool> {
    let string = |description: &str| json!({ "type": "string", "description": description });
    let output = |properties: Value| Some(json!({ "type": "object", "properties": properties }));
    let repository = string("The repository URI key (e.g., \"users\", \"posts\")");
    let read_only = |title: &str| ToolAnnotations::with_title(title).read_only(true);

    vec![
        definition(
            "discover-repositories",
            "Discover Repositories Tool",
            "Discover available Restify repositories and their operations. Returns a list of all repositories with their available CRUD operations, actions, and getters. Use this as the first step to explore what data and operations are available in the application.",
            json!({ "type": "object", "properties": {
                "search": string("Optional search term to filter repositories by name, label, or description. Case-insensitive partial matching."),
            } }),
            read_only("Discover Repositories Tool"),
            output(json!({
                "success": { "type": "boolean", "description": "Whether the discovery succeeded." },
                "total": { "type": "integer", "description": "Number of repositories returned." },
                "repositories": { "type": "array", "description": "The MCP-enabled repositories with their operation metadata." },
                "next_steps": { "type": "array", "description": "Suggested follow-up tool calls." },
            })),
        ),
        definition(
            "get-repository-operations",
            "Get Repository Operations Tool",
            "Get detailed list of operations available for a specific repository. Returns all CRUD operations (index, show, store, update, delete), custom actions, and getters that are available for the specified repository. Use this after discovering repositories to see what operations you can perform.",
            json!({ "type": "object", "required": ["repository"], "properties": {
                "repository": string("The repository URI key (e.g., \"users\", \"posts\"). Use discover-repositories to see available repositories."),
            } }),
            read_only("Get Repository Operations Tool"),
            output(json!({
                "success": { "type": "boolean", "description": "Whether the lookup succeeded." },
                "repository": { "type": "string", "description": "The repository URI key." },
                "label": { "type": "string", "description": "Human-readable repository label." },
                "description": { "type": "string", "description": "Repository description." },
                "operations": { "type": "array", "description": "Available CRUD operations for the repository." },
                "actions": { "type": "array", "description": "Available custom actions for the repository." },
                "getters": { "type": "array", "description": "Available custom getters for the repository." },
                "summary": { "type": "object", "description": "Counts of operations, actions, and getters." },
                "next_steps": { "type": "array", "description": "Suggested follow-up tool calls." },
            })),
        ),
        definition(
            "get-operation-details",
            "Get Operation Details Tool",
            "Get detailed schema and documentation for a specific repository operation. Returns the complete JSON schema defining all parameters, validation rules, field types, and usage examples. Use this before executing an operation to understand what parameters are required and how to use them.",
            json!({ "type": "object", "required": ["repository", "operation_type"], "properties": {
                "repository": repository,
                "operation_type": string("The type of operation: \"index\" (list records), \"show\" (get single record), \"store\" (create), \"update\" (modify), \"delete\" (remove), \"profile\" (get authenticated user), \"action\" (custom action), or \"getter\" (custom getter)"),
                "operation_name": string("Required only for \"action\" and \"getter\" operation types. The URI key of the specific action or getter to get details for."),
            } }),
            read_only("Get Operation Details Tool"),
            output(json!({
                "success": { "type": "boolean", "description": "Whether the lookup succeeded." },
                "operation": { "type": "string", "description": "The resolved tool name for the operation." },
                "type": { "type": "string", "description": "The operation type (index, show, store, update, delete, profile, action, getter)." },
                "title": { "type": "string", "description": "Human-readable operation title." },
                "description": { "type": "string", "description": "Operation description." },
                "annotations": { "type": "object", "description": "Safety hints for the operation." },
                "schema": { "type": "object", "description": "JSON schema describing the operation parameters." },
                "examples": { "type": "array", "description": "Example parameter payloads for the operation." },
                "next_steps": { "type": "array", "description": "Suggested follow-up tool calls." },
            })),
        ),
        definition(
            "execute-operation",
            "Execute Operation Tool",
            "Execute a repository operation with the provided parameters. This is the final step after discovering repositories, listing operations, and getting operation details. Pass the required parameters according to the operation schema to perform CRUD operations, execute actions, or call getters.",
            json!({ "type": "object", "required": ["repository", "operation_type"], "properties": {
                "repository": repository,
                "operation_type": string("The type of operation to execute: \"index\", \"show\", \"store\", \"update\", \"delete\", \"profile\", \"action\", or \"getter\""),
                "operation_name": string("Required only for \"action\" and \"getter\" operation types. The URI key of the specific action or getter to execute."),
                "parameters": { "type": "object", "description": "The parameters to pass to the operation. The required parameters depend on the operation type. Use get-operation-details to see the schema for the specific operation." },
            } }),
            ToolAnnotations::with_title("Execute Operation Tool").open_world(true),
            None,
        ),
    ]
}

/// One wrapper tool as `tools/list` describes it.
fn definition(
    name: &'static str,
    title: &str,
    description: &'static str,
    input: Value,
    annotations: ToolAnnotations,
    output: Option<Value>,
) -> rmcp::model::Tool {
    let object = |schema: Value| Arc::new(into_object(schema));
    let tool = rmcp::model::Tool::new(name, description, object(input))
        .with_title(title)
        .with_annotations(annotations);

    match output {
        Some(output) => tool.with_raw_output_schema(object(output)),
        None => tool,
    }
}

/// Runs the wrapper tool named `name`, or returns `None` when there is no such tool.
pub(super) async fn call(
    name: &str,
    server: &Server,
    request: &mut Request,
    arguments: Value,
) -> Option<CallToolResult> {
    let result = match name {
        "discover-repositories" => discover(server, request, &arguments)
            .await
            .unwrap_or_else(|_| failure("An error occurred while discovering repositories", "DISCOVERY_ERROR")),
        "get-repository-operations" => operations(server, request, &arguments).await.unwrap_or_else(|_| {
            failure(
                "An error occurred while listing repository operations",
                "OPERATION_LISTING_ERROR",
            )
        }),
        "get-operation-details" => details(server, request, &arguments).await,
        "execute-operation" => execute(server, request, arguments).await,
        _ => return None,
    };

    Some(result)
}

/// `discover-repositories`: each repository with an operation the request may use.
async fn discover(server: &Server, request: &Request, arguments: &Value) -> laravel::Result<CallToolResult> {
    let tools = server.served(request).await?;
    let search = text(arguments, "search").map(str::to_lowercase);
    let mut repositories: Vec<Value> = Vec::new();

    for repository in repositories_of(&tools) {
        let of: Vec<&Arc<Tool>> = tools
            .iter()
            .copied()
            .filter(|tool| tool.repository == repository)
            .collect();
        let first = of[0];
        let found = search.as_ref().is_none_or(|search| {
            [&first.repository, &first.title, &first.description]
                .iter()
                .any(|text| text.to_lowercase().contains(search.as_str()))
        });
        if found {
            repositories.push(json!({
                "name": first.repository,
                "label": first.title,
                "description": first.description,
                "model": first.model,
                "operations": of.iter().filter(|tool| !tool.operation.is_custom()).map(|tool| tool.operation.name()).collect::<Vec<_>>(),
                "actions_count": of.iter().filter(|tool| tool.operation == Operation::Action).count(),
                "getters_count": of.iter().filter(|tool| tool.operation == Operation::Getter).count(),
            }));
        }
    }

    Ok(CallToolResult::structured(json!({
        "success": true,
        "total": repositories.len(),
        "repositories": repositories,
        "next_steps": [
            "To see detailed operations for a repository, use the \"get-repository-operations\" tool with the repository name",
            "Example: get-repository-operations with repository=\"users\"",
        ],
    })))
}

/// `get-repository-operations`: the operations, actions and getters of one repository.
async fn operations(server: &Server, request: &Request, arguments: &Value) -> laravel::Result<CallToolResult> {
    let Some(key) = text(arguments, "repository") else {
        return Ok(failure("Repository parameter is required", "MISSING_PARAMETER"));
    };
    if !server.tools.iter().any(|tool| tool.repository == key) {
        return Ok(failure(&not_enabled(key), "INVALID_REPOSITORY"));
    }
    let tools: Vec<&Arc<Tool>> = server
        .served(request)
        .await?
        .into_iter()
        .filter(|tool| tool.repository == key)
        .collect();
    let Some(first) = tools.first() else {
        return Ok(failure(
            &format!("Repository '{key}' found, but you don't have permission to access any of its operations"),
            "INVALID_REPOSITORY",
        ));
    };
    let of = |operation: Option<Operation>| -> Vec<Value> {
        tools
            .iter()
            .filter(|tool| match operation {
                Some(operation) => tool.operation == operation,
                None => !tool.operation.is_custom(),
            })
            .map(|tool| match &tool.key {
                Some(custom) => json!({
                    "type": tool.operation.name(),
                    "name": custom,
                    "tool_name": tool.name,
                    "title": tool.title,
                    "description": tool.description,
                    "annotations": tool.hints(),
                }),
                None => json!({
                    "type": tool.operation.name(),
                    "name": tool.name,
                    "title": tool.title,
                    "description": tool.description,
                    "annotations": tool.hints(),
                }),
            })
            .collect()
    };
    let (crud, actions, getters) = (of(None), of(Some(Operation::Action)), of(Some(Operation::Getter)));

    let mut next_steps = Vec::new();
    if !crud.is_empty() {
        next_steps.push("To see detailed schema for a CRUD operation, use \"get-operation-details\" tool".to_owned());
        next_steps.push(format!(
            "Example: get-operation-details with repository=\"{key}\", operation_type=\"index\""
        ));
    }
    if let Some(action) = actions.first() {
        next_steps.push(
            "For action details, use \"get-operation-details\" with operation_type=\"action\" and operation_name"
                .to_owned(),
        );
        next_steps.push(format!(
            "Example: get-operation-details with repository=\"{key}\", operation_type=\"action\", operation_name=\"{}\"",
            action["name"].as_str().unwrap_or_default()
        ));
    }
    if !getters.is_empty() {
        next_steps.push(
            "For getter details, use \"get-operation-details\" with operation_type=\"getter\" and operation_name"
                .to_owned(),
        );
    }

    Ok(CallToolResult::structured(json!({
        "success": true,
        "repository": key,
        "label": first.title,
        "description": first.description,
        "summary": {
            "crud_operations_count": crud.len(),
            "actions_count": actions.len(),
            "getters_count": getters.len(),
        },
        "operations": crud,
        "actions": actions,
        "getters": getters,
        "next_steps": next_steps,
    })))
}

/// `get-operation-details`: one operation's arguments, with examples.
async fn details(server: &Server, request: &Request, arguments: &Value) -> CallToolResult {
    if let Some(missing) = missing(arguments) {
        return missing;
    }
    let found = match find(server, request, arguments).await {
        Ok(Ok(found)) => found,
        Ok(Err(refused)) => return refused,
        Err(_) => {
            return failure(
                "An error occurred while retrieving operation details",
                "OPERATION_DETAILS_ERROR",
            );
        }
    };
    let Found { tool, operation } = found;
    // PHP refuses with an exception that its own catch-all turns into this error.
    if read_only() && operation.writes() {
        return failure(
            "An error occurred while retrieving operation details",
            "OPERATION_DETAILS_ERROR",
        );
    }
    let key = text(arguments, "repository").unwrap_or_default();
    let mut example = format!(
        "Example: execute-operation with repository=\"{key}\", operation_type=\"{}\"",
        operation.name()
    );
    if let Some(name) = text(arguments, "operation_name") {
        example.push_str(&format!(", operation_name=\"{name}\""));
    }

    CallToolResult::structured(json!({
        "success": true,
        "operation": tool.name,
        "type": operation.name(),
        "title": tool.title,
        "description": tool.description,
        "annotations": tool.hints(),
        "schema": tool.input_schema,
        "examples": examples(operation, &tool.input_schema),
        "next_steps": [
            "To execute this operation, use the \"execute-operation\" tool with the same repository and operation_type",
            "Provide the required parameters according to the schema above",
            example,
        ],
    }))
}

/// `execute-operation`: runs one operation with `parameters`, and answers what its tool answers.
async fn execute(server: &Server, request: &mut Request, arguments: Value) -> CallToolResult {
    if let Some(missing) = missing(&arguments) {
        return missing;
    }
    let parameters = match arguments.get("parameters") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(Value::Object(parameters)) => Value::Object(parameters.clone()),
        Some(Value::Array(parameters)) if parameters.is_empty() => Value::Object(Map::new()),
        Some(_) => return failure("Parameters must be an object/array", "INVALID_PARAMETERS"),
    };
    let Found { tool, operation } = match find(server, request, &arguments).await {
        Ok(Ok(found)) => found,
        Ok(Err(refused)) => return refused,
        Err(error) => return execution_failure(&error),
    };
    if read_only() && operation.writes() {
        return failure("Not authorized to perform this operation", "AUTHORIZATION_ERROR");
    }

    match (tool.call)(request, parameters).await {
        Ok(value) => CallToolResult::structured(value),
        Err(error) => execution_failure(&error),
    }
}

/// The tool an operation names, and the operation.
struct Found<'a> {
    tool: &'a Arc<Tool>,
    operation: Operation,
}

/// Returns the answer to a call that leaves out `repository` or `operation_type`, or the
/// `operation_name` an action or a getter needs. PHP checks these first.
fn missing(arguments: &Value) -> Option<CallToolResult> {
    let Some(_) = text(arguments, "repository") else {
        return Some(failure("Repository parameter is required", "MISSING_PARAMETER"));
    };
    let Some(kind) = text(arguments, "operation_type") else {
        return Some(failure("Operation type parameter is required", "MISSING_PARAMETER"));
    };
    if matches!(kind, "action" | "getter") && text(arguments, "operation_name").is_none() {
        return Some(failure(
            &format!("Operation name is required for {kind} operation type"),
            "MISSING_PARAMETER",
        ));
    }

    None
}

/// Finds the tool that `repository`, `operation_type` and `operation_name` name among those the
/// request may see, or the answer that refuses them, as PHP's `getOperationDetails` and
/// `executeOperation` do. Call [`missing`] first. The outer error is one that PHP's catch-all
/// would answer.
async fn find<'a>(
    server: &'a Server,
    request: &Request,
    arguments: &Value,
) -> laravel::Result<Result<Found<'a>, CallToolResult>> {
    let key = text(arguments, "repository").unwrap_or_default();
    let kind = text(arguments, "operation_type").unwrap_or_default();
    let name = text(arguments, "operation_name");
    let Some(operation) = Operation::ALL.into_iter().find(|operation| operation.name() == kind) else {
        return Ok(Err(failure(&unknown_type(kind), "INVALID_OPERATION")));
    };
    if !server.tools.iter().any(|tool| tool.repository == key) {
        return Ok(Err(failure(&not_enabled(key), "INVALID_OPERATION")));
    }

    let seen: Vec<&Arc<Tool>> = server
        .seen(request)
        .await?
        .into_iter()
        .filter(|tool| tool.repository == key && tool.operation == operation)
        .collect();
    if let Some(tool) = seen
        .iter()
        .find(|tool| !operation.is_custom() || tool.key.as_deref() == name)
    {
        return Ok(Ok(Found { tool, operation }));
    }

    // An action or a getter the request may not use, or that doesn't exist, is answered with the
    // names it may use, as PHP does.
    let names: Vec<&str> = seen.iter().filter_map(|tool| tool.key.as_deref()).collect();
    let message = match name {
        Some(name) if operation.is_custom() && !names.is_empty() => format!(
            "Unknown {kind} \"{name}\" on \"{key}\". Valid {kind} names: {}.",
            names.join(", ")
        ),
        _ => format!("Operation '{kind}' not found for repository '{key}'"),
    };

    Ok(Err(failure(&message, "INVALID_OPERATION")))
}

/// The message for an `operation_type` that names no operation, in PHP's words. PHP lists every
/// case of its enum, `custom` and `wrapper` included.
fn unknown_type(kind: &str) -> String {
    format!(
        "Unknown operation_type \"{kind}\". Valid operation types: index, show, store, update, delete, profile, action, getter, custom, wrapper. Use operation_type \"action\" or \"getter\" with operation_name \"<uriKey>\" for repository actions and getters."
    )
}

/// The repositories of these tools, in the order their first tool comes.
fn repositories_of<'a>(tools: &[&'a Arc<Tool>]) -> Vec<&'a str> {
    let mut repositories: Vec<&str> = Vec::new();
    for tool in tools {
        if !repositories.contains(&tool.repository.as_str()) {
            repositories.push(&tool.repository);
        }
    }

    repositories
}

/// The message for a repository that serves no tool, which agents get as PHP words it.
fn not_enabled(key: &str) -> String {
    format!(
        "Repository '{key}' does not have MCP tools enabled. Set `const MCP` on its repository to enable MCP support."
    )
}

/// Returns a text argument, or `None` when it's missing, empty or not text.
fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// A failed call with PHP's error payload: `error`, `code`, and the validation `errors` when
/// there are any. Agents parse these keys, so they stay stable.
fn failure(message: &str, code: &str) -> CallToolResult {
    error_payload(json!({ "error": message, "code": code }))
}

fn error_payload(payload: Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());

    CallToolResult::error(vec![ContentBlock::text(text)])
}

/// The answer to an operation that failed, by its status, as PHP's `ExecuteOperationTool`
/// catches each exception.
fn execution_failure(error: &laravel::Error) -> CallToolResult {
    if let Some(invalid) = error.downcast_ref::<laravel::validation::InvalidInput>()
        && validation_messages(error).is_some()
    {
        return error_payload(json!({ "error": "Validation failed", "code": "VALIDATION_ERROR", "errors": invalid }));
    }

    match error.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            failure("Not authorized to perform this operation", "AUTHORIZATION_ERROR")
        }
        StatusCode::NOT_FOUND => failure("Record not found", "NOT_FOUND"),
        status => {
            if status.is_server_error() {
                tracing::error!(error = ?error, "a Restify MCP operation failed");
            }
            failure("An error occurred while executing the operation", "EXECUTION_ERROR")
        }
    }
}

/// The example arguments PHP's `generateExamplesFromSchema` writes for an operation, from its
/// schema's properties.
fn examples(operation: Operation, schema: &Value) -> Vec<Value> {
    let empty = Map::new();
    let properties = schema.get("properties").and_then(Value::as_object).unwrap_or(&empty);
    let has = |name: &str| properties.contains_key(name);
    let filled = |skip: &[&str], mut parameters: Map<String, Value>| {
        for (name, property) in properties {
            if !skip.contains(&name.as_str()) {
                parameters.insert(name.clone(), example_value(name, property));
            }
        }
        parameters
    };
    let mut examples = Vec::new();

    match operation {
        Operation::Index => {
            examples.push(json!({ "description": "Basic pagination", "parameters": { "page": 1, "perPage": 15 } }));
            if has("search") {
                examples.push(json!({ "description": "Search with pagination", "parameters": { "search": "example search term", "page": 1, "perPage": 15 } }));
            }
            if has("include") {
                examples.push(json!({ "description": "With relationships", "parameters": { "page": 1, "perPage": 15, "include": "posts,comments" } }));
            }
        }
        Operation::Show => {
            examples.push(json!({ "description": "Show single record", "parameters": { "id": "1" } }));
            if has("include") {
                examples.push(json!({ "description": "Show with relationships", "parameters": { "id": "1", "include": "posts,comments" } }));
            }
        }
        Operation::Store => {
            let parameters = filled(&["include"], Map::new());
            if !parameters.is_empty() {
                examples.push(json!({ "description": "Create new record", "parameters": parameters }));
            }
        }
        Operation::Update => {
            let mut start = Map::new();
            start.insert("id".to_owned(), json!("1"));
            let parameters = filled(&["id", "include"], start);
            if parameters.len() > 1 {
                examples.push(json!({ "description": "Update existing record", "parameters": parameters }));
            }
        }
        Operation::Delete => {
            examples.push(json!({ "description": "Delete a record", "parameters": { "id": "1" } }));
        }
        Operation::Profile | Operation::Action | Operation::Getter => {}
    }

    examples
}

/// An example value for a property, by its type and name. A property whose type is a list, such
/// as `["string", "null"]`, gets a text, as in PHP.
fn example_value(name: &str, property: &Value) -> Value {
    let name = name.to_lowercase();

    match property.get("type").and_then(Value::as_str).unwrap_or("string") {
        "boolean" => json!(true),
        "number" | "integer" if name.contains("price") || name.contains("amount") => json!(99.99),
        "number" | "integer" if name.contains("age") => json!(25),
        "number" | "integer" if name.contains("year") => json!(2024),
        "number" | "integer" => json!(1),
        "array" => json!([]),
        _ => {
            let text = [
                ("email", "user@example.com"),
                ("name", "Example Name"),
                ("title", "Example Title"),
                ("description", "Example description"),
                ("url", "https://example.com"),
                ("phone", "+1234567890"),
            ]
            .into_iter()
            .find(|(part, _)| name.contains(part))
            .map_or("example value", |(_, example)| example);

            json!(text)
        }
    }
}
