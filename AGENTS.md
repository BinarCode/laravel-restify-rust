# Restify for Laravel for Rust

A Rust package that serves JSON:API endpoints and MCP tools from Laravel for Rust models. Most of its users are AI coding agents working in other people's applications, so the documentation and the error messages are part of the product, not an afterthought.

This repository is a Cargo workspace. `CONTRIBUTING.md` says the same rules for people.

## Layout

- `restify/` — the crate. Published as `laravel-restify`, imported as `restify`.
  - `src/repository.rs` — the `Repository` trait: the whole public surface a user implements, under one banner comment per area.
  - `src/field.rs` — `Field`, `View`, `Gate`, `MatchKind` and `Scope`: what a repository's `fields` and `scopes` list.
  - `src/definition.rs` — `Definition<R>`, everything a repository declares, built once for each repository type, and `FieldSet`, the fields one request sees in one view.
  - `src/ops.rs` and `src/ops/` — what a repository does, one file per operation: `index`, `show`, `store`, `update`, `destroy`, plus `profile`, `relations` (nested routes, attach, detach and sync) and `write`, which store and update share. The endpoints and the MCP tools both call them. Put behaviour here. `index` is a fixed pipeline: `authorize`, `query::plan`, `related::plan`, the page, `authorize::rows`, `resource::render`.
  - `src/query.rs` and `src/query/` — the list's parameters: `params`, `search`, `matching`, `sorting`, `pagination`, `advanced` (advanced filters), `group` (`?group_by=`), `listing` (`GET /filters`), `global` (the global search), and `schema`, their JSON Schema. `query::plan` is the entry point.
  - `src/related.rs` and `src/related/` — `Related` and the relationships of one request. `related::plan` is the entry point.
  - `src/resource.rs` — a model as a resource object, and the documents around it. `resource::render` is the one place that turns a model into JSON.
  - `src/authorize.rs` — every question an operation asks `Repository::authorize`.
  - `src/soft_deletes.rs` — the scope and the delete of a soft-deleting repository (`Repository::soft_deletes`).
  - `src/files.rs` — file and image fields: storing an upload, showing it, replacing and deleting it. Built on the framework's `UploadedFile` and `storage`.
  - `src/timestamp.rs` — `EloquentTimestamp`, a timestamp in an input struct, read the way Laravel for PHP reads one.
  - `src/registry.rs` — the `Registry`: every repository the provider registered, which the endpoints, the MCP tools and the OpenAPI document are built from.
  - `src/testing.rs` and `src/testing/` — behind the `testing` feature: `Cassette`, `seed`, `replay` and `replay_mcp`, which replay a recording of Restify for PHP against an application and name every value that differs. The `cassette!` macros are not here: the example's tests and the import's parity test each define their own. `oracle/README.md` describes the recordings.
  - `src/import/` — behind the `import` feature: the `restify:import` command, which writes an application's Restify code from the manifest of a PHP application, and `MIGRATION.md`, one numbered task for each thing that is code in PHP. One file per kind of output; a repository's output is split by part in `repository/` (`fields`, `inputs`, `policy`, `query`, `relations`). `check.rs` is the list of what Restify for Rust can't serve yet.
  - `src/auth/` — behind the `sanctum` feature: the Sanctum guard and token creation (`sanctum.rs`); register, login and logout (`accounts.rs`), which `Restify::auth` serves; forgot and reset password (`passwords.rs`), which `Restify::password_reset` serves; and email verification (`verification.rs`), which `Restify::email_verification` serves.
  - `src/error.rs` — the errors every module answers with.
  - `src/config.rs` — `RestifyConfig`, read from the environment with the defaults of PHP's `config/restify.php`.
  - `src/bulk.rs` — the bulk operations: the single ones in a loop, in one transaction.
  - `src/actions.rs` — actions and getters: the `CustomAction` trait, `Custom`, and running one by name for the endpoints and the tools.
  - `src/endpoints.rs` and `src/endpoints/` — the HTTP handlers, one file per family (`crud`, `actions`, `bulk`, `filters`, `relations`), listed in `endpoints::all`. Thin: read the request, call `ops`. A new family is one file and one line in that list. `profile`, `auth` and `search` aren't per repository, so the provider's `profile`, `auth` and `global_search` methods add them instead.
  - `src/mcp.rs` — the MCP server, served by `rmcp`, the official MCP SDK. Never parse or write JSON-RPC by hand; `rmcp` does the protocol. Behind the `mcp` feature, with the `.mcp(..)` and `.without_mcp()` methods. The tool list is built once, when the application starts.
  - `src/mcp/tools.rs` and `src/mcp/tools/` — the tool definitions, one file per family, listed in `tools::all`. Thin: read the arguments, call `ops`.
  - `src/describe.rs` — the JSON Schema pieces the MCP tools and the OpenAPI document share. A family's own schemas live with the family: the list's in `query/schema.rs`, `related`'s in `related/schema.rs`.
  - `src/schema.rs` — the `Schema` trait behind `#[derive(Schema)]`, and `Property`: how a type is described, written in a response, and read from a filter.
  - `src/provider.rs` — the `Restify` service provider.
  - `src/console.rs` — the `restify:install` and `restify:list` commands.
  - `src/openapi.rs` and `src/openapi/` — the OpenAPI document, its endpoint and the `restify:openapi` command. Built by hand as `serde_json` values from the `Registry`, with one file per family of endpoints, listed in `openapi::operations`. A new family adds its file and one line there. A resource's `attributes` come from the repository's fields. Behind the `openapi` feature, with the `.openapi(..)` methods. The document is built once, the first time it is asked for. `RESEARCH.md` says why no OpenAPI crate is used. `example/tests/openapi.rs` checks the document against the official OpenAPI 3.1 schema, which is kept in `example/tests/openapi-3.1/` with its licence.
  - `src/model.rs` — the only file that calls the framework's `#[doc(hidden)]` functions.
  - `docs/` — the guides. They ship in the crate and are what users' agents read.
  - `skills/` — the skills that `restify:install` writes into an application: `building-apis-with-restify`, and `restify-migrate`, which follows `docs/migrating-from-php.md`.
