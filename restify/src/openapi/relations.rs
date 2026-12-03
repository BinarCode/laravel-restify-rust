//! The operations of a repository's relationships: the nested routes, such as
//! `/posts/{id}/comments`, and the attach, detach and sync of a many-to-many relationship.

use laravel::str::Str;
use serde_json::{Value, json};

use super::{Operation, body, id, operation, response, responses};
use crate::registry::{RelationshipInfo, RepositoryInfo};

pub(super) fn operations(prefix: &str, repository: &RepositoryInfo) -> Vec<Operation> {
    let member = format!("{prefix}/{}/{{id}}", repository.uri_key);
    let mut operations = Vec::new();

    for relationship in &repository.relationships {
        let list = format!("{member}/{}", relationship.repository);
        let one = format!("{list}/{{relatedId}}");

        operations.push((list.clone(), "get", index(repository, relationship)));
        if relationship.creates {
            operations.push((list, "post", store(repository, relationship)));
        }
        operations.push((one.clone(), "get", show(repository, relationship)));
        operations.push((one.clone(), "put", update(repository, relationship, "update")));
        operations.push((one.clone(), "patch", update(repository, relationship, "patch")));
        operations.push((one, "delete", delete(repository, relationship)));

        if relationship.many {
            for change in ["attach", "detach", "sync"] {
                operations.push((
                    format!("{member}/{change}/{}", relationship.name),
                    "post",
                    write(repository, relationship, change),
                ));
            }
        }
    }

    operations
}

/// The path parameter of the related record's key.
fn related_id() -> Value {
    json!({ "name": "relatedId", "in": "path", "required": true, "description": "The key of the related record.", "schema": { "type": "string" } })
}

/// The id of a nested operation, such as `posts.comments.index`.
fn name(relationship: &RelationshipInfo, what: &str) -> String {
    format!("{}.{what}", relationship.repository)
}

fn index(repository: &RepositoryInfo, relationship: &RelationshipInfo) -> Value {
    let related = &relationship.repository;

    operation(
        repository,
        &name(relationship, "index"),
        format!("List the {related} of a {}", repository.model),
        json!({
            "description": format!("Lists the {related} of one {}, as `GET /{related}` lists them, with the same parameters. The request must be allowed to show the {}.", repository.model, repository.model),
            "parameters": [id()],
            "responses": responses(json!({ "200": response("A page.", &format!("{related}.page")) }), &["Unauthorized", "Forbidden", "NotFound", "UnprocessableEntity"]),
        }),
    )
}

fn show(repository: &RepositoryInfo, relationship: &RelationshipInfo) -> Value {
    let related = &relationship.repository;

    operation(
        repository,
        &name(relationship, "show"),
        format!("Show one of the {related} of a {}", repository.model),
        json!({
            "description": format!("Shows a record of {related} that belongs to the {}. A record of another {} is not found.", repository.model, repository.model),
            "parameters": [id(), related_id()],
            "responses": responses(json!({ "200": response("The record.", &format!("{related}.document")) }), &["Unauthorized", "Forbidden", "NotFound"]),
        }),
    )
}

fn store(repository: &RepositoryInfo, relationship: &RelationshipInfo) -> Value {
    let related = &relationship.repository;
    let mut created = response("The new record.", &format!("{related}.document"));
    created["headers"] = json!({ "Location": {
        "description": format!("The new record's own path, such as `/api/restify/{related}/9`."),
        "schema": { "type": "string" },
    } });

    operation(
        repository,
        &name(relationship, "store"),
        format!("Create one of the {related} of a {}", repository.model),
        json!({
            "description": format!("Creates a record of {related} that belongs to the {}, which the request must be allowed to update. The {}'s key is set for you; sending another one is refused.", repository.model, repository.model),
            "parameters": [id()],
            "requestBody": body(&format!("{related}.store")),
            "responses": responses(json!({ "201": created }), &["Unauthorized", "Forbidden", "NotFound", "UnprocessableEntity"]),
        }),
    )
}

fn update(repository: &RepositoryInfo, relationship: &RelationshipInfo, what: &str) -> Value {
    let related = &relationship.repository;

    operation(
        repository,
        &name(relationship, what),
        format!("Update one of the {related} of a {}", repository.model),
        json!({
            "description": format!("Changes a record of {related} that belongs to the {}, which the request must be allowed to update. `POST` on the same path is a full update, as `PUT` is.", repository.model),
            "parameters": [id(), related_id()],
            "requestBody": body(&format!("{related}.update")),
            "responses": responses(json!({ "200": response("The changed record.", &format!("{related}.document")) }), &["Unauthorized", "Forbidden", "NotFound", "UnprocessableEntity"]),
        }),
    )
}

fn delete(repository: &RepositoryInfo, relationship: &RelationshipInfo) -> Value {
    let related = &relationship.repository;

    operation(
        repository,
        &name(relationship, "delete"),
        format!("Delete one of the {related} of a {}", repository.model),
        json!({
            "description": format!("Deletes a record of {related} that belongs to the {}, which the request must be allowed to update.", repository.model),
            "parameters": [id(), related_id()],
            "responses": responses(json!({ "204": { "description": "Deleted. The response has no body." } }), &["Unauthorized", "Forbidden", "NotFound"]),
        }),
    )
}

/// An attach, a detach or a sync.
fn write(repository: &RepositoryInfo, relationship: &RelationshipInfo, change: &str) -> Value {
    let name = relationship.name;
    let ids = json!({
        "description": "The keys of the related records, or one key alone.",
        "oneOf": [
            { "type": "array", "items": { "type": ["integer", "string"] } },
            { "type": ["integer", "string"] },
        ],
    });
    let mut properties = serde_json::Map::new();
    properties.insert(name.to_owned(), ids);
    if change == "attach" {
        for pivot in &relationship.pivots {
            properties.insert(
                (*pivot).to_owned(),
                json!({ "description": format!("The `{pivot}` column of each new join row.") }),
            );
        }
    }
    let (status, success, description) = match change {
        "attach" => (
            "201",
            json!({ "description": "The new join rows: the two keys, the morph type of a polymorphic relationship, and the pivot values sent.", "content": { "application/json": { "schema": { "type": "object", "properties": { "data": { "type": "array", "items": { "type": "object" } } }, "required": ["data"] } } } }),
            format!(
                "Links the records to the {}. Asked once for each record with `Action::Attach(\"{name}\")`.",
                repository.model
            ),
        ),
        "detach" => (
            "204",
            json!({ "description": "Unlinked. The response has no body." }),
            format!(
                "Unlinks the records from the {}. Asked once for each record with `Action::Detach(\"{name}\")`.",
                repository.model
            ),
        ),
        _ => (
            "200",
            json!({ "description": "Synced. The body is an empty array.", "content": { "application/json": { "schema": { "type": "array", "maxItems": 0 } } } }),
            format!(
                "Links exactly these records to the {}, and unlinks the others. Join rows that stay keep their columns. Asked once with `Action::Sync(\"{name}\")`.",
                repository.model
            ),
        ),
    };

    operation(
        repository,
        &format!("{change}.{name}"),
        format!("{} {name}", change.upper_first()),
        json!({
            "description": description,
            "parameters": [id()],
            "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "properties": properties } } } },
            "responses": responses(json!({ status: success }), &["Unauthorized", "Forbidden", "NotFound", "UnprocessableEntity"]),
        }),
    )
}
