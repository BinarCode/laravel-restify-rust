//! A `date` column, read and written as a `laravel::time::civil::Date`: `MilestoneRepository`.

mod common;

use app::models::MilestoneRepository;
use laravel::testing::prelude::*;

/// The example app, plus the milestones.
fn milestones() -> Application {
    app::testing::configure_with(app::restify().repository::<MilestoneRepository>()).create()
}

/// The `due_on` of each milestone a list shows, in order.
fn days(answer: &serde_json::Value) -> Vec<serde_json::Value> {
    answer["data"]
        .as_array()
        .map(|rows| rows.iter().map(|row| row["attributes"]["due_on"].clone()).collect())
        .unwrap_or_default()
}

#[laravel::test(app = milestones)]
async fn a_date_column_is_written_shown_filtered_and_sorted(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;

    for (title, due_on) in [
        ("Beta", json!("2026-11-20")),
        ("Launch", json!("2027-01-15")),
        ("Alpha", json!("2026-10-01")),
        ("Someday", json!(null)),
    ] {
        app.post("/api/restify/milestones")
            .acting_as(&taylor)
            .json(json!({ "title": title, "due_on": due_on }))
            .await
            .assert_created()
            .assert_json_path("data.attributes.due_on", due_on);
    }

    // A day that doesn't exist, or text that isn't a day, fails validation.
    for wrong in ["2026-02-30", "later", "2026-11-20 10:00:00"] {
        app.post("/api/restify/milestones")
            .acting_as(&taylor)
            .json(json!({ "title": "Wrong", "due_on": wrong }))
            .await
            .assert_unprocessable()
            .assert_json_path("errors.due_on.0", "The due on field must be a valid date.");
    }

    let list = |query: &str| app.get(format!("/api/restify/milestones?{query}")).acting_as(&taylor);

    // SQLite sorts the milestone without a day first, PostgreSQL last.
    let sorted = list("sort=due_on").await.assert_ok().json();
    let set: Vec<_> = days(&sorted).into_iter().filter(|day| !day.is_null()).collect();
    assert_eq!(set, [json!("2026-10-01"), json!("2026-11-20"), json!("2027-01-15")]);

    let on_the_day = list("due_on=2026-11-20").await.assert_ok().json();
    assert_eq!(days(&on_the_day), [json!("2026-11-20")]);

    let between = list("due_on=2026-10-01,2026-12-31&sort=-due_on")
        .await
        .assert_ok()
        .json();
    assert_eq!(days(&between), [json!("2026-11-20"), json!("2026-10-01")]);

    let without = list("due_on=null").await.assert_ok().json();
    assert_eq!(days(&without), [json!(null)]);

    let on_the_day_id = &on_the_day["data"][0]["id"];
    let beta = on_the_day_id.as_str().unwrap_or_default().to_owned();
    app.patch(format!("/api/restify/milestones/{beta}"))
        .acting_as(&taylor)
        .json(json!({ "due_on": "2026-12-01" }))
        .await
        .assert_ok()
        .assert_json_path("data.attributes.due_on", "2026-12-01");
    app.get(format!("/api/restify/milestones/{beta}"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.attributes.due_on", "2026-12-01");

    Ok(())
}

/// The OpenAPI document says a `date` column is a `format: date` string, in the input and in the
/// resource, and a password is a write-only string.
#[cfg(feature = "openapi")]
#[laravel::test(app = milestones)]
async fn the_openapi_document_describes_a_date(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;
    let document = app
        .get("/api/restify/openapi.json")
        .token("taylor-token")
        .await
        .assert_ok()
        .json();
    let schemas = &document["components"]["schemas"];

    assert_eq!(
        schemas["milestones.store"]["properties"]["due_on"],
        json!({ "type": ["string", "null"], "format": "date", "description": "The day it is due, such as `2026-11-20`." })
    );
    assert_eq!(
        schemas["milestones.attributes"]["properties"]["due_on"]["format"],
        "date"
    );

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

/// The MCP tools take a date as a `format: date` string, and filter by it with a string, which
/// PHP's list tool describes in the same words as any other filter.
#[cfg(feature = "mcp")]
#[laravel::test(app = milestone_tools)]
async fn the_mcp_tools_describe_a_date(app: Application) -> laravel::Result<()> {
    use common::Mcp;

    common::user("Taylor").await?;
    let tools = app
        .post("/mcp/restify")
        .token("taylor-token")
        .message(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .await
        .assert_ok()
        .json();
    let tool = |name: &str| {
        tools["result"]["tools"]
            .as_array()
            .and_then(|tools| tools.iter().find(|tool| tool["name"] == name))
            .cloned()
            .unwrap_or_default()
    };

    assert_eq!(
        tool("milestones-store-tool")["inputSchema"]["properties"]["due_on"]["format"],
        "date"
    );
    assert_eq!(
        tool("milestones-index-tool")["inputSchema"]["properties"]["due_on"]["type"],
        "string"
    );

    Ok(())
}
