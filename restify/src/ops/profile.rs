//! The logged-in user's own model, as PHP Restify's `ProfileController` and
//! `ProfileUpdateController` serve it: the show and the update of the user repository, on the
//! user's key.

use laravel::auth::Authenticatable;
use laravel::prelude::*;
use serde_json::Value;

use super::Input;
use crate::field::View;
use crate::query::Params;
use crate::repository::Repository;

/// Shows the logged-in user, with the relationships `params` names, after `R`'s middleware.
pub(crate) async fn show<R: Repository>(request: &mut Request, params: &Params, view: View) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    super::middleware::run::<R>(request).await?;
    let key = user_key::<R>(request).await?;

    super::show::<R>(request, &key, params, view).await
}

/// Changes the logged-in user from the input, after `R`'s middleware. PHP answers with the
/// user's show attributes, so the endpoint passes [`View::Show`].
pub(crate) async fn update<R: Repository>(request: &mut Request, input: Input, view: View) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    super::middleware::run::<R>(request).await?;
    let key = user_key::<R>(request).await?;

    // A full update, as PHP's `ProfileUpdateController` runs `Repository::update`: the `required`
    // rules apply to the keys left out, and each field's `can_update` is asked.
    super::update::<R>(request, &key, input, super::write::Write::Update, view).await
}

/// The key of the logged-in user, or a `401` for a guest.
async fn user_key<R: Repository>(request: &Request) -> laravel::Result<String>
where
    R::Model: Authenticatable,
{
    let user: R::Model = request.user().await?.or_abort(401)?;

    Ok(crate::model::key(&user))
}
