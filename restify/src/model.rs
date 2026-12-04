//! The only place that calls the framework's `#[doc(hidden)]` model functions.
//!
//! `#[model]` gives each model inherent `query` and `delete` methods, and code that only knows
//! `M: Model` can't call those. These are the functions the generated methods call, so they do
//! exactly what `Post::query()` and `post.delete()` do. If the framework renames them, this is the
//! one file to change.

use std::any::{Any, TypeId};
use std::sync::{Arc, Mutex};

use laravel::db::{Builder, Expr, Values};
use laravel::http::{MiddlewareGroup, Response};
use laravel::model::{AnyRelation, Column, Inverse, JoinItem, JoinValues, Model, Relation};
use laravel::prelude::*;
use tower::ServiceExt;

/// Returns a new query of `M`, as `M::query()` does.
pub(crate) fn query<M: Model>() -> Builder<M> {
    laravel::model::__query::<M>()
}

/// Tells a model which connection its row was read from, so that its writes go there too, as a
/// model query does for the models it returns.
///
/// The Sanctum guard reads a user and its token from one row, through its own
/// [`FromRow`](laravel::db::FromRow), whose hidden `__read_from` passes the connection on here.
#[cfg(feature = "sanctum")]
pub(crate) fn read_from<M: Model>(model: &mut M, connection: &std::sync::Arc<str>) {
    model.__read_from(connection);
}

/// Deletes a model and runs its hooks and events, as `model.delete()` does.
pub(crate) async fn delete<M: Model>(model: M) -> laravel::Result<()> {
    laravel::model::__delete(model).await
}

/// Returns the model's value of a column, as reading the field `post.title` does.
///
/// A [`Field`](crate::Field) holds only the column, such as `Post::title`, and the framework's
/// `Column::get` is hidden.
pub(crate) fn read<'a, M, T>(column: &Column<M, T>, model: &'a M) -> &'a T {
    column.get(model)
}

/// Returns the model's key as a resource's `id` shows it.
pub(crate) fn key<M: Model>(model: &M) -> String {
    read(&M::META.key, model).to_string()
}

/// Returns the field name of a relationship, such as `user` for `Post::user`.
///
/// The framework only exposes a relationship's name through its hidden definition, which names
/// it `Post::user`. It panics when `relation` isn't a method `#[model]` generated.
#[track_caller]
pub(crate) fn relation_name<M: Model, R: laravel::model::Relation<M>>(relation: R) -> &'static str {
    short_name(relation.__relation().name())
}

/// Returns the last segment of a Rust path, such as `TeamRepository` for
/// `app::models::TeamRepository`, or `user` for `Post::user`.
pub(crate) fn short_name(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// Returns a type's own name, without its module path, such as `TeamRepository`.
pub(crate) fn type_name<T: ?Sized>() -> &'static str {
    short_name(std::any::type_name::<T>())
}

/// Returns the join table's columns that hold the parent's key and the related model's key, for a
/// `#[belongs_to_many]` relationship, and `None` for another kind.
///
/// `Related::raw` writes them in each model's `pivot`, as Laravel does. The framework only exposes
/// the join table through the relationship's hidden definition.
#[track_caller]
pub(crate) fn join_columns<M: Model, R: laravel::model::Relation<M>>(
    relation: R,
) -> Option<(&'static str, &'static str)> {
    join_table(relation).map(|table| (table.parent_column, table.related_column))
}

/// Returns whether a relationship's field holds at most one model, as `#[belongs_to]` and
/// `#[has_one]` do. `relatablePerPage` limits only a relationship that holds a list, and the
/// framework only says which it is through the relationship's hidden definition.
#[track_caller]
pub(crate) fn holds_one<M: Model, R: laravel::model::Relation<M>>(relation: R) -> bool {
    relation.__relation().holds_one()
}

/// Returns the query of `parent`'s related rows, such as the comments of one post, as
/// `post.comments()` does. A create started from it with `Builder::create` puts the parent's key
/// (and morph type) on the new row.
///
/// The nested routes, such as `/posts/1/comments`, start every query from it. The framework only
/// reaches a relationship of a model it doesn't name through the relationship's hidden definition.
#[track_caller]
pub(crate) fn related_query<M: Model, R: Relation<M>>(relation: R, parent: &M) -> Builder<R::Related> {
    relation.__relation().query(parent)
}

/// Returns the column of the related model that holds the parent's key, such as `post_id` for
/// `Post::comments`, when the related model declares the `#[belongs_to]` back to the parent.
///
/// A create through the parent puts the parent's key into the input under this name, so the
/// input's own validation sees it, as Restify for PHP does. The framework only says which
/// `#[belongs_to]` a column belongs to through the hidden `Model::__inverse`.
#[track_caller]
pub(crate) fn foreign_key<M: Model, R: Relation<M>>(relation: R) -> Option<&'static str> {
    let Some(Inverse::BelongsTo(inverse)) = relation.__relation().inverse() else {
        return None;
    };

    <R::Related as Model>::META
        .columns
        .iter()
        .find(|column| {
            <R::Related as Model>::__inverse(TypeId::of::<M>(), column.name)
                .and_then(|found| found.downcast_ref::<&'static dyn AnyRelation<R::Related, M>>())
                .is_some_and(|found| found.name() == inverse.name())
        })
        .map(|column| column.name)
}

