//! What a repository does, for the HTTP endpoints and the MCP tools alike: one file per operation.
//!
//! Every operation asks [`authorize`](crate::authorize) first, reaches rows only through
//! [`base_query`], and answers through [`resource`](crate::resource). The write operations take
//! `&mut Request`, because a field's write gate may remove a key from the input before it is
//! read.

mod destroy;
mod index;
pub(crate) mod middleware;
pub(crate) mod profile;
mod relations;
mod show;
mod store;
mod update;
mod write;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::db::{Builder, Condition};
use laravel::model::Model;
use laravel::prelude::*;
use laravel::validation::{Rules, Validate, ValidatesRequest, ValidationError};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

pub(crate) use self::destroy::{delete, delete_file, destroy};
pub(crate) use self::index::index;
pub(crate) use self::relations::{change, nested};
pub(crate) use self::show::show;
pub(crate) use self::store::{save, store};
pub use self::update::updating;
pub(crate) use self::update::{apply, update};
pub(crate) use self::write::{Write, fill_required, only_required, problems};
use crate::error::{forbidden, invalid};
use crate::repository::{Action, Repository};
use crate::soft_deletes;

/// Where a create or an update reads its input from.
pub(crate) enum Input {
    /// The request's input: the body an HTTP endpoint gets, or the arguments an MCP tool made the
    /// request's input (`mcp::tools::input`). A key the input struct doesn't have is ignored, as
    /// the framework and Restify for PHP ignore it.
    Body,
    /// Input given as a value: one item of a bulk request, which `bulk::input` has already
    /// stripped of the keys the input struct doesn't have, or the edited input of a request that
    /// sent none (see [`Input::edit`]).
    Value(Value),
}

impl Input {
    /// Returns the keys and values the client sent.
    pub(crate) fn sent(&self, request: &Request) -> laravel::Result<Map<String, Value>> {
        match self {
            Self::Body => request.parse(),
            Self::Value(item) => Ok(item.as_object().cloned().unwrap_or_default()),
        }
    }

    /// Changes the input before it is read, such as to remove a key the request may not write.
    ///
    /// Since `laravel-rust` 0.1.5, and still in 0.2.0, `Request::transform_input` doesn't change a
    /// request that has no input at all, such as one with the body `{}`, even after the body was
    /// read. When that happens, the edit is made to an empty object, which becomes the input to
    /// read. Nothing is lost: a request with no input has no file either.
    pub(crate) fn edit(
        &mut self,
        request: &mut Request,
        edit: impl Fn(&mut Map<String, Value>) + Send + Sync + 'static,
    ) {
        match self {
            Self::Body => {
                let edit = Arc::new(edit);
                let ran = Arc::new(AtomicBool::new(false));
                let (edits, runs) = (Arc::clone(&edit), Arc::clone(&ran));
                request.transform_input(move |fields| {
                    runs.store(true, Ordering::Relaxed);
                    edits(fields);
                });
                if !ran.load(Ordering::Relaxed) {
                    let mut fields = Map::new();
                    edit(&mut fields);
                    *self = Self::Value(Value::Object(fields));
                }
            }
            Self::Value(Value::Object(fields)) => edit(fields),
            Self::Value(_) => {}
        }
    }

    /// Decodes and validates the input with the input struct's `authorize` and rules, the same
    /// for a bulk item as for a request's body.
    pub(crate) async fn read<T: DeserializeOwned + ValidatesRequest + Send + Sync>(
        &self,
        request: &Request,
    ) -> laravel::Result<T> {
        let item = match self {
            Self::Body => return Ok(request.validate().await?),
            Self::Value(item) => item.clone(),
        };

        if !T::authorize(request).await? {
            return Err(forbidden());
        }

        let input: T = match serde_json::from_value(item.clone()) {
            Ok(input) => input,
            Err(error) => {
                check::<T>(item).await?;
                return Err(invalid("input", error.to_string()));
            }
        };
        Validate::validate(&input).await?;

        Ok(input)
    }
}

