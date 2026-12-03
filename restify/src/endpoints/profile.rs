//! `GET`, `PUT` and `POST` at `/profile`, which `Restify::profile` adds. The behaviour is in
//! `ops/profile.rs`.

use laravel::auth::Authenticatable;
use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::Value;

use crate::field::View;
use crate::ops::{self, Input};
use crate::query;
use crate::repository::Repository;

pub(crate) fn routes<R: Repository>(route: &mut Router)
where
    R::Model: Authenticatable,
{
    route.get("/profile", show::<R>);
    route.put("/profile", update::<R>);
    route.post("/profile", update::<R>);
}

async fn show<R: Repository>(mut request: Request) -> laravel::Result<Json<Value>>
where
    R::Model: Authenticatable,
{
    let params = query::Params::of_request(&request);

    Ok(Json(ops::profile::show::<R>(&mut request, &params, View::Show).await?))
}

async fn update<R: Repository>(mut request: Request) -> laravel::Result<Json<Value>>
where
    R::Model: Authenticatable,
{
    Ok(Json(
        ops::profile::update::<R>(&mut request, Input::Body, View::Show).await?,
    ))
}
