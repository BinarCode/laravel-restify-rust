//! `?group_by=`: groups the list by the columns the repository marks
//! [`groupable`](crate::Field::groupable), as Restify for PHP's `$groupBy` allows.

use laravel::db::Builder;

use super::Params;
use crate::definition::Definition;
use crate::field::Field;
use crate::repository::Repository;

/// Groups the query by the comma-separated columns of `?group_by=`, and says whether it did.
///
/// # Errors
///
/// Returns a `422` with Restify for PHP's text when a column isn't groupable. An empty
/// `?group_by=` names the column `""`, so it is refused too.
pub(super) fn apply<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    query: Builder<R::Model>,
) -> laravel::Result<(Builder<R::Model>, bool)> {
    if !params.has("group_by") {
        return Ok((query, false));
    }

    let allowed: Vec<_> = definition.fields.iter().filter_map(Field::grouping).collect();
    let mut columns = Vec::new();
    for name in params.get("group_by").unwrap_or_default().split(',') {
        let Some(column) = allowed.iter().find(|column| column.name == name) else {
            let names: Vec<&str> = allowed.iter().map(|column| column.name).collect();
            return Err(crate::error::not_groupable(name, &names));
        };
        columns.push(column.expr.clone());
    }

    Ok((query.group_by(columns), true))
}
