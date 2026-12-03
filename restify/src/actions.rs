//! Actions and getters: a repository's own operations beyond list, show, create, update and
//! delete, for the HTTP endpoints and the MCP tools alike.
//!
//! They follow Restify for PHP's contract. A client names an action with `?action=`, an index
//! action takes the ids it runs on as `repositories`, and each operation answers with whatever its
//! handler returns. [`perform`] runs one and [`listing`] lists them, for both transports.

mod listing;
mod perform;
mod reply;

use std::future::Future;

use laravel::db::Builder;
use laravel::model::Model;
use laravel::prelude::*;
use laravel::validation::ValidatesRequest;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(crate) use self::listing::listing;
pub(crate) use self::perform::perform;
pub use self::reply::Reply;
use crate::definition::Definition;
use crate::field::BoxFuture;
use crate::ops::Input;
use crate::repository::Repository;
use crate::schema::{ObjectSchema, Schema};

/// An operation of a repository beyond list, show, create, update and delete, such as publishing
/// posts or counting them. It is Restify for PHP's `Action` and `Getter`.
///
/// `M` is the repository's model. [`Target`](Self::Target) is what [`handle`](Self::handle) runs
/// on: `Builder<M>` for an action on the list or a standalone one, `M` for an action on one model.
/// List it in [`Repository::actions`] or [`Repository::getters`] with [`Custom::index`],
/// [`Custom::show`], [`Custom::index_and_show`] or [`Custom::standalone`].
///
/// ```ignore
/// /// Publishes the posts listed in `repositories`.
/// pub struct PublishPostsAction;
///
/// impl CustomAction<Post> for PublishPostsAction {
///     const NAME: &'static str = "Publish Posts Action";
///     type Target = Builder<Post>;
///     type Input = NoInput;
///
///     async fn can_run(request: &Request, post: Option<&Post>) -> laravel::Result<bool> {
///         Ok(post.is_some_and(|post| PostPolicy::update(&user, post)))
///     }
///
///     async fn handle(_input: NoInput, _request: &Request, posts: Builder<Post>) -> laravel::Result<Reply> {
///         let ids = posts.pluck(Post::id).await?;
///         update!(posts { published_at: laravel::now() }).await?;
///
///         Ok(Reply::data(json!({ "published": ids })))
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` isn't an action or getter of `{M}`",
    label = "`restify::CustomAction<{M}>` isn't implemented for this type",
    note = "write `impl CustomAction<Post> for {Self}`, where `Post` is the repository's model"
)]
pub trait CustomAction<M>: 'static {
    /// The name a listing shows, such as `Publish Posts Action`. Restify for PHP writes the class
    /// name in words.
    const NAME: &'static str;

    /// What the operation does, for a listing and for the AI agents that see it as a tool.
    const DESCRIPTION: &'static str = "";

    /// Whether the action destroys data, such as deleting posts. A listing shows it as
    /// `destructive`, and its MCP tool's `destructiveHint` is this value, `true` or `false`. It
    /// is Restify for PHP's `DestructiveAction`, whose tool has no such hint. A getter ignores it.
    const DESTRUCTIVE: bool = false;

    /// What [`handle`](Self::handle) gets: `Builder<M>` for [`Custom::index`],
    /// [`Custom::index_and_show`] and [`Custom::standalone`], or `M` for [`Custom::show`].
    type Target: Send + 'static;

    /// The input a client sends: a `#[laravel::input]` struct that derives `restify::Schema`, or
    /// [`NoInput`]. A getter always takes `NoInput`.
    type Input: DeserializeOwned + ValidatesRequest + Schema + Send + Sync;

    /// The name a client sends, such as `?action=publish-posts-action`. It defaults to
    /// [`NAME`](Self::NAME) in kebab-case. Override it to keep a shorter one, such as `stats`.
    #[must_use]
    fn uri_key() -> String {
        kebab(Self::NAME)
    }

    /// Whether the request sees the operation at all, such as only admins. A hidden operation is
    /// left out of the listings and answers `403`. Every request sees it by default.
    fn can_see(_request: &Request) -> impl Future<Output = laravel::Result<bool>> + Send {
        async { Ok(true) }
    }

    /// Whether the request may run the operation on `model`. An action on the list asks it for
    /// each model it runs on, an action on one model for that model, and a standalone action or a
    /// getter on the list with `None`. A `false` answers `403`, and nothing runs.
    ///
    /// Every request is refused until the operation implements this method.
    fn can_run(_request: &Request, _model: Option<&M>) -> impl Future<Output = laravel::Result<bool>> + Send {
        async { Ok(false) }
    }

    /// Runs the operation with the validated input, and returns the answer.
    fn handle(
        input: Self::Input,
        request: &Request,
        target: Self::Target,
    ) -> impl Future<Output = laravel::Result<Reply>> + Send;
}

