//! [`Related::through`](super::Related::through): a relationship shown through the repository that
//! serves the related model.

use std::sync::Arc;

use laravel::db::{Builder, Condition};
use laravel::model::{Eager, Model, ModelList, Relation};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::order::Order;
use super::path::{self, Path};
use super::{Context, Kind, Loaded, Nested, Plan, Selected, Selection};
use crate::definition::{Definition, FieldSet, definition};
use crate::field::{BoxFuture, View};
use crate::repository::{Action, Repository};
use crate::{authorize, soft_deletes};

/// What `Related::through` declares: the relationship, its field, and the repository `N`.
pub(super) struct Through<M, N: Repository, R> {
    pub(super) relation: R,
    loaded: fn(&M) -> &dyn Loaded<N::Model>,
    /// The columns of the join row each related resource shows under `pivots`, for a
    /// many-to-many relationship declared with `Related::many`.
    pub(super) pivots: Vec<&'static str>,
}

impl<M, N: Repository, R> Through<M, N, R> {
    pub(super) const fn new(relation: R, loaded: fn(&M) -> &dyn Loaded<N::Model>) -> Self {
        Self {
            relation,
            loaded,
            pivots: Vec::new(),
        }
    }
}

impl<M, N, R> Kind<M> for Through<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: Relation<M, Related = N::Model>,
{
    fn nested(&self) -> Option<&dyn Nested<M>> {
        Some(self)
    }

    fn select<'a>(&'a self, path: &'a Path, at: String, context: Context<'a>) -> BoxFuture<'a, Selection<M>> {
        Box::pin(async move {
            // Restify for PHP drops a relationship field whose repository the request may not use
            // (`RelatedCollection::authorized`, `EagerField::authorize`).
            if authorize::repository::<N>(context.request).await.is_err() {
                return Ok(None);
            }
            // An MCP tool leaves out a relationship whose repository keeps out of MCP
            // (`RelatedCollection::forMcp`).
            if context.view.is_mcp() && N::MCP.is_none() {
                return Ok(None);
            }
            let definition = definition::<N>();
            // A related resource always shows the list's fields, as PHP's `serializeForShow`
            // does outside a show request.
            let view = if context.view.is_mcp() {
                View::McpIndex
            } else {
                View::Index
            };
            let visible = FieldSet::resolve(&definition, context.request, view).await?.names();
            let fields = picked(&definition, view, visible, path.columns.as_deref());
            // With a column list PHP selects only those columns. One record shown on its own loads
            // its relationships that way, so the key, and with it the `id`, is missing unless it
            // was picked. A list loads whole models.
            let one = !context.view.is_index();
            let key = <N::Model as Model>::META.key.name();
            // A many-to-many relationship always shows the `id`: Restify for PHP loads it with
            // the join table's columns, whatever columns the client picked.
            let many = crate::model::join_columns(self.relation).is_some();
            let show_id = !one
                || many
                || path
                    .columns
                    .as_ref()
                    .is_none_or(|columns| columns.iter().any(|column| column == key));
            let nested = super::select(&definition, &path.nested, &at, context).await?;
            let order = Order::of(self.relation).await?;
            // The related rows are those the related repository's own endpoints reach.
            let holds_one = crate::model::holds_one(self.relation);
            let action = if holds_one { Action::Show } else { Action::Index };
            let reachable = crate::ops::reachable::<N>(context.request, action).await?;

            Ok(Some(Box::new(Chosen::<M, N, R> {
                relation: self.relation,
                loaded: self.loaded,
                fields,
                view,
                show_id,
                reachable,
                per_page: if holds_one {
                    None
                } else {
                    // Restify for PHP's `BelongsToMany` field takes the default of the repository
                    // that shows it, where the other fields take the related repository's.
                    let default = if many { context.per_page } else { N::RELATABLE_PER_PAGE };
                    path::per_page(context.params, &at, default, one)
                },
                pivots: self.pivots.clone(),
                nested,
                order,
                at,
                definition,
            }) as Box<dyn Selected<M>>))
        })
    }
}

/// Returns the names of the `visible` fields, keeping only those of the `columns` a client picked
/// with `?related=user[name]`. PHP compares a column list with each field's column
/// (`FieldCollection::inList`).
fn picked<N: Repository>(
    definition: &Definition<N>,
    view: View,
    visible: Vec<&'static str>,
    columns: Option<&[String]>,
) -> Vec<&'static str> {
    let Some(columns) = columns else {
        return visible;
    };

    definition
        .shown_in(view)
        .filter(|field| visible.contains(&field.name))
        .filter(|field| {
            let column = field.column.as_ref().map_or(field.name, |column| column.name);
            columns.iter().any(|picked| picked == column)
        })
        .map(|field| field.name)
        .collect()
}

