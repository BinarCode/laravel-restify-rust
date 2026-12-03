//! The MCP tools of a repository, named and described as Restify for PHP names and describes them.
//!
//! Each family of tools is one file with a `tools` function, and [`all`] lists them. To add a
//! family, add its file and one line to [`all`]. A tool is thin: it reads its arguments and calls
//! `ops`, where the behaviour is. The server decides which tools a request sees (`mcp.rs`), and
//! the wrapper tools run the same tools by their operation (`wrapper.rs`). Two tools belong to no
//! family of a repository: `profile`, which the provider adds for `Restify::profile`, and
//! `global_search`, which the server lists itself.

mod actions;
mod crud;
pub(crate) mod global_search;
mod profile;

use laravel::prelude::*;
use rmcp::model::ToolAnnotations;
use serde_json::{Map, Value, json};

/// Returns the profile tool of `R`, which runs `R`'s middleware first.
pub(crate) fn profile<R: Repository>() -> Vec<Tool>
where
    R::Model: laravel::auth::Authenticatable,
{
    profile::tools::<R>().into_iter().map(guarded::<R>).collect()
}
use crate::field::{BoxFuture, Gate, ask};
use crate::ops::{self, Input};
use crate::query::Params;
use crate::repository::Repository;
use crate::schema::into_object;

/// Returns every tool of a repository, in Restify for PHP's order: the list, show, store, update
/// and delete, then the actions and the getters. A repository without
/// [`Repository::MCP`](crate::Repository::MCP) has none.
pub(crate) fn all<R: Repository>() -> Vec<Tool> {
    let Some(allowed) = R::MCP else {
        return Vec::new();
    };

    [crud::tools::<R>(allowed), actions::tools::<R>(allowed)]
        .into_iter()
        .flatten()
        .map(guarded::<R>)
        .collect()
}

/// Makes the tool run `R`'s middleware first, as `R`'s own routes do, so a middleware that
/// refuses a request refuses the agent too.
fn guarded<R: Repository>(tool: Tool) -> Tool {
    let call = std::sync::Arc::new(tool.call);

    Tool {
        call: Box::new(move |request, arguments| {
            let call = std::sync::Arc::clone(&call);
            Box::pin(async move {
                ops::middleware::run::<R>(request).await?;
                call(request, arguments).await
            })
        }),
        ..tool
    }
}

type Call = Box<dyn for<'a> Fn(&'a mut Request, Value) -> BoxFuture<'a, laravel::Result<Value>> + Send + Sync>;

/// What a tool does, as Restify for PHP's `OperationTypeEnum` names it. The wrapper tools take the
/// name as `operation_type`, and it decides the tool's annotations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Index,
    Show,
    Store,
    Update,
    Delete,
    Profile,
    Action,
    Getter,
}

impl Operation {
    /// Every operation, for reading an `operation_type`.
    pub(crate) const ALL: [Self; 8] = [
        Self::Index,
        Self::Show,
        Self::Store,
        Self::Update,
        Self::Delete,
        Self::Profile,
        Self::Action,
        Self::Getter,
    ];

    /// The name an agent sends as `operation_type`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Show => "show",
            Self::Store => "store",
            Self::Update => "update",
            Self::Delete => "delete",
            Self::Profile => "profile",
            Self::Action => "action",
            Self::Getter => "getter",
        }
    }

    /// Whether the operation may write, so that read-only mode refuses it.
    pub(crate) fn writes(self) -> bool {
        matches!(self, Self::Store | Self::Update | Self::Delete | Self::Action)
    }

    /// Whether an agent names one operation of its kind with `operation_name`.
    pub(crate) fn is_custom(self) -> bool {
        matches!(self, Self::Action | Self::Getter)
    }

    /// The hints PHP gives each operation. A hint left out keeps the protocol's default.
    fn annotations(self, title: &str) -> ToolAnnotations {
        let hints = ToolAnnotations::with_title(title);

        match self {
            Self::Index | Self::Show | Self::Profile | Self::Getter => hints.read_only(true),
            Self::Update => hints.idempotent(true),
            Self::Delete => hints.destructive(true).idempotent(true),
            Self::Action => hints.open_world(true),
            Self::Store => hints,
        }
    }
}

