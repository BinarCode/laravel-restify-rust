#![cfg(feature = "openapi")]

mod common;

use app::models::{EditPost, NewPost, Post, User, UserRepository};
use laravel::auth::Authenticate;
use laravel::model::create;
use laravel::testing::prelude::*;
use restify::auth::Sanctum;
use restify::{Repository, Restify};
use serde_json::{Value, json};

/// Fetches the document as the admin that `common::admin("Taylor")` creates.
async fn document(app: &Application) -> laravel::Result<Value> {
    common::admin("Taylor").await?;

    Ok(app
        .get("/api/restify/openapi.json")
        .token("taylor-token")
        .await
        .assert_ok()
        .json())
}

/// Returns every `$ref` in a value, with where it is.
fn references(value: &Value, at: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                match (key.as_str(), value) {
                    ("$ref", Value::String(reference)) => found.push((at.to_owned(), reference.clone())),
                    _ => references(value, &format!("{at}/{key}"), found),
                }
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                references(value, &format!("{at}/{index}"), found);
            }
        }
        _ => {}
    }
}

/// Follows a local `$ref` such as `#/components/schemas/posts.page` to what it names.
fn resolve<'a>(document: &'a Value, reference: &str) -> Option<&'a Value> {
    reference
        .strip_prefix("#/")?
        .split('/')
        .try_fold(document, |value, name| value.get(name))
}

/// The official OpenAPI 3.1 schemas from <https://spec.openapis.org/oas/>, kept in
/// `tests/openapi-3.1` with their licence. `schema-base` checks the document and, through the
/// dialect, every Schema Object in it.
const OFFICIAL: [(&str, &str); 4] = [
    (
        "https://spec.openapis.org/oas/3.1/schema/2026-11-05",
        include_str!("openapi-3.1/schema.json"),
    ),
    (
        "https://spec.openapis.org/oas/3.1/schema-base/2026-11-05",
        include_str!("openapi-3.1/schema-base.json"),
    ),
    (
        "https://spec.openapis.org/oas/3.1/dialect/2024-11-10",
        include_str!("openapi-3.1/dialect.json"),
    ),
    (
        "https://spec.openapis.org/oas/3.1/meta/2024-11-10",
        include_str!("openapi-3.1/meta.json"),
    ),
];

/// Where `violations` finds the document, so a schema can `$ref` one of its components.
const DOCUMENT: &str = "urn:restify:openapi";

/// Returns every way `instance` breaks `schema`. The schema may `$ref` the official schemas and
/// the document, offline.
fn violations(schema: &Value, document: &Value, instance: &Value) -> Vec<String> {
    let mut resources: Vec<(String, Value)> = OFFICIAL
        .iter()
        .map(|(uri, text)| {
            (
                (*uri).to_owned(),
                serde_json::from_str(text).expect("a vendored schema is JSON"),
            )
        })
        .collect();
    resources.push((DOCUMENT.to_owned(), document.clone()));
    let registry = jsonschema::Registry::new()
        .extend(resources)
        .expect("the schemas register")
        .prepare()
        .expect("every reference resolves");
    let validator = jsonschema::options()
        .with_registry(&registry)
        .build(schema)
        .expect("the schema compiles");

    validator
        .iter_errors(instance)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect()
}

/// Returns every way a response breaks a schema of the document, such as `posts.page`.
fn breaks(document: &Value, schema: &str, response: &Value) -> Vec<String> {
    let schema = json!({ "$ref": format!("{DOCUMENT}#/components/schemas/{schema}") });

    violations(&schema, document, response)
}

#[laravel::test]
async fn the_document_is_valid_openapi_3_1(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let official = json!({ "$ref": OFFICIAL[1].0 });

    assert_eq!(violations(&official, &document, &document), Vec::<String>::new());

    // The check catches a broken document: a schema whose `type` isn't a JSON Schema type.
    let mut broken = document.clone();
    broken["components"]["schemas"]["posts.store"]["type"] = json!("record");
    assert!(!violations(&official, &document, &broken).is_empty());

    Ok(())
}

