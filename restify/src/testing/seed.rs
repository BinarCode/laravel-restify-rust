//! The database of a recording: loading its seed, and checking the test's database against the
//! one it was recorded on.

use std::collections::BTreeMap;
use std::str::FromStr;

use laravel::db::{self, Driver, Values};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Cassette, RecordedDatabase};

/// The name of the tokens [`sanctum_tokens`] creates. PHP's recorder counts the rows of
/// `personal_access_tokens` after it has rolled back the token it recorded with, so the
/// comparison of the database leaves these out too.
const REPLAY_TOKEN: &str = "restify:replay";

/// Creates a Sanctum token for each user a cassette acts as ([`Cassette::token_users`]), keyed by the placeholder's
/// `<user>`, for [`Cassette::with_tokens`].
///
/// As `restify:record` does, a `<user>` with an `@` is found by its `email` column, and any other by its key. Each
/// token is a new row of `personal_access_tokens`, written by the application's [`Sanctum`](crate::auth::Sanctum)
/// guard, so a test's transaction removes it.
///
/// # Errors
///
/// Returns an error when the application has no `Sanctum<U>` provider, when a user doesn't exist, or when a token
/// can't be written.
#[cfg(feature = "sanctum")]
pub async fn sanctum_tokens<U>(cassette: &Cassette) -> laravel::Result<BTreeMap<String, String>>
where
    U: laravel::model::Model + laravel::auth::Authenticatable,
{
    let sanctum = laravel::resolve::<crate::auth::Sanctum<U>>().await?;
    let mut tokens = BTreeMap::new();

    for user in cassette.token_users() {
        let by_email = user.contains('@');
        let column = if by_email { "email" } else { U::META.key.name() };
        let query = crate::model::query::<U>();
        let query = match user.parse::<i64>() {
            Ok(key) if !by_email => query.filter(db::col(column).eq(key)),
            _ => query.filter(db::col(column).eq(user.clone())),
        };
        let Some(found) = query.first().await? else {
            return Err(laravel::Error::msg(format!(
                "The cassette `{}` acts as the user `{user}`, and the database has no {} with that {column}. Point \
                 the tests at a copy of the database the cassette was recorded on.",
                cassette.scenario,
                U::META.name
            )));
        };
        let token = sanctum.create_token(&found, REPLAY_TOKEN, &["*"], None).await?;
        tokens.insert(user, token);
    }

    Ok(tokens)
}

/// How the test's database differs from the one the cassette was recorded on, one line per difference.
///
/// A difference is only a warning: the answers may still match. When a step fails, these lines often say why, such
/// as a table with other rows than the copy the cassette was recorded on.
pub(super) async fn compare_database(recorded: &RecordedDatabase) -> Vec<String> {
    let mut warnings = Vec::new();
    let Ok(connection) = db::default_connection() else {
        return vec!["there is no database connection to compare with the recorded one.".to_owned()];
    };

    let driver = match connection.driver() {
        Driver::Postgres => "pgsql",
        Driver::MySql => "mysql",
        Driver::MariaDb => "mariadb",
        Driver::Sqlite => "sqlite",
    };
    if recorded.driver != driver {
        warnings.push(format!(
            "it was recorded on `{}` and replays on `{driver}`. Some values may answer differently, such as \
             booleans as `0` and `1`.",
            recorded.driver
        ));
    }

    for (table, expected) in &recorded.tables {
        let mut actual: Vec<String> = match connection.schema().columns(table.clone()).await {
            Ok(columns) => columns.into_iter().map(|column| column.name).collect(),
            Err(error) => {
                warnings.push(format!("the table `{table}` can't be read: {error}."));
                continue;
            }
        };
        actual.sort();
        if actual.is_empty() {
            warnings.push(format!("the table `{table}` doesn't exist. Add it in a migration."));
            continue;
        }
        if actual != expected.columns {
            warnings.push(format!(
                "the table `{table}` has the columns {actual:?}, and PHP's had {:?}.",
                expected.columns
            ));
        }
        // The tokens the replay made for itself weren't in the database PHP recorded on.
        let rows = if table == "personal_access_tokens" && actual.iter().any(|column| column == "name") {
            db::table(table.as_str())
                .filter(db::col("name").ne(REPLAY_TOKEN))
                .count()
                .await
        } else {
            db::table(table.as_str()).count().await
        };
        match rows {
            Ok(rows) if rows != expected.rows => warnings.push(format!(
                "the table `{table}` has {rows} rows, and PHP's had {}. Replay on a copy of the database the \
                 cassette was recorded on.",
                expected.rows
            )),
            Ok(_) => {}
            Err(error) => warnings.push(format!("the rows of `{table}` can't be counted: {error}.")),
        }
    }

    warnings
}

