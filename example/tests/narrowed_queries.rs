//! `Repository::query` with a subquery: `AuthorRepository`, PHP's `indexQuery` with
//! `orWhereHas('posts')`.

mod common;

use app::models::{AuthorRepository, Post};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

/// The example app, plus the authors.
fn authors() -> Application {
    app::testing::configure_with(app::restify().repository::<AuthorRepository>()).create()
}

/// The names a list shows, in order.
fn names(answer: &Value) -> Vec<Value> {
    answer["data"]
        .as_array()
        .map(|rows| rows.iter().map(|row| row["attributes"]["name"].clone()).collect())
        .unwrap_or_default()
}

/// The list keeps the logged-in user and each user with a post that isn't deleted, as PHP's
/// `whereHas` leaves out soft-deleted rows. Showing one user isn't narrowed.
#[laravel::test(app = authors)]
async fn an_exists_subquery_narrows_the_list(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let dayle = common::user("Dayle").await?;
    let otwell = common::user("Otwell").await?;
    create!(Post {
        user: &abigail,
        title: "Kept"
    })
    .await?;
    let mut deleted = create!(Post {
        user: &dayle,
        title: "Deleted"
    })
    .await?;
    update!(deleted {
        deleted_at: laravel::now()
    })
    .await?;

    let list = app
        .get("/api/restify/authors?sort=name")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .json();
    assert_eq!(names(&list), [json!("Abigail"), json!("Taylor")]);

    app.get(format!("/api/restify/authors/{}", otwell.id))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.attributes.name", "Otwell");

    Ok(())
}
