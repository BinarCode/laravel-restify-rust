//! Bulk create, update and delete, with Restify for PHP's statuses and bodies.

use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::{Value, json};

use super::Paths;
use crate::bulk;
use crate::repository::Repository;

pub(super) fn routes<R: Repository>(route: &mut Router) {
    let Paths { collection, .. } = Paths::of::<R>();

    route.post(&format!("{collection}/bulk"), store::<R>);
    route.post(&format!("{collection}/bulk/update"), update::<R>);
    route.delete(&format!("{collection}/bulk/delete"), destroy::<R>);
}

/// Returns the JSON body, or `null` when it isn't JSON. `bulk` then answers `422` with "Send the
/// items as a JSON array." for any body that isn't an array. The framework's `Request::json` would
/// answer `400` for a body that isn't JSON instead; Restify for PHP has no such answer (its
/// recordings have none), so one `422` covers every wrong body.
fn body(request: &Request) -> Value {
    request
        .content()
        .and_then(|body| serde_json::from_slice(body).ok())
        .unwrap_or(Value::Null)
}

/// Answers `200` with `{"data": [..]}`.
async fn store<R: Repository>(mut request: Request) -> laravel::Result<Json<Value>> {
    let items = body(&request);

    Ok(Json(bulk::store::<R>(&mut request, items).await?))
}

/// Answers `200` with `{}`.
async fn update<R: Repository>(mut request: Request) -> laravel::Result<Json<Value>> {
    let items = body(&request);
    bulk::update::<R>(&mut request, items).await?;

    Ok(Json(json!({})))
}

/// Answers `200` with `[]`.
async fn destroy<R: Repository>(request: Request) -> laravel::Result<Json<Value>> {
    bulk::destroy::<R>(&request, body(&request)).await?;

    Ok(Json(json!([])))
}
