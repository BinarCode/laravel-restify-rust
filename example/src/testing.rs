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

    let sqlite = connection == "sqlite";

    crate::configure_with(restify)
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("APP_ENV", "testing"), ("APP_DEBUG", "true")])
        .with_env("DB_CONNECTION", connection)
        .with_env("DATABASE_URL", database)
        .with_config(move |config, _| {
            if sqlite {
                wait_for_the_previous_test(config);
            }
        })
        .refresh_database()
}

/// Make each new SQLite connection wait until the test that used the database file before it
/// has really closed its connection.
///
/// Each test borrows a database file, a "slot", and writes in a transaction that never commits.
/// When a test ends, the framework (`laravel-rust` 0.1.6 and 0.2.0) gives the slot back before that
/// connection has closed: SQLx closes it on a thread of its own a moment later. If the next test
/// takes the slot in that moment, its boot reads the slot and then deletes a row from it. SQLite
/// can't make a connection that has already read wait for another connection's write lock, so the
/// delete fails at once with "database is locked", whatever the busy timeout. It happened on CI, on
/// a busy machine.
///
/// `BEGIN IMMEDIATE` asks for the write lock before the connection reads anything, and SQLite
/// waits for that one through the busy timeout (5 seconds by default), until the old connection
/// closes and rolls back. The empty transaction then commits, so the test's own transaction
/// begins as usual. Remove this when the framework closes a slot's connections before giving it
/// back.
fn wait_for_the_previous_test(config: &mut laravel::config::Config) {
    let database = config.section_mut::<laravel::config::database::Database>();
    let name = database.default.clone();
    if let Some(connection) = database.connections.get_mut(&name) {
        connection
            .init_sql
            .push(laravel::db::sqlx::SqlStr::from_static("BEGIN IMMEDIATE; COMMIT"));
    }
}
