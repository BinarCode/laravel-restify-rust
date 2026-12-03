//! The tools that list, show, create, update and delete, as Restify for PHP's `IndexTool`,
//! `ShowTool`, `StoreTool`, `UpdateTool` and `DeleteTool`.

use laravel::model::Model;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use super::{Operation, Tool, id_of, input, object, params_of, text};
use crate::definition::{Definition, definition};
use crate::describe::{Listed, require, without_additional_properties};
use crate::field::{MatchKind, View};
use crate::ops::{self, Write};
use crate::repository::{McpTools, Repository};
use crate::schema::{Schema, without_uploads};

pub(super) fn tools<R: Repository>(allowed: McpTools) -> Vec<Tool> {
    let definition = definition::<R>();
    let key = definition.uri_key.clone();
    let label = crate::query::words(&key);
    let model = R::Model::META.name;
    let tool = |operation: Operation, verb: &str, title: &str, description: String, input_schema: Value, call| Tool {
        name: format!("{key}-{verb}-tool"),
        title: format!("{label} {title}"),
        description,
        input_schema,
        operation,
        repository: key.clone(),
        model,
        key: None,
        destructive: false,
        visible: None,
        call,
    };
    let include = || text("Comma-separated list of relationships to include");
    let mut tools = Vec::new();

    if allowed.index {
        tools.push(tool(
            Operation::Index,
            "index",
            "Index",
            format!("Lists {key} a page at a time, with optional search, filters, sorting and relationships."),
            index_schema(&definition),
            Box::new(|request, arguments| {
                Box::pin(async move { ops::index::<R>(request, &params_of(&arguments), View::McpIndex).await })
            }),
        ));
    }
    if allowed.show {
        tools.push(tool(
            Operation::Show,
            "show",
            "Show",
            format!("Retrieve a single {model} record by ID from the {key} repository with optional relationship loading."),
            object(
                json!({ "id": text(format!("The ID of the {model} to retrieve")), "include": relationships(&definition) }),
                &["id"],
            ),
            Box::new(|request, arguments| {
                Box::pin(async move {
                    // PHP answers the resource itself, without the `data` the endpoint wraps it in.
                    let mut document =
                        ops::show::<R>(request, &id_of(&arguments), &params_of(&arguments), View::McpShow).await?;
                    Ok(document["data"].take())
                })
            }),
        ));
    }
    if allowed.store {
        tools.push(tool(
            Operation::Store,
            "store",
            "Create",
            format!("Create a new {model} record in the {key} repository with the provided data."),
            // A tool's arguments are JSON, which can't hold a file, so a file field isn't listed.
            with_property(without_uploads(R::Store::schema()), "include", include()),
            Box::new(|request, arguments| {
                Box::pin(async move {
                    let params = params_of(&arguments);
                    let input = input(request, arguments);
                    let document = ops::store::<R>(request, input, View::McpShow).await?;
                    written::<R>(request, document, &R::Store::schema(), &params).await
                })
            }),
        ));
    }
    if allowed.update {
        let mut schema = with_property(without_uploads(R::Update::schema()), "include", include());
        require(
            &mut schema,
            "id",
            text(format!("The ID of the {model} to update")),
            Listed::First,
        );
        // The tool updates as `PUT` does, so it lists the fields a full update must send.
        let listed: Vec<Value> = R::Update::required()
            .iter()
            .filter(|name| schema["properties"].get(**name).is_some())
            .map(|name| json!(name))
            .collect();
        if let Some(required) = schema["required"].as_array_mut() {
            required.extend(listed);
        }
        tools.push(tool(
            Operation::Update,
            "update",
            "Update",
            format!("Update an existing {model} record by ID in the {key} repository with the provided data."),
            schema,
            Box::new(|request, arguments| {
                Box::pin(async move {
                    // PHP's tool updates as `PUT` does: a field with a `required` rule must be sent.
                    let key = ops::key(arguments.get("id"))?;
                    let params = params_of(&arguments);
                    let input = input(request, arguments);
                    let document = ops::update::<R>(request, &key, input, Write::Update, View::McpShow).await?;
                    written::<R>(request, document, &R::Update::schema(), &params).await
                })
            }),
        ));
    }
    if allowed.delete {
        tools.push(tool(
            Operation::Delete,
            "delete",
            "Delete",
            format!("Delete an existing {model} record by ID from the {key} repository."),
            object(
                json!({ "id": text(format!("The ID of the {model} to delete")) }),
                &["id"],
            ),
            Box::new(|request, arguments| {
                Box::pin(async move {
                    ops::destroy::<R>(request, &id_of(&arguments)).await?;
                    // PHP answers with the id as the agent sent it.
                    Ok(json!({ "id": arguments.get("id").cloned().unwrap_or_default(), "deleted": true }))
                })
            }),
        ));
    }

    tools
}

