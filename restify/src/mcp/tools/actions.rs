//! A tool for each of a repository's actions and getters, as Restify for PHP's `ActionTool` and
//! `GetterTool`.

use laravel::model::Model;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Operation, Tool, id_of, input};
use crate::actions::{Custom, Kind, Place, perform};
use crate::definition::definition;
use crate::describe::{Listed, require, without_additional_properties};
use crate::repository::{McpTools, Repository};

pub(super) fn tools<R: Repository>(allowed: McpTools) -> Vec<Tool> {
    let definition = definition::<R>();
    let kinds = [(Kind::Action, allowed.actions), (Kind::Getter, allowed.getters)];

    kinds
        .into_iter()
        .filter(|(_, allowed)| *allowed)
        .flat_map(|(kind, _)| kind.list(&definition).iter().map(move |custom| tool::<R>(kind, custom)))
        .collect()
}

fn tool<R: Repository>(kind: Kind, custom: &Custom<R::Model>) -> Tool {
    let uri_key = definition::<R>().uri_key.clone();
    let model = R::Model::META.name;
    let key = custom.uri_key.clone();
    let place = custom.place;

    Tool {
        name: kind.tool(&uri_key, &key),
        title: custom.name.to_owned(),
        description: match custom.description {
            "" => description(kind, place, custom.name, model, &uri_key),
            description => description.to_owned(),
        },
        input_schema: schema(kind, custom, model),
        operation: match kind {
            Kind::Action => Operation::Action,
            Kind::Getter => Operation::Getter,
        },
        repository: uri_key,
        model,
        key: Some(key.clone()),
        destructive: kind == Kind::Action && custom.destructive,
        visible: Some({
            let key = key.clone();
            std::sync::Arc::new(move |request| {
                let key = key.clone();
                Box::pin(async move { visible::<R>(kind, &key, request).await })
            })
        }),
        call: Box::new(move |request, arguments| {
            let key = key.clone();
            Box::pin(async move { run::<R>(kind, place, &key, request, arguments).await })
        }),
    }
}

/// What PHP says an operation without a description does.
fn description(kind: Kind, place: Place, name: &str, model: &str, uri_key: &str) -> String {
    match (kind, place) {
        (Kind::Action, Place::Standalone) => {
            format!("Execute {name} action (standalone - no models required) in the {uri_key} repository.")
        }
        (Kind::Action, Place::Show) => {
            format!("Execute {name} action on a specific {model} record in the {uri_key} repository.")
        }
        (Kind::Action, Place::Index | Place::IndexAndShow) => {
            format!("Execute {name} action on {model} records in the {uri_key} repository.")
        }
        (Kind::Getter, Place::Show) => {
            format!("Execute {name} getter to retrieve data for a specific {model} record in the {uri_key} repository.")
        }
        (Kind::Getter, _) => format!("Execute {name} getter to retrieve data from the {uri_key} repository."),
    }
}

/// Returns the tool's arguments: the operation's input, with `resources` for an action on the
/// list and `id` for an operation on one model, as PHP's tools list them.
fn schema<M>(kind: Kind, custom: &Custom<M>, model: &str) -> Value {
    let mut schema = (custom.schema)();
    let mut add = |name: &str, property: Value| require(&mut schema, name, property, Listed::Last);

    match (kind, custom.place) {
        (Kind::Action, Place::Index | Place::IndexAndShow) => add(
            "resources",
            json!({
                "type": "array",
                "title": "resources",
                "description": format!("The ids of the resources {model} to perform the action on. Use string 'all' to select all resources."),
                "items": { "type": "string", "description": format!("The ID of the resource {model} to perform the action on.") },
            }),
        ),
        (_, Place::Show) => add(
            "id",
            json!({ "type": "string", "title": "id", "description": "The ID of the resource to perform the operation on." }),
        ),
        _ => {}
    }

    without_additional_properties(schema)
}

/// Whether the request sees the operation: its `can_see`.
async fn visible<R: Repository>(kind: Kind, key: &str, request: &Request) -> laravel::Result<bool> {
    let definition = definition::<R>();
    match kind.list(&definition).iter().find(|custom| custom.uri_key == key) {
        Some(custom) => (custom.can_see)(request).await,
        None => Ok(false),
    }
}

/// Runs the operation and answers as PHP's `actionTool` and `getterTool` do: the body under
/// `result`, or the refusal of `can_run` under `error`, which isn't a failed call.
async fn run<R: Repository>(
    kind: Kind,
    place: Place,
    key: &str,
    request: &mut Request,
    mut arguments: Value,
) -> laravel::Result<Value> {
    let id = (place == Place::Show).then(|| id_of(&arguments));
    if let Some(arguments) = arguments.as_object_mut() {
        // The schema asks for `resources`, but PHP's tool reads the ids from `repositories`.
        arguments.remove("resources");
        if kind == Kind::Action && place.selects() {
            let selection = selection(arguments.remove("repositories"));
            arguments.insert("repositories".to_owned(), selection);
        }
    }
    let params = std::iter::empty().collect();
    let input = input(request, arguments);
    let outcome = perform::<R>(request, kind, id.as_deref(), Some(key), &params, input).await;
    let mut answer = serde_json::Map::new();

    match outcome {
        Ok(reply) => {
            answer.insert("success".to_owned(), json!(true));
            answer.insert(kind.word().to_owned(), json!(key));
            answer.insert("result".to_owned(), reply.body);
        }
        Err(error) if error.status() == StatusCode::FORBIDDEN => {
            answer.insert("error".to_owned(), json!(error.to_string()));
            answer.insert(kind.word().to_owned(), json!(key));
        }
        Err(error) => return Err(error),
    }

    Ok(Value::Object(answer))
}

/// Reads `repositories` as PHP's tool does: a JSON text is decoded, and anything that isn't a
/// list of ids selects no model. So `"all"` and a missing value run the action on no model,
/// where the endpoint answers `422` for a missing one.
fn selection(repositories: Option<Value>) -> Value {
    let ids = match repositories {
        Some(Value::String(text)) => serde_json::from_str(&text).unwrap_or_default(),
        Some(value) => value,
        None => Value::Null,
    };

    match ids {
        Value::Array(ids) if !ids.is_empty() => Value::Array(ids),
        Value::Number(id) => json!([id]),
        // An id that can't be a key selects no row, and the list isn't empty, so the endpoint's
        // `required` rule lets it through.
        _ => json!([null]),
    }
}
