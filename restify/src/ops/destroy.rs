//! Deleting a model.

use laravel::prelude::*;

use crate::definition::definition;
use crate::error::{self, not_found};
use crate::repository::{Action, Repository};
use crate::{authorize, files, soft_deletes};

/// Deletes the model with this key, when the request may. The columns of its prunable file fields
/// are cleared first, as Restify for PHP's `DeletesFields` does, and their files are deleted once
/// the model is.
pub(crate) async fn destroy<R: Repository>(request: &Request, key: &str) -> laravel::Result<()> {
    authorize::repository::<R>(request).await?;

    let mut model = super::find::<R>(request, key, Action::Delete).await?;
    authorize::action::<R>(request, Action::Delete, Some(&model)).await?;

    let leftovers = files::prune(&definition::<R>(), &mut model).await?;
    delete::<R>(request, model).await?;

    files::delete(leftovers).await
}

/// Clears the columns of the file field named `field` and deletes its file, for
/// `DELETE /{repository}/{id}/field/{field}`. The request must be allowed to update the model,
/// and to write the field with a full update: its `can_update` and `readonly_when`.
///
/// # Errors
///
/// A `404` with an empty message, as Restify for PHP answers, when the repository has no
/// deletable file field of that name, and a `403` when a gate of the field refuses.
pub(crate) async fn delete_file<R: Repository>(request: &Request, key: &str, field: &str) -> laravel::Result<()> {
    authorize::repository::<R>(request).await?;

    let mut model = super::find::<R>(request, key, Action::Update).await?;
    authorize::action::<R>(request, Action::Update, Some(&model)).await?;

    let definition = definition::<R>();
    let Some(field) = files::deletable(&definition, field) else {
        return Err(not_found(String::new()));
    };
    if !super::write::writable(field, request, super::Write::Update).await? {
        return Err(error::forbidden());
    }

    files::remove(field, &mut model).await
}

/// Deletes a model without asking whether the request may. A bulk delete asks about each item
/// itself, and leaves the files, as Restify for PHP's does.
pub(crate) async fn delete<R: Repository>(request: &Request, model: R::Model) -> laravel::Result<()> {
    soft_deletes::delete::<R>(model.clone()).await?;

    R::deleted(&model, request).await
}
