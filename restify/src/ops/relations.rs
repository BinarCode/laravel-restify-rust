//! Relationship writes and nested routes: attach, detach and sync a many-to-many relationship, and
//! list, show, create, update and delete the related records through their parent.
//!
//! Both start the same way, in Restify for PHP's order: the parent's repository must be usable,
//! the parent must exist, and only then is the relationship looked up.

use std::marker::PhantomData;

use laravel::prelude::*;
use serde_json::Value;

use crate::definition::definition;
use crate::field::BoxFuture;
use crate::related::{Answer, Ask, Change, Op};
use crate::repository::{Action, Repository};
use crate::{authorize, error};

/// Attaches, detaches or syncs the models the request names to the parent with this key, through
/// the relationship called `name`. Returns the answer's body.
///
/// # Errors
///
/// A `404` when no parent has the key, and a `400` when the parent's repository doesn't declare
/// the relationship with `Related::many`, or the request may not use it.
pub(crate) async fn change<R: Repository>(
    request: &mut Request,
    key: &str,
    name: &str,
    change: Change,
) -> laravel::Result<Value> {
    let definition = definition::<R>();
    authorize::repository::<R>(request).await?;

    let related = definition.related.iter().find(|related| related.name == name);
    let action = change.action(related.map_or("", |related| related.name));
    let parent = super::find::<R>(request, key, action).await?;

    let not_many = || error::not_many(name, crate::model::type_name::<R>());
    let Some(related) = related else {
        return Err(not_many());
    };
    let Some(writes) = related.writes() else {
        return Err(not_many());
    };
    if !related.visible(request).await? || !writes.allowed(request).await? {
        return Err(not_many());
    }

    let ask = AskRepository::<R> {
        action,
        repository: PhantomData,
    };

    writes.write(change, related.name, &parent, request, &ask).await
}

/// Runs `op` in the related repository of the relationship that the URL names, such as
/// `comments` in `/posts/1/comments`, on the parent with this key.
///
/// The request must be allowed to show the parent, and also to update it for a create, an update
/// or a delete.
///
/// # Errors
///
/// A `404` when no parent has the key, and a `403` when the parent's repository doesn't show the
/// relationship through a repository, or the request may not use it.
pub(crate) async fn nested<R: Repository>(
    request: &mut Request,
    key: &str,
    uri_key: &str,
    op: Op,
) -> laravel::Result<Answer> {
    let definition = definition::<R>();
    authorize::repository::<R>(request).await?;

    let writes = !matches!(op, Op::Index | Op::Show(_));
    let action = if writes { Action::Update } else { Action::Show };
    let parent = super::find::<R>(request, key, action).await?;
    authorize::action::<R>(request, Action::Show, Some(&parent)).await?;
    if writes {
        authorize::action::<R>(request, Action::Update, Some(&parent)).await?;
    }

    for related in &definition.related {
        let Some(nested) = related.nested() else {
            continue;
        };
        if nested.uri_key() != uri_key || !related.visible(request).await? || !nested.allowed(request).await? {
            continue;
        }

        return nested.run(op, &parent, request).await;
    }

    Err(error::not_nested(&definition.uri_key))
}

/// Asks the parent's repository about an attach, a detach or a sync.
struct AskRepository<R> {
    action: Action,
    repository: PhantomData<fn() -> R>,
}

impl<R: Repository> Ask<R::Model> for AskRepository<R> {
    fn ask<'a>(&'a self, request: &'a Request, parent: &'a R::Model) -> BoxFuture<'a, laravel::Result<()>> {
        Box::pin(authorize::action::<R>(request, self.action, Some(parent)))
    }
}
