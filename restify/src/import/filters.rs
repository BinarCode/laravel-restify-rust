//! A repository's advanced filters, PHP's `filters()`, as `Scope::advanced` with a stub for
//! each filter's query.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use crate::import::Generator;
use crate::import::code::{FN_CALL_WIDTH, MAX_WIDTH, Uses, chain, doc, signature};
use crate::import::manifest::{AdvancedFilter, Model, Repository};
use crate::import::names::{basename, class, code, ident, literal, repository_stem};
use crate::import::repository::{gate_stub, json_literal, json_tokens};
use crate::import::tasks::Kind;

/// The keys of a filter's listing that the `Filter` builder writes itself. Any other key is
/// the filter's own, from PHP's `meta()`.
const LISTED: [&str; 10] = [
    "type",
    "advanced",
    "title",
    "description",
    "placeholder",
    "column",
    "key",
    "rules",
    "options",
    "repository",
];

impl Generator<'_> {
    /// One `Scope::advanced(..)` item of `scopes()` for each advanced filter, with its stubs.
    pub(crate) fn advanced_filters(
        &mut self,
        model: &Model,
        repository: &Repository,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let mut lines = String::new();
        for filter in &repository.filters {
            lines.push_str(&self.advanced_filter(model, repository, filter, uses, stubs));
        }
        lines
    }

    fn advanced_filter(
        &mut self,
        model: &Model,
        repository: &Repository,
        filter: &AdvancedFilter,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let model_name = class(&model.class);
        let repository_name = class(&repository.class);
        let file = self.model_file(model);
        let prefix = ident(&format!(
            "{}_{}",
            repository_stem(&repository.class).snake(),
            filter.key.replace('-', "_").snake()
        ));
        let function = format!("{prefix}_filter");
        uses.add("restify::Filter");
        uses.add("restify::Scope");

        // The constructor names the type the listing shows. PHP's own types beyond these are
        // listed as `value`.
        let kind = filter.text("type").unwrap_or("value");
        let constructor = match kind {
            "boolean" | "select" | "multiselect" | "timestamp" => kind,
            _ => "value",
        };
        let mut calls = Vec::new();
        for (key, call) in [
            ("title", "title"),
            ("description", "description"),
            ("placeholder", "placeholder"),
        ] {
            if let Some(text) = filter.text(key) {
                calls.push(format!(".{call}({})", literal(text)));
            }
        }
        for option in filter
            .listing
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            // PHP lists an option as `{"label": value, "property": text}`; `.option(text, value)` lists the same.
            let text = option.get("property").map_or_else(|| "null".to_owned(), json_literal);
            let value = option.get("label").map_or_else(|| "null".to_owned(), json_literal);
            calls.push(format!(".option({text}, {value})"));
        }
        for (key, value) in filter.listing.iter().filter(|(key, _)| !LISTED.contains(&key.as_str())) {
            calls.push(format!(".meta({}, {})", literal(key), json_literal(value)));
        }

        let rules = filter
            .listing
            .get("rules")
            .filter(|rules| rules.as_object().is_some_and(|rules| !rules.is_empty()));
        let mut todo = format!(
            "Write what PHP's `filter()` does in `{function}`. It gets the query, the item's `value` and the item's \
             other keys, such as an `operator`. `value` is what the client sent, as PHP's `$value` is: for a \
             `boolean` filter an object such as `{{\"overdue\": true}}`, where PHP's `$this->input('overdue')` is \
             `value.get(\"overdue\")`; for a `select` or `timestamp` filter a string. The stub keeps no rows. PHP's \
             code is the class {}{}.",
            code(&filter.class),
            filter
                .file
                .as_deref()
                .map(|file| format!(", in {}", code(file)))
                .unwrap_or_default()
        );
        let source = filter
            .filter
            .as_deref()
            .and_then(|span| self.manifest.source(span))
            .map_or("", |source| source.code.as_str());
        if source.contains("whereDate") {
            todo.push_str(
                " PHP's `whereDate(column, op, day)` is `.date()` on the column, then the comparison, and \
                 `now()->toDateString()` is `laravel::time::today()`.",
            );
        }
        if let Some(rules) = rules {
            uses.add("serde_json::json");
            let rules_function = format!("{prefix}_rules");
            let untranslated = self.filter_rules(&rules_function, filter, rules, uses, stubs);
            calls.push(format!(".rules(json!({}), {rules_function}())", json_tokens(rules, "")));
            if untranslated.is_empty() {
                todo.push_str(&format!(
                    " The import wrote PHP's rules for the value in `{rules_function}`."
                ));
            } else {
                todo.push_str(&format!(
                    " The import wrote PHP's rules for the value in `{rules_function}`, except {}: add a rule of \
                     the framework that checks the same, or a custom rule. Until then those keys have \
                     `Rule::prohibited()`, so an item that sends one is refused: remove it when the rule is written.",
                    untranslated.join(", ")
                ));
            }
        }
        if filter.methods.iter().any(|method| method.name == "options") {
            todo.push_str(
                " The options are what PHP's `options()` returned when the manifest was exported. If PHP reads them \
                 from the database, they may differ now.",
            );
        }
        if filter.listing.get("column").is_some_and(|column| !column.is_null()) {
            todo.push_str(" PHP lists a `column` for this filter, and Restify for Rust lists `null`.");
        }
        if constructor != kind {
            todo.push_str(&format!(
                " PHP lists its type as {}, and Restify for Rust as `value`.",
                code(kind)
            ));
        }
        let task = self
            .tasks
            .add(
                Kind::Query,
                format!("The advanced filter {} of `{repository_name}`", code(&filter.key)),
                todo,
            )
            .php(filter.filter.as_deref())
            .rust(&file, function.clone())
            .guide("`filtering.md`, \"Advanced filters\"");
        let todo = task.marker(4);

        uses.add("laravel::db");
        uses.add("laravel::db::Builder");
        uses.add("serde_json::Map");
        uses.add("serde_json::Value");
        let parameters = [
            format!("query: Builder<{model_name}>"),
            "_value: &Value".to_owned(),
            "_rest: &Map<String, Value>".to_owned(),
        ];
        let signature = signature(
            0,
            &format!("fn {function}"),
            &parameters,
            &format!(" -> Builder<{model_name}> {{"),
        );
        let _ = write!(
            stubs,
            "{}{signature}\n{}    query.filter(db::raw!(\"1 = 0\"))\n}}\n\n",
            doc(
                0,
                &format!(
                    "Applies the advanced filter {}, PHP's {}.",
                    code(&filter.key),
                    code(basename(&filter.class))
                )
            ),
            todo
        );

        if let Some(option) = &filter.can_see {
            let gate = format!("{prefix}_filter_can_see");
            let task = self
                .tasks
                .add(
                    Kind::Gate,
                    format!(
                        "Who sees the advanced filter {} of `{repository_name}`",
                        code(&filter.key)
                    ),
                    "Replace the `Ok(false)` after the marker with what PHP's closure returns. Read the user with \
                     `request.user()`. Until then nobody sees the filter, and an item naming it is ignored.",
                )
                .php(option.source.as_deref())
                .rust(&file, gate.clone())
                .guide("`filtering.md`, \"Advanced filters\"");
            let todo = task.marker(4);
            stubs.push_str(&gate_stub(
                &gate,
                &format!("Whether the request sees the advanced filter {}.", code(&filter.key)),
                "false",
                &todo,
            ));
            calls.push(format!(".can_see({gate})"));
        }

        let head = format!("Filter::{constructor}({}, {function})", literal(&filter.key));
        let inline = format!("{head}{}", calls.concat());
        // `rustfmt` keeps a call on one line when its arguments fit in `fn_call_width`.
        if inline.len() <= FN_CALL_WIDTH && 12 + "Scope::advanced(),".len() + inline.len() <= MAX_WIDTH {
            return format!("            Scope::advanced({inline}),\n");
        }
        format!(
            "            Scope::advanced(\n{}            ),\n",
            chain(16, &head, &calls, ",")
        )
    }

    /// Writes `fn {name}() -> Rules`, the framework's form of the rules PHP's filter lists, such as
    /// `{"featured": ["required", "boolean"]}`. Returns the rules it couldn't translate, quoted.
    fn filter_rules(
        &self,
        name: &str,
        filter: &AdvancedFilter,
        rules: &Value,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> Vec<String> {
        let mut untranslated = Vec::new();
        let mut calls = Vec::new();
        for (key, list) in rules.as_object().into_iter().flatten() {
            // PHP writes a key's rules as a list, or as one text such as `required|boolean`. An item
            // that isn't text, such as a rule object, is a rule the import can't read.
            let texts: Vec<Option<&str>> = match list {
                Value::String(text) => text.split('|').map(Some).collect(),
                Value::Array(items) => items.iter().map(Value::as_str).collect(),
                _ => vec![None],
            };
            let mut translated = Vec::new();
            let mut refused = false;
            for text in texts {
                match text.and_then(filter_rule) {
                    Some(rules) => translated.extend(rules),
                    None => {
                        refused = true;
                        let rule = text.map_or_else(|| "a rule object".to_owned(), code);
                        untranslated.push(format!("{rule} on {}", code(key)));
                    }
                }
            }
            if refused {
                translated.push("Rule::prohibited()".to_owned());
            }
            if translated.iter().any(|rule| rule.contains("php::")) {
                uses.add("crate::models::php");
            }
            if translated.iter().any(|rule| rule.starts_with("Rule::")) {
                uses.add("laravel::validation::Rule");
            }
            calls.push(format!(".field({}, [{}])", literal(key), translated.join(", ")));
        }
        uses.add("laravel::validation::Rules");

        let _ = write!(
            stubs,
            "{}fn {name}() -> Rules {{\n{}}}\n\n",
            doc(
                0,
                &format!(
                    "The rules PHP's {} checks the value with, before it filters.",
                    code(basename(&filter.class))
                )
            ),
            chain(4, "Rules::new()", &calls, "")
        );

        untranslated
    }
}

