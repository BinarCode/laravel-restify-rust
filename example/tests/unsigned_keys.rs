//! Keys of type `u64`, as a new Laravel for Rust application writes them: `TaskRepository`, whose
//! key and foreign key `milestone_id` are `u64`, in `MilestoneRepository`, whose key is `u64`.

mod common;

use app::models::{MilestoneRepository, TaskRepository};
use laravel::testing::prelude::*;
use serde_json::Value;

/// The example app, plus the milestones and their tasks.
fn tasks() -> Application {
    app::testing::configure_with(
        app::restify()
            .repository::<MilestoneRepository>()
            .repository::<TaskRepository>(),
    )
    .create()
}

/// The titles of the tasks a list shows, in order.
fn titles(answer: &Value) -> Vec<Value> {
    answer["data"]
        .as_array()
        .map(|rows| rows.iter().map(|row| row["attributes"]["title"].clone()).collect())
        .unwrap_or_default()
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

/// Creates the tasks Design (2 hours) and Build (8 hours) in a milestone Alpha, and Ship (1 hour)
/// in a milestone Beta. Returns the ids of Alpha and Beta.
async fn plan(app: &Application, user: &app::models::User) -> (String, String) {
    let alpha = milestone(app, user, "Alpha").await;
    let beta = milestone(app, user, "Beta").await;
    for (milestone, title, estimate) in [(&alpha, "Design", 2), (&alpha, "Build", 8), (&beta, "Ship", 1)] {
        app.post("/api/restify/tasks")
            .acting_as(user)
            .json(json!({ "milestone_id": milestone.parse::<u64>().unwrap_or_default(), "title": title, "estimate": estimate }))
            .await
            .assert_created()
            .assert_json_path("data.attributes.milestone_id", milestone.parse::<u64>().unwrap_or_default());
    }

    (alpha, beta)
}

#[laravel::test(app = tasks)]
async fn a_u64_foreign_key_is_matched_sorted_and_searched(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (alpha, beta) = plan(&app, &taylor).await;
    let list = |query: String| app.get(format!("/api/restify/tasks?{query}")).acting_as(&taylor);

    let of_alpha = list(format!("milestone_id={alpha}&sort=id")).await.assert_ok().json();
    assert_eq!(titles(&of_alpha), [json!("Design"), json!("Build")]);

    let not_alpha = list(format!("-milestone_id={alpha}")).await.assert_ok().json();
    assert_eq!(titles(&not_alpha), [json!("Ship")]);

    let by_filter = list(format!("filter[milestone_id]={beta}")).await.assert_ok().json();
    assert_eq!(titles(&by_filter), [json!("Ship")]);

    // A value no `u64` column can hold matches nothing, as a value too large for an `i64` column
    // does: a negative number, and numbers above `i64::MAX`, which PostgreSQL and SQLite can't hold.
    for wrong in [
        "-1",
        "9223372036854775808",
        "18446744073709551615",
        "99999999999999999999",
    ] {
        let none = list(format!("milestone_id={wrong}")).await.assert_ok().json();
        assert_eq!(titles(&none), Vec::<Value>::new(), "milestone_id={wrong}");
    }

    let sorted = list("sort=-milestone_id,id".to_owned()).await.assert_ok().json();
    assert_eq!(titles(&sorted), [json!("Ship"), json!("Design"), json!("Build")]);

    // The key, matched and searched.
    let first = of_alpha["data"][0]["id"].as_str().unwrap_or_default().to_owned();
    let by_id = list(format!("id={first}")).await.assert_ok().json();
    assert_eq!(titles(&by_id), [json!("Design")]);
    let found = list(format!("search={first}")).await.assert_ok().json();
    assert!(titles(&found).contains(&json!("Design")), "{found}");

    // A `u32` column, matched as a range.
    let short = list("estimate=1,2&sort=id".to_owned()).await.assert_ok().json();
    assert_eq!(titles(&short), [json!("Design"), json!("Ship")]);

    Ok(())
}

#[laravel::test(app = tasks)]
async fn u64_keys_find_show_and_relate_records(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (alpha, _) = plan(&app, &taylor).await;

    // The nested route, and the relationship both ways.
    let nested = app
        .get(format!("/api/restify/milestones/{alpha}/tasks?sort=id"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .json();
    assert_eq!(titles(&nested), [json!("Design"), json!("Build")]);

    app.get(format!("/api/restify/milestones/{alpha}?include=tasks"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_count_at("data.relationships.tasks", 2);

    let design = nested["data"][0]["id"].as_str().unwrap_or_default().to_owned();
    app.get(format!("/api/restify/tasks/{design}?include=milestone"))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.relationships.milestone.id", alpha.clone());

    // A key no `u64` column holds is not found.
    for wrong in ["-1", "18446744073709551615", "abc"] {
        app.get(format!("/api/restify/tasks/{wrong}"))
            .acting_as(&taylor)
            .await
            .assert_not_found();
    }

    // A task in a milestone that doesn't exist fails validation.
    app.post("/api/restify/tasks")
        .acting_as(&taylor)
        .json(json!({ "milestone_id": 999_999, "title": "Lost" }))
        .await
        .assert_unprocessable();

    Ok(())
}

/// A form body, as an upload sends, holds only text: a number goes as a string, and the input
/// reads it as its number type. `files.md` shows this.
#[laravel::test(app = tasks)]
async fn a_form_sends_numbers_as_text(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let milestone = milestone(&app, &taylor, "Alpha").await;

    app.post("/api/restify/tasks")
        .acting_as(&taylor)
        .form(json!({ "milestone_id": milestone, "title": "Design", "estimate": 2.to_string() }))
        .await
        .assert_created()
        .assert_json_path(
            "data.attributes.milestone_id",
            milestone.parse::<u64>().unwrap_or_default(),
        )
        .assert_json_path("data.attributes.estimate", 2);

    Ok(())
}

/// The tasks, with an MCP tool for each operation.
#[cfg(feature = "mcp")]
fn task_tools() -> Application {
    app::testing::configure_with(
        app::restify()
            .repository::<MilestoneRepository>()
            .repository::<TaskRepository>(),
    )
    .with_config(|config, _| {
        config.section_mut::<restify::RestifyConfig>().mcp_mode = restify::McpMode::Direct;
    })
    .create()
}

/// The list tool filters by a `u64` foreign key as `GET /tasks` does, and describes it as an
/// integer.
#[cfg(feature = "mcp")]
#[laravel::test(app = task_tools)]
async fn the_mcp_list_tool_matches_a_u64_foreign_key(app: Application) -> laravel::Result<()> {
    use common::Mcp;

    let taylor = common::user("Taylor").await?;
    let (_, beta) = plan(&app, &taylor).await;
    let mcp = |message: Value| app.post("/mcp/restify").token("taylor-token").message(message);

    let tools = mcp(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .await
        .assert_ok()
        .json();
    let index = tools["result"]["tools"]
        .as_array()
        .and_then(|tools| tools.iter().find(|tool| tool["name"] == "tasks-index-tool"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(index["inputSchema"]["properties"]["milestone_id"]["type"], "integer");

    mcp(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "tasks-index-tool",
        "arguments": { "milestone_id": beta.parse::<u64>().unwrap_or_default() },
    } }))
    .await
    .assert_ok()
    .assert_json_path("result.isError", false)
    .assert_json_count_at("result.structuredContent.data", 1)
    .assert_json_path("result.structuredContent.data.0.attributes.title", "Ship");

    Ok(())
}

/// The OpenAPI document describes a `u64` column as an integer.
#[cfg(feature = "openapi")]
#[laravel::test(app = tasks)]
async fn the_openapi_document_describes_a_u64_column(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;
    let document = app
        .get("/api/restify/openapi.json")
        .token("taylor-token")
        .await
        .assert_ok()
        .json();
    let schemas = &document["components"]["schemas"];

    assert_eq!(
        schemas["tasks.attributes"]["properties"]["milestone_id"]["type"],
        "integer"
    );
    assert_eq!(schemas["tasks.store"]["properties"]["milestone_id"]["type"], "integer");

    Ok(())
}
