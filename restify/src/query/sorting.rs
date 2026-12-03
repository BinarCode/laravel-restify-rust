//! `?sort=`: `votes` and `+votes` sort ascending, `-votes` descending, and several columns are
//! separated by commas. A name the repository doesn't declare is ignored.
//!
//! The order follows Restify for PHP's `RepositorySearchService`: without a sort the newest key
//! comes first, and after the requested sorts the key breaks ties in the direction of the last
//! one, so a page never repeats or skips a row. A grouped list gets no tiebreaker.
//!
//! A name with a dot, such as `user.attributes.name`, names a related model's column. Its first
//! part is made plural, as PHP's `SortableFilter::resolveFrontendColumn` does, so
//! `user.attributes.name` and `users.attributes.name` are the same sort.

use laravel::db::Builder;
use laravel::model::Model;
use laravel::str::Str;

use super::Params;
use crate::definition::Definition;
use crate::field::{Field, ScopeKind};
use crate::repository::Repository;

/// Sorts by what the request names. The columns of the `hidden` fields, those whose `can_see`
/// refuses the request, are ignored, as a name the repository doesn't declare is.
pub(super) fn apply<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    hidden: &[&str],
    grouped: bool,
    mut query: Builder<R::Model>,
) -> Builder<R::Model> {
    let key = R::Model::META.key;

    let mut last_descending = None;
    let mut by_key = false;

    for sort in params.get("sort").into_iter().flat_map(|value| value.split(',')) {
        let (descending, name) = match sort.strip_prefix('-') {
            Some(name) => (true, name),
            None => (false, sort.strip_prefix('+').unwrap_or(sort)),
        };
        let name = &match name.split_once('.') {
            Some((relation, column)) => format!("{}.{column}", relation.plural()),
            None => name.to_owned(),
        };

        let scope = definition.scopes.iter().find_map(|scope| match &scope.kind {
            ScopeKind::Sort(apply) if scope.name == *name => Some(apply),
            _ => None,
        });
        let column = definition
            .fields
            .iter()
            .filter(|field| !hidden.contains(&field.name))
            .filter_map(Field::sorting)
            .find(|column| column.name == *name);

        query = match (scope, column) {
            (Some(apply), _) => apply(query, descending),
            (None, Some(column)) => {
                by_key |= column.name == key.name();
                query.order_by((column.order)(descending))
            }
            // A repository that declares no sort may still be sorted by its key, under its
            // qualified name only.
            (None, None) if definition.names.default_sort.as_ref() == Some(name) => {
                by_key = true;
                query.order_by(if descending { key.desc() } else { key.asc() })
            }
            (None, None) => continue,
        };
        last_descending = Some(descending);
    }

    match last_descending {
        None => query.order_by(key.desc()),
        Some(_) if by_key || grouped => query,
        Some(true) => query.order_by(key.desc()),
        Some(false) => query.order_by(key.asc()),
    }
}
