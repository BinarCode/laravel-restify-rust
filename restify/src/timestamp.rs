//! A timestamp in an input struct, read the way Laravel for PHP reads one.

use std::fmt;

use laravel::Newtype;
use laravel::time::Timestamp;
use laravel::time::fmt::temporal::Pieces;
use laravel::time::tz::Offset;
use serde::Serialize;
use serde::de::{self, Deserialize, Deserializer, Visitor};
use serde_json::{Value, json};

use crate::schema::Property;

/// A timestamp an input sends, read as Restify for PHP reads it for a `datetime` column.
///
/// Use it in a `Store` or `Update` struct, in place of `Timestamp`, for a client written against
/// Restify for PHP. Such clients send dates in several forms, and Eloquent stores each in a way
/// the `Timestamp` type doesn't:
///
/// | The client sends | Stored as |
/// | --- | --- |
/// | `2026-01-15` | `2026-01-15T00:00:00Z` |
/// | `2026-01-15 10:00:00` | `2026-01-15T10:00:00Z` |
/// | `2026-02-01T12:34:56.789+02:00` | `2026-02-01T12:34:56Z` |
///
/// Eloquent keeps the clock time as written, drops the offset and the fraction of a second, and
/// reads the result as UTC. So does this type. Anything else, such as `"later"`, fails validation
/// with the field's `invalid` message:
///
/// ```ignore
/// #[fill(skip)]
/// #[validate(invalid = "The :attribute field must be a valid date.")]
/// pub published_at: Option<EloquentTimestamp>,
/// ```
///
/// The framework fills a column only from the column's own type, so mark the field
/// `#[fill(skip)]` and set the column in `Repository::creating` and `Repository::updating` with
/// [`timestamp`](Self::timestamp).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Newtype)]
pub struct EloquentTimestamp(Timestamp);

impl EloquentTimestamp {
    /// Reads a date, with or without a time and an offset. Returns `None` when the text isn't one.
    fn parse(text: &str) -> Option<Self> {
        let pieces = Pieces::parse(text).ok()?;
        let time = pieces
            .time()
            .unwrap_or_default()
            .with()
            .subsec_nanosecond(0)
            .build()
            .ok()?;
        let instant = Offset::UTC.to_timestamp(pieces.date().to_datetime(time)).ok()?;

        Some(Self(instant))
    }

    /// Returns the instant the database stores.
    #[must_use]
    pub const fn timestamp(self) -> Timestamp {
        self.0
    }
}

impl<'de> Deserialize<'de> for EloquentTimestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text;

        impl Visitor<'_> for Text {
            type Value = EloquentTimestamp;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a date, such as 2026-01-15 or 2026-01-15 10:00:00")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
                EloquentTimestamp::parse(text).ok_or_else(|| E::invalid_value(de::Unexpected::Str(text), &self))
            }
        }

        deserializer.deserialize_str(Text)
    }
}

impl Property for EloquentTimestamp {
    fn property() -> Value {
        json!({ "type": "string", "description": "A date, such as 2026-01-15, or a date and time, such as 2026-01-15 10:00:00." })
    }
}
