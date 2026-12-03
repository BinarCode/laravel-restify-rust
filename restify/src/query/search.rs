//! `?search=`: the rows where any searchable column contains the term, as Restify for PHP's
//! `RepositorySearchService::prepareSearchFields` finds them.

use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{self, Builder, Condition, Driver, Expr};
use laravel::model::Model;

use super::Params;
use crate::config::RestifyConfig;
use crate::definition::Definition;
use crate::field::{ColumnQuery, Field, ScopeKind};
use crate::repository::Repository;

/// Keeps the rows where a searchable column is `like` `%term%`.
///
/// - The term isn't escaped, so `%` and `_` are wildcards, as in PHP: `?search=%` keeps every row.
/// - A column that isn't text, such as the key, is compared as text.
/// - When the key is searchable and the term is a key, such as `4`, the row with that key is also
///   kept.
/// - Each [`Scope::searching`](crate::Scope::searching) adds its condition, such as a subquery on
///   the author's name.
/// - A repository with no searchable field, and a term PHP treats as empty (`""` or `"0"`), leave
///   the list as it is.
///
/// Upper and lower case, as PHP's `search.case_sensitive` ([`RestifyConfig::search_case_sensitive`])
/// says:
///
/// - `true`, the default: the column is `like` the term. SQLite ignores the case of the letters A to
///   Z, PostgreSQL ignores case (`ilike`), and MySQL and MariaDB follow the column's collation: their
///   usual ones ignore case, and a `_bin` or `_cs` one doesn't.
/// - `false`: `upper(column)` is `like` the term in capitals, on every database and with any
///   collation. PHP capitalizes the term with `strtoupper`, so only the letters A to Z.
///
/// The columns of the `hidden` fields, those whose `can_see` refuses the request, aren't searched.
pub(super) fn apply<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    hidden: &[&str],
    query: Builder<R::Model>,
) -> Builder<R::Model> {
    let Some(term) = params.get("search").filter(|term| *term != "0") else {
        return query;
    };
    let columns = || {
        definition
            .fields
            .iter()
            .filter(|field| !hidden.contains(&field.name))
            .filter_map(Field::search)
    };
    let key = R::Model::META.key.name();
    let by_key = columns()
        .find(|column| column.name == key)
        .and_then(|column| (column.parse)(term).map(|value| column.expr.clone().eq(value)));
    let pattern = format!("%{term}%");
    let case_sensitive = RestifyConfig::read(|config| config.search_case_sensitive);
    let driver = driver::<R::Model>();
    let matches = |column: &ColumnQuery| -> Condition {
        if case_sensitive {
            column.expr.clone().like(pattern.as_str())
        } else {
            upper::<R::Model>(column.name, driver).like(pattern.to_ascii_uppercase())
        }
    };
    let scopes = definition.scopes.iter().filter_map(|scope| match &scope.kind {
        ScopeKind::Search(condition) => Some(condition(term)),
        _ => None,
    });
    let conditions: Vec<_> = by_key.into_iter().chain(columns().map(matches)).chain(scopes).collect();

    if conditions.is_empty() {
        return query;
    }

    query.filter(db::any(conditions))
}

/// The driver of the model's connection. SQLite's when the connection can't be found: the query
/// then fails with the reason when it runs.
fn driver<M: Model>() -> Driver {
    let connection = match M::META.connection {
        Some(name) => db::connection(name),
        None => db::default_connection(),
    };
    connection.map_or(Driver::Sqlite, |connection| connection.driver())
}

/// `upper(column)`, as PHP's `SearchableFilter` writes it: `upper("posts"."id"::text)` on PostgreSQL,
/// whose `upper` only takes text, and ``upper(`posts`.`title`)`` on MySQL and MariaDB.
fn upper<M: Model>(column: &str, driver: Driver) -> Expr {
    let (open, close) = match driver {
        Driver::MySql | Driver::MariaDb => ('`', '`'),
        _ => ('"', '"'),
    };
    let quote = |name: &str| {
        let escaped = name.replace(close, &format!("{close}{close}"));
        format!("{open}{escaped}{close}")
    };
    let qualified = format!("{}.{}", quote(M::META.table), quote(column));
    let sql = match driver {
        Driver::Postgres => format!("upper({qualified}::text)"),
        _ => format!("upper({qualified})"),
    };

    Expr::from(db::raw!(AssertSqlSafe(sql)))
}