- `restify-macros/` — `#[derive(Schema)]`.
- `example/` — a real Laravel for Rust application and every test. It is the proof that the guides are true.
- `oracle/` — the recordings of Restify for PHP: `scenarios/` (the requests), `cassettes/` (PHP's answers), `seeds/`, `files/` and `divergences.json`, the differences that are accepted, each with its reason. Recorded by `php/tests/Oracle`. See `oracle/README.md`.
- `php/` — the code of the Composer package `binarcode/laravel-restify-rust-migrate`, which a PHP application installs as a dev dependency: `restify:export` (`src/Export/`) and `restify:record` (`src/Oracle/`). Its `composer.json`, `phpunit.xml.dist` and `pint.json` are at the root, because Packagist reads `composer.json` only there. Its tests record `oracle/cassettes/` from a small blog app, and check the manifest of that app against `tests/Oracle/manifest.snapshot.json`. Run them from the root: `composer install`, `vendor/bin/phpunit`, `vendor/bin/pint --test`. `.gitattributes` keeps everything else out of what Composer downloads. See `php/README.md`.
- `imported/` — what `restify:import` writes for the PHP fixture application, kept in git so a change to the generator shows as a diff. `bin/check-import` regenerates and checks it (`--write`, `--posts`, `--all`, `--manifests`).
- `bench/` — the benchmark: a server with the same endpoints written by hand and served by Restify, `run.sh` that measures both, and `README.md` with the results.
- `site/` — the website, built from the guides by `site/tools/build.py`. See `site/README.md`.
- `.github/` — CI (`workflows/ci.yml`, and `workflows/audit.yml` with `deny.toml`), the issue, discussion and pull request templates, and Dependabot.
- `RESEARCH.md` — why this exists, what the framework offers, and the decisions taken.

## Commands

There is no Rust toolchain on the host. `bin/cargo` runs cargo in Docker.

- Test: `bin/cargo test --workspace`
- Test on PostgreSQL, MySQL or MariaDB: see `README.md`
- With a Rust toolchain on the host, as on CI: `RESTIFY_CARGO=native` makes `bin/cargo` and `bin/check-import` run that cargo instead of Docker. `.github/workflows/ci.yml` runs every check below.
- Test each feature combination. The crate's `mcp` and `openapi` features are on by default, and the example app forwards them. Name the packages with `-p`: with `--workspace`, the `bench` crate would turn the default features back on.
  ```shell
  bin/cargo test -p laravel-restify -p restify-example --no-default-features
  bin/cargo test -p laravel-restify -p restify-example --no-default-features --features mcp
  bin/cargo test -p laravel-restify -p restify-example --no-default-features --features openapi
  ```
  A test of a feature goes behind `#[cfg(feature = "..")]`, and a new module of a feature goes behind it in `lib.rs`. Keep `#[cfg]` at module boundaries: a feature's provider methods are an `impl Restify` block inside its own module.
- The example app turns `sanctum` on, so the tests never build the crate without it. A user's app that depends on the crate by path or git sees its warnings, so build the crate alone in each combination of `sanctum`, `mcp` and `openapi`, as CI's `features` job does: `DOCKER_FLAGS="-e RUSTFLAGS=-Dwarnings" bin/cargo check -p laravel-restify --no-default-features --features "laravel-rust/database-sqlite,mcp,sanctum"`, and so on.
- Benchmark Restify against handlers written by hand: `RESTIFY_TARGET_VOLUME=restify-rust-target-bench bench/run.sh <label>`. It takes about 30 minutes: 20 for the requests and 8 for `weight.sh`, which builds each feature combination from scratch. Don't build anything else while it runs, or the numbers mean nothing. Read `bench/README.md` first; it says what the numbers mean and what they don't.
- Lint and format need two components the image lacks. Run them together:
  `docker run --rm -v "$PWD":/work -w /work -v restify-rust-cargo:/usr/local/cargo/registry -v restify-rust-target:/target -e CARGO_TARGET_DIR=/target rust:1.99-bookworm sh -c 'rustup component add rustfmt clippy >/dev/null 2>&1 && cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings'`
  CI also lints the crate alone, as an application without `sanctum` builds it: `cargo clippy -p laravel-restify --features laravel-rust/database-sqlite --all-targets -- -D warnings`. With the example app, `sanctum` is on and hides code only that feature uses.
- When you finish, free the build cache: `docker volume rm restify-rust-target restify-rust-cargo`

## Rules

- **Read the framework's guides before using a framework API.** Laravel for Rust is new and unlike Laravel for PHP. Its guides are in the `laravel-rust` crate's `docs/` folder (`https://github.com/laravel/rust-framework/tree/0.x/docs`). Never guess.
- **Every change ships with its documentation.** A change to behaviour updates, in the same change: the guide in `restify/docs/`, the skill in `restify/skills/` when a rule changes, `restify/README.md` when the example changes (and its copy in `README.md`: `example/tests/readme.rs` fails until they match), `CHANGELOG.md` under "Unreleased" when a user would notice, and the rustdoc of the item.
- **Every example in a guide must be true.** Take it from `example/`, where it compiles and is tested. If the example app has no such code, add it there first. The crate's README example is compiled as a doctest. The test examples of `testing.md` and `files.md` are run by `example/tests/guide_examples.rs`, which fails when a guide's copy differs.
- **The endpoints and the MCP tools must behave the same.** Put behaviour in `ops/`, never in `endpoints/` or `mcp/`. Test a new rule through both.
- **Closed by default.** A new capability must be something a repository opts into. Nothing a client sends may reach the database unless a repository declared it.
- **Errors teach.** A message says what is wrong and what to do, in words a reader who has never seen this crate understands. Give a trait a user might fail to implement a `#[diagnostic::on_unimplemented]` message, and add the error to `docs/troubleshooting.md`.
- **Keep framework internals in `src/model.rs`.** If you need another `#[doc(hidden)]` function, wrap it there and say why.
- **Match the framework's style.** `rustfmt.toml` is the framework's. Doc comments are full sentences. Comments say why, not what. No `unsafe`, no `unwrap` outside tests.
- **`#![warn(missing_docs)]` is on.** Every public item has a doc comment that an agent could act on without reading the source.
- **Tests live in `example/tests/`** and go through HTTP, as a client would. They must pass on SQLite, PostgreSQL, MySQL and MariaDB. A step of a recording whose answer the database decides, such as where `NULL` sorts, is left out only on the databases that answer it differently: see `oracle/README.md`.

## Writing the guides

The guides follow the framework's own: a short table of contents, an introduction that says what the thing is for, then one task per section with a complete example. Write for a reader who arrives at one section from a search and reads nothing else. Use the same names as the code. Say what happens by default and what a mistake looks like. Tables are for facts to look up; prose is for reasoning.

## Status and open decisions

See `RESEARCH.md`. In short: version 0.1, on `laravel-rust` 0.1. The crates `laravel-restify` and `laravel-restify-macros` are on crates.io, the Composer package `binarcode/laravel-restify-rust-migrate` is on Packagist, and the source is at <https://github.com/BinarCode/laravel-restify-rust>. Laravel's own MCP server (framework pull request #321, also built on `rmcp`) will replace the server half of `src/mcp.rs` when it ships.
