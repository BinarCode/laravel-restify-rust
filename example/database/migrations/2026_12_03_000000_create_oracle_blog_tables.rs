//! The rest of the blog that Restify for PHP's oracle fixture uses (`php/tests/Oracle/database/migrations`), so both
//! sides load the same seed, `oracle/seeds/blog.json`. Keep the two schemas the same.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.timestamp("email_verified_at").nullable();
            table.boolean("is_admin").default(false);
        })
        .await?;

    tx.schema()
        .alter("posts", |table| {
            table.decimal("rating", 4, 2).nullable();
            table.soft_deletes();
        })
        .await?;

    tx.schema()
        .alter("comments", |table| {
            table.foreign_id("user_id").nullable().references("users").null_on_delete();
        })
        .await?;

    // Sanctum's table, as `vendor/laravel/sanctum/database/migrations` creates it.
    tx.schema()
        .create("personal_access_tokens", |table| {
            table.id();
            table.morphs("tokenable");
            table.text("name");
            table.string("token").length(64).unique();
            table.text("abilities").nullable();
            table.timestamp("last_used_at").nullable();
            table.timestamp("expires_at").nullable().index();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("tags", |table| {
            table.id();
            table.string("name").unique();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("post_tag", |table| {
            table.id();
            table.foreign_id("post_id").constrained().cascade_on_delete();
            table.foreign_id("tag_id").constrained().cascade_on_delete();
            table.integer("position").default(0);
            table.unique(["post_id", "tag_id"]);
        })
        .await
}
