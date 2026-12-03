//! A repository's fields, their filters, and the order of its lists.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use super::{Column, gate_stub, json_literal};
use crate::import::Generator;
use crate::import::code::{Uses, chain, doc, match_arm};
use crate::import::columns::{self, Base, ColumnType};
use crate::import::manifest::{Filter, Model, Opt, Repository, Toggle};
use crate::import::names::{basename, class, code, field, ident, literal, repository_stem};
use crate::import::tasks::Kind;

impl Generator<'_> {
    /// `fn fields()`, and `fn fields_for` when a view lists other fields.
    pub(super) fn fields(
        &mut self,
        model: &Model,
        repository: &Repository,
        fields: &[Column<'_>],
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let model_name = class(&model.class);
        let mut lines = Vec::new();

        // Columns clients may search, filter or sort by that no field shows.
        let shown: Vec<&str> = fields
            .iter()
            .filter(|column| !column.field.hidden.is_on())
            .filter_map(|column| column.name)
            .collect();
        let mut query_only: Vec<&str> = Vec::new();
        for column in self.filter_columns(model, repository) {
            if !shown.contains(&column) && !query_only.contains(&column) && model.column(column).is_some() {
                query_only.push(column);
            }
        }
        query_only.sort_by_key(|column| *column != model.key.name);
        for column in query_only {
            let ty = model
                .column(column)
                .map(|c| columns::of(model, c, &self.manifest.app.database));
            // Restify can't query a `Date` yet: its type task says so.
            if ty.as_ref().is_some_and(|ty| ty.base == Base::Date) {
                continue;
            }
            let calls = self.filter_calls(model, repository, column, ty.as_ref(), uses);
            lines.push((
                Some(column),
                chain(
                    12,
                    &format!("Field::query_only({model_name}::{})", field(column)),
                    &calls,
                    ",",
                ),
            ));
        }

        // Each field's line, once, by its position. A field only an MCP view lists, as an
        // overridden `fieldsForMcpIndex` does, is only in that view's arm of `fields_for`.
        let mcp_views = [("mcp_index", "index", "McpIndex"), ("mcp_show", "show", "McpShow")];
        let mut by_position = std::collections::BTreeMap::new();
        for (index, column) in fields.iter().enumerate() {
            let listed = in_http_view(repository, index)
                || mcp_views
                    .iter()
                    .any(|(view, ..)| repository.view(view).is_some_and(|view| view.contains(&index)));
            if (basename(&column.field.class) == "Field" || is_file_field(column)) && listed {
                by_position.insert(index, self.field(model, repository, index, column, uses, stubs));
            }
        }
        for (index, line) in &by_position {
            if in_http_view(repository, *index) {
                lines.push((fields[*index].name, line.clone()));
            }
        }

        // Restify lists the matches, the searches and the sorts in the order of `fields()`, and PHP
        // in the order of `$match`, `$search` and `$sort`: put the fields in an order that keeps all
        // three. `--check` reports a repository whose lists no order keeps.
        let columns: Vec<Option<&str>> = lines.iter().map(|(column, _)| *column).collect();
        let lines: Vec<String> = match listing_order(model, repository, &columns) {
            Ok(order) => order.into_iter().map(|index| lines[index].1.clone()).collect(),
            Err(_) => lines.into_iter().map(|(_, line)| line).collect(),
        };

        let mut out = format!(
            "\n    fn fields() -> Vec<Field<{model_name}>> {{\n{}    }}\n",
            crate::import::code::vec_body(&lines.concat())
        );

        // The MCP views that list other fields than the same view over HTTP.
        let all: Vec<usize> = (0..fields.len())
            .filter(|index| in_http_view(repository, *index))
            .collect();
        let mut arms = Vec::new();
        for (mcp_view, http_view, variant) in mcp_views {
            let Some(positions) = repository.view(mcp_view) else {
                continue;
            };
            let http = repository
                .view(http_view)
                .map_or_else(|| all.clone(), <[usize]>::to_vec);
            if positions == http.as_slice() {
                continue;
            }
            let items: String = positions
                .iter()
                .filter_map(|index| by_position.get(index))
                .map(|line| line.lines().map(|line| format!("    {line}\n")).collect::<String>())
                .collect();
            arms.push(match_arm(&format!("View::{variant}"), &items));
        }
        if !arms.is_empty() {
            uses.add("restify::View");
            let _ = write!(
                out,
                "\n{}    fn fields_for(view: View) -> Vec<Field<{model_name}>> {{\n        match view {{\n{}            _ => \
                 Self::fields(),\n        }}\n    }}\n",
                doc(
                    4,
                    "PHP's `fieldsForMcpIndex` and `fieldsForMcpShow`: the fields agents see, where they differ."
                ),
                arms.concat()
            );
        }

        // Lists that show other fields than one record does, as an overridden `fieldsForIndex`
        // does. Compare the two views with each other, not with `all`: a field that only another
        // view lists, such as one of `fieldsForStoreBulk`, is already written hidden from both.
        let index = repository
            .view("index")
            .map(<[usize]>::to_vec)
            .unwrap_or_else(|| all.clone());
        let show = repository
            .view("show")
            .map(<[usize]>::to_vec)
            .unwrap_or_else(|| all.clone());
        if index != show {
            let file = self.model_file(model);
            let task = self
                .tasks
                .add(
                    Kind::Value,
                    format!("Fields of each view of `{}`", class(&repository.class)),
                    format!(
                        "PHP lists other fields for lists ({}) than for one record ({}). `fields()` lists them all, so \
                         searching and sorting work. Write `fn fields_for(view: View)` that returns the fields of each \
                         view, as the guide shows.{}",
                        names(fields, &index),
                        names(fields, &show),
                        if arms.is_empty() {
                            ""
                        } else {
                            " The import wrote `fields_for` for the MCP views: add the arms for `View::Index` and \
                             `View::Show` to it."
                        }
                    ),
                )
                .rust(&file, format!("{}::fields_for", class(&repository.class)))
                .guide("`fields.md`, \"Different fields for one view\"");
            let todo = task.marker(4);
            out.push_str(&todo);
        }

        out
    }

    /// The columns of the repository's matches, sorts and searchables that need a field, without
    /// PHP's defaults, which Restify has too.
    fn filter_columns<'a>(&self, model: &Model, repository: &'a Repository) -> Vec<&'a str> {
        let default_sort = format!("{}.{}", model.table, model.key.name);
        let explicit_match = repository
            .statics("match")
            .is_some_and(|m| m.as_object().is_some_and(|m| !m.is_empty()));

        repository
            .matches
            .iter()
            .filter(|_| explicit_match)
            .chain(repository.sorts.iter().filter(|sort| sort.column() != default_sort))
            .chain(&repository.searchables)
            .filter(|filter| filter.relation.is_none() && filter.using.is_none())
            .filter(|filter| !is_custom_class(filter))
            .map(|filter| filter.column())
            .filter(|column| !column.is_empty())
            .chain(repository.static_strings("groupBy"))
            .collect()
    }

    /// `.searchable()`, `.matchable()`, `.sortable()` and `.groupable()` for a column.
    fn filter_calls(
        &mut self,
        model: &Model,
        repository: &Repository,
        column: &str,
        ty: Option<&ColumnType>,
        uses: &mut Uses,
    ) -> Vec<String> {
        let mut calls = Vec::new();
        let columns = self.filter_columns(model, repository);
        let simple = |filter: &&crate::import::manifest::Filter| {
            filter.column() == column && filter.relation.is_none() && filter.using.is_none() && !is_custom_class(filter)
        };

        if repository.searchables.iter().any(|f| simple(&f)) && columns.contains(&column) {
            calls.push(".searchable()".to_owned());
        }
        let explicit_match = repository
            .statics("match")
            .is_some_and(|m| m.as_object().is_some_and(|m| !m.is_empty()));
        if let Some(filter) = repository.matches.iter().find(|f| simple(f)).filter(|_| explicit_match) {
            let wanted = match filter.kind.as_deref().unwrap_or("text") {
                "integer" | "int" => "Integer",
                "bool" | "boolean" => "Bool",
                "datetime" | "date" => "Datetime",
                "between" => "Between",
                "array" => "Array",
                _ => "Text",
            };
            let default = ty.and_then(|ty| match ty.base {
                Base::Integer(_) => Some("Integer"),
                Base::Text | Base::Uuid | Base::Decimal | Base::Float => Some("Text"),
                Base::Boolean => Some("Bool"),
                Base::Timestamp | Base::Date => Some("Datetime"),
                _ => None,
            });
            if ty.is_some() && default.is_none() {
                // The column's Rust type can't read a filter's value, so the application would
                // refuse to start with `matchable_as`: a scope must do the filter.
                let repository_name = class(&repository.class);
                let file = self.model_file(model);
                self.tasks
                    .add(
                        Kind::Query,
                        format!("The filter by `{column}` of `{repository_name}`"),
                        format!(
                            "PHP's `$match` filters by `{column}`, whose Rust type can't read a filter's value. \
                             Write a `Scope::matching(\"{column}\", ..)` in the repository's `scopes`."
                        ),
                    )
                    .rust(&file, format!("{repository_name}::scopes"))
                    .guide("`filtering.md`, \"Scopes\"");
            } else if default == Some(wanted) {
                calls.push(".matchable()".to_owned());
            } else {
                uses.add("restify::MatchKind");
                calls.push(format!(".matchable_as(MatchKind::{wanted})"));
            }
        }
        if repository.sorts.iter().any(|f| simple(&f)) {
            calls.push(".sortable()".to_owned());
        }
        if repository.static_strings("groupBy").contains(&column) {
            calls.push(".groupable()".to_owned());
        }

        calls
    }

    /// One `Field::..` line of `fields()`.
    fn field(
        &mut self,
        model: &Model,
        repository: &Repository,
        index: usize,
        column: &Column<'_>,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let model_name = class(&model.class);
        let model_var = ident(&model_name.snake());
        let repository_name = class(&repository.class);
        let file = self.model_file(model);
        let field_def = column.field;
        let key = field_def.key.as_str();
        let quoted_key = code(key);
        // Named after the repository, not the model: two repositories of one model share its file.
        let prefix = repository_stem(&repository.class).snake();
        let stub = |gate: &str| format!("{prefix}_{}_{gate}", field(key).trim_end_matches('_'));
        for (callback, hook) in [
            ("store_callback", "creating"),
            ("fill_callback", "creating"),
            ("store_bulk_callback", "creating"),
            ("update_callback", "updating"),
            ("after_store", "stored"),
            ("after_update", "updated"),
        ] {
            if let Some(option) = field_def.callbacks.get(callback) {
                self.tasks
                    .add(
                        Kind::Hook,
                        format!("`{callback}` of {quoted_key} in `{repository_name}`"),
                        format!(
                            "PHP runs this closure when it writes the field. Do the same in the repository's \
                             `{hook}` hook."
                        ),
                    )
                    .php(option.source.as_deref())
                    .rust(&file, format!("{repository_name}::{hook}"))
                    .guide("`writing.md`, \"Setting columns the client can't\"");
            }
        }
        if let Some(option) = &field_def.value {
            self.tasks
                .add(
                    Kind::Hook,
                    format!("The value PHP stores in {quoted_key} of `{repository_name}`"),
                    "PHP sets the column itself with `->value(..)`; clients can't. Set it in the repository's \
                     `creating` hook, as the guide's example sets the author of a post.",
                )
                .php(option.source.as_deref())
                .rust(&file, format!("{repository_name}::creating"))
                .guide("`writing.md`, \"Setting columns the client can't\"");
        }

        // A hidden field shows nowhere: PHP only writes it, with the value above. A password is
        // never shown either: its input writes it, and a hash has no JSON.
        if field_def.hidden.is_on() || column.ty.as_ref().is_some_and(|ty| ty.base == Base::Password) {
            return String::new();
        }

        let mut calls = Vec::new();
        // The task markers of a file field's settings, above the field's line.
        let mut markers_before = String::new();

        let head = match (column.name, column.ty.as_ref()) {
            // A morph type column holds an enum Restify can't show as it is: show its stored name, as
            // PHP does. The parent's nested routes write it.
            (Some(name), Some(_)) if self.morph_to(model, name).is_some() => {
                let var = &model_var;
                format!(
                    "Field::computed({}, |{var}: &{model_name}| {var}.{}.to_string())",
                    literal(key),
                    field(name)
                )
            }
            (Some(name), Some(_)) if is_file_field(column) => {
                if key != name {
                    calls.push(format!(".label({})", literal(key)));
                }
                self.file_field(model, repository, column, &mut calls, &mut markers_before);
                let kind = if basename(&field_def.class) == "Image" {
                    "image"
                } else {
                    "file"
                };
                format!("Field::{kind}({model_name}::{})", field(name))
            }
            (Some(name), Some(ty)) => {
                // PHP shows a column the model casts to a date as a datetime at midnight.
                if ty.base == Base::Date && ty.date_cast {
                    calls.push(".resolve(php::resolve_date)".to_owned());
                    uses.add("crate::models::php");
                }
                if key != name {
                    calls.push(format!(".label({})", literal(key)));
                }
                if ty.integer_boolean {
                    calls.push(".as_integer()".to_owned());
                }
                if let Some(count) = ty.decimals {
                    calls.push(format!(".decimals({count})"));
                }
                // A field only an MCP view lists isn't searched or sorted by: `fields()` is.
                if in_http_view(repository, index) {
                    calls.extend(self.filter_calls(model, repository, name, Some(ty), uses));
                }
                format!("Field::new({model_name}::{})", field(name))
            }
            _ => {
                // A computed field: PHP's `field('excerpt', fn () => ..)`, an accessor, or `$appends`.
                let function = stub("value");
                let source = field_def
                    .computed
                    .as_ref()
                    .or_else(|| field_def.callbacks.get("resolve_callback"))
                    .and_then(|option| option.source.clone());
                let task = self
                    .tasks
                    .add(
                        Kind::Value,
                        format!("The computed field {quoted_key} of `{repository_name}`"),
                        "Return what PHP shows. The stub shows `null`. If the value needs the request, such as the \
                         logged-in user, use `Field::computed_with` with an `async fn(&Model, &Request)` instead.",
                    )
                    .php(source.as_deref())
                    .rust(&file, function.clone())
                    .guide("`fields.md`, \"Computed fields\"");
                let todo = task.marker(4);
                uses.add("serde_json::Value");
                let _ = write!(
                    stubs,
                    "{}fn {function}(_{model_var}: &{model_name}) -> Value {{\n{}    Value::Null\n}}\n\n",
                    doc(0, &format!("The value of the computed field {quoted_key}.")),
                    todo
                );
                format!("Field::computed({}, {function})", literal(key))
            }
        };

        // Which views show it. A field only an MCP view lists is shown by that view's arm of
        // `fields_for`, not hidden from it.
        let visible = |toggle: &Toggle, view: &str| -> bool {
            toggle.is_on() && repository.view(view).is_none_or(|list| list.contains(&index))
        };
        let mut markers = String::new();
        for (toggle, view, call, what) in [
            (&field_def.show_on_index, "index", ".hide_from_index()", "lists"),
            (&field_def.show_on_show, "show", ".hide_from_show()", "one record"),
        ] {
            if let Some(option) = toggle.dynamic() {
                let task = self
                    .tasks
                    .add(
                        Kind::Gate,
                        format!("When {what} show {quoted_key} of `{repository_name}`"),
                        format!(
                            "PHP decides per request whether {what} show the field. Restify hides a field from a view \
                             for everyone, so the field is hidden from {what} for now. If PHP's closure depends on the \
                             user, remove `{call}` and give the field a `can_see` gate that says the same."
                        ),
                    )
                    .php(option.source.as_deref())
                    .rust(&file, format!("{repository_name}::fields"))
                    .guide("`fields.md`, \"Showing a field to some users\"");
                let todo = task.marker(12);
                markers.push_str(&todo);
                calls.push(call.to_owned());
            } else if !visible(toggle, view) && in_http_view(repository, index) {
                calls.push(call.to_owned());
            }
        }
        if field_def.hide_from_mcp.is_on() {
            calls.push(".hide_from_mcp()".to_owned());
        }

        if let Some(Opt { kind, value, .. }) = &field_def.default
            && kind == "value"
            && !value.is_null()
        {
            calls.push(format!(".default({})", json_literal(value)));
        }
        if let Some(Opt {
            value: Value::String(text),
            ..
        }) = &field_def.description
        {
            calls.push(format!(".description({})", literal(text)));
        }

        // Closures that change the value, and gates.
        // A file field's `url` is PHP's own closure, which `.url()` replaces.
        let shows_url = field_def.file.as_ref().is_some_and(|file| file.url.is_some());
        if column.name.is_some()
            && let Some(option) = ["resolve_callback", "index_callback", "show_callback"]
                .iter()
                .filter(|name| !(shows_url && **name == "resolve_callback"))
                .find_map(|name| field_def.callbacks.get(*name))
        {
            let function = stub("resolve");
            let task = self
                .tasks
                .add(
                    Kind::Value,
                    format!("What {quoted_key} of `{repository_name}` shows"),
                    "PHP changes the column's value before it is shown. The stub shows `null`. Return the value PHP \
                     shows, as JSON, from the column's JSON and the model.",
                )
                .php(option.source.as_deref())
                .rust(&file, function.clone())
                .guide("`fields.md`, \"Changing what a field shows\"");
            let todo = task.marker(4);
            uses.add("serde_json::Value");
            let _ = write!(
                stubs,
                "{}fn {function}(_value: Value, _{model_var}: &{model_name}) -> Value {{\n{}    Value::Null\n}}\n\n",
                doc(0, &format!("What the field {quoted_key} shows.")),
                todo
            );
            calls.push(format!(".resolve({function})"));
        }

        // The title of each gate's task, with `{}` for the field.
        let gates: Vec<(&str, &str, Option<&Opt>, bool)> = vec![
            ("can_see", "Who sees {}", field_def.callbacks.get("can_see"), false),
            (
                "can_store",
                "Who may send {} to create",
                field_def.callbacks.get("can_store"),
                false,
            ),
            (
                "can_update",
                "Who may send {} with `PUT`",
                field_def.callbacks.get("can_update"),
                false,
            ),
            (
                "can_patch",
                "Who may send {} with `PATCH`",
                field_def.callbacks.get("can_patch"),
                false,
            ),
            (
                "readonly_when",
                "When {} is read-only",
                field_def.readonly.dynamic(),
                true,
            ),
        ];
        for (gate, what, option, readonly) in gates {
            let Some(option) = option else { continue };
            let function = stub(gate);
            let refuse = if readonly { "true" } else { "false" };
            let negate = if option.negate {
                " PHP stores this setting negated: the field is the opposite of what the closure returns."
            } else {
                ""
            };
            let task = self
                .tasks
                .add(
                    Kind::Gate,
                    format!("{} in `{repository_name}`", what.replace("{}", &quoted_key)),
                    format!(
                        "Replace the `Ok({refuse})` after the marker with what PHP's closure returns. Read the user \
                         with `request.user()`. Keep the `request.authenticated()` check above it: login and register \
                         have no guard, so `request.user()` fails there, and a guest gets `{refuse}`, which {}.{negate}",
                        if readonly { "keeps clients from writing the field" } else { "refuses" }
                    ),
                )
                .php(option.source.as_deref())
                .rust(&file, function.clone())
                .guide(if gate == "can_see" {
                    "`fields.md`, \"Showing a field to some users\""
                } else {
                    "`writing.md`, \"Fields only some users may write\""
                });
            let todo = task.marker(4);
            stubs.push_str(&gate_stub(
                &function,
                &format!("Whether the request passes the `{gate}` gate of the field {quoted_key}."),
                refuse,
                &todo,
            ));
            calls.push(format!(".{gate}({function})"));
        }

        // A field PHP hides with a closure: until the closure is translated, nobody sees or
        // writes it. One stub answers for every gate the field has no stub of its own for.
        if let Some(option) = field_def.hidden.dynamic() {
            let function = stub("hidden");
            let task = self
                .tasks
                .add(
                    Kind::Gate,
                    format!("When {quoted_key} of `{repository_name}` is hidden"),
                    "PHP hides the field when its closure returns `true`. The stub refuses, so nobody sees the \
                     field or sends it. Return `Ok(true)` when PHP's closure returns `false`, then check each gate \
                     that uses this function.",
                )
                .php(option.source.as_deref())
                .rust(&file, function.clone())
                .guide("`fields.md`, \"Showing a field to some users\"");
            let todo = task.marker(4);
            stubs.push_str(&gate_stub(
                &function,
                &format!(
                    "Whether the request may see and send the field {quoted_key}, which PHP hides with a closure."
                ),
                "false",
                &todo,
            ));
            for gate in ["can_see", "can_store", "can_update", "can_patch"] {
                if !field_def.callbacks.contains_key(gate) {
                    calls.push(format!(".{gate}({function})"));
                }
            }
        }

        markers_before + &markers + &chain(12, &head, &calls, ",")
    }

    /// The settings of a `File` or `Image` field, such as `.path("avatars")`, and a task for each
    /// one PHP does with its own code: a closure that names the file, a class or closure that stores
    /// it, and a temporary URL.
    fn file_field(
        &mut self,
        model: &Model,
        repository: &Repository,
        column: &Column<'_>,
        calls: &mut Vec<String>,
        markers: &mut String,
    ) {
        let Some(file) = &column.field.file else {
            return;
        };
        let model_name = class(&model.class);
        let repository_name = class(&repository.class);
        let key = code(&column.field.key);
        let rust_file = self.model_file(model);

        if file.disk != "public" {
            calls.push(format!(".disk({})", literal(&file.disk)));
        }
        let folder = file.path.trim_matches('/');
        if !folder.is_empty() {
            calls.push(format!(".path({})", literal(folder)));
        }
        if let Some(Opt {
            kind,
            value: Value::String(name),
            ..
        }) = &file.store_as
            && kind == "value"
        {
            calls.push(format!(".store_as({})", literal(name)));
        }
        // Each column must have the type the method takes: `Option<String>` for the name, and
        // `Option<i64>` for the size.
        let database = &self.manifest.app.database;
        let fits = |name: &str, base: Base| {
            model
                .column(name)
                .map(|found| columns::of(model, found, database))
                .is_some_and(|ty| ty.base == base && ty.nullable)
        };
        let mut unfit = Vec::new();
        for (column_name, method, base) in [
            (&file.original_name, "store_original_name", Base::Text),
            (&file.size, "store_size", Base::Integer("i64")),
        ] {
            let Some(name) = column_name.as_deref() else {
                continue;
            };
            if fits(name, base) {
                calls.push(format!(".{method}({model_name}::{})", field(name)));
            } else {
                unfit.push(format!("`{method}` ({})", code(name)));
            }
        }
        if file.prunable {
            calls.push(".prunable()".to_owned());
        }
        if !file.deletable {
            calls.push(".deletable(false)".to_owned());
        }
        if file.url.as_deref() == Some("full") {
            calls.push(".url()".to_owned());
        }

        let mut task = |title: String, about: &str, php: Option<&Opt>, guide: &str| {
            let task = self
                .tasks
                .add(Kind::Hook, title, about.to_owned())
                .php(php.and_then(|option| option.source.as_deref()))
                .rust(&rust_file, format!("{repository_name}::fields"))
                .guide(guide);
            let todo = task.marker(12);
            markers.push_str(&todo);
        };
        if !unfit.is_empty() {
            task(
                format!("The columns {key} of `{repository_name}` writes on each upload"),
                &format!(
                    "PHP also writes {} on each upload, and the column's type isn't the one the method takes: a \
                     nullable text column for the name, a nullable 64-bit integer for the size. Change the column's \
                     type in a migration and add the method, or set the column in the `creating` and `updating` \
                     hooks.",
                    unfit.join(" and ")
                ),
                None,
                "`files.md`, \"Keeping the file's name and size\"",
            );
        }
        if let Some(option) = file.store_as.as_ref().filter(|option| option.kind != "value") {
            task(
                format!("The name {key} of `{repository_name}` stores each upload under"),
                "PHP names each stored file with its own closure (`storeAs(fn ..)`). The field stores it under a random \
                 name for now. To keep PHP's names, take `Field::file` out, store the file yourself in the `creating` \
                 and `updating` hooks, which get the input's `UploadedFile`, and set the column to the path.",
                Some(option),
                "`files.md`, \"Storing the file yourself\"",
            );
        }
        if let Some(option) = &file.store {
            task(
                format!("How {key} of `{repository_name}` stores its upload"),
                &format!(
                    "PHP stores the upload with its own code{}. Restify stores it on the field's disk and writes the \
                     path. If PHP's code does more, such as resizing an image or writing other columns, do it in the \
                     `creating` and `updating` hooks, which get the input's `UploadedFile`.",
                    option
                        .class
                        .as_deref()
                        .map(|class| format!(" ({})", code(class)))
                        .unwrap_or_default()
                ),
                Some(option),
                "`files.md`, \"Storing the file yourself\"",
            );
        }
        if file.url.as_deref() == Some("temporary") {
            task(
                format!("The temporary URL {key} of `{repository_name}` shows"),
                "PHP shows a temporary URL of the file. Restify shows the file's path. Show a URL that expires with \
                 `Field::computed_with` and `laravel::storage::disk(..)?.temporary_url(path, expiration)`.",
                None,
                "`files.md`, \"Showing the file\"",
            );
        }
    }
}

