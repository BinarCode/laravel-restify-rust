//! What a PHP application uses that Restify for Rust doesn't serve the same way yet.
//!
//! `restify:import --check` prints this list without generating anything, so the owner learns
//! before the migration starts whether their application is a good fit. `MIGRATION.md` repeats it.
//! Everything here comes from the manifest. Keep it in step with the guides' limits (`docs/migrating-from-php.md`).

use crate::import::manifest::{Manifest, Toggle};
use crate::import::names::{basename, code};

/// One thing the PHP application uses that isn't supported yet.
#[derive(Debug)]
pub(crate) struct Unsupported {
    pub what: String,
    /// Where the manifest found it, such as `posts` or `config('restify.middleware')`.
    pub where_: String,
    pub why: String,
}

/// The middleware every Restify application has, which the generated provider covers.
pub(crate) const KNOWN_MIDDLEWARE: [&str; 4] = [
    "api",
    "auth:sanctum",
    "Binaryk\\LaravelRestify\\Http\\Middleware\\DispatchRestifyStartingEvent",
    "Binaryk\\LaravelRestify\\Http\\Middleware\\AuthorizeRestify",
];

/// The relation kinds Restify can show with `?related=`.
pub(crate) const SUPPORTED_RELATIONS: [&str; 7] = [
    "BelongsTo",
    "HasOne",
    "HasMany",
    "BelongsToMany",
    "MorphMany",
    "MorphOne",
    "MorphToMany",
];

/// The field classes the import translates.
const FIELD_CLASSES: [&str; 1] = ["Field"];

/// The relation field classes `related()` may hold.
const RELATION_FIELDS: [&str; 7] = [
    "BelongsTo",
    "HasOne",
    "HasMany",
    "BelongsToMany",
    "MorphToMany",
    "MorphMany",
    "MorphOne",
];

