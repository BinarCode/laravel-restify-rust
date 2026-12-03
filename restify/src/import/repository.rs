//! A repository, with its policy, its input structs and the stubs of what the import can't
//! translate.

use std::fmt::Write as _;

use serde_json::Value;

use crate::import::Generator;
use crate::import::code::{Uses, doc};
use crate::import::columns::{self, ColumnType};
use crate::import::manifest::{Field, Model, Repository};
use crate::import::names::{class, code, field, literal, repository_stem};

mod fields;
mod inputs;
mod policy;
mod query;
mod relations;

pub(crate) use fields::{listing_conflicts, rule_call};
pub(crate) use policy::gate_stub;
pub(crate) use query::global_scope;

/// The repository methods the import translates, or turns into tasks it knows how to describe.
pub(crate) const TRANSLATED_METHODS: [&str; 23] = [
    "fields",
    "filters",
    "title",
    "subtitle",
    "label",
    "fieldsForIndex",
    "fieldsForShow",
    "fieldsForStore",
    "fieldsForUpdate",
    "fieldsForMcpIndex",
    "fieldsForMcpShow",
    "related",
    "include",
    "actions",
    "getters",
    "indexQuery",
    "mainQuery",
    "showQuery",
    "stored",
    "updated",
    "deleted",
    "matches",
    "sorts",
];

/// A field of the repository, read from the manifest.
struct Column<'a> {
    field: &'a Field,
    /// The model's column, or `None` for a computed field.
    name: Option<&'a str>,
    ty: Option<ColumnType>,
}

/// A column the repository's input sets in a hook, because its input type isn't the column's.
struct DateInput {
    column: String,
    nullable: bool,
}

impl Generator<'_> {
    /// A model's repository, with its input structs and stubs, for the model's file.
    pub(crate) fn repository(&mut self, model: &Model, repository: &Repository, uses: &mut Uses) -> String {
        let model_name = class(&model.class);
        let name = class(&repository.class);
        let stem = repository_stem(&repository.class);
        let database = &self.manifest.app.database;

        let fields: Vec<Column<'_>> = repository
            .fields
            .iter()
            .map(|field_def| {
                let column = model
                    .column(field_def.attribute())
                    .filter(|_| field_def.computed.is_none());
                Column {
                    field: field_def,
                    name: column.map(|column| column.name.as_str()),
                    ty: column.map(|column| columns::of(model, column, database)),
                }
            })
            .collect();

        let (inputs, dates) = self.inputs(model, repository, &fields, uses);
        let mut stubs = String::new();
        let mut out = inputs;

        uses.add("restify::Repository");
        uses.add("restify::Field");
        let _ = write!(
            out,
            "{}pub struct {name};\n\nimpl Repository for {name} {{\n    type Model = {model_name};\n    type Store = New{stem};\n    type Update = Edit{stem};\n",
            doc(
                0,
                &format!(
                    "The PHP repository {}{}, served at {}.",
                    code(&repository.class),
                    repository
                        .file
                        .as_deref()
                        .map(|file| format!(" ({})", code(file)))
                        .unwrap_or_default(),
                    code(&format!("/{}", repository.uri_key))
                )
            )
        );

        if repository.uri_key != model.table.replace('_', "-") {
            let _ = write!(
                out,
                "\n    fn uri_key() -> String {{\n        {}.to_owned()\n    }}\n",
                literal(&repository.uri_key)
            );
        }
        if let Some(kind) = repository.resource_type.as_deref().filter(|kind| *kind != model.table) {
            let _ = write!(
                out,
                "\n    fn resource_type() -> &'static str {{\n        {}\n    }}\n",
                literal(kind)
            );
        }
        for (statics, constant) in [
            ("defaultPerPage", "PER_PAGE"),
            ("defaultRelatablePerPage", "RELATABLE_PER_PAGE"),
        ] {
            if let Some(count) = repository
                .statics(statics)
                .and_then(Value::as_u64)
                .filter(|count| *count != 15)
            {
                let _ = write!(out, "\n    const {constant}: u64 = {count};\n");
            }
        }

        out.push_str(&self.routing(model, repository, uses, &mut stubs));
        out.push_str(&self.mcp(model, repository, uses));
        out.push_str(&self.fields(model, repository, &fields, uses, &mut stubs));
        out.push_str(&self.scopes(model, repository, uses, &mut stubs));
        out.push_str(&self.related(model, repository, uses, &mut stubs));
        out.push_str(&self.customs(model, repository, uses));

        if let Some(soft) = &model.soft_deletes {
            uses.add("laravel::model::Column");
            uses.add("laravel::time::Timestamp");
            let _ = write!(
                out,
                "\n    fn soft_deletes() -> Option<Column<{model_name}, Option<Timestamp>>> {{\n        Some({model_name}::{})\n    }}\n",
                field(&soft.column)
            );
        }

        out.push_str(&self.query(model, repository, uses));
        out.push_str(&self.hooks(model, repository, &dates, uses));
        out.push_str(&self.authorize(model, repository, uses));
        out.push_str("}\n");
        out.push_str(&self.global_search(model, repository, uses));

        if !stubs.is_empty() {
            out.push('\n');
            out.push_str(stubs.trim_end());
            out.push('\n');
        }

        out
    }
}

/// A JSON value as Rust code for `.default(..)`.
pub(crate) fn json_literal(value: &Value) -> String {
    match value {
        Value::String(text) => literal(text),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        other => format!("serde_json::json!({})", json_tokens(other, " ")),
    }
}

/// JSON as Rust code inside `json!(..)`. Each item and each entry is followed by `,` and `space`:
/// `" "` as `rustfmt` writes an array, or `""` for JSON's compact form. An object isn't Rust, so
/// `rustfmt` leaves a macro that holds one as it is. Every string is a Rust literal.
pub(crate) fn json_tokens(value: &Value, space: &str) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(|item| json_tokens(item, space))
                .collect::<Vec<_>>()
                .join(&format!(",{space}"))
        ),
        Value::Object(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|(key, value)| format!("{}:{space}{}", literal(key), json_tokens(value, space)))
                .collect();
            format!("{{{}}}", entries.join(&format!(",{space}")))
        }
        // JSON writes a control character as `\u0001`, which Rust doesn't read: a string is a Rust
        // literal.
        Value::String(text) => literal(text),
        scalar => scalar.to_string(),
    }
}

/// Values from the manifest, each quoted with [`code`], for a task's text.
fn quoted(values: &[String]) -> String {
    values.iter().map(|value| code(value)).collect::<Vec<_>>().join(", ")
}
