//! The nested routes of a relationship shown through a repository, such as `/posts/1/comments`:
//! the related repository's own list, show, create, update and delete, narrowed to one parent.
//!
//! The related repository does the work with its usual operations. They start every query from
//! the parent's relationship (see [`via`]), so a row of another parent is never found, and a
//! create through the parent puts the parent's key on the new row.

use laravel::db::Builder;
use laravel::model::{CreateBuilder, Model, Relation};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value};

use super::through::Through;
use crate::definition::definition;
use crate::field::{BoxFuture, View};
use crate::ops::{self, Input, Write};
use crate::query::Params;
use crate::repository::Repository;
use crate::{authorize, error};

/// What a nested route asks of the related repository.
pub(crate) enum Op {
    Index,
    Show(String),
    /// A create, with the parent repository's URL name, which a refusal names.
    Store(String),
    Update(String, Write),
    Destroy(String),
}

/// What a nested route answers.
pub(crate) enum Answer {
    /// A `200` with this body.
    Json(Value),
    /// A `201` with this body: a new record of the repository with this URL name.
    Created(Value, String),
    /// A `204`.
    Deleted,
}

/// The nested routes of one relationship of `M`.
pub(crate) trait Nested<M>: Send + Sync {
    /// The URL name of the related repository, which the nested routes use, such as `comments`
    /// in `/posts/1/comments`.
    fn uri_key(&self) -> String;

    /// Whether a record may be created through the parent.
    fn creates(&self) -> bool;

    /// Whether the request may use the related repository.
    fn allowed<'a>(&'a self, request: &'a Request) -> BoxFuture<'a, laravel::Result<bool>>;

    /// Runs `op` in the related repository, on `parent`'s related rows only.
    fn run<'a>(&'a self, op: Op, parent: &'a M, request: &'a mut Request) -> BoxFuture<'a, laravel::Result<Answer>>;
}

/// The query of the parent's related rows, kept on the request for the related repository's
/// operations.
#[derive(Clone)]
struct Via<N>(Builder<N>);

/// Returns the query of the nested route's parent's related rows, when the request came through
/// a nested route. [`ops::base_query`] and a create start from it.
pub(crate) fn via<N: Model>(request: &Request) -> Option<Builder<N>> {
    request.extension::<Via<N>>().map(|via| via.0.clone())
}

/// Returns where a create starts: from the parent's relationship on a nested route, which sets
/// the parent's key on the new row, and from nothing otherwise.
pub(crate) fn create<N: Model>(request: &Request) -> CreateBuilder<N> {
    via::<N>(request).map_or_else(CreateBuilder::new, |query| query.create().into())
}

impl<M, N, R> Nested<M> for Through<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: Relation<M, Related = N::Model>,
{
    fn uri_key(&self) -> String {
        definition::<N>().uri_key.clone()
    }

    fn creates(&self) -> bool {
        crate::model::creates_through(self.relation)
    }

    fn allowed<'a>(&'a self, request: &'a Request) -> BoxFuture<'a, laravel::Result<bool>> {
        Box::pin(async move { Ok(authorize::repository::<N>(request).await.is_ok()) })
    }

    fn run<'a>(&'a self, op: Op, parent: &'a M, request: &'a mut Request) -> BoxFuture<'a, laravel::Result<Answer>> {
        Box::pin(async move {
            // The route is the parent's, so only the parent's middleware ran on it.
            ops::middleware::run::<N>(request).await?;
            request
                .extensions_mut()
                .insert(Via(crate::model::related_query(self.relation, parent)));
            let params = Params::of_request(request);

            Ok(match op {
                Op::Index => Answer::Json(ops::index::<N>(request, &params, View::Index).await?),
                Op::Show(key) => Answer::Json(ops::show::<N>(request, &key, &params, View::Show).await?),
                Op::Store(parent_uri) => self.store(parent, &parent_uri, request).await?,
                Op::Update(key, write) => {
                    Answer::Json(ops::update::<N>(request, &key, Input::Body, write, View::Index).await?)
                }
                Op::Destroy(key) => {
                    ops::destroy::<N>(request, &key).await?;
                    Answer::Deleted
                }
            })
        })
    }
}

impl<M, N, R> Through<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: Relation<M, Related = N::Model>,
{
    /// Creates a related model through the parent, as Restify for PHP's
    /// `RepositoryStoreController` does on a nested route.
    ///
    /// Only a has-one, has-many, morph-one or morph-many relationship puts the parent's key on
    /// the new row. The parent's key goes into the input under the related model's foreign key,
    /// such as `post_id`, so the related repository's rules see it. A request that sends another
    /// parent's key there is refused.
    async fn store(&self, parent: &M, parent_uri: &str, request: &mut Request) -> laravel::Result<Answer> {
        if !self.creates() {
            return Err(crate::error::not_creatable(&definition::<N>().uri_key, parent_uri));
        }

        let mut input = Input::Body;
        if let Some(column) = crate::model::foreign_key(self.relation) {
            let parent_key = crate::model::read(&M::META.key, parent);
            let sent: Map<String, Value> = request.parse()?;
            // The key may come as a number or as a string, such as `4` or `"4"`.
            let same = match sent.get(column) {
                None | Some(Value::Null) => true,
                Some(key) => crate::ops::key_of_id::<M>(key).as_ref() == Some(parent_key),
            };
            if !same {
                return Err(error::invalid(
                    column,
                    format!("The {column} must match the parent in the URL."),
                ));
            }
            let key = serde_json::to_value(parent_key)?;
            input.edit(request, move |fields| {
                fields.insert(column.to_owned(), key.clone());
            });
        }

        let created = ops::store::<N>(request, input, View::Index).await?;

        Ok(Answer::Created(created, definition::<N>().uri_key.clone()))
    }
}
