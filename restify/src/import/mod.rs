//! `restify:import`: turns the manifest of a PHP Restify application into the Restify code of
//! this application.
//!
//! The PHP command `php artisan restify:export` writes the manifest. This module reads it and
//! writes Rust source files: models, repositories, policies, actions, the service provider, a
//! parity test and `MIGRATION.md`, the list of what a person or an agent still has to translate.
//!
//! The code is written as plain strings, already formatted as `rustfmt` would format it. Code
//! generators such as `quote` and `prettyplease` drop comments, and the generated files depend on
//! comments: each stub carries a `// TODO(restify-import #n)` marker that `MIGRATION.md` points to.

mod actions;
mod check;
mod code;
mod columns;
mod filters;
mod manifest;
mod migrations;
mod model;
mod names;
mod output;
mod provider;
mod repository;
mod routing;
mod rules;
mod search;
mod tasks;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use laravel::Application;
use laravel::console::{Console, command};
use laravel::str::Str;

use crate::import::code::Uses;
use crate::import::manifest::{Manifest, Model};
use crate::import::model::{JoinRow, Morph};
use crate::import::names::{class, code, ident, literal, module};
use crate::import::tasks::{Kind, Tasks};

const PHP_MODULE: &str = include_str!("templates/php.rs");
const PARITY_TEST: &str = include_str!("templates/parity.rs");
/// The part of the parity test that replays the MCP cassettes, when the application serves MCP.
const PARITY_MCP: &str = include_str!("templates/parity_mcp.rs");
/// The parity test, from the application's directory.
pub(crate) const PARITY_FILE: &str = "tests/restify_parity.rs";

/// Generate this application's Restify code from a PHP application's `restify-manifest.json`.
///
/// Writes models, repositories, policies, actions, the service provider, the parity test
/// `tests/restify_parity.rs` and `MIGRATION.md`, which lists what is left to translate by hand.
/// When a file already there differs from what it would write, because you changed it or because
/// the manifest changed, nothing is written unless you pass `--force`.
/// `laravel new`'s starter `User` model and `src/models/mod.rs` are replaced.
#[command("restify:import")]
pub async fn import(
    /// The manifest that `php artisan restify:export` wrote.
    manifest: PathBuf,
    /// The application's directory. Defaults to the directory the application runs in.
    #[arg(long)]
    path: Option<PathBuf>,
    /// Also write migrations that create the PHP application's tables, for a new, empty database.
    /// Leave it off when the application reads a copy of the PHP application's database.
    #[arg(long)]
    migrations: bool,
    /// Overwrite the files that differ from what the import writes.
    #[arg(long)]
    force: bool,
    /// Only list what the PHP application uses that Restify for Rust doesn't serve yet.
    #[arg(long)]
    check: bool,
    console: &mut Console,
    app: &Application,
) -> laravel::Result<u8> {
    let base = path.unwrap_or_else(|| app.config().app.base_path.clone());
    let json = std::fs::read_to_string(&manifest).map_err(|error| {
        laravel::Error::msg(format!(
            "Can't read the manifest `{}`: {error}. Write it in the PHP application with `php artisan \
             restify:export`, then pass its path.",
            manifest.display()
        ))
    })?;
    let manifest = Manifest::from_json(&json)?;
    let unsupported = check::unsupported(&manifest);

    if check {
        report_unsupported(console, &unsupported);
        return Ok(0);
    }

    // Plan the files and the edits to `src/lib.rs` and `src/app.rs` first: when one can't be
    // made, nothing is written. The providers to register are known once the files are.
    let mut generator = Generator::new(&manifest)?;
    let files = generator.files(&base, migrations, &unsupported);
    let edits = wiring(&base, &generator.providers())?;

    // Decide every file before writing any, so the import never leaves half an application.
    let mut writes = Vec::new();
    let mut changed = Vec::new();
    for (path, contents) in &files {
        match std::fs::read_to_string(base.join(path)) {
            Ok(existing) if existing == *contents => console.verbose(format!("Unchanged `{path}`.")),
            Ok(existing) if !force && !is_starter(path, &existing) => changed.push(format!("`{path}`")),
            _ => writes.push((path, contents)),
        }
    }
    if !changed.is_empty() {
        console.error(format!(
            "Nothing was written. These files differ from what the import writes: {}. They hold your changes, or \
             the output of an import from an older manifest. Commit your work, run the import again with `--force` \
             to overwrite them, then bring your changes back from `git diff`.",
            changed.join(", ")
        ));
        return Ok(1);
    }

    // Every file is written, or none: a failure halfway puts back what was there.
    let all: Vec<(&str, &str)> = writes
        .iter()
        .map(|(path, contents)| (path.as_str(), contents.as_str()))
        .chain(edits.iter().map(|edit| (edit.file, edit.contents.as_str())))
        .collect();
    output::write_all(&base, &all)?;
    for (path, _) in &writes {
        console.success(format!("Wrote `{path}`."));
    }
    for edit in &edits {
        console.success(format!("{} in `{}`.", edit.change, edit.file));
    }

    report_unsupported(console, &unsupported);
    console.note(
        "Next steps",
        format!(
            "{} tasks are left, each listed in `MIGRATION.md` and marked `// TODO(restify-import #n)` in the code. \
             Run `cargo build`, then `cargo test --test restify_parity` to see which recorded answers already match.",
            generator.tasks.list.len()
        ),
    );

    Ok(0)
}

