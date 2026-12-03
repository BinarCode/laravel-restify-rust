//! Bulk create, update and delete, for the HTTP endpoints and the MCP tools alike.
//!
//! A bulk request works in Restify for PHP's order: it validates every item, finds every model,
//! asks whether the request may write each one, and only then writes them, one at a time, inside
//! one database transaction. So the first item that fails stops the request before anything is
//! written, and nothing is saved unless every item is. The request must be allowed the bulk action:
//! [`Action::StoreBulk`] once, and [`Action::UpdateBulk`] or [`Action::DeleteBulk`] for each
//! model.
//!
//! Each item is a single write's input. Keys the input struct doesn't have are ignored, as PHP
//! ignores them, and an error names its item by position, such as `1.title`.

use std::collections::HashSet;

use laravel::db::{self, Value as Column};
use laravel::model::Model;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Rule, Rules, Validate, ValidationError};
use serde_json::{Map, Value, json};

use crate::authorize;
use crate::error::invalid;
use crate::ops::{self, Input, Write, key};
use crate::repository::{Action, Repository};
use crate::schema::{Property, Schema, is_upload};

/// Returns the items of a bulk request, or why they can't be run.
fn items<R: Repository>(items: Value) -> laravel::Result<Vec<Value>> {
    let Value::Array(items) = items else {
        return Err(invalid("items", "Send the items as a JSON array.".to_owned()));
    };
    if items.is_empty() {
        return Err(invalid("items", "Send at least one item.".to_owned()));
    }
    // Restify for PHP has no limit. This one keeps a single request from holding a transaction
    // open for too long.
    if items.len() > R::MAX_BULK {
        return Err(invalid(
            "items",
            format!(
                "Send at most {} items at once. This request sent {}; split it into smaller requests.",
                R::MAX_BULK,
                items.len()
            ),
        ));
    }

    Ok(items)
}

