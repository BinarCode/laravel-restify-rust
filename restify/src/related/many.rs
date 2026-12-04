//! [`Related::many`](super::Related::many): a many-to-many relationship that clients may also
//! change, with `POST /{repository}/{id}/attach|detach|sync/{relationship}`.

use std::any::TypeId;
use std::marker::PhantomData;

use laravel::db::{Builder, Expr, IntoExpr};
use laravel::model::{IntoKeys, JoinItem, JoinRow, ManyToMany, Model, Relation};
use laravel::prelude::*;
use laravel::validation::{Rule, Rules};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::nested::Nested;
use super::path::Path;
use super::through::Through;
use super::{Context, Kind, Loaded, Related, Selection};
use crate::error;
use crate::field::BoxFuture;
use crate::model::JoinTable;
use crate::repository::{Action, Repository};
use crate::{authorize, soft_deletes};

/// A column of a many-to-many relationship's join row, such as a member's `role` on
/// `team_user`. [`Related::pivot`](super::Related::pivot) shows it and lets an attach write it.
pub struct Pivot {
    pub(super) name: &'static str,
    rules: Vec<Rule>,
    /// Reads the value a request sent as the column's type.
    read: fn(&Value) -> Option<Expr>,
    /// The join row the column belongs to.
    row: TypeId,
}

impl Pivot {
    /// A column of a join row, such as `TeamUser::role`. An attach writes it when the request
    /// sends a key with the column's name.
    #[must_use]
    pub fn new<J: JoinRow, T: DeserializeOwned + IntoExpr + 'static>(column: laravel::model::Column<J, T>) -> Self {
        Self {
            name: column.name(),
            rules: Vec::new(),
            read: read::<T>,
            row: TypeId::of::<J>(),
        }
    }

    /// The validation rules an attach checks the request against, such as
    /// `[Rule::required(), Rule::one_of(["owner", "member"])]`. A sync doesn't check them, and
    /// doesn't write the column, as in Restify for PHP.
    #[must_use]
    pub fn rules(mut self, rules: impl IntoIterator<Item = Rule>) -> Self {
        self.rules.extend(rules);
        self
    }
}

fn read<T: DeserializeOwned + IntoExpr>(value: &Value) -> Option<Expr> {
    serde_json::from_value::<T>(value.clone()).ok().map(IntoExpr::into_expr)
}

/// A relationship method of `M` that reaches `N` through a join table, such as `Team::users`.
/// `Related::many` needs one.
#[diagnostic::on_unimplemented(
    message = "`{Self}` isn't a many-to-many relationship of `{M}` to `{N}`",
    label = "expected a `#[belongs_to_many]`, `#[morph_to_many]` or `#[morphed_by_many]` relationship",
    note = "pass the relationship's method, such as `Team::users`, and use `Related::through` for any other kind of relationship"
)]
pub trait ManyRelation<M: Model, N: Model>: Relation<M, Related = N> {
    /// The relationship's join row, or `()`.
    #[doc(hidden)]
    type Join: JoinItem<N>;

    #[doc(hidden)]
    fn __attach(
        self,
        parent: &M,
        rows: Vec<(N, <Self::Join as JoinItem<N>>::Values)>,
    ) -> BoxFuture<'static, laravel::Result<()>>;

    #[doc(hidden)]
    fn __detach(self, parent: &M, related: Vec<N>) -> BoxFuture<'static, laravel::Result<()>>;

    #[doc(hidden)]
    fn __sync(self, parent: &M, related: Vec<N>) -> BoxFuture<'static, laravel::Result<()>>;

    /// The models attached to `parent`.
    #[doc(hidden)]
    fn __query(self, parent: &M) -> Builder<N>;
}

impl<M, N, J, F> ManyRelation<M, N> for F
where
    M: Model,
    N: Model + IntoKeys<N, J::Values>,
    J: JoinItem<N>,
    (N, J::Values): IntoKeys<N, J::Values>,
    F: Relation<M, Related = N> + Fn(&M) -> ManyToMany<M, N, J>,
{
    type Join = J;

    fn __attach(self, parent: &M, rows: Vec<(N, J::Values)>) -> BoxFuture<'static, laravel::Result<()>> {
        Box::pin(self(parent).attach(rows))
    }

    fn __detach(self, parent: &M, related: Vec<N>) -> BoxFuture<'static, laravel::Result<()>> {
        let detach = self(parent).detach(related);

        Box::pin(async move { detach.await.map(|_| ()) })
    }

    fn __sync(self, parent: &M, related: Vec<N>) -> BoxFuture<'static, laravel::Result<()>> {
        let sync = self(parent).sync(related);

        Box::pin(async move { sync.await.map(|_| ()) })
    }

    fn __query(self, parent: &M) -> Builder<N> {
        self(parent).query()
    }
}

