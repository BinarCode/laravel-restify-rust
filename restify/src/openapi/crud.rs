//! The operations of the list, show, create, update and delete endpoints.

use serde_json::{Value, json};

use super::{Operation, body, id, operation, query_parameter, response, responses};
use crate::registry::RepositoryInfo;
use crate::schema::has_uploads;

pub(super) fn operations(prefix: &str, repository: &RepositoryInfo) -> Vec<Operation> {
    let collection = format!("{prefix}/{}", repository.uri_key);
    let member = format!("{collection}/{{id}}");

    let mut operations = vec![
        (collection.clone(), "get", index(repository)),
        (collection, "post", store(repository)),
        (member.clone(), "get", show(repository)),
        (member.clone(), "put", update(repository, "update")),
        (member.clone(), "patch", update(repository, "patch")),
        (member.clone(), "delete", delete(repository)),
    ];
    if has_uploads(&repository.openapi.update) {
        operations.push((format!("{member}/field/{{field}}"), "delete", delete_file(repository)));
    }

    operations
}

fn index(repository: &RepositoryInfo) -> Value {
    let key = &repository.uri_key;

    // The list takes the same parameters as the `-index` MCP tool, so both read one schema.
    let parameters: Vec<Value> = repository.openapi.list["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, schema)| query_parameter(name, schema))
        .collect();

    operation(
        repository,
        "index",
        format!("List {key}"),
        json!({
            "description": format!("Lists {key} a page at a time, with optional search, filters and sorting. A parameter the list doesn't take is ignored."),
            "parameters": parameters,
            "responses": responses(json!({ "200": response("A page.", &format!("{key}.page")) }), &["Unauthorized", "Forbidden", "UnprocessableEntity"]),
        }),
    )
}

fn show(repository: &RepositoryInfo) -> Value {
    let key = &repository.uri_key;
    let related = crate::related::PARAMETER;
    let mut parameters = vec![id()];
    if let Some(schema) = repository.openapi.list["properties"].get(related) {
        parameters.push(query_parameter(related, schema));
    }

    operation(
        repository,
        "show",
        format!("Show a {}", repository.model),
        json!({
            "parameters": parameters,
            "responses": responses(json!({ "200": response("The record.", &format!("{key}.document")) }), &["Unauthorized", "Forbidden", "NotFound"]),
        }),
    )
}

fn store(repository: &RepositoryInfo) -> Value {
    let key = &repository.uri_key;

    operation(
        repository,
        "store",
        format!("Create a {}", repository.model),
        json!({
            "requestBody": input_body(&format!("{key}.store"), has_uploads(&repository.openapi.store)),
            "responses": responses(json!({ "201": created(key) }), &["Unauthorized", "Forbidden", "UnprocessableEntity"]),
        }),
    )
}

/// The answer to a create, with the `Location` header that holds the new record's path.
fn created(key: &str) -> Value {
    let mut created = response("The new record.", &format!("{key}.document"));
    created["headers"] = json!({ "Location": {
        "description": "The new record's path, such as `/api/restify/posts/9`.",
        "schema": { "type": "string" },
    } });

    created
}

/// `PUT` checks every field's rules, as a full update; `PATCH` only those of the fields sent.
fn update(repository: &RepositoryInfo, name: &str) -> Value {
    let key = &repository.uri_key;
    let patch = name == "patch";
    let description = if patch {
        "Changes the fields the request sends, in a JSON body. Fields left out keep their values. A `multipart/form-data` body changes nothing, as in Restify for PHP: send files with `PUT` or `POST`."
    } else {
        "Checks every field's rules, so a field with a `required` rule must be sent. Fields left out keep their values. `POST` on the same path does the same."
    };

    operation(
        repository,
        name,
        format!("Update a {}", repository.model),
        json!({
            "description": description,
            "parameters": [id()],
            "requestBody": input_body(&format!("{key}.update"), !patch && has_uploads(&repository.openapi.update)),
            "responses": responses(json!({ "200": response("The changed record.", &format!("{key}.document")) }), &["Unauthorized", "Forbidden", "NotFound", "UnprocessableEntity"]),
        }),
    )
}

/// A body of the input schema `schema`. An input with a file field also takes a
/// `multipart/form-data` body, the only one that can hold a file.
fn input_body(schema: &str, files: bool) -> Value {
    let mut body = body(schema);
    if files {
        body["content"]["multipart/form-data"] = body["content"]["application/json"].clone();
    }

    body
}

/// `DELETE /{repository}/{id}/field/{field}`, which a repository with a file field serves.
fn delete_file(repository: &RepositoryInfo) -> Value {
    operation(
        repository,
        "delete-file",
        format!("Delete the file of a {}'s file field", repository.model),
        json!({
            "description": "Deletes the file that a file field holds and clears the field, as the update permission allows. A field that isn't a deletable file field answers 404.",
            "parameters": [id(), {
                "name": "field",
                "in": "path",
                "required": true,
                "description": "The file field's attribute, such as `avatar`.",
                "schema": { "type": "string" },
            }],
            "responses": responses(json!({ "204": { "description": "Deleted. The response has no body." } }), &["Unauthorized", "Forbidden", "NotFound"]),
        }),
    )
}

fn delete(repository: &RepositoryInfo) -> Value {
    operation(
        repository,
        "delete",
        format!("Delete a {}", repository.model),
        json!({
            "parameters": [id()],
            "responses": responses(json!({ "204": { "description": "Deleted. The response has no body." } }), &["Unauthorized", "Forbidden", "NotFound"]),
        }),
    )
}