/// Inserts a seed's rows, in order, into the database the test uses.
///
/// A seed is a JSON list of `{"table": "users", "rows": [{"id": 1, "name": "Ada", ..}]}` with explicit keys, so both
/// PHP and Rust start from the same rows. Each value is written with its column's type, read from the database's
/// schema: a timestamp such as `"2026-01-02 09:00:00"` is UTC, a boolean may be `true` or `1`, and a decimal may be a
/// number or a string. In a test, the rows are written inside the test's transaction and disappear with it.
///
/// The next row a test creates gets the key PHP gave it, as if the database were new:
///
/// - On PostgreSQL, each table's `id` sequence continues after the largest seeded key.
/// - On MySQL and MariaDB, a rollback doesn't undo an id counter, so a row an earlier test created in the same test
///   database still counts. Before the rows go in, every table's counter starts again at 1, through a connection of
///   its own: `ALTER TABLE` commits, and the test's transaction must not. The rows then move it past the largest
///   seeded key.
///
/// # Errors
///
/// Returns an error when the seed is not valid JSON of that shape, a column does not exist, a value does not fit its
/// column's type, or the database refuses a row.
pub async fn seed(json: &str) -> laravel::Result<()> {
    #[derive(Deserialize)]
    struct Table {
        table: String,
        rows: Vec<Map<String, Value>>,
    }

    let tables: Vec<Table> = serde_json::from_str(json)
        .map_err(|error| laravel::Error::msg(format!("The seed is not a list of {{table, rows}}: {error}.")))?;
    let connection = db::default_connection()?;
    if matches!(connection.driver(), Driver::MySql | Driver::MariaDb) {
        restart_id_counters(&connection).await?;
    }

    for Table { table, rows } in tables {
        let kinds: BTreeMap<String, Kind> = connection
            .schema()
            .columns(table.clone())
            .await?
            .into_iter()
            .map(|column| (column.name, Kind::of(&column.type_name)))
            .collect();

        let mut largest_key = None;
        let mut values = Vec::with_capacity(rows.len());

        for row in rows {
            let mut columns = Values::new();

            for (name, value) in row {
                let Some(kind) = kinds.get(&name) else {
                    return Err(laravel::Error::msg(format!(
                        "The seed sets `{table}.{name}`, a column the table does not have. Add it in a migration."
                    )));
                };

                if name == "id" {
                    largest_key = largest_key.max(value.as_i64());
                }

                columns = kind.set(columns, &table, &name, value)?;
            }

            values.push(columns);
        }

        if !values.is_empty() {
            db::table(table.as_str()).insert(values).await?;
        }

        if let (Driver::Postgres, Some(key)) = (connection.driver(), largest_key) {
            db::query!("SELECT setval(pg_get_serial_sequence({table}, 'id'), {key})")
                .scalar::<i64>()
                .await?;
        }
    }

    Ok(())
}

