//! Tasks, each in a milestone: keys of type `u64`, as a new Laravel for Rust application writes
//! them. Only the example app has this table. Restify for PHP's oracle fixture has none.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tasks", |table| {
            table.id();
            table.foreign_id("milestone_id").constrained().cascade_on_delete();
            table.string("title");
            table.integer("estimate").unsigned().nullable();
            table.timestamps();
        })
        .await
}
