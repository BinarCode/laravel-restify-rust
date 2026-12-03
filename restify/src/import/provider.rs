//! `src/restify_provider.rs`: the Sanctum guard, and Restify with every repository, PHP's
//! `viewRestify` gate and the MCP server. Also the setup tasks these need, which come first in
//! `MIGRATION.md`.

use std::fmt::Write as _;

use laravel::str::Str;
use serde_json::Value;

use crate::import::code::{self, Uses, doc};
use crate::import::manifest::{Manifest, McpServer};
use crate::import::names::{basename, class, code as quote, ident, literal};
use crate::import::search;
use crate::import::tasks::Kind;
use crate::import::{GENERATED, Generator};

/// The file this module writes.
pub(crate) const FILE: &str = "src/restify_provider.rs";

/// The middleware that asks PHP's `viewRestify` gate.
const AUTHORIZE_RESTIFY: &str = "Binaryk\\LaravelRestify\\Http\\Middleware\\AuthorizeRestify";

/// Restify for Rust's MCP path, `Restify::mcp`'s default.
const MCP_PATH: &str = "/mcp/restify";

/// The PHP MCP server that Restify for Rust serves: the one at `mcp/restify`, Restify's default
/// path, or else the first. `--check` lists the others.
pub(crate) fn served_mcp(manifest: &Manifest) -> Option<&McpServer> {
    let web = &manifest.app.mcp_servers.web;

    web.iter()
        .find(|server| server.path() == MCP_PATH)
        .or_else(|| web.first())
}

/// Checks the settings the provider reads from the manifest, before anything is written.
pub(crate) fn check(manifest: &Manifest) -> laravel::Result<()> {
    sanctum_expiration(manifest).map(|_| ())
}

/// How long a Sanctum token lasts in PHP, in seconds, from `config('sanctum.expiration')` in
/// minutes. `None` when tokens don't expire: no setting, or `0`, as in Sanctum. A part of a minute
/// is rounded down, so a token never lasts longer than in PHP.
pub(crate) fn sanctum_expiration(manifest: &Manifest) -> laravel::Result<Option<u64>> {
    let Some(value) = manifest
        .app
        .sanctum
        .as_ref()
        .and_then(|sanctum| sanctum.expiration.as_ref())
    else {
        return Ok(None);
    };
    let minutes = match value {
        Value::Null => return Ok(None),
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    // Ten years: a longer lifetime is a mistake, and larger numbers don't fit the framework's.
    const MOST: f64 = 10.0 * 365.0 * 24.0 * 60.0;
    match minutes {
        Some(0.0) => Ok(None),
        // At least one second: zero would mean no limit at all.
        Some(minutes) if minutes > 0.0 && minutes <= MOST => Ok(Some(((minutes * 60.0).floor() as u64).max(1))),
        _ => Err(laravel::Error::msg(format!(
            "Nothing was written. The manifest's `app.sanctum.expiration` is {}, which isn't a number of minutes \
             between 0 and ten years. It is Sanctum's token lifetime, `config('sanctum.expiration')`: fix it in the \
             PHP application, then export again.",
            quote(&value.to_string())
        ))),
    }
}

/// Whether `Cargo.toml` turns Restify's `mcp` feature on: with the default features, or by name.
/// A `Cargo.toml` without Restify gets it from the setup task, with the default features.
pub(crate) fn has_mcp_feature(cargo: &str) -> bool {
    match cargo
        .lines()
        .find(|line| line.trim_start().starts_with("laravel-restify"))
    {
        Some(line) => !line.contains("default-features = false") || line.contains("\"mcp\""),
        None => true,
    }
}

/// What PHP's `viewRestify` gate is, when `AuthorizeRestify` asks it.
enum Gate<'a> {
    /// The package's default gate, or none: PHP lets no user in, outside `local`.
    Default,
    /// The application's own gate, and its own `Restify::auth()` check, if it replaced the
    /// package's. `None` for a manifest older than the `view_restify` key.
    Written {
        gate: Option<&'a str>,
        check: Option<&'a str>,
    },
}

/// A span of the application's own code. Code in `vendor/` is the package's: its default gate and
/// its default check.
fn own(span: &Option<String>) -> Option<&str> {
    span.as_deref().filter(|span| !span.starts_with("vendor/"))
}

