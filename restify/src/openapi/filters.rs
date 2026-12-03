//! The operations of the advanced filters' endpoints, and of the global search for the
//! repositories it looks in.

use serde_json::{Value, json};

use super::{Operation, operation, query_parameter, reference, response, responses};
use crate::registry::RepositoryInfo;

pub(super) fn operations(prefix: &str, repository: &RepositoryInfo) -> Vec<Operation> {
    let collection = format!("{prefix}/{}", repository.uri_key);
    let mut operations = vec![
        (format!("{collection}/filters"), "get", listing(repository)),
        (
            format!("{collection}/apply-restify-advanced-filters"),
            "post",
            apply(repository),
        ),
    ];
    // Each searchable repository adds the same operation, so the path appears once.
    if repository.global_search.is_some() {
        operations.push((format!("{prefix}/search"), "get", search()));
    }

    operations
}

fn listing(repository: &RepositoryInfo) -> Value {
    let key = &repository.uri_key;
    let names = "`matches`, `sortables` or `searchables`, comma-separated";

    operation(
        repository,
        "filters",
        format!("List the filters of {key}"),
        json!({
            "description": "Lists the advanced filters the user may apply with `filters`. `include` adds the list's own parameters; `only` lists just those.",
            "parameters": [
                { "name": "include", "in": "query", "description": format!("Also list these: {names}."), "schema": { "type": "string" } },
                { "name": "only", "in": "query", "description": format!("List only these: {names}."), "schema": { "type": "string" } },
            ],
            "responses": responses(
                json!({ "200": { "description": "The filters.", "content": { "application/json": { "schema": {
                    "type": "object",
                    "properties": { "data": { "type": "array", "items": { "type": "object" } } },
                    "required": ["data"],
                } } } } }),
                &["Unauthorized", "Forbidden"],
            ),
        }),
    )
}

fn apply(repository: &RepositoryInfo) -> Value {
    let key = &repository.uri_key;
    let parameters: Vec<Value> = repository.openapi.list["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| name.as_str() != "filters")
        .map(|(name, schema)| query_parameter(name, schema))
        .collect();

    operation(
        repository,
        "filters.apply",
        format!("List {key} with advanced filters"),
        json!({
            "description": "Lists as the list does, with the advanced filters sent as JSON in the body instead of `filters`.",
            "parameters": parameters,
            "requestBody": { "content": { "application/json": { "schema": {
                "type": "object",
                "properties": { "filters": {
                    "type": "array",
                    "description": "The filters to apply, each `{\"key\": .., \"value\": ..}`.",
                    "items": { "type": "object", "properties": { "key": { "type": "string" }, "value": {} }, "required": ["key"] },
                } },
            } } } },
            "responses": responses(json!({ "200": response("A page.", &format!("{key}.page")) }), &["Unauthorized", "Forbidden", "UnprocessableEntity"]),
        }),
    )
}

fn search() -> Value {
    json!({
        "operationId": "search",
        "summary": "Search every globally searchable repository",
        "description": "Searches each repository as its list does, and returns a few results of each that the user may see.",
        "parameters": [
            { "name": "search", "in": "query", "description": "Text to look for.", "schema": { "type": "string" } },
        ],
        "responses": responses(
            json!({ "200": { "description": "The results.", "content": { "application/json": { "schema": {
                "type": "object",
                "properties": { "data": { "type": "array", "items": reference("SearchResult") } },
                "required": ["data"],
            } } } } }),
            &["Unauthorized"],
        ),
    })
}
