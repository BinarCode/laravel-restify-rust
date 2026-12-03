# The oracle

The oracle checks that Restify for Rust answers HTTP requests exactly as Restify for PHP does.

It works in two halves:

1. **Record (PHP).** A small blog app in `php/tests/Oracle/`, the tests of the Composer package in `php/`, receives a list of requests. The answers are saved as JSON files called *cassettes*.
2. **Replay (Rust).** The Rust example app loads the same data, receives the same requests, and each answer is compared with the cassette. Any difference fails the test.

So PHP is the reference ("the oracle"), and the Rust tests show what still differs.

## Files

| Path | What it is | Who writes it |
| --- | --- | --- |
| `seeds/blog.json` | The rows both apps start from: users, Sanctum tokens, posts, comments, tags | By hand |
| `seeds/documents.json` | The users and tokens of `blog.json`, plus two documents, for the `files` scenario | By hand |
| `seeds/routing.json` | The rows of `blog.json`, with more users and tokens, for the `routing` scenario | By hand |
| `seeds/accounts.json` | The users and tokens of `blog.json`, plus two password reset tokens PHP stored: Bob's, still good, and Cleo's, expired. For the `passwords` scenario | By hand |
| `seeds/teams.json` | The rows of `blog.json`, plus teams, their members, tags and notes, for the relationship scenarios | By hand |
| `files/` | The files the scenarios upload: two PDFs, a PNG and a text file | By hand |
| `scenarios/<name>.json` | The requests to send | By hand |
| `cassettes/<name>.json` | The requests plus what PHP answered | The recorder; never edit by hand |
| `divergences.json` | Differences from PHP that are accepted on purpose | By hand, kept short |
| `../php/src/Oracle/Recorder.php` | Sends a scenario to a Laravel app and builds the cassette | — |
| `../php/src/Oracle/ScenarioGenerator.php` | Builds read-only scenarios from an app's repositories | — |
| `../php/src/Commands/RecordCommand.php` | `php artisan restify:record`, for recording any Restify app | — |
| `../php/tests/Oracle/` | The PHP blog app, `RecordCassettesTest.php` and `RecordCommandTest.php` | — |
| `../restify/src/testing.rs` | `restify::testing`: `seed`, `replay`, `Cassette`, `Divergence` (Cargo feature `testing`), and `replay_mcp`, which replays the steps an MCP server answered (also needs `mcp`) | — |
| `../example/tests/oracle_<area>.rs` | One Rust test per cassette, grouped by area. A test may list differences of its own, each with its reason (see [Replay](#replay)) | By hand |
| `../example/database/migrations/2026_12_03_000000_create_oracle_blog_tables.rs` | The Rust copy of the PHP blog's tables | By hand, kept the same as PHP's |

## Record

From the root of the repository, where the PHP package's `composer.json` is, after `composer install`:

```shell
RESTIFY_ORACLE_RECORD=1 vendor/bin/phpunit php/tests/Oracle
```

It records with the latest release of Restify for PHP (`binaryk/laravel-restify`) that Composer installs.

This rewrites every file in `cassettes/`. Each scenario runs in its own PHP process, on its own SQLite file, and each request gets a fresh Laravel application. The clock is frozen at the scenario's `now`.

Without `RESTIFY_ORACLE_RECORD`, the same test checks that every committed cassette still matches what PHP answers. That is how CI (`.github/workflows/ci.yml`, job `php`) notices when a new release of Restify for PHP alters the contract. Record again, and commit the cassettes together with the Rust change they call for.

## Record a real application

The same recorder works on any Restify PHP application, through `php artisan restify:record`. It comes with the Composer package of this repository (`composer require --dev binarcode/laravel-restify-rust-migrate`, see `php/README.md`), and its full guide is `php/docs/recording.md`. The steps, in order:

1. **Generate** read-only scenarios, one per repository:

   ```shell
   php artisan restify:record --generate --as=admin@example.com --as=reader@example.com
   ```

   They go to `restify-oracle/scenarios/`. Each repository gets: the list, two pages, each sort both ways, each match with a value from a real row, a search, each related, the first three shows, the action and getter listings, and each getter. All are `GET`; nothing is written and no action runs.

2. **Edit** the scenarios: remove what you don't need, add your own steps.

3. **Record**:

   ```shell
   php artisan restify:record --scenarios=restify-oracle/scenarios --output=restify-oracle/cassettes
   ```

4. **Copy the database** you recorded from, with the database's own tool (`pg_dump`, `mysqldump`, or a copy of the SQLite file). Load it into the database the Rust tests use. The cassettes hold no seed: their `seed` is `null`, and the data is that copy.

5. **Replay** in the Rust application's tests, as in [Replay](#replay), on that copy.

What differs from the blog's cassettes:

- **Tokens are placeholders.** The command issues a real Sanctum token for each user, inside the scenario's transaction, so the rollback deletes it. The cassette keeps `"authorization": "Bearer {{token:admin@example.com}}"`. The value after `token:` is the user's id, or their email when it has an `@`. Replay must swap the placeholder for a token it issues for that user in its copy of the database.
- **A `database` key** says what the recording read: the driver, and for each table the queries used, its sorted column names and its number of rows. Replay should warn when its copy differs.

  ```json
  "database": { "driver": "pgsql", "tables": { "posts": { "columns": ["id", "title"], "rows": 8 } } }
  ```

- **`now`** is the moment the scenarios were generated, not the blog's fixed date.

`restify::testing` replays these cassettes: `sanctum_tokens` makes a token for each user a placeholder names, and `Cassette::with_tokens` puts the tokens in. `replay` compares the `database` key with the test's database and warns when a table or a column differs. The test's database must hold the same rows as the recorded one: `migrating-from-php.md`, "Testing against a copy of the database", says how.

Safety while recording:

- Every scenario runs in one transaction on the `--database` connection, rolled back at the end.
- A scenario with any step other than `GET` is skipped unless `--allow-writes` is given. With it, the writes still roll back.
- In production the command asks first, and refuses without a terminal. `--force` skips the question.
- Mail, notifications and queued jobs are faked, and outgoing HTTP requests are refused.
- A rollback can't undo writes to other connections, files, cache, outside calls the fakes don't cover, or MySQL and PostgreSQL id counters. The Rust replay sets the counters itself: see below.

Each step gets a fresh application, built from the app's own `bootstrap/app.php`, sharing one database connection so it sees the transaction. The answers were checked against the same app served by a real HTTP server (`php -S`).

## Replay

From the root of the Rust workspace:

```shell
bin/cargo test -p restify-example --test 'oracle_*'
```

Every cassette replays, and no test is ignored. A difference that is accepted for every application is in `divergences.json`. A difference that one test accepts, such as one that shows only on PostgreSQL, is listed in that test with `oracle::replay_except(&app, "<name>", &[(step, pointer, reason)])`. Both kinds fail the test once the value no longer differs.

Each test loads the seed inside the test's transaction. The seed's Sanctum tokens work as they are, because the example app checks them with `restify::auth::Sanctum`, as PHP did. Then the test freezes the clock and sends every step.

A new row must get the same id it got in PHP, where each scenario ran on a new database. A rollback doesn't undo an id counter, so `restify::testing::seed` sets the counters itself:

- **PostgreSQL:** after the rows go in, each `id` sequence moves to the largest seeded key.
- **MySQL and MariaDB:** before the rows go in, every table's counter goes back to 1, and the rows then move it past the largest seeded key. Only `ALTER TABLE` can lower a counter, and `ALTER TABLE` commits the transaction it runs in. So `seed` runs it on a second connection of its own (`db::manager().connect(..)`), outside the test's transaction. That is safe because the test hasn't touched the tables yet, so its transaction holds no lock on them, and because the tables are empty outside it.
- **SQLite:** nothing to do. A rollback restores its counters.

Two other ways were ruled out. Running `ALTER TABLE` on the test's own connection would commit the test's transaction, and the test database would then be rebuilt for the next test. A new test database for every cassette would be slow. Leaving the new ids out of the comparison would make the recordings weaker on MySQL than on the other databases.

The steps whose answer the database decides are listed in the test that replays them, for the databases that answer differently from SQLite, where PHP recorded them. PHP on that database answers the same way:

| Database | Steps left out | Why |
| --- | --- | --- |
| PostgreSQL | `index-sort` `nullable-column`, `nullable-column-descending` | PostgreSQL puts `NULL` last when sorting ascending |
| PostgreSQL, MySQL | `query-scopes` `group-by-declared-column` | Selecting columns that are neither grouped nor aggregated is refused (MySQL's `ONLY_FULL_GROUP_BY`) |
| MySQL, MariaDB | `index-sort` `text-column`, `index-search` `search-with-sort-and-page`, `query-scopes` `custom-sort-then-column` and `group-by-with-sort` | Their usual collations sort text without regard to case |

A failing test lists, for each step that differs:

```
=== Step `posts-index-as-admin`: GET /api/restify/posts
/body/data/0/attributes/featured: PHP 0, Rust false
/body/data/0/attributes/rating: PHP "1.00", Rust has none
--- PHP:
{ ...the whole answer... }
--- Rust:
{ ...the whole answer... }
```

Every step runs, even after one fails, so one run shows everything that differs.

## Cassette format

```json
{
  "version": 1,
  "scenario": "errors",
  "seed": "blog",
  "now": "2026-01-15T10:00:00Z",
  "recorded": { "restify": "10.x-dev", "laravel": "13.45.0", "php": "8.4" },
  "steps": [
    {
      "id": "unauthenticated-without-token",
      "request": {
        "method": "GET",
        "path": "/api/restify/posts",
        "headers": { "accept": "application/json" },
        "body": null
      },
      "response": {
        "status": 401,
        "headers": { "content-type": "application/json", "location": null },
        "body": { "message": "Unauthenticated." }
      },
      "volatile": []
    }
  ]
}
```

- `request.headers` holds every header sent, with lowercase names.
- `request.files`, when a step uploads files, lists them by form field, as the scenario does (see "Add a scenario"). `request.body` then holds the form's other fields.
- `hashed`, when present, lists the JSON pointers that hold a saved file's path with a random name.
- `response.body` is the parsed JSON. It is a string when the answer was not JSON, and `null` when it was empty.
- `config`, when present, lists the PHP settings the scenario changed for the recording, such as `restify.auth.user_model`. Replay doesn't read it: the Rust test sets its app up the same way.
- `response.mail`, when present, lists the links the step emailed, in order: who each email went to (`to`), and its link (`url`). The value of a link's `token` query parameter is random and secret, so it is written as `{token}`.
- `recorded` says which versions made the recording. Replay ignores it, and so does PHP's check that the cassettes are current.
- Steps in one cassette share the database: a step can create a post and the next can list it. Cassettes do not share anything.

## The four comparison rules

Each answer is compared as one document, `{status, headers: {content-type, location}, body, mail}`. Only these four rules apply. Nothing else is ignored: not ids, not timestamps, not messages.

1. **Bodies are compared as parsed JSON.** The order of keys in an object does not matter. The order of items in an array does. So does the kind of number: `1` is not `1.0`.
2. **URLs are compared by path and query only.** This applies to every value in the body's `links`, to `meta.path`, to the `location` header, and to each emailed link. The scheme and host are dropped, and the query parameters are decoded and sorted.
3. **Volatile values only have to keep their type.** A step can list JSON pointers into the body in `volatile`, such as `/meta/token` for a fresh login token. Those values must have the same JSON type (string, number, …), not the same value. In the same way, a step can list pointers in `hashed` that hold a saved file's path. Both sides first replace the file's random name with `{hash}`, so `documents/<40 letters and digits>.pdf` is compared as `documents/{hash}.pdf`. Only a whole path segment of exactly 40 letters and digits counts, so the folder and the extension are still compared. PHP's `Recorder::withoutHashedNames` and Rust's `testing.rs` use the same rule.
4. **Listed divergences are allowed.** Each entry in `divergences.json` lets one value of one step differ:

   ```json
   { "id": "404-names-the-php-model-class", "scenario": "errors", "step": "not-found-missing-post",
     "pointer": "/body/message", "reason": "Laravel's 404 message names the PHP model class…" }
   ```

   The pointer points into the compared document, so it starts with `/body`, `/status` or `/headers`. It covers everything under it and nothing beside it: `/body` covers the whole body, but not `/status`. Replay **fails if a listed divergence no longer differs**, so the list can't fill up with stale entries.

For `content-type`, only the media type counts, so `application/json; charset=utf-8` equals `application/json`. No other header is compared.

Every step starts with an empty cache, on both sides. PHP's recorder makes a fresh application for each step, so a rate limit never counts the steps before. The Rust replay empties the cache before each step to match. Rate limits are tested in `example/tests/` instead.

## Add a scenario

1. Create `scenarios/<name>.json`:

   ```json
   {
     "scenario": "<name>",
     "description": "One line: what this checks.",
     "seed": "blog",
     "now": "2026-01-15T10:00:00Z",
     "headers": { "accept": "application/json", "authorization": "Bearer 1|ada-token" },
     "steps": [
       { "id": "a-unique-step-name", "request": { "method": "GET", "path": "/api/restify/posts?perPage=2" } }
     ]
   }
   ```

   - `headers` are sent with every step.
   - A step's `request.headers` overrides them, and `null` removes one. For example, `"authorization": null` sends no token.
   - `request.body` is sent as JSON.
   - Add `volatile` to a step for values that change on every run.
   - To upload files, add `request.files`, one entry per form field. The step is then sent as `multipart/form-data`, with `request.body` (an object) as the form's other fields:

     ```json
     { "id": "store-a-document", "request": {
         "method": "POST", "path": "/api/restify/documents",
         "body": { "title": "Report" },
         "files": { "attachment": { "path": "../files/small.pdf", "name": "report.pdf", "type": "application/pdf" } }
       },
       "hashed": ["/data/attributes/attachment"] }
     ```

     `path` starts from the scenario's folder. `name` is the file name the client sends. `type` is optional. The recorder sends a copy of the file, so the fixture is never moved. Add `hashed` for each place the answer shows a file saved under a random name.
   - To use a link that an earlier step emailed, such as a reset link, write `{{mail:<step id>}}` in a path or body. It becomes the link's path and query. `{{mail:<step id>:token}}` becomes just the `token` value from the link. The recorder sees the email through Laravel's notifications, so the app's mailer must deliver nothing, such as the `array` mailer, or notifications must be faked, as `restify:record` does.
   - To record with a PHP setting changed, add `config`, such as `"config": { "restify.auth.frontend_app_url": "http://localhost" }`. It is set in each step's app. The Rust test must set its app up the same way.

   The tokens in the seed:

   | Token | User |
   | --- | --- |
   | `1\|ada-token` | Ada, admin |
   | `2\|bob-token` | Bob |
   | `3\|bob-expired-token` | Bob, expired |
   | `4\|cleo-token` | Cleo |

2. Record it, from the root of the repository: `RESTIFY_ORACLE_RECORD=1 vendor/bin/phpunit php/tests/Oracle --filter <name>`. Read the cassette. It is the contract, so check that PHP's answers are what you meant to capture.
3. In the matching `example/tests/oracle_<area>.rs`, add `cassette!(<name_with_underscores>);`. If Rust can't answer a step the same way yet, fix Rust. Only a difference the owner accepts goes in `divergences.json`, or in the test with `replay_except`, with its reason.

If the scenario needs a new table or column, add it to both `php/tests/Oracle/database/migrations` (PHP) and `example/database/migrations` (Rust), then add the rows to the seed.
