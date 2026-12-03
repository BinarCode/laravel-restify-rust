use std::future::Future;

use laravel::db::Builder;
use laravel::http::MiddlewareGroup;
use laravel::model::{Column, CreateBuilder, Fill, Model, UpdateBuilder};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::ValidatesRequest;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::actions::Custom;
use crate::field::{Field, Scope, View};
use crate::related::Related;
use crate::schema::Schema;

/// What a request wants to do with a repository. [`Repository::authorize`] decides each one.
///
/// Later versions add variants, so end a `match` on it with `_ => Err(laravel::abort(403))`:
/// what a repository doesn't name stays refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    /// Use the repository at all. Every request is checked for it first, without a model. It is
    /// Restify for PHP's `allowRestify` policy method.
    AllowRestify,
    /// List the models.
    Index,
    /// Show one model.
    Show,
    /// Create a model.
    Store,
    /// Change a model.
    Update,
    /// Delete a model.
    Delete,
    /// Create many models in one request. Checked once, without a model.
    StoreBulk,
    /// Change a model as one of many in one request.
    UpdateBulk,
    /// Delete a model as one of many in one request.
    DeleteBulk,
    /// Attach models of the named relationship to a model: `POST /teams/1/attach/users`. Asked
    /// once for each model; `restify::relating` gives it.
    Attach(&'static str),
    /// Detach models of the named relationship from a model: `POST /teams/1/detach/users`. Asked
    /// once for each model; `restify::relating` gives it.
    Detach(&'static str),
    /// Replace the models of the named relationship of a model: `POST /teams/1/sync/users`.
    /// Asked once; `restify::relating` gives all the models.
    Sync(&'static str),
}

/// An input struct that fills a model and stays readable afterwards, so that the
/// [`creating`](Repository::creating) and [`updating`](Repository::updating) hooks can read it.
///
/// Every `#[laravel::input(fills = Post)]` struct whose fields are `Clone` implements it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be the `Store` or `Update` input of a repository of `{M}`",
    label = "a reference to this struct can't fill a `{M}`",
    note = "declare the struct with `#[laravel::input(fills = {M})]`, and make the type of every field `Clone`"
)]
pub trait Fills<M: Model>: Send + Sync {
    /// Sets a clone of each field's value on the create.
    #[doc(hidden)]
    fn fill_create(&self, create: CreateBuilder<M>) -> CreateBuilder<M>;

    /// Sets a clone of each field's value on the update.
    #[doc(hidden)]
    fn fill_update<'a>(&self, update: UpdateBuilder<'a, M>) -> UpdateBuilder<'a, M>;
}

impl<M: Model, T: Send + Sync> Fills<M> for T
where
    for<'a> &'a T: Fill<M>,
{
    fn fill_create(&self, create: CreateBuilder<M>) -> CreateBuilder<M> {
        create.fill(self)
    }

    fn fill_update<'a>(&self, update: UpdateBuilder<'a, M>) -> UpdateBuilder<'a, M> {
        update.fill(self)
    }
}

