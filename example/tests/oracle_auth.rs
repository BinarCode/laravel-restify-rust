//! The oracle's W6 Auth and soft deletes cassettes: see `oracle/README.md`.

mod oracle;

use laravel::Application;
use oracle::{cassette, replay_except};

cassette!(sanctum);
cassette!(profile);

/// PHP logs the user in before it answers a login. The framework has no public way to give a request a user that no
/// guard authenticated, so the answer is the one a guest gets: these two pointers differ for each login step.
const LOGGED_IN: [&str; 2] = ["/body/meta/authorizedToShow", "/body/meta/authorizedToUpdate"];

/// [`LOGGED_IN`] for each of `steps`.
fn logins<'a>(steps: &[&'a str]) -> Vec<(&'a str, &'static str, &'static str)> {
    steps
        .iter()
        .flat_map(|step| LOGGED_IN.map(|pointer| (*step, pointer, "framework: no way to log a user in on a request")))
        .collect()
}

#[laravel::test(app = oracle::app)]
async fn auth(app: Application) -> laravel::Result<()> {
    replay_except(&app, "auth", &logins(&["login"])).await
}

#[laravel::test(app = oracle::app)]
async fn soft_deletes(app: Application) -> laravel::Result<()> {
    replay_except(&app, "soft-deletes", &[]).await
}

/// Forgot and reset password: the mailed link, a token PHP stored before the switch, an expired one.
#[laravel::test(app = oracle::frontend_app)]
async fn passwords(app: Application) -> laravel::Result<()> {
    replay_except(
        &app,
        "passwords",
        &logins(&["login-with-short-password", "login-with-new-password"]),
    )
    .await
}

#[laravel::test(app = oracle::verifying_app)]
async fn verify_email(app: Application) -> laravel::Result<()> {
    replay_except(&app, "verify-email", &[]).await
}

#[laravel::test(app = oracle::verifying_json_app)]
async fn verify_email_json(app: Application) -> laravel::Result<()> {
    replay_except(&app, "verify-email-json", &[]).await
}
