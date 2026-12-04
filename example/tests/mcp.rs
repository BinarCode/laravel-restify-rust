//! The MCP server's protocol, and its tools in the example app, beyond the `mcp-*` cassettes that
//! `oracle_mcp.rs` replays.

#![cfg(feature = "mcp")]

mod common;
use app::models::{ArticleRepository, EditPost, NewPost, Post, User};
use common::Mcp;
use laravel::auth::Authenticate;
use laravel::config::cors::Allowed;
use laravel::http::HeaderValue;
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use restify::auth::Sanctum;
use restify::{Action, Field, Filter, McpTools, Repository, Restify, Scope};
use serde_json::Value;

/// Starts an MCP request with the API token of the user that `common::user("Taylor")` creates.
fn mcp(app: &Application) -> TestRequest {
    app.post("/mcp/restify").token("taylor-token")
}

fn rpc(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// The parameters of a `completion/complete` request, a method the server doesn't offer.
fn completion() -> Value {
    json!({ "ref": { "type": "ref/prompt", "name": "none" }, "argument": { "name": "a", "value": "b" } })
}

fn call(tool: &str, arguments: Value) -> Value {
    rpc(1, "tools/call", json!({ "name": tool, "arguments": arguments }))
}

#[laravel::test]
async fn the_server_initializes_and_negotiates_the_protocol_version(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    mcp(&app)
        .message(rpc(1, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } })))
        .await
        .assert_ok()
        .assert_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "protocolVersion": "2025-06-18",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "Laravel Restify" },
            },
        }))
        .assert_json_path_where("result.instructions", |text: String| text.starts_with("Laravel Restify MCP server"));

    mcp(&app)
        .message(rpc(2, "initialize", json!({ "protocolVersion": "1999-01-01", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } })))
        .await
        .assert_json_path("result.protocolVersion", "2025-11-25");

    mcp(&app)
        .message(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await
        .assert_status(202);

    mcp(&app)
        .message(rpc(3, "ping", json!({})))
        .await
        .assert_exact_json(json!({ "jsonrpc": "2.0", "id": 3, "result": {} }));

    Ok(())
}

/// `wrapper` mode, the default, lists the global search and the four tools that discover and run
/// every operation.
#[laravel::test]
async fn the_default_mode_lists_the_wrapper_tools(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    mcp(&app)
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_ok()
        .assert_json_count_at("result.tools", 5)
        .assert_json(json!({ "result": { "tools": [
            { "name": "global-search" },
            { "name": "discover-repositories" },
            { "name": "get-repository-operations" },
            { "name": "get-operation-details" },
            { "name": "execute-operation" },
        ] } }));

    // The wrapper runs the same tools `direct` mode lists, with the request's user.
    mcp(&app)
        .message(call(
            "execute-operation",
            json!({ "repository": "posts", "operation_type": "index", "parameters": { "perPage": 1 } }),
        ))
        .await
        .assert_json(json!({ "result": { "isError": false, "structuredContent": { "meta": { "per_page": 1 } } } }));

    Ok(())
}

/// The server lists the same capabilities as PHP's (`oracle/cassettes/mcp-direct.json`): tools,
/// resources and prompts, none of whose lists change while it runs. It has no resources and no
/// prompts, so their lists are empty. PHP's has no prompts either, but lists one resource,
/// `application-info.md`, which Rust doesn't serve.
#[laravel::test]
async fn the_server_lists_the_capabilities_php_lists(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    mcp(&app)
        .message(rpc(1, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } })))
        .await
        .assert_ok()
        .assert_json_path(
            "result.capabilities",
            json!({
                "tools": { "listChanged": false },
                "resources": { "listChanged": false },
                "prompts": { "listChanged": false },
            }),
        );
    mcp(&app)
        .message(rpc(2, "resources/list", json!({})))
        .await
        .assert_json_path("result.resources", json!([]));
    mcp(&app)
        .message(rpc(3, "prompts/list", json!({})))
        .await
        .assert_json_path("result.prompts", json!([]));

    Ok(())
}

/// A request in the `2026-07-28` revision: no `initialize`, the version in every request's `_meta`,
/// and the method and tool name repeated in headers.
fn current(app: &Application, method: &str, name: Option<&str>, mut params: Value) -> TestRequest {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let request = mcp(app)
        .message(rpc(1, method, params))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);

    match name {
        Some(name) => request.header("mcp-name", name),
        None => request,
    }
}

