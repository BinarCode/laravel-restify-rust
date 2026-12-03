//! What every create and update shares: which keys the request may write, the order of the checks,
//! and the answer.
//!
//! Restify for PHP validates the whole input first, then leaves out the keys whose field the
//! request may not write, then fills the model (`ValidatingTrait::validatorForStoring`, then
//! `Repository::store` with `authorizedStore`). [`read`] keeps that order.

use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidatesRequest};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::Input;
use crate::definition::{Definition, FieldSet, definition};
use crate::field::{Field, Gate, View, ask};
use crate::repository::Repository;
use crate::schema::Schema;
use crate::{files, related, resource};

/// Which write a request asks for. It decides which rules run and which field gates apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Write {
    /// A create: `POST /posts`. Asks each field's `can_store`.
    Store,
    /// A full update: `PUT /posts/1` or `POST /posts/1`. The `required` rules run even for keys
    /// the request leaves out, and each field's `can_update` is asked.
    Update,
    /// A partial update: `PATCH /posts/1`. Only the keys the request sends are checked, and each
    /// field's `can_patch` is asked.
    Patch,
    /// One item of a bulk create. Asks each field's `can_store`, as a single create does.
    /// Restify for PHP asks its own `canUpdateBulk` gate there instead.
    StoreBulk,
    /// One item of a bulk update. Asks each field's `can_update`, as a full update does. Restify
    /// for PHP asks its own `canUpdateBulk` gate there instead.
    UpdateBulk,
}

impl Write {
    /// The gate a field's key must pass for this write, besides `readonly_when`.
    fn gate<M>(self, field: &Field<M>) -> Option<&Gate> {
        match self {
            Self::Store | Self::StoreBulk => field.write.store.as_ref(),
            Self::Update | Self::UpdateBulk => field.write.update.as_ref(),
            Self::Patch => field.write.patch.as_ref(),
        }
    }
}

/// The key a field's value is written under: its column's name, which is the input's key.
fn key<M>(field: &Field<M>) -> &'static str {
    field.column.as_ref().map_or(field.name, |column| column.name)
}

/// Decodes and validates the input as `T`, and returns it with the keys and values that are kept.
///
/// The steps, in Restify for PHP's order:
/// 1. For a full update, a key with a `required` rule that the request leaves out is sent as
///    `null`, so the rule reports it with the struct's own message. That key shows only that
///    message: see [`only_required`].
/// 2. The whole input is validated, keys the request may not write included.
/// 3. The keys whose field gate refuses the request are removed, and the input is read again
///    without them.
pub(crate) async fn read<R, T>(
    request: &mut Request,
    input: &mut Input,
    write: Write,
) -> laravel::Result<(T, Map<String, Value>)>
where
    R: Repository,
    T: DeserializeOwned + ValidatesRequest + Schema + Send + Sync,
{
    let mut sent = input.sent(request)?;

    // Restify for PHP's `PATCH` reads only a JSON body (`Repository::patch` takes the keys of
    // `$request->json()`), so a `multipart/form-data` one changes nothing.
    let patches_nothing = write == Write::Patch && matches!(input, Input::Body) && is_multipart(request);
    if patches_nothing {
        sent.clear();
        input.edit(request, Map::clear);
    }

    let required = T::required();
    let filled: Vec<&str> = match write {
        Write::Update => required
            .iter()
            .copied()
            .filter(|key| !sent.contains_key(*key))
            .collect(),
        _ => Vec::new(),
    };
    if !filled.is_empty() {
        input.edit(request, move |fields| fill_required(fields, required));
    }

    let decoded: T = input
        .read(request)
        .await
        .map_err(|error| match error.downcast_ref::<InvalidInput>() {
            Some(errors) if !filled.is_empty() => {
                crate::error::unprocessable(only_required(errors, |key| filled.contains(&key)))
            }
            _ => error,
        })?;
    let definition = definition::<R>();
    if !patches_nothing {
        files::with_uploads(&definition, &decoded, &mut sent);
    }

    let refused = refused(&definition, request, write, &sent).await?;
    if refused.is_empty() {
        return Ok((decoded, sent));
    }

    for key in &refused {
        sent.remove(*key);
    }
    input.edit(request, move |fields| {
        for key in &refused {
            fields.remove(*key);
        }
    });

    Ok((input.read(request).await?, sent))
}

/// Whether the request's body is `multipart/form-data`, the only body that sends files.
fn is_multipart(request: &Request) -> bool {
    request.header("content-type").is_some_and(|kind| {
        kind.trim_start()
            .to_ascii_lowercase()
            .starts_with("multipart/form-data")
    })
}

