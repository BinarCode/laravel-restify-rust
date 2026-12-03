//! A repository's actions and getters, as `CustomAction` types with stubs for what they do.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use crate::import::code::{Uses, doc, module_doc, signature};
use crate::import::columns::Base;
use crate::import::manifest::{Custom, Model, Repository, Rule};
use crate::import::names::{basename, class, code, field, literal, module};
use crate::import::rules;
use crate::import::tasks::Kind;
use crate::import::{GENERATED, Generator};

impl Generator<'_> {
    /// `fn actions()` and `fn getters()` of a repository.
    pub(crate) fn customs(&self, model: &Model, repository: &Repository, uses: &mut Uses) -> String {
        let model_name = class(&model.class);
        let mut out = String::new();

        for (method, list) in [("actions", &repository.actions), ("getters", &repository.getters)] {
            if list.is_empty() {
                continue;
            }
            uses.add("restify::Custom");
            let mut items = String::new();
            for custom in list {
                let name = class(&custom.class);
                uses.add(&format!("crate::models::{name}"));
                let _ = writeln!(items, "            Custom::{}::<{name}>(),", place(custom));
            }
            let _ = write!(
                out,
                "\n    fn {method}() -> Vec<Custom<{model_name}>> {{\n{}    }}\n",
                crate::import::code::vec_body(&items)
            );
        }

        out
    }

    /// The file of a model's actions and getters, or `None` when its repositories have none.
    pub(crate) fn actions_file(&mut self, model: &Model) -> Option<String> {
        let repositories: Vec<_> = self.manifest.repositories_of(model).collect();
        let customs: Vec<(&Custom, bool)> = repositories
            .iter()
            .flat_map(|repository| {
                let actions = repository.actions.iter().map(|custom| (custom, true));
                actions.chain(repository.getters.iter().map(|custom| (custom, false)))
            })
            .collect();
        if customs.is_empty() {
            return None;
        }

        let mut uses = Uses::default();
        let mut body = String::new();
        let mut seen = Vec::new();
        for (custom, action) in customs {
            if seen.contains(&custom.class) {
                continue;
            }
            seen.push(custom.class.clone());
            body.push('\n');
            body.push_str(&self.custom(model, custom, action, &mut uses));
        }

        Some(format!(
            "{}\n{}{body}",
            module_doc(&format!(
                "The actions and getters of the `{}` repositories, {GENERATED}.",
                module(&model.class)
            )),
            uses.render()
        ))
    }

    /// One action or getter.
    fn custom(&mut self, model: &Model, custom: &Custom, action: bool, uses: &mut Uses) -> String {
        let model_name = class(&model.class);
        let model_var = crate::import::names::ident(&model_name.snake());
        let name = class(&custom.class);
        let file = self.actions_path(model);
        let on_one = place(custom) == "show";
        let what = if action { "action" } else { "getter" };

        uses.add("laravel::prelude::*");
        uses.add("restify::CustomAction");
        uses.add("restify::Reply");
        uses.add(&format!("crate::models::{model_name}"));
        let target = if on_one {
            model_name.to_owned()
        } else {
            uses.add("laravel::db::Builder");
            format!("Builder<{model_name}>")
        };

        let mut out = String::new();
        let input = self.custom_input(model, custom, uses);
        let input_name = input.as_ref().map_or_else(
            || {
                uses.add("restify::NoInput");
                "NoInput".to_owned()
            },
            |(name, _)| name.clone(),
        );
        if let Some((_, code)) = &input {
            out.push_str(code);
            out.push('\n');
        }

        out.push_str(&doc(
            0,
            &format!(
                "The PHP {what} {}{}.{}",
                code(&custom.class),
                custom
                    .file
                    .as_deref()
                    .map(|file| format!(" ({})", code(file)))
                    .unwrap_or_default(),
                match (place(custom), action) {
                    ("index_and_show", false) => format!(
                        " It runs on the list and on one record. On the list, `handle` gets the repository's query. \
                         On one record, that query holds only that record, not every `{model_name}`."
                    ),
                    _ => String::new(),
                }
            ),
        ));
        let _ = write!(
            out,
            "pub struct {name};\n\nimpl CustomAction<{model_name}> for {name} {{\n"
        );
        let _ = writeln!(out, "    const NAME: &'static str = {};", literal(&custom.name));
        if custom.destructive {
            out.push_str("    const DESTRUCTIVE: bool = true;\n");
        }
        let _ = writeln!(out, "    type Target = {target};");
        let _ = writeln!(out, "    type Input = {input_name};");

        if custom.uri_key != custom.name.slug() {
            let _ = write!(
                out,
                "\n    fn uri_key() -> String {{\n        {}.to_owned()\n    }}\n",
                literal(&custom.uri_key)
            );
        }

        if let Some(option) = &custom.can_see {
            let task = self
                .tasks
                .add(
                    Kind::Action,
                    format!("Who sees the {what} {}", code(&custom.uri_key)),
                    format!(
                        "Return what PHP's `canSee` closure returns. The stub returns `false`, so nobody sees or runs the \
                         {what}."
                    ),
                )
                .php(option.source.as_deref())
                .rust(&file, format!("{name}::can_see"))
                .guide("`actions.md`, \"Who may see and run one\"");
            let todo = task.marker(8);
            let _ = write!(
                out,
                "\n    async fn can_see(_request: &Request) -> laravel::Result<bool> {{\n{}        Ok(false)\n    }}\n",
                todo
            );
        }

        let can_run = custom
            .can_run
            .as_ref()
            .and_then(|option| option.source.clone())
            .or_else(|| {
                custom
                    .methods
                    .iter()
                    .find(|method| method.name == "authorizedToRun" || method.name == "canRun")
                    .and_then(|method| method.source.clone())
            });
        let parameter = format!("_{model_var}");
        let run_signature = signature(
            4,
            "async fn can_run",
            &[
                "_request: &Request".to_owned(),
                format!("{parameter}: Option<&{model_name}>"),
            ],
            " -> laravel::Result<bool> {",
        );
        match can_run {
            Some(source) => {
                let task = self
                    .tasks
                    .add(
                        Kind::Action,
                        format!("Who may run the {what} {}", code(&custom.uri_key)),
                        format!(
                            "Return what PHP's `canRun` returns. The model is each one the {what} runs on, or `None` \
                             for a standalone one. The stub returns `false`, so nobody runs it."
                        ),
                    )
                    .php(Some(&source))
                    .rust(&file, format!("{name}::can_run"))
                    .guide("`actions.md`, \"Who may see and run one\"");
                let todo = task.marker(8);
                let _ = write!(out, "\n{run_signature}\n{todo}        Ok(false)\n    }}\n");
            }
            // PHP lets anyone run an action without `canRun`.
            None => {
                let _ = write!(out, "\n{run_signature}\n        Ok(true)\n    }}\n");
            }
        }

        let task = self
            .tasks
            .add(
                Kind::Action,
                format!("What the {what} {} does", code(&custom.uri_key)),
                format!(
                    "Translate PHP's `handle`. {} Answer with `Reply`: PHP's `ok()` is `Reply::ok()`, `ok($message)` is \
                     `Reply::message(..)`, `data($value)` is `Reply::data(..)` and `response()->json($body)` is \
                     `Reply::json(..)`. The stub answers `501`.{}{}",
                    match (place(custom), action) {
                        ("show", _) => format!("It gets the `{model_name}` in the URL."),
                        ("index", false) | ("standalone", _) => "It gets the repository's query.".to_owned(),
                        ("index_and_show", false) => "On the list it gets the repository's query. On one \
                                                      record, it gets that query narrowed to that one record."
                            .to_owned(),
                        _ => format!("It gets the query of the `{model_name}`s it runs on."),
                    },
                    self.own_query_note(model, custom.handle.as_deref(), place(custom), action),
                    if custom.excluded_middleware.is_empty() {
                        String::new()
                    } else {
                        " PHP runs it without some of the repository's middleware (`excluded_middleware`); Restify \
                         can't yet."
                            .to_owned()
                    }
                ),
            )
            .php(custom.handle.as_deref())
            .rust(&file, format!("{name}::handle"))
            .guide("`actions.md`, \"What a handler answers\"");
        let todo = task.marker(8);
        let target_var = if on_one {
            format!("_{model_var}")
        } else {
            format!("_{}", model_var.plural())
        };
        let handle = signature(
            4,
            "async fn handle",
            &[
                format!("_input: {input_name}"),
                "_request: &Request".to_owned(),
                format!("{target_var}: {target}"),
            ],
            " -> laravel::Result<Reply> {",
        );
        let _ = write!(out, "\n{handle}\n{todo}        Err(laravel::abort(501))\n    }}\n}}\n");

        out
    }

    /// The input struct of an action whose `rules()` has rules, named after the action.
    fn custom_input(&mut self, model: &Model, custom: &Custom, uses: &mut Uses) -> Option<(String, String)> {
        let rules = custom.rules.as_object().filter(|rules| !rules.is_empty())?;
        let name = input_name(&custom.class);
        let file = self.actions_path(model);
        let guests = !self.manifest.requires_login();

        uses.add("restify::Schema");
        let mut out = doc(0, &format!("What a client sends to run {}.", code(&custom.uri_key)));
        let _ = write!(
            out,
            "#[laravel::input]\n#[validate({})]\n#[derive(Schema)]\npub struct {name} {{\n",
            if guests { "anyone" } else { "authenticated" }
        );

        for (attribute, list, nested) in input_fields(rules) {
            let base = base_of(&list);
            let mut translated = rules::translate(&list, base, |_| None);
            // A dotted key, such as `items.*.id`, checks inside the field: Restify can't yet, so
            // the field refuses any value until a rule of the framework or a custom rule checks it.
            if !nested.is_empty() && translated.untranslated.is_empty() {
                translated.rules.push(rules::REFUSE.to_owned());
            }
            if !translated.untranslated.is_empty() || !nested.is_empty() {
                let item = format!("{name}::{}", field(attribute));
                let mut todo = String::new();
                if !translated.untranslated.is_empty() {
                    todo.push_str(&format!(
                        "Restify doesn't translate {} yet.",
                        translated
                            .untranslated
                            .iter()
                            .map(|rule| code(rule))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if !nested.is_empty() {
                    todo.push_str(&format!(
                        "{}PHP also checks inside the field with {}, which Restify can't yet: check each item with a \
                         custom rule.",
                        if todo.is_empty() { "" } else { " " },
                        nested.iter().map(|key| code(key)).collect::<Vec<_>>().join(", ")
                    ));
                }
                todo.push_str(
                    " Add the framework's rule that checks the same. Until then the field is `prohibited`, so a \
                     request that sends it is refused: remove `prohibited` when the rules are written.",
                );
                let task = self
                    .tasks
                    .add(Kind::Rule, format!("Rules of `{item}`"), todo)
                    .rust(&file, item)
                    .guide("the framework's `validation.md`, \"Available rules\" and \"Custom rules\"");
                let todo = task.marker(4);
                out.push_str(&todo);
            }
            if let Some(import) = base.import() {
                uses.add(import);
            }
            let mut validate = translated.rules.clone();
            if let Some(invalid) = &translated.invalid {
                validate.push(format!("invalid = {}", literal(invalid)));
            }
            if !validate.is_empty() {
                out.push_str(&crate::import::code::attribute(4, "validate", &validate));
            }
            let ty = match (translated.required, translated.nullable) {
                (true, false) => base.rust().to_owned(),
                _ => format!("Option<{}>", base.rust()),
            };
            let _ = writeln!(out, "    pub {}: {ty},", field(attribute));
        }
        out.push_str("}\n");

        Some((name, out))
    }

    /// What to do with a query PHP's `handle` starts itself, such as `Post::query()->count()`, for
    /// the task's text. Nothing when the PHP code starts none.
    fn own_query_note(&self, model: &Model, handle: Option<&str>, place: &str, action: bool) -> String {
        let model_name = basename(&model.class);
        let code = handle
            .and_then(|span| self.manifest.source(span))
            .map_or("", |source| source.code.as_str());
        // PHP's `delete()` on a soft-deleting model sets the column; the framework's removes the row.
        let delete = match &model.soft_deletes {
            Some(soft) if code.contains("delete()") => format!(
                " PHP's `delete()` only sets `{}` on a `{model_name}`. Set the column with `update!` instead of \
                 deleting the row.",
                soft.column
            ),
            _ => String::new(),
        };
        if !code.contains(&format!("{model_name}::query()")) {
            return delete;
        }
        let soft = match &model.soft_deletes {
            Some(soft) => format!(
                " Rust's `{model_name}::query()` keeps soft-deleted rows, which PHP's leaves out: add \
                 `.filter({model_name}::{}.is_null())`.",
                field(&soft.column)
            ),
            None => String::new(),
        };
        match (place, action) {
            // A getter only on the list, and a standalone action or getter, gets the repository's
            // query, which holds the rows PHP's own query reads, unless the repository hides some.
            ("index", false) | ("standalone", _) => format!(
                " PHP starts its own `{model_name}::query()`. Use the query `handle` gets instead, as the guide's \
                 examples do: it is the repository's query, without soft-deleted rows. Call `.clone()` on it to run \
                 more than one query, such as two counts. Start a new `{model_name}::query()` only when PHP's rows \
                 differ from the repository's, as when the repository's `query` hides some rows.{soft}{delete}"
            ),
            // PHP's getter gets no query on one record, so its own query reads every row there too.
            ("index_and_show", false) => format!(
                " PHP starts its own `{model_name}::query()`, which reads every `{model_name}`, on the list and on one \
                 record alike. On one record, the query `handle` gets holds only that record, so counting with it \
                 would answer differently there. Start a new `{model_name}::query()` in Rust too.{soft}{delete}"
            ),
            // An action's query holds only the records it runs on, and one record only that record.
            _ => format!(
                " PHP starts its own `{model_name}::query()`, which reads every `{model_name}`, not only the ones the \
                 {} runs on: start one in Rust too.{soft}{delete}",
                if action { "action" } else { "getter" }
            ),
        }
    }

    pub(crate) fn actions_path(&self, model: &Model) -> String {
        format!("src/models/{}_actions.rs", module(&model.class))
    }
}

/// The name of an action's input struct: `PublishPostsAction` gives `PublishPostsInput`.
pub(crate) fn input_name(action: &str) -> String {
    let name = class(action);
    format!("{}Input", name.trim_end_matches("Action").trim_end_matches("Getter"))
}

/// The fields of an action's input, from the keys of its `rules()`: each with its rules, and the
/// dotted keys, such as `items.*.id`, that check inside it. Laravel reads `items.*.id` as the
/// `id` of each item of `items`, so it is a rule of `items`, not a field of its own.
pub(crate) fn input_fields(rules: &serde_json::Map<String, Value>) -> Vec<(&str, Vec<Rule>, Vec<&str>)> {
    let mut fields: Vec<(&str, Vec<Rule>, Vec<&str>)> = Vec::new();
    for (key, list) in rules {
        let (top, nested) = key
            .split_once('.')
            .map_or((key.as_str(), false), |(top, _)| (top, true));
        let at = fields.iter().position(|(name, ..)| *name == top).unwrap_or_else(|| {
            fields.push((top, Vec::new(), Vec::new()));
            fields.len() - 1
        });
        if nested {
            fields[at].2.push(key);
        } else {
            fields[at].1 = rule_list(list);
        }
    }
    fields
}

/// A key's rules as PHP writes them: a list, or one text such as `required|integer`. An item the
/// import can't read, such as a closure, is kept as a rule object, which becomes a task.
fn rule_list(list: &Value) -> Vec<Rule> {
    let unread = || Rule::Object {
        class: None,
        string: None,
    };
    match list {
        Value::Array(items) => items
            .iter()
            .map(|item| serde_json::from_value(item.clone()).unwrap_or_else(|_| unread()))
            .collect(),
        Value::String(text) => text.split('|').map(|rule| Rule::Text(rule.to_owned())).collect(),
        _ => vec![unread()],
    }
}

/// Where an action or a getter runs: `index`, `show`, `index_and_show` (PHP's default) or
/// `standalone`.
fn place(custom: &Custom) -> &'static str {
    if custom.standalone {
        "standalone"
    } else if custom.show_on_show && !custom.show_on_index {
        "show"
    } else if custom.show_on_show && custom.show_on_index {
        "index_and_show"
    } else {
        "index"
    }
}

/// The type an action's input field has, from its rules.
fn base_of(rules: &[Rule]) -> Base {
    let names: Vec<&str> = rules
        .iter()
        .filter_map(|rule| match rule {
            Rule::Text(text) => Some(text.split(':').next().unwrap_or_default()),
            Rule::Object { .. } => None,
        })
        .collect();

    if names.iter().any(|name| matches!(*name, "integer" | "int")) {
        Base::Integer("i64")
    } else if names.contains(&"numeric") {
        Base::Decimal
    } else if names
        .iter()
        .any(|name| matches!(*name, "boolean" | "bool" | "accepted" | "declined"))
    {
        Base::Boolean
    } else if names.iter().any(|name| matches!(*name, "array" | "list")) {
        Base::Json
    } else {
        Base::Text
    }
}
