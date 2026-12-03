//! Replays the MCP cassettes (`mcp-direct`, `mcp-wrapper`, `mcp-read-only`): what Restify for PHP's MCP
//! server answered, sent again to this app's server, and compared as an MCP client sees it, by
//! `restify::testing::replay_mcp`. The differences accepted on purpose are in `divergences.json`.
//!
//! PHP served each mode at its own URL. This app reads the mode from its settings, so each test makes
//! the app of one mode and sends that mode's steps to `/mcp/restify`.

#![cfg(feature = "mcp")]

mod oracle;

use laravel::testing::prelude::*;
use restify::{McpMode, RestifyConfig};

/// The app of one MCP mode, with debug off as in the PHP fixture.
fn app(mode: McpMode, read_only: bool) -> Application {
    app::testing::configure()
        .with_env("APP_DEBUG", "false")
        .with_config(move |config, _| {
            let restify = config.section_mut::<RestifyConfig>();
            restify.mcp_mode = mode;
            restify.mcp_read_only = read_only;
        })
        .create()
}

fn direct() -> Application {
    app(McpMode::Direct, false)
}

fn wrapper() -> Application {
    app(McpMode::Wrapper, false)
}

fn direct_read_only() -> Application {
    app(McpMode::Direct, true)
}

fn wrapper_read_only() -> Application {
    app(McpMode::Wrapper, true)
}

#[laravel::test(app = direct)]
async fn mcp_direct(app: Application) -> laravel::Result<()> {
    replay(&app, "mcp-direct", "/mcp/restify-direct").await
}

#[laravel::test(app = wrapper)]
async fn mcp_wrapper(app: Application) -> laravel::Result<()> {
    replay(&app, "mcp-wrapper", "/mcp/restify").await
}

#[laravel::test(app = direct_read_only)]
async fn mcp_read_only_direct(app: Application) -> laravel::Result<()> {
    replay(&app, "mcp-read-only", "/mcp/restify-read-only").await
}

#[laravel::test(app = wrapper_read_only)]
async fn mcp_read_only_wrapper(app: Application) -> laravel::Result<()> {
    replay(&app, "mcp-read-only", "/mcp/restify-wrapper-read-only").await
}

/// Loads the cassette's seed, then replays its steps that PHP answered at `path` against this app's
/// server.
async fn replay(app: &Application, scenario: &str, path: &str) -> laravel::Result<()> {
    let cassette = oracle::recorded(scenario)?;
    oracle::seed(cassette.seed.as_deref().unwrap_or("blog")).await?;
    restify::testing::replay_mcp(app, &cassette, path, "/mcp/restify", &oracle::accepted()?).await;

    Ok(())
}