/// The files `laravel new` writes that the import replaces: the starter `User` model, and the
/// module that declares it. The import's `User` comes from PHP's `users` table and keeps
/// `UserFactory`, which the starter seeder calls.
const STARTER_FILES: [&str; 2] = ["src/models/mod.rs", "src/models/user.rs"];

/// Whether `existing` is the starter file `laravel new` wrote at `path`, which the import replaces
/// without `--force`. Every file the import writes starts with a line that names it, so a starter
/// file is one without that line.
fn is_starter(path: &str, existing: &str) -> bool {
    STARTER_FILES.contains(&path) && !existing.lines().next().is_some_and(|line| line.contains(GENERATED))
}

/// What the first line of every Rust file the import writes says, and what tells a file the
/// import wrote from one written by hand.
pub(crate) const GENERATED: &str = "generated by `restify:import`";

fn report_unsupported(console: &mut Console, unsupported: &[check::Unsupported]) {
    if unsupported.is_empty() {
        console.info("The PHP application uses nothing that Restify for Rust can't serve.");
        return;
    }
    console.warn(format!(
        "The PHP application uses {} things Restify for Rust doesn't serve the same way yet:",
        unsupported.len()
    ));
    console.table(
        ["What", "Where", "Why"],
        unsupported
            .iter()
            .map(|item| [item.what.clone(), item.where_.clone(), item.why.clone()]),
    );
}

/// One edit the import makes to a file of the application that `laravel new` wrote.
struct Edit {
    file: &'static str,
    contents: String,
    change: &'static str,
}