#[laravel::test(app = common::direct_mcp)]
async fn the_server_speaks_the_current_protocol_revision(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let (first, _, _) = common::posts(&abigail).await?;

    current(&app, "server/discover", None, json!({}))
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "capabilities": { "tools": {} } } }))
        .assert_json_path_where("result.supportedVersions", |versions: Vec<String>| {
            versions.contains(&"2026-07-28".to_owned())
        });

    // The tool runs with the request's user, so the policy still refuses Taylor.
    current(
        &app,
        "tools/call",
        Some("posts-update-tool"),
        json!({ "name": "posts-update-tool", "arguments": { "id": first.id.to_string(), "title": "Mine", "votes": 99 } }),
    )
    .await
    .assert_ok()
    .assert_json(json!({ "result": { "isError": true, "content": [{ "text": "This action is unauthorized." }] } }));

    current(
        &app,
        "tools/call",
        Some("posts-delete-tool"),
        json!({ "name": "posts-show-tool", "arguments": { "id": first.id.to_string() } }),
    )
    .await
    .assert_bad_request()
    .assert_json_path("error.code", -32020);

    current(&app, "completion/complete", None, completion())
        .await
        .assert_not_found()
        .assert_json_path("error.code", -32601);

    app.assert_database_has("posts", json!({ "id": first.id, "votes": 10 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_server_needs_a_valid_api_token(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    app.post("/mcp/restify")
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_unauthorized();
    app.post("/mcp/restify")
        .token("wrong-token")
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_unauthorized();
    mcp(&app).message(rpc(1, "tools/list", json!({}))).await.assert_ok();

    Ok(())
}

/// The tools run the endpoints' code: the example app's policy, its validation rules, and its
/// records. A failure is a result the agent reads, in Laravel's MCP server's words.
#[laravel::test(app = common::direct_mcp)]
async fn tools_follow_the_same_rules_as_the_endpoints(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let (first, featured, _) = common::posts(&abigail).await?;

    // The policy: Taylor may not change or delete Abigail's posts.
    mcp(&app)
        .message(call(
            "posts-update-tool",
            json!({ "id": first.id.to_string(), "title": "Mine", "votes": 99 }),
        ))
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "isError": true, "content": [{ "text": "This action is unauthorized." }] } }));
    mcp(&app)
        .message(call("posts-delete-tool", json!({ "id": featured.id.to_string() })))
        .await
        .assert_json(json!({ "result": { "isError": true, "content": [{ "text": "This action is unauthorized." }] } }));

    // The input's validation rules: every message, joined, for the agent to correct.
    mcp(&app)
        .message(call("posts-store-tool", json!({ "title": "" })))
        .await
        .assert_json(json!({ "result": { "isError": true, "content": [{ "text": "A post needs a title." }] } }));
    mcp(&app)
        .message(call("posts-store-tool", json!({ "title": "", "votes": -1 })))
        .await
        .assert_json_path("result.isError", true)
        .assert_json_path_where("result.content.0.text", |text: String| {
            text.contains("title") && text.contains("votes")
        });

    // Columns the repository doesn't expose are ignored, as the endpoint ignores them: the filter
    // keeps every post. A record that doesn't exist is an internal error, as in PHP.
    mcp(&app)
        .message(call("posts-index-tool", json!({ "internal_notes": "secret" })))
        .await
        .assert_json_path("result.structuredContent.meta.total", 3);
    mcp(&app)
        .message(call("posts-show-tool", json!({ "id": "999999" })))
        .await
        .assert_json(
            json!({ "result": { "isError": true, "content": [{ "text": "An internal server error occurred." }] } }),
        );

    app.assert_database_count("posts", 3).await;
    app.assert_database_has("posts", json!({ "id": first.id, "votes": 10 }))
        .await;

    Ok(())
}

/// The update tool updates like `PUT`: arguments with only the id leave out the required title, so
/// the tool answers the title's own message and changes nothing.
#[laravel::test(app = common::direct_mcp)]
async fn the_update_tool_requires_what_put_requires(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    mcp(&app)
        .message(call("posts-update-tool", json!({ "id": first.id.to_string() })))
        .await
        .assert_ok()
        .assert_json(json!({ "result": { "isError": true, "content": [{ "text": "A post needs a title." }] } }));

    app.assert_database_has("posts", json!({ "id": first.id, "title": first.title }))
        .await;

    Ok(())
}

