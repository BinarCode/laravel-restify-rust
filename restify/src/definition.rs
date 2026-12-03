//! What a repository declares, built once: its fields, scopes, relationships, actions and getters.
//!
//! A repository's methods, such as `Repository::fields`, build their lists each time they're
//! called. [`definition`] calls them once for each repository type and keeps the result for as
//! long as the process runs, so a request never rebuilds them. [`FieldSet::resolve`] then picks,
//! once for a request, the fields that request sees.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use laravel::prelude::*;
use serde_json::{Map, Value};

use crate::actions::Custom;
use crate::field::{Field, Scope, View, ask};
use crate::query::Names;
use crate::related::Related;
use crate::repository::Repository;

/// Everything a repository declares.
pub(crate) struct Definition<R: Repository> {
    /// The name in the repository's URLs and tool names: [`Repository::uri_key`].
    pub(crate) uri_key: String,
    /// What [`Repository::fields`] lists. Searching, filtering and sorting read it.
    pub(crate) fields: Vec<Field<R::Model>>,
    /// What [`Repository::fields_for`] lists for each view, in the order of [`View::ALL`].
    views: [Vec<Field<R::Model>>; 4],
    pub(crate) scopes: Vec<Scope<R::Model>>,
    /// The names the list's parameters may use, from `fields` and `scopes`.
    pub(crate) names: Names,
    pub(crate) related: Vec<Related<R::Model>>,
    pub(crate) actions: Vec<Custom<R::Model>>,
    pub(crate) getters: Vec<Custom<R::Model>>,
}

impl<R: Repository> Definition<R> {
    fn build() -> Self {
        let mut fields = R::fields();
        Field::declare_each_column_once(&mut fields);
        let scopes = R::scopes();

        Self {
            uri_key: R::uri_key(),
            names: Names::of(&fields, &scopes),
            fields,
            views: View::ALL.map(R::fields_for),
            scopes,
            related: R::related(),
            actions: R::actions(),
            getters: R::getters(),
        }
    }

    /// The fields `view` may show, before any gate is asked.
    pub(crate) fn shown_in(&self, view: View) -> impl Iterator<Item = &Field<R::Model>> {
        self.views[view as usize]
            .iter()
            .filter(move |field| field.shown_in(view))
    }

    /// Returns what's wrong with the repository's declarations, for the application to refuse to
    /// start with.
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut problems: Vec<String> = self
            .fields
            .iter()
            .flat_map(|field| field.problems(&self.uri_key))
            .collect();

        for view in View::ALL {
            let names: Vec<&str> = self.shown_in(view).map(|field| field.name).collect();

            for (index, name) in names.iter().enumerate() {
                let problem = format!(
                    "The {} repository shows two fields named `{name}`. Remove one from `Repository::fields`, or rename one with `Field::label`.",
                    self.uri_key
                );
                if names[..index].contains(name) && !problems.contains(&problem) {
                    problems.push(problem);
                }
            }
        }
        problems.extend(crate::actions::problems(self));
        problems.extend(crate::ops::problems(self));

        problems
    }
}

static DEFINITIONS: LazyLock<RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>> = LazyLock::new(RwLock::default);

/// Returns what the repository declares, building it the first time a repository type is asked
/// for.
///
/// Rust has no static per generic type, so the definitions live in one map by the repository's
/// type. A definition depends on nothing but the type, so every application in the process,
/// such as each test's, shares it.
pub(crate) fn definition<R: Repository>() -> Arc<Definition<R>> {
    let key = TypeId::of::<R>();
    let found = DEFINITIONS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned();
    let definition = found.unwrap_or_else(|| {
        // Built outside the write lock: a repository's `related` may ask for another definition.
        let built: Arc<dyn Any + Send + Sync> = Arc::new(Definition::<R>::build());

        DEFINITIONS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_insert(built)
            .clone()
    });

    // The map only ever holds a `Definition<R>` under `R`'s type, so the cast can't fail.
    definition.downcast().unwrap_or_else(|_| Arc::new(Definition::build()))
}

/// The fields one request sees in one view: those the view shows whose `can_see` gate the request
/// passes. The gates run once, in [`resolve`](Self::resolve), and each row then only reads values.
pub(crate) struct FieldSet<'d, M> {
    fields: Vec<&'d Field<M>>,
    /// The view the fields were picked for.
    pub(crate) view: View,
}

impl<'d, M> FieldSet<'d, M> {
    /// Picks the fields `request` sees in `view`.
    pub(crate) async fn resolve<R: Repository<Model = M>>(
        definition: &'d Definition<R>,
        request: &Request,
        view: View,
    ) -> laravel::Result<Self> {
        let mut fields = Vec::new();

        for field in definition.shown_in(view) {
            if ask(field.can_see.as_ref(), request, true).await? {
                fields.push(field);
            }
        }

        Ok(Self { fields, view })
    }

    /// Returns the `attributes` of one model.
    pub(crate) async fn attributes(&self, model: &M, request: &Request) -> laravel::Result<Map<String, Value>> {
        let mut attributes = Map::with_capacity(self.fields.len());

        for field in &self.fields {
            attributes.insert(field.name.to_owned(), field.value(model, request).await?);
        }

        Ok(attributes)
    }

    /// Returns the names of the fields, so a set can be rebuilt later with [`named`](Self::named)
    /// without asking the gates again.
    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.fields.iter().map(|field| field.name).collect()
    }

    /// Picks the fields of `view` named in `names`, which a [`resolve`](Self::resolve) of the same
    /// view returned. A related repository's resources use it: the gates run once per request,
    /// and each related model only reads values.
    pub(crate) fn named<R: Repository<Model = M>>(definition: &'d Definition<R>, view: View, names: &[&str]) -> Self {
        Self {
            fields: definition
                .shown_in(view)
                .filter(|field| names.contains(&field.name))
                .collect(),
            view,
        }
    }
}
