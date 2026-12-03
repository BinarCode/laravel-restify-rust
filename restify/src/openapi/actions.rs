//! The operations of a repository's actions and getters: their listings, the two action endpoints
//! that `?action=` picks from, and one path per getter.

use serde_json::{Value, json};

use super::{Operation, id, operation, response, responses};
use crate::actions::Place;
use crate::registry::{CustomInfo, RepositoryInfo};

pub(super) fn operations(prefix: &str, repository: &RepositoryInfo) -> Vec<Operation> {
    let uri_key = &repository.uri_key;
    let mut operations = Vec::new();

    for (kind, list) in [("action", &repository.actions), ("getter", &repository.getters)] {
        if list.is_empty() {
            continue;
        }
        for show in [false, true] {
            let member = if show { "/{id}" } else { "" };
            operations.push((
                format!("{prefix}/{uri_key}{member}/{kind}s"),
                "get",
                listing(repository, kind, show),
            ));
        }
    }

    for show in [false, true] {
        let actions: Vec<&CustomInfo> = repository
            .actions
            .iter()
            .filter(|action| action.openapi.place.shown(show))
            .collect();
        if !actions.is_empty() {
            let member = if show { "/{id}" } else { "" };
            operations.push((
                format!("{prefix}/{uri_key}{member}/actions"),
                "post",
                perform(repository, &actions, show),
            ));
        }
    }

    for getter in &repository.getters {
        let places: &[bool] = match getter.openapi.place {
            Place::Show => &[true],
            Place::IndexAndShow => &[false, true],
            Place::Index | Place::Standalone => &[false],
        };
        for &show in places {
            let member = if show { "/{id}" } else { "" };
            operations.push((
                format!("{prefix}/{uri_key}{member}/getters/{}", getter.uri_key),
                "get",
                run_getter(repository, getter, show),
            ));
        }
    }

    operations
}

/// `GET /posts/actions` and its siblings: the operations a request sees.
fn listing(repository: &RepositoryInfo, kind: &str, show: bool) -> Value {
    let item = if kind == "action" {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "description": { "type": "string" },
                "destructive": { "type": "boolean" },
                "uriKey": { "type": "string", "description": "The value of `?action=` that runs it." },
                "payload": { "description": "The input's validation rules as Laravel writes them, by field, or `[]` when it has none." },
            },
            "required": ["name", "description", "destructive", "uriKey", "payload"],
        })
    } else {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "uriKey": { "type": "string", "description": "The last segment of the getter's path." },
            },
            "required": ["name", "uriKey"],
        })
    };
    let target = if show { "one record" } else { "the list" };
    let mut errors = vec!["Unauthorized", "Forbidden"];
    if show {
        errors.push("NotFound");
    }

    operation(
        repository,
        &format!("{kind}s.{}", if show { "show" } else { "index" }),
        format!("The {kind}s on {target}"),
        json!({
            "description": format!("The {kind}s the request may run on {target}. Those it can't see are left out."),
            "parameters": if show { vec![id()] } else { Vec::new() },
            "responses": responses(
                json!({ "200": {
                    "description": format!("The {kind}s."),
                    "content": { "application/json": { "schema": {
                        "type": "object",
                        "properties": { "data": { "type": "array", "items": item } },
                        "required": ["data"],
                    } } },
                } }),
                &errors,
            ),
        }),
    )
}

/// `POST /posts/actions` or `POST /posts/{id}/actions`: runs the action `?action=` names.
fn perform(repository: &RepositoryInfo, actions: &[&CustomInfo], show: bool) -> Value {
    let keys: Vec<&str> = actions.iter().map(|action| action.uri_key.as_str()).collect();
    let lines: Vec<String> = actions
        .iter()
        .map(|action| match action.openapi.description {
            "" => format!("- `{}`: {}", action.uri_key, action.name),
            description => format!("- `{}`: {description}", action.uri_key),
        })
        .collect();
    let target = if show { "one record" } else { "the list" };
    let mut parameters = if show { vec![id()] } else { Vec::new() };
    parameters.push(json!({
        "name": "action", "in": "query", "required": true,
        "description": "The `uriKey` of the action to run.",
        "schema": { "type": "string", "enum": keys },
    }));

    operation(
        repository,
        if show {
            "actions.perform-show"
        } else {
            "actions.perform"
        },
        format!("Run an action on {target}"),
        json!({
            "description": format!("Runs the action `?action=` names. `/action` is another name for this path.\n\n{}", lines.join("\n")),
            "parameters": parameters,
            "requestBody": {
                "required": false,
                "content": { "application/json": { "schema": {
                    "anyOf": actions
                        .iter()
                        .map(|action| if show { &action.openapi.show_body } else { &action.openapi.body })
                        .cloned()
                        .collect::<Vec<_>>(),
                } } },
            },
            "responses": responses(
                json!({ "200": response("What the action answered.", "Output") }),
                &["Unauthorized", "Forbidden", "NotFound", "UnprocessableEntity"],
            ),
        }),
    )
}

/// `GET /posts/getters/stats` or `GET /posts/{id}/getters/word-count`.
fn run_getter(repository: &RepositoryInfo, getter: &CustomInfo, show: bool) -> Value {
    let mut errors = vec!["Unauthorized", "Forbidden"];
    if show {
        errors.push("NotFound");
    }
    let mut operation_object = json!({
        "parameters": if show { vec![id()] } else { Vec::new() },
        "responses": responses(json!({ "200": response("What the getter answered.", "Output") }), &errors),
    });
    if !getter.openapi.description.is_empty() {
        operation_object["description"] = json!(getter.openapi.description);
    }

    // A getter on the list and on one model has two operations, and each needs its own id.
    let name = if show && getter.openapi.place == Place::IndexAndShow {
        format!("getter.{}.show", getter.uri_key)
    } else {
        format!("getter.{}", getter.uri_key)
    };

    operation(
        repository,
        &name,
        format!("The {} getter", getter.name),
        operation_object,
    )
}