#[laravel::test]
async fn protocol_errors_are_json_rpc_errors(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    mcp(&app)
        .message(call("nobody-index-tool", json!({})))
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": "Tool [nobody-index-tool] not found." } }));
    // The server offers no completions, as PHP's doesn't.
    mcp(&app)
        .message(rpc(1, "completion/complete", completion()))
        .await
        .assert_json_path("error.code", -32601);
    // The framework refuses a malformed JSON body before the server sees it.
    mcp(&app)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body("{not json")
        .await
        .assert_bad_request()
        .assert_json_structure(json!(["message"]));
    mcp(&app)
        .header("content-type", "text/plain")
        .header("accept", "application/json, text/event-stream")
        .body("{not json")
        .await
        .assert_status(415);
    // The transport requires every client to accept both JSON and an event stream.
    mcp(&app)
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .body(rpc(1, "ping", json!({})).to_string())
        .await
        .assert_status(406);
    mcp(&app)
        .message(json!([rpc(1, "ping", json!({}))]))
        .await
        .assert_bad_request();
    mcp(&app)
        .header("origin", "https://evil.example")
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_forbidden();

    Ok(())
}

/// The example app, with `cors` letting `origins` call `paths`.
fn cors_app(paths: &[&str], origins: Allowed<HeaderValue>) -> Application {
    let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
    app::testing::configure()
        .with_config(move |config, _| {
            config.cors.paths = paths.clone();
            config.cors.origins = origins.clone();
        })
        .create()
}

/// The framework's default origins, `Allowed::Any`, for the API and the MCP server.
fn any_origin_app() -> Application {
    cors_app(&["api/*", "mcp/*"], Allowed::Any)
}

/// The frontend's origin, listed for the API only.
fn api_only_app() -> Application {
    cors_app(&["api/*"], Allowed::only(["http://localhost:5173"]))
}

fn tools_from(app: &Application, origin: &str) -> TestRequest {
    mcp(app)
        .header("origin", origin)
        .message(rpc(1, "tools/list", json!({})))
}

/// A browser page on another origin may call the server when the `cors` section names that origin
/// for the server's path, as the page's own requests to the API need anyway. The example app's
/// `src/config/cors.rs` lists `http://localhost:5173` and `https://*.example.org` for `mcp/*`.
#[laravel::test]
async fn a_page_on_an_origin_cors_lists_may_call_the_server(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    for origin in ["http://localhost:5173", "https://app.example.org"] {
        tools_from(&app, origin)
            .await
            .assert_ok()
            .assert_json_path("result.tools.0.name", "global-search");
    }
    tools_from(&app, "https://evil.example")
        .await
        .assert_forbidden()
        .assert_json(json!({ "error": { "code": -32600, "message": "The request's origin isn't allowed." } }));
    // A client that isn't a browser sends no `Origin`.
    mcp(&app).message(rpc(1, "tools/list", json!({}))).await.assert_ok();

    Ok(())
}

/// `Allowed::Any`, the framework's default, names no origin, so the server still refuses every
/// other site.
#[laravel::test(app = any_origin_app)]
async fn cors_that_allows_any_origin_does_not_open_the_server(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    tools_from(&app, "http://localhost:5173").await.assert_forbidden();

    Ok(())
}

/// An origin listed for other paths doesn't open the server.
#[laravel::test(app = api_only_app)]
async fn an_origin_cors_lists_for_other_paths_is_refused(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    tools_from(&app, "http://localhost:5173").await.assert_forbidden();

    Ok(())
}

/// The articles, as a repository that agents may list and show. Only this file serves it, at an
/// MCP server of its own, so the example app's tools, which the `mcp-*` cassettes list, stay the
/// same. It has the articles' fields and advanced filters, and hides each post's text from agents.
struct AgentArticles;

impl Repository for AgentArticles {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    const MCP: Option<McpTools> = Some(McpTools::INDEX.show(true));

    fn uri_key() -> String {
        "agent-articles".to_owned()
    }

    fn fields() -> Vec<Field<Post>> {
        let mut fields = ArticleRepository::fields();
        fields.push(Field::new(Post::body).hide_from_mcp());
        fields
    }

    fn scopes() -> Vec<Scope<Post>> {
        ArticleRepository::scopes()
    }

    async fn authorize(action: Action, request: &Request, post: Option<&Post>) -> laravel::Result<()> {
        ArticleRepository::authorize(action, request, post).await
    }
}

