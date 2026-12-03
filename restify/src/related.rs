//! The relationships a client may load with `?related=`, and those one request loads.
//!
//! [`plan`] is the one entry point: it reads the request, and the [`Plan`] it returns loads the
//! relationships and renders them. A relationship is either [`Related::raw`], shown as the related
//! model's own JSON, or [`Related::through`], shown through the related model's repository: its
//! fields, its policy and its own relationships. [`Related::many`] is `through` for a many-to-many
//! relationship that clients may also attach, detach and sync. These are Restify for PHP's string
//! entries in `related()` and its `BelongsTo`, `HasOne`, `HasMany`, `BelongsToMany` and
//! `MorphToMany` fields. A relationship shown through a repository also has nested routes, such as
//! `/posts/1/comments` (see `nested`).

mod loaded;
mod many;
mod nested;
mod order;
mod path;
mod raw;
#[cfg(feature = "openapi")]
mod schema;
mod through;

use laravel::db::Builder;
use laravel::model::{IntoEager, Model, Relation};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value};

pub use self::loaded::Loaded;
pub(crate) use self::many::{Ask, Change, Writes};
pub use self::many::{ManyRelation, Pivot, relating};
pub(crate) use self::nested::{Answer, Nested, Op, create, via};
#[cfg(feature = "openapi")]
pub(crate) use self::schema::schema;
use crate::definition::Definition;
use crate::field::{BoxFuture, Gate, IntoGate, View, ask};
use crate::query::Params;
use crate::repository::Repository;

/// The query string parameter, and the MCP argument, that names the relationships to load.
pub(crate) const PARAMETER: &str = "related";

/// A relationship of the model that clients may load with `?related=`, such as `Post::user`.
///
/// List them in [`Repository::related`](crate::Repository::related). Clients name a relationship
/// by its field, such as `?related=user,comments`:
///
/// ```ignore
/// fn related() -> Vec<Related<Post>> {
///     vec![
///         Related::through::<UserRepository>(Post::user, |post| &post.user),
///         Related::through::<CommentRepository>(Post::comments, |post| &post.comments),
///         Related::raw(Post::tags),
///     ]
/// }
/// ```
pub struct Related<M> {
    pub(crate) name: &'static str,
    can_see: Option<Gate>,
    kind: Box<dyn Kind<M>>,
}

impl<M: Model + Serialize> Related<M> {
    /// Shows a relationship as the related model's own JSON: what its `Serialize` writes, as
    /// Restify for PHP shows a relationship named by a string in `related()`. A many-to-many
    /// relationship adds each model's `pivot`: the two keys of the join table and the columns of
    /// its join row.
    ///
    /// Nothing but the model's serde attributes decides what the JSON holds, so mark the fields
    /// clients must not see `#[serde(skip)]`. Prefer [`through`](Self::through), which shows the
    /// related repository's fields and asks its policy.
    ///
    /// Every kind of relationship works except `#[morph_to]`.
    ///
    /// # Panics
    ///
    /// Panics when the application starts if `relation` isn't a method that `#[model]` generated
    /// for a relationship field.
    #[track_caller]
    pub fn raw<R>(relation: R) -> Self
    where
        R: Relation<M> + IntoEager<M>,
    {
        Self::of(relation, raw::Raw::new(relation))
    }

    /// Shows a relationship through the repository `N` that serves the related model, as
    /// Restify for PHP's `BelongsTo`, `HasOne`, `HasMany` and `BelongsToMany` fields do. `loaded`
    /// returns the model's field of the relationship.
    ///
    /// ```ignore
    /// Related::through::<UserRepository>(Post::user, |post| &post.user)
    /// ```
    ///
    /// Each related model is a resource with `N`'s list fields. A request that `N`'s
    /// `Action::AllowRestify` refuses doesn't get the relationship. A related model that `N`
    /// refuses to show is left out of a list, and makes a relationship that holds one model
    /// answer `403`. The client may load `N`'s own relationships with a dot, such as
    /// `?related=comments.user`.
    ///
    /// # Panics
    ///
    /// Panics when the application starts if `relation` isn't a method that `#[model]` generated
    /// for a relationship field.
    #[track_caller]
    pub fn through<N: Repository>(
        relation: impl Relation<M, Related = N::Model>,
        loaded: fn(&M) -> &dyn Loaded<N::Model>,
    ) -> Self {
        Self::of(relation, through::Through::<M, N, _>::new(relation, loaded))
    }

    /// Lets only the requests that pass `gate` load the relationship. Other requests don't get it,
    /// as if they hadn't asked. It is Restify for PHP's `canSee` on a relationship field.
    #[must_use]
    pub fn can_see(mut self, gate: impl IntoGate) -> Self {
        self.can_see = Some(gate.into_gate());
        self
    }

    /// Shows a column of the join row on each related resource, under `pivots`, and lets an attach
    /// write it from the request, checked with the pivot's rules. It is Restify for PHP's
    /// `withPivot` on a `BelongsToMany` field.
    ///
    /// ```ignore
    /// Related::many::<UserRepository>(Team::users, |team| &team.users)
    ///     .pivot(Pivot::new(TeamUser::role).rules([Rule::required(), Rule::one_of(["owner", "member"])]))
    /// ```
    ///
    /// # Panics
    ///
    /// Panics when the application starts if the relationship wasn't declared with
    /// [`many`](Self::many), or the column isn't one of its join row's.
    #[must_use]
    #[track_caller]
    pub fn pivot(mut self, pivot: Pivot) -> Self {
        let column = pivot.name;
        assert!(
            self.kind.pivot(pivot),
            "The `{}` relationship can't show the pivot `{column}`. Declare it with `Related::many`, with the join row that has the column in the field's type, such as `BelongsToMany<User, TeamUser>`.",
            self.name,
        );
        self
    }

