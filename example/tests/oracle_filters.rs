//! The oracle's phase 2 cassettes for the filters listing, advanced filters, the filters and sorts that aren't
//! columns, grouping and the global search: see `oracle/README.md`.

mod oracle;

use laravel::Application;

use crate::oracle::cassette;

cassette!(filters_listing);
cassette!(advanced_filters);
cassette!(global_search);

/// The steps whose answer the database decides. PHP recorded them on SQLite. On the other databases, PHP and this crate
/// answer alike, and differently from SQLite:
///
/// - Grouping posts by `user_id` while selecting every column is refused by PostgreSQL and by MySQL, whose default
///   `ONLY_FULL_GROUP_BY` mode Laravel's `strict` connections keep (a server error). SQLite takes the columns of one
///   row of each group.
/// - Sorting by `title` follows the column's collation. MySQL's and MariaDB's usual ones ignore case, so
///   `lowercase rust notes` comes among the titles that start with an `L`, where SQLite puts it after every capital.
const GROUP_REFUSED: [(&str, &str, &str); 2] = [
    (
        "group-by-declared-column",
        "/status",
        "PostgreSQL and MySQL refuse to select columns that are neither grouped nor aggregated",
    ),
    (
        "group-by-declared-column",
        "/body",
        "PostgreSQL and MySQL refuse to select columns that are neither grouped nor aggregated",
    ),
];
const TEXT_ORDER: [(&str, &str, &str); 2] = [
    (
        "custom-sort-then-column",
        "/body/data",
        "MySQL and MariaDB sort text without regard to case",
    ),
    (
        "group-by-with-sort",
        "/body/data",
        "MySQL and MariaDB sort text without regard to case",
    ),
];

#[laravel::test(app = oracle::app)]
async fn query_scopes(app: Application) -> laravel::Result<()> {
    let database = oracle::database();
    let not_yet: Vec<_> = match database.as_str() {
        "postgres" => GROUP_REFUSED.to_vec(),
        "mysql" => [GROUP_REFUSED, TEXT_ORDER].concat(),
        "mariadb" => TEXT_ORDER.to_vec(),
        _ => Vec::new(),
    };

    oracle::replay_except(&app, "query-scopes", &not_yet).await
}