/// Whether a field is a `File` or `Image` field that `Field::file` or `Field::image` can hold: its
/// column is a nullable text column, which holds the file's path. `--check` reports any other.
fn is_file_field(column: &Column<'_>) -> bool {
    column.field.file.is_some()
        && matches!(basename(&column.field.class), "File" | "Image")
        && column
            .ty
            .as_ref()
            .is_some_and(|ty| ty.base == Base::Text && ty.nullable)
}

/// Whether a match or a search is a class of the application's own, such as a
/// `PopularMatchFilter`, rather than one of Restify's that reads a column.
pub(super) fn is_custom_class(filter: &Filter) -> bool {
    filter
        .class
        .as_deref()
        .is_some_and(|class| !matches!(basename(class), "MatchFilter" | "SearchableFilter" | "SortableFilter"))
}

/// A rule as `#[validate(..)]` writes it, such as `one_of("a", "b")`, as the framework's `Rule`
/// value, such as `Rule::one_of(["a", "b"])`, for a list of rules built in code.
///
/// `None` for a rule such a list can't hold as the import writes it: `regex`, `not_regex` and
/// `date_format`, whose `Rule` returns a `Result`; `exists` and `unique`, which are database
/// rules; and a rule naming another field whose name was changed to be Rust, such as `type_`,
/// because the list names fields as the client sends them.
pub(crate) fn rule_call(rule: &str) -> Option<String> {
    // A custom message stays as it is, after the rule.
    let (rule, message) = rule
        .split_once(".message(")
        .map_or((rule, String::new()), |(rule, message)| {
            (rule, format!(".message({message}"))
        });
    // The name a field has in the request: `field` adds a `_` to a name it changes.
    let sent = |name: &str| (!name.ends_with('_')).then(|| literal(name));
    let (name, arguments) = match rule.split_once('(') {
        None => (rule, None),
        Some((name, arguments)) => (name, Some(arguments.strip_suffix(')')?)),
    };

    let call = match (name, arguments) {
        ("regex" | "not_regex" | "date_format" | "exists" | "unique", _) => return None,
        // `#[validate(uuid)]` and `#[validate(url)]` mean these.
        ("uuid", None) => "Rule::uuid(None)".to_owned(),
        ("url", None) => "Rule::url([\"http\", \"https\"])".to_owned(),
        (_, None) => format!("Rule::{name}()"),
        (
            "one_of" | "not_one_of" | "starts_with" | "ends_with" | "doesnt_start_with" | "doesnt_end_with" | "mimes"
            | "extensions" | "url",
            Some(values),
        ) => format!("Rule::{name}([{values}])"),
        (
            "same"
            | "different"
            | "gt"
            | "gte"
            | "lt"
            | "lte"
            | "after"
            | "after_or_equal"
            | "before"
            | "before_or_equal"
            | "date_equals"
            | "required_if_accepted"
            | "required_if_declined"
            | "prohibited_if_accepted"
            | "prohibited_if_declined",
            Some(other),
        ) => format!("Rule::{name}({})", sent(other)?),
        (
            "required_with"
            | "required_with_all"
            | "required_without"
            | "required_without_all"
            | "present_with"
            | "present_with_all"
            | "missing_with"
            | "missing_with_all"
            | "prohibits",
            Some(others),
        ) => {
            let others: Option<Vec<String>> = others.split(", ").map(sent).collect();
            format!("Rule::{name}([{}])", others?.join(", "))
        }
        ("decimal", Some(places)) => match places.split_once(", ") {
            Some((min, max)) => format!("Rule::decimal_between({min}, {max})"),
            None => format!("Rule::decimal({places})"),
        },
        (_, Some(arguments)) => format!("Rule::{name}({arguments})"),
    };

    Some(call + &message)
}

