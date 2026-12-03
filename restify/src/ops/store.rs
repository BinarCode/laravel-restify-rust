//! Creating a model.

use laravel::prelude::*;
use serde_json::{Map, Value};

use super::Input;
use super::write::{self, Write};
use crate::definition::definition;
use crate::field::View;
use crate::repository::{Action, Fills, Repository};
use crate::{authorize, files};

/// Creates a model from the input, when the request may, and answers as Restify for PHP does.
pub(crate) async fn store<R: Repository>(request: &mut Request, input: Input, view: View) -> laravel::Result<Value> {
    authorize::repository::<R>(request).await?;
    authorize::action::<R>(request, Action::Store, None).await?;

    let (model, sent) = save::<R>(request, input, Write::Store).await?;

    write::answer::<R>(&model, request, view, &sent, Write::Store).await
}

/// Creates a model from the input without asking whether the request may. A bulk create asks
/// once, then saves each item. Returns the model and the keys the input set.
pub(crate) async fn save<R: Repository>(
    request: &mut Request,
    mut input: Input,
    write: Write,
) -> laravel::Result<(R::Model, Map<String, Value>)> {
    let (input, mut sent): (R::Store, _) = write::read::<R, _>(request, &mut input, write).await?;
    let create = input.fill_create(crate::related::create(request));
    let create = files::create(&definition::<R>(), &input, &mut sent, create).await?;
    let model = R::creating(create, &input, request).await?.await?;
    R::stored(&model, request).await?;

    Ok((model, sent))
}