/// The API of one model: what it shows, which columns clients may search, filter and sort by, what
/// input creates and updates it, and who may do what.
///
/// Everything has a default, and the defaults are closed: a repository shows no attribute until
/// [`fields`](Self::fields) lists it, and refuses every request until
/// [`authorize`](Self::authorize) allows it.
pub trait Repository: Send + Sync + 'static {
    /// The model the repository serves.
    type Model: Model + Serialize;

    /// The input that creates a model.
    type Store: DeserializeOwned + ValidatesRequest + Fills<Self::Model> + Schema;

    /// The input that updates a model.
    type Update: DeserializeOwned + ValidatesRequest + Fills<Self::Model> + Schema;

    // ------------------------------------------------------------------------------------------
    // Fields: what a resource shows.
    // ------------------------------------------------------------------------------------------

    /// The attributes a resource shows, in order, and the columns clients may search, filter and
    /// sort by. Nothing of the model is shown until a field lists it.
    ///
    /// ```ignore
    /// fn fields() -> Vec<Field<Post>> {
    ///     vec![
    ///         Field::new(Post::title).searchable().matchable().sortable(),
    ///         Field::new(Post::body).searchable().hide_from_index(),
    ///         Field::new(Post::votes).matchable().sortable(),
    ///         Field::new(Post::created_at),
    ///     ]
    /// }
    /// ```
    #[must_use]
    fn fields() -> Vec<Field<Self::Model>> {
        Vec::new()
    }

    /// The attributes one view shows. It defaults to [`fields`](Self::fields), and the fields'
    /// own `hide_from_index`, `hide_from_show` and `hide_from_mcp` are enough for most
    /// repositories. Override it only to define an attribute differently in one view.
    ///
    /// Searching, filtering and sorting always read [`fields`](Self::fields).
    #[must_use]
    fn fields_for(view: View) -> Vec<Field<Self::Model>> {
        let _ = view;

        Self::fields()
    }

    /// The name in the repository's URLs and tool names. Defaults to the model's table in
    /// kebab-case, such as `blog-posts` for `blog_posts`.
    #[must_use]
    fn uri_key() -> String {
        Self::Model::META.table.replace('_', "-")
    }

    /// The `type` of the repository's resources. Defaults to the model's table, such as
    /// `blog_posts`.
    #[must_use]
    fn resource_type() -> &'static str {
        Self::Model::META.table
    }

    // ------------------------------------------------------------------------------------------
    // Query: which rows a request reaches, and how a list pages.
    // ------------------------------------------------------------------------------------------

    /// The filters and sorts that aren't one column, such as `?published=true`.
    #[must_use]
    fn scopes() -> Vec<Scope<Self::Model>> {
        Vec::new()
    }

    /// How many models a page holds when the request doesn't say.
    const PER_PAGE: u64 = 15;

    /// Narrows every query the repository runs, such as to the logged-in user's own rows. `action`
    /// says what the query is for: [`Action::Index`] for the list, and the action of the request
    /// for the query that finds one model.
    ///
    /// ```ignore
    /// async fn query(query: Builder<Post>, request: &Request, _action: Action) -> laravel::Result<Builder<Post>> {
    ///     let user: User = request.user().await?.or_abort(401)?;
    ///
    ///     Ok(query.filter(Post::user_id.eq(user.id)))
    /// }
    /// ```
    fn query(
        query: Builder<Self::Model>,
        _request: &Request,
        _action: Action,
    ) -> impl Future<Output = laravel::Result<Builder<Self::Model>>> + Send {
        async { Ok(query) }
    }

    /// The column that holds when a model was soft-deleted, such as `Some(Post::deleted_at)`, for
    /// a PHP model that used `SoftDeletes`.
    ///
    /// With a column, every request leaves out the rows where it is set: the list, show, update,
    /// delete, actions and getters answer as if those rows didn't exist. A delete sets the column
    /// to now instead of removing the row. Relationships declared on other models don't pass
    /// through here: give them a `filter`, as `docs/soft-deletes.md` shows.
    #[must_use]
    fn soft_deletes() -> Option<Column<Self::Model, Option<Timestamp>>> {
        None
    }

    // ------------------------------------------------------------------------------------------
    // Relationships: what `?related=` may load.
    // ------------------------------------------------------------------------------------------

    /// The relationships clients may load, such as `?related=user,comments`. A name a client sends
    /// that isn't listed here is ignored.
    ///
    /// ```ignore
    /// fn related() -> Vec<Related<Post>> {
    ///     vec![
    ///         Related::through::<UserRepository>(Post::user, |post| &post.user),
    ///         Related::raw(Post::tags),
    ///     ]
    /// }
    /// ```
    #[must_use]
    fn related() -> Vec<Related<Self::Model>> {
        Vec::new()
    }

    /// How many models of this repository a list relationship loads for each record, when this
    /// repository serves it through `Related::through`. It applies when one record is shown on
    /// its own, and when `?relatablePerPage=` doesn't give a usable number.
    const RELATABLE_PER_PAGE: u64 = 15;

    // ------------------------------------------------------------------------------------------
    // Writes: the hooks around a create, an update and a delete.
    // ------------------------------------------------------------------------------------------

    /// Finishes a create after the input has filled it and before it runs, such as by setting the
    /// owner to the logged-in user. `input` is what the client sent.
    ///
    /// ```ignore
    /// async fn creating(create: CreateBuilder<Post>, _input: &NewPost, request: &Request) -> laravel::Result<CreateBuilder<Post>> {
    ///     let user: User = request.user().await?.or_abort(401)?;
    ///
    ///     Ok(create.set(Post::user_id, user.id))
    /// }
    /// ```
    fn creating(
        create: CreateBuilder<Self::Model>,
        _input: &Self::Store,
        _request: &Request,
    ) -> impl Future<Output = laravel::Result<CreateBuilder<Self::Model>>> + Send {
        async { Ok(create) }
    }

    /// Finishes an update after the input has filled it and before it runs. `input` is what the
    /// client sent.
    fn updating<'a>(
        update: UpdateBuilder<'a, Self::Model>,
        _input: &Self::Update,
        _request: &Request,
    ) -> impl Future<Output = laravel::Result<UpdateBuilder<'a, Self::Model>>> + Send {
        async { Ok(update) }
    }

    /// Runs after a model was created, such as to send a notification. An error is answered to
    /// the client, and the model stays created unless the request runs in a transaction.
    fn stored(_model: &Self::Model, _request: &Request) -> impl Future<Output = laravel::Result<()>> + Send {
        async { Ok(()) }
    }

    /// Runs after a model was updated.
    fn updated(_model: &Self::Model, _request: &Request) -> impl Future<Output = laravel::Result<()>> + Send {
        async { Ok(()) }
    }

    /// Runs after a model was deleted. `model` is the model as it was.
    fn deleted(_model: &Self::Model, _request: &Request) -> impl Future<Output = laravel::Result<()>> + Send {
        async { Ok(()) }
    }

    // ------------------------------------------------------------------------------------------
    // Authorization: who may do what.
    // ------------------------------------------------------------------------------------------

    /// Decides whether the request may perform `action`. `model` is the model the action is on,
    /// and `None` for [`Action::AllowRestify`], [`Action::Index`], [`Action::Store`] and
    /// [`Action::StoreBulk`].
    ///
    /// Return an error such as `laravel::abort(403)` to refuse. Every action is refused until the
    /// repository implements this method. [`Action::AllowRestify`] is asked first on every
    /// request, so a repository that serves anything allows it.
    ///
    /// ```ignore
    /// async fn authorize(action: Action, request: &Request, post: Option<&Post>) -> laravel::Result<()> {
    ///     match (action, post) {
    ///         (Action::AllowRestify | Action::Index | Action::Show, _) => Ok(()),
    ///         (Action::Update, Some(post)) => request.authorize(PostPolicy::update, post).await,
    ///         _ => Err(laravel::abort(403)),
    ///     }
    /// }
    /// ```
    fn authorize(
        _action: Action,
        _request: &Request,
        _model: Option<&Self::Model>,
    ) -> impl Future<Output = laravel::Result<()>> + Send {
        async { Err(laravel::abort(403)) }
    }

    // ------------------------------------------------------------------------------------------
    // Actions: the repository's own operations.
    // ------------------------------------------------------------------------------------------

    /// The repository's actions: operations that may write, such as publishing posts. Each is
    /// served at `POST /api/restify/posts/actions?action={key}` or
    /// `POST /api/restify/posts/{id}/actions?action={key}`, listed at `GET .../actions`, and
    /// served as an MCP tool. Defaults to none.
    #[must_use]
    fn actions() -> Vec<Custom<Self::Model>> {
        Vec::new()
    }

    /// The repository's getters: operations that only read, such as counting posts. Each is
    /// served at `GET /api/restify/posts/getters/{key}` or
    /// `GET /api/restify/posts/{id}/getters/{key}`, listed at `GET .../getters`, and served as a
    /// read-only MCP tool. Defaults to none.
    #[must_use]
    fn getters() -> Vec<Custom<Self::Model>> {
        Vec::new()
    }

    // ------------------------------------------------------------------------------------------
    // Bulk: many models in one request.
    // ------------------------------------------------------------------------------------------

    /// The most items one bulk request may hold. A request with more answers `422`.
    const MAX_BULK: usize = 100;

    // ------------------------------------------------------------------------------------------
    // Routing: where the repository is served.
    // ------------------------------------------------------------------------------------------

    /// A path to serve the repository under instead of the provider's prefix, inside the `api`
    /// group: `Some("/v1")` serves `/api/v1/articles`. It is Restify for PHP's
    /// `$prefix = 'api/v1'` without the `api`.
    ///
    /// The repository's paths under the provider's prefix, such as `/api/restify/articles`,
    /// answer `403` "Unauthorized to use the route /api/restify/articles. Check prefix." once
    /// `Action::AllowRestify` passes. The `Location` header of a create and `links.filters` still
    /// use the provider's prefix, as in PHP. Slashes around the prefix are ignored, and a prefix
    /// of only slashes counts as none. [`PUBLIC`](Self::PUBLIC) has no effect with a prefix.
    #[must_use]
    fn prefix() -> Option<&'static str> {
        None
    }

    /// Middleware that run before this repository's endpoints, after the provider's. It is
    /// Restify for PHP's `$middleware`. A middleware that refuses a request answers before
    /// validation and before the model is looked up.
    #[must_use]
    fn middleware() -> MiddlewareGroup {
        MiddlewareGroup::default()
    }

    /// Whether the list, the show and the getters skip the middleware added with
    /// `Restify::authenticate`, as Restify for PHP's `$public` routes skip `auth:sanctum`. The
    /// other endpoints still need a logged-in user.
    ///
    /// On these three routes no token is read, so even a client that sends one is a guest.
    /// `authorize` is asked about guests, for the `meta` flags too, so it must not fail when
    /// there is no user: check `request.authenticated()` before calling `request.user()`.
    const PUBLIC: bool = false;

    // ------------------------------------------------------------------------------------------
    // MCP: what the repository's tools expose.
    // ------------------------------------------------------------------------------------------

    /// Which operations AI agents may run through the MCP server. `None`, the default, keeps the
    /// repository out of the server: no tool, and the discovery tools don't list it. It is Restify
    /// for PHP's `HasMcpTools` trait with its `mcpAllows*` methods.
    ///
    /// [`McpTools::INDEX`] is what the PHP trait allows by default: the list only. Turn on more
    /// with its methods:
    ///
    /// ```ignore
    /// const MCP: Option<McpTools> = Some(McpTools::INDEX.show(true).store(true));
    /// ```
    ///
    /// The repository that [`Restify::profile`](crate::Restify::profile) names also gets the
    /// profile tool. A tool still asks [`authorize`](Self::authorize) and the fields' gates, as
    /// the endpoint does.
    const MCP: Option<McpTools> = None;
}

