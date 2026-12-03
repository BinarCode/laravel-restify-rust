//! The Rust type of a column, from the database's type, the model's cast and the database driver.
//!
//! The JSON a PHP application answers depends on all three: a `decimal:2` cast is the string
//! `"4.50"`, a `tinyint(1)` the model doesn't cast is `0` or `1` on SQLite and MySQL, and a
//! datetime column is `2026-01-02T09:00:00.000000Z` when Eloquent treats it as a date. The type
//! chosen here, with the field's `.as_integer()` and `.decimals(n)` and the model's
//! `#[serde(serialize_with = "..")]`, writes the same JSON.

use crate::import::manifest::{Column, Database, Model};
use crate::import::names::code;

/// What a column holds, without `Option`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Base {
    /// An integer of this Rust type, such as `i64`.
    Integer(&'static str),
    Boolean,
    Text,
    Decimal,
    Float,
    Timestamp,
    Date,
    Time,
    Json,
    Uuid,
    Bytes,
    Password,
    RememberToken,
    /// A file the client uploads: what a file field's input holds. No column has this type; the
    /// column holds the file's path.
    Upload,
}

impl Base {
    /// The Rust type.
    pub fn rust(self) -> &'static str {
        match self {
            Self::Integer(integer) => integer,
            Self::Boolean => "bool",
            Self::Text => "String",
            Self::Decimal => "Decimal",
            Self::Float => "f64",
            Self::Timestamp => "Timestamp",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::Json => "Value",
            Self::Uuid => "Uuid",
            Self::Bytes => "Vec<u8>",
            Self::Password => "PasswordHash",
            Self::RememberToken => "RememberToken",
            Self::Upload => "UploadedFile",
        }
    }

    /// The `use` the type needs, if the prelude doesn't have it.
    pub fn import(self) -> Option<&'static str> {
        match self {
            Self::Decimal => Some("laravel::numeric::Decimal"),
            Self::Timestamp => Some("laravel::time::Timestamp"),
            Self::Date => Some("laravel::time::civil::Date"),
            Self::Time => Some("laravel::time::civil::Time"),
            Self::Json => Some("serde_json::Value"),
            Self::Uuid => Some("laravel::str::Uuid"),
            Self::Password => Some("laravel::hash::PasswordHash"),
            Self::RememberToken => Some("laravel::auth::RememberToken"),
            Self::Upload => Some("laravel::http::UploadedFile"),
            Self::Integer(_) | Self::Boolean | Self::Text | Self::Float | Self::Bytes => None,
        }
    }

    pub fn is_number(self) -> bool {
        matches!(self, Self::Integer(_) | Self::Decimal | Self::Float)
    }
}

/// A column's Rust type, and how its value is written in JSON.
#[derive(Clone, Debug)]
pub(crate) struct ColumnType {
    pub base: Base,
    pub nullable: bool,
    /// A boolean the database answers as `0` or `1` and the model doesn't cast.
    pub integer_boolean: bool,
    /// The decimals of a `decimal:n` cast.
    pub decimals: Option<u32>,
    /// Whether the model casts the column to a date, which PHP writes as a datetime.
    pub date_cast: bool,
    /// Why the type may not answer what PHP answered, for a task in `MIGRATION.md`.
    pub doubt: Option<String>,
}

impl ColumnType {
    /// The Rust type, with `Option` for a nullable column.
    pub fn rust(&self) -> String {
        if self.nullable {
            format!("Option<{}>", self.base.rust())
        } else {
            self.base.rust().to_owned()
        }
    }

    /// The function of the generated `php` module that writes the value as PHP did, for
    /// `#[serde(serialize_with = "..")]`.
    pub fn php_serializer(&self) -> Option<String> {
        match self.base {
            Base::Timestamp => Some("php::timestamp".to_owned()),
            Base::Boolean if self.integer_boolean => Some("php::integer".to_owned()),
            Base::Decimal => self.decimals.map(|count| format!("php::decimals_{count}")),
            Base::Date if self.date_cast => Some("php::date".to_owned()),
            _ => None,
        }
    }

