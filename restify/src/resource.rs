//! Resources: a model as a JSON:API resource object, and the documents around it, in the shape
//! Restify for PHP answers with.
//!
//! [`render`] is the one place that turns a model into JSON.

use laravel::pagination::Paginator;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::config::RestifyConfig;
use crate::definition::{FieldSet, definition};
use crate::query::Params;
use crate::registry::Registry;
use crate::repository::{Action, Repository};
use crate::schema::into_object;
use crate::{authorize, related};

/// Returns a model as a resource object: its key as `id`, the repository's `type`, the fields the
/// request sees as `attributes`, the relationships the request named as `relationships`, and
/// what the request may do with the model as `meta`.
///
/// `meta` follows PHP's `resolveShowMeta` and `resolveIndexMeta`: a shown resource carries it
/// when [`RestifyConfig::serialize_show_meta`] is on, which is the default, and a listed one when
/// [`RestifyConfig::serialize_index_meta`] is on. `?withMeta=true` adds it to either.
pub(crate) async fn render<R: Repository>(
    model: &R::Model,
    fields: &FieldSet<'_, R::Model>,
    related: &related::Plan<R::Model>,
    request: &Request,
) -> laravel::Result<Value> {
    let mut resource = json!({
        "id": crate::model::key(model),
        "type": R::resource_type(),
        "attributes": fields.attributes(model, request).await?,
    });
    if let Some(relationships) = related.relationships(model, request).await? {
        resource["relationships"] = Value::Object(relationships);
    }
    if wants_meta(fields, request) {
        resource["meta"] = meta::<R>(model, request).await?;
    }

    Ok(resource)
}

/// Whether the resources rendered with `fields` carry their `meta`.
fn wants_meta<M>(fields: &FieldSet<'_, M>, request: &Request) -> bool {
    let configured = RestifyConfig::read(|config| {
        if fields.view.is_index() {
            config.serialize_index_meta
        } else {
            config.serialize_show_meta
        }
    });

    configured || with_meta(request)
}

/// Whether the request asks for `meta` with `?withMeta=`, read as Laravel's `$request->boolean()`
/// reads a value: `1`, `true`, `on` and `yes` are true.
fn with_meta(request: &Request) -> bool {
    Params::of_request(request)
        .values("withMeta")
        .last()
        .is_some_and(|value| ["1", "true", "on", "yes"].contains(&value.to_ascii_lowercase().as_str()))
}

/// Returns what the request may do with the model, as PHP's `policyMeta` does: each flag asks
/// [`Repository::authorize`], and a refusal is `false`.
///
/// A guest is refused every flag without asking, as Laravel's gate refuses a guest before a
/// policy method whose user can't be `null`. The login and register routes have no guard, where
/// a policy that reads the user would fail instead of refusing. A [`Repository::PUBLIC`]
/// repository is asked about a guest too, as PHP asks a policy method that takes `?User`: its
/// `authorize` answers guests already.
async fn meta<R: Repository>(model: &R::Model, request: &Request) -> laravel::Result<Value> {
    if !R::PUBLIC && !request.authenticated().await? {
        return Ok(json!({
            "authorizedToShow": false,
            "authorizedToStore": false,
            "authorizedToUpdate": false,
            "authorizedToDelete": false,
        }));
    }

    Ok(json!({
        "authorizedToShow": authorize::allowed::<R>(request, Action::Show, Some(model)).await?,
        "authorizedToStore": authorize::allowed::<R>(request, Action::Store, None).await?,
        "authorizedToUpdate": authorize::allowed::<R>(request, Action::Update, Some(model)).await?,
        "authorizedToDelete": authorize::allowed::<R>(request, Action::Delete, Some(model)).await?,
    }))
}

/// Returns the document of one resource.
pub(crate) fn document(resource: Value) -> Value {
    json!({ "data": resource })
}

/// Returns the document of a page: the rendered rows as `data`, with the pagination under `meta`
/// and `links`, as PHP's `Repository::index` answers.
///
/// The page links carry the page number alone, and `links.filters` is the relative path of the
/// repository's filters. A listed resource without attributes leaves `attributes` out.
pub(crate) async fn page<R: Repository>(page: Paginator<R::Model>, mut data: Vec<Value>) -> laravel::Result<Value> {
    // The paginator's own JSON is the one source of `from`, `to` and `path`. Its items are
    // already rendered, so they're left out of it rather than serialized a second time.
    let pages = into_object(serde_json::to_value(page.map(|_| ()))?);
    let pick = |name: &str| pages.get(name).cloned().unwrap_or(Value::Null);
    let registry = laravel::resolve::<Registry>().await?;

    for resource in &mut data {
        if let Some(resource) = resource.as_object_mut()
            && resource
                .get("attributes")
                .and_then(Value::as_object)
                .is_some_and(Map::is_empty)
        {
            resource.remove("attributes");
        }
    }

    Ok(json!({
        "meta": {
            "current_page": pick("current_page"),
            "from": pick("from"),
            "last_page": pick("last_page"),
            "path": pick("path"),
            "per_page": pick("per_page"),
            "to": pick("to"),
            "total": pick("total"),
        },
        "links": {
            "first": pick("first_page_url"),
            "next": pick("next_page_url"),
            "path": pick("path"),
            "prev": pick("prev_page_url"),
            "filters": format!("{}/filters", registry.path_of(&definition::<R>().uri_key)),
        },
        "data": data,
    }))
}
