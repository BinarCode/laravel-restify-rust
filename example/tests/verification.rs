//! Email verification (`Restify::email_verification`), beyond what the oracle's cassettes record:
//! it is off until called, the link expires after an hour, and the endpoint is throttled.

use app::models::UserRepository;
use laravel::auth::VerificationEmail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

fn verifying_app() -> Application {
    app::testing::configure_with(app::restify().email_verification::<UserRepository>())
        .with_env("APP_URL", "http://localhost")
        .with_env("APP_KEY", "base64:la8jDWcqBHfGO6PR+OA9FAZqdi0XQKuhnzqc5tUATZs=")
        .create()
}

async fn register(app: &Application) -> TestResponse {
    app.post("/api/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Dan",
            "email": "dan@example.com",
            "password": "secret-password",
            "password_confirmation": "secret-password",
        }))
        .await
}

#[laravel::test]
async fn registering_sends_no_link_by_default(app: Application) -> laravel::Result<()> {
    let mail = laravel::mail::fake();

    let answer = register(&app).await.assert_ok().json();

    assert!(mail.queued::<VerificationEmail>().is_empty());
    assert!(answer["meta"].get("email_verification_sent").is_none());
    app.post("/api/verify/1/hash").await.assert_status(404);

    Ok(())
}

#[laravel::test(app = verifying_app)]
async fn a_verification_link_works_for_an_hour(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-01-15T10:00:00Z".parse::<Timestamp>().expect("a valid time"));
    let mail = laravel::mail::fake();

    let answer = register(&app)
        .await
        .assert_ok()
        .assert_json_path("meta.email_verification_sent", true)
        .json();
    // The database picks the id: on PostgreSQL the count goes on from earlier tests.
    let id = answer["id"].as_str().expect("an id").to_owned();
    let queued = mail.queued::<VerificationEmail>();
    let link = queued.last().expect("a verification email").mailable().url.clone();
    let path = link.strip_prefix("http://localhost").expect("a link to the app");

    app.travel(61.minutes());
    let location = format!(
        "/verify/{id}/97b3daf2226ef5d6b6ab7d8ecda3085bac049235?success=false&message=Invalid+or+expired+verification+link."
    );
    app.post(path)
        .await
        .assert_status(302)
        .assert_header("location", &location);

    Ok(())
}

/// PHP's limit: 6 a minute from one IP address.
#[laravel::test(app = verifying_app)]
async fn verify_is_throttled_as_in_php(app: Application) -> laravel::Result<()> {
    let try_once = || app.post("/api/verify/1/hash").with_ip([203, 0, 113, 1]);
    for _ in 0..6 {
        try_once().await.assert_status(302);
    }
    try_once().await.assert_status(429);

    Ok(())
}
