//! Where a repository is served: PHP's `$prefix`, `$public` and `$middleware`.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use crate::import::Generator;
use crate::import::code::{Uses, chain, doc};
use crate::import::manifest::{Model, Repository};
use crate::import::names::{basename, class, code, ident, literal, repository_stem};
use crate::import::tasks::Kind;

/// PHP's `$prefix` as the Rust `prefix()`: `api/v1` gives `/v1`, because Restify's routes are
/// already in the `api` group. `None` when there is no prefix or it is outside `api`, which
/// `--check` reports.
pub(crate) fn prefix(repository: &Repository) -> Option<String> {
    let prefix = repository.statics("prefix")?.as_str()?.trim_matches('/');
    let rest = prefix.strip_prefix("api/")?.trim_matches('/');

    (!rest.is_empty()).then(|| format!("/{rest}"))
}

impl Generator<'_> {
    /// `const MCP`, for a repository that uses PHP's `HasMcpTools` trait.
    ///
    /// The trait allows the list only, as `McpTools::INDEX` does. Each `mcpAllows*` method the
    /// repository writes turns one more switch on when its body is `return true;`, and the list
    /// off when `mcpAllowsIndex` returns `false`. Any other body leaves its switch off, so the
    /// tool isn't served, and becomes a task.
    pub(crate) fn mcp(&mut self, model: &Model, repository: &Repository, uses: &mut Uses) -> String {
        if !repository.uses_trait("HasMcpTools") {
            return String::new();
        }
        uses.add("restify::McpTools");
        let file = self.model_file(model);
        let repository_name = class(&repository.class);
        let mut on = Vec::new();
        // The list is on unless `mcpAllowsIndex` says otherwise.
        let mut index = true;
        let mut markers = String::new();
        for (switch, method) in [
            ("index", "mcpAllowsIndex"),
            ("show", "mcpAllowsShow"),
            ("store", "mcpAllowsStore"),
            ("update", "mcpAllowsUpdate"),
            ("delete", "mcpAllowsDelete"),
            ("actions", "mcpAllowsActions"),
            ("getters", "mcpAllowsGetters"),
        ] {
            // The manifest lists the methods the repository's own class writes. `overrides` is
            // false for these, because they replace a trait's method, not a parent class's.
            let Some(found) = repository.method(method) else {
                continue;
            };
            // `source` names a span of the manifest's `sources`, which holds the code.
            let body = found
                .source
                .as_deref()
                .and_then(|span| self.manifest.source(span))
                .map(|source| source.code.split_whitespace().collect::<Vec<_>>().join(" "));
            // A manifest from before `trivial` existed has only the code.
            let always = found.always().or_else(|| {
                body.as_deref()
                    .is_some_and(|body| body.contains("{ return true; }"))
                    .then_some(true)
            });
            if switch == "index" {
                index = always == Some(true);
            }
            if always == Some(true) {
                on.push(switch);
            } else if always.is_none() {
                let task = self
                    .tasks
                    .add(
                        Kind::Gate,
                        format!("The MCP switch `{switch}` of `{repository_name}`"),
                        format!(
                            "PHP decides in `{method}()` whether agents may use this tool. `McpTools` holds a fixed \
                             yes or no: set `{switch}: true` if PHP's answer is always yes, and move any per-user \
                             rule into `authorize`, which the tools ask too. It stays off until then."
                        ),
                    )
                    .php(found.source.as_deref())
                    .rust(&file, format!("{repository_name}::MCP"))
                    .guide("`mcp.md`, \"Letting agents use a repository\"");
                let todo = task.marker(4);
                markers.push_str(&todo);
            }
        }
        // `McpTools::INDEX` has the list on: only the other six switches, and the list when it is
        // off, are written.
        on.retain(|switch| *switch != "index");
        let line = match (index, on.len()) {
            (true, 0) => "    const MCP: Option<McpTools> = Some(McpTools::INDEX);".to_owned(),
            (true, 6) => "    const MCP: Option<McpTools> = Some(McpTools::ALL);".to_owned(),
            _ => {
                let mut switches: Vec<String> = Vec::new();
                if !index {
                    switches.push(".index(false)".to_owned());
                }
                switches.extend(on.iter().map(|switch| format!(".{switch}(true)")));
                // `rustfmt` puts a chain longer than `chain_width`, 72 characters here, one call
                // per line.
                let chain = format!("McpTools::INDEX{}", switches.concat());
                if chain.len() <= 72 {
                    format!("    const MCP: Option<McpTools> = Some({chain});")
                } else {
                    let calls: String = switches
                        .iter()
                        .map(|switch| format!("\n            {switch}"))
                        .collect();
                    format!("    const MCP: Option<McpTools> = Some(\n        McpTools::INDEX{calls},\n    );")
                }
            }
        };
        format!(
            "\n{}{markers}{line}\n",
            doc(4, "PHP's `HasMcpTools`: the tools agents may use.")
        )
    }

    /// `prefix()`, `PUBLIC` and `middleware()` of a repository, with a stub for each PHP
    /// middleware.
    pub(crate) fn routing(
        &mut self,
        model: &Model,
        repository: &Repository,
        uses: &mut Uses,
        stubs: &mut String,
    ) -> String {
        let mut out = String::new();

        if let Some(prefix) = prefix(repository) {
            let _ = write!(
                out,
                "\n    fn prefix() -> Option<&'static str> {{\n        Some({})\n    }}\n",
                literal(&prefix)
            );
        }
        if repository.statics("public").and_then(Value::as_bool) == Some(true) {
            out.push_str("\n    const PUBLIC: bool = true;\n");
        }

        let middleware = repository.static_strings("middleware");
        if middleware.is_empty() {
            return out;
        }
        uses.add("laravel::http::MiddlewareGroup");
        uses.add("laravel::http::Next");
        uses.add("laravel::http::Response");
        uses.add("laravel::http::middleware");
        let file = self.model_file(model);
        let mut calls = Vec::new();
        for class in middleware {
            // A class such as `App\Http\Middleware\RefuseLocked`, or an alias such as `throttle:60,1`.
            let name = basename(class).split(':').next().unwrap_or(class).snake();
            let function = ident(&format!("{}_{name}", repository_stem(&repository.class).snake()));
            let task = self
                .tasks
                .add(
                    Kind::Hook,
                    format!(
                        "The middleware {} of `{}`",
                        code(basename(class)),
                        crate::import::names::class(&repository.class)
                    ),
                    format!(
                        "PHP runs the middleware {} before every request to {}. Translate its `handle` method, from \
                         the PHP application, into this function: return `Ok(next.run(request).await)` to let the \
                         request through. The stub answers `501` to every request of the repository until it is done.",
                        code(class),
                        code(&format!("/{}", repository.uri_key))
                    ),
                )
                .rust(&file, function.clone())
                .guide("`repositories.md`, \"Middleware for one repository\", and the framework's `middleware.md`");
            let todo = task.marker(4);
            let _ = write!(
                stubs,
                "{}#[middleware]\nasync fn {function}(_request: Request, _next: Next) -> laravel::Result<Response> {{\n{}    \
                 Err(laravel::abort(501))\n}}\n\n",
                doc(0, &format!("PHP's middleware {}.", code(class))),
                todo
            );
            calls.push(format!(".with({function})"));
        }
        let _ = write!(
            out,
            "\n    fn middleware() -> MiddlewareGroup {{\n{}    }}\n",
            chain(8, "MiddlewareGroup::default()", &calls, "")
        );

        out
    }
}
