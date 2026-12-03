//! A repository's relationships, with their pivot fields.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use super::{gate_stub, quoted, rule_call};
use crate::import::Generator;
use crate::import::code::{Uses, chain};
use crate::import::columns::{self, Base};
use crate::import::manifest::{Field, Model, Relation, Repository};
use crate::import::names::{class, code, field, ident, repository_stem};
use crate::import::rules;
use crate::import::tasks::Kind;

impl Generator<'_> {
    /// `fn related()`.
    pub(super) fn related(
        &mut self,
        model: &Model,
        repository: &Repository,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let model_name = class(&model.class);
        let model_var = ident(&model_name.snake());
        let repository_name = class(&repository.class);
        let file = self.model_file(model);
        let mut lines = String::new();

        for entry in &repository.related {
            let relation_name = entry.relation.as_deref().unwrap_or(&entry.key);
            let relation = model.relation(relation_name);
            let supported = relation.is_some_and(|relation| {
                crate::import::check::SUPPORTED_RELATIONS.contains(&relation.kind.as_str())
                    && self
                        .manifest
                        .model(&relation.related)
                        .is_some_and(|related| related.is_app_model())
            });
            if entry.kind == "callback" || entry.using.is_some() || !supported || entry.key != relation_name {
                let task = self
                    .tasks
                    .add(
                        Kind::Relation,
                        format!("The relationship {} of `{repository_name}`", code(&entry.key)),
                        "The import couldn't declare it: it is built by a closure, its key isn't the relation's name, \
                         or its kind can't be loaded yet. Declare it on the model and list it here if Restify supports \
                         it; otherwise tell the owner it isn't served.",
                    )
                    .php(
                        entry
                            .using
                            .as_ref()
                            .and_then(|o| o.source.as_deref())
                            .or(repository.method("related").and_then(|m| m.source.as_deref())),
                    )
                    .rust(&file, format!("{repository_name}::related"))
                    .guide("`relationships.md`");
                // The marker stands where the relationship's line goes.
                let todo = task.marker(12);
                lines.push_str(&todo);
                continue;
            }

            let rust_relation = field(relation_name);
            let through = entry
                .field
                .as_ref()
                .and_then(|related_field| related_field.relation.as_ref())
                .and_then(|relation| relation.get("repository"))
                .and_then(Value::as_str);
            // A many-to-many relationship that a repository shows can also be attached, detached
            // and synced, as PHP's `BelongsToMany` and `MorphToMany` fields can.
            let many =
                relation.is_some_and(|relation| matches!(relation.kind.as_str(), "BelongsToMany" | "MorphToMany"));
            let mut calls = Vec::new();
            // The markers of the pivots' tasks, above the relationship's line.
            let mut markers = String::new();
            let head = match through {
                Some(other) if self.manifest.repository(other).is_some() => {
                    let other = class(other);
                    uses.add(&format!("crate::models::{other}"));
                    let constructor = if many { "many" } else { "through" };
                    format!(
                        "Related::{constructor}::<{other}>({model_name}::{rust_relation}, |{model_var}| &{model_var}.{rust_relation})"
                    )
                }
                _ => format!("Related::raw({model_name}::{rust_relation})"),
            };
            if let (true, Some(relation), Some(related_field)) = (many, relation, entry.field.as_ref()) {
                for pivot in related_field.pivots.iter().flatten() {
                    calls.extend(self.pivot(model, repository, relation, pivot, uses, &mut markers));
                }
            }

            if let Some(option) = entry.field.as_ref().and_then(|f| f.callbacks.get("can_see")) {
                let function = format!("{}_{rust_relation}_can_see", repository_stem(&repository.class).snake());
                let task = self
                    .tasks
                    .add(
                        Kind::Gate,
                        format!("Who sees the relationship {} of `{repository_name}`", code(&entry.key)),
                        "Return what PHP's closure returns. The stub returns `false`, so nobody gets the relationship.",
                    )
                    .php(option.source.as_deref())
                    .rust(&file, function.clone())
                    .guide("`relationships.md`, \"Who can see a relationship\"");
                let todo = task.marker(4);
                stubs.push_str(&gate_stub(
                    &function,
                    &format!("Whether the request may load the relationship {}.", code(&entry.key)),
                    "false",
                    &todo,
                ));
                calls.push(format!(".can_see({function})"));
            }
            lines.push_str(&markers);
            lines.push_str(&chain(12, &head, &calls, ","));
        }

        if lines.is_empty() {
            return String::new();
        }
        uses.add("restify::Related");
        format!(
            "\n    fn related() -> Vec<Related<{model_name}>> {{\n{}    }}\n",
            crate::import::code::vec_body(&lines)
        )
    }

    /// `.pivot(..)` for a pivot field of a many-to-many relationship, with its rules. When the
    /// join row has no such column, a task instead. The markers of its tasks go in `markers`.
    fn pivot(
        &mut self,
        model: &Model,
        repository: &Repository,
        relation: &Relation,
        pivot: &Field,
        uses: &mut Uses,
        markers: &mut String,
    ) -> Option<String> {
        let column = pivot.attribute();
        let table = relation.pivot.as_ref()?;
        let row = match relation.kind.as_str() {
            "BelongsToMany" => self
                .join_rows
                .iter()
                .find(|row| row.table == table.table && row.columns.iter().any(|name| name == column))
                .map(|row| row.name.clone()),
            _ => self
                .morphs
                .iter()
                .filter_map(|morph| morph.join_row.as_ref())
                .find(|(_, name, columns)| *name == table.table && columns.iter().any(|name| name == column))
                .map(|(row, _, _)| row.clone()),
        };
        let file = self.model_file(model);
        let repository_name = class(&repository.class);
        let Some(row) = row else {
            let task = self
                .tasks
                .add(
                    Kind::Relation,
                    format!(
                        "The pivot {} of {} in `{repository_name}`",
                        code(column),
                        code(&relation.name)
                    ),
                    format!(
                        "PHP shows and writes the pivot column {} of {}, which the manifest doesn't list. Add it to \
                         the join row, then `.pivot(Pivot::new(..))` to the relationship.",
                        code(column),
                        code(&table.table)
                    ),
                )
                .rust(&file, format!("{repository_name}::related"))
                .guide("`relationships.md`, \"Many-to-many relationships clients can change\"");
            markers.push_str(&task.marker(12));
            return None;
        };

        let base = table
            .table_columns
            .iter()
            .find(|described| described.name == column)
            .map_or(Base::Text, |described| {
                columns::of_pivot(described, &self.manifest.app.database).base
            });
        let mut translated = rules::translate(pivot.rules("store"), base, |rule| pivot.message(rule));
        // A rule `#[validate(..)]` has but a list of `Rule`s built in code can't hold, such as
        // `regex`, whose `Rule` returns a `Result`, refuses the pivot like an untranslated one.
        let mut calls = Vec::new();
        for rule in &translated.rules {
            match rule_call(rule) {
                Some(call) => calls.push(call),
                None => translated.untranslated.push(rule.clone()),
            }
        }
        if !translated.untranslated.is_empty() && !calls.iter().any(|call| call == "Rule::prohibited()") {
            calls.push("Rule::prohibited()".to_owned());
        }
        if !translated.untranslated.is_empty() {
            let task = self
                .tasks
                .add(
                    Kind::Rule,
                    format!("Rules of the pivot {} of {}", code(column), code(&relation.name)),
                    format!(
                        "Restify doesn't translate {} yet. Add the framework's `Rule` that checks the same to the \
                         pivot's `.rules([..])`. Until then the pivot has `Rule::prohibited()`, so a request that \
                         sends it is refused: remove it when the rule is written.",
                        quoted(&translated.untranslated)
                    ),
                )
                .rust(&file, format!("{repository_name}::related"))
                .guide("the framework's `validation.md`, \"Available rules\"");
            markers.push_str(&task.marker(12));
        }

        uses.add("restify::Pivot");
        let mut pivot_call = format!("Pivot::new({row}::{})", field(column));
        if !calls.is_empty() {
            uses.add("laravel::validation::Rule");
            let _ = write!(pivot_call, ".rules([{}])", calls.join(", "));
        }
        Some(format!(".pivot({pivot_call})"))
    }
}
