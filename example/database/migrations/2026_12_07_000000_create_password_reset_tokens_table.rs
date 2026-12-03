//! Laravel's password reset tokens, as Laravel for PHP's default users migration creates them.
//! `POST /api/forgotPassword` writes a row and `POST /api/resetPassword` reads it, so a PHP
//! application's table keeps working after the move to Rust.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("password_reset_tokens", |table| {
            table.string("email").primary();
            table.string("token");
            table.timestamp("created_at").nullable();
        })
        .await
}