/// Returns whether a create may go through the relationship: whether it is a `#[has_one]`,
/// `#[has_many]`, `#[morph_one]` or `#[morph_many]` whose related model holds the parent back.
/// Only those put the parent's key on the new row.
#[track_caller]
pub(crate) fn creates_through<M: Model, R: Relation<M>>(relation: R) -> bool {
    relation.__relation().inverse().is_some()
}

/// The join table of a many-to-many relationship, as an attach answers its rows.
pub(crate) struct JoinTable {
    /// The join table's name.
    pub(crate) table: &'static str,
    /// The column that holds the parent's key.
    pub(crate) parent_column: &'static str,
    /// The column that holds the related model's key.
    pub(crate) related_column: &'static str,
    /// The type column and the parent's morph name, for a polymorphic relationship.
    pub(crate) morph: Option<(&'static str, &'static str)>,
}

/// Returns the join table of a `#[belongs_to_many]`, `#[morph_to_many]` or `#[morphed_by_many]`
/// relationship, and `None` for another kind.
#[track_caller]
pub(crate) fn join_table<M: Model, R: Relation<M>>(relation: R) -> Option<JoinTable> {
    relation.__relation().join_table().map(|table| JoinTable {
        table: table.table,
        parent_column: table.parent_column,
        related_column: table.related_column,
        morph: table.morph.as_ref().map(|morph| (morph.column, morph.name)),
    })
}

/// Returns the values of a join row, `J::Values`, from columns the code only knows by name, such
/// as the pivot fields of an attach.
///
/// A relationship with a join row takes `JoinValues<J>`, which only the hidden
/// `JoinValues::__with` builds from a column's name. One without a join row takes plain `Values`.
/// `J::Values` is always one of the two, so this builds both and keeps the one it is.
pub(crate) fn join_values<N, J: JoinItem<N>>(columns: &[(&'static str, Expr)]) -> laravel::Result<J::Values> {
    let typed = columns
        .iter()
        .fold(JoinValues::<J>::__new(), |values, (column, value)| {
            values.__with(column, value.clone())
        });
    let typed: Box<dyn Any> = Box::new(typed);
    if let Ok(values) = typed.downcast::<J::Values>() {
        return Ok(*values);
    }

    let plain = columns.iter().fold(Values::new(), |values, (column, value)| {
        values.set(column, value.clone())
    });
    let plain: Box<dyn Any> = Box::new(plain);

    plain
        .downcast::<J::Values>()
        .map(|values| *values)
        .map_err(|_| laravel::Error::msg("a join row's values are neither `JoinValues` nor `Values`"))
}

/// Passes `request` through `middleware`, as a route does before its handler, and returns the
/// request the last middleware passed on. Returns the answer of a middleware that answered
/// instead.
///
/// The framework runs a group of middleware only around a router, with the hidden
/// `MiddlewareGroup::apply_to_router`. So the group wraps a router whose only handler keeps the
/// request it gets.
pub(crate) async fn pass_through(middleware: &MiddlewareGroup, request: Request) -> Result<Request, Response> {
    let passed = Arc::new(Mutex::new(None));
    let keep = Arc::clone(&passed);
    let router = laravel::axum::Router::new().fallback(move |request: laravel::axum::extract::Request| {
        let keep = Arc::clone(&keep);
        async move {
            if let Ok(mut kept) = keep.lock() {
                *kept = Some(request);
            }
            StatusCode::NO_CONTENT
        }
    });
    let answer = middleware.apply_to_router(router).oneshot(request.into_http()).await;
    let passed = passed.lock().ok().and_then(|mut kept| kept.take());

    match (passed, answer) {
        (Some(request), _) => Ok(Request::from_http(request)),
        (None, Ok(answer)) => Err(Response::from_http(answer)),
        (None, Err(never)) => match never {},
    }
}

/// Takes the error a middleware returned out of its answer, such as
/// `Err(laravel::abort_with(423, ".."))`.
///
/// The framework carries such an error in the answer, with an empty body, until its error handler
/// renders it at the edge of the route. [`pass_through`] runs no route, so the error is still
/// there. Returning it lets it render as it does on the repository's own routes, message and all.
/// Its type, `PendingError`, is in the core's hidden `errors` module.
pub(crate) fn returned_error(answer: &mut laravel::axum::response::Response) -> Option<laravel::Error> {
    answer
        .extensions_mut()
        .remove::<laravel_core::errors::report::PendingError>()
        .map(|pending| pending.0)
}

/// Returns the pattern of an origin with a `*` in it from the `cors` section, such as
/// `https://*.example.com`, read as the framework's CORS middleware reads it. The framework hides
/// `OriginPattern::wildcard`, which builds it, and the MCP server's origin check accepts the same
/// origins as the middleware.
#[cfg(feature = "mcp")]
pub(crate) fn origin_wildcard(origin: &str) -> laravel::config::cors::OriginPattern {
    laravel::config::cors::OriginPattern::wildcard(origin)
}
