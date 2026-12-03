#![allow(dead_code)]

use app::models::{Post, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestRequest;
use serde_json::Value;

/// The API token of the user that [`user`] creates.
pub const TOKEN: &str = "test-token";

/// The app with its MCP server in `direct` mode, where each operation is a tool of its own. The
/// default, `wrapper` mode, lists only the four tools that discover and run the operations.
#[cfg(feature = "mcp")]
pub fn direct_mcp() -> laravel::Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().mcp_mode = restify::McpMode::Direct;
        })
        .create()
}

/// Sends a JSON-RPC message to the MCP server as a client does.
pub trait Mcp {
    /// Sends `message` as the JSON body, accepting both JSON and an event stream as the
    /// Streamable HTTP transport requires of every client.
    fn message(self, message: Value) -> TestRequest;
}

impl Mcp for TestRequest {
    fn message(self, message: Value) -> TestRequest {
        self.json(message)
            .header("accept", "application/json, text/event-stream")
    }
}

/// Creates a user with the Sanctum token `{name}-token`, such as `taylor-token`. A token without an
/// id is found by its hash, so the tests send it as it is.
pub async fn user(name: &str) -> laravel::Result<User> {
    let user = create!(User {
        name,
        email: format!("{}@example.com", name.to_lowercase()),
        password: "password",
    })
    .await?;

    let now = laravel::now().timestamp();
    db::table("personal_access_tokens")
        .insert(db::values! {
            tokenable_type: "user",
            tokenable_id: user.id,
            name: "test",
            token: User::hash_token(&format!("{}-token", name.to_lowercase())),
            abilities: r#"["*"]"#,
            created_at: now,
            updated_at: now,
        })
        .await?;

    Ok(user)
}

/// Creates a user who administers the blog, with the same token as [`user`] gives.
pub async fn admin(name: &str) -> laravel::Result<User> {
    let mut admin = user(name).await?;
    update!(admin { is_admin: true }).await?;

    Ok(admin)
}

/// Creates three posts by `author`: 10, 30 (featured) and 20 votes, in that order.
pub async fn posts(author: &User) -> laravel::Result<(Post, Post, Post)> {
    let first = create!(Post {
        user: author,
        title: "Laravel for Rust",
        body: "A new framework",
        votes: 10
    })
    .await?;
    let second = create!(Post {
        user: author,
        title: "Restify",
        body: "APIs for humans and agents",
        votes: 30,
        featured: true
    })
    .await?;
    let third = create!(Post {
        user: author,
        title: "Untitled draft",
        votes: 20,
        internal_notes: "do not leak"
    })
    .await?;

    Ok((first, second, third))
}
