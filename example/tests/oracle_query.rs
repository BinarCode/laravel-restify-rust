//! The oracle's W1 Query cassettes: see `oracle/README.md`.
//!
//! Each test replays every step and leaves out exactly the pointers listed in [`NOT_YET`], which is empty now, on
//! PostgreSQL those of [`NULLS_ORDER`], and on MySQL and MariaDB those of [`TEXT_ORDER`]. The replayer fails when a
//! pointer left out no longer differs, so a fixed one is removed here.

mod oracle;

use laravel::Application;
use restify::testing::{Divergence, replay};

/// What the steps record that this crate doesn't answer yet: the step (`*` for every step of a list), the pointer,
/// and the workstream that serves it.
const NOT_YET: [(&str, &str, &str); 0] = [];

/// The steps whose order the database decides: the PHP recording comes from SQLite, which puts `NULL` first in an
/// ascending sort, where PostgreSQL puts it last. Laravel leaves this to the database, in PHP and in Rust alike, so
/// PHP on PostgreSQL answers as this crate does there.
const NULLS_ORDER: [(&str, &str, &str); 2] = [
    (
        "nullable-column",
        "/body/data",
        "PostgreSQL sorts NULL last when ascending",
    ),
    (
        "nullable-column-descending",
        "/body/data",
        "PostgreSQL sorts NULL first when descending",
    ),
];

/// The steps that sort by text: the recording comes from SQLite, which sorts by the letters' codes, so
/// `lowercase rust notes` comes after every title that starts with a capital. MySQL's and MariaDB's usual collations
/// ignore case, so it comes among the titles that start with an `L`, in PHP and in Rust alike.
const TEXT_ORDER: [(&str, &str, &str); 2] = [
    (
        "text-column",
        "/body/data",
        "MySQL and MariaDB sort text without regard to case",
    ),
    (
        "search-with-sort-and-page",
        "/body/data",
        "MySQL and MariaDB sort text without regard to case",
    ),
];

/// Replays a cassette without the accepted divergences, the [`NOT_YET`] pointers of its steps, nor the steps the
/// database decides: [`NULLS_ORDER`] on PostgreSQL, [`TEXT_ORDER`] on MySQL and MariaDB.
async fn replay_query(app: &Application, scenario: &str) -> laravel::Result<()> {
    let cassette = oracle::recorded(scenario)?;
    let by_database: &[_] = match oracle::database().as_str() {
        "postgres" => &NULLS_ORDER,
        "mysql" | "mariadb" => &TEXT_ORDER,
        _ => &[],
    };

    let mut left_out: Vec<Divergence> = cassette
        .steps
        .iter()
        .flat_map(|step| {
            let list = step.response.body.get("links").is_some();

            NOT_YET
                .iter()
                .chain(by_database)
                .filter(move |(only, ..)| if *only == "*" { list } else { *only == step.id })
                .map(|(_, pointer, reason)| {
                    serde_json::json!({
                        "id": "not-yet", "scenario": scenario, "step": step.id, "pointer": pointer, "reason": reason,
                    })
                })
        })
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()?;
    left_out.extend(oracle::accepted()?);

    oracle::seed("blog").await?;
    replay(app, &cassette, &left_out).await;

    Ok(())
}

#[laravel::test(app = oracle::app)]
async fn index_params(app: Application) -> laravel::Result<()> {
    replay_query(&app, "index-params").await
}

#[laravel::test(app = oracle::app)]
async fn index_search(app: Application) -> laravel::Result<()> {
    replay_query(&app, "index-search").await
}

#[laravel::test(app = oracle::app)]
async fn index_match(app: Application) -> laravel::Result<()> {
    replay_query(&app, "index-match").await
}

#[laravel::test(app = oracle::app)]
async fn index_sort(app: Application) -> laravel::Result<()> {
    replay_query(&app, "index-sort").await
}

#[laravel::test(app = oracle::app)]
async fn index_pagination(app: Application) -> laravel::Result<()> {
    replay_query(&app, "index-pagination").await
}