impl<'a> Generator<'a> {
    /// The providers `src/app.rs` registers, by the name of their function in the provider's file,
    /// in the order their settings are read.
    pub(crate) fn providers(&self) -> Vec<&'static str> {
        let mut providers = Vec::new();
        if self.manifest.user_model().is_some() {
            providers.push("sanctum");
        }
        providers.push("restify");
        // It changes the settings of both, so it comes after them.
        if !self.php_settings().is_empty() {
            providers.push("php_settings");
        }
        providers
    }

    /// The settings of the PHP application whose default differs in Rust, each as the variable
    /// Rust reads, a line of `PhpSettings::config`, and what it says: PHP's MCP mode and
    /// read-only switch, and Sanctum's token lifetime. Without them, the Rust application would
    /// be more open than PHP until each variable is set.
    fn php_settings(&self) -> Vec<(&'static str, String, String)> {
        let mut settings = Vec::new();
        if self.mcp_feature && served_mcp(self.manifest).is_some() {
            let (mode, read_only) = self.mcp_mode();
            if mode != "Wrapper" {
                settings.push((
                    "RESTIFY_MCP_MODE",
                    format!("config.section_mut::<RestifyConfig>().mcp_mode = McpMode::{mode};"),
                    format!("the MCP server's mode is `{}`", mode.to_lowercase()),
                ));
            }
            if read_only {
                settings.push((
                    "RESTIFY_MCP_READ_ONLY",
                    "config.section_mut::<RestifyConfig>().mcp_read_only = true;".to_owned(),
                    "the MCP server is read-only".to_owned(),
                ));
            }
        }
        if self.manifest.user_model().is_some()
            && let Ok(Some(seconds)) = sanctum_expiration(self.manifest)
        {
            let (count, unit) = if seconds % 60 == 0 {
                (seconds / 60, "minutes")
            } else {
                (seconds, "seconds")
            };
            settings.push((
                "SANCTUM_EXPIRATION",
                format!("config.section_mut::<SanctumConfig>().expiration = Some({count}.{unit}().into());"),
                format!("a token stops working {count} {unit} after it was created"),
            ));
        }
        settings
    }

    /// The middleware of `restify.middleware` that the generated provider doesn't run itself,
    /// each with the name of its stub. Each stub answers `501` until its task is done.
    fn unknown_middleware(&self) -> Vec<(&'a str, String)> {
        let mut stubs: Vec<(&str, String)> = Vec::new();
        for middleware in self.manifest.middleware() {
            if crate::import::check::KNOWN_MIDDLEWARE.contains(&middleware) {
                continue;
            }
            let name = ident(&format!("php_{}", basename(middleware).replace(':', "_").snake()));
            let mut function = name.clone();
            let mut count = 1;
            while stubs.iter().any(|(_, used)| *used == function) {
                count += 1;
                function = format!("{name}_{count}");
            }
            stubs.push((middleware, function));
        }
        stubs
    }

    /// The gate `AuthorizeRestify` asks, or `None` when the application doesn't run it.
    fn gate(&self) -> Option<Gate<'a>> {
        let manifest: &'a Manifest = self.manifest;
        if !manifest.middleware().any(|middleware| middleware == AUTHORIZE_RESTIFY) {
            return None;
        }
        let Some(view_restify) = &manifest.app.view_restify else {
            return Some(Gate::Written {
                gate: None,
                check: None,
            });
        };
        let gate = own(&view_restify.source).filter(|_| view_restify.defined);
        let check = own(&view_restify.check);
        if gate.is_none() && check.is_none() {
            return Some(Gate::Default);
        }
        Some(Gate::Written { gate, check })
    }

    /// The tasks of the provider: the gate, the middleware it doesn't know, and the MCP server's
    /// feature and middleware.
    pub(crate) fn provider_tasks(&mut self) {
        for (middleware, function) in self.unknown_middleware() {
            let guard = middleware
                .strip_prefix("auth:")
                .filter(|_| middleware != "auth:sanctum");
            let todo = match guard {
                Some(guard) => format!(
                    "PHP logs every Restify request in with the guard {}, which Restify for Rust has no guard for. \
                     Write a request guard that reads the same credentials (the framework's `authentication.md`), \
                     add `.authenticate(Authenticate::via::<YourGuard>())` to `restify()`, then delete this stub \
                     and its `.middleware(..)` line. Until then every request answers `501`, so the API is never \
                     open without a login.",
                    quote(guard)
                ),
                None => format!(
                    "PHP runs the middleware {} before every Restify request. Translate its `handle` method, from the \
                     PHP application, into this function: return `Ok(next.run(request).await)` to let a request \
                     through. Until then every request answers `501`.",
                    quote(middleware)
                ),
            };
            self.tasks
                .add(
                    if guard.is_some() { Kind::Setup } else { Kind::Hook },
                    format!("The middleware {} of every request", quote(middleware)),
                    todo,
                )
                .rust(FILE, function)
                .guide("the framework's `middleware.md`, and `authentication.md` for a guard");
        }

        if let Some(Gate::Written { gate, check }) = self.gate() {
            let task = self
                .tasks
                .add(
                    Kind::Gate,
                    "The `viewRestify` gate",
                    format!(
                        "PHP's `AuthorizeRestify` middleware asks the `viewRestify` gate before every Restify \
                         request{}, and answers `401` \"Unauthorized to view restify.\" when it says no. Write the \
                         same check in `view_restify`: call `next.run(request).await` for a user it lets in. If PHP's \
                         gate takes `?User`, guests reach it too, on a public repository's routes: call \
                         `request.authenticated()` before `request.user()`, which fails when no guard ran. {}{}",
                        if check.is_none() {
                            ", except in the `local` environment"
                        } else {
                            ""
                        },
                        if check.is_none() {
                            "The stub lets every request through in `local`, as PHP does, and refuses everyone in the \
                             other environments."
                        } else {
                            "The stub refuses everyone."
                        },
                        if gate.is_none() && check.is_none() {
                            " The manifest is older than its `view_restify` key, so it doesn't quote the gate: read \
                             it in the PHP provider's `gate()`, or export again."
                        } else {
                            ""
                        }
                    ),
                )
                .rust(FILE, "view_restify")
                .guide("`authorization.md`, \"Refusing some users everywhere\"");
            task.php(gate);
            if let Some(check) = check {
                self.tasks
                    .add(
                        Kind::Gate,
                        "Restify's check, `Restify::auth()`",
                        "The PHP application replaced the check `AuthorizeRestify` runs, which asks the gate \
                         outside `local`, with its own. Write it in `view_restify` too.",
                    )
                    .php(Some(check))
                    .rust(FILE, "view_restify")
                    .guide("`authorization.md`, \"Refusing some users everywhere\"");
            }
        }

        self.email_tasks();

        let Some(served) = served_mcp(self.manifest) else {
            return;
        };
        if !self.mcp_feature {
            self.tasks
                .add(
                    Kind::Setup,
                    "Turn on Restify's `mcp` feature",
                    format!(
                        "PHP serves an MCP server at `{}`. The application's `Cargo.toml` turns Restify's default \
                         features off and doesn't list `mcp`, so the import wrote no MCP server, and the parity test \
                         doesn't replay the MCP cassettes. Add `mcp` to the features of `laravel-restify`, in \
                         `[dependencies]` and `[dev-dependencies]`. Then, before any other task, run `restify:import` \
                         again with `--force`: it writes the MCP server and its tests.",
                        served.path()
                    ),
                )
                .rust(FILE, "restify")
                .guide("`mcp.md`");
            return;
        }

        // PHP's MCP mode and read-only switch are in `php_settings`, which needs no task.

        // Middleware on a server that the provider doesn't already run.
        let unknown: Vec<String> = self
            .manifest
            .app
            .mcp_servers
            .web
            .iter()
            .flat_map(|server| {
                server
                    .middleware
                    .iter()
                    .filter(|middleware| !crate::import::check::KNOWN_MIDDLEWARE.contains(&middleware.as_str()))
                    .map(move |middleware| format!("{} at {}", quote(basename(middleware)), quote(&server.path())))
            })
            .collect();
        if !unknown.is_empty() {
            self.tasks
                .add(
                    Kind::Other,
                    "The middleware of the MCP servers",
                    format!(
                        "PHP runs middleware on its MCP servers that the import doesn't know: {}. Rust's MCP server \
                         runs Restify's middleware only. If one of them sets the server's mode or makes it read-only, \
                         as Restify's own test application does, give that server's `mcp_cassette!` line below the \
                         same mode and read-only switch. Otherwise write it as framework middleware and add it with \
                         `Restify::middleware`.",
                        unknown.join(", ")
                    ),
                )
                .rust(crate::import::PARITY_FILE, "mcp_cassette!")
                .guide("`mcp.md`, and the framework's `middleware.md`");
        }
    }

    /// The tasks of the emails that password reset and email verification send.
    fn email_tasks(&mut self) {
        let resets = self.manifest.resets_passwords();
        let verifies = self.manifest.verifies_email();
        if !resets && !verifies {
            return;
        }

        let (emails, them) = match (resets, verifies) {
            (true, true) => ("a password reset link and an email verification link", "them"),
            (true, false) => ("a password reset link", "it"),
            _ => ("an email verification link", "it"),
        };
        self.tasks
            .add(
                Kind::Setup,
                "Send the account emails",
                format!(
                    "PHP emails {emails}. Rust sends {them} with the framework's mailer. Set the framework's `MAIL_*` \
                     settings to the ones PHP's `.env` has, and turn on the framework's `minijinja` feature in \
                     `Cargo.toml`: it renders the emails. {}The emails have the framework's wording, not PHP's. To \
                     keep PHP's, write it in `resources/views/vendor/laravel/auth/`.",
                    if resets {
                        "Reset tokens are in PHP's `password_reset_tokens` table: a copy of the PHP database has it, \
                         and `restify:import --migrations` writes it for a new one. "
                    } else {
                        ""
                    }
                ),
            )
            .rust(FILE, "restify")
            .guide("`authentication.md`, \"Changing the emails\"");

        if !verifies {
            return;
        }
        let verify_email = &self.manifest.app.verify_email;
        if let Some(span) = verify_email.to_mail.as_deref() {
            self.tasks
                .add(
                    Kind::Other,
                    "The verification email, `VerifyEmail::toMailUsing`",
                    "PHP writes the verification email with its own callback. Write the same email in \
                     `resources/views/vendor/laravel/auth/verify-email.html`. The view gets the link as `url`.",
                )
                .php(Some(span))
                .rust(FILE, "restify")
                .guide("`authentication.md`, \"Changing the emails\"");
        }
        if let Some(span) = verify_email.create_url.as_deref() {
            self.tasks
                .add(
                    Kind::Other,
                    "The verification link, `VerifyEmail::createUrlUsing`",
                    "PHP builds the verification link with its own callback. Rust always emails the signed link to \
                     `POST /api/verify/{id}/{hash}`. If PHP's link goes to a page of the frontend, have that page \
                     call this endpoint with the link's `expires` and `signature`.",
                )
                .php(Some(span))
                .rust(FILE, "restify")
                .guide("`authentication.md`, \"Verifying emails\"");
        }
    }

    /// PHP's MCP mode, as a variant of `McpMode`, and whether it is read-only. A read-only switch
    /// PHP reads from the environment may be text or a number: anything PHP counts as true is.
    pub(crate) fn mcp_mode(&self) -> (&'static str, bool) {
        let config = &self.manifest.app.config;
        let mode = match config.pointer("/mcp/mode").and_then(Value::as_str) {
            Some("direct") => "Direct",
            _ => "Wrapper",
        };
        let read_only = match config.pointer("/mcp/read_only") {
            Some(Value::Bool(on)) => *on,
            Some(Value::Number(number)) => number.as_f64() != Some(0.0),
            Some(Value::String(text)) => !matches!(text.trim(), "" | "0" | "false"),
            _ => false,
        };

        (mode, read_only)
    }

    /// `src/restify_provider.rs`: the Sanctum guard, Restify with every repository, and the
    /// `viewRestify` middleware.
    pub(crate) fn provider(&self) -> String {
        let mut uses = Uses::default();
        let mut out = String::new();
        let user = self.manifest.user_model();
        let user_repository = user.and_then(|user| self.manifest.repositories_of(user).next());
        uses.add("restify::Restify");

        if let Some(user) = user {
            let name = class(&user.class);
            uses.add("restify::auth::Sanctum");
            uses.add(&format!("crate::models::{name}"));
            let alias = self
                .manifest
                .app
                .morph_map
                .iter()
                .find(|(_, class)| **class == user.class)
                .map(|(alias, _)| alias.clone());
            let types: Vec<String> = alias
                .into_iter()
                .chain([user.class.clone()])
                .map(|t| literal(&t))
                .collect();
            let _ = write!(
                out,
                "\n{}pub fn sanctum() -> Sanctum<{name}> {{\n    Sanctum::<{name}>::new().tokenable_types([{}])\n}}\n",
                doc(
                    0,
                    &format!(
                        "The guard that accepts the PHP application's Sanctum tokens, from `personal_access_tokens`. A \
                         token PHP created names its user {}, so both are accepted, and a new token is written with \
                         the first, as PHP writes it.",
                        types.join(" or ")
                    )
                ),
                types.join(", ")
            );
        }

        let mut calls = Vec::new();
        if let (Some(user), true) = (user, self.manifest.uses_sanctum()) {
            uses.add("laravel::auth::Authenticate");
            calls.push(format!(
                ".authenticate(Authenticate::via::<Sanctum<{}>>())",
                class(&user.class)
            ));
        }
        let gate = self.gate();
        if gate.is_some() {
            calls.push(".middleware(view_restify)".to_owned());
        }
        let unknown = self.unknown_middleware();
        for (_, function) in &unknown {
            calls.push(format!(".middleware({function})"));
        }
        let base = self
            .manifest
            .app
            .config
            .get("base")
            .and_then(|base| base.as_str())
            .unwrap_or("/api/restify");
        if let Some(prefix) = base.strip_prefix("/api").filter(|prefix| *prefix != "/restify") {
            calls.push(format!(".prefix({})", literal(prefix)));
        }
        if self.mcp_feature {
            match served_mcp(self.manifest) {
                None => calls.push(".without_mcp()".to_owned()),
                Some(server) if server.path() != MCP_PATH => {
                    calls.push(format!(".mcp({})", literal(&server.path())));
                }
                Some(_) => {}
            }
        }
        if let Some(repository) = user_repository {
            let name = class(&repository.class);
            if self.manifest.has_route("restify.login") || self.manifest.has_route("restify.register") {
                calls.push(format!(".auth::<{name}>()"));
            }
            if self.manifest.resets_passwords() {
                calls.push(format!(".password_reset::<{name}>()"));
            }
            if self.manifest.verifies_email() {
                calls.push(format!(".email_verification::<{name}>()"));
            }
            calls.push(format!(".profile::<{name}>()"));
        }
        // In the order PHP registered them, which the MCP server lists them in. A repository the
        // order doesn't name, from an older export, comes last.
        let order = &self.manifest.app.repository_order;
        let mut repositories: Vec<_> = self.manifest.repositories.iter().collect();
        repositories.sort_by_key(|repository| {
            order
                .iter()
                .position(|class| *class == repository.class)
                .unwrap_or(order.len())
        });
        for repository in repositories {
            let name = class(&repository.class);
            uses.add(&format!("crate::models::{name}"));
            calls.push(format!(".repository::<{name}>()"));
        }
        for repository in self
            .manifest
            .repositories
            .iter()
            .filter(|r| search::is_globally_searchable(r))
        {
            calls.push(format!(".global_search::<{}>()", class(&repository.class)));
        }

        let _ = write!(
            out,
            "\n/// Restify, serving every repository of the PHP application at the same URLs.\npub fn restify() -> Restify {{\n{}{}}}\n",
            self.tasks.markers_at(FILE, "restify", 4),
            code::chain(4, "Restify::new()", &calls, "")
        );
        if let Some(gate) = gate {
            out.push_str(&self.view_restify(&gate, &mut uses));
        }
        for (middleware, function) in &unknown {
            uses.add("laravel::http::Next");
            uses.add("laravel::http::Response");
            uses.add("laravel::http::middleware");
            uses.add("laravel::prelude::*");
            let _ = write!(
                out,
                "\n{}#[middleware]\npub async fn {function}(_request: Request, _next: Next) -> laravel::Result<Response> {{\n{}    \
                 Err(laravel::abort(501))\n}}\n",
                doc(
                    0,
                    &format!(
                        "PHP's middleware {}, run before every Restify request.",
                        quote(middleware)
                    )
                ),
                self.tasks.markers_at(FILE, function, 4)
            );
        }
        out.push_str(&self.php_settings_provider(&mut uses));

        let user_name = user.map_or_else(|| "User".to_owned(), |user| class(&user.class));
        format!(
            "//! The service providers of Restify, {GENERATED}. Register both in `src/app.rs`:\n\
             //!\n//! ```ignore\n//! providers.add(crate::restify_provider::sanctum());\n\
             //! providers.add(crate::restify_provider::restify());\n//! ```\n//!\n\
             //! `sanctum()` is the guard that reads a request's token and finds its `{user_name}`.\n\n{}{out}",
            uses.render()
        )
    }

    /// `php_settings()`, the provider that gives the settings of [`php_settings`](Self::php_settings)
    /// PHP's values, unless the environment sets them. Nothing when there are none.
    fn php_settings_provider(&self, uses: &mut Uses) -> String {
        let settings = self.php_settings();
        if settings.is_empty() {
            return String::new();
        }
        uses.add("laravel::config::Config");
        uses.add("laravel::config::Env");
        uses.add("laravel::foundation::ServiceProvider");
        let mut lines = String::new();
        for (variable, line, _) in &settings {
            if line.contains("RestifyConfig") {
                uses.add("restify::RestifyConfig");
            }
            if line.contains("McpMode") {
                uses.add("restify::McpMode");
            }
            if line.contains("SanctumConfig") {
                uses.add("restify::auth::SanctumConfig");
                uses.add("laravel::time::ToSpan");
            }
            let _ = write!(
                lines,
                "        if env.get::<String>({}).is_none() {{\n            {line}\n        }}\n",
                literal(variable)
            );
        }
        let what: Vec<&str> = settings.iter().map(|(_, _, what)| what.as_str()).collect();
        format!(
            "\n{}pub fn php_settings() -> PhpSettings {{\n    PhpSettings\n}}\n\n{}pub struct PhpSettings;\n\n\
             impl ServiceProvider for PhpSettings {{\n    fn config(&self, config: &mut Config, env: &Env) {{\n{lines}    }}\n}}\n",
            doc(
                0,
                &format!(
                    "The settings of the PHP application that differ from Restify for Rust's defaults: {}. Register it \
                     after `restify()`, whose settings it changes.",
                    what.join(", ")
                )
            ),
            doc(
                0,
                "Gives each setting PHP's value, unless its variable is set in the environment, which then wins."
            )
        )
    }

    /// The `view_restify` middleware: PHP's `viewRestify` gate, asked before every request.
    fn view_restify(&self, gate: &Gate<'_>, uses: &mut Uses) -> String {
        uses.add("laravel::http::Next");
        uses.add("laravel::http::Response");
        uses.add("laravel::http::middleware");
        uses.add("laravel::prelude::*");
        let refuse = "Err(laravel::abort_with(401, \"Unauthorized to view restify.\"))";
        let local =
            "    if laravel::config().app.env.is_local() {\n        return Ok(next.run(request).await);\n    }\n";

        let (about, body) = match gate {
            Gate::Default => (
                "PHP's `viewRestify` gate is the package's default, which lets no user in. PHP asks it before every \
                 Restify request outside the `local` environment, so outside `local` this refuses everyone, as PHP \
                 does. Decide here who may use the API.",
                format!("{local}    {refuse}\n"),
            ),
            Gate::Written { check: None, .. } => (
                "PHP's `viewRestify` gate, asked before every Restify request outside the `local` environment. It \
                 refuses everyone else until its task is done.",
                format!(
                    "{local}{}    {refuse}\n",
                    self.tasks.markers_at(FILE, "view_restify", 4)
                ),
            ),
            Gate::Written { check: Some(_), .. } => (
                "PHP's `viewRestify` gate and the application's own `Restify::auth()` check, asked before every \
                 Restify request. It refuses everyone until its tasks are done.",
                format!("{}    {refuse}\n", self.tasks.markers_at(FILE, "view_restify", 4)),
            ),
        };
        let (request, next) = match gate {
            Gate::Written { check: Some(_), .. } => ("_request", "_next"),
            _ => ("request", "next"),
        };

        format!(
            "\n{}#[middleware]\npub async fn view_restify({request}: Request, {next}: Next) -> laravel::Result<Response> {{\n{body}}}\n",
            doc(0, about)
        )
    }
}
