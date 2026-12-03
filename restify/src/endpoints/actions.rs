//! Actions and getters: listing them and running one, on the list and on one model, at Restify for
//! PHP's URLs.

use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::Value;

use super::Paths;
use crate::actions::{Kind, Reply, listing, perform};
use crate::ops::Input;
use crate::query;
use crate::repository::Repository;

pub(super) fn routes<R: Repository>(route: &mut Router) {
    let Paths { collection, member } = Paths::of::<R>();

    route.get(&format!("{collection}/actions"), |request: Request| {
        list::<R>(Kind::Action, None, request)
    });
    route.get(
        &format!("{member}/actions"),
        |Params(key): Params<String>, request: Request| list::<R>(Kind::Action, Some(key), request),
    );
    // `/action` is PHP's other name for `/actions`.
    for path in ["actions", "action"] {
        route.post(&format!("{collection}/{path}"), |request: Request| {
            act::<R>(None, request)
        });
        route.post(
            &format!("{member}/{path}"),
            |Params(key): Params<String>, request: Request| act::<R>(Some(key), request),
        );
    }
}

/// The getters, which a public repository serves without authentication.
pub(super) fn getters<R: Repository>(route: &mut Router) {
    let Paths { collection, member } = Paths::of::<R>();

    route.get(&format!("{collection}/getters"), |request: Request| {
        list::<R>(Kind::Getter, None, request)
    });
    route.get(
        &format!("{member}/getters"),
        |Params(key): Params<String>, request: Request| list::<R>(Kind::Getter, Some(key), request),
    );
    route.get(
        &format!("{collection}/getters/{{getter}}"),
        |Params(getter): Params<String>, request: Request| get::<R>(None, getter, request),
    );
    route.get(
        &format!("{member}/getters/{{getter}}"),
        |Params((key, getter)): Params<(String, String)>, request: Request| get::<R>(Some(key), getter, request),
    );
}

async fn list<R: Repository>(kind: Kind, key: Option<String>, request: Request) -> laravel::Result<Json<Value>> {
    Ok(Json(listing::<R>(&request, kind, key.as_deref()).await?))
}

/// Runs the action `?action=` names. The other parameters narrow an action on the list, as a
/// list's parameters do.
async fn act<R: Repository>(key: Option<String>, request: Request) -> laravel::Result<Reply> {
    let params = query::Params::of_request(&request);
    let action = params.values("action").next().map(str::to_owned);
    let params: query::Params = params
        .iter()
        .filter(|(name, _)| *name != "action")
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();

    perform::<R>(
        &request,
        Kind::Action,
        key.as_deref(),
        action.as_deref(),
        &params,
        Input::Body,
    )
    .await
}

async fn get<R: Repository>(key: Option<String>, getter: String, request: Request) -> laravel::Result<Reply> {
    let params: query::Params = std::iter::empty().collect();

    perform::<R>(
        &request,
        Kind::Getter,
        key.as_deref(),
        Some(&getter),
        &params,
        Input::Body,
    )
    .await
}
