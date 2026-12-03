//! How the PHP application this one mirrors writes some columns in a model's JSON.
//!
//! A relationship shown with `Related::raw` is the related model's own JSON, as its `Serialize`
//! writes it. Eloquent writes timestamps with six digits of fraction, a `decimal:2` cast as a
//! string with two decimals, and an uncast boolean on SQLite as `0` or `1`. The model's fields use
//! these with `#[serde(serialize_with = "..")]`, so the JSON matches what PHP answered.
//!
//! It also has Laravel's `boolean` rule, which the framework doesn't have under that name.

use laravel::numeric::Decimal;
use laravel::validation::{Field as Input, InputValue, RuleError, ValidationRule};
use restify::Property;
use serde::{Serialize, Serializer};

/// Laravel's `boolean` rule: the value must be `true`, `false`, `0`, `1`, `"0"` or `"1"`. Use it
/// as `Rule::custom(php::Boolean)`.
///
/// The framework's `Rule::one_of(["0", "1"])` isn't the same: it reads a JSON `false` as an empty
/// text, so it refuses `false`.
pub struct Boolean;

impl ValidationRule for Boolean {
    async fn validate(&self, field: &Input<'_>) -> Result<(), RuleError> {
        match field.value {
            Some(InputValue::Bool(_)) => Ok(()),
            Some(InputValue::Number(number)) if matches!(number.as_i64(), Some(0 | 1)) => Ok(()),
            Some(InputValue::String(text)) if matches!(text.as_str(), "0" | "1") => Ok(()),
            _ => Err(field.reject("The :attribute field must be true or false.")),
        }
    }
}

/// Writes a timestamp, or an optional one, as Eloquent does: `2026-01-02T09:00:00.000000Z`.
pub fn timestamp<T: Property + Serialize, S: Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    value.wire().serialize(serializer)
}

/// Writes a boolean as `0` or `1`.
#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
pub fn integer<S: Serializer>(value: &bool, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u8(u8::from(*value))
}

/// Writes an optional number as a string with two decimals, such as `"4.50"`.
#[expect(clippy::ref_option, reason = "serde passes a reference")]
pub fn two_decimals<S: Serializer>(value: &Option<Decimal>, serializer: S) -> Result<S::Ok, S::Error> {
    value
        .as_ref()
        .map(|number| number.round(2).with_scale(2).to_string())
        .serialize(serializer)
}
