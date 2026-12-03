//! Actions and getters beyond the `actions` and `getters` cassettes, which replay the HTTP endpoints: the same
//! operations as MCP tools, and `restify:list`.

mod common;
#[cfg(feature = "mcp")]
use common::Mcp;

use app::models::{EditPost, NewPost, Post};
use laravel::db::Builder;
use laravel::model::update;
use laravel::testing::prelude::*;
use restify::{Action, Custom, CustomAction, Field, NoInput, Reply, Repository};
#[cfg(feature = "mcp")]
use serde_json::Value;

#[cfg(feature = "mcp")]
fn call(tool: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })
}

#[cfg(feature = "mcp")]
async fn published(post: &Post) -> laravel::Result<bool> {
    Ok(Post::find_or_fail(post.id).await?.published_at.is_some())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = common::direct_mcp)]
async fn actions_and_getters_are_mcp_tools(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    common::user("Abigail").await?;
    let (first, _, draft) = common::posts(&taylor).await?;
    let mcp = |token: &str| app.post("/mcp/restify").token(token);

    // PHP's names, schemas and annotations: an action on the list asks for `resources`, and an
    // action on one post for its `id`. `global-search`, the profile tool and the five post tools
    // come first.
    mcp("taylor-token")
        .message(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .await
        .assert_json(json!({ "result": { "tools": [
            {}, {}, {}, {}, {}, {}, {},
            {
                "name": "posts-publish-posts-action-action-tool",
                "annotations": { "openWorldHint": true },
                "inputSchema": { "required": ["resources"] },
            },
            { "name": "posts-publish-post-action-action-tool", "inputSchema": { "required": ["id"] } },
            {
                "name": "posts-export-posts-action-action-tool",
                // A standalone action runs on no post, so it takes no `resources`.
                "inputSchema": { "properties": { "format": { "type": "string" } }, "required": ["format"] },
            },
            { "name": "posts-stats-getter-tool", "annotations": { "readOnlyHint": true } },
            { "name": "posts-word-count-getter-tool", "annotations": { "readOnlyHint": true }, "inputSchema": { "required": ["id"] } },
        ] } }))
        // `can_see` hides the archive action from users who aren't admins, so it isn't a tool.
        .assert_json_path_where("result.tools", |tools: Vec<Value>| {
            !tools.iter().any(|tool| tool["name"] == "posts-archive-posts-action-action-tool")
        });

    // The same code as the endpoints: `can_run`, validation and unknown records. A refusal of
    // `can_run` is an answer, not a failed call, as in PHP.
    mcp("abigail-token")
        .message(call(
            "posts-publish-posts-action-action-tool",
            json!({ "repositories": [first.id] }),
        ))
        .await
        .assert_json(
            json!({ "result": { "isError": false, "structuredContent": { "action": "publish-posts-action" } } }),
        )
        .assert_json_structure(json!({ "result": { "structuredContent": ["error", "action"] } }));
    mcp("taylor-token")
        .message(call(
            "posts-export-posts-action-action-tool",
            json!({ "format": "xml" }),
        ))
        .await
        .assert_json_path("result.isError", true);
    mcp("taylor-token")
        .message(call("posts-publish-post-action-action-tool", json!({ "id": "999999" })))
        .await
        .assert_json(
            json!({ "result": { "isError": true, "content": [{ "text": "An internal server error occurred." }] } }),
        );
    assert!(!published(&first).await?);

    // PHP's tool reads the ids from `repositories`, not from the `resources` its schema lists.
    mcp("taylor-token")
        .message(call(
            "posts-publish-posts-action-action-tool",
            json!({ "resources": [first.id.to_string()] }),
        ))
        .await
        .assert_json_path("result.structuredContent.result.data.published", json!([]));
    assert!(!published(&first).await?);

    mcp("taylor-token")
        .message(call(
            "posts-publish-posts-action-action-tool",
            json!({ "repositories": [first.id] }),
        ))
        .await
        .assert_json(json!({ "result": { "isError": false, "structuredContent": {
            "success": true,
            "action": "publish-posts-action",
            "result": { "data": { "published": [first.id] } },
        } } }));
    assert!(published(&first).await?);
    mcp("taylor-token")
        .message(call("posts-publish-post-action-action-tool", json!({ "id": draft.id })))
        .await
        .assert_json_path("result.structuredContent.result.message", "Post published.");
    mcp("abigail-token")
        .message(call("posts-word-count-getter-tool", json!({ "id": first.id })))
        .await
        .assert_json(json!({ "result": { "structuredContent": { "getter": "word-count", "result": { "data": { "words": 3 } } } } }));

    Ok(())
}

#[laravel::test]
async fn the_list_command_shows_actions_and_getters(app: Application) {
    let list = app.command("restify:list").await;
    list.assert_successful()
        .assert_output_contains("POST /api/restify/posts/{id}/actions?action=publish-post-action")
        .assert_output_contains("GET /api/restify/posts/getters/stats");
    // The tool column names a tool only when the MCP server serves it.
    #[cfg(feature = "mcp")]
    list.assert_output_contains("posts-word-count-getter-tool");

    app.command("restify:list --json")
        .await
        .assert_successful()
        .assert_output_contains("\"path\": \"/posts/actions?action=publish-posts-action\"")
        .assert_output_contains("\"uri_key\": \"export-posts-action\"");
}

/// A repository over the posts whose one action is offered on the list and on each post, as a PHP
/// action that calls none of `onlyOnIndex()`, `onlyOnShow()` and `standalone()` is.
struct Publishables;

/// Publishes the posts it gets: those of `repositories` on the list, or the post in the URL.
struct PublishAction;

impl CustomAction<Post> for PublishAction {
    const NAME: &'static str = "Publish";
    type Target = Builder<Post>;
    type Input = NoInput;

    async fn can_run(_request: &Request, _post: Option<&Post>) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn handle(_input: NoInput, _request: &Request, posts: Builder<Post>) -> laravel::Result<Reply> {
        let ids = posts.pluck(Post::id).await?;
        update!(Post::query().filter(Post::id.is_in(ids.clone())) {
            published_at: laravel::now(),
        })
        .await?;

        Ok(Reply::data(json!({ "published": ids })))
    }
}

impl Repository for Publishables {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    fn uri_key() -> String {
        "publishables".to_owned()
    }

    fn fields() -> Vec<Field<Post>> {
        vec![Field::new(Post::title)]
    }

    fn actions() -> Vec<Custom<Post>> {
        vec![Custom::index_and_show::<PublishAction>()]
    }

    async fn authorize(_action: Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

fn app_with_publishables() -> Application {
    app::testing::configure_with(app::restify().repository::<Publishables>()).create()
}

/// The ids of the published posts.
async fn published_ids() -> laravel::Result<Vec<i64>> {
    Post::query()
        .filter(Post::published_at.is_not_null())
        .order_by(Post::id)
        .pluck(Post::id)
        .await
}

#[laravel::test(app = app_with_publishables)]
async fn an_action_on_the_list_and_on_one_record_is_offered_and_runs_in_both(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, _, third) = common::posts(&taylor).await?;
    let listed = json!({ "data": [{ "name": "Publish", "uriKey": "publish" }] });

    app.get("/api/restify/publishables/actions")
        .token("taylor-token")
        .await
        .assert_ok()
        .assert_json(listed.clone());
    app.get(format!("/api/restify/publishables/{}/actions", first.id))
        .token("taylor-token")
        .await
        .assert_ok()
        .assert_json(listed);

    // On one post, the action gets that post only.
    app.post(format!("/api/restify/publishables/{}/actions?action=publish", first.id))
        .token("taylor-token")
        .await
        .assert_ok()
        .assert_exact_json(json!({ "data": { "published": [first.id] } }));
    assert_eq!(published_ids().await?, vec![first.id]);

    // On the list, it gets the posts of `repositories`, which it requires.
    app.post("/api/restify/publishables/actions?action=publish")
        .token("taylor-token")
        .json(json!({}))
        .await
        .assert_unprocessable();
    app.post("/api/restify/publishables/actions?action=publish")
        .token("taylor-token")
        .json(json!({ "repositories": [third.id] }))
        .await
        .assert_ok();
    assert_eq!(published_ids().await?, vec![first.id, third.id]);

    Ok(())
}

#[laravel::test]
async fn an_action_on_all_rows_loads_them_a_page_at_a_time(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    common::posts(&taylor).await?;
    let queries = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = queries.clone();
    laravel::db::listen(move |query| {
        if let Ok(mut seen) = seen.lock() {
            seen.push(query.sql.to_lowercase());
        }
    });

    app.post("/api/restify/posts/actions?action=publish-posts-action")
        .acting_as(&taylor)
        .json(json!({ "repositories": "all" }))
        .await
        .assert_ok();

    // `can_run` is asked about each post, read 200 at a time, as Restify for PHP's
    // `Action::$chunkCount`, never the whole table in one query.
    let queries = queries.lock().map(|queries| queries.clone()).unwrap_or_default();
    let reads: Vec<&String> = queries
        .iter()
        .filter(|sql| sql.starts_with("select") && sql.contains("posts"))
        .collect();
    assert!(
        reads.iter().any(|sql| sql.contains("limit")),
        "no read of the posts was limited to a page: {reads:#?}"
    );

    Ok(())
}