/// The edits that wire the generated provider in: its module in `src/lib.rs`, and its providers
/// in `src/app.rs`, such as `restify` for `crate::restify_provider::restify()`. An edit already
/// made is left out. Fails, before anything is written, when a file isn't laid out as `laravel
/// new` leaves it, saying what to add by hand.
fn wiring(base: &Path, providers: &[&str]) -> laravel::Result<Vec<Edit>> {
    let read = |file: &str| {
        std::fs::read_to_string(base.join(file)).map_err(|error| {
            laravel::Error::msg(format!(
                "Can't read `{file}` in `{}`: {error}. Run the import in the folder of a Laravel for Rust \
                 application made by `laravel new`, or pass its folder with `--path`.",
                base.display()
            ))
        })
    };
    let mut edits = Vec::new();

    let lib = read("src/lib.rs")?;
    if !lib.contains("mod restify_provider;") {
        let contents = with_module(&lib, "restify_provider").ok_or_else(|| {
            laravel::Error::msg(
                "`src/lib.rs` declares no modules, so the import doesn't know where to add its own. Add \
                 `pub mod restify_provider;` next to `pub mod models;`, then run the import again.",
            )
        })?;
        edits.push(Edit {
            file: "src/lib.rs",
            contents,
            change: "Declared `restify_provider`",
        });
    }

    // The guide registers a bare `Restify::new()` before the first import, so that the
    // application has Restify's commands. The generated providers take its place.
    let app: String = read("src/app.rs")?
        .split_inclusive('\n')
        .filter(|line| line.trim() != BARE_PROVIDER)
        .collect();
    let missing: Vec<&str> = providers
        .iter()
        .copied()
        .filter(|provider| !app.contains(&provider_call(provider)))
        .collect();
    if !missing.is_empty() {
        let contents = with_providers(&app, &missing).ok_or_else(|| {
            laravel::Error::msg(format!(
                "`src/app.rs` has no `Application::configure()`, so the import can't register Restify. Add \
                 `.with_providers(|providers| {{ {} }})` to the application's builder, then run the import again.",
                providers
                    .iter()
                    .map(|provider| provider_call(provider))
                    .collect::<Vec<_>>()
                    .join(" ")
            ))
        })?;
        edits.push(Edit {
            file: "src/app.rs",
            contents,
            change: "Registered the Restify providers",
        });
    }

    Ok(edits)
}

/// The line that registers one of the generated providers, such as
/// `providers.add(crate::restify_provider::restify());`.
fn provider_call(provider: &str) -> String {
    format!("providers.add(crate::restify_provider::{provider}());")
}

/// `src/app.rs` with the generated providers `missing` registered: inside its
/// `.with_providers(..)` closure, or in a new one right after `Application::configure()`, as the
/// framework's `packages.md` shows. Each provider's settings are read in this order, so a provider
/// that changes another's settings comes after it: a missing provider goes after the last one
/// already there. `None` when the file has neither.
fn with_providers(contents: &str, missing: &[&str]) -> Option<String> {
    // The indent of the line `anchor` is on.
    let indent = |at: usize| {
        contents[..at]
            .rsplit('\n')
            .next()
            .map_or(0, |line| line.len() - line.trim_start().len())
    };
    let calls = |pad: &str| {
        let mut lines = String::new();
        for provider in missing {
            let _ = write!(lines, "\n{pad}{}", provider_call(provider));
        }
        lines
    };

    // After the last of the generated providers already registered, if one is.
    if let Some(at) = contents.rfind("providers.add(crate::restify_provider::") {
        let end = at + contents[at..].find('\n').unwrap_or(contents.len() - at);
        let lines = calls(&" ".repeat(indent(at)));
        return Some(format!("{}{lines}{}", &contents[..end], &contents[end..]));
    }
    if let Some(at) = contents.find(PROVIDERS) {
        let end = at + PROVIDERS.len();
        let lines = calls(&" ".repeat(indent(at) + 4));
        return Some(format!("{}{lines}{}", &contents[..end], &contents[end..]));
    }

    let at = contents.find(CONFIGURE)?;
    let end = at + CONFIGURE.len();
    let pad = " ".repeat(indent(at) + 4);
    let lines = calls(&" ".repeat(indent(at) + 8));
    Some(format!(
        "{}\n{pad}{PROVIDERS}{lines}\n{pad}}}){}",
        &contents[..end],
        &contents[end..]
    ))
}

/// `src/lib.rs` with `pub mod <name>;` added where `rustfmt` keeps it: among the other `mod`
/// lines, in order of name, and above the attributes of the line it goes before. `None` when the
/// file declares no modules.
fn with_module(contents: &str, name: &str) -> Option<String> {
    let mut lines: Vec<&str> = contents.lines().collect();
    let module_name = |line: &str| {
        let line = line.strip_prefix("pub ").unwrap_or(line);
        line.strip_prefix("mod ")?.strip_suffix(';').map(str::to_owned)
    };
    let declaration = format!("pub mod {name};");
    let modules: Vec<usize> = (0..lines.len())
        .filter(|index| module_name(lines[*index]).is_some())
        .collect();

    let mut at = modules
        .iter()
        .find(|index| module_name(lines[**index]).is_some_and(|other| other.as_str() > name))
        .copied()
        .or_else(|| modules.last().map(|last| last + 1))?;
    // `#[path = ".."]` belongs to the line below it.
    while at > 0 && lines[at - 1].starts_with("#[") {
        at -= 1;
    }
    lines.insert(at, &declaration);

    Some(lines.join("\n") + "\n")
}

