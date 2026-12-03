//! A repository's policy and its `authorize` method: who may do what, with a stub for each
//! PHP policy method the import can't translate.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use crate::import::Generator;
use crate::import::code::{Uses, comment, doc, signature};
use crate::import::manifest::{Model, RelatedEntry, Repository};
use crate::import::names::{class, code, function, ident, literal};
use crate::import::tasks::Kind;

/// PHP's policy methods that answer one of Restify's questions, with the Rust `Action` and whether
/// the question has a model.
const POLICY: [(&str, &str, bool); 8] = [
    ("allowRestify", "AllowRestify", false),
    ("show", "Show", true),
    ("store", "Store", false),
    ("storeBulk", "StoreBulk", false),
    ("update", "Update", true),
    ("updateBulk", "UpdateBulk", true),
    ("delete", "Delete", true),
    ("deleteBulk", "DeleteBulk", true),
];

impl Generator<'_> {
    /// The policy of a model, with a stub for each method.
    pub(crate) fn policy(&mut self, model: &Model, repository: &Repository, uses: &mut Uses) -> Option<String> {
        let policy = repository.policy.as_ref()?;
        let user = self.manifest.user_model()?;
        let user_name = class(&user.class);
        let model_name = class(&model.class);
        let name = class(&policy.class);
        let file = self.model_file(model);
        let parameter = if model.class == user.class {
            "other".to_owned()
        } else {
            model_name.snake()
        };

        uses.add("laravel::auth::policy");
        if user.class != model.class {
            uses.add(&format!("crate::models::{user_name}"));
        }

        let mut out = doc(
            0,
            &format!(
                "The PHP policy {}. A method with a task refuses until the task is done.",
                code(&policy.class)
            ),
        );
        let _ = write!(out, "pub struct {name};\n\n#[policy]\nimpl {name} {{\n");

        let mut first = true;
        for method in &policy.methods {
            let with_model = POLICY
                .iter()
                .find(|(php, _, _)| *php == method.name)
                .is_none_or(|(_, _, with_model)| *with_model);
            let rust = function(&method.name);
            let member = self.pivot_member(model, repository, method);
            let relation = relation_action(repository, &method.name).map(|(action, entry)| {
                let asked = code(&format!("Action::{action}({})", literal(&entry.key)));
                match &member {
                    Some((_, related)) if action == "Sync" => format!(
                        ". `authorize` asks it for {asked}, with every `{related}` the sync keeps as the last \
                         argument, as PHP passes them"
                    ),
                    Some((_, related)) => format!(
                        ". `authorize` asks it for {asked} once for each `{related}` sent, which is the last \
                         argument, as in PHP"
                    ),
                    None => format!(". `authorize` asks it for {asked}"),
                }
            });
            // A PHP method that only returns `true` or `false` is translated as it is. Any other
            // refuses until its task is done.
            let body = if let Some(answer) = method.always() {
                let comment = comment(
                    8,
                    &format!(
                        "PHP's {} always answers `{answer}`{}.",
                        code(&method.name),
                        method
                            .source
                            .as_deref()
                            .map(|span| format!(" ({})", code(span)))
                            .unwrap_or_default()
                    ),
                );
                format!("{comment}        {answer}\n")
            } else {
                let task = self
                    .tasks
                    .add(
                        Kind::Policy,
                        format!("`{name}::{rust}`"),
                        format!(
                            "Translate the PHP method into this one. Return `true` where PHP returns `true`. If it \
                             reads another model, such as `$task->project`, make the method `async` and return \
                             `laravel::Result<bool>`, and keep the order of PHP's `||` so no query runs that PHP \
                             didn't run. A PHP method that takes `?User` lets guests in; here a guest is refused \
                             before the method runs{}.",
                            if let Some(relation) = &relation {
                                relation.as_str()
                            } else if POLICY.iter().any(|(php, _, _)| *php == method.name) {
                                ""
                            } else {
                                ". Restify doesn't ask this method itself: find the PHP code that calls it, such as \
                                 `$user->can('..')` in a closure, and call it from the Rust translation of that code"
                            }
                        ),
                    )
                    .php(method.source.as_deref())
                    .rust(&file, format!("{name}::{rust}"))
                    .guide("`authorization.md`, \"Using policies\" and \"A policy that reads the database\"");
                format!("{}        false\n", task.marker(8))
            };

            if !first {
                out.push('\n');
            }
            first = false;
            let arguments = match (&member, with_model) {
                (Some((argument, related)), _) => {
                    if *related != model_name && *related != user_name {
                        uses.add(&format!("crate::models::{related}"));
                    }
                    format!("_user: &{user_name}, _{parameter}: &{model_name}, {argument}")
                }
                (None, true) => format!("_user: &{user_name}, _{parameter}: &{model_name}"),
                (None, false) => format!("_user: &{user_name}"),
            };
            let parameters: Vec<String> = arguments.split(", ").map(str::to_owned).collect();
            let _ = writeln!(
                out,
                "{}",
                signature(4, &format!("pub fn {rust}"), &parameters, " -> bool {")
            );
            out.push_str(&body);
            out.push_str("    }\n");
        }
        out.push_str("}\n");

        Some(out)
    }

    /// The last argument of a policy method such as `attachUsers(User $user, Team $team, User
    /// $member)`: the related model, or all of them for a sync, as PHP passes it. The argument as
    /// the Rust method takes it, such as `_member: &User`, and the related model's name. `None`
    /// for a method without it.
    fn pivot_member(
        &self,
        model: &Model,
        repository: &Repository,
        method: &crate::import::manifest::Method,
    ) -> Option<(String, String)> {
        let (action, entry) = relation_action(repository, &method.name)?;
        if method.parameters != Some(3) {
            return None;
        }
        let relation = model.relation(entry.relation.as_deref().unwrap_or(&entry.key))?;
        let related = class(&self.manifest.model(&relation.related)?.class);
        // `_user` is taken by the user who asks, and the model's own name by the model.
        let user = self.manifest.user_model().map(|user| class(&user.class));
        let name = if Some(&related) == user.as_ref() || related == class(&model.class) {
            "member".to_owned()
        } else {
            related.snake()
        };
        let argument = if action == "Sync" {
            format!("_{}: &[{related}]", name.plural())
        } else {
            format!("_{name}: &{related}")
        };

        Some((argument, related))
    }

    /// `fn authorize()`: each PHP policy method the policy has answers its question; every other
    /// question is refused, as PHP refuses a method the policy doesn't have.
    pub(super) fn authorize(&mut self, model: &Model, repository: &Repository, uses: &mut Uses) -> String {
        let model_name = class(&model.class);
        let model_var = ident(&model_name.snake());
        let repository_name = class(&repository.class);
        let Some(policy) = repository
            .policy
            .as_ref()
            .filter(|_| self.manifest.user_model().is_some())
        else {
            return "\n    // PHP refuses every request to a repository whose model has no policy, and so does the\n    // default `authorize`.\n"
                .to_owned();
        };
        let policy_name = class(&policy.class);
        let file = self.model_file(model);
        uses.add("restify::Action");

        let mut arms = String::new();
        // The markers of the questions that stay refused until a task decides them.
        let mut refused = String::new();
        let mut uses_model = false;
        for (php, action, with_model) in POLICY {
            if policy.method(php).is_none() {
                continue;
            }
            let method = function(php);
            if with_model {
                uses_model = true;
                let _ = writeln!(
                    arms,
                    "            (Action::{action}, Some({model_var})) => request.authorize({policy_name}::{method}, {model_var}).await,"
                );
            } else {
                let _ = writeln!(
                    arms,
                    "            (Action::{action}, _) => request.authorize({policy_name}::{method}, ()).await,"
                );
            }
            if php == "allowRestify" {
                // PHP lists every row the user may use the repository for, then hides the rows `show`
                // refuses, which Restify asks itself.
                let _ = writeln!(arms, "            (Action::Index, _) => Ok(()),");
            }
        }

        // PHP's `attachUsers`, `detachUsers` and `syncUsers` answer `Action::Attach("users")` and
        // the others. A relationship whose field has its own attach closures stays refused, so
        // the closures' task decides.
        for method in &policy.methods {
            let Some((action, entry)) = relation_action(repository, &method.name) else {
                continue;
            };
            let closures: Vec<&str> = [
                "can_attach",
                "can_detach",
                "can_sync",
                "attach_callback",
                "detach_callback",
            ]
            .into_iter()
            .filter(|name| {
                entry
                    .field
                    .as_ref()
                    .is_some_and(|field| field.callbacks.contains_key(*name))
            })
            .collect();
            let asked = code(&format!("Action::{action}({})", literal(&entry.key)));
            if !closures.is_empty() {
                let source = entry
                    .field
                    .as_ref()
                    .and_then(|field| field.callbacks.get(closures[0]))
                    .and_then(|o| o.source.clone());
                let task = self
                    .tasks
                    .add(
                        Kind::Gate,
                        format!(
                            "{} in `{repository_name}`",
                            code(&format!("{action}({})", literal(&entry.key)))
                        ),
                        format!(
                            "PHP asks the policy method {} and the field's closures ({}). Restify asks only \
                             `authorize`, so the request is refused for now. Add an arm for {asked} that says yes when \
                             both PHP checks do. `restify::relating` gives the related models.",
                            code(&method.name),
                            closures
                                .iter()
                                .map(|name| format!("`{name}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    )
                    .php(source.as_deref())
                    .rust(&file, format!("{repository_name}::authorize"))
                    .guide("`relationships.md`, \"Who may attach, detach and sync\"");
                let todo = task.marker(12);
                refused.push_str(&todo);
                continue;
            }
            uses_model = true;
            let pattern = format!("(Action::{action}({}), Some({model_var}))", literal(&entry.key));
            let policy_method = format!("{policy_name}::{}", function(&method.name));
            match self.pivot_member(model, repository, method) {
                // The policy method takes the related model too, as PHP's does: the one being
                // attached or detached, or all of them for a sync.
                Some((_, related)) if action == "Sync" => {
                    let all = ident(&related.snake().plural());
                    let _ = writeln!(
                        arms,
                        "            {pattern} => {{\n                let {all} = restify::relating::<{related}>(request);\n                request.authorize({policy_method}, ({model_var}, {all})).await\n            }}"
                    );
                }
                Some((_, related)) => {
                    let one = ident(&related.snake());
                    let _ = writeln!(
                        arms,
                        "            {pattern} => match restify::relating::<{related}>(request) {{\n                [{one}] => request.authorize({policy_method}, ({model_var}, {one})).await,\n                _ => Err(laravel::abort(403)),\n            }},"
                    );
                }
                None => {
                    let _ = writeln!(
                        arms,
                        "            {pattern} => request.authorize({policy_method}, {model_var}).await,"
                    );
                }
            }
        }
        let parameter = if uses_model {
            model_var.clone()
        } else {
            format!("_{model_var}")
        };

        // A public repository's list, show and getters have no guard, so `request.authorize`
        // can't ask the policy about a guest there.
        let mut guests = String::new();
        if repository.statics("public").and_then(Value::as_bool) == Some(true) {
            let task = self
                .tasks
                .add(
                    Kind::Policy,
                    format!("Guests of the public repository `{repository_name}`"),
                    format!(
                        "{} is public: guests reach its list, show and getters. Restify refuses a guest before the \
                         policy is asked. Read the methods of {} that take `?User`: for each question they let guests \
                         through, answer `Ok(())` for a guest instead of the refusal.",
                        code(&format!("/{}", repository.uri_key)),
                        code(&policy.class)
                    ),
                )
                .rust(&file, format!("{repository_name}::authorize"))
                .guide("`repositories.md`, \"Public repositories\"");
            let todo = task.marker(8);
            guests = format!(
                "{}        if !request.authenticated().await? {{\n            return Err(laravel::abort(403));\n        }}\n",
                todo
            );
        }

        let mut out = String::new();
        let _ = write!(
            out,
            "\n    async fn authorize(action: Action, request: &Request, {parameter}: Option<&{model_name}>) -> laravel::Result<()> {{\n{guests}        match (action, {parameter}) {{\n{arms}{refused}            _ => Err(laravel::abort(403)),\n        }}\n    }}\n"
        );
        // A long signature goes on several lines, as `rustfmt` puts it.
        let one_line = format!(
            "    async fn authorize(action: Action, request: &Request, {parameter}: Option<&{model_name}>) -> laravel::Result<()> {{"
        );
        let parameters = [
            "action: Action".to_owned(),
            "request: &Request".to_owned(),
            format!("{parameter}: Option<&{model_name}>"),
        ];
        out.replace(
            &one_line,
            &signature(4, "async fn authorize", &parameters, " -> laravel::Result<()> {"),
        )
    }
}

/// A gate's stub: an `async fn(&Request) -> laravel::Result<bool>` that answers `refuse` until
/// its task is done. A guest gets `refuse` too, because login and register have no guard and
/// `request.user()` fails there.
pub(crate) fn gate_stub(function: &str, about: &str, refuse: &str, todo: &str) -> String {
    format!(
        "{}async fn {function}(request: &Request) -> laravel::Result<bool> {{\n    // Login and register have no \
         guard, so `request.user()` fails there. A guest gets the refusal.\n    if !request.authenticated().await? \
         {{\n        return Ok({refuse});\n    }}\n{}    Ok({refuse})\n}}\n\n",
        doc(0, about),
        todo
    )
}

/// The `Action` and the relationship a PHP policy method such as `attachUsers` answers for:
/// `Attach` and the related entry `users`. `None` for any other method.
fn relation_action<'a>(repository: &'a Repository, method: &str) -> Option<(&'static str, &'a RelatedEntry)> {
    let (action, relation) = [("attach", "Attach"), ("detach", "Detach"), ("sync", "Sync")]
        .into_iter()
        .find_map(|(prefix, action)| Some((action, method.strip_prefix(prefix)?)))?;
    let entry = repository.related.iter().find(|entry| entry.key.studly() == relation)?;

    Some((action, entry))
}
