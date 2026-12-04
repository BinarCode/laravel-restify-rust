---
name: building-apis-with-restify
description: Exposes Laravel for Rust models as JSON:API endpoints and MCP tools with Restify repositories. Use when adding or changing an API endpoint for a model, a repository under src/models/, search, filters, sorting or pagination of a list, the input that creates or updates a model through the API, API authorization, or MCP tools for AI agents.
---

# Building APIs with Restify

Restify serves a model's list, show, create, update and delete endpoints, and the matching MCP tools, from one `Repository`. You don't write handlers or routes for them.

## 1. Read the installed guides first

The `laravel-restify` crate bundles the guides for the exact version this application uses. Never guess its API from Restify for PHP.

```sh
.agents/skills/building-apis-with-restify/scripts/docs-path.sh
```

Start with `<docs>/documentation.md`, or open the guide you need:

| Task | Guide |
| --- | --- |
| Add Restify to an application | `installation.md` |
| Write or change a repository | `repositories.md` |
| What a resource shows, in which view and to whom | `fields.md` |
| Search, filters, advanced filters, sorting, grouping, global search, pagination | `filtering.md` |
| Loading related models with `?related=`, nested routes, attach, detach and sync | `relationships.md` |
| Create and update input, validation, hooks | `writing.md` |
| File and image uploads | `files.md` |
| Operations beyond CRUD, such as "publish" or "stats" | `actions.md` |
| API tokens, who may do what | `authorization.md` |
| The Sanctum token guard, and creating tokens | `sanctum.md` |
| Register, login, logout, forgot and reset password, email verification, and profile endpoints | `authentication.md` |
| Hiding soft-deleted rows | `soft-deletes.md` |
| Creating, updating or deleting many models at once | `bulk.md` |
| MCP tools for AI agents | `mcp.md` |
| Exact request and response shapes, status codes | `reference.md` |
| An OpenAPI document for API clients and SDKs | `openapi.md` |
| Testing endpoints and tools | `testing.md` |
| A compiler error or an unexpected response | `troubleshooting.md` |
| Moving a Restify for PHP application to Rust | `migrating-from-php.md` (and the `restify-migrate` skill) |

To see what the application serves right now, run `laravel restify:list` (or `cargo run -- restify:list`). Add `--json` for every repository's fields, columns and tool names.

## 2. The shape of a repository

Keep the repository in the model's file, after the model, its policy and its input structs. Re-export it from `src/models/mod.rs`.

```rust
// src/models/post.rs
use laravel::model::CreateBuilder;
use laravel::prelude::*;
use laravel::validation::Sometimes;
use restify::{Action, Field, Repository, Schema};

/// What a client sends to create a post. Only these fields can be written.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewPost {
    /// The post's headline.
    #[validate(required, max_length(255))]
    pub title: String,
    pub body: Option<String>,
}

/// What a client sends to change a post. A field left out keeps its value.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditPost {
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    pub body: Sometimes<Option<String>>,
}

pub struct PostRepository;

impl Repository for PostRepository {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    /// What a post shows, and the columns clients may search, filter and sort by.
    fn fields() -> Vec<Field<Post>> {
        vec![
            Field::new(Post::user_id).matchable(),
            Field::new(Post::title).searchable().sortable(),
            Field::new(Post::body).searchable().hide_from_index(),
            Field::new(Post::votes).matchable().sortable(),
            Field::new(Post::created_at).sortable(),
        ]
    }

    async fn creating(
        create: CreateBuilder<Post>,
        _input: &NewPost,
        request: &Request,
    ) -> laravel::Result<CreateBuilder<Post>> {
        let user: User = request.user().await?.or_abort(401)?;

        Ok(create.set(Post::user_id, user.id))
    }

    async fn authorize(action: Action, request: &Request, post: Option<&Post>) -> laravel::Result<()> {
        match (action, post) {
            (Action::AllowRestify | Action::Index | Action::Show | Action::Store, _) => Ok(()),
            (Action::Update, Some(post)) => request.authorize(PostPolicy::update, post).await,
            (Action::Delete, Some(post)) => request.authorize(PostPolicy::delete, post).await,
            _ => Err(laravel::abort(403)),
        }
    }
}
```

Register it in `src/app.rs`. `Sanctum<User>` is Restify's token guard (cargo feature `sanctum`, see `sanctum.md`); any other request guard works the same way:

```rust
.with_providers(|providers| {
    providers.add(Sanctum::<User>::new());
    providers.add(
        Restify::new()
            .authenticate(Authenticate::via::<Sanctum<User>>())
            .repository::<PostRepository>(),
    );
})
```

Restify's commands, such as `restify:install` and `restify:list`, come with the provider: until `Restify::new()` is registered there, the application says they are unknown.

## 3. Rules that prevent the usual mistakes

