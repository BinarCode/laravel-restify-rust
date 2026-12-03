//! Changing a model: a full update (`PUT` and `POST /{id}`) or a partial one (`PATCH`).

use laravel::model::{Model, UpdateBuilder};
use laravel::prelude::*;
use serde_json::{Map, Value};

use super::Input;
use super::write::{self, Write};
use crate::definition::definition;
use crate::field::View;
use crate::repository::{Action, Fills, Repository};
use crate::{authorize, files};

/// Changes the model with this key from the input, when the request may, and answers as Restify
/// for PHP does. `write` is [`Write::Update`] or [`Write::Patch`].
pub(crate) async fn update<R: Repository>(
    request: &mut Request,
    key: &str,
    input: Input,
    write: Write,
    view: View,
) -> laravel::Result<Value> {
    authorize::repository::<R>(request).await?;

    let mut model = super::find::<R>(request, key, Action::Update).await?;
    authorize::action::<R>(request, Action::Update, Some(&model)).await?;

    let sent = apply::<R>(request, &mut model, input, write).await?;

    write::answer::<R>(&model, request, view, &sent, write).await
}

/// Changes a model from the input without asking whether the request may. A bulk update asks
/// about each item itself. Returns the keys the input set.
pub(crate) async fn apply<R: Repository>(
    request: &mut Request,
    model: &mut R::Model,
    mut input: Input,
    write: Write,
) -> laravel::Result<Map<String, Value>> {
    // The input's `rules` may read the model, through `updating`, before it is validated.
    request.extensions_mut().insert(Updating(model.clone()));
    let (input, mut sent): (R::Update, _) = write::read::<R, _>(request, &mut input, write).await?;
    let definition = definition::<R>();
    let current = model.clone();
    let update = input.fill_update(UpdateBuilder::new(model));
    let (update, replaced) = files::update(&definition, &input, &mut sent, &current, update).await?;
    R::updating(update, &input, request).await?.await?;
    files::delete(replaced).await?;
    R::updated(&*model, request).await?;

    Ok(sent)
}

/// The model an update changes, for its input's `rules` to read.
#[derive(Clone)]
struct Updating<M>(M);

/// Returns the model of type `M` that the request updates, or `None` when it updates none, such
/// as a create. The endpoint, the MCP tool and each item of a bulk update set it before the
/// input is validated.
///
/// Use it to let the model keep its own value in a `unique` rule. A `route(..)` rule can't do
/// this for Restify: the MCP tools have no URL to read the key from.
///
/// ```ignore
/// impl ValidatesRequest for EditMilestone {
///     async fn authorize(request: &Request) -> laravel::Result<bool> {
///         request.authenticated().await
///     }
///
///     async fn rules(&self, request: &Request, rules: Rules) -> laravel::Result<Rules> {
///         let changed = restify::updating::<Milestone>(request).map(|milestone| milestone.id);
///
///         Ok(rules.field("title", [Rule::unique(Milestone::title).ignore(changed)]))
///     }
/// }
/// ```
#[must_use]
pub fn updating<M: Model>(request: &Request) -> Option<&M> {
    request.extension::<Updating<M>>().map(|updating| &updating.0)
}