    /// Whether `#[serde(skip)]` is required: these types don't implement `Serialize`.
    pub fn never_serialized(&self) -> bool {
        matches!(self.base, Base::Password | Base::RememberToken)
    }
}

/// The type of a model's column.
pub(crate) fn of(model: &Model, column: &Column, database: &Database) -> ColumnType {
    let cast = model.cast(&column.name).unwrap_or_default();

    resolve(column, cast, model.is_date_column(&column.name), database)
}

/// The type of a column of a pivot table, which has no casts.
pub(crate) fn of_pivot(column: &Column, database: &Database) -> ColumnType {
    resolve(column, "", true, database)
}

/// The type of a column with this cast. `date_column` says whether Eloquent shows it as a date
/// without a cast, as it does a model's timestamps.
fn resolve(column: &Column, cast: &str, date_column: bool, database: &Database) -> ColumnType {
    let (cast_name, cast_argument) = cast.split_once(':').unwrap_or((cast, ""));
    let from_column = from_database(column, &database.driver);
    let mut doubt = from_column.1;

    let base = match cast_name {
        _ if column.name == "password" || cast_name == "hashed" => Base::Password,
        _ if column.name == "remember_token" => Base::RememberToken,
        "int" | "integer" => match from_column.0 {
            Base::Integer(integer) => Base::Integer(integer),
            _ => Base::Integer("i64"),
        },
        "bool" | "boolean" => Base::Boolean,
        "float" | "double" | "real" => Base::Float,
        "decimal" => Base::Decimal,
        "datetime" | "immutable_datetime" | "timestamp" | "immutable_custom_datetime" | "custom_datetime" => {
            Base::Timestamp
        }
        "date" | "immutable_date" => Base::Date,
        "array" | "json" | "object" | "collection" => Base::Json,
        "string" => Base::Text,
        "" => from_column.0,
        _ => {
            doubt = Some(format!(
                "The model casts {} with {}, which has no Rust equivalent the import knows. The \
                 column is read as {}. An enum cast becomes a `#[derive(Enum)]` type (the framework's \
                 `models.md`, \"Enum columns\"); an encrypted one can't be read by the framework, \
                 because PHP encrypted it with its own key.",
                code(&column.name),
                code(cast),
                from_column.0.rust()
            ));
            from_column.0
        }
    };

    if base == Base::Timestamp && cast_name.is_empty() && !date_column {
        doubt = Some(format!(
            "{} is a date column the model doesn't cast, so PHP shows the database's text, such as \
             `2026-01-02 09:00:00`. Restify writes a `Timestamp` as `2026-01-02T09:00:00.000000Z`. If a \
             client reads it, keep PHP's text with a `.resolve(..)` on the field.",
            code(&column.name)
        ));
    }

    // PHP writes a column the model casts to a date as a datetime: `2026-01-02T00:00:00.000000Z`.
    let date_cast = matches!(cast_name, "date" | "immutable_date");

    ColumnType {
        base,
        date_cast,
        nullable: column.nullable,
        integer_boolean: base == Base::Boolean && cast_name.is_empty() && database.booleans_are_integers(),
        decimals: (base == Base::Decimal).then(|| cast_argument.parse().ok()).flatten(),
        doubt,
    }
}

