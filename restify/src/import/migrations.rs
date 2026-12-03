//! Migrations that create the PHP application's tables, for `restify:import --migrations`.
//!
//! They are for a new, empty database, such as the tests' when they replay seeded cassettes. An
//! application that reads a copy of the PHP database already has the tables and skips them. The
//! manifest lists columns and indexes, not foreign keys, so the migrations create none.

use std::fmt::Write as _;
use std::path::Path;

use crate::import::GENERATED;
use crate::import::code::module_doc;
use crate::import::columns::allowed_values;
use crate::import::manifest::{Column, Index, Manifest, Model};
use crate::import::names::{code, ident, literal};

/// A table to create: its name, its columns, its indexes, and the model that reads it, which
/// pivot tables have none of.
type Table<'a> = (&'a str, &'a [Column], &'a [Index], Option<&'a Model>);

/// One migration file for each table, as `(path, contents)`. A table a migration of the
/// application already creates, such as the starter `users` table, gets a migration that adds the
/// columns PHP has and it lacks, if any.
pub(crate) fn files(manifest: &Manifest, base: &Path) -> Vec<(String, String)> {
    let existing = existing_tables(base);
    let mut tables: Vec<Table<'_>> = Vec::new();

    for model in &manifest.models {
        let personal_tokens = model.table == "personal_access_tokens" && manifest.uses_sanctum();
        // Two models may share a table, such as `Label` and `Tag`: one migration creates it.
        let created = tables.iter().any(|(table, ..)| *table == model.table);
        if (model.is_app_model() || personal_tokens) && !created {
            tables.push((&model.table, &model.columns, &model.indexes, Some(model)));
        }
    }
    // Pivot tables last, after the tables they join.
    for relation in manifest.models.iter().flat_map(|model| &model.relations) {
        if let Some(pivot) = &relation.pivot
            && !pivot.table_columns.is_empty()
            && !tables.iter().any(|(table, ..)| *table == pivot.table)
        {
            tables.push((&pivot.table, &pivot.table_columns, &pivot.table_indexes, None));
        }
    }

    let driver = &manifest.app.database.driver;
    let mut files = Vec::new();
    // First the tables no migration creates yet. Then, for a table the application's own
    // migration creates, such as the starter `users` table, the columns PHP has that it lacks.
    for (table, columns, indexes, model) in &tables {
        if !existing.iter().any(|(name, _)| name == table) {
            // The file name holds only letters, digits and `_`, whatever the table is called.
            let path = format!(
                "database/migrations/2000_01_01_{:06}_create_{}_table.rs",
                files.len(),
                ident(table)
            );
            files.push((path, migration(table, columns, indexes, *model, driver)));
        }
    }
    for (table, columns, _, model) in &tables {
        let Some((_, created)) = existing.iter().find(|(name, _)| name == table) else {
            continue;
        };
        let missing: Vec<&Column> = columns
            .iter()
            .filter(|column| !created.contains(&column.name))
            .collect();
        if !missing.is_empty() {
            let path = format!(
                "database/migrations/2000_01_01_{:06}_add_columns_to_{}_table.rs",
                files.len(),
                ident(table)
            );
            files.push((path, add_columns(table, &missing, *model, driver)));
        }
    }
    // No model has the table of password reset tokens, so the manifest doesn't describe it. It is
    // Laravel's, the same in every application. It comes last, so the files before keep their
    // numbers.
    let reset_tokens = "password_reset_tokens";
    if manifest.resets_passwords() && !existing.iter().any(|(name, _)| name == reset_tokens) {
        let path = format!(
            "database/migrations/2000_01_01_{:06}_create_{reset_tokens}_table.rs",
            files.len()
        );
        files.push((path, PASSWORD_RESET_TOKENS.replace("{GENERATED}", GENERATED)));
    }
    files
}

/// A migration that adds to a table the application already creates the columns PHP's table has.
fn add_columns(table: &str, columns: &[&Column], model: Option<&Model>, driver: &str) -> String {
    let body: String = columns
        .iter()
        .map(|column| column_line(column, model, driver))
        .collect();
    format!(
        "{}//! migration lacks, {GENERATED}.\n\nuse laravel::db::AnyTransaction;\n\n\
         pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {{\n    tx.schema()\n        \
         .alter({}, |table| {{\n{body}        }})\n        .await\n}}\n",
        module_doc(&format!(
            "Adds the columns of the PHP application's {} table that the application's own",
            code(table)
        )),
        literal(table)
    )
}

