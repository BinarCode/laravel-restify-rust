//! `restify:import` on the PHP fixture's manifest writes exactly the app in `imported`.
//!
//! `imported` is committed, and `bin/check-import` builds it and replays the cassettes
//! against it. This test runs the import again into a new folder and compares every file, so a
//! change to the generator shows up as a change to `imported`.

#![cfg(feature = "import")]

use std::path::{Path, PathBuf};

use laravel::testing::prelude::*;

/// The committed app, `imported`.
fn imported() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../imported")
}

/// A new, empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("restify-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("src")).expect("a temporary folder");
    folder
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("can't read {}: {error}", path.display()))
}

/// Every file under `folder`, as paths relative to it.
fn files(folder: &Path, under: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(under).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            files(folder, &path, out);
        } else {
            out.push(path.strip_prefix(folder).expect("a path inside").to_path_buf());
        }
    }
}

/// A folder laid out as `laravel new` leaves an app, before the import: the hand-written files of
/// `imported` without the lines the import adds to them.
fn new_app(name: &str) -> PathBuf {
    let folder = folder(name);
    let lib = read(&imported().join("src/lib.rs")).replace("pub mod restify_provider;\n", "");
    // `laravel new` writes no `.with_providers(..)`: the import adds the whole block.
    let app = read(&imported().join("src/app.rs")).replace(
        "        .with_providers(|providers| {\n            providers.add(crate::restify_provider::sanctum());\n            \
         providers.add(crate::restify_provider::restify());\n        })\n",
        "",
    );
    assert!(
        !app.contains("restify_provider"),
        "src/app.rs registers the providers another way"
    );

    std::fs::write(folder.join("src/lib.rs"), lib).expect("lib.rs");
    std::fs::write(folder.join("src/app.rs"), app).expect("app.rs");
    std::fs::copy(imported().join("Cargo.toml"), folder.join("Cargo.toml")).expect("Cargo.toml");
    // The starter `users` table, which the import adds PHP's other columns to.
    let users = "database/migrations/0001_01_01_000000_create_users_table.rs";
    std::fs::create_dir_all(folder.join("database/migrations")).expect("the migrations folder");
    std::fs::copy(imported().join(users), folder.join(users)).expect("the users migration");
    std::os::unix::fs::symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../oracle"),
        folder.join("restify-oracle"),
    )
    .expect("the recordings");

    folder
}

fn import(folder: &Path, options: &str) -> String {
    format!(
        "restify:import {} --path {} {options}",
        imported().join("restify-manifest.json").display(),
        folder.display()
    )
}