    /// Whether the request passes the relationship's [`can_see`](Self::can_see).
    pub(crate) async fn visible(&self, request: &Request) -> laravel::Result<bool> {
        ask(self.can_see.as_ref(), request, true).await
    }

    /// The relationship's nested routes, such as `/posts/1/comments`, when it has them.
    pub(crate) fn nested(&self) -> Option<&dyn Nested<M>> {
        self.kind.nested()
    }

    /// The relationship's attach, detach and sync, when it has them.
    pub(crate) fn writes(&self) -> Option<&dyn Writes<M>> {
        self.kind.writes()
    }

    #[track_caller]
    fn of(relation: impl Relation<M>, kind: impl Kind<M> + 'static) -> Self {
        Self {
            name: crate::model::relation_name(relation),
            can_see: None,
            kind: Box::new(kind),
        }
    }
}

/// What a kind of relationship does with the part of a request that names it.
trait Kind<M>: Send + Sync {
    /// Returns what loads and shows the relationship for this request, or `None` when the request
    /// may not load it. `at` is the relationship's path from the request's own repository, such as
    /// `posts.comments`.
    fn select<'a>(&'a self, path: &'a path::Path, at: String, context: Context<'a>) -> BoxFuture<'a, Selection<M>>;

    /// The nested routes of the relationship, for a kind that has them.
    fn nested(&self) -> Option<&dyn Nested<M>> {
        None
    }

    /// The attach, detach and sync of the relationship, for a kind that has them.
    fn writes(&self) -> Option<&dyn Writes<M>> {
        None
    }

    /// Adds a column of the join row. Returns `false` when the kind has no join row, or another.
    fn pivot(&mut self, _pivot: Pivot) -> bool {
        false
    }
}

type Selection<M> = laravel::Result<Option<Box<dyn Selected<M>>>>;

/// A relationship one request loads.
trait Selected<M>: Send + Sync {
    /// Adds the relationship to what a list's query loads.
    fn with(&self, query: Builder<M>) -> Builder<M>;

    /// Loads the relationship into models a query already returned.
    fn load<'a>(&'a self, models: &'a mut [M]) -> BoxFuture<'a, laravel::Result<()>>;

    /// Returns the relationship's JSON for one model.
    fn render<'a>(&'a self, model: &'a M, request: &'a Request) -> BoxFuture<'a, laravel::Result<Value>>;
}

/// What every relationship of one request shares.
#[derive(Clone, Copy)]
struct Context<'a> {
    params: &'a Params,
    request: &'a Request,
    /// The view of the request's own resources.
    view: View,
    /// `RELATABLE_PER_PAGE` of the repository whose relationships are being chosen. A
    /// many-to-many relationship shown on one record loads that many, because Restify for PHP's
    /// `BelongsToMany` field takes its parent's `$defaultRelatablePerPage`.
    per_page: u64,
}

/// The relationships one request loads, in the order the repository lists them.
pub(crate) struct Plan<M> {
    selected: Vec<(&'static str, Box<dyn Selected<M>>)>,
}

/// Reads which relationships the request names, and which of them it may load.
///
/// A name the repository doesn't list is ignored, as Restify for PHP ignores it. `?include=` is
/// read when `?related=` is absent.
///
/// # Errors
///
/// A `422` when the request names relationships too deep or too many (see `path::requested`).
pub(crate) async fn plan<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    request: &Request,
    view: View,
) -> laravel::Result<Plan<R::Model>> {
    let context = Context {
        params,
        request,
        view,
        per_page: R::RELATABLE_PER_PAGE,
    };

    select(definition, &path::requested(params)?, "", context).await
}

/// Picks, among the relationships `definition` lists, those `paths` name and the request may load.
async fn select<R: Repository>(
    definition: &Definition<R>,
    paths: &[path::Path],
    parent: &str,
    context: Context<'_>,
) -> laravel::Result<Plan<R::Model>> {
    let mut selected = Vec::new();
    let context = Context {
        per_page: R::RELATABLE_PER_PAGE,
        ..context
    };

    for related in &definition.related {
        let Some(path) = paths.iter().find(|path| path.name == related.name) else {
            continue;
        };
        if !related.visible(context.request).await? {
            continue;
        }
        let at = if parent.is_empty() {
            related.name.to_owned()
        } else {
            format!("{parent}.{}", related.name)
        };

        if let Some(chosen) = related.kind.select(path, at, context).await? {
            selected.push((related.name, chosen));
        }
    }

    Ok(Plan { selected })
}

impl<M: Model + Serialize> Plan<M> {
    /// The plan of an answer that shows no relationship, such as a create's.
    pub(crate) const fn none() -> Self {
        Self { selected: Vec::new() }
    }

    /// Returns the list's query with the relationships added to what it loads.
    pub(crate) fn eager(&self, mut query: Builder<M>) -> Builder<M> {
        for (_, selected) in &self.selected {
            query = selected.with(query);
        }

        query
    }

    /// Loads the relationships into a model a query already returned.
    pub(crate) async fn load(&self, model: &mut M) -> laravel::Result<()> {
        for (_, selected) in &self.selected {
            selected.load(std::slice::from_mut(model)).await?;
        }

        Ok(())
    }

    /// Returns the `relationships` of one resource, or `None` when the request loads none.
    pub(crate) async fn relationships(
        &self,
        model: &M,
        request: &Request,
    ) -> laravel::Result<Option<Map<String, Value>>> {
        if self.selected.is_empty() {
            return Ok(None);
        }
        let mut relationships = Map::new();

        for (name, selected) in &self.selected {
            relationships.insert((*name).to_owned(), selected.render(model, request).await?);
        }

        Ok(Some(relationships))
    }
}