/// The example app in `direct` mode, plus a second provider that serves `AgentArticles` under
/// `/api/agents` and its MCP server at `/mcp/agents`.
fn agents() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().mcp_mode = restify::McpMode::Direct;
        })
        .with_providers(|providers| {
            providers.add(
                Restify::new()
                    .prefix("/agents")
                    .authenticate(Authenticate::via::<Sanctum<User>>())
                    .mcp("/mcp/agents")
                    .repository::<AgentArticles>(),
            );
        })
        .create()
}

/// Starts a request to the `AgentArticles` MCP server, as Taylor.
fn agents_mcp(app: &Application) -> TestRequest {
    app.post("/mcp/agents").token("taylor-token")
}

/// The list tool runs the list's code, so `filters` and `group_by` work as on `GET /articles`.
#[laravel::test(app = agents)]
async fn the_list_tool_applies_advanced_filters_and_grouping(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (_, second, _) = common::posts(&taylor).await?;

    // `[{"key":"votes","value":25}]` in base64: the posts with at least 25 votes.
    agents_mcp(&app)
        .message(call(
            "agent-articles-index-tool",
            json!({ "filters": "W3sia2V5Ijoidm90ZXMiLCJ2YWx1ZSI6MjV9XQ==", "group_by": "id" }),
        ))
        .await
        .assert_json_path("result.isError", false)
        .assert_json_count_at("result.structuredContent.data", 1)
        .assert_json_path("result.structuredContent.data.0.id", second.id.to_string());

    // `title` isn't groupable: the tool fails, as the endpoint answers 422.
    agents_mcp(&app)
        .message(call("agent-articles-index-tool", json!({ "group_by": "title" })))
        .await
        .assert_json_path("result.isError", true);
    app.get("/api/agents/agent-articles?group_by=title")
        .token("taylor-token")
        .await
        .assert_unprocessable();

    // `filters` that isn't base64-encoded JSON: the tool fails with the endpoint's 422 message.
    agents_mcp(&app)
        .message(call("agent-articles-index-tool", json!({ "filters": "not-base64" })))
        .await
        .assert_json(json!({ "result": { "isError": true, "content": [{
            "text": "`filters` must be a JSON list encoded in base64, such as btoa(JSON.stringify([{\"key\": \"status\", \"value\": \"draft\"}])).",
        }] } }));

    Ok(())
}

/// `global-search` is always listed, as in PHP, but it only searches the repositories that
/// `Restify::global_search` added. The `AgentArticles` provider added none.
#[laravel::test(app = agents)]
async fn the_global_search_tool_finds_nothing_without_searchable_repositories(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::posts(&taylor).await?;

    agents_mcp(&app)
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_json_path("result.tools.0.name", "global-search");

    agents_mcp(&app)
        .message(call("global-search", json!({ "search": "Rust" })))
        .await
        .assert_json_path("result.isError", false)
        .assert_json_path_where("result.content.0.text", |text: String| {
            serde_json::from_str::<Value>(&text).ok()
                == Some(json!({ "results": [], "total": 0, "searched_repositories": [] }))
        });

    Ok(())
}

/// A field with `hide_from_mcp` is in the endpoints' answers and in no tool's.
#[laravel::test(app = agents)]
async fn a_field_hidden_from_mcp_is_left_out_of_the_tools(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;
    let id = first.id.to_string();

    app.get(format!("/api/agents/agent-articles/{id}"))
        .token("taylor-token")
        .await
        .assert_json_path("data.attributes.body", "A new framework");

    agents_mcp(&app)
        .message(call("agent-articles-show-tool", json!({ "id": id })))
        .await
        .assert_json_path("result.structuredContent.attributes.title", "Laravel for Rust")
        .assert_json_missing_path("result.structuredContent.attributes.body");
    agents_mcp(&app)
        .message(call("agent-articles-index-tool", json!({})))
        .await
        .assert_json_count_at("result.structuredContent.data", 3)
        .assert_json_path_where("result.structuredContent.data", |rows: Vec<Value>| {
            rows.iter()
                .all(|row| row["attributes"].get("title").is_some() && row["attributes"].get("body").is_none())
        });

    Ok(())
}

/// Posts whose `title` two fields declare searchable, matchable and sortable: one shown and one
/// hidden, as `restify:import` writes a column that PHP lists both in `$search` and in `fields`.
/// Its search scope and advanced filter sort nothing, so the list tool's sort leaves them out.
struct TwiceDeclared;

