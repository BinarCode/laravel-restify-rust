//! `?search=` and upper and lower case: `RestifyConfig::search_case_sensitive`, PHP's `search.case_sensitive`.
//!
//! On MySQL and MariaDB, the milestones' `title` uses the `utf8mb4_bin` collation, which tells upper from lower case
//! (`database/migrations/2026_12_06_000000_create_milestones_table.rs`).

mod common;

use app::models::MilestoneRepository;
use laravel::testing::prelude::*;

/// The example app, plus the milestones.
fn milestones() -> Application {
    app::testing::configure_with(app::restify().repository::<MilestoneRepository>()).create()
}

/// [`milestones`] with `search.case_sensitive` off, as `RESTIFY_SEARCH_CASE_SENSITIVE=false` sets it.
fn ignoring_case() -> Application {
    app::testing::configure_with(app::restify().repository::<MilestoneRepository>())
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().search_case_sensitive = false;
        })
        .create()
}

/// The titles a search finds.
async fn found(app: &Application, user: &app::models::User, term: &str) -> Vec<serde_json::Value> {
    let answer = app
        .get(format!("/api/restify/milestones?search={term}"))
        .acting_as(user)
        .await
        .assert_ok()
        .json();

    answer["data"]
        .as_array()
        .map(|rows| rows.iter().map(|row| row["attributes"]["title"].clone()).collect())
        .unwrap_or_default()
}

async fn milestone(app: &Application, user: &app::models::User, title: &str) {
    app.post("/api/restify/milestones")
        .acting_as(user)
        .json(json!({ "title": title }))
        .await
        .assert_created();
}

/// The database the tests run on, from the scheme of `TEST_DATABASE_URL`.
fn database() -> String {
    std::env::var("TEST_DATABASE_URL")
        .ok()
        .and_then(|url| url.split(':').next().map(str::to_owned))
        .unwrap_or_else(|| "sqlite".to_owned())
}

#[laravel::test(app = milestones)]
async fn by_default_the_search_compares_as_the_database_does(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    milestone(&app, &taylor, "Launch day").await;

    // SQLite and PostgreSQL ignore case. On MySQL and MariaDB, the `utf8mb4_bin` column tells
    // upper from lower case, as PHP's `like` does there.
    let expected = if matches!(database().as_str(), "mysql" | "mariadb") {
        json!([])
    } else {
        json!(["Launch day"])
    };
    assert_eq!(json!(found(&app, &taylor, "launch").await), expected);
    assert_eq!(found(&app, &taylor, "Launch").await, vec![json!("Launch day")]);

    Ok(())
}

#[laravel::test(app = ignoring_case)]
async fn without_case_sensitivity_the_search_ignores_case_on_every_column(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    milestone(&app, &taylor, "Launch day").await;
    milestone(&app, &taylor, "Beta").await;

    // `upper(title) like '%LAUNCH%'`, whatever the column's collation.
    assert_eq!(found(&app, &taylor, "launch").await, vec![json!("Launch day")]);
    assert_eq!(found(&app, &taylor, "LAUNCH%20DAY").await, vec![json!("Launch day")]);
    assert_eq!(found(&app, &taylor, "beta").await, vec![json!("Beta")]);

    Ok(())
}