/// One thing an agent can do with a repository.
pub(crate) struct Tool {
    /// The tool's name, such as `posts-index-tool`.
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) input_schema: Value,
    pub(crate) operation: Operation,
    /// The repository's `uri_key`.
    pub(crate) repository: String,
    /// The model's name, such as `Post`.
    pub(crate) model: &'static str,
    /// The key of an action or getter, which an agent sends as `operation_name`.
    pub(crate) key: Option<String>,
    /// Whether an action destroys data: its `CustomAction::DESTRUCTIVE`. Only an action's
    /// annotations read it; a delete is always destructive.
    pub(crate) destructive: bool,
    /// Whether a request sees the tool at all. `None` means every request does.
    pub(crate) visible: Option<Gate>,
    pub(crate) call: Call,
}

impl Tool {
    /// Returns the tool as `tools/list` describes it. The server builds it once, when it starts.
    pub(super) fn definition(&self) -> rmcp::model::Tool {
        let schema = into_object(self.input_schema.clone());

        rmcp::model::Tool::new(self.name.clone(), self.description.clone(), schema)
            .with_title(&self.title)
            .with_annotations(self.annotations(&self.title))
    }

    /// The tool's hints: those of its operation, and for an action whether it destroys data.
    ///
    /// Restify for PHP gives an action no `destructiveHint`, which the protocol reads as `true`,
    /// so every action looks destructive to an agent. Here an action says which it is, as
    /// `CustomAction::DESTRUCTIVE` promises.
    fn annotations(&self, title: &str) -> ToolAnnotations {
        let hints = self.operation.annotations(title);

        match self.operation {
            Operation::Action => hints.destructive(self.destructive),
            _ => hints,
        }
    }

    /// The hints as the wrapper tools show them. PHP writes an operation without hints as `[]`.
    pub(crate) fn hints(&self) -> Value {
        let mut hints = serde_json::to_value(self.annotations("")).unwrap_or_default();
        if let Some(hints) = hints.as_object_mut() {
            hints.remove("title");
        }

        match hints {
            Value::Object(hints) if hints.is_empty() => json!([]),
            hints => hints,
        }
    }

    /// Whether the request sees the tool, as PHP's `authorizedToSee` decides for an action or a
    /// getter.
    pub(crate) async fn visible(&self, request: &Request) -> laravel::Result<bool> {
        ask(self.visible.as_ref(), request, true).await
    }
}

/// Returns a tool's input schema: an object with these properties, and the required ones listed
/// when there are any, as PHP writes it.
fn object(properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }

    schema
}

/// Returns `{ "type": "string", "description": .. }`.
fn text(description: impl Into<String>) -> Value {
    json!({ "type": "string", "description": description.into() })
}

/// Returns the `id` an agent sent, as text. A missing one is an id no model has, so the tool
/// answers as for a missing model, as PHP's `findOrFail(null)` does.
fn id_of(arguments: &Value) -> String {
    ops::key(arguments.get("id")).unwrap_or_default()
}

/// Returns a tool's arguments as the parameters the HTTP endpoint takes in its query string.
fn params_of(arguments: &Value) -> Params {
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };

    arguments
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| match value {
            Value::Array(values) => (name.clone(), values.iter().map(text).collect::<Vec<_>>().join(",")),
            value => (name.clone(), text(value)),
        })
        .collect()
}

/// Makes the tool's arguments, without `id` and `include`, the request's input, and returns the
/// input to read them from. A tool then reads its input as the endpoint does: with the same
/// validation messages, and ignoring a key the input doesn't declare, as Restify for PHP does.
fn input(request: &mut Request, mut arguments: Value) -> Input {
    let fields = match arguments.as_object_mut() {
        Some(fields) => {
            fields.remove("id");
            fields.remove("include");
            std::mem::take(fields)
        }
        None => Map::new(),
    };
    let mut input = Input::Body;
    input.edit(request, move |sent| sent.clone_from(&fields));

    input
}