/// A relationship shown through its repository, as one request loads it.
struct Chosen<M, N: Repository, R> {
    relation: R,
    /// The columns of the join row shown under `pivots`.
    pivots: Vec<&'static str>,
    loaded: fn(&M) -> &dyn Loaded<N::Model>,
    definition: Arc<Definition<N>>,
    /// The fields each related resource shows: those the request sees, in the columns it picked.
    fields: Vec<&'static str>,
    view: View,
    show_id: bool,
    /// The rows the related repository's `Repository::query` reaches, when it narrows them.
    reachable: Option<Condition>,
    /// How many related models each record loads, when the relationship holds a list.
    per_page: Option<u64>,
    /// The relationship's path, such as `posts.comments`, which names it in an error.
    at: String,
    /// The related repository's relationships the request loads into each related model.
    nested: Plan<N::Model>,
    /// The order the related models load in, as PHP shows them.
    order: Order,
}

impl<M, N, R> Chosen<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: Relation<M, Related = N::Model>,
{
    /// The eager load of the related models, in the order PHP shows them (see `related::order`):
    /// those the related repository's soft-delete scope and `Repository::query` keep.
    fn eager(&self) -> Eager<M, N::Model> {
        self.relation.query(|query| {
            let query = soft_deletes::scope::<N>(query);
            let query = match &self.reachable {
                Some(reachable) => query.filter(reachable.clone()),
                None => query,
            };
            let query = self.order.apply(self.nested.eager(query));

            match self.per_page {
                Some(per_page) => query.limit(per_page),
                None => query,
            }
        })
    }

    /// Returns one related model as a resource of `N`: no `meta`, and `relationships` only when it
    /// has some.
    async fn resource(&self, model: &N::Model, join: Option<&Value>, request: &Request) -> laravel::Result<Value> {
        let fields = FieldSet::named(&self.definition, self.view, &self.fields);
        let attributes = fields.attributes(model, request).await?;
        let mut resource = Map::new();

        if self.show_id {
            resource.insert("id".to_owned(), crate::model::key(model).into());
        }
        resource.insert("type".to_owned(), N::resource_type().into());
        // PHP writes an empty attribute list as `[]`.
        resource.insert(
            "attributes".to_owned(),
            if attributes.is_empty() {
                json!([])
            } else {
                Value::Object(attributes)
            },
        );
        if let Some(relationships) = self.nested.relationships(model, request).await?
            && !relationships.is_empty()
        {
            resource.insert("relationships".to_owned(), Value::Object(relationships));
        }
        if !self.pivots.is_empty() {
            let pivots: Map<String, Value> = self
                .pivots
                .iter()
                .map(|name| {
                    let value = join.and_then(|join| join.get(*name)).cloned().unwrap_or(Value::Null);
                    ((*name).to_owned(), value)
                })
                .collect();
            resource.insert("pivots".to_owned(), Value::Object(pivots));
        }

        Ok(Value::Object(resource))
    }
}

impl<M, N, R> Selected<M> for Chosen<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: Relation<M, Related = N::Model>,
{
    fn with(&self, query: Builder<M>) -> Builder<M> {
        query.with(self.eager())
    }

    fn load<'a>(&'a self, models: &'a mut [M]) -> BoxFuture<'a, laravel::Result<()>> {
        models.load(self.eager())
    }

    fn render<'a>(&'a self, model: &'a M, request: &'a Request) -> BoxFuture<'a, laravel::Result<Value>> {
        Box::pin(async move {
            let loaded = (self.loaded)(model);
            let one = loaded.__one();
            let Some(models) = loaded.__models() else {
                return Ok(Value::Null);
            };
            let joins = loaded.__joins().unwrap_or_default();
            let mut resources = Vec::with_capacity(models.len());

            for (at, related) in models.into_iter().enumerate() {
                // A list leaves out what the related repository refuses to show
                // (`HasMany::resolve`); a single model refuses the whole request
                // (`EagerField::resolve`).
                match authorize::action::<N>(request, Action::Show, Some(related)).await {
                    Ok(()) => resources.push(self.resource(related, joins.get(at), request).await?),
                    Err(error) if error.status() == StatusCode::FORBIDDEN && one => {
                        return Err(crate::error::relationship_hidden(&self.at, &self.definition.uri_key));
                    }
                    Err(error) if error.status() == StatusCode::FORBIDDEN => {}
                    Err(error) => return Err(error),
                }
            }

            Ok(if one {
                resources.pop().unwrap_or(Value::Null)
            } else {
                Value::Array(resources)
            })
        })
    }
}