/// The line `migrating-from-php.md` has an application add to `src/app.rs` before the first
/// import, so that `restify:import` and `restify:install` run.
const BARE_PROVIDER: &str = "providers.add(restify::Restify::new());";

/// The opening of the closure that registers an application's service providers in `src/app.rs`.
const PROVIDERS: &str = ".with_providers(|providers| {";

/// The start of the application's builder in `src/app.rs`, which `laravel new` always writes.
const CONFIGURE: &str = "Application::configure()";

/// Writes the files of one import, and collects their tasks.
pub(crate) struct Generator<'a> {
    pub manifest: &'a Manifest,
    pub tasks: Tasks,
    pub join_rows: Vec<JoinRow>,
    pub morphs: Vec<Morph>,
    /// The decimals of the `decimal:n` casts, each a `php::decimals_n` function.
    pub decimals: BTreeSet<u32>,
    /// Whether the application's `Cargo.toml` turns Restify's `mcp` feature on. Without it, no
    /// MCP code is written, since it wouldn't compile.
    pub mcp_feature: bool,
}

impl<'a> Generator<'a> {
    /// A generator for the manifest, once its names are checked: `names::check` refuses a
    /// manifest whose names give no Rust name, or the same one twice.
    fn new(manifest: &'a Manifest) -> laravel::Result<Self> {
        let models: Vec<&Model> = manifest.models.iter().filter(|model| model.is_app_model()).collect();
        let join_rows = model::join_rows(&models);
        let morphs = model::morphs(&models, manifest);
        let derived: Vec<(String, String)> = join_rows
            .iter()
            .map(|row| (row.name.clone(), format!("the pivot table {}", code(&row.table))))
            .chain(morphs.iter().map(|morph| {
                (
                    morph.name.clone(),
                    format!("the polymorphic relationship {}", code(&morph.relation)),
                )
            }))
            .collect();
        names::check(manifest, &derived)?;
        provider::check(manifest)?;

        Ok(Self {
            manifest,
            tasks: Tasks::default(),
            join_rows,
            morphs,
            decimals: BTreeSet::new(),
            mcp_feature: true,
        })
    }

    /// The file of a model, from the application's directory.
    pub(crate) fn model_file(&self, model: &Model) -> String {
        format!("src/models/{}.rs", module(&model.class))
    }

    /// Every file, by its path from the application's directory.
    fn files(&mut self, base: &Path, migrations: bool, unsupported: &[check::Unsupported]) -> Vec<(String, String)> {
        let mut files = Vec::new();
        let models: Vec<&Model> = self
            .manifest
            .models
            .iter()
            .filter(|model| model.is_app_model())
            .collect();

        self.setup_tasks(base);

        let mut modules = Vec::new();
        for model in &models {
            files.push((self.model_file(model), self.model_file_contents(model)));
            modules.push(module(&model.class));
            if let Some(contents) = self.actions_file(model) {
                files.push((self.actions_path(model), contents));
                modules.push(format!("{}_actions", module(&model.class)));
            }
        }
        files.push(("src/models/php.rs".to_owned(), self.php_module()));
        files.push(("src/models/mod.rs".to_owned(), models_module(&modules)));
        files.push((provider::FILE.to_owned(), self.provider()));
        files.push((PARITY_FILE.to_owned(), self.parity_test(base)));

        let mut migration_count = 0;
        if migrations {
            for (path, contents) in migrations::files(self.manifest, base) {
                files.push((path, contents));
                migration_count += 1;
            }
        }

        let counts = self.counts(&models, migration_count);
        files.push((
            "MIGRATION.md".to_owned(),
            tasks::document(self.manifest, &self.tasks, unsupported, &counts),
        ));

        files
    }

