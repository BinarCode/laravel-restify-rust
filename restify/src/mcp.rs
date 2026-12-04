//! The MCP server: the repositories that opt in, as tools for AI agents, over Streamable HTTP.
//!
//! It answers what Restify for PHP's `RestifyServer` answers. In `wrapper` mode, the default, it
//! lists four tools that discover and run every repository's operations (`wrapper.rs`). In
//! `direct` mode it lists one tool per operation (`tools.rs`). Both modes list `global-search`
//! first (`tools/global_search.rs`).

use std::sync::Arc;

use laravel::auth::Authenticatable;
use laravel::axum::body::Body;
use laravel::axum::http::request::Parts;
use laravel::config::cors::Allowed;
use laravel::container::Registrar;
use laravel::context::Context;
use laravel::http::{HeaderValue, MiddlewareGroup};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonRpcError,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;

use self::tools::{Tool, global_search};
use crate::config::{McpMode, RestifyConfig};
use crate::provider::Restify;
use crate::registry::Registry;
use crate::repository::Repository;

mod tools;
mod wrapper;

/// What the provider keeps for the MCP server: where it's served, and every repository's tools.
pub(crate) struct Config {
    path: Option<String>,
    tools: Vec<Arc<Tool>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            path: Some("/mcp/restify".to_owned()),
            tools: Vec::new(),
        }
    }
}

impl Config {
    /// The path of the server, or `None` when it's turned off.
    pub(crate) fn path(&self) -> Option<String> {
        self.path.clone()
    }

    /// Adds a repository's tools, and returns their names.
    pub(crate) fn add<R: Repository>(&mut self) -> Vec<String> {
        self.extend(tools::all::<R>())
    }

    /// Adds the profile tool of the repository that serves the logged-in user.
    pub(crate) fn add_profile<R: Repository>(&mut self)
    where
        R::Model: Authenticatable,
    {
        self.extend(tools::profile::<R>());
    }

    fn extend(&mut self, tools: Vec<Tool>) -> Vec<String> {
        let names = tools.iter().map(|tool| tool.name.clone()).collect();
        self.tools.extend(tools.into_iter().map(Arc::new));

        names
    }

    /// Serves the server at its path, behind the provider's middleware, unless it's turned off.
    pub(crate) fn register(&self, app: &mut Registrar, registry: &Registry, middleware: MiddlewareGroup) {
        let Some(path) = self.path.clone() else { return };
        let service = service(self.tools.clone().into(), registry.clone());

        app.routing().routes(move |route| {
            route
                .post(&path, move |request: Request| handle(service.clone(), request))
                .middleware(middleware);
        });
    }
}

impl Restify {
    /// Changes the path of the MCP server.
    #[must_use]
    pub fn mcp(mut self, path: impl Into<String>) -> Self {
        self.mcp.path = Some(path.into());
        self
    }

    /// Serves no MCP server, only the HTTP endpoints.
    #[must_use]
    pub fn without_mcp(mut self) -> Self {
        self.mcp.path = None;
        self
    }
}

/// The server's name in `initialize`, as Restify for PHP's `RestifyServer` names it.
const NAME: &str = "Laravel Restify";

/// What the server tells an agent when it connects: Restify for PHP's text.
const INSTRUCTIONS: &str = "Laravel Restify MCP server providing access to RESTful API resources, repository operations, field management, action execution, and filter/search capabilities. Restify helps build and interact with REST APIs efficiently.";

/// The MCP server, served by rmcp's Streamable HTTP transport: one JSON answer per request, with
/// no sessions.
pub(crate) type Service = StreamableHttpService<Server, NeverSessionManager>;

/// Returns the server of these tools, whose `global-search` tool searches the repositories of
/// `registry`.
pub(crate) fn service(tools: Arc<[Arc<Tool>]>, registry: Registry) -> Service {
    let server = Server {
        definitions: tools.iter().map(|tool| tool.definition()).collect(),
        wrapper: wrapper::definitions().into(),
        global_search: global_search::definition(&registry),
        registry: Arc::new(registry),
        tools,
    };
    // rmcp's `Host` allowlist guards a server on a developer's machine against DNS rebinding.
    // `allowed_origin` already does that for any host, so the allowlist would only refuse the
    // application's own domains.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts();

    StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(NeverSessionManager::default()),
        config,
    )
}

/// The request's application context. rmcp handles a message in a task of its own, so the
/// context travels in the request's extensions and the message is handled inside it again: with
/// the request's database connection, services and authenticated user.
#[derive(Clone)]
struct Scope(Context);

