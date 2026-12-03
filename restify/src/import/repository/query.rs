//! A repository's scopes and its `query` method, with the model's global scopes.

use std::fmt::Write as _;

use serde_json::Value;

use super::{fields::is_custom_class, quoted};
use crate::import::Generator;
use crate::import::code::Uses;
use crate::import::manifest::{Filter, Manifest, Method, Model, Repository};
use crate::import::names::{basename, class, code, literal};
use crate::import::tasks::Kind;

/// The namespaces of the traits the import knows. `SoftDeletes`, the only one of them that adds a
/// global scope, is translated.
const KNOWN_TRAITS: [&str; 3] = ["Illuminate\\", "Laravel\\", "Binaryk\\LaravelRestify\\"];

impl Generator<'_> {
    /// `fn scopes()`, with a stub for each filter, sort and search PHP builds with its own query,
    /// and the advanced filters.
    pub(super) fn scopes(
        &mut self,
        model: &Model,
        repository: &Repository,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let model_name = class(&model.class);
        let repository_name = class(&repository.class);
        let file = self.model_file(model);
        let mut lines = String::new();

        // A match or a sort with a closure, a class of its own, a gate, or a related column.
        let custom = |filter: &&Filter| {
            filter.using.is_some() || filter.can_see.is_some() || filter.relation.is_some() || is_custom_class(filter)
        };
        let searches = repository
            .searchables
            .iter()
            .filter(|search| search.relation.is_some() || search.using.is_some());
        for (filter, kind) in repository
            .matches
            .iter()
            .filter(custom)
            .map(|filter| (filter, "filter"))
            .chain(repository.sorts.iter().filter(custom).map(|filter| (filter, "sort")))
            .chain(searches.map(|filter| (filter, "search")))
        {
            // A search through a relation has no column: PHP searches the related repository's.
            let name = filter
                .column
                .clone()
                .or_else(|| filter.relation.as_ref().and_then(Value::as_str).map(str::to_owned));
            let name = name.unwrap_or_default();
            let source = filter
                .using
                .as_ref()
                .or(filter.can_see.as_ref())
                .and_then(|o| o.source.clone());
            let class = filter.using.as_ref().and_then(|o| o.class.clone()).or_else(|| {
                filter
                    .class
                    .clone()
                    .filter(|class| !matches!(basename(class), "MatchFilter" | "SearchableFilter"))
            });
            let mut todo = match kind {
                "filter" => "PHP filters with its own query. Write it in the scope. The stub keeps no rows.".to_owned(),
                "sort" => "PHP sorts with its own query. Write it in the scope. The stub leaves the order as it is."
                    .to_owned(),
                _ => "PHP searches with its own query. Write the condition in the scope. The stub matches no row."
                    .to_owned(),
            };
            if let Some(relation) = filter.relation.as_ref().and_then(Value::as_str) {
                todo.push_str(&format!(
                    " It reads a column of the relationship {}: select it with a subquery, as the guide's author name \
                     example does.",
                    code(relation)
                ));
            }
            if let Some(class) = &class {
                todo.push_str(&format!(
                    " PHP's code is the class {}, in the PHP application.",
                    code(class)
                ));
            }
            let task = self
                .tasks
                .add(
                    Kind::Query,
                    format!("The {kind} {} of `{repository_name}`", code(&name)),
                    todo,
                )
                .php(source.as_deref())
                .rust(&file, format!("{repository_name}::scopes"))
                .guide("`filtering.md`, \"Scopes\"");
            let todo = task.marker(12);
            lines.push_str(&todo);
            uses.add("laravel::db");
            let line = match kind {
                "filter" => format!(
                    "Scope::matching({}, |query, _value, _negated| query.filter(db::raw!(\"1 = 0\"))),",
                    literal(&name)
                ),
                "sort" => format!("Scope::sorting({}, |query, _descending| query),", literal(&name)),
                _ => format!(
                    "Scope::searching({}, |_term| db::raw!(\"1 = 0\").into()),",
                    literal(&name)
                ),
            };
            let _ = writeln!(lines, "            {line}");
        }

        lines.push_str(&self.advanced_filters(model, repository, uses, stubs));

        if lines.is_empty() {
            return String::new();
        }
        uses.add("restify::Scope");
        format!(
            "\n    fn scopes() -> Vec<Scope<{model_name}>> {{\n{}    }}\n",
            crate::import::code::vec_body(&lines)
        )
    }

    /// `fn query()`, a stub when PHP narrows the repository's queries, or when the model has a
    /// global scope.
    pub(super) fn query(&mut self, model: &Model, repository: &Repository, uses: &mut Uses) -> String {
        // A method that only returns its query, as `restify:repository` writes it, narrows nothing.
        let methods: Vec<_> = ["indexQuery", "mainQuery", "showQuery"]
            .iter()
            .filter_map(|name| repository.method(name))
            .filter(|method| !method.does_nothing())
            .collect();
        let scope = global_scope(self.manifest, model);
        if methods.is_empty() && scope.is_none() {
            return String::new();
        }
        let model_name = class(&model.class);
        let repository_name = class(&repository.class);
        let file = self.model_file(model);
        let mut markers = String::new();
        if let Some((what, source)) = scope {
            let task = self
                .tasks
                .add(
                    Kind::Query,
                    format!("The global scope of `{model_name}` in `{repository_name}`"),
                    format!(
                        "PHP hides some rows of the model from every query: {what}. Write the same filter in `query`, \
                         for every `Action`. Relationships that load this model need it too: add it to the \
                         relationship's `filter` on the model. The stub keeps no rows, so every list is empty and \
                         every record answers `404` until it is done."
                    ),
                )
                .php(source)
                .rust(&file, format!("{repository_name}::query"))
                .guide("`repositories.md`, \"Narrowing every query\"");
            let todo = task.marker(8);
            markers.push_str(&todo);
        }
        for method in methods {
            let source = method
                .source
                .as_deref()
                .and_then(|span| self.manifest.source(span))
                .map_or("", |source| source.code.as_str());
            // PHP's `whereHas` leaves out the related model's soft-deleted rows; a subquery doesn't.
            let where_has = if source.contains("whereHas") || source.contains("WhereHas") {
                " PHP's `whereHas` and `orWhereHas` are `db::exists(..)` with a subquery. When the related model \
                 uses soft deletes, filter its `deleted_at` to null in the subquery too, as PHP does."
            } else {
                ""
            };
            let task = self
                .tasks
                .add(
                    Kind::Query,
                    format!("{} of `{repository_name}`", code(&method.name)),
                    format!(
                        "PHP narrows the repository's queries in {}. Write the same in `query`: `mainQuery` narrows \
                         every query, `indexQuery` only `Action::Index`, `showQuery` only `Action::Show`. The stub \
                         keeps no rows, so every list is empty and every record answers `404` until it is \
                         done.{where_has}",
                        code(&method.name)
                    ),
                )
                .php(method.source.as_deref())
                .rust(&file, format!("{repository_name}::query"))
                .guide("`repositories.md`, \"Narrowing every query\"");
            let todo = task.marker(8);
            markers.push_str(&todo);
        }
        uses.add("laravel::db");
        uses.add("laravel::db::Builder");
        uses.add("restify::Action");
        format!(
            "\n    async fn query(\n        query: Builder<{model_name}>,\n        _request: &Request,\n        _action: Action,\n    ) -> laravel::Result<Builder<{model_name}>> {{\n{markers}        Ok(query.filter(db::raw!(\"1 = 0\")))\n    }}\n"
        )
    }
}