    /// The tasks every import starts with: what the import can't do to the application itself.
    fn setup_tasks(&mut self, base: &Path) {
        let cargo = std::fs::read_to_string(base.join("Cargo.toml")).unwrap_or_default();
        self.mcp_feature = provider::has_mcp_feature(&cargo);
        let missing: Vec<&str> = ["laravel-restify", "serde_json"]
            .into_iter()
            .filter(|dependency| !cargo.contains(dependency))
            .collect();
        if !missing.is_empty() {
            self.tasks
                .add(
                    Kind::Setup,
                    "Add the dependencies",
                    format!(
                        "The application's `Cargo.toml` lacks {}. Add `laravel-restify` with the `sanctum` feature to \
                         `[dependencies]` and with `testing` too to `[dev-dependencies]`, and `serde` and `serde_json` \
                         to both, as the guide shows.",
                        missing
                            .iter()
                            .map(|name| format!("`{name}`"))
                            .collect::<Vec<_>>()
                            .join(" and ")
                    ),
                )
                // `Cargo.toml` isn't generated, so the marker is in the provider, which needs it.
                .rust(provider::FILE, "restify")
                .guide("`migrating-from-php.md`, \"Create the Rust application\"");
        }
        self.driver_task(&cargo);
        self.sqlite_wal_task(base);
        self.provider_tasks();
        self.cassette_tasks(base);
    }

    /// A task when the application's `Cargo.toml` doesn't turn on the framework's driver for the
    /// PHP application's database, such as `database-mysql` for MySQL and MariaDB.
    fn driver_task(&mut self, cargo: &str) {
        let driver = self.manifest.app.database.driver.as_str();
        let (feature, scheme) = match driver {
            "mysql" => ("database-mysql", "mysql://user:password@127.0.0.1/database"),
            "mariadb" => ("database-mysql", "mariadb://user:password@127.0.0.1/database"),
            "pgsql" => ("database-postgres", "postgres://user:password@127.0.0.1/database"),
            "sqlite" => ("database-sqlite", "sqlite://database/database.sqlite"),
            _ => return,
        };
        // An empty `Cargo.toml` is a folder that isn't an application yet: the dependencies task
        // already says what to add.
        if cargo.is_empty() || cargo.contains(feature) {
            return;
        }
        self.tasks
            .add(
                Kind::Setup,
                "Turn on the database driver",
                format!(
                    "The PHP application uses `{driver}`, and the `laravel-rust` line of `Cargo.toml` lacks the \
                     `{feature}` feature. Add it, and point `DATABASE_URL` in `.env` at the database, such as \
                     `{scheme}`.{}",
                    if driver == "mariadb" {
                        " Use the `mariadb://` scheme for MariaDB, so the framework writes MariaDB's SQL."
                    } else {
                        ""
                    }
                ),
            )
            .rust(provider::FILE, "restify")
            .guide("`migrating-from-php.md`, \"Create the Rust application\"");
    }

    /// A task to turn on SQLite's write-ahead log, for a PHP application on SQLite, until `.env`
    /// sets it in `DATABASE_URL`. It is the URL's setting, which the framework applies to every
    /// connection, because a provider's setting would be replaced by the application's own
    /// `src/config/database.rs`.
    fn sqlite_wal_task(&mut self, base: &Path) {
        if self.manifest.app.database.driver != "sqlite" {
            return;
        }
        let env = std::fs::read_to_string(base.join(".env")).unwrap_or_default();
        if env.contains("journal_mode=wal") {
            return;
        }
        self.tasks
            .add(
                Kind::Setup,
                "Turn on SQLite's write-ahead log",
                "Add `journal_mode=wal` to `DATABASE_URL` in `.env`, such as \
                 `sqlite://database/database.sqlite?mode=rwc&journal_mode=wal`, and in every environment that runs \
                 the application. Creating records was about three times faster with it in the benchmark. It \
                 switches the database file itself, so the PHP application uses the log too, and backups must \
                 change. The owner decides: tell them what the guide's section says, and leave it off until they \
                 answer.",
            )
            .rust(provider::FILE, "restify")
            .guide("`sanctum.md`, \"Many token requests on SQLite\"");
    }