- **Everything is refused until `authorize` allows it.** A repository without an `authorize` method answers `403` to every request. Allow `Action::AllowRestify`, which every request is asked for first, then decide each `Action` on purpose, and end the `match` with `_ => Err(laravel::abort(403))`.
- **A response shows only the fields `Repository::fields` lists.** A new column stays private until you add `Field::new(Post::column)`. Use `hide_from_index` to keep a field out of lists, `can_see` to show it to some users, and `Field::computed` for a value that isn't a column. See `fields.md`.
- **A client can only write the fields of the input struct.** Never add an owner, a role or a flag such as `user_id` or `is_admin` to `Store` or `Update`. Set them in `creating` or `updating` from the logged-in user.
- **A `unique` rule on an update input must skip the record being changed.** Use `restify::updating::<M>(request)` in the input's `rules` function, not `ignore = route(..)`: the MCP tools have no URL. See `writing.md`, "A unique value on update".
- **A client can only search, filter and sort by the fields marked `searchable`, `matchable` and `sortable`.** A parameter for any other column is ignored, as in Restify for PHP, so it never reaches the database. Don't mark a column whose values are private. A field whose `can_see` refuses the user is ignored for them, but `hide_from_index` doesn't stop a filter from revealing a column's values.
- **Advanced filters, grouping and the global search are opt-in too.** Add an advanced filter with `Scope::advanced(Filter::select(..))`, a groupable column with `Field::groupable()`, and a repository to `/search` with `impl GlobalSearch` and `.global_search::<R>()` after `.repository::<R>()`. See `filtering.md`.
- **Declare relationships with `Related::through::<UserRepository>(Post::user, |post| &post.user)`.** It shows the related model through its repository: that repository's list fields and its `authorize`. `Related::raw(Post::tags)` shows the model as serde writes it and asks nobody, so use it only for models every client that sees the parent may see, with private columns marked `#[serde(skip)]`.
- **A relationship shown with `through` or `many` also opens nested routes**, such as `POST /posts/{id}/comments`. They need `Action::Show` on the parent, and `Action::Update` on it to write. Only `Related::many` lets clients attach, detach and sync; decide those with `Action::Attach("users")`, `Action::Detach("users")` and `Action::Sync("users")`, and read the users from `restify::relating::<User>(request)`.
- **Bulk requests are refused until `authorize` allows `Action::StoreBulk`, `Action::UpdateBulk` or `Action::DeleteBulk`.** They are separate from the single actions. Each item still goes through validation and the hooks, and one failed item saves nothing.
- **Use `Sometimes<T>` for every field of `Update`**, so a `PATCH` changes only what it sends. Use `Sometimes<Option<T>>` for a column a client may clear with `null`.
- **A file upload needs two parts.** The input struct gets a `#[fill(skip)] Sometimes<UploadedFile>` field named like the column, with the file's rules, and the repository lists the column with `Field::file` or `Field::image`. Clients send files in a `multipart/form-data` body with `POST` or `PUT`; `PATCH`, bulk requests and MCP tools can't send files. Test uploads with `laravel::storage::fake("public")` first. See `files.md`.
- **`PUT` is a full update and `PATCH` a partial one.** `PUT`, `POST /posts/{id}` and a bulk update check every field's rules, so a `required` field must be sent. `PATCH` checks only the fields it sends.
- **Gate a field only some users may write with `can_store`, `can_update` and `can_patch`**, and declare it `Sometimes<T>` in the input. `can_update` doesn't stop a `PATCH`, so a field only an admin may change needs both. A refused field is dropped, not an error. See `writing.md`.
- **Derive `Schema` on both input structs** and document their fields with doc comments. AI agents read those descriptions to decide what to send.
- **Don't write handlers or routes for a repository's endpoints.** For an operation that isn't list, show, create, update or delete, write an action (it may write) or a getter (it only reads) and list it in the repository's `actions` or `getters`. See `actions.md`. Each one needs its own `can_run`: of `Repository::authorize`, only `Action::AllowRestify` applies to it. Clients call an action with `POST /api/restify/posts/actions?action=publish-posts-action` and `{ "repositories": [ids] }`, as with Restify for PHP.
- **Scope what a user can see in `Repository::query`**, not in `authorize`, when the list itself must leave rows out.
- **AI agents get nothing until the repository sets `const MCP`.** `Some(McpTools::INDEX)` lets them list records. Turn on more with `Some(McpTools::INDEX.show(true))`, or `Some(McpTools::ALL)`. Only allow what an agent should do: the policy still applies, but every allowed operation is a tool. See `mcp.md`.

- **Before the first deploy, read `production.md`.** Restify's defaults copy PHP's, and some are open: no page size cap, tokens that never expire, rate limits per process, and CORS open to any origin.

## 4. Verify the change

- Write an HTTP test for each behaviour you changed: `app.get("/api/restify/posts").acting_as(&user)`. See `testing.md`.
- Test an MCP tool with a `tools/call` request to `/mcp/restify`, from an app in `direct` mode so each operation is its own tool, such as `posts-store-tool`. The tools run the same code as the endpoints, so one test of each rule is enough. See `testing.md`.
- If the tests run on SQLite, make each test connection wait for the previous test's, as `testing.md` ("Testing on SQLite") shows. Without it, tests fail at random with "the SQLite database is locked".
- Run `cargo test`, then `laravel restify:list` to confirm the columns and tools you expect, and `laravel restify:list --json` for the fields.
