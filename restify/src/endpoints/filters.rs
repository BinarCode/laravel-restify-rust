//! The advanced filters: their listing, and the list filtered by a JSON body.

use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::{Map, Value};

use super::Paths;
use crate::field::View;
use crate::ops;
use crate::query::{self, Params};
use crate::repository::Repository;

pub(super) fn routes<R: Repository>(route: &mut Router) {
    let Paths { collection, .. } = Paths::of::<R>();

    route.get(&format!("{collection}/filters"), listing::<R>);
    route.post(&format!("{collection}/apply-restify-advanced-filters"), apply::<R>);
}

async fn listing<R: Repository>(request: Request) -> laravel::Result<Json<Value>> {
    let params = Params::of_request(&request);

    Ok(Json(query::listing::<R>(&request, &params).await?))
}

/// The list, with the advanced filters of the body's `filters` instead of `?filters=`. A body
/// without `filters` uses `?filters=`, decoded as on `GET`. A body's `filters` that isn't a list
/// is a `422`; Restify for PHP answers it, and `?filters=` on this route, with a `500`.
async fn apply<R: Repository>(request: Request) -> laravel::Result<Json<Value>> {
    let params = Params::of_request(&request);
    let body: Map<String, Value> = request.parse().unwrap_or_default();
    let params = match body.get("filters") {
        Some(Value::String(text)) if text.is_empty() => params.with_filters(Value::Null),
        Some(filters) => params.with_filters(filters.clone()),
        None => params,
    };

    Ok(Json(ops::index::<R>(&request, &params, View::Index).await?))
}
