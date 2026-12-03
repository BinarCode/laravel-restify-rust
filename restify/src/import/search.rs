//! PHP's global search, `GET /api/restify/search`: a `GlobalSearch` impl for each repository PHP
//! searches, which the provider lists with `.global_search::<R>()`.
//!
//! In PHP every repository is searched unless it sets `$globallySearchable = false`. In Rust a
//! repository is left out until it opts in, so the import opts in each one PHP searches, and a
//! migrated application keeps its search results.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use crate::import::Generator;
use crate::import::code::{Uses, doc};
use crate::import::columns;
use crate::import::manifest::{Model, Repository};
use crate::import::names::{class, code, field, ident};
use crate::import::tasks::Kind;

/// Whether PHP's global search includes the repository.
pub(crate) fn is_globally_searchable(repository: &Repository) -> bool {
    repository.statics("globallySearchable").and_then(Value::as_bool) == Some(true)
}

impl Generator<'_> {
    /// `impl GlobalSearch for ..`, when PHP's global search includes the repository.
    pub(crate) fn global_search(&mut self, model: &Model, repository: &Repository, uses: &mut Uses) -> String {
        if !is_globally_searchable(repository) {
            return String::new();
        }
        let model_name = class(&model.class);
        let model_var = ident(&model_name.snake());
        let name = class(&repository.class);
        let file = self.model_file(model);
        uses.add("restify::GlobalSearch");

        let mut items = Vec::new();
        if let Some(results) = repository
            .statics("globalSearchResults")
            .and_then(Value::as_u64)
            .filter(|n| *n != 5)
        {
            items.push(format!("    const RESULTS: u64 = {results};\n"));
        }

        // The title is the column `$title` names, unless PHP computes it in `title()`.
        let column = repository
            .statics("title")
            .and_then(Value::as_str)
            .unwrap_or(&model.key.name);
        let title = model.column(column).map(|described| {
            let ty = columns::of(model, described, &self.manifest.app.database).rust();
            let value = format!("{model_var}.{}", field(column));
            match ty.as_str() {
                "String" => format!("{value}.clone()"),
                "Option<String>" => format!("{value}.clone().unwrap_or_default()"),
                _ => format!("{value}.to_string()"),
            }
        });
        let overridden = |method: &str| repository.method(method).filter(|method| method.overrides);
        match (title, overridden("title")) {
            (Some(title), None) if column != model.key.name => {
                items.push(format!(
                    "    fn title({model_var}: &{model_name}) -> String {{\n        {title}\n    }}\n"
                ));
            }
            (_, Some(method)) => {
                let task = self
                    .tasks
                    .add(
                        Kind::Value,
                        format!("The global search title of `{name}`"),
                        "PHP computes each result's `title` in `title()`. Return the same text. The stub shows the key.",
                    )
                    .php(method.source.as_deref())
                    .rust(&file, format!("{name}::title"))
                    .guide("`filtering.md`, \"Global search\"");
                let todo = task.marker(8);
                items.push(format!(
                    "    fn title({model_var}: &{model_name}) -> String {{\n{}        {model_var}.{}.to_string()\n    }}\n",
                    todo,
                    field(&model.key.name)
                ));
            }
            _ => {}
        }
        if let Some(method) = overridden("subtitle") {
            let task = self
                .tasks
                .add(
                    Kind::Value,
                    format!("The global search subtitle of `{name}`"),
                    "PHP computes each result's `subTitle` in `subtitle()`. Return the same text. The stub shows `null`.",
                )
                .php(method.source.as_deref())
                .rust(&file, format!("{name}::subtitle"))
                .guide("`filtering.md`, \"Global search\"");
            let todo = task.marker(8);
            items.push(format!(
                "    fn subtitle(_{model_var}: &{model_name}) -> Option<String> {{\n{}        None\n    }}\n",
                todo
            ));
        }
        if let Some(method) = overridden("label") {
            // Restify's default `label` stays until the task writes PHP's, where the marker is.
            let task = self
                .tasks
                .add(
                    Kind::Value,
                    format!("The global search label of `{name}`"),
                    "PHP names the repository in each result's `repositoryTitle` with `label()`. Write `fn label()` in \
                     the `GlobalSearch` impl that returns the same text. Restify's default is the URI key in words.",
                )
                .php(method.source.as_deref())
                .rust(&file, format!("{name}::label"))
                .guide("`filtering.md`, \"Global search\"");
            items.push(task.marker(4));
        }

        let about = doc(
            0,
            &format!(
                "PHP's global search, `GET /search`, includes {}.",
                code(&format!("/{}", repository.uri_key))
            ),
        );
        if items.is_empty() {
            return format!("\n{about}impl GlobalSearch for {name} {{}}\n");
        }
        let mut out = format!("\n{about}impl GlobalSearch for {name} {{\n");
        let _ = write!(out, "{}", items.join("\n"));
        out.push_str("}\n");
        out
    }
}
