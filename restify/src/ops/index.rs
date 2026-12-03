//! The list: a fixed pipeline, each step owned by one module.

use laravel::prelude::*;
use serde_json::Value;

use crate::definition::{FieldSet, definition};
use crate::field::View;
use crate::query::Params;
use crate::repository::{Action, Repository};
use crate::{authorize, query, related, resource};

/// Lists a page of the repository's models.
///
/// The steps, in order: [`authorize`] the request, [`query::plan`] the parameters,
/// [`related::plan`] the relationships, run the page, keep the [`authorize::rows`] the request
/// may see, and [`resource::render`] each.
pub(crate) async fn index<R: Repository>(request: &Request, params: &Params, view: View) -> laravel::Result<Value> {
    let definition = definition::<R>();
    authorize::repository::<R>(request).await?;
    authorize::action::<R>(request, Action::Index, None).await?;

    let query = super::base_query::<R>(request, Action::Index).await?;
    let plan = query::plan(&definition, params, request, query).await?;
    let related = related::plan(&definition, params, request, view).await?;
    let page = related
        .eager(plan.query)
        .paginate(plan.per_page)
        .page(plan.page)
        .await?;

    let fields = FieldSet::resolve(&definition, request, view).await?;
    let mut data = Vec::with_capacity(page.items().len());
    for model in authorize::rows::<R>(request, page.items()).await? {
        data.push(resource::render::<R>(model, &fields, &related, request).await?);
    }

    resource::page::<R>(page, data).await
}
