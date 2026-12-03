mod common;

use app::models::{EditPost, NewPost, Post, PostRepository, User};
use laravel::auth::Authenticate;
use laravel::model::update;
use laravel::testing::prelude::*;
use restify::auth::Sanctum;
use restify::{Action, Field, GlobalSearch, Repository, Restify};

#[laravel::test]
async fn the_index_lists_posts_as_json_api_resources(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (_, _, third) = common::posts(&taylor).await?;

    app.get("/api/restify/posts")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json(json!({
            "meta": { "current_page": 1, "per_page": 15, "total": 3, "last_page": 1 },
            "data": [{
                "id": third.id.to_string(),
                "type": "posts",
                "attributes": { "title": "Untitled draft", "votes": 20, "excerpt": "", "user_id": taylor.id },
            }],
        }))
        .assert_json_structure(json!({ "links": ["first", "next", "path", "prev", "filters"] }))
        .assert_json_missing_path("data.0.attributes.id")
        // A list leaves the body out, only an admin sees `featured`, and no field shows the notes.
        .assert_json_missing_path("data.0.attributes.body")
        .assert_json_missing_path("data.0.attributes.featured")
        .assert_json_missing_path("data.0.attributes.internal_notes");

    Ok(())
}

#[laravel::test]
async fn the_index_paginates(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.get("/api/restify/posts?perPage=2&page=2")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json(json!({
            "meta": { "current_page": 2, "per_page": 2, "total": 3, "last_page": 2, "from": 3, "to": 3 },
            "data": [{ "id": first.id.to_string() }],
        }))
        // As in Restify for PHP, a page link carries the page number alone.
        .assert_json_path_where("links.prev", |url: String| url.ends_with("/api/restify/posts?page=1"));

    Ok(())
}

fn at_most_two_a_page() -> Application {
    app::testing::configure().with_env("RESTIFY_MAX_PER_PAGE", "2").create()
}

/// `RESTIFY_MAX_PER_PAGE` caps what `perPage` may ask for. Without it, there is no cap.
#[laravel::test(app = at_most_two_a_page)]
async fn the_configuration_caps_the_page_size(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::posts(&taylor).await?;

    app.get("/api/restify/posts?perPage=100")
        .acting_as(&taylor)
        .await
        .assert_json_path("meta.per_page", 2)
        .assert_json_count_at("data", 2);

    Ok(())
}

#[laravel::test]
async fn the_index_searches_sorts_and_filters(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, second, third) = common::posts(&taylor).await?;
    let ids = |posts: &[&Post]| {
        posts
            .iter()
            .map(|post| json!({ "id": post.id.to_string() }))
            .collect::<Vec<_>>()
    };
    let list = async |query: &str| app.get(format!("/api/restify/posts?{query}")).acting_as(&taylor).await;

    list("search=agents")
        .await
        .assert_json_count_at("data", 1)
        .assert_json(json!({ "data": ids(&[&second]) }));

    list("sort=votes")
        .await
        .assert_json(json!({ "data": ids(&[&first, &third, &second]) }));
    list("sort=-votes")
        .await
        .assert_json(json!({ "data": ids(&[&second, &third, &first]) }));

    list("votes=10")
        .await
        .assert_json_count_at("data", 1)
        .assert_json(json!({ "data": ids(&[&first]) }));
    // An integer filter reads the number at the start of the value, as PHP's `(int)` does.
    list("votes=10,20&sort=id")
        .await
        .assert_json_count_at("data", 1)
        .assert_json(json!({ "data": ids(&[&first]) }));
    list("-votes=10&sort=id")
        .await
        .assert_json_count_at("data", 2)
        .assert_json(json!({ "data": ids(&[&second, &third]) }));
    // Only an admin sees `featured`, so only an admin may filter by it. For Taylor it is ignored.
    list("featured=true").await.assert_json_count_at("data", 3);
    let admin = common::admin("Abigail").await?;
    app.get("/api/restify/posts?featured=true")
        .acting_as(&admin)
        .await
        .assert_json_count_at("data", 1)
        .assert_json(json!({ "data": ids(&[&second]) }));
    list("title=Restify").await.assert_json_count_at("data", 1);
    list(&format!("user_id={}", taylor.id))
        .await
        .assert_json_count_at("data", 3);

    Ok(())
}

#[laravel::test]
async fn the_index_ignores_columns_the_repository_does_not_expose(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::posts(&taylor).await?;
    let list = async |query: &str| app.get(format!("/api/restify/posts?{query}")).acting_as(&taylor).await;

    // A column no field lets clients filter or sort by never reaches the query.
    list("internal_notes=x")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3);
    list("sort=internal_notes")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3);
    // An integer filter reads only the number at the start of the value, so text can't widen it.
    list("votes=many").await.assert_ok().assert_json_count_at("data", 0);
    list("votes=1%20or%201=1")
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    Ok(())
}