/// The tables that the application's own migrations create, read from `create("..")` calls, each
/// with the columns its blueprint names.
fn existing_tables(base: &Path) -> Vec<(String, Vec<String>)> {
    let Ok(entries) = std::fs::read_dir(base.join("database/migrations")) else {
        return Vec::new();
    };

    entries
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
        // Our own migrations are written again on each import, so they don't count.
        .filter(|contents| !contents.contains(GENERATED))
        .flat_map(|contents| {
            contents
                .split(".create(\"")
                .skip(1)
                .filter_map(|rest| {
                    let (table, blueprint) = rest.split_once('"')?;
                    // The blueprint ends where its closure does, at the first `})`.
                    let blueprint = blueprint.split("})").next().unwrap_or_default();
                    Some((table.to_owned(), blueprint_columns(blueprint)))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The columns a blueprint creates: `table.string("name")` names one, and each shortcut, such as
/// `table.timestamps()`, names its own.
fn blueprint_columns(blueprint: &str) -> Vec<String> {
    let mut columns = Vec::new();
    for call in blueprint.split("table.").skip(1) {
        let (method, rest) = call.split_once('(').unwrap_or((call, ""));
        let shortcut: &[&str] = match method {
            "id" => &["id"],
            "timestamps" => &["created_at", "updated_at"],
            "soft_deletes" => &["deleted_at"],
            "remember_token" => &["remember_token"],
            _ => &[],
        };
        columns.extend(shortcut.iter().map(|name| (*name).to_owned()));
        if let Some((name, _)) = rest.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
            columns.push(name.to_owned());
        }
    }
    columns
}

/// Laravel's `password_reset_tokens` table, as its default users migration creates it.
const PASSWORD_RESET_TOKENS: &str = "//! Laravel's password reset tokens, which Restify's forgot and reset password \
endpoints\n//! use, {GENERATED}.\n\nuse laravel::db::AnyTransaction;\n\n\
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {\n    tx.schema()\n        \
.create(\"password_reset_tokens\", |table| {\n            table.string(\"email\").primary();\n            \
table.string(\"token\");\n            table.timestamp(\"created_at\").nullable();\n        })\n        .await\n}\n";

fn migration(table: &str, columns: &[Column], indexes: &[Index], model: Option<&Model>, driver: &str) -> String {
    let mut body = String::new();
    let names: Vec<&str> = columns.iter().map(|column| column.name.as_str()).collect();
    let mut skip = Vec::new();

    for (position, column) in columns.iter().enumerate() {
        if skip.contains(&column.name.as_str()) {
            continue;
        }
        let is_timestamp = |name: &str| {
            columns
                .iter()
                .find(|column| column.name == name)
                .is_some_and(|column| column.nullable && kind(column, model, driver) == Kind::Timestamp)
        };
        if column.name == "created_at"
            && names.get(position + 1) == Some(&"updated_at")
            && is_timestamp("created_at")
            && is_timestamp("updated_at")
        {
            body.push_str("            table.timestamps();\n");
            skip.push("updated_at");
            continue;
        }
        if column.name == "deleted_at" && is_timestamp("deleted_at") {
            body.push_str("            table.soft_deletes();\n");
            continue;
        }
        body.push_str(&column_line(column, model, driver));
    }

    for index in indexes.iter().filter(|index| !index.primary) {
        let list = index
            .columns
            .iter()
            .map(|column| literal(column))
            .collect::<Vec<_>>()
            .join(", ");
        let method = if index.unique { "unique" } else { "index" };
        let named = index_name(table, index)
            .map(|name| format!(".name({})", literal(&name)))
            .unwrap_or_default();
        let _ = writeln!(body, "            table.{method}([{list}]){named};");
    }

    format!(
        "{}\nuse laravel::db::AnyTransaction;\n\n\
         pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {{\n    tx.schema()\n        \
         .create({}, |table| {{\n{body}        }})\n        .await\n}}\n",
        module_doc(&format!(
            "Creates the {} table of the PHP application, {GENERATED}.",
            code(table)
        )),
        literal(table)
    )
}

/// A column's kind, from the type the database reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    BigInteger,
    Integer,
    MediumInteger,
    SmallInteger,
    TinyInteger,
    Year,
    Boolean,
    String,
    Text,
    Decimal,
    Double,
    Timestamp,
    Date,
    Time,
    Json,
    Uuid,
    Binary,
    /// A MySQL or MariaDB `enum(..)`: text that holds one of the listed values.
    Enumeration,
    /// A MySQL or MariaDB `set(..)`: text that holds some of the listed values.
    Set,
}

fn kind(column: &Column, model: Option<&Model>, driver: &str) -> Kind {
    let full = column.full_type.to_lowercase();
    let name = column.type_name.to_lowercase();
    // MariaDB stores a `json` column as `longtext` with a `json_valid` check, and reports it as
    // `longtext`. The model's cast says it holds JSON.
    let json_cast = model
        .and_then(|model| model.cast(&column.name))
        .is_some_and(|cast| matches!(cast, "array" | "json" | "object" | "collection"));

    match name.as_str() {
        "longtext" if json_cast => Kind::Json,
        "tinyint" if full.starts_with("tinyint(1)") => Kind::Boolean,
        "bit" if full == "bit(1)" || full == "bit" => Kind::Boolean,
        "bool" | "boolean" => Kind::Boolean,
        // SQLite has one integer type, and Laravel's `id` and `foreignId` are big integers.
        "integer" if driver == "sqlite" => Kind::BigInteger,
        "int8" | "bigint" => Kind::BigInteger,
        "int4" | "int" | "integer" => Kind::Integer,
        "mediumint" => Kind::MediumInteger,
        "int2" | "smallint" => Kind::SmallInteger,
        "tinyint" => Kind::TinyInteger,
        "year" => Kind::Year,
        "enum" => Kind::Enumeration,
        "set" => Kind::Set,
        "varchar" | "character varying" | "char" | "character" | "bpchar" => Kind::String,
        "numeric" | "decimal" => Kind::Decimal,
        "float" | "double" | "real" | "float4" | "float8" | "double precision" => Kind::Double,
        "datetime" | "timestamp" | "timestamptz" | "timestamp without time zone" | "timestamp with time zone" => {
            Kind::Timestamp
        }
        "date" => Kind::Date,
        "time" | "timetz" => Kind::Time,
        "json" | "jsonb" => Kind::Json,
        "uuid" => Kind::Uuid,
        "blob" | "bytea" | "binary" | "varbinary" => Kind::Binary,
        _ => Kind::Text,
    }
}

fn column_line(column: &Column, model: Option<&Model>, driver: &str) -> String {
    let name = literal(&column.name);
    let kind = kind(column, model, driver);

    if column.auto_increment {
        return if column.name == "id" {
            "            table.id();\n".to_owned()
        } else {
            format!("            table.big_increments({name});\n")
        };
    }

    let mut call = match kind {
        Kind::BigInteger => format!("table.big_integer({name})"),
        Kind::Integer => format!("table.integer({name})"),
        Kind::MediumInteger => format!("table.medium_integer({name})"),
        Kind::SmallInteger => format!("table.small_integer({name})"),
        Kind::TinyInteger => format!("table.tiny_integer({name})"),
        Kind::Year => format!("table.year({name})"),
        Kind::Enumeration | Kind::Set => {
            let values = allowed_values(column)
                .unwrap_or_default()
                .iter()
                .map(|value| literal(value))
                .collect::<Vec<_>>()
                .join(", ");
            let method = if kind == Kind::Set { "set" } else { "enumeration" };
            format!("table.{method}({name}, [{values}])")
        }
        Kind::Boolean => format!("table.boolean({name})"),
        Kind::String => match length(&column.full_type) {
            Some(length) if length != 255 => format!("table.string({name}).length({length})"),
            _ => format!("table.string({name})"),
        },
        Kind::Text => format!("table.text({name})"),
        Kind::Decimal => {
            let (total, places) = precision(&column.full_type).unwrap_or((8, 2));
            format!("table.decimal({name}, {total}, {places})")
        }
        Kind::Double => format!("table.double({name})"),
        Kind::Timestamp => format!("table.timestamp({name})"),
        Kind::Date => format!("table.date({name})"),
        Kind::Time => format!("table.time({name})"),
        Kind::Json => format!("table.json({name})"),
        Kind::Uuid => format!("table.uuid({name})"),
        Kind::Binary => format!("table.binary({name})"),
    };
    let integer = matches!(
        kind,
        Kind::BigInteger | Kind::Integer | Kind::MediumInteger | Kind::SmallInteger | Kind::TinyInteger
    );
    if integer && column.full_type.to_lowercase().contains("unsigned") {
        call.push_str(".unsigned()");
    }
    if column.nullable {
        call.push_str(".nullable()");
    }
    if let Some(default) = column
        .default
        .as_deref()
        .and_then(|default| default_value(default, kind))
    {
        let _ = write!(call, "{default}");
    }

    format!("            {call};\n")
}

/// `.default(..)` or `.use_current()` for a column's default as the database reports it, such as
/// `'0'` or `CURRENT_TIMESTAMP`. `None` for an expression the import can't read.
fn default_value(default: &str, kind: Kind) -> Option<String> {
    let text = default.trim();
    if text.eq_ignore_ascii_case("null") {
        return None;
    }
    // MySQL reports `CURRENT_TIMESTAMP`, or `CURRENT_TIMESTAMP(6)` with a precision, and MariaDB
    // `current_timestamp()`.
    let function = text.split_once('(').map_or(text, |(function, _)| function);
    if function.eq_ignore_ascii_case("current_timestamp") || function.eq_ignore_ascii_case("now") {
        return Some(".use_current()".to_owned());
    }
    // PostgreSQL adds a cast, such as `'draft'::character varying`.
    let text = text.split("::").next().unwrap_or(text);
    let unquoted = text
        .strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
        .unwrap_or(text);

    match kind {
        Kind::Boolean => match unquoted {
            "1" | "true" | "t" | "b'1'" => Some(".default(true)".to_owned()),
            "0" | "false" | "f" | "b'0'" => Some(".default(false)".to_owned()),
            _ => None,
        },
        Kind::BigInteger
        | Kind::Integer
        | Kind::MediumInteger
        | Kind::SmallInteger
        | Kind::TinyInteger
        | Kind::Year => unquoted.parse::<i64>().ok().map(|number| format!(".default({number})")),
        Kind::String | Kind::Text | Kind::Json | Kind::Enumeration | Kind::Set => {
            Some(format!(".default({})", literal(&unquoted.replace("''", "'"))))
        }
        _ => None,
    }
}

/// The longest name MySQL and MariaDB allow for an index. PostgreSQL allows 63 and shortens a
/// longer one itself.
const MAX_INDEX_NAME: usize = 64;

/// The name to give an index, when the framework's own wouldn't do: PHP's name when it isn't the
/// conventional `{table}_{columns}_{unique|index}`, so queries and migrations that name it keep
/// working, and a shortened name when the one it would get is longer than MySQL allows. `None`
/// keeps the framework's.
fn index_name(table: &str, index: &Index) -> Option<String> {
    let suffix = if index.unique { "unique" } else { "index" };
    let conventional = format!("{table}_{}_{suffix}", index.columns.join("_"))
        .to_lowercase()
        .replace(['-', '.'], "_");
    // SQLite names the index of a `UNIQUE` constraint itself, and no other database takes that
    // name.
    let php = index
        .name
        .as_deref()
        .filter(|name| !name.starts_with("sqlite_") && *name != conventional);
    let name = php.unwrap_or(&conventional);
    if name.len() <= MAX_INDEX_NAME {
        return php.map(str::to_owned);
    }

    // The first characters, then a hash of the whole name, so two long names stay apart.
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let hash = format!("{:08x}", hash & 0xffff_ffff);
    let mut cut = MAX_INDEX_NAME - hash.len() - 1;
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(format!("{}_{hash}", &name[..cut]))
}

/// The length of `varchar(100)`.
fn length(full_type: &str) -> Option<u32> {
    let inside = full_type.split_once('(')?.1.split_once(')')?.0;
    inside.trim().parse().ok()
}

/// The total and decimal digits of `decimal(8,2)`.
fn precision(full_type: &str) -> Option<(u32, u32)> {
    let inside = full_type.split_once('(')?.1.split_once(')')?.0;
    let (total, places) = inside.split_once(',')?;
    Some((total.trim().parse().ok()?, places.trim().parse().ok()?))
}
