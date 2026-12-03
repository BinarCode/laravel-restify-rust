//! List, show, create, update and delete.

use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::Value;

use super::Paths;
use crate::definition::definition;
use crate::field::View;
use crate::ops::{self, Input, Write};
use crate::query;
use crate::repository::Repository;

pub(super) fn routes<R: Repository>(route: &mut Router) {
    let Paths { collection, member } = Paths::of::<R>();

    route.post(&collection, store::<R>);
    // Restify for PHP routes `POST /posts/1` as a full update, which lets a form send files.
    route.put(&member, update::<R>);
    route.post(&member, update::<R>);
    route.patch(&member, patch::<R>);
    route.delete(&member, destroy::<R>);
    route.delete(&format!("{member}/field/{{field}}"), delete_file::<R>);
}

/// The list and the show, which a public repository serves without authentication.
pub(super) fn reads<R: Repository>(route: &mut Router) {
    let Paths { collection, member } = Paths::of::<R>();

    route.get(&collection, index::<R>);
    route.get(&member, show::<R>);
}

async fn index<R: Repository>(request: Request) -> laravel::Result<Json<Value>> {
    let params = query::Params::of_request(&request);

    Ok(Json(ops::index::<R>(&request, &params, View::Index).await?))
}

async fn show<R: Repository>(Params(key): Params<String>, request: Request) -> laravel::Result<Json<Value>> {
    let params = query::Params::of_request(&request);

    Ok(Json(ops::show::<R>(&request, &key, &params, View::Show).await?))
}

async fn store<R: Repository>(mut request: Request) -> laravel::Result<Response> {
    let body = ops::store::<R>(&mut request, Input::Body, View::Index).await?;

    super::created(&definition::<R>().uri_key, body).await
}

async fn update<R: Repository>(Params(key): Params<String>, mut request: Request) -> laravel::Result<Json<Value>> {
    Ok(Json(
        ops::update::<R>(&mut request, &key, Input::Body, Write::Update, View::Index).await?,
    ))
}

async fn patch<R: Repository>(Params(key): Params<String>, mut request: Request) -> laravel::Result<Json<Value>> {
    Ok(Json(
        ops::update::<R>(&mut request, &key, Input::Body, Write::Patch, View::Index).await?,
    ))
}

async fn destroy<R: Repository>(Params(key): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    ops::destroy::<R>(&request, &key).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the file of a file field, such as `DELETE /api/restify/documents/1/field/cover`.
async fn delete_file<R: Repository>(
    Params((key, field)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<StatusCode> {
    ops::delete_file::<R>(&request, &key, &field).await?;

    Ok(StatusCode::NO_CONTENT)
}
