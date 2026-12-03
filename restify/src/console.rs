//! The commands Restify adds to an application.

use std::path::PathBuf;

use laravel::Application;
use laravel::console::{Console, command};
use laravel::container::Inject;

use crate::registry::Registry;

/// The script each skill runs to find the guides of the installed version. Both skills get the same
/// file. It is kept once, in the `restify-migrate` folder, because the Composer package of the PHP
/// helper ships that folder whole and writes it into PHP applications.
const DOCS_PATH: &str = include_str!("../skills/restify-migrate/scripts/docs-path.sh");

/// Where the skills go. `.agents/skills` is the folder agents share, and the one the guides name.
/// Claude Code reads skills only from `.claude/skills`, and only skills there are slash commands
/// such as `/restify-migrate`, so the same files go there too.
const SKILL_DIRS: [&str; 2] = [".agents/skills", ".claude/skills"];

/// The skills `restify:install` writes: each one's name, its `SKILL.md`, and its line in `AGENTS.md`.
const SKILLS: [(&str, &str, &str); 2] = [
    (
        "building-apis-with-restify",
        include_str!("../skills/building-apis-with-restify/SKILL.md"),
        "- `building-apis-with-restify` — Exposing models as JSON:API endpoints and MCP tools with Restify repositories: search, filters, sorting, input, authorization, and tests.",
    ),
    (
        "restify-migrate",
        include_str!("../skills/restify-migrate/SKILL.md"),
        "- `restify-migrate` — Converting a Laravel Restify (PHP) application into this Rust application, proven by replaying what PHP answered.",
    ),
];

/// Install Restify's skills for AI coding agents into `.agents/skills` and `.claude/skills`.
#[command("restify:install")]
pub async fn install(
    /// The application's directory. Defaults to the directory the application runs in.
    #[arg(long)]
    path: Option<PathBuf>,
    console: &mut Console,
    app: &Application,
) -> laravel::Result<()> {
    let base = path.unwrap_or_else(|| app.config().app.base_path.clone());

    for (name, skill_md, line) in SKILLS {
        for dir in SKILL_DIRS {
            let skill = base.join(dir).join(name);
            let script = skill.join("scripts/docs-path.sh");

            std::fs::create_dir_all(skill.join("scripts"))?;
            std::fs::write(skill.join("SKILL.md"), skill_md)?;
            std::fs::write(&script, DOCS_PATH)?;
            make_executable(&script)?;
            console.success(format!("Wrote `{dir}/{name}`."));
        }

        let agents = base.join("AGENTS.md");
        match std::fs::read_to_string(&agents) {
            Ok(contents) if contents.contains(name) => {}
            Ok(contents) => {
                std::fs::write(&agents, with_skill_line(&contents, line))?;
                console.success(format!("Listed `{name}` in `AGENTS.md`."));
            }
            Err(_) => console.info(format!(
                "No `AGENTS.md` found, so `{name}` isn't listed anywhere. Agents still find it in `.agents/skills`."
            )),
        }
    }

    console.note(
        "Next steps",
        "Write a repository for a model, register it with `Restify::new().repository::<..>()` in `src/app.rs`, then run `restify:list` to see what the application serves.",
    );

    Ok(())
}

/// Returns the contents of an `AGENTS.md` with a skill's line added: at the end of its skills list
/// when it has one, and under a new `## Skills` heading otherwise.
fn with_skill_line(contents: &str, line: &str) -> String {
    let lines: Vec<&str> = contents.lines().collect();
    let last_skill = lines
        .iter()
        .rposition(|line| line.starts_with("- `") && line.contains("` — "));

    match last_skill {
        Some(index) => {
            let mut lines = lines;
            lines.insert(index + 1, line);
            lines.join("\n") + "\n"
        }
        None => format!("{}\n\n## Skills\n\n{line}\n", contents.trim_end()),
    }
}

#[cfg(unix)]
fn make_executable(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

/// List the repositories Restify serves, with their endpoints, filters and MCP tools.
#[command("restify:list")]
pub async fn list(
    /// Print the list as JSON.
    #[arg(long)]
    json: bool,
    console: &mut Console,
    registry: Inject<Registry>,
) -> laravel::Result<()> {
    if json {
        console.line(serde_json::to_string_pretty(&*registry)?);

        return Ok(());
    }

    if registry.repositories.is_empty() {
        console
            .warn("No repositories are registered. Add one with `Restify::new().repository::<..>()` in `src/app.rs`.");

        return Ok(());
    }

    let none = |columns: &[&str]| {
        if columns.is_empty() {
            "-".to_owned()
        } else {
            columns.join(", ")
        }
    };

    console.table(
        ["Repository", "Model", "Endpoint", "Search", "Match", "Sort", "Related"],
        registry.repositories.iter().map(|repository| {
            [
                repository.uri_key.clone(),
                repository.model.to_owned(),
                format!("{}/{}", registry.prefix_of(repository), repository.uri_key),
                none(&repository.search),
                none(&repository.matches),
                none(&repository.sort),
                none(&repository.related),
            ]
        }),
    );

    let customs: Vec<[String; 4]> = registry
        .repositories
        .iter()
        .flat_map(|repository| {
            let actions = repository.actions.iter().map(|custom| ("POST", custom));
            let getters = repository.getters.iter().map(|custom| ("GET", custom));
            actions.chain(getters).map(|(method, custom)| {
                [
                    repository.uri_key.clone(),
                    custom.name.to_owned(),
                    format!("{method} {}{}", registry.prefix_of(repository), custom.path),
                    custom.tool.clone().unwrap_or_else(|| "-".to_owned()),
                ]
            })
        })
        .collect();
    if !customs.is_empty() {
        console.table(["Repository", "Action or getter", "Endpoint", "MCP tool"], customs);
    }

    match &registry.mcp {
        Some(path) => console.info(format!(
            "MCP server at `POST {path}` with {} tools.",
            registry
                .repositories
                .iter()
                .map(|repository| repository.tools.len())
                .sum::<usize>()
        )),
        None => console.info("The MCP server is turned off."),
    }

    Ok(())
}