/// Checks a value that doesn't decode as `T` against `T`'s rules, as the framework checks a
/// request's input before it decodes it. So a `null` in a required key answers the key's own
/// message, such as "A post needs a title.", and not a decoding error.
async fn check<T: Validate>(item: Value) -> laravel::Result<()> {
    // `Rules` checks a struct's rules only as a nested object. Nested under the empty name, a
    // field's name is its own, such as `title`, as in a request's input, and so are the messages.
    let input = Map::from_iter([(String::new(), item)]);

    match Rules::new().nested::<T>("").validate(&input).await {
        Ok(()) => Ok(()),
        Err(ValidationError::Invalid(errors)) => Err(crate::error::unprocessable(errors)),
        Err(ValidationError::Failed(error)) => Err(error),
    }
}

/// Returns an id sent as a string or a number as the key's text.
pub(crate) fn key(id: Option<&Value>) -> laravel::Result<String> {
    match id {
        Some(Value::String(id)) => Ok(id.clone()),
        Some(Value::Number(id)) => Ok(id.to_string()),
        _ => Err(crate::error::required("id")),
    }
}

/// Reads a key from its text, as a URL, a filter or a tool's argument sends it: as a string key,
/// such as a UUID, or else as the JSON of a number key, such as `4`. The one rule every key a
/// client sends is read by, so a key that one route accepts matches everywhere.
pub(crate) fn parse_key<M: Model>(text: &str) -> Option<M::Key> {
    serde_json::from_value(Value::String(text.to_owned()))
        .ok()
        .or_else(|| serde_json::from_str(text).ok())
        .filter(storable::<M>)
}

/// Whether a key can be compared with a column. A `u64` key above `i64::MAX` can't: PostgreSQL
/// and SQLite store no such number and refuse to compare with one, so no row has it.
fn storable<M: Model>(key: &M::Key) -> bool {
    match serde_json::to_value(key) {
        Ok(Value::Number(number)) => number.is_i64() || number.is_f64(),
        _ => true,
    }
}

/// Reads an id sent as a JSON number or string as the model's key, by [`parse_key`] for a string.
pub(crate) fn key_of_id<M: Model>(id: &Value) -> Option<M::Key> {
    match id {
        Value::String(text) => parse_key::<M>(text),
        id => serde_json::from_value(id.clone()).ok().filter(storable::<M>),
    }
}

/// Returns the query every operation starts from: the model's rows, without the soft-deleted
/// ones, narrowed by `Repository::query` for `action`. On a nested route, such as
/// `/posts/1/comments`, the rows are only the parent's.
pub(crate) async fn base_query<R: Repository>(request: &Request, action: Action) -> laravel::Result<Builder<R::Model>> {
    let rows = crate::related::via::<R::Model>(request).unwrap_or_else(crate::model::query);
    let query = soft_deletes::scope::<R>(rows);

    R::query(query, request, action).await
}

/// Returns the rows of `R` that `Repository::query` lets `action` reach, as a condition on their
/// key, for a query that reaches them from another repository, such as a relationship's eager
/// load. Returns `None` when `Repository::query` narrows nothing, so that query stays as it was.
pub(crate) async fn reachable<R: Repository>(request: &Request, action: Action) -> laravel::Result<Option<Condition>> {
    let plain = crate::model::query::<R::Model>();
    // A query's `Debug` shows its whole statement, so an equal one is the query unchanged.
    let unchanged = format!("{plain:?}");
    let narrowed = R::query(plain, request, action).await?;
    if format!("{narrowed:?}") == unchanged {
        return Ok(None);
    }
    let key = <R::Model as Model>::META.key;

    Ok(Some(key.is_in(narrowed.select_column(key))))
}

/// Finds the model an operation is on, among the rows [`base_query`] reaches for `action`.
///
/// # Errors
///
/// Returns a `404` when no such row has the key, or when `key` can't be a key of the model.
pub(crate) async fn find<R: Repository>(request: &Request, key: &str, action: Action) -> laravel::Result<R::Model> {
    let key = parse_key::<R::Model>(key).ok_or_else(crate::error::model_not_found::<R::Model>)?;

    base_query::<R>(request, action).await?.find_or_fail(key).await
}