/// The input of an action or getter that takes none. A client may send an empty body or no body.
#[laravel::input]
#[validate(anyone)]
pub struct NoInput {}

impl Schema for NoInput {
    fn schema() -> Value {
        ObjectSchema::new().finish()
    }
}

/// Where an operation is listed, and so which URLs run it: Restify for PHP's `showOnIndex`,
/// `showOnShow` and `standalone`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// On the list, such as `POST /posts/actions?action=..`. An action takes `repositories`.
    Index,
    /// On one model, such as `POST /posts/{id}/actions?action=..`.
    Show,
    /// On the list and on one model, where PHP offers an operation unless it says otherwise. On
    /// the list it works as `Index`. On one model it runs on the query narrowed to that model.
    IndexAndShow,
    /// On both, and an action takes no `repositories`.
    Standalone,
}

impl Place {
    /// Whether the operation is listed for a request on one model (`show`) or on the list.
    pub(crate) fn shown(self, show: bool) -> bool {
        match self {
            Self::Index => !show,
            Self::Show => show,
            Self::IndexAndShow | Self::Standalone => true,
        }
    }

    /// Whether an action here takes `repositories` when it runs on the list.
    pub(crate) fn selects(self) -> bool {
        matches!(self, Self::Index | Self::IndexAndShow)
    }
}

/// Runs an operation's [`CustomAction::handle`] on its target, after reading the input.
type Runner<T> = Box<dyn for<'a> Fn(&'a Request, T, Input) -> BoxFuture<'a, laravel::Result<Reply>> + Send + Sync>;

/// An operation's [`CustomAction::can_see`].
type CanSee = Box<dyn for<'a> Fn(&'a Request) -> BoxFuture<'a, laravel::Result<bool>> + Send + Sync>;

/// An operation's [`CustomAction::can_run`].
type CanRun<M> = Box<dyn for<'a> Fn(&'a Request, Option<&'a M>) -> BoxFuture<'a, laravel::Result<bool>> + Send + Sync>;

enum Run<M> {
    Model(Runner<M>),
    Query(Runner<Builder<M>>),
}

/// An action or getter as a repository lists it in [`Repository::actions`] or
/// [`Repository::getters`].
pub struct Custom<M> {
    pub(crate) name: &'static str,
    pub(crate) uri_key: String,
    pub(crate) description: &'static str,
    pub(crate) destructive: bool,
    pub(crate) place: Place,
    pub(crate) schema: fn() -> Value,
    pub(crate) payload: fn() -> Value,
    pub(crate) can_see: CanSee,
    can_run: CanRun<M>,
    run: Run<M>,
}

impl<M: Model + Send + Sync> Custom<M> {
    /// An operation on the list, such as `POST /posts/actions?action=publish-posts-action` with
    /// `{ "repositories": [1, 2] }`, or `GET /posts/getters/stats`. It is Restify for PHP's
    /// `onlyOnIndex()`.
    ///
    /// An action gets the repository's query narrowed to the `repositories` the client sent, and
    /// asks [`CustomAction::can_run`] about each of those models first. A getter gets the
    /// repository's query.
    #[must_use]
    pub fn index<A: CustomAction<M, Target = Builder<M>>>() -> Self {
        Self::query::<A>(Place::Index)
    }

    /// An operation on the list and on each model. This is where Restify for PHP offers an action
    /// or getter that calls none of `onlyOnIndex()`, `onlyOnShow()` and `standalone()`.
    ///
    /// On the list it works as [`Custom::index`]. On one model, such as
    /// `POST /posts/{id}/actions?action=complete-posts`, it asks [`CustomAction::can_run`] about
    /// that model, then `handle` gets the repository's query narrowed to it. So one `handle`
    /// serves both places, as PHP's does. Its MCP tool takes the list's `repositories`, as PHP's
    /// tool does.
    #[must_use]
    pub fn index_and_show<A: CustomAction<M, Target = Builder<M>>>() -> Self {
        Self::query::<A>(Place::IndexAndShow)
    }

    /// An operation on one model, such as `POST /posts/{id}/actions?action=publish-post-action`.
    /// It is Restify for PHP's `onlyOnShow()`.
    #[must_use]
    pub fn show<A: CustomAction<M, Target = M>>() -> Self {
        Self::of::<A>(
            Place::Show,
            Run::Model(Box::new(|request, model, input| {
                Box::pin(run::<M, A>(request, model, input))
            })),
        )
    }

    /// An action that runs on no model in particular, such as an export. It is listed both on the
    /// list and on one model, takes no `repositories`, and gets the repository's query. It is
    /// Restify for PHP's `standalone()`.
    #[must_use]
    pub fn standalone<A: CustomAction<M, Target = Builder<M>>>() -> Self {
        Self::query::<A>(Place::Standalone)
    }