#[laravel::test]
async fn real_responses_match_the_document(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let abigail = common::user("Abigail").await?;
    let (first, _, _) = common::posts(&abigail).await?;
    create!(first.comments() { body: "Nice", user: &abigail }).await?;

    let page: Value = app
        .get("/api/restify/posts?related=user,comments")
        .token("taylor-token")
        .await
        .assert_ok()
        .json();
    assert_eq!(breaks(&document, "posts.page", &page), Vec::<String>::new());

    let show: Value = app
        .get(format!("/api/restify/posts/{}?related=user,comments", first.id))
        .token("taylor-token")
        .await
        .assert_ok()
        .json();
    assert_eq!(show["data"]["attributes"]["excerpt"], "A new framework");
    assert_eq!(breaks(&document, "posts.document", &show), Vec::<String>::new());

    let stats: Value = app
        .get("/api/restify/posts/getters/stats")
        .token("taylor-token")
        .await
        .assert_ok()
        .json();
    assert_eq!(breaks(&document, "Output", &stats), Vec::<String>::new());

    let created: Value = app
        .post("/api/restify/posts/bulk")
        .token("taylor-token")
        .json(json!([{ "title": "One" }, { "title": "Two" }]))
        .await
        .assert_ok()
        .json();
    let bulk_store = &document["paths"]["/api/restify/posts/bulk"]["post"]["responses"]["200"]["content"]["application/json"]
        ["schema"];
    assert_eq!(violations(bulk_store, &document, &created), Vec::<String>::new());

    let invalid: Value = app
        .post("/api/restify/posts/bulk")
        .token("taylor-token")
        .json(json!([{ "title": "One" }, { "title": "" }]))
        .await
        .assert_unprocessable()
        .json();
    assert!(invalid["errors"]["1.title"].is_array());
    assert_eq!(breaks(&document, "ValidationError", &invalid), Vec::<String>::new());

    // The check isn't empty: a response without `type` and `attributes` breaks the document.
    assert!(!breaks(&document, "posts.document", &json!({ "data": { "id": "1" } })).is_empty());

    Ok(())
}