/// The tools, as rmcp's server handler.
#[derive(Clone)]
pub(crate) struct Server {
    /// Every repository's tools. `direct` mode lists them, and the wrapper tools run them.
    tools: Arc<[Arc<Tool>]>,
    /// What `tools/list` shows of each tool, in the order of `tools`. rmcp asks for one again on
    /// every call that names a tool in its headers, so it's built once rather than per request.
    definitions: Arc<[rmcp::model::Tool]>,
    /// The four tools of `wrapper` mode.
    wrapper: Arc<[rmcp::model::Tool]>,
    /// The `global-search` tool, which both modes list first, as PHP does.
    global_search: rmcp::model::Tool,
    /// The repositories of the provider that serves this server, which `global-search` searches.
    registry: Arc<Registry>,
}

impl Server {
    /// Returns the tools this request may use: those it sees, and in read-only mode only those
    /// that don't write. PHP builds its list of tools for each request the same way, so a tool
    /// left out answers as an unknown one.
    async fn served(&self, request: &Request) -> laravel::Result<Vec<&Arc<Tool>>> {
        let read_only = read_only();

        Ok(self
            .seen(request)
            .await?
            .into_iter()
            .filter(|tool| !(read_only && tool.operation.writes()))
            .collect())
    }

    /// Returns the tools whose `can_see` lets the request see them, read-only mode aside. The
    /// wrapper tools find an operation among these, so a write in read-only mode gets PHP's own
    /// refusal rather than "not found".
    async fn seen(&self, request: &Request) -> laravel::Result<Vec<&Arc<Tool>>> {
        let mut seen = Vec::new();
        for tool in self.tools.iter() {
            if tool.visible(request).await? {
                seen.push(tool);
            }
        }

        Ok(seen)
    }
}

impl ServerHandler for Server {
    /// Lists the same capabilities as PHP's server: tools, resources and prompts, none of whose
    /// lists change while the server runs. There are no resources or prompts, so `rmcp` answers
    /// their lists with empty ones. PHP's server has no prompts either, but lists one resource,
    /// `file://instructions/application-info.md`, a text about the application and its versions.
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build();
        if let Some(tools) = capabilities.tools.as_mut() {
            tools.list_changed = Some(false);
        }
        if let Some(resources) = capabilities.resources.as_mut() {
            resources.list_changed = Some(false);
        }
        if let Some(prompts) = capabilities.prompts.as_mut() {
            prompts.list_changed = Some(false);
        }

        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        mut context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let (request, scope) = request_of(&mut context)?;
        let listed: Vec<rmcp::model::Tool> = scope
            .scope(async {
                if mode() == McpMode::Wrapper {
                    return Ok(self.wrapper.to_vec());
                }
                let served = self.served(&request).await?;

                Ok(self
                    .definitions
                    .iter()
                    .zip(self.tools.iter())
                    .filter(|(_, tool)| served.iter().any(|served| Arc::ptr_eq(served, tool)))
                    .map(|(definition, _)| definition.clone())
                    .collect())
            })
            .await
            .map_err(protocol_error)?;
        let tools = std::iter::once(self.global_search.clone()).chain(listed).collect();

        Ok(ListToolsResult::with_all_items(tools))
    }

    fn get_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
        std::iter::once(&self.global_search)
            .chain(self.wrapper.iter())
            .chain(self.definitions.iter())
            .find(|tool| tool.name == name)
            .cloned()
    }

    async fn call_tool(
        &self,
        params: CallToolRequestParams,
        mut context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let (mut request, scope) = request_of(&mut context)?;
        let arguments = Value::Object(params.arguments.unwrap_or_default());

        let result = scope
            .scope(async {
                if params.name == global_search::NAME {
                    let result = global_search::call(&self.registry, &mut request, &arguments).await;
                    return Ok(Some(result.unwrap_or_else(|error| tool_result(Err(error)))));
                }
                if mode() == McpMode::Wrapper {
                    return Ok(wrapper::call(&params.name, self, &mut request, arguments).await);
                }
                let served = self.served(&request).await?;
                let Some(tool) = served.into_iter().find(|tool| tool.name == params.name) else {
                    return Ok(None);
                };

                Ok(Some(tool_result((tool.call)(&mut request, arguments).await)))
            })
            .await
            .map_err(protocol_error)?;

        match result {
            Some(result) => Ok(result.into()),
            None => Err(ErrorData::invalid_params(
                format!("Tool [{}] not found.", params.name),
                None,
            )),
        }
    }
}

/// The mode the application's settings ask for.
fn mode() -> McpMode {
    RestifyConfig::read(|config| config.mcp_mode)
}

