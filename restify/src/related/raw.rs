//! [`Related::raw`](super::Related::raw): a relationship shown as the related model's own JSON.

use laravel::db::Builder;
use laravel::model::{Eager, IntoEager, Model, ModelList, Relation};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value};

use super::order::Order;
use super::path::Path;
use super::{Context, Kind, Selected, Selection};
use crate::field::BoxFuture;

/// A relationship shown as the related model's JSON.
#[derive(Clone, Copy)]
pub(super) struct Raw<R> {
    name: &'static str,
    relation: R,
    /// The join table's columns that hold the parent's and the related model's keys, for a
    /// many-to-many relationship.
    pivot: Option<(&'static str, &'static str)>,
}

impl<R> Raw<R> {
    #[track_caller]
    pub(super) fn new<M: Model>(relation: R) -> Self
    where
        R: Relation<M>,
    {
        Self {
            name: crate::model::relation_name(relation),
            relation,
            pivot: crate::model::join_columns(relation),
        }
    }
}

impl<M, R> Kind<M> for Raw<R>
where
    M: Model + Serialize,
    R: Relation<M> + IntoEager<M>,
{
    /// The whole related model is shown whatever the request asks: Restify for PHP ignores the
    /// columns of `tags[name]` and the nested names of `post.user` on such a relationship.
    fn select<'a>(&'a self, _path: &'a Path, _at: String, _context: Context<'a>) -> BoxFuture<'a, Selection<M>> {
        Box::pin(async move {
            let order = Order::of(self.relation).await?;

            Ok(Some(Box::new(Ordered { raw: *self, order }) as Box<dyn Selected<M>>))
        })
    }
}

/// A relationship shown as the related model's JSON, as one request loads it.
struct Ordered<R> {
    raw: Raw<R>,
    order: Order,
}

impl<R> Ordered<R> {
    fn eager<M: Model>(&self) -> Eager<M, R::Related>
    where
        R: Relation<M>,
    {
        self.raw.relation.query(|query| self.order.apply(query))
    }
}

impl<M, R> Selected<M> for Ordered<R>
where
    M: Model + Serialize,
    R: Relation<M> + IntoEager<M>,
{
    fn with(&self, query: Builder<M>) -> Builder<M> {
        query.with(self.eager())
    }

    fn load<'a>(&'a self, models: &'a mut [M]) -> BoxFuture<'a, laravel::Result<()>> {
        models.load(self.eager())
    }

    fn render<'a>(&'a self, model: &'a M, _request: &'a Request) -> BoxFuture<'a, laravel::Result<Value>> {
        Box::pin(async move {
            // The framework writes a loaded relationship into the model's JSON, under the field's
            // name as the model's serde `rename_all` rule spells it, so `blog_posts` may be
            // `blogPosts`.
            let Value::Object(mut json) = serde_json::to_value(model)? else {
                return Ok(Value::Null);
            };
            let key = json.keys().find(|key| plain(key) == plain(self.raw.name)).cloned();
            let mut value = key.and_then(|key| json.remove(&key)).unwrap_or(Value::Null);

            if let (Some(columns), Value::Array(items)) = (self.raw.pivot, &mut value) {
                let parent = serde_json::to_value(crate::model::read(&M::META.key, model))?;
                for item in items {
                    pivot::<R::Related>(item, columns, &parent);
                }
            }

            Ok(value)
        })
    }
}

/// Gives a model of a many-to-many relationship Laravel's `pivot`: the join table's two keys, and
/// the columns of the join row, which the framework writes under `join`.
fn pivot<N: Model>(item: &mut Value, (parent_column, related_column): (&str, &str), parent: &Value) {
    let Value::Object(item) = item else {
        return;
    };
    let mut pivot = match item.remove("join") {
        Some(Value::Object(join)) => join,
        _ => Map::new(),
    };
    pivot.insert(parent_column.to_owned(), parent.clone());
    pivot.insert(
        related_column.to_owned(),
        item.get(key_field::<N>()).cloned().unwrap_or(Value::Null),
    );
    item.insert("pivot".to_owned(), Value::Object(pivot));
}

/// Returns a name without its case and separators, so `blog_posts` matches `blogPosts`.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|character| *character != '_' && *character != '-')
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// Returns the name of the struct field that holds the model's key, which is what the model's
/// JSON calls it.
fn key_field<N: Model>() -> &'static str {
    let key = N::META.key.name();

    N::META
        .columns
        .iter()
        .find(|field| field.name == key)
        .map_or(key, |field| field.field)
}