/// Starts the id counter of every table of the test's MySQL or MariaDB database again at 1.
///
/// InnoDB keeps a counter when a transaction rolls back, so the rows that earlier tests created in this database
/// moved it. Only `ALTER TABLE` sets it back, and `ALTER TABLE` commits the transaction it runs in. So it runs on a
/// connection of its own, outside the test's transaction, before the test has touched the tables: the test's
/// transaction holds no lock on them yet. The tables are empty outside the test's transaction, so 1 is allowed.
///
/// The tables come from `information_schema.columns`, which is always current, and not from the `auto_increment` of
/// `information_schema.tables`, which MySQL caches for a day.
async fn restart_id_counters(connection: &db::AnyConnection) -> laravel::Result<()> {
    let Some(database) = db::query!(connection, "SELECT DATABASE()").scalar::<String>().await? else {
        return Ok(());
    };
    let tables = db::query!(
        connection,
        "SELECT table_name AS name FROM information_schema.columns \
         WHERE table_schema = {database} AND extra LIKE '%auto_increment%'"
    )
    .select()
    .await?;
    if tables.is_empty() {
        return Ok(());
    }

    let mut config = connection.configuration().clone();
    config.max_connections = 1;
    let outside = db::manager().connect(config)?;
    let quote = |name: &str| format!("`{}`", name.replace('`', "``"));
    for row in tables {
        let table: String = row.try_get("name")?;
        let sql = format!("ALTER TABLE {}.{} AUTO_INCREMENT = 1", quote(&database), quote(&table));
        outside.query(db::sqlx::AssertSqlSafe(sql)).statement().await?;
    }

    Ok(())
}

/// The Rust type a seed value is written as, from the column's type as the database names it.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Integer,
    Boolean,
    Float,
    Decimal,
    Timestamp,
    Text,
}

impl Kind {
    fn of(type_name: &str) -> Self {
        let name = type_name.to_ascii_lowercase();

        if name.contains("bool") || name == "tinyint(1)" {
            Self::Boolean
        } else if name.starts_with("timestamp") || name.starts_with("datetime") {
            Self::Timestamp
        } else if name.starts_with("numeric") || name.starts_with("decimal") {
            Self::Decimal
        } else if name.contains("int") {
            Self::Integer
        } else if name.starts_with("real") || name.starts_with("double") || name.starts_with("float") {
            Self::Float
        } else {
            Self::Text
        }
    }

    /// Sets `column` to `value` written as this kind. A JSON `null` is a NULL of this kind.
    fn set(self, values: Values, table: &str, column: &str, value: Value) -> laravel::Result<Values> {
        let wrong = || {
            laravel::Error::msg(format!(
                "The seed's `{table}.{column}` is {value}, which does not fit the column's type ({self:?})."
            ))
        };
        let text = || match &value {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        };

        Ok(match self {
            Self::Integer => values.set(column, nullable(&value, || value.as_i64()).ok_or_else(wrong)?),
            Self::Float => values.set(column, nullable(&value, || value.as_f64()).ok_or_else(wrong)?),
            Self::Boolean => values.set(
                column,
                nullable(&value, || {
                    value.as_bool().or_else(|| value.as_i64().map(|number| number != 0))
                })
                .ok_or_else(wrong)?,
            ),
            Self::Decimal => values.set(
                column,
                nullable(&value, || text().and_then(|text| Decimal::from_str(&text).ok())).ok_or_else(wrong)?,
            ),
            Self::Timestamp => values.set(
                column,
                nullable(&value, || value.as_str().and_then(timestamp)).ok_or_else(wrong)?,
            ),
            Self::Text => values.set(column, nullable(&value, text).ok_or_else(wrong)?),
        })
    }
}

/// `Some(None)` for a JSON `null`, `Some(Some(v))` when `parse` reads the value, and `None` when it cannot.
fn nullable<T>(value: &Value, parse: impl FnOnce() -> Option<T>) -> Option<Option<T>> {
    if value.is_null() { Some(None) } else { parse().map(Some) }
}

/// Reads `2026-01-02 09:00:00` as UTC, the way Laravel for PHP stores timestamps, or an RFC 3339 timestamp.
fn timestamp(text: &str) -> Option<Timestamp> {
    Timestamp::from_str(text)
        .ok()
        .or_else(|| Timestamp::from_str(&format!("{}Z", text.replacen(' ', "T", 1))).ok())
}