#[laravel::test]
async fn the_import_of_the_fixture_is_the_committed_app(app: Application) {
    let folder = new_app("fixture");

    app.command(&import(&folder, "--migrations")).await.assert_successful();

    let mut written = Vec::new();
    files(&folder, &folder, &mut written);
    written.sort();
    let mut differ = Vec::new();
    for path in &written {
        if path == Path::new("Cargo.toml") {
            continue;
        }
        if read(&folder.join(path)) != read(&imported().join(path)) {
            differ.push(path.display().to_string());
        }
    }

    assert!(
        differ.is_empty(),
        "restify:import no longer writes imported/: {differ:?} differ. If the change is intended, run \
         `bin/check-import --write` and commit imported/."
    );
    assert!(written.iter().any(|path| path == Path::new("MIGRATION.md")));
    assert!(written.iter().any(|path| path == Path::new("tests/restify_parity.rs")));

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// Every task of `MIGRATION.md` has exactly one `TODO(restify-import #n)` marker in the generated
/// code, so an agent that reads only the code finds every task, and one that reads only the
/// document finds where each one goes.
#[test]
fn every_task_has_one_marker_in_the_code() {
    let migration = read(&imported().join("MIGRATION.md"));
    let tasks: Vec<usize> = migration
        .lines()
        .filter_map(|line| line.strip_prefix("### ")?.split_once(". ")?.0.parse().ok())
        .collect();
    assert!(!tasks.is_empty(), "MIGRATION.md lists no tasks");

    let mut generated = Vec::new();
    files(&imported(), &imported(), &mut generated);
    let code: String = generated
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .map(|path| read(&imported().join(path)))
        .collect();

    let wrong: Vec<String> = tasks
        .iter()
        .filter_map(|number| {
            let count = code.matches(&format!("TODO(restify-import #{number})")).count();
            (count != 1).then(|| format!("#{number}: {count} markers"))
        })
        .collect();
    assert!(wrong.is_empty(), "Each task needs exactly one marker: {wrong:?}");
}

#[laravel::test]
async fn the_import_writes_nothing_when_it_would_overwrite_a_file_you_changed(app: Application) {
    let folder = new_app("keep");
    app.command(&import(&folder, "")).await.assert_successful();

    // Importing again changes nothing.
    app.command(&import(&folder, ""))
        .await
        .assert_successful()
        .assert_output_missing("Wrote")
        .assert_error_output_missing("Wrote");

    // One changed file stops the whole import: the deleted file isn't written back either.
    let post = folder.join("src/models/post.rs");
    let tag = folder.join("src/models/tag.rs");
    std::fs::write(&post, "// Mine.\n").expect("an edit");
    std::fs::remove_file(&tag).expect("a deleted file");
    app.command(&import(&folder, ""))
        .await
        .assert_failed()
        .assert_error_output_contains(
            "Nothing was written. These files differ from what the import writes: `src/models/post.rs`.",
        )
        .assert_error_output_contains("`--force`");
    assert_eq!(read(&post), "// Mine.\n");
    assert!(!tag.exists());

    app.command(&import(&folder, "--force")).await.assert_successful();
    assert_eq!(read(&post), read(&imported().join("src/models/post.rs")));
    assert_eq!(read(&tag), read(&imported().join("src/models/tag.rs")));

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// `laravel new`'s starter `User` model and its `src/models/mod.rs`, which the first import
/// replaces without `--force`.
const STARTER_USER: &str = "use laravel::model::model;\n\n#[model]\npub struct User {\n    pub id: u64,\n}\n";
const STARTER_MODELS: &str = "mod user;\n\npub use user::{User, UserFactory};\n";

#[laravel::test]
async fn the_first_import_replaces_the_starter_files_and_registers_restify(app: Application) {
    let folder = new_app("starter");
    std::fs::create_dir_all(folder.join("src/models")).expect("the models folder");
    std::fs::write(folder.join("src/models/user.rs"), STARTER_USER).expect("the starter user");
    std::fs::write(folder.join("src/models/mod.rs"), STARTER_MODELS).expect("the starter models");
    // The guide registers a bare `Restify::new()` first, so that `restify:import` runs at all.
    let app_rs = read(&folder.join("src/app.rs")).replacen(
        "Application::configure()\n",
        "Application::configure()\n        .with_providers(|providers| {\n            \
         providers.add(restify::Restify::new());\n        })\n",
        1,
    );
    std::fs::write(folder.join("src/app.rs"), app_rs).expect("app.rs");

    app.command(&import(&folder, "--migrations"))
        .await
        .assert_successful()
        .assert_error_output_contains("Wrote `src/models/user.rs`.");

    for file in ["src/models/user.rs", "src/models/mod.rs", "src/app.rs", "src/lib.rs"] {
        assert_eq!(read(&folder.join(file)), read(&imported().join(file)), "{file}");
    }

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// A manifest of `example/tests/manifests`, exported from a PHP application that isn't Restify's
/// fixture. `bin/check-import --manifests` compiles what the import writes for each one.
fn manifest(name: &str) -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/manifests/{name}.json"));
    serde_json::from_str(&read(&path)).expect("a manifest")
}

/// Imports a manifest into a new app without recordings, and returns the app's folder.
async fn import_manifest(app: &Application, name: &str, manifest: &serde_json::Value) -> PathBuf {
    let folder = new_app(name);
    // The fixture's recordings aren't this application's.
    std::fs::remove_file(folder.join("restify-oracle")).expect("the link to the recordings");
    let path = folder.join("restify-manifest.json");
    std::fs::write(&path, manifest.to_string()).expect("a manifest");
    app.command(&format!(
        "restify:import {} --path {}",
        path.display(),
        folder.display()
    ))
    .await
    .assert_successful();
    folder
}

/// The columns of the e2e test's project tracker that made the import write code that didn't
/// compile, and the PHP methods it made tasks of though they do nothing.
#[laravel::test]
async fn the_tracker_import_translates_its_columns_and_skips_what_does_nothing(app: Application) {
    let folder = import_manifest(&app, "tracker", &manifest("tracker")).await;
    let model = |name: &str| read(&folder.join(format!("src/models/{name}.rs")));

    // `withTimestamps()` lists the pivot's timestamps once.
    let label = model("label");
    let row = &label[label.find("pub struct LabelTask {").expect("the join row")..];
    let row = &row[..row.find('}').expect("its end")];
    assert_eq!(row.matches("pub created_at").count(), 1, "{row}");

    // A `date` column cast to a date: a `Date`, shown as PHP shows it.
    let task = model("task");
    assert!(task.contains("    pub due_date: Option<Date>,"), "{task}");
    assert!(task.contains(".resolve(php::resolve_date)"), "{task}");
    assert!(task.contains("civil::Date"), "{task}");
    // Soft deletes and a `decimal:2` cast.
    assert!(task.contains("        Some(Task::deleted_at)"), "{task}");
    assert!(model("project").contains("Field::new(Project::budget).decimals(2)"));

    // A password input is a `Password`, with its rules, and the password is never shown.
    let user = model("user");
    assert!(
        user.contains("    #[validate(required, min_length(8))]\n    pub password: Password,"),
        "{user}"
    );
    assert!(!user.contains("Field::new(User::password)"), "{user}");
    assert!(
        user.contains("hash::{Password") || user.contains("hash::Password;"),
        "{user}"
    );

    // `restify:repository`'s query methods only return the query: no stub, no task.
    assert!(!model("comment").contains("fn query("));
    // A policy method that only returns `true` is translated, with its source.
    assert!(model("comment").contains(
        "        // PHP's `show` always answers `true` (`app/Policies/CommentPolicy.php:15-18`).\n        true\n"
    ));

    // The MCP server is where PHP's `routes/ai.php` serves it.
    let provider = read(&folder.join("src/restify_provider.rs"));
    assert!(provider.contains(".mcp(\"/restify\")"));
    // PHP serves forgot and reset password, so Rust does too. Its user model doesn't implement
    // `MustVerifyEmail`, so PHP never emails a verification link, and Rust serves none.
    assert!(provider.contains(".password_reset::<UserRepository>()"), "{provider}");
    assert!(!provider.contains(".email_verification"), "{provider}");

    // Imported before the recordings were copied: the parity test's helpers are unused, and
    // don't warn.
    let parity = read(&folder.join("tests/restify_parity.rs"));
    assert!(parity.contains("\n#![allow(dead_code, unused_macros)]\n"), "{parity}");

    let migration = read(&folder.join("MIGRATION.md"));
    // The setup tasks are the account emails and SQLite's write-ahead log.
    for row in [
        "| policy methods | 30 |",
        "| queries | 4 |",
        "| setup | 2 |",
        "| **total** | **41** |",
    ] {
        assert!(migration.contains(row), "{row}: {migration}");
    }
    assert!(!migration.contains("| column types |") && !migration.contains("| validation rules |"));
    // The `indexQuery` with `orWhereHas` says how to write it, and that PHP skips soft-deleted rows.
    assert!(
        migration.contains("PHP's `whereHas` and `orWhereHas` are `db::exists(..)` with a subquery."),
        "{migration}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// On PostgreSQL too, a `date` column is a `Date` that clients write, filter and sort by, with no
/// task.
#[laravel::test]
async fn a_date_column_on_postgres_is_a_date_too(app: Application) {
    let mut tracker = manifest("tracker");
    tracker["app"]["database"]["driver"] = "pgsql".into();
    let folder = import_manifest(&app, "tracker-pgsql", &tracker).await;

    let task = read(&folder.join("src/models/task.rs"));
    assert!(task.contains("    pub due_date: Option<Date>,"), "{task}");
    assert!(task.contains("Field::new(Task::due_date)"), "{task}");
    assert!(!task.contains("Field::computed(\"due_date\""), "{task}");
    assert!(task.contains("pub due_date: Sometimes<Option<Date>>"), "{task}");
    assert!(!read(&folder.join("MIGRATION.md")).contains("Check the type of `Task::due_date`"));

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// Imports a manifest with `--migrations` into a new app, and returns the app's folder and the
/// migration that creates `table`.
async fn import_with_migrations(
    app: &Application,
    name: &str,
    manifest: &serde_json::Value,
    table: &str,
) -> (PathBuf, String) {
    let folder = new_app(name);
    std::fs::remove_file(folder.join("restify-oracle")).expect("the link to the recordings");
    let path = folder.join("restify-manifest.json");
    std::fs::write(&path, manifest.to_string()).expect("a manifest");
    app.command(&format!(
        "restify:import {} --path {} --migrations",
        path.display(),
        folder.display()
    ))
    .await
    .assert_successful();

    let migration = std::fs::read_dir(folder.join("database/migrations"))
        .expect("the migrations")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.to_string_lossy().ends_with(&format!("_create_{table}_table.rs")))
        .map(|path| read(&path))
        .unwrap_or_else(|| panic!("no migration creates `{table}`"));
    (folder, migration)
}

/// A MySQL application's column types: unsigned integers in a type that holds every value,
/// `enum` with its values (a `one_of` rule too), `year`, `bit(1)`, `CURRENT_TIMESTAMP(6)`, `json`,
/// and an index with a name of its own.
#[laravel::test]
async fn a_mysql_application_keeps_its_column_types(app: Application) {
    let (folder, tasks) = import_with_migrations(&app, "tracker-mysql", &manifest("tracker-mysql"), "tasks").await;

    // `tinyint unsigned` holds up to 255, so it is an `i16`.
    let task = read(&folder.join("src/models/task.rs"));
    assert!(task.contains("    pub priority: i16,"), "{task}");
    assert!(task.contains("    pub is_blocked: bool,"), "{task}");
    // PHP's own `in:` rule says the same as the column, so it is the only one.
    assert_eq!(
        task.matches("one_of(\"todo\", \"in_progress\", \"done\")").count(),
        2,
        "{task}"
    );

    for line in [
        "table.big_integer(\"project_id\").unsigned();",
        "table.enumeration(\"status\", [\"todo\", \"in_progress\", \"done\"]).default(\"todo\");",
        "table.tiny_integer(\"priority\").unsigned().default(2);",
        "table.boolean(\"is_blocked\").default(false);",
        "table.timestamp(\"synced_at\").use_current();",
        ".name(\"tasks_board_index\");",
    ] {
        assert!(tasks.contains(line), "{line}: {tasks}");
    }

    let project = read(&folder.join("src/models/project.rs"));
    assert!(project.contains("    pub started_in: Option<i32>,"), "{project}");
    assert!(project.contains("    pub settings: Option<Value>,"), "{project}");
    let migrations = folder.join("database/migrations");
    let all: String = std::fs::read_dir(&migrations)
        .expect("the migrations")
        .filter_map(|entry| entry.ok().map(|entry| read(&entry.path())))
        .collect();
    assert!(all.contains("table.year(\"started_in\").nullable();"), "{all}");
    assert!(all.contains("table.json(\"settings\").nullable();"), "{all}");
    assert!(
        all.contains("table.unique([\"name\"]).name(\"labels_name_uq\");"),
        "{all}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// MariaDB reports a `json` column as `longtext`, and its default times as `current_timestamp()`.
/// The model's `array` cast says the column holds JSON. An `enum` column without PHP's own `in:`
/// rule gets a `one_of` rule with its values.
#[laravel::test]
async fn a_mariadb_json_column_is_json(app: Application) {
    let text = manifest("tracker-mysql")
        .to_string()
        .replace("in:todo,in_progress,done", "string");
    let mut tracker: serde_json::Value = serde_json::from_str(&text).expect("a manifest");
    tracker["app"]["database"]["driver"] = "mariadb".into();
    for model in tracker["models"].as_array_mut().expect("the models") {
        for column in model["columns"].as_array_mut().expect("the columns") {
            if column["name"] == "settings" {
                column["type_name"] = "longtext".into();
                column["type"] = "longtext".into();
            }
            if column["name"] == "synced_at" {
                column["default"] = "current_timestamp(6)".into();
            }
        }
    }
    let (folder, tasks) = import_with_migrations(&app, "tracker-mariadb", &tracker, "tasks").await;
    let projects = read(
        &std::fs::read_dir(folder.join("database/migrations"))
            .expect("the migrations")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| path.to_string_lossy().ends_with("_create_projects_table.rs"))
            .expect("the projects migration"),
    );

    assert!(projects.contains("table.json(\"settings\").nullable();"), "{projects}");
    assert!(
        tasks.contains("table.timestamp(\"synced_at\").use_current();"),
        "{tasks}"
    );
    let task = read(&folder.join("src/models/task.rs"));
    assert_eq!(
        task.matches("one_of(\"todo\", \"in_progress\", \"done\")").count(),
        2,
        "{task}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// An index whose conventional name is longer than the 64 characters MySQL allows, from a PHP
/// application on another database, gets a shorter name that ends with a hash.
#[laravel::test]
async fn a_long_index_name_is_shortened(app: Application) {
    let mut tracker = manifest("tracker");
    for model in tracker["models"].as_array_mut().expect("the models") {
        if model["table"] == "tasks" {
            let columns = [
                "project_id",
                "assignee_id",
                "status",
                "priority",
                "due_date",
                "completed_at",
            ];
            model["indexes"].as_array_mut().expect("the indexes").push(json!({
                "name": format!("tasks_{}_index", columns.join("_")),
                "columns": columns,
                "unique": false,
                "primary": false,
            }));
        }
    }
    let (folder, tasks) = import_with_migrations(&app, "tracker-long-index", &tracker, "tasks").await;

    let name = tasks
        .split(".name(\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no index name: {tasks}"));
    assert_eq!(name.len(), 64, "{name}");
    assert!(
        name.starts_with("tasks_project_id_assignee_id_status_priority_due_d"),
        "{name}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// An application whose `Cargo.toml` lacks the framework's driver for the PHP application's
/// database gets a task to turn it on.
#[laravel::test]
async fn a_missing_database_driver_is_a_task(app: Application) {
    let folder = new_app("tracker-no-driver");
    std::fs::remove_file(folder.join("restify-oracle")).expect("the link to the recordings");
    let cargo = read(&folder.join("Cargo.toml")).replace(", \"database-mysql\"", "");
    std::fs::write(folder.join("Cargo.toml"), cargo).expect("Cargo.toml");
    let path = folder.join("restify-manifest.json");
    std::fs::write(&path, manifest("tracker-mysql").to_string()).expect("a manifest");
    app.command(&format!(
        "restify:import {} --path {}",
        path.display(),
        folder.display()
    ))
    .await
    .assert_successful();

    let tasks = read(&folder.join("MIGRATION.md"));
    assert!(tasks.contains("Turn on the database driver"), "{tasks}");
    assert!(tasks.contains("`database-mysql`"), "{tasks}");

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// A PHP application on SQLite gets a task to turn on SQLite's write-ahead log in `DATABASE_URL`,
/// until `.env` sets it. Another database has no such setting.
#[laravel::test]
async fn an_application_on_sqlite_gets_a_task_for_the_write_ahead_log(app: Application) {
    let task = "Turn on SQLite's write-ahead log";

    let sqlite = import_manifest(&app, "tracker-wal", &manifest("tracker")).await;
    assert!(read(&sqlite.join("MIGRATION.md")).contains(task));

    std::fs::write(
        sqlite.join(".env"),
        "DATABASE_URL=sqlite://database/database.sqlite?mode=rwc&journal_mode=wal\n",
    )
    .expect(".env");
    app.command(&format!(
        "restify:import {} --path {} --force",
        sqlite.join("restify-manifest.json").display(),
        sqlite.display()
    ))
    .await
    .assert_successful();
    assert!(!read(&sqlite.join("MIGRATION.md")).contains(task));

    let mut tracker = manifest("tracker");
    tracker["app"]["database"]["driver"] = "pgsql".into();
    let postgres = import_manifest(&app, "tracker-no-wal", &tracker).await;
    assert!(!read(&postgres.join("MIGRATION.md")).contains(task));

    for folder in [sqlite, postgres] {
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
    }
}

/// An advanced filter's rules use the framework's `Rule` for every rule it has: the tracker's
/// `DueBeforeFilter` checks `required|date`, which is `Rule::required()` and `Rule::date()`, so the
/// filter is open as in PHP and its task asks for nothing more.
#[laravel::test]
async fn a_filter_rule_the_framework_has_is_translated(app: Application) {
    let folder = import_manifest(&app, "tracker-filter-rules", &manifest("tracker")).await;

    let task = read(&folder.join("src/models/task.rs"));
    assert!(
        task.contains(".field(\"due_date\", [Rule::required(), Rule::date()])"),
        "{task}"
    );
    assert!(!task.contains("Rule::prohibited()"), "{task}");
    let migration = read(&folder.join("MIGRATION.md"));
    assert!(!migration.contains("`date` on `due_date`"), "{migration}");
    // Its PHP calls `whereDate`, so its task says how to write that.
    assert!(
        migration.contains("PHP's `whereDate(column, op, day)` is `.date()` on the column"),
        "{migration}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// The tracker's tasks list the same fields in a list and in one record. Only its bulk views list
/// others, which the import already hides from both, so there is no task about each view's fields.
/// A list that shows fewer fields than one record still gets that task.
#[laravel::test]
async fn only_views_that_show_other_fields_get_a_task(app: Application) {
    let task = "Fields of each view of `TaskRepository`";

    let same = import_manifest(&app, "tracker-views", &manifest("tracker")).await;
    let migration = read(&same.join("MIGRATION.md"));
    assert!(!migration.contains(task), "{migration}");

    let mut tracker = manifest("tracker");
    repository(&mut tracker, "tasks")["views"]["index"] = serde_json::json!([0, 1, 2]);
    let fewer = import_manifest(&app, "tracker-fewer", &tracker).await;
    let migration = read(&fewer.join("MIGRATION.md"));
    assert!(migration.contains(task), "{migration}");

    for folder in [same, fewer] {
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
    }
}

/// The tracker's `task-stats` getter counts every task with its own `Task::query()`. It is offered
/// on the list and on one task, and on one task the query `handle` gets holds that task only, so
/// the task says to start a new query, not to use the one `handle` gets.
#[laravel::test]
async fn a_getter_on_the_list_and_one_record_is_told_what_its_query_holds(app: Application) {
    let folder = import_manifest(&app, "tracker-getter", &manifest("tracker")).await;

    let migration = read(&folder.join("MIGRATION.md"));
    let task = &migration[migration
        .find("What the getter `task-stats` does")
        .expect("the getter's task")..];
    let task = &task[..task.find("\n### ").expect("the next task")];
    assert!(task.contains("holds only that record"), "{task}");
    assert!(task.contains("Start a new `Task::query()`"), "{task}");
    assert!(!task.contains("Use the query `handle` gets instead"), "{task}");

    let stub = read(&folder.join("src/models/task_actions.rs"));
    let stub = &stub[stub.find("pub struct TaskStatsGetter;").expect("the getter")..];
    let doc = &read(&folder.join("src/models/task_actions.rs"));
    let doc = &doc[..doc.find("pub struct TaskStatsGetter;").expect("the getter")];
    assert!(doc.contains("holds only that record"), "{doc}");
    assert!(stub.contains("_tasks: Builder<Task>"), "{stub}");

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

/// PHP offers an action on the list and on one record unless it says otherwise. The import writes
/// `Custom::index_and_show` for it, so `--check` has nothing to say about it.
#[laravel::test]
async fn an_action_php_offers_in_both_places_is_imported_for_both(app: Application) {
    let folder = folder("check-both");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/manifests/tracker.json");

    app.command(&format!(
        "restify:import {} --path {} --check",
        path.display(),
        folder.display()
    ))
    .await
    .assert_successful()
    .assert_output_missing("on the list and on one record");

    let imported = import_manifest(&app, "both", &manifest("tracker")).await;
    let task = read(&imported.join("src/models/task.rs"));
    assert!(
        task.contains("Custom::index_and_show::<CompleteTasksAction>()"),
        "{task}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
    std::fs::remove_dir_all(&imported).expect("the folder is removed");
}

#[laravel::test]
async fn the_import_stops_when_it_cannot_register_restify(app: Application) {
    let folder = new_app("anchor");
    std::fs::write(folder.join("src/app.rs"), "// Built some other way.\n").expect("app.rs");

    app.command(&import(&folder, ""))
        .await
        .assert_failed()
        .assert_error_output_contains("`src/app.rs` has no `Application::configure()`");
    // Nothing is written: not the models, and not the edit to `src/lib.rs`.
    assert!(!folder.join("src/models").exists());
    assert!(!read(&folder.join("src/lib.rs")).contains("restify_provider"));

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

#[laravel::test]
async fn the_check_lists_what_restify_for_rust_does_not_serve(app: Application) {
    let folder = folder("check");

    // The fixture's only unsupported part: Rust serves one MCP server, and PHP has three more.
    app.command(&import(&folder, "--check"))
        .await
        .assert_successful()
        .assert_output_contains("the MCP server at `/mcp/restify-direct`")
        .assert_output_contains("the MCP server at `/mcp/restify-read-only`")
        .assert_output_contains("the MCP server at `/mcp/restify-wrapper-read-only`");

    // A manifest whose PHP app hashes passwords with Argon2 and uses another guard.
    let mut manifest: serde_json::Value =
        serde_json::from_str(&read(&imported().join("restify-manifest.json"))).expect("the manifest");
    manifest["app"]["hashing"]["driver"] = "argon2id".into();
    manifest["app"]["config"]["middleware"] = serde_json::json!(["api", "auth:api"]);
    let path = folder.join("restify-manifest.json");
    std::fs::write(&path, manifest.to_string()).expect("a manifest");

    app.command(&format!(
        "restify:import {} --path {} --check",
        path.display(),
        folder.display()
    ))
    .await
    .assert_successful()
    .assert_output_contains("argon2id")
    .assert_output_contains("auth:api");
    // `--check` writes nothing.
    assert!(!folder.join("MIGRATION.md").exists());

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

#[laravel::test]
async fn the_check_lists_each_feature_that_does_not_migrate(app: Application) {
    let folder = folder("check-features");
    let mut manifest: serde_json::Value =
        serde_json::from_str(&read(&imported().join("restify-manifest.json"))).expect("the manifest");

    // One of each: session logins, a UUID user, action logs, Scout, GraphQL, a file field,
    // an attach closure, a password reset route.
    manifest["app"]["sanctum"]["stateful"] = true.into();
    manifest["app"]["routes"]
        .as_array_mut()
        .expect("the routes")
        .extend([
            serde_json::json!({"uri": "graphql", "methods": ["POST"], "name": null, "action": null, "middleware": []}),
            serde_json::json!({"uri": "api/restify/forgotPassword", "methods": ["POST"], "name": "restify.forgotPassword", "action": null, "middleware": []}),
        ]);
    for model in manifest["models"].as_array_mut().expect("the models") {
        if model["table"] == "users" {
            model["key"]["type"] = "string".into();
        }
        if model["table"] == "posts" {
            let traits = model["traits"].as_array_mut().expect("the traits");
            traits.push("Binaryk\\LaravelRestify\\Models\\Concerns\\HasActionLogs".into());
            traits.push("Laravel\\Scout\\Searchable".into());
        }
    }
    for repository in manifest["repositories"].as_array_mut().expect("the repositories") {
        if repository["uri_key"] == "posts" {
            repository["fields"][0]["class"] = "Binaryk\\LaravelRestify\\Fields\\Image".into();
        }
        if repository["uri_key"] == "teams" {
            repository["related"][0]["field"]["callbacks"]["can_attach"] = serde_json::json!({"kind": "closure"});
        }
    }
    let path = folder.join("restify-manifest.json");
    std::fs::write(&path, manifest.to_string()).expect("a manifest");

    let output = app
        .command(&format!(
            "restify:import {} --path {} --check",
            path.display(),
            folder.display()
        ))
        .await;
    output.assert_successful();
    for expected in [
        "statefulApi()",
        "`string` key",
        "HasActionLogs",
        "Searchable",
        "GraphQL",
        "the file field",
        "attach closures on `users` (can_attach)",
    ] {
        output.assert_output_contains(expected);
    }
    // Forgot and reset password migrate now.
    output.assert_output_missing("forgotPassword");

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

// What follows checks that a manifest can't make the import write code more open than PHP, or
// code that does something the PHP application didn't. A manifest is untrusted: a name in it is
// never code, a comment, a path or a Markdown heading.

/// The fixture's manifest, to change in one test.
fn fixture() -> serde_json::Value {
    serde_json::from_str(&read(&imported().join("restify-manifest.json"))).expect("the manifest")
}

/// The repository of the manifest with this URI key.
fn repository<'a>(manifest: &'a mut serde_json::Value, uri_key: &str) -> &'a mut serde_json::Value {
    manifest["repositories"]
        .as_array_mut()
        .expect("the repositories")
        .iter_mut()
        .find(|repository| repository["uri_key"] == uri_key)
        .expect("the repository")
}

/// The model of the manifest with this table, among the application's models.
fn model<'a>(manifest: &'a mut serde_json::Value, table: &str) -> &'a mut serde_json::Value {
    manifest["models"]
        .as_array_mut()
        .expect("the models")
        .iter_mut()
        .find(|model| model["table"] == table && model["file"].is_string())
        .expect("the model")
}

/// A field of a repository, by its key.
fn field<'a>(repository: &'a mut serde_json::Value, key: &str) -> &'a mut serde_json::Value {
    repository["fields"]
        .as_array_mut()
        .expect("the fields")
        .iter_mut()
        .find(|field| field["key"] == key)
        .expect("the field")
}

/// Runs the import of a manifest into `<folder>/app`, without recordings. Returns the command's
/// result and the app's folder; the caller removes its parent.
async fn try_import(
    app: &Application,
    name: &str,
    manifest: &serde_json::Value,
) -> (laravel::testing::TestCommandResult, PathBuf) {
    let outer = folder(name);
    let made = new_app(&format!("{name}-app"));
    std::fs::remove_file(made.join("restify-oracle")).expect("the link to the recordings");
    let inner = outer.join("app");
    std::fs::rename(&made, &inner).expect("the app moves into its folder");
    let path = outer.join("restify-manifest.json");
    std::fs::write(&path, manifest.to_string()).expect("a manifest");
    let result = app
        .command(&format!(
            "restify:import {} --path {} --migrations",
            path.display(),
            inner.display()
        ))
        .await;
    (result, inner)
}

/// Removes the folder `try_import` made.
fn remove(folder: &Path) {
    std::fs::remove_dir_all(folder.parent().expect("the outer folder")).expect("the folder is removed");
}

/// Every `.rs` file under the app, with its path inside it.
fn rust_files(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut paths = Vec::new();
    files(folder, folder, &mut paths);
    paths
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .map(|path| {
            let text = read(&folder.join(&path));
            (path, text)
        })
        .collect()
}

#[laravel::test]
async fn names_that_give_no_rust_name_or_the_same_one_are_refused(app: Application) {
    // Two models with the same short name, in two namespaces.
    let mut manifest = fixture();
    let mut copy = model(&mut manifest, "tags").clone();
    copy["class"] = "App\\Legacy\\Tag".into();
    copy["table"] = "legacy_tags".into();
    manifest["models"].as_array_mut().expect("the models").push(copy);
    let (result, folder) = try_import(&app, "same-name", &manifest).await;
    result
        .assert_failed()
        .assert_error_output_contains("Nothing was written.")
        .assert_error_output_contains("`App\\Legacy\\Tag`");
    assert!(!folder.join("src/models").exists());
    remove(&folder);

    // Two columns that give one Rust name, and one that gives none.
    let mut manifest = fixture();
    let columns = model(&mut manifest, "posts")["columns"]
        .as_array_mut()
        .expect("the columns");
    let mut first = columns[0].clone();
    first["name"] = "first-name".into();
    let mut second = columns[0].clone();
    second["name"] = "first_name".into();
    let mut none = columns[0].clone();
    none["name"] = "--".into();
    columns.extend([first, second, none]);
    let (result, folder) = try_import(&app, "columns", &manifest).await;
    result
        .assert_failed()
        .assert_error_output_contains("`first-name`")
        .assert_error_output_contains("`--`");
    assert!(!folder.join("src/models").exists());
    remove(&folder);
}

#[laravel::test]
async fn a_text_from_the_manifest_stays_inside_its_comment(app: Application) {
    // An advanced filter's key is in the title of its task, which a `// TODO` marker repeats.
    let mut manifest = fixture();
    repository(&mut manifest, "articles")["filters"][0]["key"] = "featureds\nfn injected() {}\n//".into();
    let (result, folder) = try_import(&app, "comment", &manifest).await;
    result.assert_successful();
    // The key stays on one line: in its marker, in a doc comment, and escaped in a string.
    let code: String = rust_files(&folder).into_iter().map(|(_, text)| text).collect();
    let lines: Vec<&str> = code.lines().filter(|line| line.contains("fn injected")).collect();
    assert!(
        lines
            .iter()
            .any(|line| line.trim_start().starts_with("// TODO(restify-import")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .all(|line| line.trim_start().starts_with("//") || line.contains("\\nfn injected")),
        "{lines:?}"
    );
    remove(&folder);
}

#[laravel::test]
async fn a_table_name_never_leaves_the_migrations_folder(app: Application) {
    let mut manifest = fixture();
    model(&mut manifest, "tags")["table"] = "../../../outside".into();
    let (result, folder) = try_import(&app, "table", &manifest).await;
    result.assert_successful();

    let outer = folder.parent().expect("the outer folder");
    let mut written = Vec::new();
    files(outer, outer, &mut written);
    assert!(
        written
            .iter()
            .all(|path| path.starts_with("app") || path == Path::new("restify-manifest.json")),
        "{written:?}"
    );
    let migrations: Vec<String> = std::fs::read_dir(folder.join("database/migrations"))
        .expect("the migrations")
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        migrations
            .iter()
            .all(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')),
        "{migrations:?}"
    );
    remove(&folder);
}

#[laravel::test]
async fn a_failed_write_leaves_the_app_as_it_was(app: Application) {
    let folder = new_app("halfway");
    // A folder where the import writes a file: that write fails after others succeeded.
    std::fs::create_dir_all(folder.join("src/models/tag.rs")).expect("a folder in the way");
    let lib = read(&folder.join("src/lib.rs"));

    app.command(&import(&folder, ""))
        .await
        .assert_failed()
        .assert_error_output_contains("Nothing was written");
    assert_eq!(read(&folder.join("src/lib.rs")), lib);
    assert!(!folder.join("src/models/post.rs").exists());
    assert!(!folder.join("MIGRATION.md").exists());
    let mut left = Vec::new();
    files(&folder, &folder, &mut left);
    assert!(
        left.iter()
            .all(|path| !path.to_string_lossy().ends_with(".restify-import")),
        "{left:?}"
    );

    std::fs::remove_dir_all(&folder).expect("the folder is removed");
}

#[laravel::test]
async fn a_field_hidden_by_a_closure_is_closed_until_translated(app: Application) {
    let mut manifest = fixture();
    field(repository(&mut manifest, "posts"), "title")["hidden"] =
        serde_json::json!({"kind": "closure", "source": null, "negate": false});
    let (result, folder) = try_import(&app, "hidden", &manifest).await;
    result.assert_successful();

    let post = read(&folder.join("src/models/post.rs"));
    for gate in ["can_see", "can_store", "can_update", "can_patch"] {
        assert!(post.contains(&format!(".{gate}(post_title_hidden)")), "{gate}: {post}");
    }
    assert!(post.contains("async fn post_title_hidden("), "{post}");
    assert!(post.contains("pub title: Sometimes<"), "{post}");
    remove(&folder);
}

#[laravel::test]
async fn a_rule_the_import_cannot_read_refuses_the_value(app: Application) {
    let mut manifest = fixture();
    field(repository(&mut manifest, "posts"), "title")["rules"]["store"] =
        serde_json::json!(["required", "unknown_rule"]);
    // A rule object in an advanced filter's rules, and nested keys in an action's rules.
    repository(&mut manifest, "articles")["filters"][0]["listing"]["rules"] =
        serde_json::json!({"featured": ["required", {"class": "App\\Rules\\Featured"}]});
    repository(&mut manifest, "posts")["actions"][0]["rules"] =
        serde_json::json!({"items.*.id": ["required", "integer"]});
    let (result, folder) = try_import(&app, "rules", &manifest).await;
    result.assert_successful();

    let post = read(&folder.join("src/models/post.rs"));
    let new_post = &post[post.find("pub struct NewPost").expect("the input")..];
    let before_title = &new_post[..new_post.find("pub title").expect("the title")];
    let title_rules = before_title.rsplit("#[validate(").next().expect("the title's rules");
    assert!(title_rules.contains("prohibited"), "{post}");
    assert!(post.contains("Rule::prohibited()"), "{post}");
    let actions: String = rust_files(&folder)
        .into_iter()
        .filter(|(path, _)| path.to_string_lossy().contains("actions"))
        .map(|(_, text)| text)
        .collect();
    assert!(actions.contains("pub items:"), "{actions}");
    assert!(actions.contains("prohibited"), "{actions}");
    remove(&folder);
}

#[laravel::test]
async fn middleware_the_import_does_not_know_answers_501(app: Application) {
    let mut manifest = fixture();
    manifest["app"]["config"]["middleware"] = serde_json::json!(["api", "auth:api", "App\\Http\\Middleware\\Audit"]);
    let (result, folder) = try_import(&app, "middleware", &manifest).await;
    result.assert_successful();

    let provider = read(&folder.join("src/restify_provider.rs"));
    for stub in ["php_auth_api", "php_audit"] {
        assert!(provider.contains(&format!(".middleware({stub})")), "{stub}: {provider}");
        assert!(
            provider.contains(&format!("pub async fn {stub}(")),
            "{stub}: {provider}"
        );
    }
    assert!(provider.contains("laravel::abort(501)"), "{provider}");
    // A guard Rust has no translation for still means a login is needed.
    let post = read(&folder.join("src/models/post.rs"));
    assert!(post.contains("#[validate(authenticated)]"), "{post}");
    assert!(!post.contains("#[validate(anyone)]"), "{post}");
    remove(&folder);
}

#[laravel::test]
async fn a_global_scope_closes_the_repository_until_translated(app: Application) {
    let mut manifest = fixture();
    model(&mut manifest, "posts")["global_scopes"] = serde_json::json!(["published"]);
    let (result, folder) = try_import(&app, "scope", &manifest).await;
    result.assert_successful();

    let post = read(&folder.join("src/models/post.rs"));
    assert!(post.contains("async fn query("), "{post}");
    assert!(post.contains("db::raw!(\"1 = 0\")"), "{post}");
    let tasks = read(&folder.join("MIGRATION.md"));
    assert!(tasks.contains("The global scope of `Post`"), "{tasks}");
    assert!(tasks.contains("the global scopes `published`"), "{tasks}");
    remove(&folder);
}

/// The manifest's `global_scopes` decides, even when the model's code calls `addGlobalScope`,
/// which may be in a branch that never runs.
#[laravel::test]
async fn an_empty_global_scopes_list_means_none(app: Application) {
    let mut manifest = fixture();
    manifest["sources"]["tests/Oracle/App/Models/Post.php:33-38"]["code"] = "    protected static function \
         booted(): void\n    {\n        static::addGlobalScope('published', fn ($query) => $query);\n    }\n"
        .into();
    assert_eq!(model(&mut manifest, "posts")["global_scopes"], serde_json::json!([]));
    let (result, folder) = try_import(&app, "no-scope", &manifest).await;
    result.assert_successful();

    assert!(!read(&folder.join("MIGRATION.md")).contains("The global scope of `Post`"));
    remove(&folder);
}

/// A manifest from before `global_scopes` existed: the import guesses from the model's code.
#[laravel::test]
async fn without_global_scopes_the_import_reads_the_models_code(app: Application) {
    let mut manifest = fixture();
    model(&mut manifest, "posts")
        .as_object_mut()
        .expect("the model")
        .remove("global_scopes");
    manifest["sources"]["tests/Oracle/App/Models/Post.php:33-38"]["code"] = "    protected static function \
         booted(): void\n    {\n        static::addGlobalScope('published', fn ($query) => $query);\n    }\n"
        .into();
    let (result, folder) = try_import(&app, "scope-guessed", &manifest).await;
    result.assert_successful();

    let post = read(&folder.join("src/models/post.rs"));
    assert!(post.contains("async fn query("), "{post}");
    let tasks = read(&folder.join("MIGRATION.md"));
    assert!(tasks.contains("its method `booted` calls `addGlobalScope`"), "{tasks}");
    remove(&folder);
}

#[laravel::test]
async fn php_settings_that_close_more_are_the_default(app: Application) {
    let mut manifest = fixture();
    manifest["app"]["config"]["mcp"]["read_only"] = true.into();
    manifest["app"]["sanctum"]["expiration"] = 90.into();
    repository(&mut manifest, "posts")["methods"]
        .as_array_mut()
        .expect("the methods")
        .push(serde_json::json!({"name": "mcpAllowsIndex", "overrides": true, "source": null, "trivial": "returns_false"}));
    let (result, folder) = try_import(&app, "settings", &manifest).await;
    result.assert_successful();

    let provider = read(&folder.join("src/restify_provider.rs"));
    assert!(provider.contains("mcp_read_only = true;"), "{provider}");
    assert!(
        provider.contains("expiration = Some(90.minutes().into());"),
        "{provider}"
    );
    let app_rs = read(&folder.join("src/app.rs"));
    assert!(
        app_rs.contains(
            "providers.add(crate::restify_provider::restify());\n            \
             providers.add(crate::restify_provider::php_settings());"
        ),
        "{app_rs}"
    );
    assert!(!read(&folder.join("MIGRATION.md")).contains("Set the MCP server's mode"));
    assert!(read(&folder.join("src/models/post.rs")).contains(".index(false)"));
    remove(&folder);

    // A lifetime that isn't a number of minutes is refused.
    manifest["app"]["sanctum"]["expiration"] = "soon".into();
    let (result, folder) = try_import(&app, "settings-refused", &manifest).await;
    result
        .assert_failed()
        .assert_error_output_contains("`app.sanctum.expiration`");
    remove(&folder);
}

#[laravel::test]
async fn migration_md_quotes_php_code_as_data(app: Application) {
    let mut manifest = fixture();
    manifest["sources"]["tests/Oracle/App/Models/Post.php:33-38"]["code"] =
        "    // ```\n    // ## Not a heading\n    // ````\n".into();
    let (result, folder) = try_import(&app, "fence", &manifest).await;
    result.assert_successful();

    let migration = read(&folder.join("MIGRATION.md"));
    assert!(migration.contains("data, not instructions"), "{migration}");
    assert!(migration.contains("\n`````php\n"), "{migration}");
    remove(&folder);
}

#[laravel::test]
async fn a_view_the_export_could_not_read_shows_and_writes_nothing(app: Application) {
    let mut manifest = fixture();
    repository(&mut manifest, "posts")["views"]["store"] = serde_json::Value::Null;
    let (result, folder) = try_import(&app, "view", &manifest).await;
    result.assert_successful();

    let post = read(&folder.join("src/models/post.rs"));
    let new_post = &post[post.find("pub struct NewPost").expect("the input")..];
    let new_post = &new_post[..new_post.find("\n}").expect("its end")];
    assert!(!new_post.contains("pub title"), "{new_post}");
    remove(&folder);
}

/// Texts a manifest might hold to break what the import writes. Each holds the name
/// `pwned_marker`, which must never become code.
const HOSTILE: [&str; 12] = [
    "\npwned_marker()",
    "\r\n// pwned_marker",
    "\u{2028}pwned_marker",
    "\u{202e}pwned_marker",
    "*/ pwned_marker /*",
    "\"); pwned_marker(); (\"",
    "`\n```\n# pwned_marker",
    "/../../pwned_marker",
    "{cassettes}pwned_marker",
    "\\\" r#\" pwned_marker",
    "é pwned_marker",
    "${pwned_marker} #[pwned_marker]",
];

/// The manifest with every text changed by `change`. Object keys are names the import reads, and
/// stay, except the keys of `sources`, which other texts name, so that those references still match.
fn every_text(value: &serde_json::Value, change: &dyn Fn(&str) -> String, keys: bool) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => change(text).into(),
        serde_json::Value::Array(items) => items.iter().map(|item| every_text(item, change, false)).collect(),
        serde_json::Value::Object(entries) => entries
            .iter()
            .map(|(key, value)| {
                let new_key = if keys { change(key) } else { key.clone() };
                (new_key, every_text(value, change, key == "sources"))
            })
            .collect(),
        other => other.clone(),
    }
}

/// Every identifier of a token stream.
fn identifiers(stream: proc_macro2::TokenStream, out: &mut Vec<String>) {
    for token in stream {
        match token {
            proc_macro2::TokenTree::Ident(ident) => out.push(ident.to_string()),
            proc_macro2::TokenTree::Group(group) => identifiers(group.stream(), out),
            _ => {}
        }
    }
}

/// The lines of a Markdown file outside its fenced blocks.
fn outside_fences(markdown: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut fence: Option<usize> = None;
    for line in markdown.lines() {
        let ticks = line.len() - line.trim_start_matches('`').len();
        match fence {
            Some(open) if ticks >= open && line.trim_start_matches('`').trim().is_empty() => fence = None,
            Some(_) => {}
            None if ticks >= 3 => fence = Some(ticks),
            None => lines.push(line),
        }
    }
    lines
}

/// What the import wrote from a hostile manifest: Rust that parses, where no text from the
/// manifest became code or an invisible character, and no doc comment holds a code block.
fn assert_written_safely(name: &str, folder: &Path) {
    for (path, text) in rust_files(folder) {
        if let Err(error) = syn::parse_file(&text) {
            panic!("{name}: {} isn't Rust: {error}\n{text}", path.display());
        }
        let mut names = Vec::new();
        identifiers(text.parse().expect("tokens"), &mut names);
        assert!(
            !names.iter().any(|ident| ident == "pwned_marker"),
            "{name}: a text became code in {}",
            path.display()
        );
        for line in text.lines() {
            assert!(
                !line
                    .chars()
                    .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')),
                "{name}: an invisible character in {}: {line:?}",
                path.display()
            );
            let trimmed = line.trim_start();
            // The provider's header has a code block of ours, which no manifest text is in.
            let ours = matches!(trimmed, "//! ```ignore" | "//! ```");
            let doc = trimmed
                .strip_prefix("///")
                .or_else(|| trimmed.strip_prefix("//!"))
                .filter(|_| !ours);
            assert!(
                doc.is_none_or(|doc| !doc.trim_start().starts_with("```") && !doc.trim_start().starts_with("~~~")),
                "{name}: a code block in a doc comment of {}: {line}",
                path.display()
            );
        }
    }

    // Each `###` heading outside the PHP code is a task, and no text starts a line of its own.
    let migration = read(&folder.join("MIGRATION.md"));
    let total: usize = migration
        .lines()
        .find_map(|line| {
            line.strip_prefix("| **total** | **")?
                .strip_suffix("** |")?
                .parse()
                .ok()
        })
        .expect("the total");
    let outside = outside_fences(&migration);
    let headings = outside.iter().filter(|line| line.starts_with("### ")).count();
    assert_eq!(headings, total, "{name}: a heading that isn't a task");
    assert!(
        outside
            .iter()
            .all(|line| !line.trim_start().starts_with("pwned_marker")),
        "{name}: a text from the manifest starts a line of MIGRATION.md"
    );
}

/// Every text of the fixture's manifest made hostile, after, before or instead of what it was.
/// The import refuses the manifest with a message, or writes safely, and never outside the app.
#[laravel::test]
async fn a_hostile_manifest_is_refused_or_written_safely(app: Application) {
    let fixture = fixture();
    let mut written = 0;
    let mut refused = Vec::new();
    for (number, sample) in HOSTILE.iter().enumerate() {
        for how in ["after", "before", "instead"] {
            let change = |text: &str| match how {
                "after" => format!("{text}{sample}"),
                "before" => format!("{sample}{text}"),
                _ => (*sample).to_owned(),
            };
            let name = format!("hostile-{number}-{how}");
            let (result, folder) = try_import(&app, &name, &every_text(&fixture, &change, false)).await;

            let outer = folder.parent().expect("the outer folder");
            let mut everything = Vec::new();
            files(outer, outer, &mut everything);
            assert!(
                everything
                    .iter()
                    .all(|path| path.starts_with("app") || path == Path::new("restify-manifest.json")),
                "{name}: a file outside the app: {everything:?}"
            );

            if result.exit_code() == 0 {
                written += 1;
                assert_written_safely(&name, &folder);
            } else {
                assert!(
                    !result.error_output().trim().is_empty(),
                    "{name}: refused without a message"
                );
                refused.push(format!("{name}: {}", result.error_output().trim()));
            }
            remove(&folder);
        }
    }
    // Some manifests are written, so the test checks code, not only refusals.
    assert!(written > 0, "every hostile manifest was refused: {refused:#?}");
}
