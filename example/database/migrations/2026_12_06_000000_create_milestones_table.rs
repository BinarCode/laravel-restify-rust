//! Milestones, for a `date` column: a calendar day without a time. Only the example app has this
//! table. Restify for PHP's oracle fixture has none.
//!
//! On MySQL and MariaDB, `title` uses the `utf8mb4_bin` collation, which tells upper from lower
//! case, so `tests/search.rs` can check the search on a column whose collation doesn't ignore case.

use laravel::db::{AnyTransaction, Driver};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let binary = matches!(tx.driver(), Driver::MySql | Driver::MariaDb);

    tx.schema()
        .create("milestones", |table| {
            table.id();
            let title = table.string("title");
            if binary {
                title.collation("utf8mb4_bin");
            }
            table.date("due_on").nullable();
            table.timestamps();
        })
        .await
}
