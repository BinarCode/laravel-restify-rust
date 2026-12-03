//! The operations of the bulk endpoints.

use serde_json::{Value, json};

use super::{Operation, operation, reference, response, responses};
use crate::describe::{id_schema, with_id};
use crate::registry::RepositoryInfo;
use crate::schema::{has_uploads, without_uploads};

pub(super) fn operations(prefix: &str, repository: &RepositoryInfo) -> Vec<Operation> {
    let key = &repository.uri_key;
    let collection = format!("{prefix}/{key}");
    let max = repository.openapi.max_bulk;
    let json = |description: &str, schema: Value| json!({ "description": description, "content": { "application/json": { "schema": schema } } });

    vec![
        (
            format!("{collection}/bulk"),
            "post",
            bulk(
                repository,
                max,
                "bulk-store",
                "Create",
                // A bulk item is JSON, which can't hold a file, so its file fields are left out.
                if has_uploads(&repository.openapi.store) {
                    without_uploads(repository.openapi.store.clone())
                } else {
                    reference(&format!("{key}.store"))
                },
                (
                    "200",
                    json(
                        "The new records, in the order sent. Each is the model's own JSON, not a resource, as Restify for PHP answers: the columns the item set, the columns the server set, and the key and timestamps.",
                        json!({ "type": "object", "properties": { "data": { "type": "array", "items": { "type": "object" } } }, "required": ["data"] }),
                    ),
                ),
            ),
        ),
        (
            format!("{collection}/bulk/update"),
            "post",
            bulk(
                repository,
                max,
                "bulk-update",
                "Update",
                with_id(without_uploads(repository.openapi.update.clone())),
                (
                    "200",
                    json(
                        "Every record changed. The body is an empty object.",
                        json!({ "type": "object", "maxProperties": 0 }),
                    ),
                ),
            ),
        ),
        (
            format!("{collection}/bulk/delete"),
            "delete",
            bulk(
                repository,
                max,
                "bulk-delete",
                "Delete",
                id_schema(),
                (
                    "200",
                    json(
                        "Every record deleted. The body is an empty array.",
                        json!({ "type": "array", "maxItems": 0 }),
                    ),
                ),
            ),
        ),
    ]
}

/// A bulk endpoint: a JSON array of up to `max` items, run in one transaction.
fn bulk(
    repository: &RepositoryInfo,
    max: usize,
    name: &str,
    summary: &str,
    item: Value,
    (status, success): (&str, Value),
) -> Value {
    let key = &repository.uri_key;
    let invalid = "An item is invalid, or the body isn't an array of 1 to the maximum number of items. An item's errors start with its position, from 0, such as `1.title`. Errors about the array itself use the key `items`. Keys the input doesn't have are ignored.";

    operation(
        repository,
        name,
        format!("{summary} many {key}"),
        json!({
            "description": "Validates every item, finds every record and checks that the request may change each, then writes them all in one database transaction: if one fails, none is saved.",
            "requestBody": { "required": true, "content": { "application/json": { "schema": {
                "type": "array", "items": item, "minItems": 1, "maxItems": max,
            } } } },
            // Update and delete find each item by its id; create finds nothing.
            "responses": responses(
                json!({ status: success, "422": response(invalid, "ValidationError") }),
                if name == "bulk-store" { &["Unauthorized", "Forbidden"] } else { &["Unauthorized", "Forbidden", "NotFound"] },
            ),
        }),
    )
}
