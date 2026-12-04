# Changelog

All notable changes to this project are written down in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, a minor version can break things.

## [Unreleased]

## [0.1.2] - 2026-12-04

### Testing

- Tests on SQLite could fail at random before their first line, with "the SQLite database is locked" on `DELETE FROM refreshed_database`: a test could start on a database file while the test before it was still closing its connection to it, which `laravel-rust` 0.1.6 allows. The example app's `src/testing.rs` now makes each new connection wait for the old one, and the testing guide's new section "Testing on SQLite" shows how to do the same in your app.

### Dependencies

- `syn` 3 in `laravel-restify-macros`, `base64` 0.23 in `laravel-restify`.

## [0.1.1] - 2026-12-04

### Migration from Restify for PHP

- `php artisan restify:rust-install`, a new command of the Composer package `binarcode/laravel-restify-rust-migrate`: it writes the `restify-migrate` skill into the PHP application, in `.agents/skills` and `.claude/skills`, and lists it in `AGENTS.md` when that file exists. An agent can now run the whole migration from the PHP application: say "migrate this application to Rust with the restify-migrate skill", or type `/restify-migrate` in Claude Code.
- The `restify-migrate` skill says in which application each step runs, checks the tools it needs before it creates the Rust application, and asks the owner which users to record as and to record on a copy of the database.
- The skill's `docs-path.sh` takes the Rust application's folder as an optional argument, so it also works from the PHP application: `docs-path.sh ../my-api`.
- The skill and the guide say how to record on a copy of the database (a missing `.env`, `DB_DATABASE` for SQLite), to keep the Rust application on that copy until the cut-over, and to dump that copy for the tests. They also say to ask the owner before turning on SQLite's write-ahead log.
- One task order everywhere: the `viewRestify` gate first, then one group at a time. `MIGRATION.md` says the same as the skill and the guide.
- One rule for an accepted difference: it goes in `divergences.json`, and the test's own list is only for a difference that one database shows. A replay whose status differs while the step's only divergence is under `/body` now says that `/body` doesn't cover `/status`.
- `MIGRATION.md`'s "Known differences" lists the `422` for `?related=` deeper than `RESTIFY_RELATED_MAX_DEPTH`. The guide also names two PHP bugs: raw `DateTime` objects in an attach answer, and a `$match` of type `date` that PHP ignores.
- The import's tasks for policies, queries and advanced filters say how to write a policy that reads the database, PHP's `whereHas`, a filter's `value` and PHP's `whereDate`. Each points at a new section or example in `authorization.md`, `repositories.md` and `filtering.md`.

### Documentation

- `restify:install` also writes both skills to `.claude/skills`, where Claude Code finds skills and offers them as `/building-apis-with-restify` and `/restify-migrate`. `.agents/skills` stays the folder the guides name.

## [0.1.0] - 2026-12-03

The first version, 0.1.0, on `laravel-rust` 0.1 (exactly 0.1.6): the crates `laravel-restify` and `laravel-restify-macros` on crates.io, and the Composer package `binarcode/laravel-restify-rust-migrate` on Packagist.

### API

- Repositories: describe a model's API once, with its fields, its input structs and its `authorize` method. Every request is refused until `authorize` allows it.
- JSON:API endpoints under `/api/restify`: list, show, create, update (`PUT` checks every field, `PATCH` only the fields sent) and delete, with the same JSON, query parameters and statuses as Restify for PHP.
- Lists: search, filters, advanced filters, sorting, pagination, `?group_by=`, the `GET /filters` listing and the global search, each only for the fields a repository marks for it.
- Every integer column type a model can have, `u64` keys included, plus `Uuid` and `Ulid`, can be filtered with `matchable()`. The application refuses to start when `matchable` or `matchable_as` names a column whose type can't read a filter's value, instead of answering every filter with no rows.
- `RESTIFY_SEARCH_CASE_SENSITIVE=false` makes the search ignore upper and lower case on every database and with any collation, as PHP's `search.case_sensitive` does.
- `restify::updating::<M>(request)`: the record an update changes, for an input's `rules`, such as a `unique` rule that skips it. It works for the endpoints, the MCP update tool and bulk updates alike.
- Relationships with `?related=`, nested routes, and attach, detach and sync of many-to-many relationships.
- Actions and getters, for operations beyond list, show, create, update and delete.
- Bulk create, update and delete, all or nothing in one transaction.
- Soft deletes.
- Per-repository prefixes, public repositories and repository middleware. A repository's middleware also runs in the global search, as in Restify for PHP: one refusal refuses the whole search.
- `restify:list` shows what an application serves; `--json` prints it as JSON, with the MCP tool names. An action or getter names a tool only when the MCP server serves it.

