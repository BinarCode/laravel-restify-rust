# What Restify costs

Restify is a layer on top of Laravel for Rust. What it controls is its own overhead per request and its own weight in your build. This folder measures both, against the code a developer would write by hand.

- [In short](#in-short)
- [How it's measured](#how-its-measured)
- [What the numbers can and can't tell you](#what-the-numbers-can-and-cant-tell-you)
- [Results: requests](#results-requests)
- [What a token costs, and why](#what-a-token-costs-and-why)
- [Writes on SQLite](#writes-on-sqlite)
- [Results: weight of each feature](#results-weight-of-each-feature)
- [What was changed to cut waste](#what-was-changed-to-cut-waste)
- [Running it](#running-it)

## In short

Measured on 2 December 2026, on a Mac running Docker Desktop. Read the next two sections before quoting any of this.

- **Showing or creating one record:** Restify was 4% to 12% slower than the handler written by hand. That is smaller than the run-to-run noise, so the difference couldn't be measured.
- **A page of 15 records:** about 0.2 ms slower at the median with 10 connections (0.91 ms by hand, 1.09 ms with Restify). Throughput differences were within noise.
- **A page of 100 records:** clearly slower: 42% fewer requests per second with 50 connections (9,347 by hand, 5,430 with Restify). The cause is known: Restify turns each record into a generic JSON object, so that the repository's `attributes` hook can change it, and then turns that into text. The hand-written handler writes the text straight from the typed struct.
- **The same page of 15 as an MCP tool:** about as fast as the HTTP endpoint, within noise, but it used 3 to 8 MiB more memory at peak.
- **Database queries:** the same on both sides. A page runs 2 queries (a count and the page itself, both from the framework's `paginate`), a show runs 1, a create runs 1.
- **Memory:** the server peaked at 31 to 45 MiB in every case. Restify's endpoints were within 1 MiB of the hand-written ones.
- **A Sanctum token (measured on 3 December 2026):** one more query for each request, which makes a show about 1.6 times slower and a page of 15 about 10% slower. Sanctum for PHP runs two. See [What a token costs, and why](#what-a-token-costs-and-why).
- **Weight:** the `mcp` feature adds 16 crates and 2.9 MiB to the stripped binary. The `openapi` feature adds no crates and 0.2 MiB. Turning both off saves 7.4% of the example app's stripped binary.

## How it's measured

`src/main.rs` is one server with the same posts served two ways:

- **A, the baseline:** handlers written by hand under `/api/plain/posts`, the way the framework's guides show: typed `Serialize` structs, `Post::query().paginate(..)`, route model binding for show, and `Valid<T>` with `create!` for store. They answer with the same JSON:API shape as Restify.
- **B, Restify:** a repository under `/api/restify/posts` that allows every request and has no hooks.

Neither side has middleware or authentication, so the difference between them is what Restify itself adds. The token measurements serve the same posts a second time behind the Sanctum guard, by hand under `/api/plain/token-posts` and by Restify under `/api/restify/token-posts`. Before measuring, `run.sh` checks that A and B return the same JSON for two list pages and a show, and that both answer a create with `201`.

| | |
| --- | --- |
| Load tool | [`oha`](https://github.com/hatoo/oha) 1.17.0, installed with `cargo install` into the build volume, so no image is pulled |
| Database | PostgreSQL 18 (`postgres:18-alpine`), one user, its token and 10,000 posts, emptied and seeded again before every measurement. With `DB=sqlite`, a new SQLite file in a Docker volume for every measurement, with SQLite's default settings |
| Server | Release build, `APP_ENV=production`, `LOG_LEVEL=warn`, the framework's default pool of 10 connections |
| CPUs | Each container on its own CPUs: server 0-3, load tool 4-7, PostgreSQL 8-11 |
| Each measurement | A fresh server, 3 seconds of warm-up, then 10 seconds of load. Peak memory is the server's `VmHWM` from `/proc` |
| Repeats | 3 runs of everything, at 10 and at 50 connections. The runs alternate A and B, so a slow minute hits both |
| Requests | `GET ?perPage=15`, `GET ?perPage=100`, `GET /posts/5000`, `POST` a new post, and the MCP `tools/call` of `posts-index` with `perPage: 15` |

## What the numbers can and can't tell you

The machine is a Docker Desktop VM on a Mac, with 14 virtual CPUs and 8 GB of memory, shared with everything else running on the Mac. The load tool and the database run on the same machine as the server.

- **Only compare A with B.** The absolute numbers say nothing about production. They only make sense next to each other, as a percentage.
- **Trust a difference only if it's bigger than the noise.** Each cell shows the median of 3 runs and, in brackets, the lowest and highest run. The comparison table calls a difference "measurable" only when the two medians differ by more than the larger spread of the two sides. Otherwise it says "within noise", and we don't claim a difference.
- **The noise is large.** The same hand-written page of 15 at 50 connections ran between 4,700 and 10,238 requests per second across three runs.
- **The two sessions differ.** The "before" and "after" runs were 20 minutes apart. The hand-written side, whose code didn't change, moved by up to 22% between them. So compare A and B within one session, not B across sessions.

## Results: requests

### After the changes (commit `8f97a5fc`)

Median of 3 runs, [lowest-highest].

| Scenario | Connections | Requests/s | p50 ms | p95 ms | p99 ms | Peak RSS MiB | Failed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| index100-A | 10 | 7728 [4436-8800] | 1.23 [1.09-1.24] | 1.99 [1.66-8.07] | 2.43 [2.00-14.04] | 31.9 [31.8-32.1] | 0 |
| index100-B | 10 | 5692 [4769-6120] | 1.71 [1.59-1.95] | 2.44 [2.28-3.29] | 2.92 [2.80-4.84] | 32.6 [32.5-32.7] | 0 |
| index15-A | 10 | 10271 [8938-10525] | 0.91 [0.91-1.05] | 1.52 [1.41-1.78] | 1.86 [1.68-2.23] | 31.3 [31.3-31.7] | 0 |
| index15-B | 10 | 8749 [8492-9280] | 1.09 [1.03-1.10] | 1.74 [1.64-1.90] | 2.11 [1.97-2.37] | 31.5 [31.3-31.6] | 0 |
| mcp-index15 | 10 | 8946 [8061-9385] | 1.07 [1.03-1.13] | 1.64 [1.54-2.15] | 2.01 [1.81-2.93] | 34.7 [34.1-34.7] | 0 |
| show-A | 10 | 38116 [33732-39229] | 0.25 [0.25-0.27] | 0.40 [0.36-0.47] | 0.55 [0.41-0.79] | 31.1 [30.8-31.7] | 0 |
| show-B | 10 | 36706 [29917-38727] | 0.27 [0.25-0.30] | 0.38 [0.37-0.56] | 0.45 [0.43-1.05] | 31.1 [31.0-31.5] | 0 |
| store-A | 10 | 22529 [20340-22594] | 0.44 [0.43-0.44] | 0.57 [0.56-0.67] | 0.65 [0.64-1.14] | 31.7 [31.5-32.2] | 0 |
| store-B | 10 | 21344 [21137-21460] | 0.45 [0.45-0.46] | 0.60 [0.60-0.62] | 0.71 [0.70-0.80] | 31.4 [31.4-31.5] | 0 |
| index100-A | 50 | 9347 [7578-9634] | 5.26 [5.16-6.17] | 6.14 [5.84-9.74] | 7.74 [6.24-12.99] | 38.6 [37.9-38.7] | 0 |
| index100-B | 50 | 5430 [5226-5923] | 8.92 [8.38-9.18] | 11.66 [9.65-12.48] | 14.68 [10.60-15.86] | 37.5 [37.5-38.5] | 0 |
| index15-A | 50 | 9307 [4700-10238] | 5.00 [4.83-5.72] | 7.55 [5.58-29.50] | 8.90 [6.03-41.13] | 37.6 [37.4-40.9] | 0 |
| index15-B | 50 | 10211 [9320-10247] | 4.83 [4.77-5.15] | 5.93 [5.62-7.15] | 6.83 [6.59-8.37] | 37.0 [36.2-37.2] | 0 |
| mcp-index15 | 50 | 8467 [8129-10023] | 5.56 [4.84-5.80] | 8.22 [6.21-8.89] | 9.83 [8.17-10.84] | 44.8 [44.1-45.4] | 0 |
| show-A | 50 | 35266 [33203-37737] | 1.38 [1.32-1.44] | 1.80 [1.59-2.10] | 2.34 [1.73-2.84] | 36.2 [36.0-37.3] | 0 |
| show-B | 50 | 33185 [27921-36480] | 1.47 [1.35-1.69] | 1.89 [1.70-2.70] | 2.58 [2.06-3.24] | 37.0 [36.5-38.0] | 0 |
| store-A | 50 | 21292 [16457-26219] | 1.99 [1.86-2.78] | 4.06 [2.17-4.61] | 5.02 [2.69-5.67] | 38.3 [38.0-40.9] | 0 |
| store-B | 50 | 18836 [14745-24905] | 2.22 [1.98-2.86] | 4.59 [2.20-5.76] | 6.19 [2.46-8.32] | 38.1 [37.9-41.5] | 0 |

Restify (B) compared with the hand-written handlers (A). Negative requests/s means Restify served fewer. Positive latency or memory means Restify was slower or bigger.

| Compared | Connections | Requests/s | p50 | p99 | Peak RSS |
| --- | --- | --- | --- | --- | --- |
| index15-B vs index15-A | 10 | -14.8% (within noise) | +19.3% (measurable) | +13.5% (within noise) | +0.5% (within noise) |
| index15-B vs index15-A | 50 | +9.7% (within noise) | -3.3% (within noise) | -23.3% (within noise) | -1.5% (within noise) |
| index100-B vs index100-A | 10 | -26.3% (within noise) | +39.2% (measurable) | +20.2% (within noise) | +2.3% (measurable) |
| index100-B vs index100-A | 50 | -41.9% (measurable) | +69.7% (measurable) | +89.7% (measurable) | -2.8% (measurable) |
| show-B vs show-A | 10 | -3.7% (within noise) | +6.5% (within noise) | -19.3% (within noise) | +0.0% (within noise) |
| show-B vs show-A | 50 | -5.9% (within noise) | +6.6% (within noise) | +10.2% (within noise) | +2.2% (within noise) |
| store-B vs store-A | 10 | -5.3% (within noise) | +4.3% (within noise) | +8.5% (within noise) | -0.8% (within noise) |
| store-B vs store-A | 50 | -11.5% (within noise) | +11.5% (within noise) | +23.3% (within noise) | -0.4% (within noise) |
| mcp-index15 vs index15-B | 10 | +2.3% (within noise) | -2.0% (within noise) | -4.8% (within noise) | +10.2% (measurable) |
| mcp-index15 vs index15-B | 50 | -17.1% (within noise) | +15.1% (within noise) | +44.0% (measurable) | +20.9% (measurable) |

The last two rows compare the MCP tool with Restify's own HTTP endpoint, not with A.

### Before the changes (commit `859cee8e`)

| Scenario | Connections | Requests/s | p50 ms | p95 ms | p99 ms | Peak RSS MiB | Failed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| index100-A | 10 | 8127 [6576-8839] | 1.16 [1.10-1.35] | 1.91 [1.62-2.94] | 2.58 [1.88-3.84] | 35.6 [35.4-35.6] | 0 |
| index100-B | 10 | 5276 [5214-5503] | 1.87 [1.79-1.87] | 2.55 [2.44-2.68] | 2.95 [2.82-3.22] | 37.2 [37.1-37.5] | 0 |
| index15-A | 10 | 10252 [8760-10493] | 0.93 [0.91-1.06] | 1.46 [1.42-1.87] | 1.80 [1.70-2.42] | 35.2 [34.9-35.3] | 0 |
| index15-B | 10 | 8462 [7205-9496] | 1.14 [1.02-1.23] | 1.73 [1.54-2.65] | 2.04 [1.81-3.56] | 35.2 [35.1-35.5] | 0 |
| mcp-index15 | 10 | 8924 [8821-9031] | 1.08 [1.07-1.09] | 1.65 [1.58-1.66] | 1.93 [1.86-1.99] | 37.8 [37.7-38.1] | 0 |
| show-A | 10 | 39833 [39115-40402] | 0.25 [0.24-0.25] | 0.36 [0.35-0.38] | 0.42 [0.41-0.48] | 34.3 [34.3-34.6] | 0 |
| show-B | 10 | 36190 [28450-37240] | 0.27 [0.26-0.30] | 0.40 [0.38-0.67] | 0.48 [0.44-1.28] | 34.7 [34.4-35.1] | 0 |
| store-A | 10 | 23066 [14795-23257] | 0.42 [0.42-0.57] | 0.55 [0.55-1.56] | 0.63 [0.62-2.05] | 35.4 [35.3-35.4] | 0 |
| store-B | 10 | 21098 [20438-21844] | 0.46 [0.45-0.46] | 0.62 [0.59-0.65] | 0.70 [0.67-1.09] | 35.5 [35.2-35.7] | 0 |
| index100-A | 50 | 7685 [7416-9706] | 6.46 [5.11-6.73] | 8.01 [5.87-8.12] | 8.77 [6.42-8.90] | 40.7 [40.6-40.8] | 0 |
| index100-B | 50 | 4565 [3726-4777] | 10.56 [10.12-13.44] | 14.32 [13.18-15.29] | 16.41 [14.41-16.47] | 42.5 [42.1-42.6] | 0 |
| index15-A | 50 | 10584 [8288-10826] | 4.64 [4.53-5.85] | 5.62 [5.36-7.54] | 6.61 [6.17-8.55] | 40.4 [40.3-41.2] | 0 |
| index15-B | 50 | 8084 [7935-9041] | 6.13 [5.54-6.25] | 7.69 [6.63-7.79] | 8.49 [7.36-8.74] | 41.7 [40.4-42.4] | 0 |
| mcp-index15 | 50 | 8044 [7300-9623] | 6.17 [5.16-6.85] | 7.56 [5.92-8.29] | 8.33 [6.46-9.17] | 48.0 [47.7-48.1] | 0 |
| show-A | 50 | 28984 [28052-38050] | 1.62 [1.31-1.63] | 2.58 [1.56-2.95] | 3.17 [1.69-3.55] | 40.9 [39.4-41.5] | 0 |
| show-B | 50 | 29243 [26918-33594] | 1.62 [1.43-1.70] | 2.55 [2.03-2.96] | 3.01 [2.76-3.54] | 41.2 [41.2-41.4] | 0 |
| store-A | 50 | 24247 [22806-26644] | 1.91 [1.85-1.93] | 2.91 [2.06-4.10] | 4.44 [2.27-4.87] | 41.7 [41.6-41.8] | 0 |
| store-B | 50 | 20083 [16807-24643] | 2.21 [2.00-2.52] | 3.63 [2.23-4.58] | 4.65 [2.58-5.11] | 41.7 [41.5-42.1] | 0 |

| Compared | Connections | Requests/s | p50 | p99 | Peak RSS |
| --- | --- | --- | --- | --- | --- |
| index15-B vs index15-A | 10 | -17.5% (within noise) | +23.3% (measurable) | +13.5% (within noise) | +0.0% (within noise) |
| index15-B vs index15-A | 50 | -23.6% (within noise) | +32.3% (measurable) | +28.4% (within noise) | +3.2% (within noise) |
| index100-B vs index100-A | 10 | -35.1% (measurable) | +61.2% (measurable) | +14.3% (within noise) | +4.7% (measurable) |
| index100-B vs index100-A | 50 | -40.6% (measurable) | +63.5% (measurable) | +87.2% (measurable) | +4.5% (measurable) |
| show-B vs show-A | 10 | -9.1% (within noise) | +9.8% (within noise) | +13.7% (within noise) | +1.0% (within noise) |
| show-B vs show-A | 50 | +0.9% (within noise) | +0.0% (within noise) | -5.0% (within noise) | +0.7% (within noise) |
| store-B vs store-A | 10 | -8.5% (within noise) | +9.2% (within noise) | +12.7% (within noise) | +0.5% (within noise) |
| store-B vs store-A | 50 | -17.2% (within noise) | +15.4% (within noise) | +4.7% (within noise) | -0.0% (within noise) |
| mcp-index15 vs index15-B | 10 | +5.5% (within noise) | -5.8% (within noise) | -5.4% (within noise) | +7.6% (measurable) |
| mcp-index15 vs index15-B | 50 | -0.5% (within noise) | +0.6% (within noise) | -1.9% (within noise) | +15.0% (measurable) |

### Did the changes help?

For a page of 100 at 10 connections, Restify's median went from 61% slower than A to 39% slower (p50), and its requests per second from 35% fewer to 26% fewer. At 50 connections, Restify's own throughput went from 4,565 to 5,430 requests per second (+19%, and the run ranges don't overlap), but A also went from 7,685 to 9,347 between the two sessions without any change to its code. So the gap to A stayed about the same, and we can't claim the change narrowed it at that load. One full serialization of every record on the page is gone by construction, as described below. The benchmark agrees with that but can't size it precisely on this machine.

Peak memory dropped by about 4 MiB for both A and B between the sessions, though A's code didn't change. That drop isn't from Restify's changes.

### Requests with a token (2026-12-03)

`index15-token`, `show-token` and `store-token` are the same requests as `index15-B`, `show-B` and `store-B`, but each one sends a Sanctum token, so each request also finds the token and its user. The first version of this section said that a token made a show about six times slower: `show-token` at about 6,000 requests a second next to `show-B` at about 35,000. **That was wrong.** The two numbers came from different sessions, and another build was running on the machine during the token session. Measured in one session, on a quiet machine, the same code answered 19,849 requests a second with a token and 33,853 without: 1.7 times, not six. The next section says where that goes.

## What a token costs, and why

Measured on 3 December 2026, the same way as everything above, on PostgreSQL 18 and on SQLite. "Before" is commit `a797a2d5`. "After" is the code this section describes.

### In short

- **A token costs one more trip to the database, and nothing else that matters.** Parsing the header, hashing the secret, comparing it, and checking the expiry take about 3 microseconds together. Each query takes about 130 microseconds of waiting and about 70 microseconds of processor time, on the server and in PostgreSQL together.
- **Before, a token cost two trips**, as in Sanctum for PHP: one for the token, one for its user. Now, on PostgreSQL and MySQL, one query reads both. A show with a token got 12% to 13% faster in the two sessions below, of which the hand-written side's drift between them is 3% to 4%.
- **On SQLite the two queries stay.** There a query is a function call, not a trip, and the joined query measured slower than the two.
- **Restify adds nothing for a token.** The same show by a handler written by hand, behind the same guard, is as fast (`show-token-A`).
- **What is left is the one trip**, which a guard that asks the database on every request can't avoid. An application that accepts the trade can turn on `SANCTUM_CACHE`: the guard then remembers a token for the seconds you set, and a show with a token is within 9% to 16% of a show without one.
- **Creating records on SQLite** is limited by SQLite's one writer, not by the token. SQLite's write-ahead log (`journal_mode=wal` in `DATABASE_URL`) makes it about three times faster. See [Writes on SQLite](#writes-on-sqlite).

### Where the time goes

One `GET /api/restify/token-posts/5000` with a token, at 10 connections on PostgreSQL, "before". The steps were timed inside the guard with a build that wrote a timer around each, which is not in the code. The processor time is the server's own, from `/proc`, divided by the requests.

| Step | Time | Evidence |
| --- | --- | --- |
| Read the `Authorization` header, split `id\|secret` | 0.1 µs | Timer |
| Find the token's row by id | 106 µs | Timer. `select .. from "personal_access_tokens" where "id" = $1 limit 1` in PostgreSQL's log |
| SHA-256 of the secret, compared in constant time | 0.7 µs | Timer |
| Read `SanctumConfig`, check `expires_at` and `expiration` | 0.5 µs | Timer |
| Find the user by `tokenable_id` | 100 µs | Timer. `select "users".* from "users" where "id" = $1 limit 1` in the log |
| Decide whether to write `last_used_at`, and write it once a second | 0.9 µs on average | Timer. One `update` a second in the log |
| Put the user and the token in the request | 1.1 µs | Timer |
| The show itself: one query, then the JSON | 141 to 150 µs | Timer around the handler. The same with and without a token |
| The whole request, as the client sees it (p50) | 490 µs with a token, 290 µs without | `oha` |

The two lookups are 206 of the 208 microseconds the guard takes. Every statement is prepared once per connection and reused (`execute sqlx_s_1` in the log), so nothing is parsed twice.

What one query costs was measured apart, with routes that did nothing else:

| Route | Requests/s | Server processor time per request |
| --- | --- | --- |
| No query | 131,000 | 28 µs |
| One query, written as SQL | 49,000 to 51,000 | 69 to 72 µs |
| The same through the query builder | 49,000 to 51,000 | 69 to 72 µs |
| The same through the model | 49,000 to 51,000 | 69 to 72 µs |
| The same on `sqlx` directly, without the framework | 39,000 to 41,000 | 89 to 91 µs |

So a trip to PostgreSQL costs the server about 42 microseconds of processor time, PostgreSQL about 27, and the request about 130 of waiting. The framework's query builder and models add nothing to it that this can measure, and its connection pool is cheaper than `sqlx`'s own. The cost is in talking to the database over a socket: `sqlx` and the operating system.

The server is the limit, not the database or the pool. At 10 and at 50 connections it used all 4 of its processors while PostgreSQL used about 1.2 of its 4. A pool of 30 connections served as many requests as the default 10.

### The queries of one request

Before, on every database:

```sql
select "id", "tokenable_type", "tokenable_id", "name", "token", "abilities", "expires_at", "created_at", "last_used_at"
  from "personal_access_tokens" where "id" = $1 limit 1;
select "users".* from "users" where "id" = $1 limit 1;
-- at most once a second for each token:
update "personal_access_tokens" set "last_used_at" = $1, "updated_at" = $2 where "id" = $3;
-- the show:
select "posts".* from "posts" where "posts"."id" = $1 limit 1;
```

After, on PostgreSQL and MySQL:

```sql
select "users"."id", "users"."name", .., "personal_access_tokens"."id" as "restify_token_id", ..
  from "personal_access_tokens"
  inner join "users" on "users"."id" = "personal_access_tokens"."tokenable_id"
  where "personal_access_tokens"."id" = $1 limit 1;
-- at most once a second for each token: the same update
select "posts".* from "posts" where "posts"."id" = $1 limit 1;
```

After, on SQLite: the same statements as before. With `SANCTUM_CACHE` on, on every database: the show's query alone, the `update` once a second, and the token's query again when the remembered time has passed.

Sanctum for PHP runs the two selects of "before" (`PersonalAccessToken::findToken`, then `$accessToken->tokenable` in `Guard.php`), and the update. It has no cache.

### Why SQLite keeps two queries

The first version of this change joined the tables on every database, and the measurement below caught it: on SQLite, a show with a token fell from 30,064 to 18,996 requests a second.

SQLite itself is not the reason. Run directly on the benchmark's file, the joined statement takes 4.6 microseconds and the two selects 6.7 together. The cost is in `sqlx`'s SQLite driver, measured with routes that ran each statement and nothing else, at 10 connections:

| Statement | Requests/s | Server processor time per request |
| --- | --- | --- |
| The two selects, on `sqlx` directly | 60,686 | 60 µs |
| The join with its 18 columns, on `sqlx` directly | 19,857 | 183 µs |
| The join with 18 columns, through the framework | 20,589 | 175 µs |
| The join with 10 columns | 30,468 to 31,059 | 116 to 118 µs |
| The join with 1 column | 57,235 | 63 µs |
| One table, 10 columns, no join | 56,948 to 60,848 | 57 to 61 µs |

Each column of a joined row costs about 7 microseconds there, and a column of one table costs nothing that shows. We did not find the line in `sqlx` that does it. On SQLite a query is a function call in the same process, so the join had no trip to save in the first place. The guard asks the default connection for its driver and keeps Sanctum's two queries on SQLite.

### What changed, and what each change gained

| Change | Commit | Measured |
| --- | --- | --- |
| The token and its user are read by one query, on PostgreSQL and MySQL | `01dd685a`, and the commit that keeps two on SQLite | PostgreSQL, `show-token`: 19,849 to 22,211 requests a second at 10 connections, 17,322 to 19,632 at 50, and the ranges don't overlap at 50. `show-B`, whose code didn't change, moved by 3% to 4% between the two sessions, so about 8% to 10% is the change. The server's processor time for one request went from 161-169 µs to 148-155 µs, and PostgreSQL's from 81-85 µs to 62-66 µs |
| `SANCTUM_CACHE`, off by default: the guard remembers an accepted token and its user for the seconds you set | `1e78fec2` | PostgreSQL, `show-token-cached`: 29,745 requests a second at 10 connections and 29,891 at 50, against 22,211 and 19,632 without it. That is 16% and 9% under `show-B`. SQLite: 43,416 and 42,604, against 32,280 and 27,438 |
| SQLite's write-ahead log, measured as `Restify::sqlite_wal()` (now `journal_mode=wal` in `DATABASE_URL`) | The commit that adds it | SQLite, `store-token`: 1,099 to 3,474 requests a second at 10 connections, p99 from 199 ms to 54 ms. See [Writes on SQLite](#writes-on-sqlite) |

Nothing else was found to remove. The guard does no work twice, allocates almost nothing, and Restify runs no query of its own for a user.

### What is left, and why

- **One trip for each request with a token**, on PostgreSQL and MySQL. It is what "the token is checked against the database on every request" means, and it is why a deleted token stops working at once. Sanctum for PHP makes the same promise with two trips.
- **A show with a token is still about 1.6 times a show without one**, because a show is one query and the token is a second one. A page of 15 runs two queries and builds 15 records, so there the token costs about 10%.
- **Restify's own share is the same with a token as without**: `show-token` against `show-token-A` is within noise.
- **With `SANCTUM_CACHE`, what is left is small**: a lock held for the time it takes to copy a pointer, and the SHA-256 of the secret.

### The results

Median of 3 runs, [lowest-highest]. One of the three "before" runs on PostgreSQL was disturbed by a disk scan elsewhere on the machine, which is the low end of some ranges. The medians are not affected.

PostgreSQL. "After" was measured with the join on every database, which on PostgreSQL is the code as it is now, apart from the question to the connection about its driver.

| Scenario | Connections | Before: requests/s | After: requests/s | Before: p99 ms | After: p99 ms |
| --- | --- | --- | --- | --- | --- |
| show-B (no token) | 10 | 33853 [33155-36505] | 35198 [34177-36803] | 0.52 [0.46-0.56] | 0.46 [0.45-0.50] |
| show-token | 10 | 19849 [2338-20461] | 22211 [21369-23193] | 0.92 [0.74-12.84] | 0.68 [0.66-0.72] |
| show-token-A (by hand) | 10 | not there yet | 22619 [21811-23354] | | 0.68 [0.68-0.72] |
| show-token-cached | 10 | not there yet | 29745 [28765-30959] | | 0.65 [0.55-0.72] |
| index15-B (no token) | 10 | 9601 [8583-9619] | 9809 [8749-9961] | 1.85 [1.80-3.64] | 1.74 [1.68-2.06] |
| index15-token | 10 | 8360 [6533-8405] | 8808 [8752-8899] | 1.98 [1.95-8.41] | 1.89 [1.84-1.94] |
| store-B (no token) | 10 | 19100 [10833-19507] | 19574 [18609-20424] | 0.84 [0.77-6.60] | 0.78 [0.77-1.01] |
| store-token | 10 | 13571 [6794-14197] | 15522 [14682-15666] | 1.12 [1.04-9.95] | 0.94 [0.93-1.04] |
| show-B (no token) | 50 | 31658 [5418-34408] | 32698 [32610-35201] | 2.13 [1.95-22.26] | 2.01 [1.85-2.12] |
| show-token | 50 | 17322 [15439-18027] | 19632 [19127-20144] | 5.42 [4.56-8.03] | 3.23 [3.17-3.60] |
| show-token-A (by hand) | 50 | not there yet | 20955 [19029-21620] | | 3.16 [2.89-3.99] |
| show-token-cached | 50 | not there yet | 29891 [28739-30362] | | 2.33 [2.26-2.36] |
| index15-B (no token) | 50 | 9579 [8601-10583] | 10151 [8436-10537] | 7.53 [5.92-8.33] | 6.83 [5.65-7.18] |
| index15-token | 50 | 7541 [3691-8507] | 8833 [8232-8966] | 10.36 [7.52-64.87] | 7.03 [6.78-7.89] |
| store-B (no token) | 50 | 19007 [18212-22015] | 22018 [21818-23776] | 7.46 [2.97-8.84] | 2.81 [2.50-3.61] |
| store-token | 50 | 13416 [12571-13826] | 14932 [14534-15790] | 8.70 [4.47-8.89] | 4.02 [3.82-4.41] |

SQLite, with SQLite's default settings, the file in a Docker volume. "Join" is the first version of the change, which this measurement refused. "After" is the code as it is now.

| Scenario | Connections | Before: requests/s | Join: requests/s | After: requests/s | Before: p99 ms | After: p99 ms |
| --- | --- | --- | --- | --- | --- | --- |
| show-B (no token) | 10 | 45011 [42116-48546] | 50816 [39385-50970] | 50930 [50010-51133] | 0.47 [0.42-0.51] | 0.39 [0.38-0.39] |
| show-token | 10 | 30064 [29721-31435] | 18996 [16488-19290] | 32280 [31759-32466] | 0.63 [0.61-0.63] | 0.58 [0.57-0.59] |
| show-token-cached | 10 | not there yet | 39846 [37859-42815] | 43416 [43248-43888] | | 0.44 [0.44-0.45] |
| store-B (no token) | 10 | 1162 [990-1183] | 1184 [1164-1207] | 1192 [1167-1315] | 131.02 [105.05-179.69] | 130.08 [107.22-130.67] |
| store-token | 10 | 1037 [1012-1082] | 1012 [917-1152] | 1099 [1062-1110] | 229.71 [181.13-229.78] | 198.58 [198.45-220.45] |
| store-token-wal | 10 | not there yet | 3296 [3128-3330] | 3474 [3334-3706] | | 53.81 [53.71-53.90] |
| show-B (no token) | 50 | 45439 [44044-49393] | 47832 [45445-50067] | 49984 [46393-50336] | 2.12 [1.84-2.21] | 1.81 [1.80-2.10] |
| show-token | 50 | 25587 [11317-28259] | 18562 [16725-19022] | 27438 [25956-29447] | 4.33 [3.57-22.05] | 4.06 [2.90-4.10] |
| show-token-cached | 50 | not there yet | 42363 [39778-43512] | 42604 [39676-42826] | | 2.16 [2.15-2.44] |
| store-B (no token) | 50 | 1250 [577-1373] | 1373 [1263-1385] | 1421 [1271-1450] | 88.15 [86.91-445.34] | 106.59 [78.44-137.16] |
| store-token | 50 | 1026 [995-1120] | 1023 [997-1048] | 1063 [915-1094] | 260.09 [209.39-346.10] | 221.58 [216.30-255.79] |
| store-token-wal | 50 | not there yet | 3520 [3356-3552] | 3590 [3586-3609] | | 64.53 [64.49-64.95] |

On SQLite, "before" and "after" run the same statements for a token, so `show-token` is the same within what the session moved (`show-B` moved by 10% to 13% too). No request failed, except 2 creates in "before" at 50 connections, which waited for the lock longer than `sqlx`'s 5 seconds.

**Not measured:** MySQL, on which the join is used too. The last session on PostgreSQL with the code exactly as it is now was stopped to free the machine, so the PostgreSQL "after" column is from the build one commit earlier. To measure it again:

```shell
RESTIFY_TARGET_VOLUME=restify-rust-target-bench SKIP_WEIGHT=1 \
  ONLY='^(show-A|show-B|show-token-A|show-token|show-token-cached|index15-B|index15-token|store-B|store-token)$' \
  bench/run.sh token-after
```

## Writes on SQLite

Creating a record on SQLite answers about 1,100 requests a second in this benchmark however many clients ask, and some requests wait hundreds of milliseconds. A token is not the reason: `store-B`, without one, is at 1,192. The reason is how SQLite locks, and how a waiting connection waits.

### What happens

- **One writer.** SQLite lets one connection write at a time, to the whole file. In its default journal mode, the writer must also wait until every reader has finished, and while it waits no new reader may start ([File Locking And Concurrency](https://www.sqlite.org/lockingv3.html), sections 3 and 5).
- **Whoever waits sleeps, and nobody queues.** A connection that finds the file locked sleeps and tries again, after 1, 2, 5, 10, 15, 20, 25, 25, 25, 50, 50 and then 100 milliseconds each time (`sqliteDefaultBusyCallback` in SQLite's [`main.c`](https://github.com/sqlite/sqlite/blob/master/src/main.c)), until the busy timeout has passed ([`sqlite3_busy_timeout`](https://www.sqlite.org/c3ref/busy_timeout.html)). There is no order among the waiters. With 10 connections, one of them can lose again and again: the server's log had `slow statement .. insert into "posts" .. elapsed=4.23s` for an insert that takes under a millisecond, and the slowest request of a 10-second run took 1.2 to 3.6 seconds.
- **Each commit waits for the disk.** With the default settings, a commit syncs the journal and the database. One insert alone took 0.88 ms on this machine's Docker volume, so one writer can't pass about 1,140 a second there.

### What each side sets

| | Laravel for PHP | Laravel for Rust, `sqlx` 0.9 |
| --- | --- | --- |
| Journal mode | Not set: the file's own, `DELETE` in a new file (`SQLiteConnector`, `journal_mode` is null) | Not set: the file's own (`sqlx-sqlite`, `options/mod.rs`: "Don't set `journal_mode` unless the user requested it") |
| `synchronous` | Not set: `FULL` | Not set: `FULL` |
| Busy timeout | Not set by Laravel. PHP's PDO sets 60 seconds (`pdo_sqlite`, `sqlite_driver.c`) | 5 seconds (`sqlx-sqlite`, `options/mod.rs`) |
| Transactions | `BEGIN DEFERRED` (`SQLiteConnection`) | `BEGIN` (`sqlx-core`, `transaction.rs`), which is deferred |
| Connections | One for each PHP worker, for one request at a time | A pool of 10 for the whole server (`DB_MAX_CONNECTIONS`), the same for reads and writes |

So the two sides use the same SQLite settings. Neither has a queue for writers.

### What was tried

`store-token`, on SQLite, in the same lab as the benchmark but single runs of 8 seconds, so read them as sizes, not as results:

| Settings | 10 connections | 50 connections |
| --- | --- | --- |
| The defaults | 919 requests/s, p99 230 ms, slowest 1,151 ms | 947, p99 223 ms, slowest 1,971 ms |
| A pool of 1 connection (`DB_MAX_CONNECTIONS=1`) | 984, p99 21 ms, slowest 60 ms | 1,078, p99 94 ms. But a show with a token falls from about 30,000 to 6,500 |
| The write-ahead log | 3,019 to 3,212, p99 54 ms, slowest 730 to 930 ms | 3,123 to 3,403, p99 66 to 69 ms |
| The log and a pool of 1 | 2,979, p99 8.6 ms | 3,160, p99 24.6 ms. Shows fall to about 7,000 |
| The log, and writes let through one at a time inside the server (a trial, not in the code) | 4,002, p99 7 ms, slowest 22 ms | not measured |

The write-ahead log is what helps without a cost elsewhere: readers and the writer no longer wait for each other, and a commit syncs once ([Write-Ahead Logging](https://www.sqlite.org/wal.html), sections 1 and 2.3). The long waits that remain come from writers waiting for each other by sleeping. Letting one write through at a time inside the server removes them, as the last row shows, and it is what people who run SQLite under an async pool do: one connection, or one permit, for writes, and a pool for reads (for example [`sqlx-sqlite-conn-mgr`](https://docs.rs/crate/sqlx-sqlite-conn-mgr/0.8.6/source/README.md), and the advice in [sqlx issue 853](https://github.com/launchbadge/sqlx/issues/853) to start a writing transaction with `BEGIN IMMEDIATE`).

### What Restify does

- **The guides turn the log on with `journal_mode=wal` in `DATABASE_URL`**, and `restify:import` writes a task for it for a PHP application on SQLite. The numbers were measured with `Restify::sqlite_wal()`, an earlier provider method that ran the same pragma on each new connection. It was removed because the application's own `src/config/database.rs` replaces what a provider sets on the connections, so in an application made from the starter it did nothing. The URL setting reaches every connection. The formal numbers are in the table above: 1,099 to 3,474 requests a second at 10 connections, 1,063 to 3,590 at 50, and p99 from about 200 ms to 54 and 65 ms. What it changes for the file, for the PHP application that shares it, and for backups is in [Many token requests on SQLite](../restify/docs/sanctum.md#many-token-requests-on-sqlite).
- **Not `synchronous = NORMAL`.** With the log it is faster still, and the file stays safe, but "a transaction committed in WAL mode with synchronous=NORMAL might roll back following a power loss or system crash" ([PRAGMA synchronous](https://www.sqlite.org/pragma.html#pragma_synchronous)). Losing the last writes is the application's decision, so the guide shows how and Restify doesn't do it.
- **Not a writer queue.** It belongs where connections are handed out, which is the framework: Restify can't see the writes an application makes outside its repositories, and a queue that covers only some writers doesn't remove the waits.

### Is this slower than PHP?

A run outside this benchmark put the migrated application in Docker next to the PHP application on the Mac itself, both on SQLite with default settings, creating records with a token at 10 connections: PHP 684 requests a second with p99 65 ms, Rust 431 with p99 345 ms.

The two were not on the same disk. One insert, alone, with SQLite's defaults, takes 0.235 ms on the Mac's own disk, where PHP's database was, and 0.88 ms in Docker's volume, where Rust's was. A sync is what differs: 0.04 ms on the Mac, where SQLite doesn't ask for a full flush unless `PRAGMA fullfsync` is on ([PRAGMA fullfsync](https://www.sqlite.org/pragma.html#pragma_fullfsync)), and 0.26 ms in Docker's virtual machine. So one writer could commit about 4,250 times a second on PHP's side and about 1,140 on Rust's, before either server did anything. PHP's 684 was limited by PHP: 8 workers (`pm.max_children = 8`), each busy outside the lock for most of a request, which also keeps the writers from colliding and the tail short. Rust's 431 was limited by the disk and by the sleeping waiters above.

**What was compared, and what wasn't.** This benchmark measured Rust against Rust, on one disk: SQLite's defaults against the write-ahead log. It did not measure PHP. No PHP is installed in the benchmark's image and no Rust on the Mac, so a run of both on one disk wasn't possible here. The claim "Rust is not slower than PHP at creating records on SQLite" is not proved by this benchmark. What it shows is that with the write-ahead log, which the import's task turns on for a migrated application, Rust creates 3,474 records a second on the slower of the two disks.

## Results: weight of each feature

The example app (`restify-example`), built from an empty target folder in release mode with 4 jobs. Crates are counted with `cargo tree -p restify-example -e normal --prefix none | sort -u | wc -l`. Each build ran once, so build times are within about ±10 seconds of noise: the `openapi` build was faster than the build with no features at all.

| Features | Crates | Clean release build | Binary | Stripped |
| --- | --- | --- | --- | --- |
| default (`mcp`, `openapi`) | 456 | 114 s | 58.71 MiB (61,558,720 bytes) | 40.41 MiB (42,370,368 bytes) |
| none | 440 | 102 s | 54.24 MiB (56,871,888 bytes) | 37.41 MiB (39,223,104 bytes) |
| `mcp` | 456 | 110 s | 58.55 MiB (61,397,608 bytes) | 40.28 MiB (42,239,296 bytes) |
| `openapi` | 440 | 99 s | 54.48 MiB (57,125,304 bytes) | 37.59 MiB (39,419,712 bytes) |

- `mcp` adds 16 crates (`rmcp` and what it needs) and 2.88 MiB to the stripped binary.
- `openapi` adds no crates and 0.19 MiB.
- Most of the binary is the framework, its two database drivers and the example app itself. Restify's share without either feature wasn't measured separately.

## What was changed to cut waste

Each suspect was checked by reading the code. Only what was real was changed.

| Suspect | Real? | What changed |
| --- | --- | --- |
| A page serialized its records twice | **Yes.** `collection` turned the whole paginator into JSON, records included, just to read `from`, `to` and `path` from it | It now reads them from a copy of the paginator with its records left out (`page.map(\|_\| ())`). One line |
| The OpenAPI document rebuilt on every request | **Yes** | It's built once, the first time it's asked for, as a container singleton. The endpoint sends the ready JSON bytes |
| The MCP tool list and schemas rebuilt per request | **Yes.** `tools/list` deep-copied every schema. rmcp also asks for a tool's definition on every call that uses the 2026 protocol headers | The definitions are built once when the server starts. Copying one is now cheap, because rmcp keeps the schema behind an `Arc` |
| An MCP call copied the request's headers | **Yes** | The call takes the request's parts out of rmcp's context instead of cloning them |
| The declared relationships built on every show and list | **Yes**, even when the request named none | They're built only when the request has `?related=` |
| `search()`, `matches()`, `sort()`, `actions()`, `getters()` rebuilt per request | **Yes, but small and not changed.** They're only built when the request uses them, such as a `?sort=`. Each is a few small allocations, next to the hundreds a JSON response makes. Rust has no generic statics, so caching them per repository type would need a type-keyed map behind a lock, or threading a cache through every operation. That's noticeably more code for a gain this benchmark couldn't see | Nothing |
| Each record turned into a JSON tree, then into text | **Yes, and it's the main remaining cost** of a page of 100 | Not changed. The `attributes` hook takes the record's fields as a mutable map, so the tree is the hook's input. Skipping it would need a second code path for repositories without the hook. That isn't worth it until someone needs pages of 100 at high load |
| Extra database queries | **No.** Both sides run the same queries | Nothing |

Two things are outside Restify:

- `serde_json`'s `preserve_order` feature is switched on by the framework (`laravel-rust`'s `database` feature). It makes every JSON object an ordered map, which costs a little more to build.
- An MCP tool result carries the JSON twice, as `structuredContent` and as text in `content`. That's what the protocol asks for, and rmcp does it.

## Running it

```shell
RESTIFY_TARGET_VOLUME=restify-rust-target-bench bench/run.sh after
```

This builds the server, installs `oha` into the build volume if it's missing, runs every measurement, prints the tables, then measures the weight of each feature combination with `weight.sh`. Results go to `bench/results/<label>/`, which Git ignores. The load part takes about 20 minutes and the weight part about 8. Settings are at the top of `run.sh`, such as `RUNS=5` or `SKIP_WEIGHT=1`.

| Setting | Does |
| --- | --- |
| `DB=sqlite` | Measures on SQLite. The default is `postgres` |
| `ONLY='show'` | Keeps the scenarios whose names match the regular expression |
| `NAME=mine` | Names the containers `restify-mine-server` and `restify-pg-mine`, so that two runs on one machine don't remove each other's. The default is `bench` |
| `BINARY=/target/bench/restify-bench-before` | Measures a server that an earlier run built and left in the build volume, without building. This is how "before" and "after" run in one session |

A scenario's name sets the server up: one that ends in `-cached` runs with `SANCTUM_CACHE=30`, and one that ends in `-wal`, on SQLite only, with `journal_mode=wal` added to `DATABASE_URL`.

It removes its containers and network when it ends. It keeps the build volume, which holds the build and `oha`, for the next run. Remove it when you're done:

```shell
docker volume rm restify-rust-target-bench
```
