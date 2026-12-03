# Contributing

Thanks for helping. This page says how to build and test Restify, and the rules a change follows. `AGENTS.md` has the same rules for AI coding agents, with a map of the code.

## Build and test

You don't need Rust on your machine: `bin/cargo` runs cargo in Docker, with the same Rust version CI uses.

```shell
bin/cargo test --workspace
```

With Rust 1.99 or later installed, plain `cargo` works the same way:

```shell
cargo test --workspace
```

Before you open a pull request, also run:

- **Each feature combination.** `mcp` and `openapi` are on by default. Name the packages with `-p`, because `--workspace` turns the default features back on:
  ```shell
  bin/cargo test -p laravel-restify -p restify-example --no-default-features
  bin/cargo test -p laravel-restify -p restify-example --no-default-features --features mcp
  bin/cargo test -p laravel-restify -p restify-example --no-default-features --features openapi
  ```
- **PostgreSQL, MySQL and MariaDB.** The tests use SQLite unless `TEST_DATABASE_URL` names another database. `README.md` shows how to run them on each.
- **Format and lint:** `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`. The Docker image lacks both tools; `AGENTS.md` has the one command that adds them and runs both.
- **The import**, if you changed `restify:import`: `bin/check-import`, and `bin/check-import --write` to update `imported/` when the change is intended.
- **The website**, if you changed a guide: `python3 site/tools/build.py`, then commit what it rewrote.
- **The PHP package**, if you changed `php/`: from the root, `composer install`, `vendor/bin/phpunit` and `vendor/bin/pint --test`. It needs PHP 8.3 or later and Composer.

CI runs all of these on every pull request (`.github/workflows/ci.yml`). Set `RESTIFY_CARGO=native` to make `bin/cargo` and `bin/check-import` use your own cargo instead of Docker, as CI does.

When you're done with Docker, free its build cache: `docker volume rm restify-rust-target restify-rust-cargo`.

## Rules for a change

- **Documentation comes with the change.** If behaviour changes, update in the same pull request: the guide in `restify/docs/`, the skill in `restify/skills/` if a rule changed, `restify/README.md` if its example changed, and the item's doc comment. Most users are AI coding agents that read these guides, so they are part of the product.
- **Examples in the guides must be true.** Take them from `example/`, where they compile and are tested. If the example application has no such code, add it there first.
- **Endpoints and MCP tools behave the same.** Put behaviour in `restify/src/ops/`, never in `endpoints/` or `mcp/`, and test a new rule through both.
- **Closed by default.** A new capability is something a repository opts into. Nothing a client sends reaches the database unless a repository declared it.
- **Errors teach.** An error message says what is wrong and what to do, in words someone new to the crate understands. Add each new error to `restify/docs/troubleshooting.md`.
- **Tests go through HTTP**, in `example/tests/`, as a client would. They must pass on SQLite, PostgreSQL, MySQL and MariaDB.
- **Style.** `rustfmt.toml` is the framework's. Doc comments are full sentences, and comments say why, not what. No `unsafe`, and no `unwrap` outside tests.
- **Check the framework's guides before you use a framework API.** Laravel for Rust is new and unlike Laravel for PHP. Its guides are at <https://github.com/laravel/rust-framework/tree/0.x/docs>.

## Recordings of Restify for PHP

Restify answers like Restify for PHP, and the tests prove it: `oracle/cassettes/` holds recordings of what PHP answered, and `example/tests/oracle_*.rs` sends the same requests to the Rust application and fails on any difference. The recordings are made by the tests of the PHP package in `php/`. `oracle/README.md` explains how to record a scenario, replay it and accept a difference. Never edit a cassette by hand.

## Commits and pull requests

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), with a scope when it helps: `feat(import): ...`, `fix: ...`, `docs: ...`, `test: ...`, `chore: ...`. The subject says what the change does, as a sentence.

Keep a pull request to one change, and fill in its template. Add a line to `CHANGELOG.md` under "Unreleased" for anything a user would notice.

## Reporting

Bugs, feature requests and documentation problems go in the issues; questions go in the discussions. Security problems go to the private form in `SECURITY.md`, never in a public issue.

By contributing, you agree that your work is licensed under the MIT licence in `LICENSE`.
