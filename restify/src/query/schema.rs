//! The JSON Schema of the list's parameters, which the OpenAPI document lists as query parameters.
//! The `-index` MCP tool writes its own, as Restify for PHP's `indexToolSchema` does.

use serde_json::{Map, Value, json};

use crate::definition::Definition;
use crate::field::{Field, MatchKind, ScopeKind};
use crate::repository::Repository;

/// Returns the schema of the list's parameters: search, sort, page, perPage, related, the
/// filters, and when the repository declares them, the advanced filters and grouping.
pub(crate) fn index_schema<R: Repository>(definition: &Definition<R>) -> Value {
    let names = &definition.names;
    let mut properties = Map::new();

    if !names.search.is_empty() {
        properties.insert(
            "search".to_owned(),
            json!({ "type": "string", "description": format!("Text to look for in: {}.", names.search.join(", ")) }),
        );
    }
    if !names.sort.is_empty() {
        let sorts: Vec<String> = names
            .sort
            .iter()
            .flat_map(|name| [(*name).to_owned(), format!("-{name}")])
            .collect();
        properties.insert(
            "sort".to_owned(),
            json!({
                "type": "string",
                "description": format!(
                    "Columns to sort by, comma-separated. A leading - sorts descending. One or more of: {}.",
                    sorts.join(", ")
                ),
            }),
        );
    }
    properties.insert(
        "page".to_owned(),
        json!({ "type": "integer", "minimum": 1, "description": "The page to return." }),
    );
    properties.insert(
        "perPage".to_owned(),
        json!({
            "type": "integer",
            "minimum": 1,
            "description": format!("How many records a page holds. Defaults to {}.", R::PER_PAGE),
        }),
    );

    if let Some(related) = crate::related::schema(definition) {
        properties.insert(crate::related::PARAMETER.to_owned(), related);
    }

    for &(name, kind) in &names.matches {
        properties.insert(
            name.to_owned(),
            json!({
                "type": "string",
                "description": format!("{} `null` keeps the records without a value.", keeps(name, kind)),
            }),
        );
        properties.insert(
            format!("-{name}"),
            json!({ "type": "string", "description": format!("The opposite of the {name} filter.") }),
        );
    }

    let advanced: Vec<&str> = definition
        .scopes
        .iter()
        .filter(|scope| matches!(scope.kind, ScopeKind::Advanced(_)))
        .map(|scope| scope.name)
        .collect();
    if !advanced.is_empty() {
        properties.insert(
            "filters".to_owned(),
            json!({
                "type": "string",
                "description": format!(
                    "Advanced filters: a base64-encoded JSON list of {{\"key\": .., \"value\": ..}}. The keys: {}.",
                    advanced.join(", ")
                ),
            }),
        );
    }
    let groups: Vec<&str> = definition
        .fields
        .iter()
        .filter_map(Field::grouping)
        .map(|column| column.name)
        .collect();
    if !groups.is_empty() {
        properties.insert(
            "group_by".to_owned(),
            json!({
                "type": "string",
                "description": format!("Columns to group by, comma-separated. One or more of: {}.", groups.join(", ")),
            }),
        );
    }

    json!({ "type": "object", "properties": properties, "additionalProperties": false })
}

/// Says what the filter `name` keeps. A scope has no kind: it does what the repository wrote.
fn keeps(name: &str, kind: Option<MatchKind>) -> String {
    match kind {
        Some(MatchKind::Text) => format!("Keeps the records whose {name} is exactly this value."),
        Some(MatchKind::Integer) => format!("Keeps the records whose {name} is this whole number."),
        Some(MatchKind::Bool) => {
            format!("Keeps the records whose {name} is true; `false` or `0` keeps those that are false or empty.")
        }
        Some(MatchKind::Datetime) => {
            format!("Keeps the records whose {name} is on this day (YYYY-MM-DD), or between two comma-separated dates.")
        }
        Some(MatchKind::Between) => format!("Keeps the records whose {name} is between two comma-separated values."),
        Some(MatchKind::Array) => format!("Keeps the records whose {name} is one of these comma-separated values."),
        None => format!("Filters the records by {name}."),
    }
}