/// Returns the list's arguments as PHP's `indexToolSchema` writes them: `page`, `perPage`,
/// `include`, `search` and `sort` when the repository has them, and each filter, typed by its
/// match kind. A filter is negated with a leading `-`, which the schema doesn't list.
fn index_schema<R: Repository>(definition: &Definition<R>) -> Value {
    let key = &definition.uri_key;
    let names = &definition.names;
    let mut properties = Map::new();

    properties.insert(
        "page".to_owned(),
        json!({ "type": "number", "description": "Page number for pagination" }),
    );
    properties.insert(
        "perPage".to_owned(),
        json!({ "type": "number", "description": format!("Number of {key} per page") }),
    );
    properties.insert("include".to_owned(), relationships(definition));
    if !names.search.is_empty() {
        properties.insert(
            "search".to_owned(),
            text(format!(
                "Full-text search across: {} (search=term).",
                names.search.join(", ")
            )),
        );
    }
    // A repository that declares no sort may still be sorted by its qualified key, such as
    // `comments.id`, and PHP's schema lists it.
    let sorts = names.default_sort.clone().unwrap_or_else(|| names.sort.join(", "));
    properties.insert(
        "sort".to_owned(),
        text(format!(
            "Sort {key} by one of: {sorts}. Prefix with '-' for descending (sort=field or sort=-field)."
        )),
    );
    for &(name, kind) in &names.matches {
        let kind = match kind {
            Some(MatchKind::Integer) => "integer",
            Some(MatchKind::Bool) => "boolean",
            _ => "string",
        };
        properties.insert(
            name.to_owned(),
            json!({
                "type": kind,
                "description": format!("Filter on {name} ({name}=value). Prefix with '-' to negate (-{name}=value)."),
            }),
        );
    }

    object(Value::Object(properties), &[])
}

/// Returns the schema of `include`, which names the relationships to load, as `related` does on
/// the endpoint.
fn relationships<R: Repository>(definition: &Definition<R>) -> Value {
    let names: Vec<&str> = definition.related.iter().map(|related| related.name).collect();

    text(if names.is_empty() {
        "No relationships available for this resource.".to_owned()
    } else {
        format!(
            "Comma-separated list of relationships to include. Available relationships: {}. Pick columns with \
             relationship[column1|column2], and nest with a dot, such as relationship.nested.",
            names.join(", ")
        )
    })
}

/// Shapes the answer of a create or an update as PHP's tools do: only the attributes the input
/// may write, no `meta`, and the relationships `include` names.
async fn written<R: Repository>(
    request: &Request,
    mut document: Value,
    input: &Value,
    params: &crate::query::Params,
) -> laravel::Result<Value> {
    if let Some(attributes) = document["data"]["attributes"].as_object_mut() {
        attributes.retain(|name, _| input["properties"].get(name).is_some());
    }
    if let Some(data) = document["data"].as_object_mut() {
        data.remove("meta");
    }
    if params.has("include") {
        let key = document["data"]["id"].as_str().unwrap_or_default().to_owned();
        let mut shown = ops::show::<R>(request, &key, params, View::McpShow).await?;
        if let Some(relationships) = shown["data"].get_mut("relationships") {
            document["data"]["relationships"] = relationships.take();
        }
    }

    Ok(document)
}

/// Adds a property to an input's schema.
fn with_property(mut schema: Value, name: &str, property: Value) -> Value {
    schema["properties"][name] = property;

    without_additional_properties(schema)
}
