//! SQLite's write-ahead log, turned on as the guides say: `journal_mode=wal` in `DATABASE_URL`.
//! The example has a `src/config/database.rs` like the starter's, which sets the connections after
//! every provider, so this is what a real application gets: the database file must be in `wal`
//! mode after a write.

use laravel::db::sqlx::{self, Connection};
use laravel::testing::prelude::*;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/storage/wal.sqlite");

fn app_with_wal() -> Application {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{FILE}{suffix}"));
    }

    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", format!("sqlite://{FILE}?mode=rwc&journal_mode=wal"))
        .create()
}

/// The journal mode of the file, read through a connection of its own that sets none.
async fn journal_mode() -> laravel::Result<String> {
    let mut connection = sqlx::SqliteConnection::connect(&format!("sqlite://{FILE}")).await?;

    Ok(sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&mut connection)
        .await?)
}

#[laravel::test(app = app_with_wal)]
async fn the_file_is_in_wal_mode_after_a_write(_app: Application) -> laravel::Result<()> {
    laravel::db::query!("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT)")
        .statement()
        .await?;
    laravel::db::query!("INSERT INTO notes (body) VALUES ('one')")
        .statement()
        .await?;

    assert_eq!(journal_mode().await?, "wal");

    Ok(())
}