impl<M: Model + Serialize> Related<M> {
    /// Shows a many-to-many relationship through the repository `N`, as
    /// [`through`](Self::through) does, and lets clients change it, as Restify for PHP's
    /// `BelongsToMany` and `MorphToMany` fields do:
    ///
    /// - `POST /teams/1/attach/users` with `{"users": [2, 3]}` links the users, and answers
    ///   `201` with the new join rows.
    /// - `POST /teams/1/detach/users` unlinks them, and answers `204`.
    /// - `POST /teams/1/sync/users` links exactly them, and answers `200`.
    ///
    /// Each asks the repository's `authorize` for [`Action::Attach`](crate::Action::Attach),
    /// [`Action::Detach`](crate::Action::Detach) or [`Action::Sync`](crate::Action::Sync) with the
    /// relationship's name; [`relating`] gives the models it is about. A record shown on its own
    /// loads this repository's `RELATABLE_PER_PAGE` of them, not `N`'s.
    ///
    /// ```ignore
    /// Related::many::<UserRepository>(Team::users, |team| &team.users)
    /// ```
    ///
    /// # Panics
    ///
    /// Panics when the application starts if `relation` isn't a method that `#[model]` generated
    /// for a relationship field.
    #[track_caller]
    pub fn many<N: Repository>(
        relation: impl ManyRelation<M, N::Model>,
        loaded: fn(&M) -> &dyn Loaded<N::Model>,
    ) -> Self {
        let table = crate::model::join_table(relation);
        let kind = table.map(|table| Many::<M, N, _> {
            through: Through::new(relation, loaded),
            table,
            pivots: Vec::new(),
            parent: PhantomData,
        });
        let Some(kind) = kind else {
            panic!(
                "`{}` has no join table. Use `Related::through` for a relationship that isn't many-to-many.",
                crate::model::relation_name(relation)
            );
        };

        Self::of(relation, kind)
    }
}

/// What [`Related::many`] declares.
struct Many<M, N: Repository, R> {
    through: Through<M, N, R>,
    table: JoinTable,
    pivots: Vec<Pivot>,
    parent: PhantomData<fn() -> M>,
}

impl<M, N, R> Kind<M> for Many<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: ManyRelation<M, N::Model>,
{
    fn select<'a>(&'a self, path: &'a Path, at: String, context: Context<'a>) -> BoxFuture<'a, Selection<M>> {
        self.through.select(path, at, context)
    }

    fn nested(&self) -> Option<&dyn Nested<M>> {
        Some(&self.through)
    }

    fn writes(&self) -> Option<&dyn Writes<M>> {
        Some(self)
    }

    fn pivot(&mut self, pivot: Pivot) -> bool {
        if pivot.row != TypeId::of::<R::Join>() {
            return false;
        }
        self.through.pivots.push(pivot.name);
        self.pivots.push(pivot);

        true
    }
}

/// Which change a request makes to a many-to-many relationship.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Attach,
    Detach,
    Sync,
}

impl Change {
    /// The question the change asks the parent's repository.
    pub(crate) const fn action(self, relationship: &'static str) -> crate::Action {
        match self {
            Self::Attach => crate::Action::Attach(relationship),
            Self::Detach => crate::Action::Detach(relationship),
            Self::Sync => crate::Action::Sync(relationship),
        }
    }
}

/// Asks the parent's repository whether the request may make a change, while [`relating`] gives
/// the models the change is about.
pub(crate) trait Ask<M>: Send + Sync {
    fn ask<'a>(&'a self, request: &'a Request, parent: &'a M) -> BoxFuture<'a, laravel::Result<()>>;
}

/// The attach, detach and sync of a relationship declared with [`Related::many`].
pub(crate) trait Writes<M>: Send + Sync {
    /// The columns of the join row an attach writes.
    fn pivots(&self) -> Vec<&'static str>;

    /// Whether the request may use the related repository.
    fn allowed<'a>(&'a self, request: &'a Request) -> BoxFuture<'a, laravel::Result<bool>>;

    /// Makes the change the request sends to `parent`'s related models, and returns the answer's
    /// body: the new join rows of an attach, `[]` for a sync, and `null` for a detach.
    fn write<'a>(
        &'a self,
        change: Change,
        name: &'static str,
        parent: &'a M,
        request: &'a mut Request,
        ask: &'a dyn Ask<M>,
    ) -> BoxFuture<'a, laravel::Result<Value>>;
}

