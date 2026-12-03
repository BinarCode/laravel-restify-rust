//! Replays the cassettes in `oracle/cassettes`: what Restify for PHP answered, sent again to this app.
//!
//! Each `oracle_<area>.rs` file declares one test per cassette with [`cassette!`], or with [`replay_except`] when
//! the test accepts differences of its own, each with its reason. See `oracle/README.md`.

#![allow(dead_code, unused_imports, unused_macros)]

use laravel::Application;
use restify::testing::{Cassette, Divergence};

/// The PHP fixture's `APP_KEY` (`tests/Oracle/OracleTestCase.php`). Signed links, such as the email verification
/// links, are signed with it, so a link PHP emailed must work here too.
const APP_KEY: &str = "base64:la8jDWcqBHfGO6PR+OA9FAZqdi0XQKuhnzqc5tUATZs=";

/// The app the PHP fixture is, as far as the environment goes: debug off, so errors show their short message, and
/// the fixture's `APP_KEY`.
pub fn app() -> Application {
    fixture(app::restify()).create()
}

/// The app with the frontend at `http://localhost`, as the `passwords` scenario sets PHP's
/// `restify.auth.frontend_app_url`: reset links may point there.
pub fn frontend_app() -> Application {
    fixture(app::restify())
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().frontend_app_url = Some("http://localhost".to_owned());
        })
        .create()
}

/// The app with email verification on. The `verify-email` scenarios set PHP's up the same way, with a user model
/// that implements `MustVerifyEmail`.
pub fn verifying_app() -> Application {
    fixture(app::restify().email_verification::<app::models::UserRepository>()).create()
}

/// [`verifying_app`] answering JSON from the verify endpoint, as PHP does with an empty `user_verify_url`.
pub fn verifying_json_app() -> Application {
    fixture(app::restify().email_verification::<app::models::UserRepository>())
        .with_config(|config, _| {
            config.section_mut::<restify::RestifyConfig>().user_verify_url = Some(String::new());
        })
        .create()
}

fn fixture(restify: restify::Restify) -> laravel::foundation::ApplicationBuilder {
    app::testing::configure_with(restify)
        .with_env("APP_DEBUG", "false")
        .with_env("APP_KEY", APP_KEY)
}

/// The database the tests run on, named by the scheme of `TEST_DATABASE_URL`: `sqlite` without it, else `postgres`,
/// `mysql` or `mariadb`. A step whose answer the database decides, such as the order of `NULL`, is left out of the
/// comparison on the databases that answer it differently from SQLite, where PHP recorded it.
pub fn database() -> String {
    std::env::var("TEST_DATABASE_URL")
        .ok()
        .and_then(|url| url.split(':').next().map(str::to_owned))
        .unwrap_or_else(|| "sqlite".to_owned())
}

/// Loads the cassette's seed, then replays the cassette against `app`.
pub async fn replay(app: &Application, scenario: &str) -> laravel::Result<()> {
    replay_except(app, scenario, &[]).await
}

/// Replays the cassette as [`replay`] does, and also lets each `(step, pointer, reason)` of `not_yet` differ.
/// Like the accepted divergences, each must still differ, so the test says when one is fixed.
pub async fn replay_except(app: &Application, scenario: &str, not_yet: &[(&str, &str, &str)]) -> laravel::Result<()> {
    let cassette = recorded(scenario)?;
    let mut divergences = accepted()?;
    for (step, pointer, reason) in not_yet {
        divergences.push(Divergence::new(scenario, step, pointer, reason));
    }

    seed(cassette.seed.as_deref().unwrap_or("blog")).await?;
    restify::testing::replay(app, &cassette, &divergences).await;

    Ok(())
}

/// Loads `seeds/<name>.json`. Its users sign in with the Sanctum tokens it holds, which the app's
/// `Sanctum<User>` guard checks as PHP did.
pub async fn seed(name: &str) -> laravel::Result<()> {
    restify::testing::seed(&read(&format!("seeds/{name}.json"))).await
}

/// The differences from PHP accepted on purpose, from `divergences.json`.
pub fn accepted() -> laravel::Result<Vec<Divergence>> {
    Ok(serde_json::from_str(&read("divergences.json"))?)
}

/// A cassette, by its name in `cassettes/`. The files its steps upload are in `files/`, and their paths start
/// from `scenarios/`, as the scenarios name them.
pub fn recorded(name: &str) -> laravel::Result<Cassette> {
    let cassette = Cassette::from_json(&read(&format!("cassettes/{name}.json")))?;

    Ok(cassette.with_files(format!("{}/../oracle/scenarios", env!("CARGO_MANIFEST_DIR"))))
}

fn read(file: &str) -> String {
    let path = format!("{}/../oracle/{file}", env!("CARGO_MANIFEST_DIR"));

    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"))
}

/// Declares a test that replays the cassette named like the test, with `-` for `_`: `cassette!(index_params)`
/// replays `cassettes/index-params.json`. Attributes such as `#[ignore = ".."]` go before the name.
macro_rules! cassette {
    ($(#[$attribute:meta])* $name:ident) => {
        #[laravel::test(app = oracle::app)]
        $(#[$attribute])*
        async fn $name(app: laravel::Application) -> laravel::Result<()> {
            oracle::replay(&app, &stringify!($name).replace('_', "-")).await
        }
    };
}

pub(crate) use cassette;
