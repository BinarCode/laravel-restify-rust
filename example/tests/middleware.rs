//! Where a repository's own `middleware()` runs: its routes, its MCP tools, nested routes, the
//! profile and the global search. And where it doesn't: `?related=`.

mod common;
#[cfg(feature = "mcp")]
use common::Mcp;

use app::models::{
    Comment, EditComment, EditPost, EditUser, NewComment, NewPost, NewUser, Post, User, refuse_locked_requests,
};
use laravel::auth::Authenticate;
use laravel::http::MiddlewareGroup;
use laravel::model::create;
use laravel::testing::prelude::*;
use restify::auth::Sanctum;
use restify::{Action, Field, McpTools, Related, Repository, Restify};
use serde_json::Value;

/// Reading is allowed to everyone.
async fn read_only(action: Action) -> laravel::Result<()> {
    match action {
        Action::AllowRestify | Action::Index | Action::Show => Ok(()),
        _ => Err(laravel::abort(403)),
    }
}

/// Posts, with their comments shown through `LockedComments`.
struct LockedPosts;

impl Repository for LockedPosts {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    fn uri_key() -> String {
        "locked-posts".to_owned()
    }

    fn fields() -> Vec<Field<Post>> {
        vec![Field::new(Post::title)]
    }

    fn related() -> Vec<Related<Post>> {
        vec![Related::through::<LockedComments>(Post::comments, |post| {
            &post.comments
        })]
    }

    async fn authorize(action: Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        read_only(action).await
    }
}

/// Comments that a request with the `x-locked` header may not reach.
struct LockedComments;

impl Repository for LockedComments {
    type Model = Comment;
    type Store = NewComment;
    type Update = EditComment;

    const MCP: Option<McpTools> = Some(McpTools::INDEX);

    fn uri_key() -> String {
        "locked-comments".to_owned()
    }

    fn fields() -> Vec<Field<Comment>> {
        vec![Field::new(Comment::body).searchable()]
    }

    fn middleware() -> MiddlewareGroup {
        MiddlewareGroup::default().with(refuse_locked_requests)
    }

    async fn authorize(action: Action, _request: &Request, _comment: Option<&Comment>) -> laravel::Result<()> {
        read_only(action).await
    }
}

impl restify::GlobalSearch for LockedComments {}

fn app() -> Application {
    app::testing::configure_with(
        app::restify()
            .repository::<LockedPosts>()
            .repository::<LockedComments>()
            .global_search::<LockedComments>(),
    )
    .with_config(|config, _| {
        config.section_mut::<restify::RestifyConfig>().mcp_mode = restify::McpMode::Direct;
    })
    .create()
}

/// Creates Taylor, a post and a comment on it, and returns the post.
async fn seed() -> laravel::Result<(User, Post)> {
    let taylor = common::user("Taylor").await?;
    let (post, _, _) = common::posts(&taylor).await?;
    create!(post.comments() { body: "Nice" }).await?;

    Ok((taylor, post))
}

#[laravel::test(app = app)]
async fn the_middleware_runs_on_the_repositorys_own_routes(app: Application) -> laravel::Result<()> {
    let (taylor, _) = seed().await?;

    app.get("/api/restify/locked-comments")
        .acting_as(&taylor)
        .await
        .assert_ok();
    app.get("/api/restify/locked-comments")
        .acting_as(&taylor)
        .header("x-locked", "1")
        .await
        .assert_status(423)
        .assert_json_path("message", "The labels are locked.");

    Ok(())
}

#[laravel::test(app = app)]
async fn the_middleware_runs_on_a_nested_route(app: Application) -> laravel::Result<()> {
    let (taylor, post) = seed().await?;
    let nested = format!("/api/restify/locked-posts/{}/locked-comments", post.id);

    app.get(&nested).acting_as(&taylor).await.assert_ok();
    app.get(&nested)
        .acting_as(&taylor)
        .header("x-locked", "1")
        .await
        .assert_status(423)
        .assert_json_path("message", "The labels are locked.");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app)]
async fn the_middleware_runs_before_the_repositorys_tools(app: Application) -> laravel::Result<()> {
    seed().await?;
    let call = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "locked-comments-index-tool", "arguments": {} },
    });

    app.post("/mcp/restify")
        .token("taylor-token")
        .message(call.clone())
        .await
        .assert_json(json!({ "result": { "isError": false } }));
    app.post("/mcp/restify")
        .token("taylor-token")
        .header("x-locked", "1")
        .message(call)
        .await
        .assert_json(json!({ "result": { "isError": true } }));

    Ok(())
}

#[laravel::test(app = app)]
async fn related_does_not_run_the_middleware(app: Application) -> laravel::Result<()> {
    let (taylor, post) = seed().await?;

    app.get(format!("/api/restify/locked-posts/{}?related=comments", post.id))
        .acting_as(&taylor)
        .header("x-locked", "1")
        .await
        .assert_ok()
        .assert_json_path("data.relationships.comments.0.attributes.body", "Nice");

    Ok(())
}

/// As in Restify for PHP, the global search runs the middleware of each repository it searches,
/// and one refusal refuses the whole search.
#[laravel::test(app = app)]
async fn the_global_search_runs_the_middleware(app: Application) -> laravel::Result<()> {
    let (taylor, _) = seed().await?;

    let found: Value = app
        .get("/api/restify/search?search=Nice")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .json();
    let repositories: Vec<&str> = found["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|result| result["repositoryName"].as_str())
        .collect();
    assert!(repositories.contains(&"locked-comments"), "{found}");

    app.get("/api/restify/search?search=Nice")
        .acting_as(&taylor)
        .header("x-locked", "1")
        .await
        .assert_status(423)
        .assert_json_path("message", "The labels are locked.");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test(app = app)]
async fn the_global_search_tool_runs_the_middleware(app: Application) -> laravel::Result<()> {
    seed().await?;
    let call = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "global-search", "arguments": { "search": "Nice" } },
    });

    app.post("/mcp/restify")
        .token("taylor-token")
        .message(call.clone())
        .await
        .assert_json(json!({ "result": { "isError": false } }));
    app.post("/mcp/restify")
        .token("taylor-token")
        .header("x-locked", "1")
        .message(call)
        .await
        .assert_json(json!({ "result": { "isError": true } }));

    Ok(())
}

/// Users, whose middleware refuses a locked request: the profile's repository.
struct LockedUsers;

impl Repository for LockedUsers {
    type Model = User;
    type Store = NewUser;
    type Update = EditUser;

    fn fields() -> Vec<Field<User>> {
        vec![Field::new(User::name)]
    }

    fn middleware() -> MiddlewareGroup {
        MiddlewareGroup::default().with(refuse_locked_requests)
    }

    async fn authorize(action: Action, _request: &Request, _user: Option<&User>) -> laravel::Result<()> {
        read_only(action).await
    }
}

fn profile_app() -> Application {
    app::testing::configure_with(
        Restify::new()
            .authenticate(Authenticate::via::<Sanctum<User>>())
            .profile::<LockedUsers>()
            .repository::<LockedUsers>(),
    )
    .create()
}

#[laravel::test(app = profile_app)]
async fn the_middleware_runs_on_the_profile(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;

    app.get("/api/restify/profile").acting_as(&taylor).await.assert_ok();
    app.get("/api/restify/profile")
        .acting_as(&taylor)
        .header("x-locked", "1")
        .await
        .assert_status(423);

    Ok(())
}
