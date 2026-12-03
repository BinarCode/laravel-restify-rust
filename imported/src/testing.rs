use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

/// As `laravel new` writes it, with one line added: tests run on SQLite unless `TEST_DATABASE_URL`
/// names another database, such as PostgreSQL, so `bin/check-import` can pick it.
pub fn configure() -> ApplicationBuilder {
    let database =
        std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| "sqlite://storage/testing.sqlite?mode=rwc".to_owned());
    let connection = database.split(':').next().unwrap_or("sqlite").to_owned();

    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("CACHE_STORE", "memory"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
        ])
        .with_env("DB_CONNECTION", connection)
        .with_env("DATABASE_URL", database)
        .refresh_database()
}