/// The operations a repository serves to AI agents through the MCP server: the value of
/// [`Repository::MCP`]. Each `true` field adds one tool, or one per action or getter.
///
/// Start from [`McpTools::INDEX`] or [`McpTools::ALL`] and change a switch with the method of the
/// same name, such as `McpTools::INDEX.show(true)`. New operations may get a switch in a later
/// release, so the struct can't be written as a literal outside this crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[allow(clippy::struct_excessive_bools)] // One switch per operation, as PHP's `mcpAllows*` methods.
pub struct McpTools {
    /// The list: `{uri_key}-index-tool`. PHP's `mcpAllowsIndex`.
    pub index: bool,
    /// One record: `{uri_key}-show-tool`. PHP's `mcpAllowsShow`.
    pub show: bool,
    /// Create: `{uri_key}-store-tool`. PHP's `mcpAllowsStore`.
    pub store: bool,
    /// Update: `{uri_key}-update-tool`. PHP's `mcpAllowsUpdate`.
    pub update: bool,
    /// Delete: `{uri_key}-delete-tool`. PHP's `mcpAllowsDelete`.
    pub delete: bool,
    /// Each action: `{uri_key}-{action}-action-tool`. PHP's `mcpAllowsActions`.
    pub actions: bool,
    /// Each getter: `{uri_key}-{getter}-getter-tool`. PHP's `mcpAllowsGetters`.
    pub getters: bool,
}

impl McpTools {
    /// The list only: what Restify for PHP's `HasMcpTools` allows until a method says otherwise.
    pub const INDEX: Self = Self {
        index: true,
        show: false,
        store: false,
        update: false,
        delete: false,
        actions: false,
        getters: false,
    };

    /// Every operation.
    pub const ALL: Self = Self {
        index: true,
        show: true,
        store: true,
        update: true,
        delete: true,
        actions: true,
        getters: true,
    };
}

/// Writes one `const fn` per switch, so each is set the same way and documented with its field.
macro_rules! switches {
    ($($switch:ident),* $(,)?) => {
        impl McpTools {
            $(
                #[doc = concat!("Sets the [`", stringify!($switch), "`](Self::", stringify!($switch), ") switch.")]
                #[must_use]
                pub const fn $switch(mut self, allowed: bool) -> Self {
                    self.$switch = allowed;
                    self
                }
            )*
        }
    };
}

switches!(index, show, store, update, delete, actions, getters);
