//! The order a relationship's list of related models loads in.
//!
//! Eloquent sends no `ORDER BY` when it loads a relationship, so PHP shows the rows in the order
//! the database happens to read them. On SQLite and MySQL, that order is fixed by the indexes:
//!
//! - A `has_many` reads the related table by its foreign key's index, or whole, and both give the
//!   order of the related keys.
//! - A many-to-many reads the join table through the index that starts with the parent's column,
//!   when it has one, so the rows come in the order of that index's other columns. Without such an
//!   index, it reads the join table in the order of its key, which is the order the rows were
//!   attached in.
//!
//! The recordings show both: the oracle's `post_tag` has `unique(post_id, tag_id)`, so a post's
//! tags come by `tag_id`, and a join table with only an `id` gives its rows in the order they were
//! attached. PostgreSQL has no such order: without `ORDER BY` it returns rows as they sit on disk,
//! which changes after an update. So Restify sorts by those same columns on every database.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use laravel::db::{self, Builder};
use laravel::model::{Model, Relation};

/// The columns each join table sorts by, found once for each connection and table.
type Found = HashMap<(Option<&'static str>, &'static str, &'static str), Arc<[String]>>;

static FOUND: LazyLock<Mutex<Found>> = LazyLock::new(Mutex::default);

/// How a relationship's related models are sorted when they load.
#[derive(Clone, Default)]
pub(super) struct Order {
    /// The join table's columns, qualified, such as `post_tag.tag_id`. Empty means the related
    /// models' key.
    columns: Arc<[String]>,
}

impl Order {
    /// The order of `relation`'s models: by the join table's columns for a many-to-many, as the
    /// module's comment says, else by the related key.
    ///
    /// The first request that loads a many-to-many reads the join table's indexes, once.
    ///
    /// # Errors
    ///
    /// Fails when the join table's indexes can't be read.
    #[track_caller]
    pub(super) fn of<M: Model, R: Relation<M>>(relation: R) -> impl Future<Output = laravel::Result<Self>> + Send {
        let table = crate::model::join_table(relation);
        let connection = <R::Related as Model>::META.connection;

        async move {
            let Some(table) = table else {
                return Ok(Self::default());
            };

            Ok(Self {
                columns: join_order(connection, table.table, table.parent_column).await?,
            })
        }
    }

    /// Sorts `query`, the related models' query.
    pub(super) fn apply<N: Model>(&self, query: Builder<N>) -> Builder<N> {
        if self.columns.is_empty() {
            return query.order_by(N::META.key.asc());
        }

        self.columns
            .iter()
            .fold(query, |query, column| query.order_by(db::col(column.as_str()).asc()))
    }
}

/// The qualified columns a join table's rows for one parent come in, as SQLite and MySQL read
/// them: the rest of the index that starts with `parent_column` (the primary key first, then a
/// unique index, then any other), then the table's primary key. Empty when the table has neither,
/// which leaves the related key.
async fn join_order(
    connection: Option<&'static str>,
    table: &'static str,
    parent_column: &'static str,
) -> laravel::Result<Arc<[String]>> {
    let key = (connection, table, parent_column);
    if let Some(found) = found().get(&key) {
        return Ok(Arc::clone(found));
    }

    let connection = match connection {
        Some(name) => db::connection(name)?,
        None => db::default_connection()?,
    };
    let indexes = connection.schema().indexes(table).await?;
    let primary = indexes
        .iter()
        .find(|index| index.primary)
        .map(|index| index.columns.clone())
        .unwrap_or_default();
    let leading = indexes
        .iter()
        .filter(|index| index.columns.first().is_some_and(|column| column == parent_column))
        .min_by_key(|index| (!index.primary, !index.unique));

    let mut columns: Vec<String> = leading.map(|index| index.columns[1..].to_vec()).unwrap_or_default();
    for column in primary {
        if !columns.contains(&column) && column != parent_column {
            columns.push(column);
        }
    }
    let columns: Arc<[String]> = columns.into_iter().map(|column| format!("{table}.{column}")).collect();

    found().insert(key, Arc::clone(&columns));

    Ok(columns)
}

/// The cache, even after a panic elsewhere poisoned its lock: it only ever holds finished
/// entries.
fn found() -> std::sync::MutexGuard<'static, Found> {
    FOUND.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
