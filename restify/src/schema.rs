use laravel::db::{Expr, IntoExpr};
use laravel::hash::Password;
use laravel::http::UploadedFile;
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::field::MatchKind;

/// The JSON Schema of an input struct, which tells AI agents what a tool takes.
///
/// Derive it with `#[derive(restify::Schema)]`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` doesn't describe itself to AI agents",
    label = "expected a struct that derives `restify::Schema`",
    note = "add `#[derive(Schema)]` to the struct, under its `#[laravel::input(..)]` attribute"
)]
pub trait Schema {
    /// Returns the schema of the struct: an object with a property per field.
    fn schema() -> Value;

    /// Returns the validation rules of each field as Laravel writes them, such as
    /// `{ "format": ["required", "in:csv,json"] }`, or `[]` when no field has a rule. An action's
    /// listing shows them as its `payload`, as Restify for PHP does.
    fn payload() -> Value {
        json!([])
    }

    /// Returns the keys whose `#[validate(..)]` rules include `required`. A full update (`PUT`)
    /// checks them even when the request leaves them out, as Restify for PHP does.
    #[must_use]
    fn required() -> &'static [&'static str] {
        &[]
    }

    /// Returns the file the client uploaded under `key`, when the struct has a field of type
    /// `UploadedFile` (or `Sometimes<UploadedFile>`) with that name and the request sent a file.
    /// A [`Field::file`](crate::Field::file) stores it.
    fn upload(&self, _key: &str) -> Option<&UploadedFile> {
        None
    }
}

/// How a type looks in JSON and in a query string. It is the one trait a column's type implements.
///
/// It says three things about a type. As a field of a [`Schema`] input struct, what JSON an AI
/// agent sends for it. As the column of a [`Field`](crate::Field), what JSON a response shows for
/// it, and how a `?column=value` filter reads it. The types models commonly hold implement it.
///
/// Implement it for your own types, such as an enum. Only [`property`](Self::property) is
/// required. Add [`MATCH`](Self::MATCH) and [`parse`](Self::parse) to let clients filter by it:
///
/// ```ignore
/// impl restify::Property for Status {
///     const MATCH: Option<MatchKind> = Some(MatchKind::Text);
///
///     fn property() -> serde_json::Value {
///         serde_json::json!({ "type": "string", "enum": ["draft", "published"] })
///     }
///
///     fn parse(text: &str) -> Option<Expr> {
///         text.parse::<Status>().ok().map(IntoExpr::into_expr)
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "Restify doesn't know how a `{Self}` looks in JSON",
    label = "`restify::Property` isn't implemented for this type",
    note = "implement `restify::Property` for `{Self}`, or show the value with `Field::computed`"
)]
pub trait Property {
    /// Whether a struct must be given a value for a field of this type.
    const REQUIRED: bool = true;

    /// How a `?column=value` filter compares a column of this type when its field is
    /// [`matchable`](crate::Field::matchable). `None` means clients can't filter by it.
    const MATCH: Option<MatchKind> = None;

    /// Returns the JSON Schema of the type.
    fn property() -> Value;

    /// Returns the JSON a response shows for the value. It defaults to what serde writes. Override
    /// it when Restify for PHP shows the type differently, as it does for timestamps.
    fn wire(&self) -> Value
    where
        Self: Serialize,
    {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Parses one value of a query string, such as the `10` of `?votes=10`, into the typed value a
    /// query compares the column with. Returns `None` when the text isn't a value of this type,
    /// which is also what the default does.
    fn parse(_text: &str) -> Option<Expr> {
        None
    }

    /// Returns the uploaded file the value is, for a field of an input struct. Only
    /// `UploadedFile`, and an `Option` or `Sometimes` of one, return a file.
    fn upload(&self) -> Option<&UploadedFile> {
        None
    }
}

/// An upload is a binary string in a `multipart/form-data` body, as OpenAPI describes one.
impl Property for UploadedFile {
    fn property() -> Value {
        json!({ "type": "string", "format": "binary" })
    }

