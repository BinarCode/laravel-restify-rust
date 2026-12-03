//! `GET /search`: the global search, served once for every repository that
//! [`Restify::global_search`](crate::Restify::global_search) added.

use laravel::container::Inject;
use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::{Value, json};

use crate::query::{self, Params};
use crate::registry::Registry;

pub(crate) fn routes(route: &mut Router) {
    route.get("/search", search);
}

/// Answers `{"data": [..]}`: every repository's results, one after the other.
async fn search(registry: Inject<Registry>, mut request: Request) -> laravel::Result<Json<Value>> {
    let params = Params::of_request(&request);
    let found = query::search(&registry, &mut request, &params).await?;
    let results: Vec<Value> = found.into_iter().flat_map(|found| found.results).collect();

    Ok(Json(json!({ "data": results })))
}