#[laravel::test]
async fn actions_and_getters_are_described(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let paths = &document["paths"];
    let statuses = |operation: &Value| {
        operation["responses"]
            .as_object()
            .map(|responses| responses.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    };

    // One endpoint on the list and one on a record run the action `?action=` names.
    let index = &paths["/api/restify/posts/actions"]["post"];
    assert_eq!(index["parameters"][0]["name"], "action");
    assert_eq!(
        index["parameters"][0]["schema"]["enum"],
        json!(["publish-posts-action", "export-posts-action", "archive-posts-action"])
    );
    assert_eq!(index["requestBody"]["required"], false);
    let bodies = &index["requestBody"]["content"]["application/json"]["schema"]["anyOf"];
    assert_eq!(bodies[0]["required"], json!(["repositories"]));
    assert_eq!(bodies[1]["properties"]["format"]["type"], "string");
    assert_eq!(
        index["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/Output"
    );
    assert_eq!(statuses(index), ["200", "401", "403", "404", "422"]);

    let show = &paths["/api/restify/posts/{id}/actions"]["post"];
    assert_eq!(show["parameters"][0], json!({ "$ref": "#/components/parameters/id" }));
    assert_eq!(
        show["parameters"][1]["schema"]["enum"],
        json!(["publish-post-action", "export-posts-action"])
    );

    // The listings, and a getter, which answers `GET` and takes no body.
    assert_eq!(
        statuses(&paths["/api/restify/posts/actions"]["get"]),
        ["200", "401", "403"]
    );
    assert_eq!(
        statuses(&paths["/api/restify/posts/{id}/getters"]["get"]),
        ["200", "401", "403", "404"]
    );
    let words = &paths["/api/restify/posts/{id}/getters/word-count"]["get"];
    assert!(words.get("requestBody").is_none());
    assert_eq!(statuses(words), ["200", "401", "403", "404"]);
    assert_eq!(
        statuses(&paths["/api/restify/posts/getters/stats"]["get"]),
        ["200", "401", "403"]
    );

    Ok(())
}

#[laravel::test]
async fn the_bulk_endpoints_take_arrays(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let body = |path: &str, method: &str| {
        document["paths"][path][method]["requestBody"]["content"]["application/json"]["schema"].clone()
    };

    let store = body("/api/restify/posts/bulk", "post");
    assert_eq!(store["type"], "array");
    assert_eq!(store["minItems"], 1);
    assert_eq!(store["maxItems"], 100);
    assert_eq!(store["items"]["$ref"], "#/components/schemas/posts.store");

    let update = body("/api/restify/posts/bulk/update", "post");
    assert_eq!(update["items"]["required"][0], "id");
    assert!(update["items"]["properties"]["votes"].is_object());

    let delete = body("/api/restify/posts/bulk/delete", "delete");
    assert_eq!(delete["items"]["type"], "string");

    let created = &document["paths"]["/api/restify/posts/bulk"]["post"]["responses"];
    // As in Restify for PHP, creating answers 200 with each model's own JSON, updating an empty
    // object and deleting an empty array.
    assert_eq!(
        created["200"]["content"]["application/json"]["schema"]["required"],
        json!(["data"])
    );
    let answer = |path: &str, method: &str| {
        document["paths"][path][method]["responses"]["200"]["content"]["application/json"]["schema"].clone()
    };
    assert_eq!(answer("/api/restify/posts/bulk/update", "post")["maxProperties"], 0);
    assert_eq!(answer("/api/restify/posts/bulk/delete", "delete")["maxItems"], 0);
    assert!(created["422"]["description"].to_string().contains("`1.title`"));
    // Creating finds no record, so it can't answer 404. Updating and deleting can.
    assert!(created.get("404").is_none());
    assert_eq!(
        document["paths"]["/api/restify/posts/bulk/delete"]["delete"]["responses"]["404"]["$ref"],
        "#/components/responses/NotFound"
    );

    Ok(())
}

#[laravel::test]
async fn a_resource_lists_the_relationships_it_may_hold(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let resource = &document["components"]["schemas"]["posts.resource"];
    let relationships = &resource["properties"]["relationships"];

    assert_eq!(
        relationships["properties"]["user"]["$ref"],
        "#/components/schemas/Relationship"
    );
    assert_eq!(
        relationships["properties"]["comments"]["$ref"],
        "#/components/schemas/Relationship"
    );
    assert_eq!(relationships["additionalProperties"], false);
    assert!(!resource["required"].to_string().contains("relationships"));

    let show = &document["paths"]["/api/restify/posts/{id}"]["get"];
    assert_eq!(show["parameters"][1]["name"], "related");
    assert_eq!(show["parameters"][1]["in"], "query");

    Ok(())
}

#[laravel::test]
async fn the_document_describes_every_endpoint_of_a_repository(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;

    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(document["info"]["version"], "0.0.0");
    assert!(document["info"]["title"].is_string());
    assert!(document["servers"][0]["url"].is_string());
    assert_eq!(document["tags"][0]["name"], "posts");

    let ids = |path: &str| {
        document["paths"][path]
            .as_object()
            .map(|item| {
                item.iter()
                    .map(|(method, operation)| format!("{method} {}", operation["operationId"].as_str().unwrap_or("")))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    assert_eq!(ids("/api/restify/posts"), ["get posts.index", "post posts.store"]);
    assert_eq!(
        ids("/api/restify/posts/{id}"),
        [
            "get posts.show",
            "put posts.update",
            "patch posts.patch",
            "delete posts.delete"
        ]
    );
    assert_eq!(
        ids("/api/restify/posts/actions"),
        ["get posts.actions.index", "post posts.actions.perform"]
    );
    assert_eq!(
        ids("/api/restify/posts/{id}/actions"),
        ["get posts.actions.show", "post posts.actions.perform-show"]
    );
    assert_eq!(ids("/api/restify/posts/getters"), ["get posts.getters.index"]);
    assert_eq!(ids("/api/restify/posts/getters/stats"), ["get posts.getter.stats"]);
    assert_eq!(
        ids("/api/restify/posts/{id}/getters/word-count"),
        ["get posts.getter.word-count"]
    );
    assert_eq!(ids("/api/restify/posts/bulk"), ["post posts.bulk-store"]);
    assert_eq!(ids("/api/restify/posts/bulk/update"), ["post posts.bulk-update"]);
    assert_eq!(ids("/api/restify/posts/bulk/delete"), ["delete posts.bulk-delete"]);

    // Every repository has the bulk endpoints, and only posts have actions and getters.
    assert_eq!(
        ids("/api/restify/users/{id}"),
        [
            "get users.show",
            "put users.update",
            "patch users.patch",
            "delete users.delete"
        ]
    );
    assert_eq!(ids("/api/restify/drafts"), ["get drafts.index", "post drafts.store"]);
    assert_eq!(ids("/api/restify/tags/bulk"), ["post tags.bulk-store"]);
    // A repository with its own prefix is described where it is served.
    assert_eq!(
        ids("/api/v1/bulletins"),
        ["get bulletins.index", "post bulletins.store"]
    );
    assert!(document["paths"].get("/api/restify/bulletins").is_none());
    assert_eq!(ids("/api/restify/posts/filters"), ["get posts.filters"]);
    assert_eq!(
        ids("/api/restify/posts/apply-restify-advanced-filters"),
        ["post posts.filters.apply"]
    );
    assert_eq!(ids("/api/restify/search"), ["get search"]);
    // The relationships shown through a repository have nested routes, and a many-to-many one
    // has attach, detach and sync.
    assert_eq!(
        ids("/api/restify/posts/{id}/comments"),
        ["get posts.comments.index", "post posts.comments.store"]
    );
    assert_eq!(
        ids("/api/restify/posts/{id}/comments/{relatedId}"),
        [
            "get posts.comments.show",
            "put posts.comments.update",
            "patch posts.comments.patch",
            "delete posts.comments.delete"
        ]
    );
    assert_eq!(ids("/api/restify/teams/{id}/users"), ["get teams.users.index"]);
    assert_eq!(ids("/api/restify/teams/{id}/attach/users"), ["post teams.attach.users"]);
    assert_eq!(ids("/api/restify/teams/{id}/detach/users"), ["post teams.detach.users"]);
    assert_eq!(ids("/api/restify/teams/{id}/sync/users"), ["post teams.sync.users"]);
    // Only a repository with a file field deletes one file.
    assert_eq!(
        ids("/api/restify/documents/{id}/field/{field}"),
        ["delete documents.delete-file"]
    );
    assert!(document["paths"]["/api/restify/posts/{id}/field/{field}"].is_null());
    // 105 paths of the repositories, and 6 of the account endpoints: register, login, logout,
    // forgot and reset password, and the profile.
    assert_eq!(document["paths"].as_object().map(|paths| paths.len()), Some(111));

    Ok(())
}

#[laravel::test]
async fn a_repository_with_files_takes_multipart_bodies(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let documents = &document["paths"]["/api/restify/documents"]["post"]["requestBody"]["content"];
    let member = &document["paths"]["/api/restify/documents/{id}"];

    // A create and a full update take a form with files, or JSON without them.
    assert_eq!(
        documents["multipart/form-data"]["schema"]["$ref"],
        "#/components/schemas/documents.store"
    );
    assert!(documents["application/json"].is_object());
    assert!(member["put"]["requestBody"]["content"]["multipart/form-data"].is_object());
    // `PATCH` reads only JSON, as in Restify for PHP.
    assert!(member["patch"]["requestBody"]["content"]["multipart/form-data"].is_null());
    // A file is a binary string.
    assert_eq!(
        document["components"]["schemas"]["documents.store"]["properties"]["attachment"],
        json!({ "type": "string", "format": "binary", "description": "A PDF of at most 1 KB." })
    );
    // A bulk item is JSON, so it lists no file.
    let item = &document["paths"]["/api/restify/documents/bulk"]["post"]["requestBody"]["content"]["application/json"]
        ["schema"]["items"];
    assert!(item["properties"]["title"].is_object());
    assert!(item["properties"]["attachment"].is_null());
    // A repository without files takes JSON only.
    let posts = &document["paths"]["/api/restify/posts"]["post"]["requestBody"]["content"];
    assert!(posts["multipart/form-data"].is_null());

    Ok(())
}

/// `sort` lists the sort scopes, and never a search scope or an advanced filter, which sort nothing.
#[laravel::test]
async fn only_sorts_are_listed_as_sorts(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let parameters = document["paths"]["/api/restify/articles"]["get"]["parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let sort = parameters
        .iter()
        .find(|parameter| parameter["name"] == "sort")
        .map(|parameter| parameter["description"].to_string())
        .unwrap_or_default();

    assert!(
        sort.contains("comments_count") && sort.contains("users.attributes.name"),
        "{sort}"
    );
    for name in ["user,", "user.", "featureds", "status", "published-after", "authors"] {
        assert!(!sort.contains(name), "{name} in {sort}");
    }

    Ok(())
}

#[laravel::test]
async fn the_list_parameters_are_the_ones_the_repository_takes(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let index = &document["paths"]["/api/restify/posts"]["get"];
    let parameters = index["parameters"].as_array().cloned().unwrap_or_default();
    let parameter = |name: &str| parameters.iter().find(|parameter| parameter["name"] == name).cloned();
    let mut names: Vec<&str> = parameters
        .iter()
        .filter_map(|parameter| parameter["name"].as_str())
        .collect();
    names.sort_unstable();

    assert_eq!(
        names,
        [
            "-body",
            "-featured",
            "-id",
            "-published_at",
            "-rating",
            "-title",
            "-user_id",
            "-votes",
            "body",
            "featured",
            "id",
            "page",
            "perPage",
            "published_at",
            "rating",
            "related",
            "search",
            "sort",
            "title",
            "user_id",
            "votes",
        ]
    );
    assert!(parameters.iter().all(|parameter| parameter["in"] == "query"));
    assert_eq!(
        parameter("perPage").map(|parameter| parameter["schema"]["minimum"].clone()),
        Some(json!(1))
    );
    let sort = parameter("sort")
        .map(|parameter| parameter["description"].to_string())
        .unwrap_or_default();
    assert!(sort.contains("-votes") && !sort.contains("featured"));
    assert!(parameter("internal_notes").is_none());

    assert_eq!(
        index["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/posts.page"
    );
    assert_eq!(
        index["responses"]["422"]["$ref"],
        "#/components/responses/UnprocessableEntity"
    );

    Ok(())
}

#[laravel::test]
async fn the_bodies_and_resources_come_from_the_schemas(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let schemas = &document["components"]["schemas"];
    let member = &document["paths"]["/api/restify/posts/{id}"];

    assert_eq!(
        document["paths"]["/api/restify/posts"]["post"]["requestBody"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/posts.store"
    );
    assert_eq!(member["patch"]["requestBody"], member["put"]["requestBody"]);
    assert_eq!(schemas["posts.store"]["required"], json!(["title"]));
    assert_eq!(schemas["posts.store"]["properties"]["title"]["maxLength"], 255);
    assert_eq!(schemas["posts.update"]["required"], json!([]));
    assert_eq!(
        member["delete"]["responses"]["204"]["description"],
        "Deleted. The response has no body."
    );
    assert_eq!(
        member["get"]["responses"]["404"]["$ref"],
        "#/components/responses/NotFound"
    );

    assert_eq!(
        schemas["posts.resource"]["properties"]["type"],
        json!({ "const": "posts" })
    );
    assert_eq!(schemas["posts.resource"]["properties"]["id"]["type"], "string");

    // The fields the repository declares, whichever view shows them, and nothing else of the model.
    let attributes = &schemas["posts.attributes"];
    let mut fields: Vec<&str> = attributes["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| name.as_str())
        .collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "body",
            "created_at",
            "excerpt",
            "featured",
            "published_at",
            "rating",
            "title",
            "user_id",
            "votes"
        ]
    );
    // A list shows fewer fields than a show, and `can_see` may leave one out, so none is required.
    assert!(attributes.get("required").is_none());
    assert_eq!(attributes["properties"]["excerpt"]["type"], "string");
    assert_eq!(attributes["properties"]["body"]["type"], json!(["string", "null"]));
    assert_eq!(attributes["properties"]["published_at"]["format"], "date-time");
    // `as_integer` and `decimals` change what the field writes, and the schema says so.
    assert_eq!(attributes["properties"]["featured"]["type"], "integer");
    assert_eq!(attributes["properties"]["rating"]["type"], json!(["string", "null"]));

    // A label names the attribute, and a field of one view only is still described.
    let draft = &schemas["drafts.attributes"]["properties"];
    assert_eq!(draft["headline"]["type"], "string");
    assert_eq!(draft["is_mine"]["type"], "boolean");
    assert!(draft.get("title").is_none());
    assert_eq!(
        schemas["drafts.resource"]["properties"]["type"],
        json!({ "const": "drafts" })
    );

    assert_eq!(
        document["components"]["responses"]["UnprocessableEntity"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/ValidationError"
    );

    Ok(())
}

#[laravel::test]
async fn every_reference_names_a_component_that_exists(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let mut found = Vec::new();
    references(&document, "#", &mut found);

    assert!(found.len() > 20);
    for (at, reference) in found {
        assert!(
            resolve(&document, &reference).is_some(),
            "{at} names {reference}, which doesn't exist"
        );
    }

    Ok(())
}

#[laravel::test]
async fn the_document_is_behind_the_middleware(app: Application) {
    app.get("/api/restify/openapi.json").await.assert_unauthorized();
}

#[laravel::test]
async fn the_command_prints_or_writes_the_document(app: Application) -> laravel::Result<()> {
    let served = document(&app).await?;
    let printed: Value = serde_json::from_str(app.command("restify:openapi").await.assert_successful().output())?;

    assert_eq!(printed, served);

    let path = std::env::temp_dir().join(format!("restify-openapi-{}.json", std::process::id()));
    app.command(&format!("restify:openapi --output {}", path.display()))
        .await
        .assert_successful()
        .assert_error_output_contains("Wrote the OpenAPI document");
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    std::fs::remove_file(&path)?;

    assert_eq!(written, served);

    Ok(())
}

/// A repository of posts that declares no field.
struct BarePosts;

impl Repository for BarePosts {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    fn uri_key() -> String {
        "bare-posts".to_owned()
    }
}

fn without_openapi() -> Application {
    app::testing::configure()
        .with_providers(|providers| {
            let restify = Restify::new()
                .prefix("/plain")
                .middleware(Authenticate::via::<Sanctum<User>>())
                .repository::<BarePosts>();
            // The application's own provider already serves the MCP server at its path.
            #[cfg(feature = "mcp")]
            let restify = restify.without_mcp();

            providers.add(restify);
        })
        .create()
}

#[laravel::test(app = without_openapi)]
async fn the_document_is_not_served_unless_the_provider_asks(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    // A name that is no repository is not found. Restify for PHP answers it with a server error: a PHP bug.
    app.get("/api/plain/openapi.json")
        .token("taylor-token")
        .await
        .assert_not_found()
        .assert_exact_json(json!({ "message": "Repository openapi.json not found." }));

    // The command still prints it, and a repository without fields shows no attribute.
    let printed: Value = serde_json::from_str(app.command("restify:openapi").await.assert_successful().output())?;
    let attributes = &printed["components"]["schemas"]["bare-posts.attributes"];

    assert_eq!(attributes["type"], "object");
    assert_eq!(attributes["properties"], json!({}));

    // It declares no actions, getters or relationships, and the provider serves no account
    // endpoint, so none is described: only the list, the record, the three bulk endpoints and the
    // two of the advanced filters.
    assert_eq!(printed["paths"].as_object().map(|paths| paths.len()), Some(7));
    assert!(
        printed["components"]["schemas"]["bare-posts.resource"]["properties"]
            .get("relationships")
            .is_none()
    );
    let show = &printed["paths"]["/api/plain/bare-posts/{id}"]["get"];
    assert_eq!(show["parameters"].as_array().map(Vec::len), Some(1));

    Ok(())
}

/// Returns a schema that points at an operation's answer with this status, such as the `200` of
/// `POST /api/login`, inside the document, so the answer's own `$ref`s resolve there.
fn answer(path: &str, method: &str, status: &str) -> Value {
    let path = path.replace('~', "~0").replace('/', "~1");

    json!({ "$ref": format!("{DOCUMENT}#/paths/{path}/{method}/responses/{status}/content/application~1json/schema") })
}

#[laravel::test]
async fn the_account_endpoints_are_described(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let paths = &document["paths"];

    // `Restify::auth`: register, login and logout, directly under `/api`, with the bodies their
    // input structs take, and Laravel's `confirmed` rule as `password_confirmation`.
    let register = &paths["/api/register"]["post"];
    assert_eq!(register["operationId"], "register");
    assert_eq!(register["tags"], json!(["accounts"]));
    let body = &register["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(body["required"], json!(["email", "password", "password_confirmation"]));
    assert_eq!(body["properties"]["password"]["minLength"], 6);
    assert_eq!(body["properties"]["email"]["format"], "email");
    let login = &paths["/api/login"]["post"]["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(login["required"], json!(["email", "password"]));
    assert!(paths["/api/logout"]["post"]["responses"]["401"].is_object());

    // `Restify::password_reset`: forgot and reset password.
    let reset = &paths["/api/resetPassword"]["post"]["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(
        reset["required"],
        json!(["email", "token", "password", "password_confirmation"])
    );
    let forgot = &paths["/api/forgotPassword"]["post"]["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(forgot["required"], json!(["email"]));
    assert!(forgot["properties"]["url"].is_object());

    // `Restify::profile`: the logged-in user, under the prefix, as the users repository shows it.
    let profile = &paths["/api/restify/profile"];
    assert_eq!(profile["get"]["operationId"], "profile.show");
    assert_eq!(
        profile["put"]["requestBody"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/users.update" })
    );

    // The example doesn't turn on email verification, so the verify link isn't described.
    assert!(paths.get("/api/verify/{id}/{hash}").is_none());

    // What the endpoints really answer fits the document.
    let logged_in: Value = app
        .post("/api/login")
        .header("accept", "application/json")
        .json(json!({ "email": "taylor@example.com", "password": "password" }))
        .await
        .assert_ok()
        .json();
    let schema = answer("/api/login", "post", "200");
    assert_eq!(violations(&schema, &document, &logged_in), Vec::<String>::new());

    let registered: Value = app
        .post("/api/register")
        .header("accept", "application/json")
        .json(json!({ "name": "Dan", "email": "dan@example.com", "password": "secret1", "password_confirmation": "secret1" }))
        .await
        .assert_ok()
        .json();
    let schema = answer("/api/register", "post", "200");
    assert_eq!(violations(&schema, &document, &registered), Vec::<String>::new());

    let me: Value = app
        .get("/api/restify/profile")
        .token("taylor-token")
        .await
        .assert_ok()
        .json();
    let schema = answer("/api/restify/profile", "get", "200");
    assert_eq!(violations(&schema, &document, &me), Vec::<String>::new());

    let out: Value = app.post("/api/logout").token("taylor-token").await.assert_ok().json();
    let schema = answer("/api/logout", "post", "200");
    assert_eq!(violations(&schema, &document, &out), Vec::<String>::new());

    Ok(())
}

fn verifying() -> Application {
    app::testing::configure_with(app::restify().email_verification::<UserRepository>()).create()
}

#[laravel::test(app = verifying)]
async fn the_verify_link_is_described_when_email_verification_is_on(app: Application) -> laravel::Result<()> {
    let document = document(&app).await?;
    let verify = &document["paths"]["/api/verify/{id}/{hash}"]["post"];

    assert_eq!(verify["operationId"], "verify");
    let parameters: Vec<&str> = verify["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|parameter| parameter["name"].as_str())
        .collect();
    assert_eq!(parameters, ["id", "hash", "expires", "signature"]);
    assert!(verify["responses"]["403"].is_object());

    Ok(())
}