/// The values a MySQL or MariaDB `enum('draft','published')` or `set(..)` column allows, in order.
/// `None` for any other column.
pub(crate) fn allowed_values(column: &Column) -> Option<Vec<String>> {
    let name = column.type_name.to_ascii_lowercase();
    if name != "enum" && name != "set" {
        return None;
    }
    let inside = column.full_type.split_once('(')?.1.rsplit_once(')')?.0;
    let mut values = Vec::new();
    let mut chars = inside.chars().peekable();
    while let Some(quote) = chars.next() {
        if quote != '\'' {
            continue;
        }
        let mut value = String::new();
        while let Some(char) = chars.next() {
            match char {
                // A quote inside a value is written twice, as in `'it''s'`.
                '\'' if chars.peek() == Some(&'\'') => {
                    chars.next();
                    value.push('\'');
                }
                '\'' => break,
                // MySQL also escapes with a backslash, as in `'a\\b'`.
                '\\' => value.extend(chars.next()),
                char => value.push(char),
            }
        }
        values.push(value);
    }

    Some(values)
}

/// The values a MySQL or MariaDB `enum(..)` column allows, for a `one_of` rule. `None` for any
/// other column, a `set(..)` included: it holds several of its values at once.
pub(crate) fn enum_values(column: Option<&Column>) -> Option<Vec<String>> {
    column
        .filter(|column| column.type_name.eq_ignore_ascii_case("enum"))
        .and_then(allowed_values)
}

/// The type the database's own type gives, and a doubt when the type is unknown.
fn from_database(column: &Column, driver: &str) -> (Base, Option<String>) {
    let name = column.type_name.to_ascii_lowercase();
    let full = column.full_type.to_ascii_lowercase();
    let postgres = driver == "pgsql";
    // MySQL and MariaDB integers may be `unsigned`, which holds twice the signed maximum: the next
    // wider signed type holds every value. A `bigint unsigned` stays `i64`, the type of the keys it
    // usually holds (Laravel's `id` and `foreignId`), whose values never come near 2^63.
    let unsigned = full.contains("unsigned");

    let base = match name.as_str() {
        _ if name.contains("bool") => Base::Boolean,
        "tinyint" if full.starts_with("tinyint(1)") => Base::Boolean,
        // MySQL's `bit(1)`, a flag some schemas use instead of `tinyint(1)`.
        "bit" if full == "bit(1)" || full == "bit" => Base::Boolean,
        "tinyint" if unsigned => Base::Integer("i16"),
        "smallint" if unsigned => Base::Integer("i32"),
        "int" | "integer" | "mediumint" if unsigned => Base::Integer("i64"),
        // A year, such as `2026`, which the framework reads as `i32`.
        "year" => Base::Integer("i32"),
        // SQLite's integers are all 64 bits wide.
        "integer" | "int" | "int4" | "mediumint" if postgres || driver == "mysql" || driver == "mariadb" => {
            Base::Integer("i32")
        }
        "smallint" | "int2" => Base::Integer("i16"),
        "tinyint" => Base::Integer("i8"),
        "integer" | "int" | "bigint" | "int8" | "mediumint" => Base::Integer("i64"),
        "numeric" | "decimal" => Base::Decimal,
        "real" | "float" | "double" | "double precision" | "float4" | "float8" => Base::Float,
        "datetime" | "timestamp" | "timestamptz" => Base::Timestamp,
        _ if name.starts_with("timestamp") => Base::Timestamp,
        "date" => Base::Date,
        "time" | "timetz" => Base::Time,
        "json" | "jsonb" => Base::Json,
        "uuid" => Base::Uuid,
        "blob" | "bytea" | "binary" | "varbinary" | "longblob" | "mediumblob" | "tinyblob" => Base::Bytes,
        "varchar" | "char" | "text" | "string" | "tinytext" | "mediumtext" | "longtext" | "character varying"
        | "character" | "bpchar" | "citext" | "enum" | "set" | "inet" | "cidr" | "macaddr" => Base::Text,
        _ => {
            return (
                Base::Text,
                Some(format!(
                    "The column {} has the database type {}, which the import doesn't know, so it is \
                     read as a `String`. Pick its type from the framework's `models.md`, \"Defining fields\".",
                    code(&column.name),
                    code(&column.full_type)
                )),
            );
        }
    };

    (base, None)
}
