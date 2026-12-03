//! The JSON Schema pieces that the MCP tools and the OpenAPI document both show, so the two always
//! agree. The schemas of a family of parameters live with that family: the list's in `query`, the
//! `related` parameter's in `related`, a resource's attributes in `definition`.

use serde_json::{Value, json};

/// What the OpenAPI document says about a record's `id`, wherever it shows one.
#[cfg(feature = "openapi")]
pub(crate) const ID: &str = "The key of the record.";

/// Returns the schema of a record's id.
#[cfg(feature = "openapi")]
pub(crate) fn id_schema() -> Value {
    json!({ "type": "string", "description": ID })
}

/// Returns a schema with a required `id` property listed before the schema's own.
#[cfg(feature = "openapi")]
pub(crate) fn with_id(mut schema: Value) -> Value {
    require(&mut schema, "id", id_schema(), Listed::First);

    schema
}

/// Where [`require`] lists a property in the schema's `required`.
#[derive(Clone, Copy)]
pub(crate) enum Listed {
    First,
    /// Only the action tools' input and the account endpoints' confirmations are listed last.
    #[cfg(any(feature = "mcp", feature = "sanctum"))]
    Last,
}

/// Adds a required property to an object's schema. `listed` says where its name goes in
/// `required`, because the recorded schemas of Restify for PHP list it there.
pub(crate) fn require(schema: &mut Value, name: &str, property: Value, listed: Listed) {
    schema["properties"][name] = property;
    match (schema.get_mut("required").and_then(Value::as_array_mut), listed) {
        (Some(required), Listed::First) => required.insert(0, name.into()),
        #[cfg(any(feature = "mcp", feature = "sanctum"))]
        (Some(required), Listed::Last) => required.push(name.into()),
        (None, _) => schema["required"] = json!([name]),
    }
}

/// Returns a schema without `additionalProperties`. PHP's tool schemas don't say whether other
/// keys are allowed, and the input ignores a key it doesn't have, as the endpoint does.
#[cfg(feature = "mcp")]
pub(crate) fn without_additional_properties(mut schema: Value) -> Value {
    if let Some(schema) = schema.as_object_mut() {
        schema.remove("additionalProperties");
    }

    schema
}
