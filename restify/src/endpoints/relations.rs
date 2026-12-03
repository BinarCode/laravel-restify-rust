//! Relationship writes and nested routes, at Restify for PHP's URLs:
//!
//! - `POST /teams/1/attach/users`, `/detach/users` and `/sync/users` change a many-to-many
//!   relationship declared with `Related::many`.
//! - `/posts/1/comments` and `/posts/1/comments/2` list, show, create, update and delete the
//!   comments of one post, through the comments' repository.
//!
//! The router prefers a fixed path segment, such as `actions`, to a parameter, so these routes
//! never hide another family's.

use laravel::http::Created;
use laravel::prelude::*;
use laravel::routing::Router;

use super::Paths;
use crate::definition::definition;
use crate::ops::{self, Write};
use crate::related::{Answer, Change, Op};
use crate::repository::Repository;

type Parent = Params<(String, String)>;
type Child = Params<(String, String, String)>;

pub(super) fn routes<R: Repository>(route: &mut Router) {
    let Paths { member, .. } = Paths::of::<R>();

    route.post(
        &format!("{member}/attach/{{relation}}"),
        |Params((key, name)): Parent, request| write::<R>(key, name, Change::Attach, request),
    );
    route.post(
        &format!("{member}/detach/{{relation}}"),
        |Params((key, name)): Parent, request| write::<R>(key, name, Change::Detach, request),
    );
    route.post(
        &format!("{member}/sync/{{relation}}"),
        |Params((key, name)): Parent, request| write::<R>(key, name, Change::Sync, request),
    );

    let list = format!("{member}/{{related}}");
    let one = format!("{list}/{{id}}");
    route.get(&list, |Params((key, uri)): Parent, request| {
        nested::<R>(key, uri, Op::Index, request)
    });
    route.post(&list, |Params((key, uri)): Parent, request| {
        let parent = definition::<R>().uri_key.clone();
        nested::<R>(key, uri, Op::Store(parent), request)
    });
    route.get(&one, |Params((key, uri, id)): Child, request| {
        nested::<R>(key, uri, Op::Show(id), request)
    });
    // As on the repository's own routes, `POST` is a full update.
    route.put(&one, |Params((key, uri, id)): Child, request| {
        nested::<R>(key, uri, Op::Update(id, Write::Update), request)
    });
    route.post(&one, |Params((key, uri, id)): Child, request| {
        nested::<R>(key, uri, Op::Update(id, Write::Update), request)
    });
    route.patch(&one, |Params((key, uri, id)): Child, request| {
        nested::<R>(key, uri, Op::Update(id, Write::Patch), request)
    });
    route.delete(&one, |Params((key, uri, id)): Child, request| {
        nested::<R>(key, uri, Op::Destroy(id), request)
    });
}

/// Answers an attach with `201`, a detach with `204` and a sync with `200`, as Restify for PHP
/// does.
async fn write<R: Repository>(
    key: String,
    name: String,
    change: Change,
    mut request: Request,
) -> laravel::Result<Response> {
    let body = ops::change::<R>(&mut request, &key, &name, change).await?;

    Ok(match change {
        Change::Attach => Created(body).into_response(),
        Change::Detach => StatusCode::NO_CONTENT.into_response(),
        Change::Sync => Json(body).into_response(),
    })
}

/// Answers a create as [`created`](super::created) does, with the new record's own path, such as
/// `/api/restify/comments/6`.
async fn nested<R: Repository>(key: String, uri: String, op: Op, mut request: Request) -> laravel::Result<Response> {
    Ok(match ops::nested::<R>(&mut request, &key, &uri, op).await? {
        Answer::Json(body) => Json(body).into_response(),
        Answer::Created(body, uri_key) => super::created(&uri_key, body).await?,
        Answer::Deleted => StatusCode::NO_CONTENT.into_response(),
    })
}
