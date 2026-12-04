//! The test examples of the guides, so they compile and pass as the guides show them. Each module's
//! body is one guide's block, character for character, and `the_guides_show_these_examples`
//! fails when they differ. Change an example here first, then copy it to its guide.

/// testing.md, "Testing endpoints".
mod testing_endpoints {
    use app::models::User;
    use laravel::testing::prelude::*;

    #[laravel::test]
    async fn a_post_is_stored_for_the_logged_in_user(app: Application) -> laravel::Result<()> {
        let taylor = User::factory().create().await?;

        app.post("/api/restify/posts")
            .acting_as(&taylor)
            .json(json!({ "title": "Hello", "votes": 3 }))
            .await
            .assert_status(201)
            .assert_json(json!({
                "data": { "type": "posts", "attributes": { "title": "Hello", "votes": 3, "user_id": taylor.id } },
            }));

        app.assert_database_has("posts", json!({ "title": "Hello", "user_id": taylor.id }))
            .await;

        Ok(())
    }
}

/// files.md, "Testing uploads".
mod testing_uploads {
    use app::models::User;
    use laravel::http::client::Attachment;
    use laravel::storage;
    use laravel::testing::prelude::*;

    #[laravel::test]
    async fn an_upload_is_stored(app: Application) -> laravel::Result<()> {
        let disk = storage::fake("public")?;
        let taylor = User::factory().create().await?;
        let pdf = b"%PDF-1.4\n%%EOF\n".to_vec();

        let created = app
            .post("/api/restify/documents")
            .acting_as(&taylor)
            .form(json!({ "title": "Report" }))
            .attach("attachment", Attachment::from_data(pdf, "report.pdf"))
            .await;
        created.assert_created();
        let path = created.json()["data"]["attributes"]["attachment"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        disk.assert_exists(&path).await;

        Ok(())
    }
}

/// testing.md, "Testing MCP tools".
#[cfg(feature = "mcp")]
mod testing_mcp_tools {
    use app::models::User;
    use laravel::testing::TestRequest;
    use laravel::testing::prelude::*;
    use restify::{McpMode, RestifyConfig};
    use serde_json::Value;

    pub trait Mcp {
        fn message(self, message: Value) -> TestRequest;
    }

    impl Mcp for TestRequest {
        fn message(self, message: Value) -> TestRequest {
            self.json(message)
                .header("accept", "application/json, text/event-stream")
        }
    }

    /// The app with its MCP server in `direct` mode.
    pub fn direct_mcp() -> Application {
        app::testing::configure()
            .with_config(|config, _| {
                config.section_mut::<RestifyConfig>().mcp_mode = McpMode::Direct;
            })
            .create()
    }

    fn call(tool: &str, arguments: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })
    }

    #[laravel::test(app = direct_mcp)]
    async fn an_agent_creates_a_post(app: Application) -> laravel::Result<()> {
        let taylor = User::factory().create().await?;

        app.post("/mcp/restify")
            .acting_as(&taylor)
            .message(call("posts-store-tool", json!({ "title": "From an agent" })))
            .await
            .assert_ok()
            .assert_json(json!({ "result": { "isError": false, "structuredContent": { "data": {
                "attributes": { "title": "From an agent" },
            } } } }));

        Ok(())
    }

    /// testing.md: a refused or invalid call still answers `200`.
    #[laravel::test(app = direct_mcp)]
    async fn an_invalid_call_answers_200(app: Application) -> laravel::Result<()> {
        let taylor = User::factory().create().await?;

        app.post("/mcp/restify")
            .acting_as(&taylor)
            .message(call("posts-store-tool", json!({ "title": "" })))
            .await
            .assert_json_path("result.isError", true)
            .assert_json_path("result.content.0.text", "A post needs a title.");

        Ok(())
    }
}

/// The body of `mod name { .. }` in this file, without its indent, up to `end`: the line that
/// starts what isn't in the guide, or the module's closing brace.
fn module_body(file: &str, name: &str, end: &str) -> String {
    let start = file.find(&format!("mod {name} {{\n")).expect("the module") + format!("mod {name} {{\n").len();
    let length = file[start..].find(end).expect("the module's end");

    file[start..start + length]
        .trim_end()
        .lines()
        .map(|line| line.strip_prefix("    ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The ```rust block of a guide that contains `marker`.
fn guide_block<'a>(guide: &'a str, marker: &str) -> &'a str {
    guide
        .split("```rust\n")
        .skip(1)
        .map(|rest| &rest[..rest.find("```").expect("the block ends")])
        .find(|block| block.contains(marker))
        .expect("the guide has the example")
        .trim_end()
}

#[test]
fn the_guides_show_these_examples() {
    let file = include_str!("guide_examples.rs");
    let testing = include_str!("../../restify/docs/testing.md");
    let files = include_str!("../../restify/docs/files.md");

    for (guide, markdown, module, end, marker) in [
        (
            "testing.md",
            testing,
            "testing_endpoints",
            "\n}\n",
            "fn a_post_is_stored_for_the_logged_in_user",
        ),
        ("files.md", files, "testing_uploads", "\n}\n", "fn an_upload_is_stored"),
        (
            "testing.md",
            testing,
            "testing_mcp_tools",
            "\n    /// testing.md: a refused",
            "fn an_agent_creates_a_post",
        ),
    ] {
        assert_eq!(
            guide_block(markdown, marker),
            module_body(file, module, end),
            "The example with `{marker}` in {guide} differs from `mod {module}` in tests/guide_examples.rs, which runs it. Copy the module's body to the guide."
        );
    }

    // filtering.md, "Advanced filters", shows the example app's `votes_compared`.
    let article = include_str!("../src/models/article.rs");
    let start = article
        .find("/// The votes compared")
        .expect("the function's doc comment");
    let length = article[start..].find("\n}\n").expect("the function's end") + 2;
    assert_eq!(
        guide_block(include_str!("../../restify/docs/filtering.md"), "fn votes_compared"),
        &article[start..start + length],
        "The example in filtering.md, \"Advanced filters\", differs from `votes_compared` in example/src/models/article.rs. Copy the function to the guide."
    );

    // mcp.md, "Calling the MCP server from a browser", shows the example app's whole
    // `src/config/cors.rs`, which `tests/mcp.rs` calls the server through.
    assert_eq!(
        guide_block(include_str!("../../restify/docs/mcp.md"), "fn cors()"),
        include_str!("../src/config/cors.rs").trim_end(),
        "The example in mcp.md, \"Calling the MCP server from a browser\", differs from example/src/config/cors.rs. Copy the file to the guide."
    );

    // testing.md, "Testing on SQLite", shows the example app's whole `src/testing.rs`, which every
    // test here runs.
    assert_eq!(
        guide_block(testing, "fn wait_for_the_previous_test"),
        include_str!("../src/testing.rs").trim_end(),
        "The example in testing.md, \"Testing on SQLite\", differs from example/src/testing.rs. Copy the file to the guide."
    );
}