/// Validates every item with `T`'s rules and answers `422` with every error, keyed by the item's
/// position, such as `1.title`.
///
/// As in Restify for PHP, a key with a `required` rule is required in every item, also in a bulk
/// update. As in a single full update, a missing one is checked as `null`, so its error is the
/// struct's own message, such as "A post needs a title.". Restify for PHP gives the default
/// "The 1.title field is required." instead, which is a PHP bug.
async fn validate<T: Validate + Schema>(items: &[Value], extra: &[&str]) -> laravel::Result<()> {
    let mut rows = Map::new();
    let mut filled = Vec::new();
    let mut required = Rules::new();
    let mut rules = Rules::new();
    for (index, item) in items.iter().enumerate() {
        let row = index.to_string();
        for key in extra {
            required = required.field(format!("{row}.{key}"), [Rule::required()]);
        }
        rules = rules.nested::<T>(row.clone());
        let mut item = item.clone();
        if let Value::Object(fields) = &mut item {
            for key in T::required() {
                if !fields.contains_key(*key) {
                    filled.push(format!("{row}.{key}"));
                }
            }
            ops::fill_required(fields, T::required());
        }
        rows.insert(row, item);
    }

    let mut errors = InvalidInput::new();
    for rules in [required, rules] {
        match rules.validate(&rows).await {
            Ok(()) => {}
            Err(ValidationError::Invalid(found)) => {
                let found = ops::only_required(&found, |key| filled.iter().any(|filled| filled == key));
                for (field, messages) in found.errors() {
                    if !errors.errors().contains_key(field) {
                        for message in messages {
                            errors.add(field.clone(), message.clone());
                        }
                    }
                }
            }
            Err(ValidationError::Failed(error)) => return Err(error),
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(crate::error::unprocessable(errors))
    }
}

/// Returns an item without the keys its input struct's `schema` doesn't have, as the input of a
/// single write. A file field's key is left out too: a JSON item can't hold a file, and Restify
/// for PHP's bulk writes ignore file fields.
fn input(schema: &Value, item: Value) -> Input {
    let Value::Object(mut fields) = item else {
        return Input::Value(item);
    };
    fields.retain(|key, _| {
        schema["properties"]
            .get(key)
            .is_some_and(|property| !is_upload(property))
    });

    Input::Value(Value::Object(fields))
}

/// Finds the model of each key, in order, or answers `404` for the first that has none.
async fn find<R: Repository>(request: &Request, keys: &[String], action: Action) -> laravel::Result<Vec<R::Model>> {
    let mut models = Vec::with_capacity(keys.len());
    for key in keys {
        models.push(ops::find::<R>(request, key, action).await?);
    }

    Ok(models)
}

/// Returns a created model as Restify for PHP's bulk create shows it: the model's own JSON, not a
/// resource, with the columns the input could have set but the item left out dropped, and each
/// timestamp and decimal written as Eloquent writes it. `writable` is the `Store` input's schema.
fn raw<R: Repository>(model: &R::Model, sent: &Map<String, Value>, writable: &Value) -> Value {
    let Ok(Value::Object(mut attributes)) = serde_json::to_value(model) else {
        return Value::Null;
    };
    // Eloquent's model holds only what the create wrote: the keys sent, and what the hooks and the
    // database set. A column nothing wrote reads back as `NULL` here, so a `null` that wasn't sent
    // is left out.
    attributes
        .retain(|key, value| sent.contains_key(key) || (writable["properties"].get(key).is_none() && !value.is_null()));

    for column in R::Model::META.columns {
        let Some(attribute) = attributes.get_mut(column.name) else {
            continue;
        };
        match (column.value)(model) {
            Column::Timestamp(value) => *attribute = value.wire(),
            Column::Decimal(value) => *attribute = value.map_or(Value::Null, |value| Property::wire(&*value)),
            _ => {}
        }
    }

    Value::Object(attributes)
}

/// Creates every item with the repository's `Store` input, or none of them. Answers
/// `{"data": [..]}` with each model's own JSON, as Restify for PHP does.
pub(crate) async fn store<R: Repository>(request: &mut Request, items: Value) -> laravel::Result<Value> {
    authorize::repository::<R>(request).await?;
    authorize::action::<R>(request, Action::StoreBulk, None).await?;
    let items = self::items::<R>(items)?;
    validate::<R::Store>(&items, &[]).await?;

    let schema = R::Store::schema();

    let created = db::transaction(async |_| {
        let mut created = Vec::with_capacity(items.len());
        for item in items {
            let (model, sent) = ops::save::<R>(request, input(&schema, item), Write::StoreBulk).await?;
            created.push(raw::<R>(&model, &sent, &schema));
        }
        Ok(created)
    })
    .await?;

    Ok(json!({ "data": created }))
}

/// Updates every item, each an `id` and the fields of the repository's `Update` input, or none of
/// them. As in a `PUT`, a field with a `required` rule must be in every item. Returns the ids.
pub(crate) async fn update<R: Repository>(request: &mut Request, items: Value) -> laravel::Result<Vec<String>> {
    authorize::repository::<R>(request).await?;
    let items = self::items::<R>(items)?;
    validate::<R::Update>(&items, &["id"]).await?;
    let keys = items
        .iter()
        .map(|item| key(item.get("id")))
        .collect::<laravel::Result<Vec<_>>>()?;

    let schema = R::Update::schema();

    db::transaction(async |_| {
        let mut models = find::<R>(request, &keys, Action::UpdateBulk).await?;
        for model in &models {
            authorize::action::<R>(request, Action::UpdateBulk, Some(model)).await?;
        }
        for (model, item) in models.iter_mut().zip(items) {
            ops::apply::<R>(request, model, input(&schema, item), Write::UpdateBulk).await?;
        }
        Ok(keys)
    })
    .await
}

/// Deletes every item, each an id, or none of them. Returns the ids. An id sent twice deletes its
/// model once.
pub(crate) async fn destroy<R: Repository>(request: &Request, items: Value) -> laravel::Result<Vec<String>> {
    authorize::repository::<R>(request).await?;
    let mut keys = self::items::<R>(items)?
        .iter()
        .map(|item| key(Some(item)))
        .collect::<laravel::Result<Vec<_>>>()?;
    let mut seen = HashSet::new();
    keys.retain(|key| seen.insert(key.clone()));

    db::transaction(async |_| {
        let models = find::<R>(request, &keys, Action::DeleteBulk).await?;
        for model in &models {
            authorize::action::<R>(request, Action::DeleteBulk, Some(model)).await?;
        }
        for model in models {
            ops::delete::<R>(request, model).await?;
        }
        Ok(keys)
    })
    .await
}