    /// A task for each cassette that PHP recorded with settings of its own, such as another user
    /// model: its test must set the application up the same way.
    fn cassette_tasks(&mut self, base: &Path) {
        for name in cassette_names(base) {
            let file = base.join(format!("restify-oracle/cassettes/{name}.json"));
            let cassette: serde_json::Value = std::fs::read_to_string(file)
                .ok()
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default();
            let Some(config) = cassette["config"].as_object().filter(|config| !config.is_empty()) else {
                continue;
            };
            let settings: Vec<String> = config
                .iter()
                .map(|(key, value)| format!("`{key}` = `{value}`"))
                .collect();
            self.tasks
                .add(
                    Kind::Other,
                    format!("The settings of the cassette `{name}`"),
                    format!(
                        "PHP recorded this cassette with these settings changed: {}. Give its test an application \
                         set up the same way, with `configure().with_config(..)` or another provider, as the \
                         `mcp_app` function does for the MCP cassettes. If the application never runs that way, \
                         delete the cassette and its line.",
                        settings.join(", ")
                    ),
                )
                .rust(PARITY_FILE, cassette_item(&name))
                .guide("`migrating-from-php.md`, \"Record what PHP answers\"");
        }
    }

    /// A model's file: its struct, its policy, and its repositories with their inputs.
    fn model_file_contents(&mut self, model: &Model) -> String {
        let mut uses = Uses::default();
        let mut body = String::new();

        body.push_str(&self.model(model, &mut uses));
        body.push_str(&self.user_factory(model, &mut uses));

        let repositories: Vec<_> = self.manifest.repositories_of(model).collect();
        if let Some(repository) = repositories.iter().find(|repository| repository.policy.is_some())
            && let Some(policy) = self.policy(model, repository, &mut uses)
        {
            body.push('\n');
            body.push_str(&policy);
        }
        for repository in repositories {
            body.push('\n');
            body.push_str(&self.repository(model, repository, &mut uses));
        }
        // Model hooks of a model no repository serves still run in PHP.
        let hooks = model.method("booted").or_else(|| model.method("boot"));
        if self.manifest.repositories_of(model).next().is_none()
            && let Some(method) = hooks
        {
            let file = self.model_file(model);
            let task = self
                .tasks
                .add(
                    Kind::Hook,
                    format!("The model hooks of `{}`", class(&model.class)),
                    "PHP runs this code around every write of the model. Write it as the model's own hooks.",
                )
                .php(method.source.as_deref())
                .rust(&file, class(&model.class))
                .guide("the framework's `models.md`, \"Hooks\"");
            // The marker goes above the model, whose hooks these are.
            let marker = task.marker(0);
            body = body.replacen("#[model]\n", &format!("{marker}#[model]\n"), 1);
        }

        let body = body.trim_end().to_owned();
        format!(
            "{}\n{}\n{body}\n",
            code::module_doc(&format!(
                "The model `{}`{}, {GENERATED}.",
                class(&model.class),
                if self.manifest.repositories_of(model).next().is_some() {
                    " and its Restify repository"
                } else {
                    ""
                }
            )),
            uses.render()
        )
    }

    /// `src/models/php.rs`, with a `decimals_n` function for each `decimal:n` cast.
    fn php_module(&self) -> String {
        let mut out = PHP_MODULE.to_owned();
        for count in &self.decimals {
            let _ = write!(
                out,
                "\n/// Writes a number, or an optional one, as a string with {count} decimals, as a `decimal:{count}` \
                 cast does.\npub fn decimals_{count}<T: AsDecimals, S: Serializer>(value: &T, serializer: S) -> \
                 Result<S::Ok, S::Error> {{\n    value.with_decimals({count}).serialize(serializer)\n}}\n"
            );
        }
        out
    }