### Authentication

- Register, login, logout and profile endpoints, as in Restify for PHP, with PHP's rate limits on register and login.
- The `sanctum` feature: accepts the personal access tokens of Laravel Sanctum, so a PHP application's tokens keep working after it moves to Rust, and creates new ones.
- The Sanctum guard reads a token and its user with one query on PostgreSQL and MySQL, where Sanctum for PHP runs two.
- `SANCTUM_CACHE` (`SanctumConfig::cache`), off by default: the guard remembers an accepted token and its user for the seconds you set, without asking the database. The Sanctum guide lists what is seen late while a token is remembered.
- On SQLite, the guides turn on the write-ahead log with `journal_mode=wal` in `DATABASE_URL`, which made creating records about three times faster in the benchmark. `restify:import` writes a task for it for a PHP application on SQLite.

### Files

- File and image fields: store an upload, show it, replace it, and delete it with `DELETE /api/restify/{repository}/{id}/field/{field}`.

### MCP

- The `mcp` feature, on by default: an MCP server at `/mcp/restify`, built on `rmcp`, the official Rust SDK. Its tools run the same code as the endpoints, with the same authorization and validation.
- A repository chooses which tools AI agents get with `const MCP`.
- `#[derive(Schema)]` turns an input struct, its doc comments and its validation rules into the schema agents read.
- In `wrapper` mode, an unknown `operation_type`, action or getter answers `INVALID_OPERATION` with the valid names, in Restify for PHP's words.
- `initialize` lists the same capabilities as PHP's server: tools, resources and prompts, each with `listChanged: false`. The resource and prompt lists are empty, as in PHP.

### OpenAPI

- The `openapi` feature, on by default: an OpenAPI 3.1 document of every endpoint, its endpoint, and the `restify:openapi` command. The tests check it against the official OpenAPI 3.1 schema.
- The document lists the account endpoints the provider serves: register, login, logout, forgot and reset password, email verification and the profile, with the bodies their handlers accept.

### Migration from Restify for PHP

- The `import` feature: `restify:import` writes an application's Restify code from the manifest that `php artisan restify:export` writes, plus `MIGRATION.md`, one task for each part that is code in PHP. `--check` lists what Restify for Rust can't serve yet.
- `restify:import` reads a model's global scopes from the manifest's `global_scopes`. For a manifest written before that key existed, it still guesses from the model's code and traits.
- The guide `migrating-from-php.md`, and the `restify-migrate` skill that follows it.
- The Composer package `binarcode/laravel-restify-rust-migrate` in `php/`: `restify:export` and `restify:record` for a PHP application, which installs it as a dev dependency. It works with the released `binaryk/laravel-restify` 10.4.59 or later, on Laravel 12 and 13.
- `restify:import` keeps a MySQL or MariaDB application's column types: `unsigned` integers, `enum` and `set` with their values, `year`, `bit(1)`, `CURRENT_TIMESTAMP(6)` defaults, MariaDB's `json` columns, and PHP's index names. A missing database driver feature is a task.
- `restify:import` translates every validation rule the framework has a rule for, in fields, actions, pivots and advanced filters alike, such as `url:https`, `uuid:7`, `list`, `required_with`, `prohibits`, and an advanced filter's `string` and `date`.

### Testing

- `restify::testing::seed` starts the id counters again on MySQL and MariaDB, so a new row gets the key PHP gave it, as it already did on PostgreSQL.

- The `testing` feature: replays recordings of what Restify for PHP answered against a Rust application, and names every value that differs. `testing::database_differences` says how the test's database differs from the one PHP recorded on. The tokens the replay makes for itself don't count as a difference.
- 41 recordings of Restify for PHP, 697 requests in all, replay against the example application on SQLite, PostgreSQL, MySQL 8.4 and MariaDB 12.3. The accepted differences are listed in `oracle/divergences.json`, each with its reason.

### Documentation

- 19 guides in `restify/docs/`, shipped inside the crate.
- `restify:install` writes two skills for AI coding agents into an application: `building-apis-with-restify` and `restify-migrate`.