impl Repository for TwiceDeclared {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    const MCP: Option<McpTools> = Some(McpTools::INDEX);

    fn uri_key() -> String {
        "twice".to_owned()
    }

    fn fields() -> Vec<Field<Post>> {
        vec![
            Field::new(Post::title).searchable().matchable().sortable(),
            Field::new(Post::body).searchable(),
            Field::new(Post::title)
                .searchable()
                .matchable()
                .sortable()
                .hide_from_index()
                .hide_from_show(),
        ]
    }

    fn scopes() -> Vec<Scope<Post>> {
        vec![
            Scope::searching("author", |term| Post::body.like(format!("%{term}%"))),
            Scope::advanced(Filter::value("status", |posts, _value, _rest| posts)),
        ]
    }

    async fn authorize(_action: Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

impl restify::GlobalSearch for TwiceDeclared {}

/// The example app, plus a provider in `direct` mode with `TwiceDeclared` in its global search.
fn twice() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().mcp_mode = restify::McpMode::Direct;
        })
        .with_providers(|providers| {
            providers.add(
                Restify::new()
                    .prefix("/twice")
                    .authenticate(Authenticate::via::<Sanctum<User>>())
                    .mcp("/mcp/twice")
                    .repository::<TwiceDeclared>()
                    .global_search::<TwiceDeclared>(),
            );
        })
        .create()
}

/// Whether `items` holds the same text twice.
fn repeats(items: &[&str]) -> bool {
    items.iter().enumerate().any(|(at, item)| items[..at].contains(item))
}

/// A column that two fields declare is listed once, as PHP lists it once in `$search`: in the
/// global search's description, in the list tool's sort, and in no tool's `required` twice.
#[laravel::test(app = twice)]
async fn no_tool_lists_a_column_twice(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    let answer = app
        .post("/mcp/twice")
        .token("taylor-token")
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_ok()
        .json();
    let tools = answer["result"]["tools"].as_array().cloned().unwrap_or_default();
    assert!(tools.len() >= 2, "{answer}");

    for tool in &tools {
        let required: Vec<&str> = tool["inputSchema"]["required"]
            .as_array()
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert!(
            !repeats(&required),
            "{} requires a name twice: {required:?}",
            tool["name"]
        );
    }

    let search = tools[0]["inputSchema"]["properties"]["search"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(search.ends_with("twice (title, body)"), "{search}");
    let sort = tools[1]["inputSchema"]["properties"]["sort"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(sort.contains("by one of: title."), "{sort}");

    Ok(())
}

/// Returns the `destructiveHint` of the tool in `tools` whose `name` is `name`.
fn destructive(tools: &Value, name: &str) -> Value {
    tools
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == name))
        .map_or(Value::Null, |tool| tool["annotations"]["destructiveHint"].clone())
}

#[laravel::test(app = common::direct_mcp)]
async fn an_action_tool_says_whether_it_destroys_data(app: Application) -> laravel::Result<()> {
    common::admin("Taylor").await?;

    let listed = mcp(&app)
        .message(rpc(1, "tools/list", json!({})))
        .await
        .assert_ok()
        .json();
    let tools = &listed["result"]["tools"];
    assert_eq!(
        destructive(tools, "posts-archive-posts-action-action-tool"),
        json!(true)
    );
    assert_eq!(
        destructive(tools, "posts-publish-posts-action-action-tool"),
        json!(false)
    );

    Ok(())
}

#[laravel::test]
async fn a_wrapper_action_says_whether_it_destroys_data(app: Application) -> laravel::Result<()> {
    common::admin("Taylor").await?;

    let operations = mcp(&app)
        .message(call("get-repository-operations", json!({ "repository": "posts" })))
        .await
        .assert_ok()
        .json();
    let actions = &operations["result"]["structuredContent"]["actions"];
    assert_eq!(destructive(actions, "archive-posts-action"), json!(true));
    assert_eq!(destructive(actions, "publish-posts-action"), json!(false));

    let details = mcp(&app)
        .message(call(
            "get-operation-details",
            json!({ "repository": "posts", "operation_type": "action", "operation_name": "archive-posts-action" }),
        ))
        .await
        .assert_ok()
        .json();
    assert_eq!(
        details["result"]["structuredContent"]["annotations"]["destructiveHint"],
        json!(true)
    );

    Ok(())
}