    /// `tests/restify_parity.rs`, with one test for each cassette in `restify-oracle/cassettes`.
    fn parity_test(&self, base: &Path) -> String {
        let names = cassette_names(base);

        let mut cassettes = String::new();
        if names.is_empty() {
            cassettes.push_str(
                "\n// No cassettes were in `restify-oracle/cassettes` when `restify:import` ran. Add a line for each:\n\
                 // cassette!(posts_index, \"posts-index\");\n",
            );
        } else {
            cassettes.push('\n');
            let mut mcp_lines = String::new();
            for name in &names {
                // A cassette's file name, such as `posts-index`, as a test name: `posts_index`.
                let snake = name.replace(['-', '.', ' '], "_").snake();
                let mut ident = ident(&snake);
                if ident != snake || names::field(&ident) != ident {
                    ident = format!("cassette_{}", ident.trim_matches('_'));
                }
                let mcp_paths = self.mcp_paths(base, name);
                if mcp_paths.is_empty() {
                    let _ = writeln!(
                        cassettes,
                        "{}cassette!({ident}, {});",
                        self.tasks.markers_at(PARITY_FILE, &cassette_item(name), 0),
                        literal(name)
                    );
                }
                for path in mcp_paths {
                    mcp_lines.push_str(&self.mcp_cassette(&ident, name, &path));
                }
            }
            if !mcp_lines.is_empty() {
                let _ = write!(
                    cassettes,
                    "\n{}{mcp_lines}",
                    self.tasks.markers_at(PARITY_FILE, "mcp_cassette!", 0)
                );
            }
        }

        let tokens = match self.manifest.user_model() {
            Some(user) if self.manifest.uses_sanctum() => format!(
                "\n    let tokens = restify::testing::sanctum_tokens::<app::models::{}>(&cassette).await?;\n    let \
                 cassette = cassette.with_tokens(&tokens)?;\n",
                class(&user.class)
            ),
            _ => String::new(),
        };

        // Without a cassette nothing calls the helpers, which would warn until the first `cassette!` line.
        let allow = if names.is_empty() {
            "\n// Remove this line once a `cassette!` line below replays a recording.\n#![allow(dead_code, unused_macros)]\n"
        } else {
            ""
        };
        // Each replay fakes the disks of the file fields, so it never writes to the application's
        // own storage.
        let disks = self.manifest.file_disks();
        let (fake_disks, fake_call) = if disks.is_empty() {
            (String::new(), "")
        } else {
            let disks: Vec<String> = disks.iter().map(|disk| literal(disk)).collect();
            (
                format!(
                    "/// Puts the disks the file fields save to in temporary folders, which are removed when the test\n\
                     /// ends, so a replay never writes to the application's own storage.\n\
                     fn fake_disks() -> laravel::Result<Vec<laravel::storage::FakeDisk>> {{\n    \
                     [{}].into_iter().map(laravel::storage::fake).collect()\n}}\n\n",
                    disks.join(", ")
                ),
                "    let _disks = fake_disks()?;\n",
            )
        };

        // Each template is filled once, so a value from the manifest is never read as a placeholder.
        let mut template = PARITY_TEST.to_owned();
        let mut mcp = String::new();
        if cassettes.contains("mcp_cassette!(") {
            let served = provider::served_mcp(self.manifest).map_or_else(|| "/mcp/restify".to_owned(), |s| s.path());
            mcp = code::fill(
                PARITY_MCP,
                &[("served_at", &literal(&served)), ("fake_call", fake_call)],
            );
            template = template.replace(
                "use restify::testing::{Cassette, Divergence, replay, seed};\n",
                "use restify::testing::{Cassette, Divergence, replay, seed};\nuse restify::{McpMode, RestifyConfig};\n",
            );
        }
        code::fill(
            &template,
            &[
                ("allow", allow),
                ("tokens", &tokens),
                ("cassettes", &cassettes),
                ("mcp", &mcp),
                ("fake_disks", &fake_disks),
                ("fake_call", fake_call),
            ],
        )
    }

