//! The HTTP endpoints of a repository.
//!
//! Each family of endpoints is one file with a `routes` function, and [`all`] lists them. To add
//! a family, add its file and one line to [`all`]. The handlers are thin: they read the request
//! and call `ops`, where the behaviour is.

mod actions;
#[cfg(feature = "sanctum")]
pub(crate) mod auth;
mod bulk;
mod crud;
mod filters;
pub(crate) mod profile;
mod relations;
pub(crate) mod search;

use laravel::http::Created;
use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::Value;

use crate::definition::definition;
use crate::registry::Registry;
use crate::repository::Repository;
use crate::{authorize, error};

/// Returns every endpoint family of a repository, each as the function that adds its routes.
pub(crate) fn all<R: Repository>() -> Vec<fn(&mut Router)> {
    let mut all = private::<R>();
    all.extend(public::<R>());
    all
}

/// The families a public repository serves without authentication: the list, the show and the
/// getters, as Restify for PHP's public routes are.
pub(crate) fn public<R: Repository>() -> Vec<fn(&mut Router)> {
    vec![crud::reads::<R>, actions::getters::<R>]
}

/// The families that always need the provider's whole middleware.
fn private<R: Repository>() -> Vec<fn(&mut Router)> {
    vec![
        crud::routes::<R>,
        actions::routes::<R>,
        bulk::routes::<R>,
        filters::routes::<R>,
        relations::routes::<R>,
    ]
}

/// Adds every route of a repository, behind its own middleware.
pub(crate) fn repository<R: Repository>(route: &mut Router) {
    serve::<R>(route, all::<R>());
}

/// Adds the routes of a public repository that need authentication, behind its own middleware.
pub(crate) fn authenticated<R: Repository>(route: &mut Router) {
    serve::<R>(route, private::<R>());
}

/// Adds the routes of a public repository that run without authentication, behind its own
/// middleware.
pub(crate) fn unauthenticated<R: Repository>(route: &mut Router) {
    serve::<R>(route, public::<R>());
}

fn serve<R: Repository>(route: &mut Router, families: Vec<fn(&mut Router)>) {
    let middleware = R::middleware();
    // The mark tells `ops::middleware::run` that the repository's middleware already ran.
    let middleware = if middleware.is_empty() {
        middleware
    } else {
        middleware.with(crate::ops::middleware::Ran::<R>::new())
    };

    route.middleware(middleware).group(|route| {
        for family in families {
            family(route);
        }
    });
}

/// Answers every request to a repository's path under the provider's prefix when the repository
/// is served under its own `prefix`. The repository's `AllowRestify` is asked first, then the
/// request is refused with Restify for PHP's text.
pub(crate) fn moved<R: Repository>(route: &mut Router) {
    let collection = Paths::of::<R>().collection;

    route.any(&collection, refuse_moved::<R>);
    route.any(&format!("{collection}/{{*rest}}"), refuse_moved::<R>);
}

async fn refuse_moved<R: Repository>(request: Request) -> laravel::Result<()> {
    authorize::repository::<R>(&request).await?;

    let uri = request.uri();
    Err(error::route_unauthorized(
        uri.path_and_query().map_or(uri.path(), |path| path.as_str()),
    ))
}

/// Answers `201` with the new record, and a `Location` header that holds its own path, such as
/// `/api/restify/posts/9`, as Restify for PHP does. The path is under the provider's prefix even
/// for a repository served under its own `prefix`, because PHP's `uriTo` always uses the default.
async fn created(uri_key: &str, body: Value) -> laravel::Result<Response> {
    let registry = laravel::resolve::<Registry>().await?;
    let id = body["data"]["id"].as_str().unwrap_or_default();
    let location = format!("{}/{id}", registry.path_of(uri_key));

    Ok(Created(body).with_header("location", location))
}

/// The paths a repository's routes hang off: the collection's, such as `/posts`, and one
/// model's, such as `/posts/{key}`.
struct Paths {
    collection: String,
    member: String,
}

impl Paths {
    fn of<R: Repository>() -> Self {
        let collection = format!("/{}", definition::<R>().uri_key);

        Self {
            member: format!("{collection}/{{key}}"),
            collection,
        }
    }
}
