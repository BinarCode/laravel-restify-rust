//! A `unique` rule on an update input that ignores the record being changed: `EditMilestone`,
//! whose `rules` read `restify::updating`, so the record keeps its own value through the endpoint
//! and the MCP tool alike, as `writing.md` says.

mod common;

use app::models::MilestoneRepository;
use laravel::testing::prelude::*;

/// The example app, plus the milestones.
fn milestones() -> Application {
    app::testing::configure_with(app::restify().repository::<MilestoneRepository>()).create()
}

/// Creates a milestone and returns its id.
async fn milestone(app: &Application, user: &app::models::User, title: &str) -> String {
    let answer = app
        .post("/api/restify/milestones")
        .acting_as(user)
        .json(json!({ "title": title }))
        .await
        .assert_created()
        .json();

    answer["data"]["id"].as_str().unwrap_or_default().to_owned()
}

#[laravel::test(app = milestones)]
async fn an_update_may_keep_its_own_unique_value(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let alpha = milestone(&app, &taylor, "Alpha").await;
    milestone(&app, &taylor, "Beta").await;

    // A new milestone can't take a title another one has.
    app.post("/api/restify/milestones")
        .acting_as(&taylor)
        .json(json!({ "title": "Alpha" }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.title.0", "The title has already been taken.");

    // A milestone keeps its own title, with `PUT` and with `PATCH`.
    app.put(format!("/api/restify/milestones/{alpha}"))
        .acting_as(&taylor)
        .json(json!({ "title": "Alpha" }))
        .await
        .assert_ok();
    app.patch(format!("/api/restify/milestones/{alpha}"))
        .acting_as(&taylor)
        .json(json!({ "title": "Alpha", "due_on": "2026-11-20" }))
        .await
        .assert_ok();

    // It can't take another milestone's title.
    app.patch(format!("/api/restify/milestones/{alpha}"))
        .acting_as(&taylor)
        .json(json!({ "title": "Beta" }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.title.0", "The title has already been taken.");

    Ok(())
}

/// The milestones, with an MCP tool for each operation.
#[cfg(feature = "mcp")]
fn milestone_tools() -> Application {
    app::testing::configure_with(app::restify().repository::<MilestoneRepository>())
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().mcp_mode = restify::McpMode::Direct;
        })
        .create()
}

/// The update tool has no URL, but ignores the record it changes as the endpoint does.
#[cfg(feature = "mcp")]
#[laravel::test(app = milestone_tools)]
async fn the_update_tool_may_keep_its_own_unique_value(app: Application) -> laravel::Result<()> {
    use common::Mcp;

    let taylor = common::user("Taylor").await?;
    let alpha = milestone(&app, &taylor, "Alpha").await;
    milestone(&app, &taylor, "Beta").await;
    let update = |title: &str| {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "milestones-update-tool",
            "arguments": { "id": alpha, "title": title },
        } })
    };

    app.post("/mcp/restify")
        .token("taylor-token")
        .message(update("Alpha"))
        .await
        .assert_ok()
        .assert_json_path("result.isError", false);
    app.post("/mcp/restify")
        .token("taylor-token")
        .message(update("Beta"))
        .await
        .assert_ok()
        .assert_json_path("result.isError", true)
        .assert_json_path("result.content.0.text", "The title has already been taken.");

    Ok(())
}
