# The Restify for Laravel for Rust website

The home page is a short film, drawn in WebGL and driven by scrolling. Everything there is to read is on a second page and in the guides, which stand on the same dark stage as the film. It is plain static files: no framework, and no build step needed to serve it.

## Preview it

```shell
cd site
python3 -m http.server 8000
```

Then open <http://localhost:8000>. Opening `index.html` straight from disk won't work, because browsers block ES modules on `file://`.

| Address | What it is |
| --- | --- |
| `/` | The film |
| `/read.html` | The same, in words: examples, rules, the PHP recordings, the benchmark, where it stands, the guides and the FAQ |
| `/docs/` | The map of the guides, in five shelves, with a filter over their titles and headings |
| `/docs/*.html` | One page per guide |
| `/?film` | The film, also for a visitor who asked the system for less motion |
| `/?q=2`, `/?q=1` | The film with its quality fixed: with bloom, or without. For testing |

## The film

Ten shots. Each holds the screen with one title and one line under it. Scrolling, the arrow keys, Space, Page Up and Down, Home and End move between them, and so do the ten marks on the right edge.

| Shot | Title | What is on screen |
| --- | --- | --- |
| 1 | One definition. | A dark slab with the README's `PostRepository` on it as light, alone under one lamp |
| 2 | Three interfaces. | The slab lies back, and a three-leaf screen opens behind it: the HTTP answer, the OpenAPI operation, the MCP tool and its result |
| 3 | One rule guards all three. | Requests cross one line on the floor as streaks of light, from two places: a person and an AI agent. Some stop at the line |
| 4 | Build a new backend. | Three numbered commands as text: create the application, `cargo add laravel-restify` with the line that registers the provider in `src/app.rs` (Restify's commands come with it), `restify:install`, and what that command writes for a coding agent |
| 5 | One file per model. | A window of code as text: the comments repository of the example application, written from the top |
| 6 | The whole API, served. | What that file serves, as branches of one line: its endpoints, the OpenAPI document and its MCP tools, with links to the guides for bulk requests, actions, nested routes and uploads |
| 7 | Move a PHP app. | Three numbered commands as text: install the Composer package and `restify:rust-install` in the PHP application (or type `/restify-migrate` in Claude Code), `restify:import` of its manifest, and `cargo test --test restify_parity`, with a link to the whole guide |
| 8 | Recorded in PHP. Replayed in Rust. | Two traces of 697 bars, grouped as the 41 recordings are, slide over each other and become one |
| 9 | 45 MiB | Four pairs of beams, one per kind of request (show, create, a page of 15, a page of 100), whose lengths are the server's peak memory at 50 connections, by hand and with Restify. Each Restify beam comes down onto its pair. A scale under them ends at 45 MiB, the highest peak of any test |
| 10 | Restify for Laravel for Rust | The whole set from far, one line that says where it is, and the links to read more and to the repository on GitHub |

Shots 4 to 6 show what building a new backend looks like, and shot 7 how to move a PHP application. They are the only shots with something to read: each has a panel of real text (`.panel` in `index.html`) over the set, which is seen from far and dimmed. Every code sample in them can be selected and copied. "Build a backend", in the bar at the top, leads to shot 4 from the first screen.

Shot 3 has the one thing to touch: a button that removes `authorize()`. Every request then stops at the line, the HTTP answer and the tool's result become the `403` Restify for PHP gives, and the definition on the slab loses its method. The button puts it back.

The text on the slab and the screen is not decoration. `js/exhibit/model.js` produces it from the rules the guides state, and the reading page shows the same four documents as text.

### Who gets the film

The inline script at the top of `index.html` decides before anything is drawn. A browser without WebGL 2, or a visitor who asked for less motion, is sent to `read.html`. So is a browser without JavaScript, by a `<noscript>` refresh. The film's page holds no hidden paragraphs for crawlers: its text is the ten titles and the four panels, and it links to the reading page and the guides. The reading page's first chapter, "Build a new backend", says what shots 4 to 6 say, and its "From PHP" chapter what shot 7 says.

The film measures its own frame time. When frames are slow it first drops to one pixel per CSS pixel, then turns off the bloom and the finishing pass. It stops drawing while the tab is hidden.

## The pages to read

The reading page and the guides use the film's palette, type, lamp and grain, from `base.css`. One bar is at the top of every page: the name on the left, which leads to the film, and "The film", "Read" and "Docs" on the right (on the film itself: "Build a backend", "Read instead" and "Docs").

- **The reading page** opens with the film's two titles and a form that changes the definition: the definition stays on the left, and a tab picks which of the three interfaces is beside it. Each chapter after it is a scene: its number, its title, and a small picture of the film's matching shot (`scenes/*.svg`, which hold still for a visitor who asked for less motion). The marks on the right edge are the chapters, as the film's are its shots.
- **A guide's page** has the list of all guides on the left, with a filter (press `/`) over every title and heading; the guide's own headings on the right, with the one being read marked; a link on each heading; and the guides before and after it at the bottom. In a narrow window the list is a drawer.
- **Every code sample** is a window with its language and, with JavaScript, a button that copies it.

Without JavaScript every page is complete: the form, the filter, the copy buttons and the drawer are the only things missing, and the list of guides follows the text instead.

## Files

| Path | What it is |
| --- | --- |
| `base.css` | The palette, the three typefaces, the look of a code sample and the bar at the top, for every page. No other file names a colour or a font, but for the standalone pictures (`scenes/`, `og.svg`, `favicon.svg`) |
| `index.html`, `film.css` | The film's page: meta tags, JSON-LD, the ten titles, the panels of shots 4 to 7, the corner links and the progress marks |
| `js/film/film.js` | Plays it: the camera of each shot, and what each part of the picture does at each moment |
| `js/film/timeline.js` | Turns the scroll position into a position in the film; titles, progress marks, keys |
| `js/film/stage.js` | Renderer, camera, bloom, grain and vignette, and the quality it gives up when frames are slow |
| `js/film/world.js` | The main set: floor, light, haze, the slab and the three-leaf screen |
| `js/film/traffic.js` | Shot 3: the requests and the line |
| `js/film/traces.js` | Shots 8 and 9: the two traces, and the beams of peak memory |
| `js/film/type.js` | Code and labels painted on a canvas and shown as light |
| `read.html`, `js/read.js` | The reading page, and its form that changes the definition |
| `site.css` | The look of the reading page and of the guides |
| `js/site.js` | For both, and for the film's panels: the copy buttons, the mark of where the reader is, and chapters coming into focus |
| `js/docs.js` | For the guides: the filter and the drawer |
| `scenes/*.svg` | The small pictures of the film's shots, drawn and animated in SVG. `build.svg` is the picture of shots 4 to 6. `beams.svg` uses the figures of `MEMORY` in `js/film/traces.js` |
| `js/exhibit/model.js` | The rules: from a definition and a request to the four documents. The film and the reading page both use it |
| `js/exhibit/text.js`, `controls.js`, `panels.js` | Colouring and layout of the documents; the reading page's form and its four text panels |
| `vendor/three/` | three.js and the ten add-on files the film uses, copied in so the site makes no requests to other sites |
| `.gitignore` | Keeps `vendor/` in Git: the repository's own `.gitignore` ignores folders of that name |
| `docs/*.md`, `docs/*.html` | Copies of the crate's guides, as Markdown and as pages, and `index.html`, the map of them. Made by the script |
| `docs/search.json` | Every guide's title, summary and headings, for the filter. Made by the script |
| `llms.txt` | A short guide to the project for AI tools ([llmstxt.org](https://llmstxt.org)). The "Key facts" are written by hand |
| `llms-full.txt`, `robots.txt`, `sitemap.xml` | Made by the script |
| `og.svg`, `og.png` | The social image. `og.png` is `og.svg` rendered at 1200 by 630 |
| `favicon.svg` | The tab icon |
| `content/contract.json` | The example requests and answers of the reading page's "Rules" chapter and its endpoint tables, with the guide each comes from |
| `tools/build.py` | Rebuilds everything that comes from the guides and the contract (below) |
| `tools/pages.py` | Its templates: a guide's page and the map, and `GROUPS`, the shelf each guide is on |
| `tools/contract.py`, `tools/markdown.py`, `tools/highlight.py` | Its other parts: the contract blocks, Markdown as HTML, coloured code |

## Rebuild after the guides change

```shell
python3 site/tools/build.py
```

It needs only Python 3. It rewrites:

- every code sample in `read.html`. Each `<code data-source="docs/x.md" data-has="some text">` is filled with the first fenced block of that guide that contains the text. A sample is named by its text, not by its position, so it survives a guide gaining or losing blocks. When no block contains the text, the script stops and names the guide and the text;
- every part of `read.html` between `<!-- contract:NAME -->` and `<!-- /contract:NAME -->`, from `content/contract.json`;
- the list of guides in `read.html` and in `llms.txt`, from the crate's `docs/documentation.md`. A guide that index doesn't list yet is added at the end, so none is left off the site;
- the FAQ JSON-LD in `read.html`, copied from the visible FAQ;
- `RECORDINGS` in `js/film/traces.js`, the number of requests in each recording of `oracle/cassettes/`, which the film draws one bar for;
- `docs/` (the guides, their map and `search.json`), `llms-full.txt`, `sitemap.xml` and `robots.txt`.

A new guide appears on the "Building" shelf until `GROUPS` in `tools/pages.py` names it.

The script also counts the recordings and their requests in `oracle/cassettes/`, and stops when `index.html`, `read.html`, `llms.txt`, this file, the repository's `README.md` or `CHANGELOG.md` states another number. It names the file and the text to correct.

These are written by hand and need a look when the crate changes:

| What | Where | Source |
| --- | --- | --- |
| The commands, the repository and what it serves, in "Build a new backend" | Shots 4 to 6 in `index.html`, the "Start" chapter of `read.html` (its two commands from the installation guide are filled by the script), "Building a new backend" in `llms.txt` | `laravel new my-api --rust`: `restify/docs/migrating-from-php.md`. The other commands: `restify/docs/installation.md`. The code: `example/src/models/comment.rs`, without its comments, `fields_for` and `creating`; every line shown must be a line of that file. The endpoints: `restify/docs/reference.md`. The tool names: `restify/docs/mcp.md` |
| The rules behind the four documents | `js/exhibit/model.js` | The guides it names in its first comment |
| The number of recordings and of requests | The title of shot 8, the "From PHP" chapter (its three large figures too), the FAQ of `read.html`, `llms.txt`. The script checks them | `oracle/cassettes/` |
| The documented differences from PHP | The "From PHP" chapter | `oracle/divergences.json` and the `replay_except` lists in `example/tests/oracle_*.rs` |
| The benchmark figures | `MEMORY` and `PEAK` in `js/film/traces.js`, the title of shot 9, the "Measured" chapter (its three large figures too) and the FAQ of `read.html`, `scenes/beams.svg`, `llms.txt` | `bench/README.md` |
| The line counts of the "Measured" chapter | The "Measured" chapter, `llms.txt` | `bench/src/main.rs`: the `mod plain { .. }` block (135 lines), the `BenchPosts` struct and its `impl` (33), the `NewPost` struct both use (11) |

To render `og.png` again, open `og.svg` in a browser window of 1200 by 630 and save a screenshot. It uses system fonts, so it looks a little different on each system.

## The site's address

The address is set in one place: `ORIGIN` at the top of `tools/build.py`. It is `https://laravel-restify.com/rust`. To move the site, change it and run the script. It updates every absolute URL in `index.html`, `read.html`, the pages under `docs/`, `sitemap.xml` and `robots.txt`. `llms.txt` uses relative links, so it needs no change.

## Deploying

The site is served by Cloudflare at <https://laravel-restify.com/rust/>, beside the documentation of Restify for PHP at the same domain. A push to `main` that changes `site/` deploys it: `.github/workflows/site.yml` runs `bin/deploy-site`, which copies `site/` without `tools/` and this file to `dist/rust/` and uploads it with `wrangler deploy`. `wrangler.toml` at the root of the repository names the two routes, `/rust` and `/rust/*`.

Every file is served under the address it has in the pages, the sitemap and the canonical links, with no redirect. `tools/worker.js` answers the rest: a folder gets its `index.html`, `/rust` and a page asked for without `.html` are redirected, and anything else is a `404`.

## Third-party files

three.js 0.187.0, MIT licence (`vendor/three/LICENSE`), as the npm package has them:

- `build/three.module.js` and `build/three.core.js`, saved in `vendor/three/`. The package has no official minified build at this version, so they are unminified, about 2.1 MB together;
- from `examples/jsm/`, saved under `vendor/three/addons/` with the same paths: `postprocessing/EffectComposer.js`, `RenderPass.js`, `ShaderPass.js`, `UnrealBloomPass.js`, `OutputPass.js`, `Pass.js` and `MaskPass.js`, and `shaders/CopyShader.js`, `LuminosityHighPassShader.js` and `OutputShader.js`. About 48 kB together.

Only the film downloads them. The reading page and the guides use no library: their pictures are SVG and their motion is CSS.

There are no web fonts. The titles use the system's serif (New York on Apple systems, then Iowan Old Style, Palatino or Georgia), labels its sans-serif, and code its monospace.

## Where each claim comes from

Paths are relative to the repository root.

| Claim | Source |
| --- | --- |
| One repository serves endpoints, an OpenAPI document and MCP tools with the same rules | `restify/README.md`, `restify/docs/documentation.md` |
| The definition on the slab, and the whole example on the reading page | `restify/README.md` |
| What each mark on a field does; an unlisted column is never shown | `restify/docs/fields.md`, `restify/docs/filtering.md` |
| A list ignores a search, filter or sort that no field is marked for, as PHP does; the default order | `restify/docs/filtering.md` |
| Closed by default: `403` until `authorize` allows it; the three `403` messages; `meta.authorizedTo*` | `restify/docs/authorization.md` |
| Statuses, the page, the `Location` header of a create, the `401` and `404` bodies | `restify/docs/reference.md`, `restify/docs/writing.md` |
| A tool's result: `isError`, `structuredContent`, the same status and messages | `restify/docs/mcp.md` |
| The parameters of the OpenAPI operation and the tool, and their descriptions | `restify/src/query/schema.rs`, `restify/docs/openapi.md` |
| 41 recordings, 697 requests, replayed on SQLite, PostgreSQL, MySQL and MariaDB; the documented differences | `oracle/cassettes/`, `oracle/divergences.json`, the `replay_except` lists in `example/tests/oracle_*.rs` |
| Every benchmark figure, and what was not measured | `bench/README.md` |
| The line counts of the benchmark's two sides | `bench/src/main.rs` |
| Version 0.2 on `laravel-rust` 0.2 (0.1 on 0.1); on crates.io and Packagist; the repository on GitHub | `Cargo.toml`, `composer.json`, `AGENTS.md` ("Status and open decisions") |
| Rust 1.99 or later; `cargo add laravel-restify` | `restify/docs/installation.md` |
| `laravel new my-api --rust` creates the application | `restify/docs/installation.md` ("Creating the application"), `restify/docs/migrating-from-php.md` ("Create the Rust application") |
| What `restify:install` writes | `restify/docs/installation.md` ("Installing the agent skill"), `restify/src/console.rs` |
| The comments repository, its endpoints and its two MCP tools | `example/src/models/comment.rs`, `restify/docs/reference.md`, `restify/docs/mcp.md` |
| Made by BinarCode, who also make Restify for Laravel in PHP | The PHP package's `composer.json` |

The site compares Restify only with the same endpoints written by hand on the same framework. It has no figures against PHP or other frameworks, no download or star counts, and no quotes from users.

The film and the reading page state what the benchmark measured to be good: the server's memory, and no measurable difference for showing or creating one record. They don't claim that Restify adds nothing in general. The full results, the slower ones included, are in `bench/README.md`, and the "Measured" chapter points there.