/// Whether the model has a global scope, PHP's filter on every query of the model: what says so,
/// and the span of its PHP code when there is one.
///
/// The manifest's `global_scopes` decides. An export from before that key existed leaves it out,
/// and then this guesses: a method that calls `addGlobalScope`, such as `booted`, or a trait the
/// import doesn't know, which may add one.
pub(crate) fn global_scope<'a>(manifest: &Manifest, model: &'a Model) -> Option<(String, Option<&'a str>)> {
    let adds_scope = |method: &&Method| {
        method
            .source
            .as_deref()
            .and_then(|span| manifest.source(span))
            .is_some_and(|source| source.code.contains("addGlobalScope"))
    };
    let adding = model.methods.iter().find(adds_scope);
    if let Some(scopes) = &model.global_scopes {
        return (!scopes.is_empty()).then(|| {
            (
                format!("it has the global scopes {}", quoted(scopes)),
                adding.and_then(|method| method.source.as_deref()),
            )
        });
    }
    if let Some(method) = adding {
        return Some((
            format!("its method {} calls `addGlobalScope`", code(&method.name)),
            method.source.as_deref(),
        ));
    }
    let unknown: Vec<String> = model
        .traits
        .iter()
        .filter(|class| !KNOWN_TRAITS.iter().any(|known| class.starts_with(known)))
        .map(|class| code(class))
        .collect();
    (!unknown.is_empty()).then(|| {
        (
            format!(
                "it uses {}, which the import doesn't know and which may add a global scope",
                unknown.join(", ")
            ),
            None,
        )
    })
}