/// One rule of an advanced filter as the framework's `Rule`s, such as `Rule::required()`: none for
/// `sometimes` and `nullable`, which change nothing here. Laravel's `boolean` is
/// `Rule::custom(php::Boolean)`, from the generated `php` module. `None` for a rule that needs a
/// person: one the framework has no rule for, such as `integer`, or one the import doesn't
/// translate.
fn filter_rule(text: &str) -> Option<Vec<String>> {
    let rule = match text {
        "boolean" | "bool" => "Rule::custom(php::Boolean)".to_owned(),
        // The value is JSON, so these types are rules here. The framework's `date` takes
        // `2026-01-31`, the form Laravel writes a date in. PHP's also takes other forms
        // `strtotime` reads, such as `2026-01-31 10:00`: Rust refuses those.
        "string" => "Rule::string()".to_owned(),
        "date" => "Rule::date()".to_owned(),
        "sometimes" | "nullable" => return Some(Vec::new()),
        _ => {
            let rule = [crate::import::manifest::Rule::Text(text.to_owned())];
            let translated = crate::import::rules::translate(&rule, crate::import::columns::Base::Text, |_| None);
            match translated.rules.as_slice() {
                [rule] if translated.untranslated.is_empty() => crate::import::repository::rule_call(rule)?,
                _ => return None,
            }
        }
    };

    Some(vec![rule])
}
