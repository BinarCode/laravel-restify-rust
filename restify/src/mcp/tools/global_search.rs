//! The `global-search` tool, as Restify for PHP's `GlobalSearchTool`: the same search as
//! `GET /search`, over the repositories that
//! [`Restify::global_search`](crate::Restify::global_search) added.
//!
//! Unlike the other tools it belongs to no repository, so the server lists it itself, first, in
//! both modes, as PHP does. PHP searches every repository unless one opts out; here a repository
//! must opt in, so with none added the tool is listed and finds nothing.

use std::sync::Arc;

use laravel::prelude::*;
use rmcp::model::{CallToolResult, ContentBlock, ToolAnnotations};
use serde_json::{Value, json};

use super::{object, params_of, text};
use crate::query;
use crate::registry::Registry;
use crate::schema::into_object;

/// The tool's name, which PHP gives it.
pub(crate) const NAME: &str = "global-search";

const TITLE: &str = "Global Search Tool";

/// Returns the tool as `tools/list` describes it, with each searchable repository's search
/// columns, as PHP describes them.
pub(crate) fn definition(registry: &Registry) -> rmcp::model::Tool {
    let fields = query::searchable(registry)
        .into_iter()
        .map(|(repository, _)| match repository.search.as_slice() {
            [] => format!("{} (No searchable fields available)", repository.uri_key),
            search => format!("{} ({})", repository.uri_key, search.join(", ")),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let schema = object(
        json!({
            "search": text(format!("Search query to find records across all repositories. Searchable fields by repository: {fields}")),
            "limit": {
                "type": "integer",
                "description": "Maximum number of results to return (default: uses each repository's globalSearchResults setting)",
            },
        }),
        &["search"],
    );

    rmcp::model::Tool::new(
        NAME,
        "Search across all repositories in the Laravel Restify application. Returns matching records from all searchable repositories with repository context, titles, and direct API links.",
        Arc::new(into_object(schema)),
    )
    .with_title(TITLE)
    .with_annotations(ToolAnnotations::with_title(TITLE).read_only(true))
}

/// Runs the search with the agent's `search` alone, as PHP does: it ignores `limit`, and each
/// repository returns at most its [`GlobalSearch::RESULTS`](crate::GlobalSearch::RESULTS).
///
/// PHP answers the JSON as text, without `structuredContent`, so this tool does too.
pub(crate) async fn call(
    registry: &Registry,
    request: &mut Request,
    arguments: &Value,
) -> laravel::Result<CallToolResult> {
    let params = params_of(&json!({ "search": arguments["search"] }));
    let found = query::search(registry, request, &params).await?;

    let searched: Vec<Value> = found
        .iter()
        .map(|found| json!({ "name": found.uri_key, "title": found.label }))
        .collect();
    let results: Vec<Value> = found.into_iter().flat_map(|found| found.results).collect();
    let total = results.len();
    let answer = json!({ "results": results, "total": total, "searched_repositories": searched });

    Ok(CallToolResult::success(vec![ContentBlock::text(answer.to_string())]))
}
