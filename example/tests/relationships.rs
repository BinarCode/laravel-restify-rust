mod common;
#[cfg(feature = "mcp")]
use common::Mcp;

use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
#[cfg(feature = "mcp")]
use serde_json::Value;

#[cfg(feature = "mcp")]
fn call(tool: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })
}

#[laravel::test]
async fn the_index_loads_the_relationships_a_client_asks_for(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, third) = common::posts(&taylor).await?;
    let comment = create!(first.comments() { body: "Nice" }).await?;
    create!(first.comments() { body: "Buy watches", flagged_reason: "spam" }).await?;

    app.get("/api/restify/posts?related=user,comments&sort=id")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json(json!({
            "meta": { "total": 3 },
            "data": [{
                "id": first.id.to_string(),
                "type": "posts",
                "attributes": { "title": "Laravel for Rust" },
                "relationships": {
                    "user": { "id": taylor.id.to_string(), "type": "users", "attributes": { "name": "Taylor" } },
                    "comments": [{ "id": comment.id.to_string(), "type": "comments", "attributes": { "body": "Nice", "post_id": first.id } }],
                },
            }],
        }))
        // The flagged comment is left out: the comments repository refuses to show it to Taylor.
        .assert_json_count_at("data.0.relationships.comments", 1)
        .assert_json_count_at("data.2.relationships.comments", 0)
        .assert_json_path("data.2.id", third.id.to_string())
        // A loaded relationship isn't an attribute. A related resource shows only its repository's
        // fields, so what that repository hides stays hidden.
        .assert_json_missing_path("data.0.attributes.user")
        .assert_json_missing_path("data.0.attributes.comments")
        .assert_json_missing_path("data.0.relationships.user.attributes.id")
        .assert_json_missing_path("data.0.relationships.user.attributes.email")
        .assert_json_missing_path("data.0.relationships.user.attributes.api_token")
        .assert_json_missing_path("data.0.relationships.comments.0.attributes.flagged_reason");

    // Without `?related=`, a resource has no relationships.
    app.get("/api/restify/posts")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_missing_path("data.0.relationships");
    app.get("/api/restify/posts?related=")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_missing_path("data.0.relationships");

    Ok(())
}