#[laravel::test]
async fn a_post_is_shown(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.get(format!("/api/restify/posts/{}", first.id))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json(json!({
            "data": { "id": first.id.to_string(), "type": "posts", "attributes": { "title": "Laravel for Rust" } },
        }));

    app.get("/api/restify/posts/999999")
        .acting_as(&taylor)
        .await
        .assert_not_found();
    app.get("/api/restify/posts/abc")
        .acting_as(&taylor)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_post_is_stored_for_the_logged_in_user(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;

    // Fields the input struct doesn't declare, such as `user_id` and `featured`, are never written.
    app.post("/api/restify/posts")
        .acting_as(&taylor)
        .json(json!({
            "title": "Hello", "body": "World", "votes": 3,
            "user_id": abigail.id, "featured": true, "internal_notes": "x",
        }))
        .await
        .assert_status(201)
        .assert_json(json!({
            "data": { "type": "posts", "attributes": { "title": "Hello", "excerpt": "World", "votes": 3, "user_id": taylor.id } },
        }));

    app.assert_database_has(
        "posts",
        json!({ "title": "Hello", "user_id": taylor.id, "votes": 3, "featured": false, "internal_notes": null }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn storing_validates_the_input(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;

    app.post("/api/restify/posts")
        .acting_as(&taylor)
        .json(json!({ "body": "No title", "votes": -1 }))
        .await
        .assert_unprocessable()
        .assert_json_structure(json!({ "message": [], "errors": ["title", "votes"] }));

    app.assert_database_empty("posts").await;

    Ok(())
}

#[laravel::test]
async fn a_post_is_updated_with_only_the_fields_sent(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;
    let url = format!("/api/restify/posts/{}", first.id);

    app.patch(&url)
        .acting_as(&taylor)
        .json(json!({ "votes": 11 }))
        .await
        .assert_ok()
        .assert_json(json!({ "data": { "attributes": { "title": "Laravel for Rust", "excerpt": "A new framework", "votes": 11 } } }));

    // A `PUT` is a full update, so it must send the title.
    app.put(&url)
        .acting_as(&taylor)
        .json(json!({ "body": null }))
        .await
        .assert_unprocessable()
        .assert_json(json!({ "errors": { "title": ["A post needs a title."] } }));
    app.patch(&url)
        .acting_as(&taylor)
        .json(json!({ "body": null }))
        .await
        .assert_ok()
        .assert_json(json!({ "data": { "attributes": { "title": "Laravel for Rust", "excerpt": "", "votes": 11 } } }));
    app.assert_database_has("posts", json!({ "id": first.id, "body": null }))
        .await;

    app.patch(&url)
        .acting_as(&taylor)
        .json(json!({ "title": "" }))
        .await
        .assert_unprocessable();
    app.patch("/api/restify/posts/999999")
        .acting_as(&taylor)
        .json(json!({ "votes": 1 }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_post_is_deleted(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.delete(format!("/api/restify/posts/{}", first.id))
        .acting_as(&taylor)
        .await
        .assert_no_content();

    // Posts are soft-deleted: the row stays, and the API no longer finds it.
    app.assert_database_count("posts", 3).await;
    app.get(format!("/api/restify/posts/{}", first.id))
        .acting_as(&taylor)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn every_endpoint_needs_a_valid_api_token(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.get("/api/restify/posts").await.assert_unauthorized();
    app.get("/api/restify/posts")
        .token("wrong-token")
        .await
        .assert_unauthorized();
    app.post("/api/restify/posts")
        .json(json!({ "title": "Hello" }))
        .await
        .assert_unauthorized();
    app.delete(format!("/api/restify/posts/{}", first.id))
        .await
        .assert_unauthorized();

    app.get("/api/restify/posts")
        .token("taylor-token")
        .await
        .assert_ok()
        .assert_json_count_at("data", 3);
    app.assert_database_count("posts", 3).await;

    Ok(())
}

#[laravel::test]
async fn the_policy_decides_who_may_change_a_post(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let (first, featured, draft) = common::posts(&taylor).await?;
    let mut first = first;
    update!(first {
        published_at: laravel::now()
    })
    .await?;

    // Another user may read a published post, but not a draft.
    app.get(format!("/api/restify/posts/{}", first.id))
        .acting_as(&abigail)
        .await
        .assert_ok();
    app.get(format!("/api/restify/posts/{}", draft.id))
        .acting_as(&abigail)
        .await
        .assert_forbidden();

    // Nor may they change or delete one.
    app.patch(format!("/api/restify/posts/{}", first.id))
        .acting_as(&abigail)
        .json(json!({ "votes": 1 }))
        .await
        .assert_forbidden();
    app.delete(format!("/api/restify/posts/{}", first.id))
        .acting_as(&abigail)
        .await
        .assert_forbidden();

    // Not even its author may delete a featured post.
    app.delete(format!("/api/restify/posts/{}", featured.id))
        .acting_as(&taylor)
        .await
        .assert_forbidden();

    app.assert_database_count("posts", 3).await;
    app.assert_database_has("posts", json!({ "id": first.id, "votes": 10 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_user_from_the_factory_uses_the_api(app: Application) -> laravel::Result<()> {
    let user = app::models::User::factory().create().await?;

    app.post("/api/restify/posts")
        .acting_as(&user)
        .json(json!({ "title": "Hello", "user_id": user.id + 1 }))
        .await
        .assert_status(201)
        .assert_json_path("data.attributes.user_id", user.id);

    Ok(())
}

/// A path that names no repository answers 404 and says so. Restify for PHP answers 500 there: a PHP bug.
#[laravel::test]
async fn an_unknown_repository_is_not_found(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;

    for path in ["/api/restify/widgets", "/api/restify/widgets/filters"] {
        app.get(path)
            .acting_as(&taylor)
            .await
            .assert_not_found()
            .assert_exact_json(json!({ "message": "Repository widgets not found." }));
    }

    Ok(())
}

/// Advanced filters that can't be read answer 422 with what to send, as a validation error. Restify for PHP
/// answers 500 to each: a PHP bug.
#[laravel::test]
async fn advanced_filters_that_cant_be_read_are_a_client_error(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let query_message = "`filters` must be a JSON list encoded in base64, such as \
                         btoa(JSON.stringify([{\"key\": \"status\", \"value\": \"draft\"}])).";

    // Not base64, base64 of broken JSON, and base64 of `5`: JSON, but not a list.
    for filters in ["not-base64", "W3s%3D", "NQ%3D%3D"] {
        app.get(format!("/api/restify/articles?filters={filters}"))
            .acting_as(&taylor)
            .await
            .assert_unprocessable()
            .assert_exact_json(json!({ "message": query_message, "errors": { "filters": [query_message] } }));
    }

    let body_message =
        "The body's `filters` must be a JSON list such as [{\"key\": \"status\", \"value\": \"draft\"}].";
    app.post("/api/restify/articles/apply-restify-advanced-filters")
        .acting_as(&taylor)
        .json(json!({ "filters": "W3sia2V5Ijoidm90ZXMiLCJ2YWx1ZSI6MjV9XQ==" }))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({ "message": body_message, "errors": { "filters": [body_message] } }));

    Ok(())
}

/// The posts, served under their own prefix, `/api/v2`, and searched globally. Only this file serves them.
struct PrefixedPosts;

impl Repository for PrefixedPosts {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    fn uri_key() -> String {
        "prefixed-posts".to_owned()
    }

    fn prefix() -> Option<&'static str> {
        Some("/v2")
    }

    fn fields() -> Vec<Field<Post>> {
        PostRepository::fields()
    }

    async fn authorize(action: Action, request: &Request, post: Option<&Post>) -> laravel::Result<()> {
        PostRepository::authorize(action, request, post).await
    }
}

impl GlobalSearch for PrefixedPosts {
    fn title(post: &Post) -> String {
        post.title.clone()
    }
}

/// The example app, plus a provider under `/api/searchable` that serves `PrefixedPosts` and its global search.
fn with_prefixed_posts() -> Application {
    app::testing::configure()
        .with_providers(|providers| {
            let restify = Restify::new()
                .prefix("/searchable")
                .authenticate(Authenticate::via::<Sanctum<User>>())
                .repository::<PrefixedPosts>()
                .global_search::<PrefixedPosts>();
            // The example app's provider already serves the MCP server at the default path.
            #[cfg(feature = "mcp")]
            let restify = restify.without_mcp();

            providers.add(restify);
        })
        .create()
}

/// A repository with its own prefix is searched like any other, and its results link to its own path.
/// Restify for PHP refuses the whole search with a 403 as soon as one such repository is globally searchable.
#[laravel::test(app = with_prefixed_posts)]
async fn the_global_search_finds_a_repository_with_its_own_prefix(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (_, second, _) = common::posts(&taylor).await?;
    let link = format!("/api/v2/prefixed-posts/{}", second.id);

    app.get("/api/searchable/search?search=Restify")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_exact_json(json!({ "data": [{
            "repositoryName": "prefixed-posts",
            "repositoryTitle": "Prefixed Posts",
            "title": "Restify",
            "subTitle": null,
            "repositoryId": second.id,
            "link": link,
        }] }));

    app.get(link)
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.id", second.id.to_string());

    Ok(())
}

/// On `apply-restify-advanced-filters`, a body without `filters` uses `?filters=`, decoded as on `GET`.
#[laravel::test]
async fn applying_filters_reads_the_query_string_when_the_body_has_none(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (_, second, _) = common::posts(&taylor).await?;

    // `[{"key":"votes","value":25}]` in base64: the posts with at least 25 votes.
    app.post(
        "/api/restify/articles/apply-restify-advanced-filters?filters=W3sia2V5Ijoidm90ZXMiLCJ2YWx1ZSI6MjV9XQ%3D%3D",
    )
    .acting_as(&taylor)
    .json(json!({}))
    .await
    .assert_ok()
    .assert_json_count_at("data", 1)
    .assert_json_path("data.0.id", second.id.to_string());

    Ok(())
}
