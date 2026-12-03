//! Teams, for the relationship writes, as Restify for PHP's oracle fixture creates them
//! (`php/tests/Oracle/database/migrations/2026_01_01_000004_create_teams_tables.php`). Members join a
//! team through a join table with a column (`team_user.role`), tags through a polymorphic join
//! table (`taggables`), and notes belong to a team or a post polymorphically (`notes.notable_*`).
//! Keep the two schemas the same.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("teams", |table| {
            table.id();
            table.string("name");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("team_user", |table| {
            table.id();
            table.foreign_id("team_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("role").default("member");
            table.unique(["team_id", "user_id"]);
        })
        .await?;

    tx.schema()
        .create("taggables", |table| {
            table.id();
            table.foreign_id("tag_id").constrained().cascade_on_delete();
            table.morphs("taggable");
        })
        .await?;

    tx.schema()
        .create("notes", |table| {
            table.id();
            table.morphs("notable");
            table.text("body");
            table.timestamps();
        })
        .await
}
