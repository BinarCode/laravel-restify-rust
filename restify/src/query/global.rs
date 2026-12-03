//! `GET /search` and the `global-search` MCP tool: one search over every repository that opted in
//! with [`GlobalSearch`], as Restify for PHP's `GlobalSearch` service answers it.

use std::future::Future;
use std::pin::Pin;

use laravel::model::Model;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::Params;
use crate::authorize;
use crate::definition::definition;
use crate::registry::{Registry, RepositoryInfo};
use crate::repository::{Action, Repository};

/// A repository that `GET /api/restify/search` looks in: Restify for PHP's `$globallySearchable`,
/// `$title`, `subtitle()` and `$globalSearchResults`.
///
/// Implement it, then serve it with
/// [`Restify::global_search`](crate::Restify::global_search) after
/// [`Restify::repository`](crate::Restify::repository):
///
/// ```ignore
/// impl GlobalSearch for PostRepository {
///     const RESULTS: u64 = 3;
///
///     fn title(post: &Post) -> String {
///         post.title.clone()
///     }
///
///     fn subtitle(post: &Post) -> Option<String> {
///         Some(format!("{} votes", post.votes))
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` isn't globally searchable",
    label = "`GET /search` only looks in repositories that implement `GlobalSearch`",
    note = "add `impl restify::GlobalSearch for {Self} {{}}`; its items all have defaults"
)]
pub trait GlobalSearch: Repository {
    /// How many models of this repository one search returns at most, before the rows the
    /// request may not show are left out.
    const RESULTS: u64 = 5;

    /// The repository's name in a result's `repositoryTitle`. Defaults to its URI key in words,
    /// such as `Blog Posts` for `blog-posts`.
    #[must_use]
    fn label() -> String {
        super::listing::words(&Self::uri_key())
    }

    /// A model's `title` in a result. Defaults to its key, as text.
    #[must_use]
    fn title(model: &Self::Model) -> String {
        crate::model::key(model)
    }

    /// A model's `subTitle` in a result. Defaults to `None`, shown as `null`.
    #[must_use]
    fn subtitle(model: &Self::Model) -> Option<String> {
        let _ = model;

        None
    }
}

/// What the search found in one repository the request may use. Only the `global-search` MCP
/// tool reads the repository's name and label.
#[cfg_attr(not(feature = "mcp"), expect(dead_code))]
pub(crate) struct Found {
    /// The repository's URI key.
    pub(crate) uri_key: String,
    /// The repository's [`GlobalSearch::label`].
    pub(crate) label: String,
    /// One result per model, as `GET /search` lists it.
    pub(crate) results: Vec<Value>,
}

type Finding<'a> = Pin<Box<dyn Future<Output = laravel::Result<Option<Found>>> + Send + 'a>>;

/// How the search looks in one repository. The provider keeps one in each globally searchable
/// repository's [`RepositoryInfo`](crate::RepositoryInfo).
#[derive(Clone, Debug)]
pub(crate) struct Searcher {
    /// The repository's type name, which orders the results.
    name: &'static str,
    run: for<'a> fn(&'a mut Request, &'a Params, &'a str) -> Finding<'a>,
}

impl Searcher {
    pub(crate) fn of<R: GlobalSearch>() -> Self {
        Self {
            name: crate::model::type_name::<R>(),
            run: |request, params, prefix| Box::pin(found::<R>(request, params, prefix)),
        }
    }
}

/// Searches every globally searchable repository the request may use. `GET /search` and the
/// `global-search` MCP tool both answer with it.
///
/// The repositories come in the alphabetical order of their type names, as PHP orders them by
/// class name. A repository whose `Action::AllowRestify` refuses the request is left out. Each of
/// the others runs its own middleware first, as on its own routes, and one that refuses refuses
/// the whole search, as in Restify for PHP. Each is searched as its list is, so `?search=`, the
/// filters and `?sort=` apply, then cut to [`GlobalSearch::RESULTS`], then left without the rows
/// the request may not show.
pub(crate) async fn search(registry: &Registry, request: &mut Request, params: &Params) -> laravel::Result<Vec<Found>> {
    let mut found = Vec::new();
    for (repository, searcher) in searchable(registry) {
        found.extend((searcher.run)(&mut *request, params, registry.prefix_of(repository)).await?);
    }

    Ok(found)
}

/// The globally searchable repositories, in the order [`search`] searches them: the alphabetical
/// order of their type names, as PHP orders them by class name.
pub(crate) fn searchable(registry: &Registry) -> Vec<(&RepositoryInfo, &Searcher)> {
    let mut searchable: Vec<_> = registry
        .repositories
        .iter()
        .filter_map(|repository| Some((repository, repository.global_search.as_ref()?)))
        .collect();
    searchable.sort_by_key(|(_, searcher)| searcher.name);

    searchable
}

/// What the search finds in one repository, or `None` when the request may not use it.
async fn found<R: GlobalSearch>(
    request: &mut Request,
    params: &Params,
    prefix: &str,
) -> laravel::Result<Option<Found>> {
    if !authorize::allowed::<R>(request, Action::AllowRestify, None).await? {
        return Ok(None);
    }
    crate::ops::middleware::run::<R>(request).await?;
    let request = &*request;

    let definition = definition::<R>();
    let query = crate::ops::base_query::<R>(request, Action::Index).await?;
    let models = super::plan(&definition, params, request, query)
        .await?
        .query
        .limit(R::RESULTS)
        .get()
        .await?;

    let mut results = Vec::new();
    for model in authorize::rows::<R>(request, &models).await? {
        let key = crate::model::read(&R::Model::META.key, model);
        results.push(json!({
            "repositoryName": definition.uri_key,
            "repositoryTitle": R::label(),
            "title": R::title(model),
            "subTitle": R::subtitle(model),
            "repositoryId": key,
            "link": format!("{prefix}/{}/{key}", definition.uri_key),
        }));
    }

    Ok(Some(Found {
        uri_key: definition.uri_key.clone(),
        label: R::label(),
        results,
    }))
}