    /// The paths of PHP's MCP servers that a cassette's steps were sent to, in the order they first
    /// appear, when every step went to one of them. Empty for a cassette of HTTP requests, which
    /// `cassette!` replays whole, and when the application doesn't serve MCP.
    fn mcp_paths(&self, base: &Path, name: &str) -> Vec<String> {
        if !self.mcp_feature {
            return Vec::new();
        }
        let servers: Vec<String> = self
            .manifest
            .app
            .mcp_servers
            .web
            .iter()
            .map(manifest::McpServer::path)
            .collect();
        let file = base.join(format!("restify-oracle/cassettes/{name}.json"));
        let cassette: serde_json::Value = std::fs::read_to_string(file)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        let paths: Vec<&str> = cassette["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|step| step["request"]["path"].as_str())
            .collect();
        if paths.is_empty() || !paths.iter().all(|path| servers.iter().any(|server| server == path)) {
            return Vec::new();
        }

        let mut distinct: Vec<String> = Vec::new();
        for path in paths {
            if !distinct.iter().any(|seen| seen == path) {
                distinct.push(path.to_owned());
            }
        }
        distinct
    }

    /// One `mcp_cassette!` line: the steps of the cassette `name` sent to PHP's server at `path`,
    /// replayed against the application in PHP's configured mode.
    fn mcp_cassette(&self, name_ident: &str, name: &str, path: &str) -> String {
        let (mode, read_only) = self.mcp_mode();
        let arguments = [
            ident(&format!(
                "{name_ident}_at_{}",
                path.trim_start_matches('/').replace(['/', '-', '.'], "_").snake()
            )),
            literal(name),
            literal(path),
            format!("McpMode::{mode}"),
            read_only.to_string(),
        ];
        code::call(0, "mcp_cassette!", &arguments, ";")
    }

    /// The "What was generated" part of `MIGRATION.md`.
    fn counts(&self, models: &[&Model], migrations: usize) -> String {
        let repositories = &self.manifest.repositories;
        let fields: usize = repositories.iter().map(|repository| repository.fields.len()).sum();
        let customs: usize = repositories
            .iter()
            .map(|repository| repository.actions.len() + repository.getters.len())
            .sum();
        let policies = repositories
            .iter()
            .filter(|repository| repository.policy.is_some())
            .count();

        let mut out = format!(
            "- {} models, {} repositories with {fields} fields, {customs} actions and getters, {policies} policies.\n",
            models.len(),
            repositories.len()
        );
        if migrations > 0 {
            let _ = writeln!(out, "- {migrations} migrations, one per table.");
        }
        let _ = writeln!(
            out,
            "- The service provider `src/restify_provider.rs`, and the parity test `tests/restify_parity.rs`."
        );
        let _ = writeln!(
            out,
            "- {} tasks, each a stub that compiles and refuses until it is done.",
            self.tasks.list.len()
        );
        out
    }
}

/// `src/models/mod.rs`: each model's module, with its public items at `crate::models::..`.
fn models_module(modules: &[String]) -> String {
    let mut out = format!(
        "//! The models and their Restify repositories, {GENERATED}. Each module's public\n\
         //! items are here, as `crate::models::Post`.\n\n",
    );
    let mut sorted = modules.to_vec();
    sorted.sort();
    // `rustfmt` sorts `mod` lines by name, whether or not they are `pub`.
    let mut declarations: Vec<(&str, String)> = sorted
        .iter()
        .map(|module| (module.as_str(), format!("mod {module};")))
        .collect();
    declarations.push(("php", "pub mod php;".to_owned()));
    declarations.sort();
    for (_, line) in &declarations {
        let _ = writeln!(out, "{line}");
    }
    out.push('\n');
    for module in &sorted {
        let _ = writeln!(out, "pub use {module}::*;");
    }
    out
}

/// The names of the cassettes in `restify-oracle/cassettes`, sorted.
fn cassette_names(base: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(base.join("restify-oracle/cassettes"))
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|file| file.strip_suffix(".json").map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// The item of the parity test that replays the cassette `name`, as a task names it.
fn cassette_item(name: &str) -> String {
    format!("cassette!(.., {})", literal(name))
}