/// Lists what the application uses that isn't supported yet.
pub(crate) fn unsupported(manifest: &Manifest) -> Vec<Unsupported> {
    let mut found = Vec::new();
    let mut add = |what: String, where_: &str, why: &str| {
        found.push(Unsupported {
            what,
            where_: where_.to_owned(),
            why: why.to_owned(),
        });
    };

    for middleware in manifest.middleware() {
        if !KNOWN_MIDDLEWARE.contains(&middleware) {
            add(
                format!("the middleware {}", code(middleware)),
                "config('restify.middleware')",
                if middleware.starts_with("auth:") {
                    "Only `auth:sanctum` has a guard here (`restify::auth::Sanctum`). The import writes a stub \
                     middleware that answers `501` to every request, so the API is never open without a login, until \
                     a request guard is written by hand (the framework's `authentication.md`)."
                } else {
                    "The import writes a stub middleware that answers `501` to every request until its code is \
                     translated (the framework's `middleware.md`)."
                },
            );
        }
    }

    let hashing = manifest.app.hashing.driver.as_str();
    if !hashing.is_empty() && hashing != "bcrypt" {
        add(
            format!("password hashing with {}", code(hashing)),
            "config('hashing.driver')",
            "The framework verifies bcrypt hashes only, so stored passwords wouldn't log in.",
        );
    }

    if manifest.app.sanctum.as_ref().is_some_and(|sanctum| sanctum.stateful) {
        add(
            "session logins of single-page apps (Sanctum's `statefulApi()`)".to_owned(),
            "the `api` middleware group",
            "Restify for Rust reads bearer tokens only. A browser app that logs in with Sanctum's session cookie gets \
             `401` (`sanctum.md`, \"Bearer tokens only\").",
        );
    }
    if let Some(user) = manifest.user_model()
        && user.key.key_type.as_deref().is_some_and(|key_type| key_type != "int")
    {
        add(
            format!(
                "the user model's {} key",
                code(user.key.key_type.as_deref().unwrap_or_default())
            ),
            &user.class,
            "Sanctum's `tokenable_id` is read as an integer, so a user with a UUID or another text key can't log in \
             with a token.",
        );
    }
    for model in manifest.models.iter().filter(|model| model.is_app_model()) {
        for (short, why) in [
            (
                "HasActionLogs",
                "Action logs aren't written: the framework doesn't track which columns a write changed.",
            ),
            (
                "Searchable",
                "Laravel Scout isn't used: `?search=` runs the database search on the repository's searchable \
                 columns.",
            ),
        ] {
            if model.traits.iter().any(|class| basename(class) == short) {
                add(format!("the trait `{short}`"), &model.class, why);
            }
        }
    }
    if manifest.app.routes.iter().any(|route| route.uri.contains("graphql")) {
        add(
            "GraphQL".to_owned(),
            "the routes",
            "Restify for Rust serves JSON:API and MCP only.",
        );
    }

    let config = &manifest.app.config;
    for (pointer, what) in [
        ("/repositories/cache/enabled", "repository caching"),
        (
            "/search/use_joins_for_belongs_to",
            "searching belongs-to columns with joins",
        ),
        (
            "/sort/use_joins_for_belongs_to",
            "sorting by belongs-to columns with joins",
        ),
        ("/cache/policies/enabled", "policy caching"),
    ] {
        if config.pointer(pointer).and_then(serde_json::Value::as_bool) == Some(true) {
            add(
                what.to_owned(),
                &format!("config('restify{}')", pointer.replace('/', ".")),
                "Not served. Answers are the same without it, unless PHP's cache answered stale data.",
            );
        }
    }

    for repository in &manifest.repositories {
        let at = repository.uri_key.as_str();

        let prefix = repository
            .statics("prefix")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if !prefix.trim_matches('/').is_empty() && crate::import::routing::prefix(repository).is_none() {
            add(
                format!("the prefix {}", code(prefix)),
                at,
                "Restify for Rust serves a repository's own prefix inside the `api` group only, such as `api/v1`.",
            );
        }
        // `$id` names the attribute PHP shows as each resource's `id`, and `$with` the relationships
        // its list loads and shows. The import translates neither.
        if let Some(id) = repository.statics("id").and_then(serde_json::Value::as_str)
            && id != "id"
        {
            add(
                format!("`$id = {}`", code(id)),
                at,
                "Restify for Rust shows the model's primary key as each resource's `id`. Clients that read PHP's `id` \
                 get a different value.",
            );
        }
        if repository
            .statics("with")
            .is_some_and(|with| with.as_array().is_some_and(|with| !with.is_empty()))
        {
            add(
                "`$with`".to_owned(),
                at,
                "PHP's list loads and shows these relationships on every request. Rust shows a relationship only \
                 when the client asks for it with `?related=`.",
            );
        }
        if let Some(model) = manifest.model(&repository.model)
            && crate::import::repository::global_scope(manifest, model).is_some()
        {
            add(
                format!("a global scope on {}", code(basename(&model.class))),
                at,
                "PHP hides some rows of the model from every query. The import can't translate the scope's code, so the \
                 repository's `query()` stub shows no rows until its task translates the scope.",
            );
        }
        for name in ["attachers", "detachers"] {
            if !repository.static_strings(name).is_empty() || repository.statics(name).is_some_and(|v| v.is_object()) {
                add(
                    format!("`${name}`"),
                    at,
                    "Custom attach and detach callbacks aren't served. Restify for Rust attaches and detaches with \
                     the relationship itself; the stub refuses until the task decides.",
                );
            }
        }

        for field in &repository.fields {
            let class = basename(&field.class);
            if class == "Base64File" {
                add(
                    format!("the file field {} (Base64File)", code(&field.key)),
                    at,
                    "A file sent as base64 text isn't translated. `Field::file` takes a file sent in a \
                     `multipart/form-data` body; decode the text in the `creating` and `updating` hooks instead.",
                );
            } else if matches!(class, "File" | "Image") {
                let path_column = manifest
                    .model(&repository.model)
                    .and_then(|model| {
                        let column = model.column(field.attribute())?;
                        Some(crate::import::columns::of(model, column, &manifest.app.database))
                    })
                    .is_some_and(|ty| ty.base == crate::import::columns::Base::Text && ty.nullable);
                if field.file.is_none() || !path_column {
                    add(
                        format!("the file field {}", code(&field.key)),
                        at,
                        "`Field::file` and `Field::image` keep the file's path in a nullable text column of the \
                         model, and this field has none. Add one in a migration, or write the field by hand.",
                    );
                }
            } else if !FIELD_CLASSES.contains(&class) {
                add(
                    format!("the field class {} ({})", code(class), code(&field.key)),
                    at,
                    "Only plain `field()` fields are translated. Relation fields in `fields()` and other field classes \
                     need code written by hand.",
                );
            }
            if matches!(field.hidden, Toggle::Dynamic(_)) {
                add(
                    format!("`hidden(fn ..)` on {}", code(&field.key)),
                    at,
                    "A field hidden by a closure gets a stub gate that refuses, for showing it and for writing it, \
                     until its task translates the closure. Until then no client sees or sends the field.",
                );
            }
        }

        for entry in &repository.related {
            let class = entry.field.as_ref().map(|field| basename(&field.class));
            let relation = manifest
                .model(&repository.model)
                .and_then(|model| model.relation(entry.relation.as_deref().unwrap_or(&entry.key)));
            let kind = relation.map(|relation| relation.kind.as_str());

            let inverse = relation.is_some_and(crate::import::model::is_inverse);
            if entry.kind == "callback" || entry.using.is_some() {
                add(
                    format!("the related entry {} built by a closure", code(&entry.key)),
                    at,
                    "Restify loads relationships declared on the model only.",
                );
            } else if kind == Some("MorphTo") {
                add(
                    format!("the relationship {} (MorphTo)", code(&entry.key)),
                    at,
                    "A morph-to relationship can't be shown with `?related=` yet: it points at a different model for \
                     each row. The model still declares it, so writes through the parent's nested routes work.",
                );
            } else if inverse {
                add(
                    format!("the relationship {} (MorphedByMany)", code(&entry.key)),
                    at,
                    "The import doesn't declare the inverse side of a polymorphic many-to-many. Restify serves it: \
                     declare it on the model with `#[morphed_by_many]` and list it with `Related::many` \
                     (`relationships.md`). Its task says where.",
                );
            } else if class.is_some_and(|class| !RELATION_FIELDS.contains(&class))
                || kind.is_some_and(|kind| !SUPPORTED_RELATIONS.contains(&kind))
            {
                add(
                    format!(
                        "the relationship {} ({})",
                        code(&entry.key),
                        code(kind.or(class).unwrap_or("unknown"))
                    ),
                    at,
                    "Through relationships can't be shown with `?related=` yet (`relationships.md`).",
                );
            }
            let closures: Vec<&str> = [
                "can_attach",
                "can_detach",
                "can_sync",
                "attach_callback",
                "detach_callback",
            ]
            .into_iter()
            .filter(|name| {
                entry
                    .field
                    .as_ref()
                    .is_some_and(|field| field.callbacks.contains_key(*name))
            })
            .collect();
            if !closures.is_empty() {
                add(
                    format!("attach closures on {} ({})", code(&entry.key), closures.join(", ")),
                    at,
                    "Restify for Rust asks only `authorize` before an attach, a detach or a sync, and attaches with the \
                     relationship itself. A task moves the decision into `authorize`; custom attach code isn't served.",
                );
            }
        }

        if let Some(model) = manifest.model(&repository.model) {
            for conflict in crate::import::repository::listing_conflicts(model, repository) {
                add(
                    format!("the order of the filters ({conflict})"),
                    at,
                    "`GET /filters` lists the matches and the sorts in the order of `fields()`, then the custom \
                     ones (`Repository::scopes`), so it can't keep PHP's order here. A client that reads the list \
                     by name isn't affected.",
                );
            }
        }

        for method in repository
            .methods
            .iter()
            .filter(|method| method.overrides && !method.does_nothing())
        {
            if !crate::import::repository::TRANSLATED_METHODS.contains(&method.name.as_str()) {
                add(
                    format!("the overridden method {}", code(&method.name)),
                    at,
                    "Restify for Rust has no hook with this name. Its task in `MIGRATION.md` says what to do.",
                );
            }
        }
    }

    let servers = &manifest.app.mcp_servers;
    let served = crate::import::provider::served_mcp(manifest).map(|server| server.uri.as_str());
    for server in servers.web.iter().filter(|server| Some(server.uri.as_str()) != served) {
        add(
            format!("the MCP server at {}", code(&format!("/{}", server.uri))),
            "Mcp::web()",
            &format!(
                "Restify for Rust serves one MCP server, at `/{}`. Its mode comes from `RESTIFY_MCP_MODE`, so \
                 servers in other modes can't run side by side. The parity test replays this server's steps \
                 against the one server, in this server's mode.",
                served.unwrap_or("mcp/restify")
            ),
        );
    }
    for server in servers
        .web
        .iter()
        .filter(|server| basename(&server.server) != "RestifyServer")
    {
        add(
            format!("the MCP server {}", code(&server.server)),
            &format!("/{}", server.uri),
            "Restify for Rust serves Restify's own tools only. The tools, resources and prompts of another server \
             aren't migrated.",
        );
    }
    for name in &servers.local {
        add(
            format!("the local MCP server {}", code(name)),
            "Mcp::local()",
            "Restify for Rust serves MCP over HTTP only. There is no command that serves it over standard input.",
        );
    }

    for issue in &manifest.issues {
        add(
            format!(
                "an export issue: {}",
                code(
                    issue
                        .get("message")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("unknown")
                )
            ),
            issue
                .get("repository")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("the export"),
            "The export couldn't read this part, so the import can't translate it. Fix it as the export guide says, \
             then export again.",
        );
    }

    found
}