impl<M, N, R> Writes<M> for Many<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: ManyRelation<M, N::Model>,
{
    fn pivots(&self) -> Vec<&'static str> {
        self.pivots.iter().map(|pivot| pivot.name).collect()
    }

    fn allowed<'a>(&'a self, request: &'a Request) -> BoxFuture<'a, laravel::Result<bool>> {
        Box::pin(async move { Ok(authorize::repository::<N>(request).await.is_ok()) })
    }

    fn write<'a>(
        &'a self,
        change: Change,
        name: &'static str,
        parent: &'a M,
        request: &'a mut Request,
        ask: &'a dyn Ask<M>,
    ) -> BoxFuture<'a, laravel::Result<Value>> {
        Box::pin(async move {
            let input: Map<String, Value> = request.parse()?;
            let (related, missing) = self.related(&input, name, change, request).await?;

            // Restify for PHP asks the policy once for each model of an attach or a detach, and
            // once with them all for a sync. Here it is asked about the models found before a
            // missing id is reported, so a refused request doesn't learn which of its ids exist.
            // When none was found, the answer is PHP's `404`: only rows the related repository's
            // `query` lets the request reach are found, so the `404` tells it nothing it can't
            // already see.
            let asked: Vec<Vec<N::Model>> = match change {
                Change::Attach | Change::Detach => related.iter().map(|model| vec![model.clone()]).collect(),
                Change::Sync => vec![related.clone()],
            };
            for models in asked {
                request.extensions_mut().insert(Relating(models.clone()));
                ask.ask(request, parent).await.map_err(|refused| match change {
                    _ if refused.status() != StatusCode::FORBIDDEN => refused,
                    Change::Attach => error::attach_refused(<N::Model as Model>::META.name, M::META.name),
                    Change::Sync => error::sync_refused(M::META.name),
                    Change::Detach => error::forbidden(),
                })?;
            }
            if !missing.is_empty() {
                return Err(error::not_found(format!(
                    "No query results for model [{}] {}",
                    <N::Model as Model>::META.name,
                    missing.join(", ")
                )));
            }
            request.extensions_mut().insert(Relating(related.clone()));

            match change {
                Change::Attach => self.attach(name, parent, related, &input).await,
                Change::Detach => {
                    self.through.relation.__detach(parent, related).await?;
                    Ok(Value::Null)
                }
                Change::Sync => {
                    self.through.relation.__sync(parent, related).await?;
                    Ok(json!([]))
                }
            }
        })
    }
}

