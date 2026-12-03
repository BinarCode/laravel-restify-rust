//! A repository's input structs, and the hooks that set what an input can't fill by itself.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use super::{Column, DateInput, fields::null_coalescing_note, quoted};
use crate::import::Generator;
use crate::import::code::{Uses, doc};
use crate::import::columns::{self, Base};
use crate::import::manifest::{Model, Opt, Repository, Toggle};
use crate::import::names::{class, code, field, literal, repository_stem};
use crate::import::rules;
use crate::import::tasks::Kind;

impl Generator<'_> {
    /// The `Store` and `Update` input structs, and the columns that hooks must set.
    pub(super) fn inputs(
        &mut self,
        model: &Model,
        repository: &Repository,
        fields: &[Column<'_>],
        uses: &mut Uses,
    ) -> (String, Vec<DateInput>) {
        let stem = repository_stem(&repository.class);
        let model_name = class(&model.class);
        let file = self.model_file(model);
        let mut out = String::new();
        let mut dates = Vec::new();
        let guests = !self.manifest.requires_login();

        uses.add("laravel::prelude::*");
        uses.add("restify::Schema");

        for (kind, struct_name, about) in [
            ("store", format!("New{stem}"), "create"),
            ("update", format!("Edit{stem}"), "change"),
        ] {
            let in_view = repository.view(kind);
            let _ = writeln!(
                out,
                "{}#[laravel::input(fills = {model_name})]\n#[validate({})]\n#[derive(Schema)]\npub struct {struct_name} {{",
                doc(
                    0,
                    &if kind == "store" {
                        format!(
                            "What a client sends to {about} a {}. Only these fields can be written.",
                            model_name.snake()
                        )
                    } else {
                        format!(
                            "What a client sends to {about} a {}. A field left out keeps its value.",
                            model_name.snake()
                        )
                    }
                ),
                if guests { "anyone" } else { "authenticated" }
            );

            for (index, column) in fields.iter().enumerate() {
                let (Some(name), Some(ty)) = (column.name, column.ty.as_ref()) else {
                    continue;
                };
                let field_def = column.field;
                let writable = in_view.is_none_or(|view| view.contains(&index))
                    && !field_def.readonly.is_on()
                    && !field_def.hidden.is_on()
                    && ty.base != Base::RememberToken;
                if !writable {
                    continue;
                }

                // A file field's input is the upload; its column holds the file's path. A password
                // arrives as text, so its rules are those of a text.
                let upload = field_def.file.is_some();
                let input_base = match ty.base {
                    _ if upload => Base::Upload,
                    Base::Password => Base::Text,
                    base => base,
                };
                let translated = rules::translate(field_def.rules(kind), input_base, |rule| field_def.message(rule));
                let date = translated.date && ty.base == Base::Timestamp;
                let gate = if kind == "store" { "can_store" } else { "can_update" };
                let gated = field_def.callbacks.contains_key(gate)
                    || field_def.callbacks.contains_key("can_patch")
                    || matches!(field_def.readonly, Toggle::Dynamic(_))
                    || matches!(field_def.hidden, Toggle::Dynamic(_));
                let base = if date {
                    uses.add("restify::EloquentTimestamp");
                    "EloquentTimestamp".to_owned()
                } else if ty.base == Base::Password {
                    // The plain text, which the model's `PasswordHash` column hashes when the input
                    // fills it. `Password` keeps it out of logs and answers.
                    uses.add("laravel::hash::Password");
                    "Password".to_owned()
                } else {
                    if let Some(import) = input_base.import() {
                        uses.add(import);
                    }
                    input_base.rust().to_owned()
                };
                let nullable = translated.nullable;
                let rust_type = if kind == "update" || gated || !translated.required {
                    uses.add("laravel::validation::Sometimes");
                    if nullable {
                        format!("Sometimes<Option<{base}>>")
                    } else {
                        format!("Sometimes<{base}>")
                    }
                } else if nullable {
                    format!("Option<{base}>")
                } else {
                    base
                };
                // A nullable field a store may leave out is `Option`: absent writes `NULL`, which is
                // the column's default.
                let rust_type = match (kind, nullable, gated, translated.required) {
                    ("store", true, false, false) if model.column(name).is_some_and(|c| c.default.is_none()) => {
                        rust_type
                            .replacen("Sometimes<Option<", "Option<", 1)
                            .replacen(">>", ">", 1)
                    }
                    _ => rust_type,
                };

                if !translated.untranslated.is_empty() {
                    let item = format!("{struct_name}::{}", field(name));
                    let task = self
                        .tasks
                        .add(
                            Kind::Rule,
                            format!("Rules of `{item}`"),
                            format!(
                                "Restify doesn't translate {} yet. Add the framework's rule that checks the same, or a \
                                 custom rule, to the field's `#[validate(..)]`. Until then the field is `prohibited`, \
                                 so a request that sends it is refused: remove `prohibited` when the rule is written.",
                                quoted(&translated.untranslated)
                            ),
                        )
                        .rust(&file, item)
                        .guide("the framework's `validation.md`, \"Available rules\" and \"Custom rules\"");
                    let todo = task.marker(4);
                    out.push_str(&todo);
                }
                if let Some(Opt {
                    value: Value::String(text),
                    ..
                }) = &field_def.description
                {
                    out.push_str(&doc(4, text));
                }
                if upload {
                    // The file field stores the upload and writes the columns.
                    out.push_str("    #[fill(skip)]\n");
                }
                if date {
                    out.push_str("    #[fill(skip)]\n");
                    if kind == "store" {
                        dates.push(DateInput {
                            column: name.to_owned(),
                            nullable,
                        });
                    }
                }
                let mut validate = translated.rules.clone();
                // A MySQL `enum` column refuses any other value with a server error. The rule
                // answers `422` first.
                if let Some(values) = columns::enum_values(model.column(name))
                    && !validate.iter().any(|rule| rule.starts_with("one_of("))
                {
                    let values: Vec<String> = values.iter().map(|value| literal(value)).collect();
                    validate.push(format!("one_of({})", values.join(", ")));
                }
                if let Some(invalid) = &translated.invalid {
                    validate.push(format!("invalid = {}", literal(invalid)));
                }
                if !validate.is_empty() {
                    out.push_str(&crate::import::code::attribute(4, "validate", &validate));
                }
                let _ = writeln!(out, "    pub {}: {rust_type},", field(name));
            }
            out.push_str("}\n\n");
        }

        (out, dates)
    }

    /// The `creating`, `updating`, `stored`, `updated` and `deleted` hooks: the columns a date input
    /// sets, and stubs for PHP's code that runs around a write.
    pub(super) fn hooks(
        &mut self,
        model: &Model,
        repository: &Repository,
        dates: &[DateInput],
        uses: &mut Uses,
    ) -> String {
        let model_name = class(&model.class);
        let stem = repository_stem(&repository.class);
        let repository_name = class(&repository.class);
        let markers_for = |generator: &Self, hook: &str| -> String {
            generator
                .tasks
                .list
                .iter()
                .filter(|task| {
                    task.kind == Kind::Hook
                        && task
                            .rust
                            .as_ref()
                            .is_some_and(|(_, item)| *item == format!("{repository_name}::{hook}"))
                })
                .map(|task| task.marker(8))
                .collect()
        };

        // PHP's model hooks, such as `static::creating(..)` in `booted`, run for every write.
        if let Some(method) = model.method("booted").or_else(|| model.method("boot")) {
            let file = self.model_file(model);
            let php_code = method
                .source
                .as_deref()
                .and_then(|span| self.manifest.source(span))
                .map_or("", |source| source.code.as_str());
            self.tasks
                .add(
                    Kind::Hook,
                    format!(
                        "The model hooks of `{model_name}` ({}), for `{repository_name}`",
                        code(&method.name)
                    ),
                    format!(
                        "PHP runs this code around every write of a `{model_name}`. When it needs the request or the \
                         logged-in user, write it in the repository's `creating` and `updating` hooks. Otherwise write \
                         it as the model's own hooks (the framework's `models.md`, \"Hooks\"), so writes outside \
                         Restify run it too.{}",
                        null_coalescing_note(php_code)
                    ),
                )
                .php(method.source.as_deref())
                .rust(&file, format!("{repository_name}::creating"))
                .guide("`writing.md`, \"Setting columns the client can't\"");
        }
        for (method, hook) in [("stored", "stored"), ("updated", "updated"), ("deleted", "deleted")] {
            if let Some(method) = repository.method(method).filter(|method| !method.does_nothing()) {
                let file = self.model_file(model);
                self.tasks
                    .add(
                        Kind::Hook,
                        format!("{} of `{repository_name}`", code(&method.name)),
                        "PHP runs this after the write. Write it in the hook of the same name.",
                    )
                    .php(method.source.as_deref())
                    .rust(&file, format!("{repository_name}::{hook}"))
                    .guide("`writing.md`, \"After a write\"");
            }
        }

        let mut out = String::new();
        let creating = markers_for(self, "creating");
        if !dates.is_empty() || !creating.is_empty() {
            uses.add("laravel::model::CreateBuilder");
            // One `let` per column keeps each line short, whatever the column's name.
            let sets: String = dates
                .iter()
                .map(|date| {
                    let column = field(&date.column);
                    let value = if date.nullable {
                        format!("input.{column}.map(EloquentTimestamp::timestamp)")
                    } else {
                        format!("input.{column}.timestamp()")
                    };
                    format!("        let create = create.set({model_name}::{column}, {value});\n")
                })
                .collect();
            let input = if dates.is_empty() { "_input" } else { "input" };
            let _ = write!(
                out,
                "\n    async fn creating(\n        create: CreateBuilder<{model_name}>,\n        {input}: &New{stem},\n        _request: &Request,\n    ) -> laravel::Result<CreateBuilder<{model_name}>> {{\n{creating}{sets}        Ok(create)\n    }}\n"
            );
        }

        let updating = markers_for(self, "updating");
        if !dates.is_empty() || !updating.is_empty() {
            uses.add("laravel::model::UpdateBuilder");
            let mut lets = String::new();
            for date in dates {
                uses.add("laravel::validation::Sometimes");
                let column = field(&date.column);
                let value = if date.nullable {
                    format!("{column}.map(EloquentTimestamp::timestamp)")
                } else {
                    format!("{column}.timestamp()")
                };
                let set = format!("update.set({model_name}::{column}, {value})");
                let arm = format!("            Sometimes::Present({column}) => {set},");
                // `rustfmt` puts an arm that doesn't fit on one line in a block.
                let arm = if arm.len() > crate::import::code::MAX_WIDTH {
                    format!("            Sometimes::Present({column}) => {{\n                {set}\n            }}")
                } else {
                    arm
                };
                let _ = write!(
                    lets,
                    "        let update = match input.{column} {{\n{arm}\n            Sometimes::Missing => update,\n        }};\n"
                );
            }
            let input = if dates.is_empty() { "_input" } else { "input" };
            let _ = write!(
                out,
                "\n    async fn updating<'a>(\n        update: UpdateBuilder<'a, {model_name}>,\n        {input}: &Edit{stem},\n        _request: &Request,\n    ) -> laravel::Result<UpdateBuilder<'a, {model_name}>> {{\n{updating}{lets}        Ok(update)\n    }}\n"
            );
        }

        for hook in ["stored", "updated", "deleted"] {
            let markers = markers_for(self, hook);
            if !markers.is_empty() {
                let _ = write!(
                    out,
                    "\n    async fn {hook}(_{}: &{model_name}, _request: &Request) -> laravel::Result<()> {{\n{markers}        Ok(())\n    }}\n",
                    model_name.snake()
                );
            }
        }

        out
    }
}
