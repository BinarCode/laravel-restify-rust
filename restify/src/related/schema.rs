//! The JSON Schema of the `related` parameter, for the OpenAPI document.

use serde_json::{Value, json};

use crate::definition::Definition;
use crate::repository::Repository;

/// Returns the `related` parameter's schema, or `None` when the repository has no relationships.
pub(crate) fn schema<R: Repository>(definition: &Definition<R>) -> Option<Value> {
    let names: Vec<&str> = definition.related.iter().map(|related| related.name).collect();

    (!names.is_empty()).then(|| {
        json!({
            "type": "string",
            "description": format!(
                "Relationships to load with each record, comma-separated. They are returned under the record's relationships key. One or more of: {}. A dot loads a related record's own relationships, such as comments.user.",
                names.join(", ")
            ),
        })
    })
}