/// The differences every migrated application has today, as `docs/migrating-from-php.md` lists them. They are
/// listed so nobody mistakes them for mistakes of the migration.
pub(crate) const KNOWN_DIFFERENCES: [&str; 11] = [
    "A 404's message names the PHP model class (`No query results for model [App\\Models\\Post] 1`). Rust names \
     its own model.",
    "A refused attach or sync answers `403` with a message that names the PHP model classes in PHP, and the Rust \
     model in Rust.",
    "A question the PHP policy has no method for, such as `syncTags`, answers \"Missing method [syncTags] in your \
     policy\" in PHP; Rust answers its usual refusal.",
    "An `OPTIONS` request answers an empty `200` with `text/html` in PHP and with no content type in Rust.",
    "A repository's own middleware runs before `allowRestify` is asked in Rust, and after it in PHP.",
    "A 405's message names the route and its methods in PHP; Rust answers `Method Not Allowed`.",
    "After a login, PHP answers the user's record as that user sees it, and Rust as a guest sees it. So in Rust \
     `meta.authorizedToShow`, `meta.authorizedToStore` and `meta.authorizedToUpdate` are `false`, and a field that \
     only that user may see is left out.",
    "The MCP server's `initialize` answer gives Rust's own version in `serverInfo.version`. PHP always says \
     `0.0.1`.",
    "Rust fixes some PHP bugs instead of copying them, such as the `500` that logout and an unknown repository \
     answer in PHP. `docs/migrating-from-php.md`, \"Where Restify for Rust doesn't copy PHP\", lists them.",
    "PHP's routes are throttled (6 a minute for login and register); Rust's aren't yet.",
    "A `?related=` or `include` deeper than 3 relationships, such as `?include=tasks.comments.task.project`, or \
     naming more than 20, answers `422` in Rust. PHP has no limit, and answers `200`. List the step with `/status` \
     and with `/body`. Raising `RESTIFY_RELATED_MAX_DEPTH` or `RESTIFY_RELATED_MAX_PATHS`, or setting one to `0`, \
     matches PHP but removes a safety limit: one request could load the same rows again at every level.",
];
