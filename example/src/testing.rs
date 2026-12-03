use laravel::Application;
use laravel::foundation::ApplicationBuilder;

pub fn create() -> Application {
    configure().create()
}

/// Tests run on SQLite unless `TEST_DATABASE_URL` names another database, such as PostgreSQL.
pub fn configure() -> ApplicationBuilder {
    configure_with(crate::restify())
}

/// [`configure`] with `restify` as the Restify provider, for a test with a repository of its own.
pub fn configure_with(restify: restify::Restify) -> ApplicationBuilder {
    let database =
        std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| "sqlite://storage/testing.sqlite?mode=rwc".to_owned());
    let connection = database.split(':').next().unwrap_or("sqlite").to_owned();

    crate::configure_with(restify)
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("APP_ENV", "testing"), ("APP_DEBUG", "true")])
        .with_env("DB_CONNECTION", connection)
        .with_env("DATABASE_URL", database)
        .refresh_database()
}
