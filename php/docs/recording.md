# Recording the API

`php artisan restify:record` sends requests to your application and saves what it answers as JSON files called *cassettes*. A Restify for Rust port of your application replays the cassettes and fails on any answer that differs. This is how you prove the port serves the same API before you switch clients over to it.

The command does not change your data. Each scenario runs inside a database transaction that is rolled back at the end.

Debug mode is off while it records, whatever `APP_DEBUG` says, as in production. With debug mode on, an error would be recorded as a page with a stack trace, which no other application can answer the same way.

## The workflow

1. **Generate** read-only scenarios from your repositories:

   ```bash
   php artisan restify:record --generate --as=admin@example.com --as=reader@example.com
   ```

   This writes one file per repository to `restify-oracle/scenarios/`, plus `guest.json` and `auth.json` (see [What is generated](#what-is-generated)).

2. **Edit** the scenarios. Remove requests you don't care about, and add your own (see [Scenario files](#scenario-files)).

3. **Record** them:

   ```bash
   php artisan restify:record --scenarios=restify-oracle/scenarios --allow-writes
   ```

   `--allow-writes` is needed for `auth.json` and for any write you added. Every change is rolled back.

   This writes one cassette per scenario to `restify-oracle/cassettes/`.

4. **Copy the database.** The Rust replay must run against the same rows. Dump the database you recorded from with its own tool, and load the dump into the database the Rust tests use:

   ```bash
   pg_dump --no-owner my_app > my_app.sql      # PostgreSQL
   mysqldump my_app > my_app.sql               # MySQL
   cp database/database.sqlite rust-copy.sqlite  # SQLite
   ```

5. **Replay** the cassettes in the Rust application's tests with `restify::testing::replay`. See [`oracle/README.md`](../../oracle/README.md) and the crate guide [Migrating from PHP](../../restify/docs/migrating-from-php.md).

Re-record after you change the PHP application, and copy the database again whenever its rows change.

## Options

| Option | What it does |
| --- | --- |
| `--scenarios=` | A scenario file, or a directory of them. Without it, the command records the generated scenarios directly. With `--generate`, it is where the generated files go. |
| `--output=` | The directory for the cassettes. Default: `restify-oracle/cassettes`. |
| `--generate` | Writes the generated scenarios to `--scenarios` (default `restify-oracle/scenarios`) and stops. Files that already exist are kept. |
| `--as=` | The user the requests are sent as: an id, or an email (any value with an `@`). Repeat it to send every request as each user. It applies to the generated scenarios, and to each scenario file that sets no `authorization` header. A file that sets one, even `null`, keeps it. |
| `--database=` | The database connection to read. Default: the default connection. |
| `--allow-writes` | Allows scenarios with requests other than `GET`. Their changes are still rolled back. |
| `--force` | Runs in production without asking. |

The command prints the connection it reads, then each request with its status. It exits with a non-zero code when any scenario was not recorded, and says why.

## What is generated

One scenario per registered repository, with `GET` requests only:

- the list, and two pages of `perPage=2`;
- each sort in `$sort`, ascending and descending;
- each match in `$match`, with a value taken from the first row that has one;
- a search for a word taken from a row, when `$search` is not empty;
- each entry of `related()`;
- the show of the first three ids;
- the action and getter listings, on the list and on the first id;
- each getter: index getters on the list, show getters on the first id.

No action runs and nothing is written. The values come from your database, so the scenarios fit your data.

With `--as`, one more scenario, `guest`, sends requests without a token: each repository's list, and the first record of each public repository (`public static bool $public = true`).

`--generate` also writes `auth`, when `Route::restifyAuth()` serves login or register:

- a login with no body, and a login with a wrong password;
- a registration with no body, and one that succeeds. The new user's token changes on every recording, so that step marks it `"volatile": ["/meta/token"]`. The new user is rolled back.

A successful login needs a real password, which the command doesn't know. Add that step yourself, with `"volatile": ["/meta/token"]`. `auth` has `POST` steps, so record it with `--allow-writes`.

When a step can't be generated, the command says so: for example, a match on a column that is empty in every row.

## Authentication

`--as` finds the user through the default guard's user provider (`config/auth.php`): by email when the value has an `@`, by id otherwise.

For each scenario, the command issues a Sanctum personal access token for each user it names. The requests carry that token, so they go through your real `auth:sanctum` middleware, policies and gates, as a client's requests do. The token is created inside the scenario's transaction, so the rollback deletes it. This needs the user model to use `Laravel\Sanctum\HasApiTokens`.

Tokens are never written to a cassette. The scenario and the cassette hold a placeholder instead:

```json
"headers": { "authorization": "Bearer {{token:admin@example.com}}" }
```

The Rust replay replaces `{{token:admin@example.com}}` with a token it issues for the same user in its copy of the database. If a response contains the token the command issued, the cassette is not written.

`Sanctum::actingAs()` is not used: it skips the token lookup, and it needs Mockery, which production installs don't have.

## Scenario files

A scenario is one JSON file. For example:

```json
{
  "scenario": "posts",
  "description": "Posts as the editor sees them.",
  "now": "2026-01-15T10:00:00Z",
  "headers": { "accept": "application/json", "authorization": "Bearer {{token:editor@example.com}}" },
  "steps": [
    { "id": "list", "request": { "method": "GET", "path": "/api/restify/posts?perPage=5" } },
    { "id": "as-guest", "request": { "method": "GET", "path": "/api/restify/posts", "headers": { "authorization": null } } }
  ]
}
```

Every key:

| Key | Required | What it is |
| --- | --- | --- |
| `scenario` | yes | The name. The cassette is written to `<name>.json`. |
| `description` | no | What the scenario is for, for people. |
| `now` | no | The time the clock is frozen at while recording, such as `2026-01-15T10:00:00Z`. The replay freezes its clock there too. Default: `2026-01-15T10:00:00Z`. |
| `seed` | no | The name of the seed the replay loads first. Leave it out when the replay reads a copy of your database. |
| `headers` | no | Headers sent with every step, such as `accept`. |
| `config` | no | Settings to change while recording, such as `{"restify.auth.frontend_app_url": "https://app.example.com"}`. They are set in every request's copy of the application, and kept in the cassette. |
| `headers.authorization` | no | `"Bearer {{token:<id or email>}}"` sends the step as that user: the command puts a real token there when it sends the request. `null` sends no `authorization` header: the request is a guest's. Left out, `--as` decides. |
| `steps` | yes | The requests, in order. They share the database, so a create is seen by the list after it. |
| `steps[].id` | yes | The step's name, unique in the scenario. |
| `steps[].request.method` | yes | `GET`, `POST`, `PUT`, `PATCH` or `DELETE`. Any method but `GET` needs `--allow-writes`. |
| `steps[].request.path` | yes | The path with its query, such as `/api/restify/posts?perPage=5`. |
| `steps[].request.headers` | no | Headers for this step only. They override the scenario's, and `null` removes one. |
| `steps[].request.body` | no | The JSON body. `{}` is sent as an empty object. With `files`, the form's other fields. |
| `steps[].request.files` | no | Files to upload, by form field: `{"avatar": {"path": "../files/photo.png", "name": "photo.png", "type": "image/png"}}`. `path` starts from the scenario's folder, `name` is the file name the client sends, and `type` is optional. The step is then sent as `multipart/form-data`. |
| `steps[].hashed` | no | JSON pointers into the response that hold a stored file's random name, such as `["/data/attributes/avatar"]`. The replay compares the name as `{hash}`, so only its folder and extension must match. |
| `steps[].volatile` | no | JSON pointers into the response that change on every run, such as `["/meta/token"]` for a new token. The replay checks that each one has the same JSON type (a string, a number, ...), not the same value. |

### Emailed links

A step that emails a link, such as `POST /api/forgotPassword`, records it in the answer's `mail`: who the email went to, and the link from its button. The link's `token` value is random and secret, so it is written as `{token}`.

A later step can use that link. In a path or a body, `{{mail:<step id>}}` becomes the link's path and query, and `{{mail:<step id>:token}}` becomes one value from its query:

```json
{ "id": "reset", "request": { "method": "POST", "path": "/api/resetPassword", "body": {
    "email": "ada@example.com", "token": "{{mail:forgot:token}}",
    "password": "new-secret", "password_confirmation": "new-secret" } } }
```

The command reads the links from Laravel's notification fake, so no email is really sent.

## Safety

- **Transactions.** Each scenario runs in one transaction on the `--database` connection, and is rolled back at the end, even when a request fails.
- **Writes need permission.** A scenario with any request other than `GET` is skipped unless you pass `--allow-writes`. With it, the requests run and are rolled back too.
- **Production.** In the `production` environment the command asks before it runs. Without a terminal, it refuses. `--force` skips the question.
- **Side effects are faked.** While each request runs, mail, notifications and queued jobs are faked (`Mail::fake()`, `Notification::fake()`, `Queue::fake()`), and outgoing HTTP requests are refused (`Http::preventStrayRequests()`): a request that calls an outside service fails, and that failure is what gets recorded.

What a rollback cannot undo:

- Writes to any database connection other than `--database`.
- Files written to disk or cloud storage, cache entries, and anything sent outside the application by code the fakes don't cover (for example a raw socket or an SDK that doesn't use Laravel's HTTP client).
- Broadcast events, and listeners that run synchronously and call outside services.
- Auto-increment counters and sequences: MySQL and PostgreSQL don't roll them back, so ids issued during recording are skipped afterwards. The recording token uses one id of `personal_access_tokens` per user per scenario.
- Schema changes on MySQL, which commit the transaction.

Record against a copy of the production database rather than production itself when you can.

## How each request is sent

Each request goes to a new copy of your application, built from your `bootstrap/app.php`, through its HTTP kernel and its full middleware stack. A new copy per request matters: Sanctum's guard remembers the first user it finds, so reusing one application would answer every request as that first user. All the copies share one database connection, so they all see the scenario's transaction.

No web server is started. Requests are built from the scenario, the same way Laravel's HTTP tests build them. The answers are the same as a real HTTP server's: this was checked by sending the same requests to the application served by `php -S`.

To build the application another way (in a package's tests, for example), pass a callback that returns a new, bootstrapped application:

```php
use BinarCode\RestifyRustMigrate\Commands\RecordCommand;

RecordCommand::createApplicationUsing(fn () => $this->createApplication());
```

## The database in the cassette

The replay must run on a copy of the database you recorded from. To let it check that, each cassette records the database it was recorded on:

```json
"database": {
  "driver": "pgsql",
  "tables": {
    "posts": { "columns": ["body", "created_at", "id", "title", "updated_at", "user_id"], "rows": 8 }
  }
}
```

`tables` lists each table the scenario's queries used, with its column names (sorted) and its number of rows after the rollback. The Rust replay compares them with its copy and warns when they differ.

## Limits

- Authentication: Sanctum personal access tokens only. Session (cookie) authentication and Passport are not supported.
- Only the `--database` connection is shared with the requests and rolled back.
- The requests run in the console, so code that checks `app()->runningInConsole()` behaves as it does in Laravel's HTTP tests, not as under PHP-FPM.
- Getters declared as closures have no name to call them by, so they get no step.
- Generated values come from the first rows. Rows a user can't see answer 403 or 404, and that answer is what gets recorded.