    fn query<A: CustomAction<M, Target = Builder<M>>>(place: Place) -> Self {
        Self::of::<A>(
            place,
            Run::Query(Box::new(|request, query, input| {
                Box::pin(run::<M, A>(request, query, input))
            })),
        )
    }

    fn of<A: CustomAction<M>>(place: Place, run: Run<M>) -> Self {
        Self {
            name: A::NAME,
            uri_key: A::uri_key(),
            description: A::DESCRIPTION,
            destructive: A::DESTRUCTIVE,
            place,
            schema: A::Input::schema,
            payload: A::Input::payload,
            can_see: Box::new(|request| Box::pin(A::can_see(request))),
            can_run: Box::new(|request, model| Box::pin(A::can_run(request, model))),
            run,
        }
    }
}

async fn run<M, A: CustomAction<M>>(request: &Request, target: A::Target, input: Input) -> laravel::Result<Reply> {
    let input: A::Input = input.read(request).await?;

    A::handle(input, request, target).await
}

/// Whether an operation is an action, which may write, or a getter, which only reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Action,
    Getter,
}

impl Kind {
    /// The word in messages, paths and tool names.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::Getter => "getter",
        }
    }

    /// The repository's operations of this kind.
    pub(crate) fn list<R: Repository>(self, definition: &Definition<R>) -> &[Custom<R::Model>] {
        match self {
            Self::Action => &definition.actions,
            Self::Getter => &definition.getters,
        }
    }

    /// The request that runs an operation, under the prefix, such as
    /// `/posts/actions?action=publish-posts-action` or `/posts/{id}/getters/word-count`.
    pub(crate) fn path<M>(self, uri_key: &str, custom: &Custom<M>) -> String {
        let member = if custom.place == Place::Show { "/{id}" } else { "" };

        match self {
            Self::Action => format!("/{uri_key}{member}/actions?action={}", custom.uri_key),
            Self::Getter => format!("/{uri_key}{member}/getters/{}", custom.uri_key),
        }
    }

    /// Returns the JSON Schema of the body an operation takes on the list, or on one model when
    /// `show`: its input's, with a required `repositories` for an action on the list, for the
    /// OpenAPI document.
    #[cfg(feature = "openapi")]
    pub(crate) fn body_schema<M>(self, custom: &Custom<M>, show: bool) -> Value {
        let mut schema = (custom.schema)();
        if self == Self::Action && custom.place.selects() && !show {
            let repositories = serde_json::json!({
                "description": "The ids of the records to run the action on, or \"all\".",
                "anyOf": [
                    { "type": "array", "items": { "type": ["string", "integer"] }, "minItems": 1 },
                    { "const": "all" },
                ],
            });
            crate::describe::require(
                &mut schema,
                "repositories",
                repositories,
                crate::describe::Listed::First,
            );
        }

        schema
    }

    /// The name of an operation's MCP tool, such as `posts-publish-posts-action-action-tool`, as
    /// Restify for PHP names it.
    pub(crate) fn tool(self, uri_key: &str, operation: &str) -> String {
        format!("{uri_key}-{operation}-{}-tool", self.word())
    }
}

/// Writes a name in kebab-case, as PHP's `Str::slug` does for ASCII: `Publish Posts Action`
/// becomes `publish-posts-action`.
fn kebab(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

/// Returns what's wrong with a repository's actions and getters, for the application to refuse to
/// start with.
pub(crate) fn problems<R: Repository>(definition: &Definition<R>) -> Vec<String> {
    let uri_key = &definition.uri_key;
    let mut problems = Vec::new();

    for kind in [Kind::Action, Kind::Getter] {
        let operations = kind.list(definition);

        for (index, operation) in operations.iter().enumerate() {
            let key = &operation.uri_key;

            if *key != kebab(key) {
                problems.push(format!(
                    "The {uri_key} {} `{}` needs a kebab-case key, such as `publish-posts`, not `{key}`. Change its `CustomAction::uri_key`.",
                    kind.word(),
                    operation.name,
                ));
            }
            if operations[..index].iter().any(|other| other.uri_key == *key) {
                problems.push(format!(
                    "The {uri_key} repository has two {}s with the key `{key}`. Rename one of them, or override its `CustomAction::uri_key`.",
                    kind.word()
                ));
            }
            if kind == Kind::Getter
                && (operation.schema)()["properties"]
                    .as_object()
                    .is_some_and(|p| !p.is_empty())
            {
                problems.push(format!(
                    "The {uri_key} getter `{key}` takes input, but a getter only reads and takes none. Set its `type Input = restify::NoInput`, or list it in `Repository::actions`."
                ));
            }
        }
    }

    problems
}
