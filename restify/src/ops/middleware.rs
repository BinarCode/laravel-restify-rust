//! A repository's own middleware (`Repository::middleware`) where its operations are reached
//! without its own routes: its MCP tools, a nested route such as `/posts/1/comments`, the profile
//! and the global search.
//!
//! On the repository's own routes the router runs the middleware, and [`Ran`] marks the request
//! so they don't run twice.

use std::marker::PhantomData;

use laravel::http::{Middleware, Next, Response};
use laravel::prelude::*;
use serde_json::Value;

use crate::repository::Repository;

/// The most bytes of a refusal's body read for its message.
const REFUSAL_BYTES: usize = 64 * 1024;

/// Runs `R`'s middleware on the request, unless they already ran on it. The request then holds
/// what the middleware changed, as a handler gets it.
///
/// The middleware run before the operation, as a check: a middleware that answers instead of
/// passing the request on refuses the operation, and nothing a middleware does after `next`
/// applies. Restify for PHP runs a repository's middleware the same way (`thenReturn`).
///
/// # Errors
///
/// A middleware's refusal, with its status and its `message`.
pub(crate) async fn run<R: Repository>(request: &mut Request) -> laravel::Result<()> {
    let middleware = R::middleware();
    if middleware.is_empty() || request.extension::<Ran<R>>().is_some() {
        return Ok(());
    }
    let taken = std::mem::replace(request, Request::from_http(Default::default()));

    match crate::model::pass_through(&middleware, taken).await {
        Ok(passed) => {
            *request = passed;
            request.extensions_mut().insert(Ran::<R>::new());
            Ok(())
        }
        Err(answer) => Err(refusal(answer).await),
    }
}

/// Returns a middleware's answer as an error: the error the middleware returned, or else one with
/// the answer's status and the `message` of its JSON body.
async fn refusal(answer: Response) -> laravel::Error {
    let mut answer = answer.into_http();
    if let Some(error) = crate::model::returned_error(&mut answer) {
        return error;
    }
    let status = answer.status();
    let body = laravel::axum::body::to_bytes(answer.into_body(), REFUSAL_BYTES)
        .await
        .unwrap_or_default();
    let message = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|body| body.get("message").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| status.canonical_reason().unwrap_or("Refused.").to_owned());

    laravel::abort_with(status.as_u16(), message)
}

/// The middleware that ends `R`'s middleware on its own routes: it marks the request, so [`run`]
/// knows they ran.
pub(crate) struct Ran<R>(PhantomData<fn() -> R>);

impl<R> Ran<R> {
    pub(crate) const fn new() -> Self {
        Self(PhantomData)
    }
}

impl<R> Clone for Ran<R> {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl<R: Repository> Middleware for Ran<R> {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        request.extensions_mut().insert(Self::new());

        Ok(next.run(request).await)
    }
}
