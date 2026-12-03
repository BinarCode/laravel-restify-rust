# Restify for Rust: migrate from PHP

Three Artisan commands that you run inside a Restify for Laravel (PHP) application, to move it to Restify for Laravel for Rust:

- `php artisan restify:rust-install` writes the `restify-migrate` skill into the application, so that an AI coding agent can do the whole migration.
- `php artisan restify:export` writes `restify-manifest.json`, a description of the application. The Rust crate's `restify:import` turns it into Rust code.
- `php artisan restify:record` sends requests to the application and saves its answers as JSON files called *cassettes*. The Rust application's tests replay them, to prove it answers the same.

The whole procedure is in the crate's guide, [Migrating from PHP](https://github.com/BinarCode/laravel-restify-rust/blob/main/restify/docs/migrating-from-php.md).

## Install

In the PHP application, as a development dependency:

```bash
composer require --dev binarcode/laravel-restify-rust-migrate
```

The package lives in the Restify for Rust repository. Its `composer.json` is at the root of that repository, and its code is in `php/src`. What Composer downloads holds only that code, `composer.json`, this README, the licence, and the `restify-migrate` skill (`restify/skills/restify-migrate`, the same folder the Rust crate ships).

Laravel finds the commands by itself (package discovery). `restify:record --as` also needs `laravel/sanctum`.

### What it was tested with

| PHP | Laravel | `binaryk/laravel-restify` | Result |
| --- | --- | --- | --- |
| 8.4 | 13.45 | 10.5.13 (latest) | Every test passes. The cassettes were recorded with this release. |
| 8.4 | 12.75 | 10.5.13 (latest) | Every test passes. |
| 8.4 | 12.75 and 13.45 | 10.5.10 | Every test passes except 3 MCP steps of `mcp-wrapper`, whose answers 10.5.11 changed. The recordings are otherwise the same. |
| 8.4 | 12.75 and 13.43 | 10.4.59 to 10.5.0 | The commands work. The manifest differs from the snapshot only where those releases differ. |

Older releases of `binaryk/laravel-restify` don't work: two exports of the same application differ, because those releases change a repository's `$cacheTags` each time it is used. Releases before 10.5.10 also fail on Laravel 13.44 and later, for a reason inside Restify itself. PHP 8.3 is allowed, as Restify allows it, and is tested only on CI.

Remove it when the migration is done: `composer remove --dev binarcode/laravel-restify-rust-migrate`.

## `restify:rust-install`

```bash
php artisan restify:rust-install
```

Then tell your AI coding agent: "migrate this application to Rust with the restify-migrate skill". In Claude Code, type `/restify-migrate` instead.

The command writes the skill to two folders:

| Folder | Read by |
| --- | --- |
| `.agents/skills/restify-migrate/` | Agents that follow the shared `.agents/skills` convention |
| `.claude/skills/restify-migrate/` | Claude Code, which reads skills only from `.claude/skills` and offers them as slash commands |

Each holds `SKILL.md` and `scripts/docs-path.sh`, which prints where the Restify guides are once the Rust application exists (`.agents/skills/restify-migrate/scripts/docs-path.sh ../my-api`). If the application has an `AGENTS.md`, the skill is added to its list of skills. Nothing else changes, and no file is created besides the skill's. Running the command again rewrites the skill's files, so run it again after you update the package.

| Option | Default | What it does |
| --- | --- | --- |
| `--path=` | the base path | The application folder to write the skill into. |

## `restify:export`

```bash
php artisan restify:export --pretty
```

| Option | Default | What it does |
| --- | --- | --- |
| `--output=` | `restify-manifest.json` in the base path | Where to write the manifest. |
| `--root=` | the base path | The folder that paths in the manifest are relative to. |
| `--pretty` | off | Indents the JSON. |

The manifest lists the repositories, their fields, filters, actions, getters and policies, the models and their database columns, the routes, and the parts of the configuration Restify reads. It never runs your closures: it quotes their source code instead. It never holds a secret or an absolute path. Its `issues` list names each part it couldn't read.

Every key is described in [`php/docs/manifest.md`](https://github.com/BinarCode/laravel-restify-rust/blob/main/php/docs/manifest.md), and checked by the JSON Schema [`oracle/manifest.schema.json`](https://github.com/BinarCode/laravel-restify-rust/blob/main/oracle/manifest.schema.json).

## `restify:record`

```bash
php artisan restify:record --generate --as=admin@example.com --as=member@example.com
php artisan restify:record --scenarios=restify-oracle/scenarios --allow-writes
```

The first command writes *scenarios* (lists of requests) to `restify-oracle/scenarios`, one per repository. Edit them, then the second command records them as cassettes in `restify-oracle/cassettes`.

| Option | Default | What it does |
| --- | --- | --- |
| `--scenarios=` | none: records the generated scenarios directly | A scenario file, or a folder of them. With `--generate`, where the generated files go (default `restify-oracle/scenarios`). |
| `--output=` | `restify-oracle/cassettes` | The folder for the cassettes. |
| `--generate` | off | Writes the generated scenarios and stops. Files that exist are kept. |
| `--as=` | none | The user to send the requests as: an id, or an email. Repeat it to send every request as each user. Needs Sanctum. |
| `--database=` | the default connection | The database connection to read. |
| `--allow-writes` | off | Allows requests other than `GET`. Their changes are still rolled back. |
| `--force` | off | Runs in production without asking. |

Your data doesn't change: each scenario runs in a database transaction that is rolled back. Mail, notifications and queued jobs are faked, and outgoing HTTP requests are refused. No token is written to a cassette.

The scenario format, what is generated, the safety rules and the limits are in [`php/docs/recording.md`](https://github.com/BinarCode/laravel-restify-rust/blob/main/php/docs/recording.md). The cassette format is in [`oracle/README.md`](https://github.com/BinarCode/laravel-restify-rust/blob/main/oracle/README.md).

## Developing this package

This package also records the cassettes in `oracle/`, the contract that Restify for Rust's own tests replay. They come from a small blog application in `php/tests/Oracle/App`. Its classes keep the namespace `Binaryk\LaravelRestify\Tests\Oracle\App`, because the cassettes, the manifest snapshot and `imported/` name them.

Run everything from the root of the repository, where `composer.json`, `phpunit.xml.dist` and `pint.json` are:

```bash
composer install
vendor/bin/phpunit
```

`vendor/bin/phpunit` runs the tests. It also records every scenario again and fails when an answer differs from its committed cassette. The code style check is `vendor/bin/pint --test`. To record the cassettes and the manifest snapshot again: `composer record`.

`composer.lock` is not committed, as for any library: the tests run against the latest release of `binaryk/laravel-restify`.

## License

MIT. See [LICENSE](../LICENSE).
