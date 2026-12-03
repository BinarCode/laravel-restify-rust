//! The list's query: what `?search=`, the filters, `?filters=`, `?group_by=`, `?sort=`, `?page=`
//! and `?perPage=` ask for.
//!
//! [`plan`] is the one entry point. `ops::index` calls it with the repository's query, and each
//! parameter family lives in its own file. Each reads its parameters as Restify for PHP does, and
//! a parameter nothing reads is ignored, never refused. Two endpoints describe and reuse the
//! list: [`listing`] answers `GET /{repository}/filters`, and [`global`] answers `GET /search`.

mod advanced;
mod global;
mod group;
mod listing;
mod matching;
mod pagination;
mod params;
#[cfg(feature = "openapi")]
mod schema;
mod search;
mod sorting;

use laravel::db::Builder;
use laravel::model::Model;
use laravel::prelude::*;

pub use self::advanced::Filter;
pub use self::global::GlobalSearch;
#[cfg(feature = "mcp")]
pub(crate) use self::global::searchable;
pub(crate) use self::global::{Searcher, search};
pub(crate) use self::listing::listing;
#[cfg(feature = "mcp")]
pub(crate) use self::listing::words;
pub(crate) use self::params::Params;
#[cfg(feature = "openapi")]
pub(crate) use self::schema::index_schema;
use crate::definition::Definition;
use crate::field::{Field, MatchKind, Scope, ScopeKind};
use crate::repository::Repository;

/// What a list request asks for: the narrowed and ordered query, and the page of it to return.
pub(crate) struct Plan<M> {
    pub(crate) query: Builder<M>,
    /// The page the request asked for, or `None` for the first.
    pub(crate) page: Option<u64>,
    pub(crate) per_page: u64,
}

/// Applies the request's parameters to the repository's query, in Restify for PHP's order:
/// search, filters, advanced filters, grouping, then sorting.
///
/// # Errors
///
/// Returns a `422` for an advanced filter's invalid value or a column `?group_by=` may not use,
/// and for `?filters=` that isn't a base64-encoded JSON list (PHP answers that one with a `500`, a
/// PHP bug).
pub(crate) async fn plan<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    request: &Request,
    query: Builder<R::Model>,
) -> laravel::Result<Plan<R::Model>> {
    let hidden = hidden(definition, request).await?;
    let query = search::apply(definition, params, &hidden, query);
    let query = matching::apply(definition, params, &hidden, query);
    let query = advanced::apply(definition, params, request, query).await?;
    let (query, grouped) = group::apply(definition, params, query)?;
    let query = sorting::apply(definition, params, &hidden, grouped, query);
    let (page, per_page) = pagination::of::<R>(params);

    Ok(Plan { query, page, per_page })
}

/// Returns the names of the fields whose `can_see` refuses the request. The list doesn't search,
/// filter or sort by their columns for this request: a client that may not see a column may not
/// learn its values by filtering on it either.
async fn hidden<R: Repository>(definition: &Definition<R>, request: &Request) -> laravel::Result<Vec<&'static str>> {
    let mut hidden = Vec::new();

    for field in &definition.fields {
        if let Some(gate) = &field.can_see
            && !gate(request).await?
        {
            hidden.push(field.name);
        }
    }

    Ok(hidden)
}

/// The names a list's parameters may use, from the repository's fields and scopes, built once
/// with the repository's [`Definition`]. Everything that describes or reads the list's
/// parameters reads them here, so they always agree.
pub(crate) struct Names {
    /// The columns `?search=` looks in.
    pub(crate) search: Vec<&'static str>,
    /// The columns and scopes clients may filter by, each with its column's match kind. A scope
    /// has none: it does what the repository wrote.
    pub(crate) matches: Vec<(&'static str, Option<MatchKind>)>,
    /// The columns and scopes clients may sort by.
    pub(crate) sort: Vec<&'static str>,
    /// The key under its table's name, such as `tags.id`, when the repository declares no sort:
    /// Restify for PHP's default `$sort`, which such a repository may still be sorted by.
    pub(crate) default_sort: Option<String>,
}

impl Names {
    pub(crate) fn of<M: Model>(fields: &[Field<M>], scopes: &[Scope<M>]) -> Self {
        let scopes = |kind: fn(&ScopeKind<M>) -> bool| {
            scopes
                .iter()
                .filter(move |scope| kind(&scope.kind))
                .map(|scope| scope.name)
        };
        let sort: Vec<&'static str> = fields
            .iter()
            .filter_map(Field::sorting)
            .map(|column| column.name)
            .chain(scopes(|kind| matches!(kind, ScopeKind::Sort(_))))
            .collect();

        Self {
            search: fields
                .iter()
                .filter_map(Field::search)
                .map(|column| column.name)
                .collect(),
            matches: fields
                .iter()
                .filter_map(Field::matching)
                .map(|(kind, column)| (column.name, Some(kind)))
                .chain(scopes(|kind| matches!(kind, ScopeKind::Match(_))).map(|name| (name, None)))
                .collect(),
            default_sort: sort
                .is_empty()
                .then(|| format!("{}.{}", M::META.table, M::META.key.name())),
            sort,
        }
    }
}
