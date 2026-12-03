//! The database connections, as the starter application writes them. The application's config
//! files run after every service provider's `config`, so whatever a provider sets on the
//! connections is replaced here: `example/tests/sqlite.rs` checks that SQLite's journal mode
//! still holds in an application shaped like this.

use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/laravel"),
        )
        .apply_env(env);

    database
}
