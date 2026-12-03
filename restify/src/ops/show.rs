//! Showing one model.

use laravel::prelude::*;
use serde_json::Value;

use crate::definition::{FieldSet, definition};
use crate::field::View;
use crate::query::Params;
use crate::repository::{Action, Repository};
use crate::{authorize, related, resource};

/// Shows the model with this key, with the relationships `params` names.
pub(crate) async fn show<R: Repository>(
    request: &Request,
    key: &str,
    params: &Params,
    view: View,
) -> laravel::Result<Value> {
    let definition = definition::<R>();
    authorize::repository::<R>(request).await?;

    let mut model = super::find::<R>(request, key, Action::Show).await?;
    authorize::action::<R>(request, Action::Show, Some(&model)).await?;

    let related = related::plan(&definition, params, request, view).await?;
    related.load(&mut model).await?;
    let fields = FieldSet::resolve(&definition, request, view).await?;

    Ok(resource::document(
        resource::render::<R>(&model, &fields, &related, request).await?,
    ))
}
