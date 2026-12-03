//! Replays the MCP steps of a cassette: what Restify for PHP's MCP server answered, sent again to
//! this application's server, and compared as an MCP client sees it.
//!
//! [`replay`](super::replay) compares whole documents. An MCP answer carries its JSON a second
//! time, as text, whose key order and spacing a client never reads, and descriptions written for
//! agents, which are this crate's own words. So [`replay_mcp`] compares what a client acts on:
//!
//! - `initialize`: the server's name, version and instructions.
//! - `tools/list`: each tool by name, with its title, its annotations, and the shape of its input
//!   and output schemas: the type, the required arguments, and each property's type and item type.
//! - `tools/call`: `isError`, each content text read as JSON when it is JSON, and
//!   `structuredContent`. Inside them, `description` keys are left out, a `schema` is compared by
//!   its shape, and a URL by its path and query.
//! - A JSON-RPC error: its code and message. And for every answer, the HTTP status and media type.

use laravel::Application;
use laravel::testing::MakesHttpRequests;
use serde_json::{Map, Value, json};

use super::{Cassette, Divergence, Step};

/// Sends each step of the cassette that PHP's MCP server answered at `recorded_at`, such as
/// `/mcp/restify`, to this application's MCP server at `served_at`, and panics when a client would
/// see a difference.
///
/// A PHP application may serve one MCP server per mode at its own URL, as Restify's own test
/// application does. A Rust application serves one, in the mode of `RESTIFY_MCP_MODE`, so a test
/// replays each PHP server's steps against an application in that server's mode.
///
/// Each [`Divergence`] of this cassette allows one difference, at a pointer into the compared
/// document `{"status", "content-type", "body"}`. A pointer that starts with `/result/` is inside
/// a tool's result, which a client gets twice: as the content's text and as `structuredContent`.
/// The clock is frozen at [`Cassette::now`] first. Load the cassette's seed with
/// [`seed`](super::seed) before calling this.
///
/// # Panics
///
/// Panics when the cassette has no step at `recorded_at`, when an answer differs in a way no
/// divergence allows, or when a divergence listed for a step no longer differs.
pub async fn replay_mcp(
    app: &Application,
    cassette: &Cassette,
    recorded_at: &str,
    served_at: &str,
    divergences: &[Divergence],
) {
    app.travel_to(cassette.now);

    let steps: Vec<&Step> = cassette
        .steps
        .iter()
        .filter(|step| step.request.path == recorded_at)
        .collect();
    assert!(
        !steps.is_empty(),
        "The cassette `{}` has no step at {recorded_at}.",
        cassette.scenario
    );
    let path = Path { recorded_at, served_at };
    let mut report = Vec::new();

    for step in &steps {
        let response = &step.response;
        let mut expected = view(
            response.status,
            response.headers.content_type.as_deref(),
            response.body.clone(),
            &path,
        );
        let mut actual = send(app, step, &path).await;

        let stale = super::compare::allow(
            divergences,
            &cassette.scenario,
            &step.id,
            pointers,
            &mut expected,
            &mut actual,
        );
        report.extend(stale.into_iter().map(|line| format!("{}: {line}", step.id)));

        let mut differences = Vec::new();
        super::compare::differences(&expected, &actual, &mut String::new(), &mut differences);
        if !differences.is_empty() {
            report.push(format!("{}:\n  {}", step.id, differences.join("\n  ")));
        }
    }

    assert!(
        report.is_empty(),
        "{} of {} steps of `{}` at {recorded_at} differ from PHP:\n{}",
        report.len(),
        steps.len(),
        cassette.scenario,
        report.join("\n")
    );
}

/// Where PHP's server answered, and where this application's answers.
struct Path<'a> {
    recorded_at: &'a str,
    served_at: &'a str,
}

/// The pointers a divergence names. One that starts with `/result/` is inside the tool's result,
/// which a client gets twice: as the content's text and as `structuredContent`.
fn pointers(divergence: &str) -> Vec<String> {
    match divergence.strip_prefix("/result") {
        Some(inside) => vec![
            format!("/body/result/content/0{inside}"),
            format!("/body/result/structuredContent{inside}"),
        ],
        None => vec![divergence.to_owned()],
    }
}

