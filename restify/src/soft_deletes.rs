//! Soft deletes: hiding the rows a repository marks as deleted, and marking a row instead of
//! deleting it, as Eloquent's `SoftDeletes` does for a PHP model.
//!
//! A repository opts in with `Repository::soft_deletes`. PHP Restify has no route that shows,
//! restores or force-deletes a trashed row, so neither does this crate.

use laravel::db::Builder;
use laravel::model::UpdateBuilder;

use crate::repository::Repository;

/// Narrows a repository's query to the rows that aren't soft-deleted. Every query Restify runs
/// for a repository passes through here.
pub(crate) fn scope<R: Repository>(query: Builder<R::Model>) -> Builder<R::Model> {
    match R::soft_deletes() {
        Some(column) => query.filter(column.is_null()),
        None => query,
    }
}

/// Deletes a model the way its repository deletes: for good, or by setting its soft-delete
/// column to now. The second is an update, so the model's `updated_at` changes too, as in PHP.
pub(crate) async fn delete<R: Repository>(mut model: R::Model) -> laravel::Result<()> {
    let Some(column) = R::soft_deletes() else {
        return crate::model::delete(model).await;
    };

    UpdateBuilder::new(&mut model)
        .set(column, Some(laravel::now().timestamp()))
        .await?;

    Ok(())
}