/// Adds each of the `required` keys, an input struct's [`Schema::required`], that `fields` leaves
/// out, as `null`, so that the struct's `required` rule reports it with the struct's own message,
/// such as "A post needs a title.".
pub(crate) fn fill_required(fields: &mut Map<String, Value>, required: &[&str]) {
    for key in required {
        fields.entry(*key).or_insert(Value::Null);
    }
}

/// Keeps one message for each key that [`fill_required`] added: the `required` rule's.
///
/// The client left the key out, so Laravel runs only `required` on it. But the framework sees the
/// `null` that was added, so a rule listed before `required`, such as `max_length`, also reports
/// it, often as a wrong type. A failed `required` stops the key's other rules, so its message is
/// always the key's last one.
pub(crate) fn only_required(errors: &InvalidInput, filled: impl Fn(&str) -> bool) -> InvalidInput {
    let mut kept = InvalidInput::new();
    for (key, messages) in errors.errors() {
        let messages = if filled(key) {
            &messages[messages.len().saturating_sub(1)..]
        } else {
            &messages[..]
        };
        for message in messages {
            kept.add(key.clone(), message.clone());
        }
    }

    kept
}

/// Returns the sent keys whose field the request may not write.
async fn refused<R: Repository>(
    definition: &Definition<R>,
    request: &Request,
    write: Write,
    sent: &Map<String, Value>,
) -> laravel::Result<Vec<&'static str>> {
    let mut refused = Vec::new();

    for field in &definition.fields {
        let key = key(field);
        if sent.contains_key(key) && !writable(field, request, write).await? {
            refused.push(key);
        }
    }

    Ok(refused)
}

/// Whether the request may write `field` in this kind of write: its gate for the write lets it,
/// and its `readonly_when` doesn't make it read-only.
pub(crate) async fn writable<M>(field: &Field<M>, request: &Request, write: Write) -> laravel::Result<bool> {
    let allowed = ask(write.gate(field), request, true).await?;
    let readonly = ask(field.write.readonly.as_ref(), request, false).await?;

    Ok(allowed && !readonly)
}

/// Returns the document that answers a create or an update: the model with the fields the request
/// sees in `view`, as Restify for PHP shows the model it has just saved.
///
/// PHP answers with the model object it filled, not with the row read back
/// (`Repository::serializeForShow`). So, after a create, a column the input could have set but
/// the request left out shows `null`, or the field's [`Field::default`], even when the database
/// gave the column a default. And a column with no
/// cast in the PHP model ([`Field::as_integer`]) shows the value as the client sent it.
pub(crate) async fn answer<R: Repository>(
    model: &R::Model,
    request: &Request,
    view: View,
    sent: &Map<String, Value>,
    write: Write,
) -> laravel::Result<Value> {
    let definition = definition::<R>();
    let fields = FieldSet::resolve(&definition, request, view).await?;
    let mut resource = resource::render::<R>(model, &fields, &related::Plan::none(), request).await?;

    let writable = R::Store::schema();
    let left_out =
        |key: &str| write == Write::Store && !sent.contains_key(key) && writable["properties"].get(key).is_some();
    if let Some(attributes) = resource["attributes"].as_object_mut() {
        for field in definition.shown_in(view).filter(|field| field.column.is_some()) {
            let key = key(field);
            let Some(attribute) = attributes.get_mut(field.name) else {
                continue;
            };
            match sent.get(key) {
                Some(value) if field.uncast => *attribute = value.clone(),
                None if left_out(key) => *attribute = field.shown(Value::Null, model),
                _ => {}
            }
        }
    }

    Ok(resource::document(resource))
}

/// Returns what's wrong with the repository's write gates, for the application to refuse to start
/// with: a gate may remove its key from the input, so the input struct must not require the key.
pub(crate) fn problems<R: Repository>(definition: &Definition<R>) -> Vec<String> {
    let mut problems = Vec::new();

    for field in &definition.fields {
        let gates = &field.write;
        let inputs = [
            (
                std::any::type_name::<R::Store>(),
                R::Store::schema(),
                gates.store.is_some(),
            ),
            (
                std::any::type_name::<R::Update>(),
                R::Update::schema(),
                gates.update.is_some() || gates.patch.is_some(),
            ),
        ];
        for (input, schema, gated) in inputs {
            let key = key(field);
            let required = schema["required"]
                .as_array()
                .is_some_and(|required| required.iter().any(|name| name == key));
            if (gated || gates.readonly.is_some()) && required {
                problems.push(format!(
                    "The {} field `{}` has a write gate, so Restify removes `{key}` from the input of a request the gate refuses, but `{input}` requires `{key}`. Declare it as `Sometimes<T>`, so a request may leave it out.",
                    definition.uri_key, field.name
                ));
            }
        }
    }

    problems
}
