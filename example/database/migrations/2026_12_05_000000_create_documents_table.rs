//! Documents, for the file and image fields, as Restify for PHP's oracle fixture creates them
//! (`php/tests/Oracle/database/migrations/2026_01_01_000005_create_documents_table.php`). Keep the two
//! schemas the same.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("documents", |table| {
            table.id();
            table.string("title");
            table.string("attachment").nullable();
            table.string("attachment_name").nullable();
            table.big_integer("attachment_size").nullable();
            table.string("cover").nullable();
            table.string("source").nullable();
            table.string("appendix").nullable();
            table.timestamps();
        })
        .await
}
