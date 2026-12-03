mod common;

use app::models::Post;
use laravel::model::create;
use laravel::testing::prelude::*;

/// A user who can't see `email` can't search, filter or sort by it either. An admin can.
#[laravel::test]
async fn a_hidden_field_is_not_searched_filtered_or_sorted(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let admin = common::admin("Abigail").await?;

    // Searching for part of Taylor's email address finds nothing: no name contains it.
    app.get("/api/restify/users?search=taylor@")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/api/restify/users?search=taylor@")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    // The filter on `email` is ignored, so both users are listed.
    app.get("/api/restify/users?email=taylor@example.com")
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/api/restify/users?email=taylor@example.com")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);

    Ok(())
}

/// The list tool ignores a hidden field's column too.
#[cfg(feature = "mcp")]
#[laravel::test(app = common::direct_mcp)]
async fn a_tool_does_not_search_a_hidden_field(app: Application) -> laravel::Result<()> {
    use common::Mcp;

    common::user("Taylor").await?;
    let call = |arguments: serde_json::Value| json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "users-index-tool", "arguments": arguments } });

    app.post("/mcp/restify")
        .token("taylor-token")
        .message(call(json!({ "search": "taylor@" })))
        .await
        .assert_json(json!({ "result": { "isError": false } }))
        .assert_json_count_at("result.structuredContent.data", 0);

    Ok(())
}

/// `PostRepository::fields` hides the body from lists, computes the excerpt, and shows `featured`
/// to admins alone.
#[laravel::test]
async fn a_resource_shows_the_fields_of_its_view(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let admin = common::admin("Abigail").await?;
    let (first, featured, _) = common::posts(&taylor).await?;
    let url = format!("/api/restify/posts/{}", first.id);

    app.get(&url)
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_path("data.attributes.body", "A new framework")
        .assert_json_path("data.attributes.excerpt", "A new framework")
        .assert_json_path("data.attributes.rating", json!(null))
        .assert_json_missing_path("data.attributes.featured")
        .assert_json_missing_path("data.attributes.id")
        .assert_json_missing_path("data.attributes.updated_at")
        .assert_json_missing_path("data.attributes.internal_notes");
    app.get("/api/restify/posts")
        .acting_as(&taylor)
        .await
        .assert_json_path("data.2.attributes.excerpt", "A new framework")
        .assert_json_missing_path("data.2.attributes.body")
        .assert_json_missing_path("data.2.attributes.featured");

    // An admin sees `featured`, as `0` or `1`.
    app.get(&url)
        .acting_as(&admin)
        .await
        .assert_json_path("data.attributes.featured", 0);
    app.get(format!("/api/restify/posts/{}", featured.id))
        .acting_as(&admin)
        .await
        .assert_json_path("data.attributes.featured", 1);
    app.get("/api/restify/posts")
        .acting_as(&admin)
        .await
        .assert_json_path("data.1.attributes.featured", 1);

    // The answer to a create or an update shows what a list shows.
    app.patch(&url)
        .acting_as(&taylor)
        .json(json!({ "votes": 1 }))
        .await
        .assert_json_path("data.attributes.votes", 1)
        .assert_json_missing_path("data.attributes.body");

    Ok(())
}

/// A decimal is written with the field's number of decimals, and a timestamp with microseconds.
#[laravel::test]
async fn values_are_written_in_the_fields_format(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let post = create!(Post {
        user: &taylor,
        title: "Rated",
        rating: "4.5".parse::<laravel::numeric::Decimal>()?,
        published_at: "2026-01-02T09:30:00Z".parse::<laravel::time::Timestamp>()?,
    })
    .await?;

    app.get(format!("/api/restify/posts/{}", post.id))
        .acting_as(&taylor)
        .await
        .assert_json_path("data.attributes.rating", "4.50")
        .assert_json_path("data.attributes.published_at", "2026-01-02T09:30:00.000000Z");

    Ok(())
}

