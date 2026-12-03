use laravel::testing::prelude::*;

#[laravel::test]
async fn the_list_command_describes_what_the_application_serves(app: Application) {
    let list = app.command("restify:list").await;
    list.assert_successful()
        .assert_output_contains("posts")
        .assert_output_contains("/api/restify/posts");
    #[cfg(feature = "mcp")]
    list.assert_error_output_contains("POST /mcp/restify");
    #[cfg(not(feature = "mcp"))]
    list.assert_error_output_contains("The MCP server is turned off.");

    let json = app.command("restify:list --json").await;
    json.assert_successful()
        .assert_output_contains("\"uri_key\": \"posts\"");
    #[cfg(feature = "mcp")]
    json.assert_output_contains("\"posts-index-tool\"");
    #[cfg(not(feature = "mcp"))]
    json.assert_output_contains("\"tools\": []");
}

/// Posts with a getter, and no `const MCP`: the MCP server serves no tool for them.
struct QuietPosts;

impl restify::Repository for QuietPosts {
    type Model = app::models::Post;
    type Store = app::models::NewPost;
    type Update = app::models::EditPost;

    fn uri_key() -> String {
        "quiet-posts".to_owned()
    }

    fn getters() -> Vec<restify::Custom<app::models::Post>> {
        vec![restify::Custom::index::<app::models::PostStatsGetter>()]
    }

    async fn authorize(
        _action: restify::Action,
        _request: &Request,
        _post: Option<&app::models::Post>,
    ) -> laravel::Result<()> {
        Ok(())
    }
}

fn quiet_posts() -> Application {
    app::testing::configure_with(app::restify().repository::<QuietPosts>()).create()
}

/// The list names an action's or a getter's MCP tool only when the MCP server serves it, as
/// `tools/list` does.
#[laravel::test(app = quiet_posts)]
async fn the_list_command_names_only_the_tools_the_server_serves(app: Application) {
    let json = app.command("restify:list --json").await;
    json.assert_successful();
    let registry: serde_json::Value = serde_json::from_str(json.output()).expect("the list as JSON");
    let tool_of = |uri_key: &str| {
        let repository = registry["repositories"]
            .as_array()
            .and_then(|repositories| repositories.iter().find(|repository| repository["uri_key"] == uri_key))
            .expect("the repository is listed");
        assert_eq!(repository["getters"][0]["uri_key"], "stats");

        repository["getters"][0]["tool"].clone()
    };

    assert_eq!(tool_of("quiet-posts"), serde_json::Value::Null);
    #[cfg(feature = "mcp")]
    assert_eq!(tool_of("posts"), "posts-stats-getter-tool");
    #[cfg(not(feature = "mcp"))]
    assert_eq!(tool_of("posts"), serde_json::Value::Null);

    // In the table, the getter's last cell, its MCP tool, is `-`.
    let table = app.command("restify:list").await;
    table.assert_successful();
    let row = table
        .output()
        .lines()
        .find(|line| line.contains("GET /api/restify/quiet-posts/getters/stats"))
        .expect("the getter's row");
    let cells: Vec<&str> = row
        .split('┆')
        .map(|cell| cell.trim_matches(|c: char| c == '│' || c.is_whitespace()))
        .collect();
    assert_eq!(cells.last(), Some(&"-"), "{row}");
}

/// The commands of a feature the application turned off don't exist.
#[cfg(not(feature = "openapi"))]
#[laravel::test]
async fn the_openapi_command_is_left_out_without_its_feature(app: Application) {
    app.command("restify:openapi").await.assert_failed();
}

#[laravel::test]
async fn the_install_command_writes_the_skill_for_coding_agents(app: Application) {
    let directory = std::env::temp_dir().join(format!("restify-install-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a temporary directory");
    std::fs::write(
        directory.join("AGENTS.md"),
        "# App\n\n## Skills\n\n- `database-and-models` — Models.\n",
    )
    .expect("an AGENTS.md");
    let command = format!("restify:install --path {}", directory.display());

    app.command(&command).await.assert_successful();
    // Installing again changes nothing.
    app.command(&command).await.assert_successful();

    let skill = std::fs::read_to_string(directory.join(".agents/skills/building-apis-with-restify/SKILL.md"))
        .expect("the skill");
    let agents = std::fs::read_to_string(directory.join("AGENTS.md")).expect("the AGENTS.md");

    assert!(skill.starts_with("---\nname: building-apis-with-restify\n"));
    assert!(
        directory
            .join(".agents/skills/building-apis-with-restify/scripts/docs-path.sh")
            .exists()
    );
    assert_eq!(agents.matches("building-apis-with-restify").count(), 1);
    assert!(agents.contains("- `database-and-models` — Models.\n- `building-apis-with-restify` — "));

    // The migration skill, next to it.
    let migrate = std::fs::read_to_string(directory.join(".agents/skills/restify-migrate/SKILL.md"))
        .expect("the migration skill");
    assert!(migrate.starts_with("---\nname: restify-migrate\n"));
    assert!(
        directory
            .join(".agents/skills/restify-migrate/scripts/docs-path.sh")
            .exists()
    );
    assert_eq!(agents.matches("`restify-migrate`").count(), 1);
    assert!(agents.contains("- `building-apis-with-restify` — Exposing models"));
    assert!(agents.contains("\n- `restify-migrate` — "));

    // The same files in `.claude/skills`, where Claude Code finds skills and makes them slash commands.
    for name in ["building-apis-with-restify", "restify-migrate"] {
        let agents_skill = directory.join(".agents/skills").join(name);
        let claude_skill = directory.join(".claude/skills").join(name);
        for file in ["SKILL.md", "scripts/docs-path.sh"] {
            assert_eq!(
                std::fs::read(claude_skill.join(file)).expect("the Claude Code copy"),
                std::fs::read(agents_skill.join(file)).expect("the skill"),
                "`.claude/skills/{name}/{file}` differs from `.agents/skills/{name}/{file}`",
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let mode = std::fs::metadata(claude_skill.join("scripts/docs-path.sh"))
                .expect("the script")
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111, "the script is executable");
        }
    }
    assert!(!directory.join("CLAUDE.md").exists(), "no `CLAUDE.md` is created");

    std::fs::remove_dir_all(&directory).expect("the directory is removed");
}
