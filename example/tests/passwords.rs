//! Forgot and reset password (`Restify::password_reset`), beyond what the oracle's cassettes
//! record: the row a reset link leaves, so PHP can read it, the link's lifetime, the throttles,
//! and `RESTIFY_REVOKE_TOKENS_ON_RESET`.

mod common;

use laravel::auth::ResetPasswordEmail;
use laravel::db;
use laravel::hash::{self, PasswordHash};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use restify::RestifyConfig;
use serde_json::json;

/// Reset links point to the frontend at `http://localhost`.
fn app() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.section_mut::<RestifyConfig>().frontend_app_url = Some("http://localhost".to_owned());
        })
        .create()
}

/// [`app`], with the user's Sanctum tokens kept after a reset.
fn app_keeping_tokens() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            let restify = config.section_mut::<RestifyConfig>();
            restify.frontend_app_url = Some("http://localhost".to_owned());
            restify.revoke_tokens_on_reset = false;
        })
        .create()
}

/// Stops the clock on a whole second, which the database stores exactly.
fn stop_the_clock(app: &Application) {
    app.travel_to("2026-01-15T10:00:00Z".parse::<Timestamp>().expect("a valid time"));
}

/// Asks for Taylor's reset link and answers the token in it.
async fn forgot(app: &Application) -> String {
    let mail = laravel::mail::fake();
    app.post("/api/forgotPassword")
        .header("accept", "application/json")
        .json(json!({ "email": "taylor@example.com" }))
        .await
        .assert_ok()
        .assert_json_path("message", "Reset password link sent to your email.");

    let queued = mail.queued::<ResetPasswordEmail>();
    let email = queued.last().expect("a reset email").mailable();
    assert!(email.url.starts_with("http://localhost/password/reset?token="));
    assert!(email.url.ends_with("&email=taylor%40example.com"));

    email.token.clone()
}

async fn reset(app: &Application, token: &str, password: &str) -> TestResponse {
    app.post("/api/resetPassword")
        .header("accept", "application/json")
        .json(json!({
            "email": "taylor@example.com",
            "token": token,
            "password": password,
            "password_confirmation": password,
        }))
        .await
}

#[laravel::test(app = app)]
async fn a_reset_link_leaves_the_row_php_would_write(app: Application) -> laravel::Result<()> {
    stop_the_clock(&app);
    common::user("Taylor").await?;

    let token = forgot(&app).await;

    // The token is `hash_hmac('sha256', Str::random(40), $key)` in PHP: 64 hexadecimal digits.
    assert_eq!(token.len(), 64);
    assert!(token.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

    // PHP stores it hashed with bcrypt, in the `$2y$` form PHP's `password_verify` reads, with
    // the time it was made. So PHP's `DatabaseTokenRepository` accepts a link Rust emailed. The
    // cost is `BCRYPT_ROUNDS`, which tests lower.
    let (hashed, created_at): (PasswordHash, Timestamp) = db::table("password_reset_tokens")
        .select(["token", "created_at"])
        .filter(db::col("email").eq("taylor@example.com"))
        .first()
        .await?
        .expect("a token row");
    assert!(hashed.as_str().starts_with("$2y$"));
    assert!(hash::check(&token, &hashed).await);
    assert_eq!(created_at, laravel::now().timestamp());

    // The token sets the password once, and the row goes with it.
    reset(&app, &token, "new-password")
        .await
        .assert_ok()
        .assert_json_path("message", "Your password has been successfully reset.");
    reset(&app, &token, "other-password")
        .await
        .assert_status(400)
        .assert_json_path("message", "Provided invalid token.");
    app.post("/api/login")
        .header("accept", "application/json")
        .json(json!({ "email": "taylor@example.com", "password": "new-password" }))
        .await
        .assert_ok();

    Ok(())
}

/// A link works for 60 minutes, and a second one isn't sent within a minute of the first, as with
/// Laravel's defaults for `auth.passwords.users`.
#[laravel::test(app = app)]
async fn a_reset_link_works_for_an_hour(app: Application) -> laravel::Result<()> {
    stop_the_clock(&app);
    common::user("Taylor").await?;

    let token = forgot(&app).await;
    let mail = laravel::mail::fake();
    app.post("/api/forgotPassword")
        .header("accept", "application/json")
        .json(json!({ "email": "taylor@example.com" }))
        .await
        .assert_ok();
    assert!(
        mail.queued::<ResetPasswordEmail>().is_empty(),
        "no second email within a minute"
    );

    app.travel(61.minutes());
    reset(&app, &token, "new-password").await.assert_status(400);

    Ok(())
}

/// A reset logs the user out everywhere, unless `RESTIFY_REVOKE_TOKENS_ON_RESET` is `false`.
#[laravel::test(app = app)]
async fn a_reset_deletes_the_users_tokens(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    let token = forgot(&app).await;
    reset(&app, &token, "new-password").await.assert_ok();

    app.get("/api/restify/posts")
        .header("accept", "application/json")
        .token("taylor-token")
        .await
        .assert_status(401);

    Ok(())
}

#[laravel::test(app = app_keeping_tokens)]
async fn a_reset_can_keep_the_users_tokens(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    let token = forgot(&app).await;
    reset(&app, &token, "new-password").await.assert_ok();

    app.get("/api/restify/posts")
        .header("accept", "application/json")
        .token("taylor-token")
        .await
        .assert_ok();

    Ok(())
}

/// PHP's limits: 6 a minute from one IP address, for forgot password and for reset password.
#[laravel::test(app = app)]
async fn forgot_and_reset_are_throttled_as_in_php(app: Application) -> laravel::Result<()> {
    for path in ["/api/forgotPassword", "/api/resetPassword"] {
        let try_once = || {
            app.post(path)
                .with_ip([203, 0, 113, 1])
                .header("accept", "application/json")
                .json(json!({}))
        };
        for _ in 0..6 {
            try_once().await.assert_status(422);
        }
        try_once().await.assert_status(429);
    }

    Ok(())
}
