//! Listing a repository's actions or getters, as Restify for PHP's `ListActionsController` and its
//! three siblings do.

use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Custom, Kind};
use crate::authorize;
use crate::definition::definition;
use crate::ops;
use crate::repository::{Action, Repository};

/// Returns `{ "data": [..] }` with the operations of `kind` that a request sees: those listed on
/// one model when there is a `key`, else those on the list, without the ones `can_see` hides.
///
/// With a `key`, a missing model answers `404`, and its show policy isn't asked, as in PHP.
pub(crate) async fn listing<R: Repository>(request: &Request, kind: Kind, key: Option<&str>) -> laravel::Result<Value> {
    authorize::repository::<R>(request).await?;
    let definition = definition::<R>();
    if let Some(key) = key {
        ops::find::<R>(request, key, Action::Show).await?;
    }

    let mut data = Vec::new();
    for custom in kind.list(&definition) {
        if custom.place.shown(key.is_some()) && (custom.can_see)(request).await? {
            data.push(item(custom, kind));
        }
    }

    Ok(json!({ "data": data }))
}

/// One operation as PHP's `jsonSerialize` writes it.
fn item<M>(custom: &Custom<M>, kind: Kind) -> Value {
    match kind {
        Kind::Action => json!({
            "name": custom.name,
            "description": custom.description,
            "destructive": custom.destructive,
            "uriKey": custom.uri_key,
            "payload": (custom.payload)(),
        }),
        Kind::Getter => json!({ "name": custom.name, "uriKey": custom.uri_key }),
    }
}