    fn upload(&self) -> Option<&UploadedFile> {
        Some(self)
    }
}

/// Returns the keys and values of a JSON object, or none for any other value, such as a schema
/// built with `json!` that is always an object.
pub(crate) fn into_object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(object) => object,
        _ => Map::new(),
    }
}

/// Whether a property of an input's schema is an upload, which only a `multipart/form-data` body
/// sends.
pub(crate) fn is_upload(property: &Value) -> bool {
    property["format"] == "binary"
}

/// Whether an input's schema has an upload property.
#[cfg(feature = "openapi")]
pub(crate) fn has_uploads(schema: &Value) -> bool {
    schema["properties"]
        .as_object()
        .is_some_and(|properties| properties.values().any(is_upload))
}

/// Returns an input's schema without its upload properties, for a JSON body, which can't hold a
/// file: the MCP tools' input and a bulk item.
#[cfg(any(feature = "mcp", feature = "openapi"))]
pub(crate) fn without_uploads(mut schema: Value) -> Value {
    let uploads: Vec<String> = schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, property)| is_upload(property))
        .map(|(name, _)| name.clone())
        .collect();
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.retain(|name, _| !uploads.contains(name));
    }
    if let Some(required) = schema["required"].as_array_mut() {
        required.retain(|name| {
            name.as_str()
                .is_none_or(|name| !uploads.iter().any(|upload| upload == name))
        });
    }

    schema
}

macro_rules! properties {
    ($($kind:literal as $matched:ident: $($type:ty),*;)*) => { $($(
        impl Property for $type {
            const MATCH: Option<MatchKind> = Some(MatchKind::$matched);

            fn property() -> Value {
                json!({ "type": $kind })
            }

            fn parse(text: &str) -> Option<Expr> {
                text.parse::<$type>().ok().map(IntoExpr::into_expr)
            }
        }
    )*)* };
}

// Every integer type a model's column can have. A value that isn't one of the type's, such as
// `-1` for a `u32` or `300` for an `i8`, parses to `None`, so its filter keeps no row.
properties! {
    "string" as Text: String, laravel::str::Uuid, laravel::str::Ulid;
    "integer" as Integer: i8, i16, i32, i64, u8, u16, u32;
    "number" as Text: f32, f64;
}

/// `u64` and `usize`, the types of a new application's keys. A value above `i64::MAX` parses to
/// `None`, as it does for `i64`: PostgreSQL and SQLite can't hold one, and refuse to compare with
/// one.
macro_rules! unsigned_properties {
    ($($type:ty),*) => { $(
        impl Property for $type {
            const MATCH: Option<MatchKind> = Some(MatchKind::Integer);

            fn property() -> Value {
                json!({ "type": "integer" })
            }

            fn parse(text: &str) -> Option<Expr> {
                text.parse::<i64>()
                    .ok()
                    .and_then(|number| <$type>::try_from(number).ok())
                    .map(IntoExpr::into_expr)
            }
        }
    )* };
}

unsigned_properties!(u64, usize);

impl Property for bool {
    const MATCH: Option<MatchKind> = Some(MatchKind::Bool);

    fn property() -> Value {
        json!({ "type": "boolean" })
    }

    fn parse(text: &str) -> Option<Expr> {
        match text {
            "1" | "true" => Some(true.into_expr()),
            "0" | "false" => Some(false.into_expr()),
            _ => None,
        }
    }
}

impl Property for Timestamp {
    const MATCH: Option<MatchKind> = Some(MatchKind::Datetime);

    fn property() -> Value {
        json!({ "type": "string", "format": "date-time" })
    }

    /// Writes the instant as Eloquent does: in UTC with six digits of fraction, such as
    /// `2026-01-02T09:00:00.000000Z`.
    fn wire(&self) -> Value {
        Value::String(self.strftime("%Y-%m-%dT%H:%M:%S%.6fZ").to_string())
    }

    fn parse(text: &str) -> Option<Expr> {
        text.parse::<Self>().ok().map(IntoExpr::into_expr)
    }
}

/// A calendar date without a time, such as a `date` column: `2026-11-20`.
impl Property for Date {
    const MATCH: Option<MatchKind> = Some(MatchKind::Datetime);

