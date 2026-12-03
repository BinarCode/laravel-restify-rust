//! Tests of the replayer itself, on steps of the `errors` cassette that this app already answers like PHP.

mod oracle;

use laravel::Application;
use restify::testing::{Cassette, Divergence, replay};

const MATCHING: [&str; 3] = [
    "unauthenticated-without-token",
    "unauthenticated-with-unknown-token",
    "unprocessable-patch-negative-votes",
];

/// The `errors` cassette with only the given steps, after loading the blog seed.
async fn errors(steps: &[&str]) -> laravel::Result<Cassette> {
    let mut cassette = oracle::recorded("errors")?;
    cassette.steps.retain(|step| steps.contains(&step.id.as_str()));

    oracle::seed("blog").await?;

    Ok(cassette)
}

fn divergence(step: &str, pointer: &str) -> Divergence {
    serde_json::from_value(serde_json::json!({
        "id": "test", "scenario": "errors", "step": step, "pointer": pointer, "reason": "a test",
    }))
    .expect("a divergence")
}

#[laravel::test(app = oracle::app)]
async fn steps_answered_like_php_pass(app: Application) -> laravel::Result<()> {
    let cassette = errors(&MATCHING).await?;

    replay(&app, &cassette, &[]).await;

    Ok(())
}

#[laravel::test(app = oracle::app)]
async fn a_listed_divergence_hides_the_difference(app: Application) -> laravel::Result<()> {
    let cassette = errors(&["not-found-missing-post"]).await?;

    replay(
        &app,
        &cassette,
        &[divergence("not-found-missing-post", "/body/message")],
    )
    .await;

    Ok(())
}

#[laravel::test(app = oracle::app)]
#[should_panic(expected = "/body/message: PHP \"Please sign in.\", Rust \"Unauthenticated.\"")]
async fn a_difference_is_reported_with_its_pointer(app: Application) {
    let mut cassette = errors(&["unauthenticated-without-token"]).await.expect("the cassette");
    cassette.steps[0].response.body = serde_json::json!({ "message": "Please sign in." });

    replay(&app, &cassette, &[]).await;
}

/// PHP's recorder counts the rows after rolling back the token it made to record with, so the
/// tokens the replay makes for itself aren't a difference either.
#[laravel::test(app = oracle::app)]
async fn the_replays_own_tokens_are_not_a_difference_in_the_database(_app: Application) -> laravel::Result<()> {
    oracle::seed("blog").await?;
    let table = "personal_access_tokens";
    let mut columns: Vec<String> = laravel::db::default_connection()?
        .schema()
        .columns(table)
        .await?
        .into_iter()
        .map(|column| column.name)
        .collect();
    columns.sort();
    let rows = laravel::db::table(table).count().await?;

    let mut cassette = oracle::recorded("errors")?;
    cassette.steps.truncate(1);
    cassette.steps[0]
        .request
        .headers
        .insert("authorization".to_owned(), "Bearer {{token:1}}".to_owned());
    cassette.database = Some(serde_json::from_value(serde_json::json!({
        "driver": "sqlite",
        "tables": { table: { "columns": columns, "rows": rows } },
    }))?);

    let tokens = restify::testing::sanctum_tokens::<app::models::User>(&cassette).await?;
    let cassette = cassette.with_tokens(&tokens)?;
    assert_eq!(laravel::db::table(table).count().await?, rows + 1);

    let differences = restify::testing::database_differences(&cassette).await;
    assert!(differences.iter().all(|line| !line.contains(table)), "{differences:?}");

    Ok(())
}

#[laravel::test(app = oracle::app)]
#[should_panic(expected = "The divergence `test` at /body/message no longer differs")]
async fn a_divergence_that_no_longer_differs_fails(app: Application) {
    let cassette = errors(&["unauthenticated-without-token"]).await.expect("the cassette");

    replay(
        &app,
        &cassette,
        &[divergence("unauthenticated-without-token", "/body/message")],
    )
    .await;
}

/// A divergence at `/body` doesn't cover `/status`, and the failure says so.
#[laravel::test(app = oracle::app)]
#[should_panic(expected = "`/status` differs too. The divergence `test` at /body doesn't cover it")]
async fn a_body_divergence_does_not_cover_the_status(app: Application) {
    let mut cassette = errors(&["unauthenticated-without-token"]).await.expect("the cassette");
    cassette.steps[0].response.status = 403;
    cassette.steps[0].response.body = serde_json::json!({ "message": "Please sign in." });

    replay(
        &app,
        &cassette,
        &[divergence("unauthenticated-without-token", "/body")],
    )
    .await;
}