/// Sends a recorded request to this application's MCP server.
async fn send(app: &Application, step: &Step, path: &Path<'_>) -> Value {
    let mut test = app.post(path.served_at);
    // A scenario may leave the content type out, which PHP's server accepts. Every MCP client sends
    // it, and this server requires it.
    if !step.request.headers.contains_key("content-type") {
        test = test.header("content-type", "application/json");
    }
    for (name, value) in &step.request.headers {
        test = test.header(name, value);
    }
    let response = test.body(step.request.body.to_string()).await;
    let body = super::compare::body(response.text());

    view(response.status().as_u16(), response.header("content-type"), body, path)
}

/// What a client sees of an answer.
fn view(status: u16, content_type: Option<&str>, body: Value, path: &Path<'_>) -> Value {
    let media_type = super::compare::media_type(content_type);

    json!({ "status": status, "content-type": media_type, "body": view_body(body, path) })
}

fn view_body(body: Value, path: &Path<'_>) -> Value {
    if let Some(error) = body.get("error") {
        return json!({ "error": { "code": error["code"], "message": error["message"] } });
    }
    let Some(result) = body.get("result") else {
        return body;
    };

    if let Some(info) = result.get("serverInfo") {
        return json!({ "result": {
            "serverInfo": { "name": info["name"], "version": info["version"] },
            "instructions": result["instructions"],
        } });
    }
    if let Some(tools) = result.get("tools").and_then(Value::as_array) {
        let tools: Map<String, Value> = tools
            .iter()
            .map(|tool| {
                let name = tool["name"].as_str().unwrap_or_default().to_owned();
                let shape = json!({
                    "title": tool["title"],
                    "annotations": tool.get("annotations").cloned().unwrap_or(json!({})),
                    "input": shape(&tool["inputSchema"]),
                    "output": shape(&tool["outputSchema"]),
                });
                (name, shape)
            })
            .collect();
        return json!({ "result": { "tools": tools } });
    }
    if let Some(content) = result.get("content").and_then(Value::as_array) {
        let content: Vec<Value> = content
            .iter()
            .map(|block| {
                let text = block["text"].as_str().unwrap_or_default();
                client(
                    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned())),
                    path,
                )
            })
            .collect();
        return json!({ "result": {
            "isError": result.get("isError").cloned().unwrap_or(json!(false)),
            "content": content,
            "structuredContent": client(result.get("structuredContent").cloned().unwrap_or(Value::Null), path),
        } });
    }

    body
}

/// The shape of a JSON Schema: its type, its required properties, and each property's type and
/// item type.
fn shape(schema: &Value) -> Value {
    if schema.is_null() {
        return Value::Null;
    }
    let mut required: Vec<String> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect();
    required.sort();
    let properties: Map<String, Value> = schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, property)| {
            (
                name.clone(),
                json!({ "type": property["type"], "items": property["items"]["type"] }),
            )
        })
        .collect();

    json!({ "type": schema["type"], "required": required, "properties": properties })
}

/// A value as a client compares it: without `description` keys, a `schema` by its shape, and a
/// URL by its path and query, with PHP's server path read as this application's.
fn client(value: Value, path: &Path<'_>) -> Value {
    match value {
        Value::Object(object) => Value::Object(
            object
                .into_iter()
                .filter(|(key, _)| key != "description")
                .map(|(key, value)| {
                    let value = if key == "schema" {
                        shape(&value)
                    } else {
                        client(value, path)
                    };
                    (key, value)
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.into_iter().map(|value| client(value, path)).collect()),
        Value::String(text) => Value::String(url(text, path)),
        value => value,
    }
}

/// An absolute URL as [`path_and_query`](super::compare::path_and_query) writes it, with PHP's
/// server path swapped for this application's. Any other text stays as it is.
fn url(text: String, path: &Path<'_>) -> String {
    let Some(parsed) = text
        .starts_with("http")
        .then(|| url::Url::parse(&text).ok())
        .flatten()
        .filter(|parsed| matches!(parsed.scheme(), "http" | "https"))
    else {
        return text;
    };
    let local = super::compare::path_and_query(&parsed);
    match local.strip_prefix(path.recorded_at) {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '?']) => format!("{}{rest}", path.served_at),
        _ => local,
    }
}