impl<M, N, R> Many<M, N, R>
where
    M: Model + Serialize,
    N: Repository,
    R: ManyRelation<M, N::Model>,
{
    /// Returns the models the request names under the relationship's name, such as
    /// `{"users": [2, 3]}`, in that order, and the ids no model has. One id alone works too.
    ///
    /// A model is found among the rows the related repository's `Repository::query` reaches for
    /// `Action::Show`, so a row hidden from the request is missing. A detach also finds
    /// soft-deleted models, as Restify for PHP does.
    ///
    /// # Errors
    ///
    /// A `422` when an id is neither a number nor a string.
    async fn related(
        &self,
        input: &Map<String, Value>,
        name: &str,
        change: Change,
        request: &Request,
    ) -> laravel::Result<(Vec<N::Model>, Vec<String>)> {
        let ids = match input.get(name) {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(ids)) => ids.clone(),
            Some(id) => vec![id.clone()],
        };
        if ids.iter().any(|id| !id.is_string() && !id.is_number()) {
            return Err(error::invalid(
                name,
                "Each attached id must be an int or a string.".to_owned(),
            ));
        }

        let mut models = Vec::with_capacity(ids.len());
        let mut missing = Vec::new();
        for id in &ids {
            let query = crate::model::query::<N::Model>();
            let query = if change == Change::Detach {
                query
            } else {
                soft_deletes::scope::<N>(query)
            };
            let query = N::query(query, request, Action::Show).await?;
            let found = match crate::ops::key_of_id::<N::Model>(id) {
                Some(key) => query.find(key).await?,
                None => None,
            };
            match found {
                Some(model) => models.push(model),
                None => missing.push(id.as_str().map_or_else(|| id.to_string(), str::to_owned)),
            }
        }
        Ok((models, missing))
    }

    /// Links `related` to `parent`, each join row with the pivots the request sent, and returns
    /// the new rows as Restify for PHP answers them.
    ///
    /// # Errors
    ///
    /// A `422` under the relationship's `name` when a model is already attached, or is sent twice,
    /// and nothing is written.
    async fn attach(
        &self,
        name: &str,
        parent: &M,
        related: Vec<N::Model>,
        input: &Map<String, Value>,
    ) -> laravel::Result<Value> {
        let rules = self.pivots.iter().fold(Rules::new(), |rules, pivot| {
            rules.field(pivot.name, pivot.rules.clone())
        });
        rules.validate(input).await?;
        self.not_attached(name, parent, &related).await?;

        let mut columns = Vec::new();
        let mut sent = Map::new();
        for pivot in &self.pivots {
            let Some(value) = input.get(pivot.name) else {
                continue;
            };
            let Some(expr) = (pivot.read)(value) else {
                return Err(error::invalid(
                    pivot.name,
                    format!("The {} field is invalid.", pivot.name),
                ));
            };
            columns.push((pivot.name, expr));
            sent.insert(pivot.name.to_owned(), value.clone());
        }

        let parent_key = serde_json::to_value(crate::model::read(&M::META.key, parent))?;
        let mut rows = Vec::with_capacity(related.len());
        let mut answer = Vec::with_capacity(related.len());
        for model in related {
            let mut row = sent.clone();
            row.insert(self.table.parent_column.to_owned(), parent_key.clone());
            row.insert(
                self.table.related_column.to_owned(),
                serde_json::to_value(crate::model::read(&<N::Model as Model>::META.key, &model))?,
            );
            if let Some((column, morph)) = self.table.morph {
                row.insert(column.to_owned(), morph.into());
            }
            answer.push(Value::Object(row));
            rows.push((model, crate::model::join_values::<N::Model, R::Join>(&columns)?));
        }
        self.through.relation.__attach(parent, rows).await?;

        Ok(json!({ "data": answer }))
    }

    /// Checks that none of `related` is attached to `parent` yet, and that none is sent twice.
    ///
    /// The framework's attach inserts a join row without looking, as Eloquent's does, so a unique
    /// index on the join table would answer the database's error, and a table without one would
    /// get a second row. Restify for PHP does the same. Here it is a `422` that names the ids.
    async fn not_attached(&self, name: &str, parent: &M, related: &[N::Model]) -> laravel::Result<()> {
        let key = |model: &N::Model| crate::model::read(&<N::Model as Model>::META.key, model).clone();
        let attached: Vec<String> = self
            .through
            .relation
            .__query(parent)
            .find_many(related.iter().map(key).collect::<Vec<_>>())
            .await?
            .iter()
            .map(crate::model::key::<N::Model>)
            .collect();

        let mut sent = Vec::new();
        let mut twice = Vec::new();
        for id in related.iter().map(crate::model::key::<N::Model>) {
            if sent.contains(&id) {
                twice.push(id);
            } else {
                sent.push(id);
            }
        }
        let model = <N::Model as Model>::META.name;
        if !attached.is_empty() {
            let (is, it) = if attached.len() == 1 {
                ("is", "it")
            } else {
                ("are", "them")
            };
            return Err(error::invalid(
                name,
                format!(
                    "{model} {} {is} already attached to this {}. Leave {it} out, or detach {it} first.",
                    attached.join(", "),
                    M::META.name,
                ),
            ));
        }
        if !twice.is_empty() {
            return Err(error::invalid(
                name,
                format!(
                    "{model} {} is sent more than once. Send each id once.",
                    twice.join(", ")
                ),
            ));
        }

        Ok(())
    }
}

/// The models an attach, detach or sync is about, for the policy to read.
#[derive(Clone)]
struct Relating<N>(Vec<N>);

/// Returns the models of `N` that an attach, a detach or a sync asks
/// [`Repository::authorize`](crate::Repository::authorize) about, such as the users being added
/// to a team. An attach and a detach ask once for each model, so the list holds one; a sync asks
/// once with them all. Outside those requests it is empty.
///
/// ```ignore
/// (Action::Attach("users"), Some(team)) => {
///     let user: User = request.user().await?.or_abort(401)?;
///     let joins_alone = restify::relating::<User>(request).iter().all(|member| member.id == user.id);
///     if user.is_admin || joins_alone { Ok(()) } else { Err(laravel::abort(403)) }
/// }
/// ```
#[must_use]
pub fn relating<N: Model>(request: &Request) -> &[N] {
    request
        .extension::<Relating<N>>()
        .map_or(&[], |relating| relating.0.as_slice())
}
