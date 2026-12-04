# Restify for Laravel for Rust: research and decision

Researched on 2 December 2026, three days after Laravel for Rust was first published.

## Summary

- **Laravel for Rust is real and official**, but it is a three-day-old beta (0.1.4) with breaking
  changes expected. Laravel says it plans to call it stable after six to eight weeks of feedback.
- **The API layer is an empty niche.** The framework has no API resources, no JSON:API and no
  CRUD generation, and no maintained JSON:API server crate exists anywhere in Rust.
- **MCP will be first-party.** Laravel has an open pull request adding MCP servers to the
  framework. Restify's value is "models to MCP tools", not "an MCP server".
- **It is technically feasible, and the spike in this folder proves it.** The framework has a real
  package system and public model metadata. 16 tests pass on SQLite and PostgreSQL.
- **Demand is inferred, not observed.** Nobody has publicly asked for JSON:API or API resources,
  and the framework is marketed against building APIs.
- **Recommendation:** reserve the crate name now, publish the spike as an early preview, and hold
  the full build until the framework's MCP and route-table pull requests land.

## What Laravel for Rust is

| | |
| --- | --- |
| Publisher | The `laravel` GitHub organisation; the crate is published by Taylor Otwell |
| First release | 0.1.0 on 29 November 2026; 0.1.4 on 1 December (five releases in three days) |
| Status | Beta. "Releases before 1.0 may include breaking changes to APIs and configuration." |
| Stable | "After about six to eight weeks of feedback" (Laravel's blog), so about late January 2027 |
| Built on | Axum, Tokio and SQLx. Needs Rust 1.99. PostgreSQL, MySQL, MariaDB and SQLite |
| Traction | About 500 stars on the framework, 1,300 on the app skeleton, 12,000 crate downloads |
| Positioning | Inertia-first: "One monolith, zero API boilerplate... No REST endpoints to maintain" |
| AI angle | Coding agents writing the app: each new app ships `AGENTS.md`, `CLAUDE.md` and skills |
| PHP | "Laravel PHP is not going anywhere, and it is not entering maintenance mode." |

Sources: <https://laravel.com/rust>, <https://github.com/laravel/rust-framework>,
<https://crates.io/crates/laravel-rust>, <https://laravel.com/blog/introducing-laravel-for-rust>,
<https://laravel.com/blog/laravel-rust-and-laravel-cloud-for-every-framework>.

## What the framework gives a package

Read from the framework's source and bundled guides at 0.1.4, and confirmed by building on it.

**Solid to build on**

- **Packages are first-class.** A package is a crate with a `ServiceProvider` that adds routes,
  middleware, commands, migrations, configuration and error renderers. The application registers it
  with one line. There is no auto-discovery.
- **Model metadata is public.** `laravel::model::Model` has a `META` constant with the table, the
  key and every column. The website's guides don't mention it, but generic code over `M: Model`
  works.
- **Typed columns** (`Post::votes`) let a repository declare its filters and sorts with types the
  compiler checks, so `?votes=abc` is refused before it reaches the database.
- **Fill structs** (`#[laravel::input(fills = Post)]`) are the framework's own mass-assignment
  protection and validation. Restify reuses them for create and update, so there is nothing new to
  learn.
- **Testing** runs requests in-process, with a database per test.

**Gaps and risks we hit**

1. **Generic queries and deletes need hidden functions.** `Post::query()` and `post.delete()` are
   generated per model, so code that only knows `M: Model` must call `laravel::model::__query` and
   `__delete`, which are `#[doc(hidden)]`. The spike isolates them in `restify/src/model.rs`. This
   is the main thing to raise upstream.
2. **A package with only the `database` feature doesn't compile on its own**, although the packages
   guide recommends exactly that. It needs a database driver feature, so the crate brings SQLite as
   a dev-dependency. Worth reporting upstream.
3. **Validation rules can't be read at runtime**, so the MCP input schema comes from our own
   `#[derive(Schema)]`, which reads the `#[validate(..)]` attributes at compile time. An open
   framework pull request (#369) would expose the rules to packages.
4. **No policy registry.** Policies are passed as function paths, so a repository names its own
   checks in `authorize`.
5. **Packages can't register authentication guards**, and the spike has no first-party API tokens
   to lean on. A pull request adding personal access tokens (#268) is closed; we did not confirm it
   was merged.
6. **Relationships aren't in the spike.** Eager loading by name (`?related=user`) needs code per
   relationship, and the relation internals are hidden (framework issue #498).
7. **A malformed JSON body is refused by the framework** before the MCP handler runs, so that one
   case answers with the framework's error, not a JSON-RPC error.

## The market

**Laravel's own plans**

| Area | Status |
| --- | --- |
| MCP servers | Open pull request #321 by a Laravel member, "the Rust port of laravel/mcp built on rmcp", with a conformance suite in #322 |
| API resources, JSON:API | Nothing in issues, pull requests or guides |
| REST scaffolding | `resource!(photos)` registers routes for handlers you write yourself |
| OpenAPI | An in-framework generator was closed unmerged; #369 would let a package do it |
| Search (Scout) | In the framework, behind the `search` feature |

**The package rush**

- 130 crates depended on `laravel-rust` three days after launch, almost all from PHP Laravel
  authors and almost all with near-zero downloads.
- **Spatie** published 27 crates, ported with AI, and committed to maintaining them. Their query
  builder port only builds queries: no endpoints, no serialization, no JSON:API.
- **A third party claimed the canonical names** within a day: `laravel-mcp`, `laravel-openapi`,
  `laravel-query-builder`, `laravel-sanctum` and about 25 more, several as empty placeholders.
- **Closest to Restify:** `fusion-stack-laravel-rust` ("versioned, documented JSON APIs", 7
  downloads) and `laravel-rust-admin` (CRUD admin screens, 8 downloads).
- Filament, Livewire, Statamic and Nova have announced nothing.

**Rust crates in the same space**

- **JSON:API:** only serialization crates. The two server projects (`ciboulette`, `basiliq`) died in
  2021.
- **CRUD from models:** `crudcrate` (SeaORM only, small) and Loco's generators. None works with
  Laravel for Rust's models.
- **MCP:** `rmcp`, the official SDK, is the standard (58 million downloads).

**Crate names**

- `restify`, `restify-macros` and `restify-core` are **taken** by an unrelated project that has
  been idle since 2024.
- `laravel-restify` is **free** and matches the Composer package. The spike uses it, with the
  library imported as `restify`. `laravel-restify-macros` should be reserved with it.

**Demand**

- For: the niche is empty; serious authors (Spatie) are investing; a Laravel collaborator is filing
  API-shaped issues (bearer tokens #463, a JSON error envelope #465); the "agents write the code"
  pitch fits Restify's agent angle.
- Against: no public request for JSON:API or API resources on GitHub or Hacker News; usage of every
  new package is tiny; early adopters look like PHP teams experimenting, not API backends.
- Not checked: Reddit, X and YouTube could not be read.

## Positioning

**"The API and agent layer for Laravel for Rust."** Laravel for Rust is built for Inertia apps.
The moment a team needs a mobile app, a public API, or an AI agent to reach its data, it has
nothing. Restify gives it all three from one repository definition, with the same response shape
as Restify for PHP.

- **For existing Restify users:** the same concepts (repositories, search, match, sort, MCP tools)
  and the same JSON, so a client or an agent built against a PHP Restify API works against a Rust
  one. This is the one thing no newcomer can copy.
- **For new Laravel for Rust users:** the missing API story, from an established name.
- **PHP stays the main product.** The Rust crate wins a new audience; it doesn't move the current
  one.

## Decisions (2 December 2026)

- **No crate names are reserved for now.** The risk is that `laravel-restify` is taken by someone else in the meantime.
- **The code stays in `rust/` in the PHP repository** while it is built, and moves to its own repository when it is ready.
- **Agents first.** Most users will be AI coding agents, so the guides, the skill and the error messages are treated as part of the product. See `AGENTS.md`.
- **Restify also exists for Hono.** With PHP, Hono and Rust, the position is one API and MCP contract on any runtime. A shared, written contract with a conformance suite that all three pass is worth considering.

## The MCP server runs on rmcp (2 December 2026)

Restify's MCP server first parsed and wrote JSON-RPC by hand. It now uses `rmcp` 3.12, the official Rust SDK, for the whole protocol. Restify keeps only the tool definitions and the code that runs them.

**Why switch**

- **The spec moved.** The current MCP revision is `2026-07-28`. It drops `initialize` and sessions, adds `server/discover`, puts the version in every request, and requires headers (`MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`) that the server must check against the body. The hand-written server only knew versions up to `2025-11-25`. `rmcp` 3.12 does all of it, and still serves older clients.
- **Laravel uses it too.** Framework pull request #321 builds Laravel's MCP servers on `rmcp` (it pins 3.11). It mounts `rmcp` inside a route exactly as Restify now does.
- **The code is about the same size, but simpler.** The protocol part went from 154 to 157 lines. The hand-written JSON went from 11 `json!` blocks to 2, and those two are Restify's own error body. Nothing parses JSON-RPC or picks a protocol version by hand anymore.

**How it fits into the framework**

- The framework can't mount a raw Axum or tower service: routes only take handler functions. (Pull request #520, still open, would add that.) So the route handler converts the framework `Request` into an `http::Request`, calls `StreamableHttpService::handle`, and returns rmcp's response, which the framework accepts as is. The route stays behind the provider's middleware, so API tokens are checked first.
- The user, the container and the database connection still reach the tool. The authenticated user lives in the request's extensions, and rmcp gives the tool those extensions back (`RequestContext.extensions` holds the HTTP `Parts`). The application context, however, is a tokio task-local, and rmcp runs each request in a task it spawns. So the handler puts `Context::current()` into the extensions, and the tool runs inside `Context::scope` again. The framework documents this as the way to carry a context into a spawned task, and #321 does the same.
- Tools stay dynamic. `ServerHandler::list_tools` and `call_tool` are written by hand, and each tool is a `rmcp::model::Tool` built from the schema `#[derive(Schema)]` makes. No `#[tool]` macros.
- The settings are stateless and JSON only: `with_legacy_session_mode(false)`, `with_json_response(true)` and `NeverSessionManager`. rmcp's `Host` allowlist is off: by default it accepts only loopback hosts, which would refuse a deployed application. Restify's own same-origin check still guards against DNS rebinding.

**What changed for clients** (each change follows the spec)

- Every request must accept both `application/json` and `text/event-stream`, or it gets `406`. The spec says a client MUST send both ("Sending Messages", item 2). Real MCP clients already do.
- A body that isn't `application/json` gets `415`, no longer `400` with JSON-RPC error `-32700`.
- An `initialize` without `capabilities` and `clientInfo` is no longer accepted. The spec's schema requires both.
- In a `2026-07-28` request, an unknown method answers `404` with `-32601`, as the spec requires. Older requests still get `200`.

**What it costs**

- 12 new crates in the lock file: `rmcp`, plus `schemars` (rmcp's `server` feature always turns it on), `sse-stream`, `pastey`, `async-trait`, `futures` and some small helpers.
- About 4 seconds more for a cold build (rmcp 3.2 s), compared with about 51 seconds for a cold build of the whole test workspace.

**When #321 merges**, the `rmcp` code (the `Server` type, the transport settings and the context carrying) moves into the framework. Restify's tools then become `laravel::mcp::Tool::new(name).input(schema).handle(..)`, registered per request with `server.tools_from(..)`. The tool definitions and the `ops` calls stay as they are. Only the roughly 150 lines that hand the tools to `rmcp` go away.

## What is built

The code in this folder runs on the real framework, in a real application.

- List, show, create, update and delete endpoints, with search, typed filters, sorting and pagination, in Restify's JSON shape.
- API-token authentication through a middleware, per-action authorization with policies, and hooks that set columns a client can't.
- An MCP server over Streamable HTTP, on `rmcp`, whose tools run the same code as the endpoints.
- `#[derive(Schema)]`, which builds each tool's input schema from the input struct, its doc comments and its validation rules.
- For AI coding agents: the guides shipped in the crate (`restify/docs/documentation.md` lists them), two skills that `restify:install` writes into an application, `restify:list`, and compiler messages that say how to fix the mistake.
- The tests in `example/tests`, passing on SQLite and PostgreSQL, plus a manual run against a live server with curl, including the MCP handshake and tool calls.

That was the state on 2 December 2026. Built since, each in its guide: fields with per-view and per-user visibility, relationships with nested routes and attach, detach and sync, bulk operations, advanced filters, grouping and global search, file and image fields, soft deletes, per-repository prefixes, middleware and public repositories, Sanctum tokens with register, login and logout, the profile, the OpenAPI document, MCP tools that match PHP's, and `restify:import` with the recordings of PHP's answers that prove it (`oracle/README.md`).

Not done: a run with an off-the-shelf MCP client.

## Why not schemars

[`schemars`](https://docs.rs/schemars/1) is the usual crate for JSON Schema in Rust, so we tried it (schemars 1.2.3, laravel-rust 0.1.4, 2 December 2026) in place of `#[derive(Schema)]`. We kept our own derive, about 390 lines in `restify/src/schema.rs` and `restify-macros/`. These are the reasons.

**It compiles, but it drops the framework's rules.** `#[derive(schemars::JsonSchema)]` works on a `#[laravel::input(fills = Post)]` struct, whether it is written above or below the framework's attribute. schemars reads `#[validate(..)]` too, but it expects the [`validator` crate's syntax](https://graham.cool/schemars/deriving/attributes/) (`length(max = 255)`, `range(min = 0)`). It silently skips the framework's `max_length(255)` and `min_value(0)`, so the schema has no `maxLength` or `minimum`. Only `email` and `url` work, because both syntaxes spell them the same way. It also allows unknown properties, unless the struct adds `#[schemars(deny_unknown_fields)]`.

**The framework's field types don't implement `JsonSchema`, and we can't add it.**

```text
error[E0277]: the trait bound `Sometimes<std::string::String>: JsonSchema` is not satisfied
error[E0277]: the trait bound `laravel::time::Timestamp: JsonSchema` is not satisfied
```

Neither the trait nor the types belong to us, so the orphan rule blocks a fix in Restify:

```text
error[E0117]: only traits defined in the current crate can be implemented for types defined outside of the crate
   = note: impl doesn't have any local type before any uncovered type parameters
```

**So a user would write each rule twice.** To get the schema `#[derive(Schema)]` gives today, the input becomes:

```rust
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(schemars::JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct EditPost {
    /// The post's headline.
    #[validate(required, max_length(255))]
    #[schemars(with = "String", length(max = 255))]
    pub title: Sometimes<String>,
    #[schemars(with = "Option<String>")]
    pub published_at: Option<Timestamp>,
}
```

Even then, `published_at` loses `format: date-time` unless the user also writes a `schema_with` function. Every rule is written twice and can drift apart.

**Our own macro wrapped around schemars would save nothing.** To hide the extra attributes, the macro would still have to read the framework's rules and swap in a schema for each framework type. That is the work `#[derive(Schema)]` already does. On top of that, schemars adds six crates (`schemars`, `schemars_derive`, `serde_derive_internals`, `dyn-clone`, `ref-cast`, `ref-cast-impl`).

**What the framework is doing.** laravel-rust 0.1.4 doesn't use schemars. Its open MCP pull request ([#321](https://github.com/laravel/rust-framework/pull/321)) does, through `rmcp`: `#[mcp::input]` derives `JsonSchema` and re-exports it as `laravel::mcp::schemars`. That pull request has the same gaps: it has no `JsonSchema` for `Sometimes` or `Timestamp`, and it doesn't turn `max_length` into `maxLength`. Pull request [#369](https://github.com/laravel/rust-framework/pull/369) goes another way. It lets a package read an input's rules while the app runs (`declared_rules()`, with each rule's `name` and `parameters`). Once it merges, our derive could stop parsing `#[validate(..)]` itself.

**Look at this again** when #321 merges, because the Restify tools will then move onto the framework's MCP server. If that server needs `JsonSchema` on tool inputs, and the framework implements it for its own types, switch to it. Until then, adding a `JsonSchema` bridge would be a feature with nothing that needs it.

## Next steps

Items 1 to 4 of the original list (relationships, actions and getters, bulk and field-level visibility, OpenAPI) are built. What is left:

5. **Move the MCP tools onto the framework's MCP server** once pull request #321 merges. See "The MCP server runs on rmcp" for what changes.
6. **Raise two things upstream:** a public way to query and delete a generic model, and the `database` feature not compiling alone.
7. **Its own repository, CI and a first published preview**, when the decisions above are revisited.

## Weight and overhead (2 December 2026)

Restify sits on top of the framework, so the only speed and size it controls are its own. We measured both against handlers written by hand. The method, the raw tables and how to rerun them are in `bench/README.md`.

**The limits come first.** Everything ran in a Docker Desktop VM on a Mac (14 virtual CPUs, 8 GB), shared with the rest of the Mac. The server, the load tool (`oha` 1.17.0) and PostgreSQL 18 each had their own 4 CPUs. Each case ran 3 times. These numbers only mean something as a comparison between the two sides. They are not production numbers.

**Per request.** Restify (B) against the same endpoints written by hand (A), same JSON, same queries:

| Request | Connections | Restify vs by hand | Can we tell? |
| --- | --- | --- | --- |
| Show one post | 10 / 50 | -4% / -6% requests per second | No, within noise |
| Create one post | 10 / 50 | -5% / -12% requests per second | No, within noise |
| Page of 15 | 10 | +0.18 ms at the median (1.09 ms vs 0.91 ms) | Yes |
| Page of 15 | 50 | +10% requests per second | No, within noise |
| Page of 100 | 10 | +0.48 ms at the median (1.71 ms vs 1.23 ms) | Yes |
| Page of 100 | 50 | -42% requests per second (5,430 vs 9,347) | Yes |
| MCP `posts-index` vs HTTP page of 15 | 10 / 50 | +2% / -17% requests per second, 3 to 8 MiB more peak memory | Speed no, memory yes |

Both sides run the same queries: 2 for a page (a count and the page, from the framework's `paginate`), 1 for a show, 1 for a create. The server's peak memory was 31 to 45 MiB in every case.

**Where the remaining cost is.** A page of 100 is slow because Restify turns each record into a `serde_json::Value` map before writing it out, since the `attributes` hook edits that map. A typed struct, as the hand-written handler uses, skips that step. We kept the map: skipping it would need a second code path for repositories without the hook. The framework also turns on `serde_json`'s `preserve_order`, which makes each map a little more costly. That isn't ours to change.

**What we fixed** (details in `bench/README.md`): a page serialized all its records twice, the OpenAPI document was rebuilt on every request, the MCP tool definitions were rebuilt for every `tools/list` and for calls with the 2026 protocol headers, an MCP call cloned the request's headers, and every show built the list of relationships even when none was asked for. The per-request lists of `search`, `matches` and `sort` stay as they are: they cost a few allocations, only when a request uses them, and caching them per repository type would take noticeably more code.

The changes didn't narrow the measured gap to A in a way we can prove. Restify's own page of 100 got 19% faster at 50 connections, but the unchanged hand-written side also moved by 22% between the two sessions.

**Weight.** The example app, a clean release build with 4 jobs, each build run once (so build times are within about ±10 s):

| Features | Crates | Build | Stripped binary |
| --- | --- | --- | --- |
| `mcp` and `openapi` (default) | 456 | 114 s | 40.41 MiB |
| neither | 440 | 102 s | 37.41 MiB |
| `mcp` only | 456 | 110 s | 40.28 MiB |
| `openapi` only | 440 | 99 s | 37.59 MiB |

`mcp` costs 16 crates and 2.9 MiB. `openapi` costs no crates and 0.2 MiB. Both are on by default, because the pitch is "an API and MCP from one definition", and the OpenAPI document costs almost nothing. An application that serves no agents saves 7.4% of its stripped binary by turning both off. Most of the binary is the framework and its two database drivers.

**What we can honestly claim.** For one record, Restify's overhead is too small to measure on this machine. For a page of 15, it's about 0.2 ms. For pages of 100 under load, it's large, and we know why. Unused features cost nothing: they're Cargo features, and turning them off removes their code and crates.

## What a Sanctum token costs (3 December 2026)

The measurements, the queries and the tables are in `bench/README.md`, "What a token costs, and why" and "Writes on SQLite".

**The question.** An earlier table had a show with a token at about 6,000 requests a second next to 35,000 without. That was two sessions compared, one of them run during another build. In one session the same code did 19,849 and 33,853: 1.7 times.

**What a token costs.** Trips to the database. The guard's own work (header, SHA-256, constant-time compare, expiry) is about 3 microseconds. A trip is about 130 microseconds of waiting and 70 of processor time, server and PostgreSQL together, and the framework's builder and pool add nothing to it that we could measure. Sanctum for PHP makes two trips for each request (`PersonalAccessToken::findToken`, then `$accessToken->tokenable`), and has no cache.

**Decisions.**

- **One query for the token and its user, on PostgreSQL and MySQL.** About 8% to 10% more requests for a show. On SQLite the guard keeps two queries: a query there is a function call, and `sqlx`'s SQLite driver reads a joined row slowly (about 7 microseconds a column, cause not found), which made the join 37% slower than the two. The benchmark caught this after the join was written for every database, which is why the benchmark now runs on SQLite too (`DB=sqlite`).
- **`SANCTUM_CACHE`, off by default.** The guard can remember an accepted token and its user for a number of seconds, in the process. It changes what "revoked" means, so it is opt-in and the guide lists exactly what is late and by how much. Other Rust services cache token checks the same way, with a time to live (for example [`dbrest-core`'s auth cache](https://docs.rs/dbrest-core/0.8.2/src/dbrest_core/auth/cache.rs.html) and [`zitadel`'s introspection cache](https://docs.rs/crate/zitadel/5.7.5/source/src/axum/introspection/user.rs)). A bounded map behind a lock was enough, so no cache crate was added.
- **No larger pool.** The server ran out of processor before it ran out of connections: a pool of 30 served as many requests as 10. This agrees with the usual advice that a small pool is right when the database is near ([HikariCP, About Pool Sizing](https://github.com/brettwooldridge/HikariCP/wiki/About-Pool-Sizing)).
- **SQLite's write-ahead log, as `journal_mode=wal` in `DATABASE_URL`, a task `restify:import` writes for an application on SQLite.** It made creating records about three times faster and cut the long waits. It is the owner's choice, not a silent default, because it changes the database file that the PHP application shares. It is not a provider method: an earlier `Restify::sqlite_wal()` added the pragma in the provider's `config`, but the framework runs the application's `src/config/database.rs` after every provider (`Config::discover`), and the starter's rebuilds the connections from the environment, so in a real application the call did nothing. The URL is the framework's own documented setting (`database.md`, "SQLite"), and it reaches every connection opened from that URL.
- **Not ours: a queue for SQLite's writers.** Writers that wait for each other sleep and retry, in no order, which is where the remaining long waits come from. Letting one write through at a time inside the server removed them in a trial (p99 from 54 ms to 7 ms). That belongs in the framework, where connections are handed out.

**What we can honestly claim.** A token costs one more query than no token, on PostgreSQL. Restify adds nothing to that. We did not compare with PHP on the same machine, and MySQL was not measured.

## Why the OpenAPI document is built by hand

Checked on 2 December 2026. `src/openapi.rs` builds the document with `serde_json::json!`, not with a typed OpenAPI crate.

**The requirement.** The document embeds JSON Schemas that the crate already makes as `serde_json::Value`: the inputs' `#[derive(Schema)]`, the repositories' fields, the list's parameters (shared with the MCP tools), and any `restify::Property` a user writes. They use JSON Schema 2020-12, as OpenAPI 3.1 requires: `type: ["string", "null"]`, `const`, `anyOf`, and whatever keyword a user's `Property` returns. A typed crate must carry these schemas through unchanged.

**The test.** We loaded the real document from `restify:openapi` into each crate's document type with serde, wrote it back to JSON, and compared the two. We also added one schema that uses other valid 2020-12 keywords (`$defs`, `contains`, `propertyNames`, `dependentRequired`, `unevaluatedProperties`, `if`/`then`).

| Crate | Version | Downloads (all time, last 90 days) | Last release | OpenAPI | Result |
| --- | --- | --- | --- | --- | --- |
| [`utoipa`](https://crates.io/crates/utoipa) | 6.0.0 | 70.0 M, 26.0 M | 22 Sep 2026 | 3.1 | **Refuses the document.** It can't read `{}` (any JSON, the `data` of `Output`) or `{ "const": "posts" }`. Its `Schema` enum has no variant for an arbitrary JSON Schema ([docs](https://docs.rs/utoipa/latest/utoipa/openapi/schema/enum.Schema.html)) |
| [`oas3`](https://crates.io/crates/oas3) | 0.22.0 | 2.7 M, 1.0 M | 6 May 2026 | 3.1 | **Reads today's document**, but drops empty arrays and **silently drops** all six extra keywords. Its `ObjectSchema` has fixed fields, and its catch-all keeps only `x-` keys ([docs](https://docs.rs/oas3/latest/oas3/spec/struct.ObjectSchema.html)). A user's `Property` could lose a rule without any error |
| [`openapiv3`](https://crates.io/crates/openapiv3) | 2.2.0 | 16.8 M, 4.3 M | 2 Jun 2025 | 3.0 only | **Refuses the document** (`type` as an array). "Represents the OpenAPI v3.0.x specification" ([docs](https://docs.rs/openapiv3/latest/openapiv3/)) |
| [`okapi`](https://crates.io/crates/okapi) | 0.7.0 | 2.1 M, 0.1 M | 14 Jan 2024 | 3.0 | Not tried: its schemas are `schemars` 0.8 types, and it hasn't been released in nearly three years |

Download numbers are from the crates.io API on 2 December 2026.

**What a crate would save.** Little. The parts of `openapi.rs` that a typed crate checks at compile time are the paths, operations and responses: about 280 of its 515 lines, mostly short `json!` blocks. The schemas, which are most of the risk, would still be `serde_json::Value`, or would be converted field by field and lose keywords. `oas3` would add 60 crates to the build; `utoipa` 17.

**Decision.** Keep `serde_json`. Every candidate either refuses our schemas or drops parts of them without an error. A crate is worth adopting only if it keeps every schema exactly as it is.

**What replaces the typing: a standard check.** `example/tests/openapi.rs` validates the served document against the official OpenAPI 3.1 JSON Schema (`schema-base` 2026-11-05, with the OpenAPI dialect and meta-schema 2024-11-10, from <https://spec.openapis.org/oas/>). The files are in `example/tests/openapi-3.1/`, with the OpenAPI Initiative's Apache-2.0 licence. `schema-base` checks every Schema Object in the document against JSON Schema 2020-12 too, so a malformed embedded schema fails the test. The check uses the [`jsonschema`](https://crates.io/crates/jsonschema) crate (0.64, 136 M downloads, released 2 December 2026) as a dev-dependency only, without its HTTP features, so it runs offline. The same tests also check real responses (a page with relationships, a show, a getter, a bulk create, a bulk validation error) against the document's own schemas. A malformed document now fails a standard check, not just our own. One hand-written check stays: the official schema can't tell whether a `$ref` names a component that exists, so a test still follows every `$ref`.

## Password reset and email verification use the framework's mailer, and PHP's storage (3 December 2026)

**The requirement.** Restify for PHP serves `forgotPassword`, `resetPassword` and `verify/{id}/{hash}`. A user who got a reset or verification email from the PHP application must be able to use it after the switch to Rust.

**What the framework has.** Checked in `laravel-rust` 0.1.4:

- A mailer (`laravel::mail`) with ready emails: `ResetPasswordEmail { url, token }` and `VerificationEmail { url }`, rendered from views an application can replace. Queued, and testable with `mail::fake()`.
- Signed links (`laravel::url::temporary_signed_route`) made the same way as Laravel for PHP: an HMAC-SHA256 of the full URL with the `APP_KEY` text as the key.
- `Passwords`, its own password reset. It keeps tokens in the cache and needs a session guard, so it can't read the tokens PHP keeps in `password_reset_tokens`.
- `EmailVerification`, its own verification. It needs a logged-in user and a session page.
- bcrypt hashing in PHP's `$2y$` format, and a rate limiter.

**Decision.** Use what fits, and copy PHP only where the framework would break old links:

- The emails are the framework's mailables. Restify adds no mail code of its own. An application changes the wording the framework's way, with its own view.
- Signed links are the framework's. Because they are made exactly as PHP makes them, a link PHP emailed is accepted. The cassettes prove it: the link Rust emails is the exact link PHP emailed.
- Reset tokens are stored as PHP stores them, in `password_reset_tokens`, one bcrypt-hashed token per email, with its creation time. This is the one part written in Restify (`auth/passwords.rs`), because the framework's `Passwords` can't read these rows.
- The user model doesn't need the framework's `MustVerifyEmail`. Deriving it makes the framework ask for a verification page on the session guard. An application with a session guard, as `laravel new` makes one, then stops with an error asking for that page (seen in the imported app's tests). Calling `Restify::email_verification` is the opt-in instead.
- Both are off until called, as in the rest of the crate.

**What differs from PHP.** The wording of the emails; no `PasswordReset` or `Verified` event, which the framework doesn't have; the redirect has no HTML body; the token and link lifetimes are fixed at Laravel's defaults (60 minutes).

## On `laravel-rust` 0.1.6 (3 December 2026)

Restify moved from 0.1.4 to 0.1.6, the newest release on crates.io that day. Read from the sources of 0.1.4, 0.1.5 and 0.1.6.

**One change mattered: an input transform no longer runs on an empty input.** In 0.1.4, `Request::transform_input` changed the request's input at once (`laravel-rust-http` 0.1.4, `src/http/request.rs:401`). Since 0.1.5 it does that only when the input isn't empty (`src/http/request.rs:420`, the same in 0.1.6). Its own documentation still says "Transform the input now". So for a request whose body is `{}`, the transform never runs, because the body was already read.

Restify uses `transform_input` for three things: to add the keys a full update leaves out (so `required` reports them), to make an MCP tool's arguments the input, and to set the parent's key in a nested create. With the body `{}`, `PUT` answered `200` instead of `422`. Now `Input::edit` (`restify/src/ops.rs`) checks whether the transform ran. If it didn't, the request had no input, so it had no file either, and the edited keys are read as a value, the way a bulk item is. When that value doesn't decode, such as a `null` title, it is checked with the framework's public `Rules::nested::<T>` and `Rules::validate`, as bulk writes already check their items. So the answer is the input struct's own rule and message, such as "A post needs a title.". No validation is rewritten.

Found in the framework's history: the check came in with pull request #443, "Optimize HTTP request hot path", a speed change. It looks like a regression, not a planned change. An issue for the framework is drafted, not posted.

**What stayed the same.** Nothing that Restify works around became public: the hidden functions in `restify/src/model.rs`, `PendingError` (still in the core's hidden `errors` module, so the `laravel-rust-core` dependency stays), `hash::check_login` (in the core, but not re-exported by `laravel-rust`), and a way to log a user in for one request with a token guard (`Auth::login` still needs a session guard). 0.1.5 dropped the `Send + Sync` bound on `JoinItem::Item`, and 0.1.6 put it back. `InputValue::Number` now holds an `InputNumber`, which has the `as_i64` that Restify calls.


## On `laravel-rust` 0.2.0 (4 December 2026)

Restify 0.2.0 moved from 0.1.6 to 0.2.0, the framework's first new minor version, released that day. The starter application (`laravel/rust`, branch `0.x`, tag `v0.2.0`) requires it, so a new application can't use Restify 0.1: Cargo treats 0.1 and 0.2 as incompatible, and builds two copies of the framework. Read from the framework's `docs/upgrade.md`, the comparison `v0.1.6...v0.2.0` (16 commits, 43 files) and the sources of 0.2.0.

**One breaking change, and it is mechanical.** `laravel::db::migrations!` is now declared at module level, `laravel::db::migrations!(fn migrations = "database/migrations");`, and called as `.with_migrations(migrations())`. The example app, the benchmark and the imported app follow it. Restify's own code doesn't call the macro, and `restify:import` doesn't write it.

**Behaviour changes, none of which a recording shows.** Sticky database connections are on by default (`DB_STICKY=false` turns them off). A zero `Decimal` keeps its scale, so a `DECIMAL(10,2)` zero shows `"0.00"`, as PHP's string does, instead of `"0"`. A JSON body's keys, counted with their parents, may add up to ten times the route's `LimitBody`, or the answer is `413`. The validation error lists stop at 256 KB. The 41 recordings replay as before.

**What stayed the same.** `Request::transform_input` still skips a request with no input (`laravel-rust-http` 0.2.0, `src/http/request.rs:434`), so `Input::edit` keeps its workaround. Nothing Restify works around became public: the hidden functions in `restify/src/model.rs`, `PendingError`, `hash::check_login`, and a way to log a user in for one request with a token guard (`Auth::login` still needs a session guard, `src/auth/guard.rs:486`). The test database slot is still given back before its connection closes, so the example app's `src/testing.rs` keeps `BEGIN IMMEDIATE`. `ManyToMany::attach` still inserts without checking for existing rows.
