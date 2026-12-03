//! Authorization: every question Restify asks `Repository::authorize`.
//!
//! Operations never call `Repository::authorize` themselves. They ask here, so the order of the
//! checks and the answer to a refusal are decided in one place.
//!
//! A refusal is an error with the status `403`. Restify answers it with Restify for PHP's text for
//! the question asked, whatever the repository's message was, because PHP's policies only say yes
//! or no. Any other error, such as a `404` or a failed query, is answered as it is.

use laravel::prelude::*;

use crate::definition::definition;
use crate::error;
use crate::repository::{Action, Repository};

/// Checks that the request may use the repository at all. Every operation asks this first,
/// before it looks for a model, so a request that may not use the repository learns nothing of
/// what the repository holds.
pub(crate) async fn repository<R: Repository>(request: &Request) -> laravel::Result<()> {
    R::authorize(Action::AllowRestify, request, None)
        .await
        .map_err(|refused| answer(refused, || error::not_allowed(&definition::<R>().uri_key)))
}

/// Checks that the request may perform `action`. `model` is the model the action is on, when it
/// is on one.
pub(crate) async fn action<R: Repository>(
    request: &Request,
    action: Action,
    model: Option<&R::Model>,
) -> laravel::Result<()> {
    R::authorize(action, request, model).await.map_err(|refused| {
        answer(refused, || match action {
            Action::Store => error::store_refused(),
            Action::StoreBulk => error::store_bulk_refused(),
            _ => error::forbidden(),
        })
    })
}

/// Returns whether the request may perform `action`: `false` for a refusal, where [`action`]
/// would answer `403`.
pub(crate) async fn allowed<R: Repository>(
    request: &Request,
    action: Action,
    model: Option<&R::Model>,
) -> laravel::Result<bool> {
    match R::authorize(action, request, model).await {
        Ok(()) => Ok(true),
        Err(error) if refusal(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Returns the rows of a page that the request may [`Action::Show`]. The others are left out,
/// after the page was counted, as in Restify for PHP: the page's `meta` still counts them.
pub(crate) async fn rows<'a, R: Repository>(
    request: &Request,
    rows: &'a [R::Model],
) -> laravel::Result<Vec<&'a R::Model>> {
    let mut shown = Vec::with_capacity(rows.len());

    for row in rows {
        if allowed::<R>(request, Action::Show, Some(row)).await? {
            shown.push(row);
        }
    }

    Ok(shown)
}

/// Whether an error from `Repository::authorize` is a refusal.
fn refusal(error: &laravel::Error) -> bool {
    error.status() == StatusCode::FORBIDDEN
}

/// Gives a refusal PHP's text, and passes any other error on.
fn answer(error: laravel::Error, refused: impl FnOnce() -> laravel::Error) -> laravel::Error {
    if refusal(&error) { refused() } else { error }
}
