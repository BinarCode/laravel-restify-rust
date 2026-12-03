//! The filters: `?votes=10`, `?filter[votes]=10`, and their negations `?-votes=10` and
//! `?filter[-votes]=10`. Each kind compares as Restify for PHP's `MatchFilter::filter` does, and
//! a scope's filter does what the repository wrote.
//!
//! Only the names the repository declares are read, so any other parameter is ignored. Values are
//! bound with the column's own type, parsed by [`Property::parse`](crate::Property::parse), so
//! PostgreSQL compares them as it should. Only `null` checks and `like` use the bare column.

use laravel::db::{self, Builder, Condition, Expr, IntoExpr};
use laravel::model::Model;
use laravel::time::civil::{Date, DateTime, Time};
use laravel::time::tz::Offset;

use super::Params;
use super::params::php_int;
use crate::definition::Definition;
use crate::field::{MatchKind, ScopeKind};
use crate::repository::Repository;

/// A column clients may filter by: its parameter name, how it compares, the column, and how its
/// type reads a value.
struct Matched<'a> {
    name: &'a str,
    kind: MatchKind,
    expr: &'a Expr,
    parse: fn(&str) -> Option<Expr>,
}

/// Applies the filters the request sends. The columns of the `hidden` fields, those whose
/// `can_see` refuses the request, are ignored, as a name the repository doesn't declare is.
pub(super) fn apply<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    hidden: &[&str],
    mut query: Builder<R::Model>,
) -> Builder<R::Model> {
    let mut scoped = Vec::new();
    for scope in &definition.scopes {
        if let ScopeKind::Match(apply) = &scope.kind {
            scoped.push(scope.name);
            if let Some((value, negated)) = requested(params, scope.name) {
                query = apply(query, value, negated);
            }
        }
    }

    let declares_none = scoped.is_empty() && !definition.fields.iter().any(|field| field.matching().is_some());
    let mut columns: Vec<Matched<'_>> = definition
        .fields
        .iter()
        .filter(|field| !hidden.contains(&field.name))
        .filter_map(|field| field.matching())
        .filter(|(_, column)| !scoped.contains(&column.name))
        .map(|(kind, column)| Matched {
            name: column.name,
            kind,
            expr: &column.expr,
            parse: column.parse,
        })
        .collect();

    // A repository that declares no filter may still be filtered by its key, compared as text:
    // Restify for PHP's default `$match` is `[key => 'string']`.
    let key = R::Model::META.key.expr();
    if declares_none {
        columns.push(Matched {
            name: R::Model::META.key.name(),
            kind: MatchKind::Text,
            expr: &key,
            parse: parse_key::<R::Model>,
        });
    }

    for column in columns {
        if let Some((value, negated)) = requested(params, column.name) {
            query = query.filter(condition(&column, value, negated));
        }
    }

    query
}

/// Returns the value the request filters `name` by, and whether it negates the filter. A negated
/// filter wins, as in PHP.
fn requested<'p>(params: &'p Params, name: &str) -> Option<(&'p str, bool)> {
    let negated = format!("-{name}");
    let sent = |name: &str| params.get(name).or_else(|| params.get(&format!("filter[{name}]")));

    sent(&negated)
        .map(|value| (value, true))
        .or_else(|| sent(name).map(|value| (value, false)))
}

/// Returns the condition of one filter.
///
/// A value that isn't of the column's type can't equal any row, so the filter keeps no row, and
/// its negation keeps every row with a value: SQL's `!=` never keeps `NULL`, in PHP either.
fn condition(column: &Matched<'_>, value: &str, negated: bool) -> Condition {
    let expr = || column.expr.clone();

    if value == "null" {
        return if negated {
            expr().is_not_null()
        } else {
            expr().is_null()
        };
    }

    let matched = match column.kind {
        MatchKind::Text => (column.parse)(value).map(|value| expr().eq(value)),
        MatchKind::Integer => (column.parse)(&php_int(value).to_string()).map(|value| expr().eq(value)),
        // `false` also keeps the rows without a value, and its negation is `= true`.
        MatchKind::Bool if matches!(value, "false" | "0") => Some(expr().eq(false) | expr().is_null()),
        MatchKind::Bool => Some(expr().eq(true)),
        MatchKind::Datetime if value.contains(',') => range(value, |bound| datetime(column, bound), expr()),
        MatchKind::Datetime => value.parse::<Date>().ok().map(|date| expr().date().eq(date)),
        MatchKind::Between => range(value, column.parse, expr()),
        MatchKind::Array => {
            let values: Vec<Expr> = value.split(',').filter_map(column.parse).collect();
            (!values.is_empty()).then(|| expr().is_in(values))
        }
    };

    match (matched, negated) {
        (Some(matched), false) => matched,
        (Some(matched), true) => !matched,
        (None, false) => db::any(Vec::<Condition>::new()),
        (None, true) => expr().is_not_null(),
    }
}

/// `between` the first two of the comma-separated values, as Laravel's `whereBetween` takes them.
fn range(value: &str, parse: impl Fn(&str) -> Option<Expr>, expr: Expr) -> Option<Condition> {
    let mut bounds = value.split(',').map(parse);
    let (Some(Some(low)), Some(Some(high))) = (bounds.next(), bounds.next()) else {
        return None;
    };

    Some(expr.between(low, high))
}

/// Reads a bound of a date range: as the column's type reads it, or else as a date, or a date
/// and time, in UTC, such as `2026-01-06`, which is the start of that day.
fn datetime(column: &Matched<'_>, text: &str) -> Option<Expr> {
    (column.parse)(text).or_else(|| {
        let civil = text
            .parse::<DateTime>()
            .or_else(|_| text.parse::<Date>().map(|date| date.to_datetime(Time::midnight())))
            .ok()?;

        Offset::UTC.to_timestamp(civil).ok().map(IntoExpr::into_expr)
    })
}

/// Reads a key from a filter's text, as a key in a URL is read.
fn parse_key<M: Model>(text: &str) -> Option<Expr> {
    crate::ops::parse_key::<M>(text).map(IntoExpr::into_expr)
}
