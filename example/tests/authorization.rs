mod common;
#[cfg(feature = "mcp")]
use common::Mcp;

use app::models::Tag;
use laravel::model::create;
use laravel::testing::prelude::*;

/// `TagRepository::authorize` allows `Action::AllowRestify` to admins alone, so nobody else
/// reaches anything of the repository.
#[laravel::test]
async fn a_repository_may_refuse_a_user_altogether(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let admin = common::admin("Abigail").await?;
    let tag = create!(Tag { name: "rust" }).await?;
    let url = format!("/api/restify/tags/{}", tag.id);

    app.get("/api/restify/tags").acting_as(&taylor).await.assert_forbidden();
    app.get(&url).acting_as(&taylor).await.assert_forbidden();
    // The refusal comes before the model is looked for, so it doesn't say which tags exist.
    app.get("/api/restify/tags/999999")
        .acting_as(&taylor)
        .await
        .assert_forbidden();
    app.post("/api/restify/tags")
        .acting_as(&taylor)
        .json(json!({ "name": "php" }))
        .await
        .assert_forbidden();
    app.assert_database_count("tags", 1).await;

    app.get("/api/restify/tags")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("data.0.attributes", json!({ "name": "rust" }));
    app.get(&url).acting_as(&admin).await.assert_ok();

    // `TagRepository` doesn't set `const MCP`, so agents get no tag tool at all.
    #[cfg(feature = "mcp")]
    app.post("/mcp/restify")
        .token("taylor-token")
        .message(json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "tags-index-tool", "arguments": {} },
        }))
        .await
        .assert_json(json!({ "error": { "code": -32602, "message": "Tool [tags-index-tool] not found." } }));

    Ok(())
}

/// `UserRepository` lets a user change themselves, and nobody create a user.
#[laravel::test]
async fn an_action_the_repository_does_not_name_is_refused(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;

    app.post("/api/restify/users")
        .acting_as(&taylor)
        .json(json!({ "name": "New", "email": "new@example.com" }))
        .await
        .assert_forbidden();
    app.patch(format!("/api/restify/users/{}", abigail.id))
        .acting_as(&taylor)
        .json(json!({ "name": "Renamed" }))
        .await
        .assert_forbidden();
    app.patch(format!("/api/restify/users/{}", taylor.id))
        .acting_as(&taylor)
        .json(json!({ "name": "Taylor O." }))
        .await
        .assert_ok()
        .assert_json_path("data.attributes.name", "Taylor O.")
        // Taylor is no admin, so not even their own email is shown.
        .assert_json_missing_path("data.attributes.email");
    app.post("/api/restify/users/bulk")
        .acting_as(&taylor)
        .json(json!([{ "name": "New", "email": "new@example.com" }]))
        .await
        .assert_forbidden();

    app.assert_database_count("users", 2).await;

    Ok(())
}

/// `CommentRepository::creating` sets the author, which no field shows and no input sets.
#[laravel::test]
async fn a_hook_sets_a_column_no_field_shows(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (post, _, _) = common::posts(&taylor).await?;

    app.post("/api/restify/comments")
        .acting_as(&taylor)
        .json(json!({ "post_id": post.id, "body": "Nice", "user_id": taylor.id + 1 }))
        .await
        .assert_created()
        .assert_json_path("data.type", "comments")
        .assert_json_path("data.attributes.body", "Nice")
        .assert_json_missing_path("data.attributes.user_id");
    app.assert_database_has("comments", json!({ "body": "Nice", "user_id": taylor.id }))
        .await;

    app.post("/api/restify/comments")
        .acting_as(&taylor)
        .json(json!({ "post_id": 999_999, "body": "Lost" }))
        .await
        .assert_unprocessable();

    Ok(())
}

/// The example app, plus the milestones and their tasks.
fn tasks() -> Application {
    app::testing::configure_with(
        app::restify()
            .repository::<app::models::MilestoneRepository>()
            .repository::<app::models::TaskRepository>(),
    )
    .create()
}

/// `TaskPolicy::update` is `async`, because it reads the task's milestone from the database.
/// Anyone may change a task until its milestone is past due. After that, only an admin may.
#[laravel::test(app = tasks)]
async fn an_async_policy_reads_a_related_model(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let admin = common::admin("Abigail").await?;

    let mut tasks = Vec::new();
    for (title, due_on) in [("Past", json!("2020-01-31")), ("Open", json!(null))] {
        let milestone = app
            .post("/api/restify/milestones")
            .acting_as(&taylor)
            .json(json!({ "title": title, "due_on": due_on }))
            .await
            .assert_created()
            .json();
        let milestone_id: u64 = milestone["data"]["id"]
            .as_str()
            .unwrap_or_default()
            .parse()
            .unwrap_or_default();
        let task = app
            .post("/api/restify/tasks")
            .acting_as(&taylor)
            .json(json!({ "milestone_id": milestone_id, "title": format!("{title} task") }))
            .await
            .assert_created()
            .json();
        tasks.push(format!(
            "/api/restify/tasks/{}",
            task["data"]["id"].as_str().unwrap_or_default()
        ));
    }
    let (past, open) = (&tasks[0], &tasks[1]);

    app.patch(open)
        .acting_as(&taylor)
        .json(json!({ "title": "Renamed" }))
        .await
        .assert_ok();
    app.patch(past)
        .acting_as(&taylor)
        .json(json!({ "title": "Renamed" }))
        .await
        .assert_forbidden();
    app.patch(past)
        .acting_as(&admin)
        .json(json!({ "title": "Renamed by an admin" }))
        .await
        .assert_ok()
        .assert_json_path("data.attributes.title", "Renamed by an admin");

    Ok(())
}