/// What PHP's `$post->user_id ??= ..` means in a hook, for a task's text, or nothing when the
/// code has no `??=`. It sets the column only when it is still empty, so a value the client sent
/// wins.
pub(super) fn null_coalescing_note(code: &str) -> String {
    let mut columns: Vec<&str> = code
        .split("??=")
        .filter_map(|before| before.trim_end().rsplit_once("->").map(|(_, column)| column))
        .filter(|column| !column.is_empty() && column.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    columns.dedup();
    let Some(first) = columns.first() else {
        return String::new();
    };
    let rust = field(first);

    format!(
        " PHP's `??=` on {} sets the column only when it is still empty: when the client sent a value, PHP keeps \
         it. Do the same in `creating`: return early when the input holds the column, with `if let \
         Sometimes::Present(_) = input.{rust} {{ return Ok(create); }}` (or `if input.{rust}.is_some()` when the \
         input's field is an `Option`), then set it. When the input has no such field, the client can't send it, so \
         set it every time.",
        columns
            .iter()
            .map(|column| format!("`{column}`"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// Whether a view over HTTP lists the field at `index`. A repository without views lists every
/// field in every view.
fn in_http_view(repository: &Repository, index: usize) -> bool {
    let views = ["index", "show", "store", "update", "store_bulk", "update_bulk"];
    let listed: Vec<&[usize]> = views.iter().filter_map(|view| repository.view(view)).collect();

    listed.is_empty() || listed.iter().any(|view| view.contains(&index))
}

/// The columns of PHP's `$match`, `$search` and `$sort`, each list in its own order, without the
/// ones a custom filter or a relationship serves, which are scopes in Rust.
fn listings<'a>(model: &Model, repository: &'a Repository) -> [(&'static str, Vec<&'a str>); 3] {
    let default_sort = format!("{}.{}", model.table, model.key.name);
    let explicit_match = repository
        .statics("match")
        .is_some_and(|m| m.as_object().is_some_and(|m| !m.is_empty()));
    let simple = |filters: &'a [Filter]| -> Vec<&'a str> {
        filters
            .iter()
            .filter(|filter| filter.relation.is_none() && filter.using.is_none() && !is_custom_class(filter))
            .map(Filter::column)
            .filter(|column| !column.is_empty() && *column != default_sort)
            .collect()
    };

    [
        (
            "$match",
            if explicit_match {
                simple(&repository.matches)
            } else {
                Vec::new()
            },
        ),
        ("$search", simple(&repository.searchables)),
        ("$sort", simple(&repository.sorts)),
    ]
}

/// The order of `columns`, the column of each line of `fields()` (`None` for a computed field),
/// that keeps the order of each of PHP's `$match`, `$search` and `$sort`. Lines no list orders
/// keep their place as far as they can. `Err` when no order keeps all three, as when `$match`
/// lists `a, b` and `$sort` lists `b, a`.
fn listing_order(model: &Model, repository: &Repository, columns: &[Option<&str>]) -> Result<Vec<usize>, ()> {
    let position = |name: &str| columns.iter().position(|column| *column == Some(name));
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); columns.len()];
    for (_, list) in listings(model, repository) {
        let positions: Vec<usize> = list.into_iter().filter_map(position).collect();
        for pair in positions.windows(2) {
            before[pair[1]].push(pair[0]);
        }
    }

    // Kahn's algorithm, taking the first line whose predecessors are all placed.
    let mut order = Vec::with_capacity(columns.len());
    while order.len() < columns.len() {
        let next = (0..columns.len())
            .find(|line| !order.contains(line) && before[*line].iter().all(|earlier| order.contains(earlier)))
            .ok_or(())?;
        order.push(next);
    }
    Ok(order)
}

/// What keeps Restify from listing a repository's filters in PHP's order: a custom filter or a
/// relationship's before a field in one list, since Rust lists the fields first, or lists that
/// order the same fields both ways.
pub(crate) fn listing_conflicts(model: &Model, repository: &Repository) -> Vec<String> {
    let mut conflicts = Vec::new();
    let default_sort = format!("{}.{}", model.table, model.key.name);
    // Restify doesn't list a search scope, nor a sort by a related column, so neither can be out
    // of order.
    for (name, filters) in [("$match", &repository.matches), ("$sort", &repository.sorts)] {
        let simple: Vec<bool> = filters
            .iter()
            .filter(|filter| filter.column() != default_sort && !filter.column().contains('.'))
            .map(|filter| filter.relation.is_none() && filter.using.is_none() && !is_custom_class(filter))
            .collect();
        if let Some(scope) = simple.iter().position(|simple| !simple)
            && simple[scope..].contains(&true)
        {
            conflicts.push(format!("`{name}` lists a custom filter before a field"));
        }
    }

    let mut columns: Vec<Option<&str>> = Vec::new();
    for (_, list) in listings(model, repository) {
        for column in list {
            if !columns.contains(&Some(column)) {
                columns.push(Some(column));
            }
        }
    }
    if listing_order(model, repository, &columns).is_err() {
        conflicts.push("`$match`, `$search` and `$sort` list the same fields in different orders".to_owned());
    }

    conflicts
}

/// The keys of the fields at these positions, for a task's text.
fn names(fields: &[Column<'_>], positions: &[usize]) -> String {
    positions
        .iter()
        .filter_map(|index| fields.get(*index))
        .map(|column| code(&column.field.key))
        .collect::<Vec<_>>()
        .join(", ")
}