/// `DraftRepository` renames a field, gives one a default, computes one from the request, and
/// defines its list's fields on their own.
#[laravel::test]
async fn a_repository_shapes_its_fields(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let (_, _, draft) = common::posts(&taylor).await?;
    common::posts(&abigail).await?;
    let url = format!("/api/restify/drafts/{}", draft.id);

    app.get(&url)
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json(json!({
            "data": {
                "id": draft.id.to_string(),
                "type": "drafts",
                "attributes": {
                    "headline": "Untitled draft",
                    "body": "Nothing written yet.",
                    "votes": 20,
                    "is_mine": true,
                },
            },
        }))
        .assert_json_missing_path("data.attributes.title");

    // `fields_for` gives the list its own fields.
    app.get("/api/restify/drafts")
        .acting_as(&taylor)
        .await
        .assert_json_count_at("data", 3)
        .assert_json_path(
            "data.0.attributes",
            json!({ "headline": "UNTITLED DRAFT", "votes": 20 }),
        );

    // `query` keeps another user's drafts out of reach.
    app.get(&url).acting_as(&abigail).await.assert_not_found();

    Ok(())
}

/// `DraftRepository::scopes` filters and sorts with its own queries.
#[laravel::test]
async fn scopes_filter_and_sort_with_their_own_queries(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let (first, second, third) = common::posts(&taylor).await?;
    let ids = async |query: &str| -> Vec<String> {
        let page: serde_json::Value = app
            .get(format!("/api/restify/drafts?{query}"))
            .acting_as(&taylor)
            .await
            .assert_ok()
            .json();

        page["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|draft| draft["id"].as_str().map(str::to_owned))
            .collect()
    };
    let id = |post: &Post| post.id.to_string();

    assert_eq!(ids("sort=popular").await, [id(&second), id(&third), id(&first)]);
    assert_eq!(ids("sort=-popular").await, [id(&first), id(&third), id(&second)]);
    // The label names the attribute. The column names the parameter.
    assert_eq!(ids("sort=title").await, [id(&first), id(&second), id(&third)]);
    assert_eq!(ids("longer_than=20&sort=title").await, [id(&second)]);
    assert_eq!(ids("-longer_than=20&sort=title").await, [id(&first), id(&third)]);

    // A sort the repository doesn't declare is ignored, as in Restify for PHP: the newest come first.
    assert_eq!(ids("sort=headline").await, [id(&third), id(&second), id(&first)]);

    Ok(())
}

/// A file kept in the database, whose `data` is bytes: a type that can't read a filter's value.
#[laravel::model::model]
pub struct Blob {
    pub id: u64,
    pub data: Vec<u8>,
}

/// What a client sends to store a blob.
#[laravel::input(fills = Blob)]
#[validate(authenticated)]
#[derive(restify::Schema)]
pub struct NewBlob {
    /// The bytes.
    pub data: Vec<u8>,
}

/// Blobs filtered by `data`, which no filter value could ever equal.
struct FilteredBlobs;

impl restify::Repository for FilteredBlobs {
    type Model = Blob;
    type Store = NewBlob;
    type Update = NewBlob;

    fn uri_key() -> String {
        "blobs".to_owned()
    }

    fn fields() -> Vec<restify::Field<Blob>> {
        vec![restify::Field::new(Blob::data).matchable_as(restify::MatchKind::Text)]
    }

    async fn authorize(_action: restify::Action, _request: &Request, _blob: Option<&Blob>) -> laravel::Result<()> {
        Ok(())
    }
}

fn filtered_blobs() -> Application {
    app::testing::configure_with(app::restify().repository::<FilteredBlobs>()).create()
}

/// `matchable_as` on a column whose type can't read a filter's value would answer every filter
/// with no rows, so the application refuses to start and says what to do instead.
#[laravel::test(app = filtered_blobs)]
#[should_panic(
    expected = "The blobs field `data` is `matchable_as(MatchKind::Text)`, but its column's type can't read a filter's value"
)]
async fn the_application_refuses_a_filter_its_column_type_cannot_read(_app: Application) {}