    fn property() -> Value {
        json!({ "type": "string", "format": "date" })
    }

    fn parse(text: &str) -> Option<Expr> {
        text.parse::<Self>().ok().map(IntoExpr::into_expr)
    }
}

/// A password an input takes, such as a sign-up's. A response never shows one: the type can't be
/// written to JSON.
impl Property for Password {
    fn property() -> Value {
        json!({ "type": "string", "format": "password", "writeOnly": true })
    }
}

impl Property for Decimal {
    const MATCH: Option<MatchKind> = Some(MatchKind::Text);

    /// A response shows a decimal as a string, and an input takes a string or a number.
    fn property() -> Value {
        json!({ "type": ["string", "number"] })
    }

    /// Writes the number as a string, as Eloquent's `decimal` cast does, so no digit is lost.
    /// [`Field::decimals`](crate::Field::decimals) fixes how many decimals it shows.
    fn wire(&self) -> Value {
        Value::String(self.to_string())
    }

    fn parse(text: &str) -> Option<Expr> {
        text.parse::<Self>().ok().map(IntoExpr::into_expr)
    }
}

impl Property for Value {
    fn property() -> Value {
        json!({})
    }
}

impl<T: Property> Property for Vec<T> {
    fn property() -> Value {
        json!({ "type": "array", "items": T::property() })
    }
}

// `T` must be `Serialize` so that `wire` can show `Some(value)` the way `T` shows it.
impl<T: Property + Serialize> Property for Option<T> {
    const REQUIRED: bool = false;
    const MATCH: Option<MatchKind> = T::MATCH;

    fn property() -> Value {
        let mut property = T::property();

        match property.get_mut("type") {
            Some(Value::Array(kinds)) => kinds.push("null".into()),
            Some(kind) if kind.is_string() => *kind = json!([kind, "null"]),
            _ => {}
        }

        property
    }

    fn wire(&self) -> Value {
        self.as_ref().map_or(Value::Null, T::wire)
    }

    fn parse(text: &str) -> Option<Expr> {
        T::parse(text)
    }

    fn upload(&self) -> Option<&UploadedFile> {
        self.as_ref().and_then(T::upload)
    }
}

impl<T: Property> Property for Sometimes<T> {
    const REQUIRED: bool = false;

    fn property() -> Value {
        T::property()
    }

    fn upload(&self) -> Option<&UploadedFile> {
        match self {
            Self::Present(value) => value.upload(),
            Self::Missing => None,
        }
    }
}

/// Builds an object schema, a property at a time. The derive calls it.
#[doc(hidden)]
#[derive(Default)]
pub struct ObjectSchema {
    properties: Map<String, Value>,
    required: Vec<Value>,
    rules: Map<String, Value>,
}

impl ObjectSchema {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a property of type `T`. The derive works out `required`: a field is required unless
    /// its type or `#[serde(default)]` makes it optional.
    pub fn property<T: Property>(
        &mut self,
        name: &str,
        required: bool,
        description: &str,
        constraints: &[(&str, Value)],
    ) {
        let mut property = T::property();

        if let Value::Object(property) = &mut property {
            if !description.is_empty() {
                property.insert("description".to_owned(), description.into());
            }
            for (keyword, value) in constraints {
                property.insert((*keyword).to_owned(), value.clone());
            }
        }

        if required {
            self.required.push(name.into());
        }
        self.properties.insert(name.to_owned(), property);
    }

    /// Adds the Laravel rules of a property, when it has any.
    pub fn rules(&mut self, name: &str, rules: &[&str]) {
        if !rules.is_empty() {
            self.rules.insert(name.to_owned(), json!(rules));
        }
    }

    /// Returns the rules of every property, or `[]` when there are none, as PHP's empty array is.
    #[must_use]
    pub fn finish_payload(self) -> Value {
        if self.rules.is_empty() {
            json!([])
        } else {
            Value::Object(self.rules)
        }
    }

    #[must_use]
    pub fn finish(self) -> Value {
        json!({
            "type": "object",
            "properties": self.properties,
            "required": self.required,
            "additionalProperties": false,
        })
    }
}