/// Whether the application's settings turn on read-only mode.
fn read_only() -> bool {
    RestifyConfig::read(|config| config.mcp_read_only)
}

/// Returns the HTTP request a JSON-RPC message came in, and its application context. rmcp hands
/// over the request's parts, which hold what the middleware learned, such as the authenticated
/// user.
fn request_of(context: &mut RequestContext<RoleServer>) -> Result<(Request, Context), ErrorData> {
    let Some(mut parts) = context.extensions.remove::<Parts>() else {
        return Err(ErrorData::internal_error(
            "The MCP message came without its HTTP request.",
            None,
        ));
    };
    let Some(Scope(scope)) = parts.extensions.remove::<Scope>() else {
        return Err(ErrorData::internal_error(
            "The MCP message was handled outside the application.",
            None,
        ));
    };
    let request = Request::from_http(laravel::axum::http::Request::from_parts(parts, Body::empty()));

    Ok((request, scope))
}

/// Returns a tool's outcome as `direct` mode answers it, which is how Laravel's MCP server answers
/// an exception: a validation error as its messages, a refusal as its message, and anything else,
/// a missing model included, as an internal error. Each is a result the agent reads, not a
/// protocol error.
fn tool_result(outcome: laravel::Result<Value>) -> CallToolResult {
    match outcome {
        Ok(value) => CallToolResult::structured(value),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(message_of(&error))]),
    }
}

/// Returns what Laravel's MCP server tells the agent about an error: every validation message,
/// joined with spaces, the text of a refusal, or a fixed text for the rest. Their details stay
/// in the log.
fn message_of(error: &laravel::Error) -> String {
    if let Some(messages) = validation_messages(error) {
        return messages.join(" ");
    }

    match error.status() {
        StatusCode::UNAUTHORIZED => "Unauthenticated.".to_owned(),
        // A refusal keeps its own message, as PHP's `AuthorizationException` does.
        StatusCode::FORBIDDEN => error.to_string(),
        status => {
            if status.is_server_error() {
                tracing::error!(error = ?error, "a Restify MCP tool failed");
            }
            "An internal server error occurred.".to_owned()
        }
    }
}

/// Returns the messages of a validation error, in the order of its fields.
fn validation_messages(error: &laravel::Error) -> Option<Vec<String>> {
    let invalid = error.downcast_ref::<InvalidInput>()?;
    let errors = serde_json::to_value(invalid).ok()?;

    Some(
        errors
            .as_object()?
            .values()
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|message| message.as_str().map(str::to_owned))
            .collect(),
    )
}

/// An error that stops the server from answering at all, such as a failed database query while
/// listing the tools.
fn protocol_error(error: laravel::Error) -> ErrorData {
    ErrorData::internal_error(message_of(&error), None)
}

/// Refuses a browser page on another site, which could otherwise reach a local server through DNS
/// rebinding, as the MCP specification requires. Clients that aren't browsers send no `Origin`.
///
/// A page on another origin passes when the application's `cors` section lets it call the server:
/// a pattern of `paths` matches the server's path, and `origins` or `origin_patterns` name the
/// origin. `Allowed::Any`, the framework's default for `api/*`, names none, so a server under
/// `/api` isn't opened to every site by accident.
fn allowed_origin(request: &Request) -> bool {
    let Some(origin) = request.header("origin") else {
        return true;
    };
    if origin == request.origin() {
        return true;
    }
    let cors = &laravel::config().cors;
    let listed = match &cors.origins {
        Allowed::Only(origins) => origins.as_slice(),
        Allowed::Any => &[],
    };

    // A listed origin with a `*` is a wildcard, as the framework's CORS middleware reads it.
    let names = |allowed: &HeaderValue| match allowed.to_str() {
        Ok(allowed) if allowed.contains('*') => crate::model::origin_wildcard(allowed).matches(origin),
        _ => allowed == origin,
    };

    cors.paths.iter().any(|path| request.resembles(path))
        && (listed.iter().any(names) || cors.origin_patterns.iter().any(|pattern| pattern.matches(origin)))
}

/// Answers one MCP request, after the provider's middleware, in the request's own context.
pub(crate) async fn handle(service: Service, request: Request) -> laravel::Result<Response> {
    if !allowed_origin(&request) {
        let error = JsonRpcError::new(
            None,
            ErrorData::invalid_request("The request's origin isn't allowed.", None),
        );
        return Ok((StatusCode::FORBIDDEN, Json(error)).into_response());
    }
    let context = Context::current().or_abort(500)?;

    let mut request = request.into_http();
    request.extensions_mut().insert(Scope(context));

    Ok(Response::new(service.handle(request).await))
}