/// The ids of the resources a relationship shows, in order.
fn ids(resources: &serde_json::Value) -> Vec<String> {
    resources
        .as_array()
        .map(|resources| {
            resources
                .iter()
                .map(|resource| resource["id"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// PHP sends no `ORDER BY` for a many-to-many, so it shows the rows in the order SQLite reads the
/// join table. `team_user` has `unique(team_id, user_id)`, which SQLite reads it through, so a
/// team's members come by user id. `taggables` has no index that starts with `taggable_id`, so
/// SQLite reads it in the order of its `id`: a team's tags come in the order they were attached.
/// Both orders differ from the order the rows were added in, and both must hold on PostgreSQL too.
#[laravel::test]
async fn a_many_to_many_lists_in_the_order_php_reads_the_join_table(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let team: i64 = db::table("teams")
        .insert_get_id(
            db::values! { name: "Core", created_at: laravel::now(), updated_at: laravel::now() },
            "id",
        )
        .await?;
    let mut tags = Vec::new();
    for name in ["first", "second", "third"] {
        let tag: i64 = db::table("tags")
            .insert_get_id(
                db::values! { name: name, created_at: laravel::now(), updated_at: laravel::now() },
                "id",
            )
            .await?;
        tags.push(tag);
    }
    // Attached in another order than the keys: third, first, second.
    for tag in [tags[2], tags[0], tags[1]] {
        db::table("taggables")
            .insert(db::values! { tag_id: tag, taggable_type: "team", taggable_id: team })
            .await?;
    }
    // Abigail joined before Taylor, but Taylor's key is lower.
    for user in [abigail.id, taylor.id] {
        db::table("team_user")
            .insert(db::values! { team_id: team, user_id: user, role: "member" })
            .await?;
    }

    let answer = app
        // A team shown on its own lists two related models unless the client asks for more.
        .get(format!(
            "/api/restify/teams/{team}?related=tags,users&relatablePerPage=10"
        ))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .json();

    assert_eq!(
        ids(&answer["data"]["relationships"]["tags"]),
        [tags[2], tags[0], tags[1]].map(|tag| tag.to_string())
    );
    assert_eq!(
        ids(&answer["data"]["relationships"]["users"]),
        [taylor.id, abigail.id].map(|user| user.to_string())
    );

    Ok(())
}

#[laravel::test]
async fn a_post_is_shown_with_its_relationships(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;
    let url = format!("/api/restify/posts/{}", first.id);

    app.get(format!("{url}?related=user"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json(json!({
            "data": {
                "id": first.id.to_string(),
                "attributes": { "title": "Laravel for Rust" },
                "relationships": { "user": { "id": taylor.id.to_string(), "type": "users", "attributes": { "name": "Taylor" } } },
            },
        }))
        .assert_json_missing_path("data.relationships.comments")
        .assert_json_missing_path("data.attributes.user");

    app.get(&url)
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_missing_path("data.relationships");

    Ok(())
}

#[laravel::test]
async fn names_the_repository_does_not_list_are_ignored(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.get("/api/restify/posts?related=user,author")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.0.relationships.user.type", "users")
        .assert_json_missing_path("data.0.relationships.author");
    app.get(format!("/api/restify/posts/{}?related=author", first.id))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_missing_path("data.relationships");

    Ok(())
}

#[laravel::test]
async fn a_chain_deeper_than_the_limit_is_refused(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::posts(&taylor).await?;

    // Three levels, the default limit, are served.
    app.get("/api/restify/posts?related=user.posts.user")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path(
            "data.0.relationships.user.relationships.posts.0.relationships.user.type",
            "users",
        );
    // A fourth answers 422 and names the limit, with either name of the parameter.
    app.get("/api/restify/posts?related=user.posts.user.posts")
        .acting_as(&taylor)
        .await
        .assert_status(422)
        .assert_json_path("errors.related.0", "`user.posts.user.posts` goes 4 relationships deep, and at most 3 are allowed. Ask for the deeper relationships in another request, starting from the related repository. The limit is `RESTIFY_RELATED_MAX_DEPTH`.");
    app.get("/api/restify/posts?include=user.posts.user.posts")
        .acting_as(&taylor)
        .await
        .assert_status(422)
        .assert_json_count_at("errors.include", 1);

    Ok(())
}

/// At most two relationships in one request.
fn app_with_two_related() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().related_max_paths = 2;
        })
        .create()
}

#[laravel::test(app = app_with_two_related)]
async fn a_request_naming_more_relationships_than_the_limit_is_refused(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::posts(&taylor).await?;

    app.get("/api/restify/posts?related=user,comments")
        .acting_as(&taylor)
        .await
        .assert_ok();
    // `comments.user` counts twice: the comments, and their authors.
    app.get("/api/restify/posts?related=user,comments.user")
        .acting_as(&taylor)
        .await
        .assert_status(422)
        .assert_json_path("errors.related.0", "The request names 3 relationships, counting each one inside another, and at most 2 are allowed. Ask for fewer, or split them over several requests. The limit is `RESTIFY_RELATED_MAX_PATHS`.");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = common::direct_mcp)]
async fn a_tool_refuses_a_chain_deeper_than_the_limit(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::posts(&taylor).await?;

    app.post("/mcp/restify")
        .token("taylor-token")
        .message(call("posts-index-tool", json!({ "include": "user.posts.user.posts" })))
        .await
        .assert_json(json!({ "result": { "isError": true, "content": [{ "text": "`user.posts.user.posts` goes 4 relationships deep, and at most 3 are allowed. Ask for the deeper relationships in another request, starting from the related repository. The limit is `RESTIFY_RELATED_MAX_DEPTH`." }] } }));

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = common::direct_mcp)]
async fn agents_load_relationships_through_the_tools(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;
    create!(first.comments() { body: "Nice" }).await?;
    let mcp = || app.post("/mcp/restify").token("taylor-token");

    // As in PHP, the list and the show tool take the relationships as `include`. `global-search`
    // comes first, then the profile tool, since the app adds it before the repositories.
    mcp()
        .message(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .await
        .assert_json(json!({ "result": { "tools": [
            { "name": "global-search" },
            { "name": "users-profile-tool" },
            { "name": "posts-index-tool", "inputSchema": { "properties": { "include": { "type": "string" } } } },
            { "name": "posts-show-tool", "inputSchema": { "properties": { "include": { "type": "string" } } } },
        ] } }));

    mcp()
        .message(call(
            "posts-index-tool",
            json!({ "include": "user,comments", "id": first.id }),
        ))
        .await
        .assert_json(json!({ "result": { "isError": false, "structuredContent": { "data": [{
            "relationships": {
                "user": { "type": "users", "attributes": { "name": "Taylor" } },
                "comments": [{ "type": "comments", "attributes": { "body": "Nice" } }],
            },
        }] } } }));

    // The show tool answers with the resource itself, without the `data` key.
    mcp()
        .message(call(
            "posts-show-tool",
            json!({ "id": first.id, "include": "comments" }),
        ))
        .await
        .assert_json(json!({ "result": { "isError": false, "structuredContent": {
            "relationships": { "comments": [{ "type": "comments", "attributes": { "body": "Nice" } }] },
        } } }))
        .assert_json_missing_path("result.structuredContent.relationships.user");

    mcp()
        .message(call("posts-show-tool", json!({ "id": first.id, "include": "author" })))
        .await
        .assert_json(json!({ "result": { "isError": false } }))
        .assert_json_missing_path("result.structuredContent.relationships");

    Ok(())
}

#[laravel::test]
async fn the_list_command_names_the_relationships(app: Application) {
    app.command("restify:list")
        .await
        .assert_successful()
        .assert_output_contains("user, comments, tags");

    app.command("restify:list --json")
        .await
        .assert_successful()
        .assert_output_contains("\"related\": [\n        \"user\",\n        \"comments\",\n        \"tags\"\n      ]");
}
