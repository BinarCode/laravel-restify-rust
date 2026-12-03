mod common;

use app::models::Post;
use laravel::testing::prelude::*;
use serde_json::{Map, Value};

#[laravel::test]
async fn posts_are_stored_in_bulk(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let abigail = common::user("Abigail").await?;

    // The `creating` hook runs for each item, so `user_id` comes from the logged-in user. As in
    // Restify for PHP, the answer holds each model's own JSON, not a resource.
    app.post("/api/restify/posts/bulk")
        .acting_as(&taylor)
        .json(json!([
            { "title": "First", "votes": 1 },
            { "title": "Second", "body": "Text" },
        ]))
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json(json!({ "data": [
            { "title": "First", "votes": 1, "user_id": taylor.id },
            { "title": "Second", "body": "Text", "user_id": taylor.id },
        ] }))
        .assert_json_missing_path("data.0.type");

    app.assert_database_count("posts", 2).await;
    app.assert_database_has("posts", json!({ "title": "Second", "user_id": taylor.id }))
        .await;

    // A key the input doesn't declare is ignored, as the single endpoint ignores it.
    app.post("/api/restify/posts/bulk")
        .acting_as(&taylor)
        .json(json!([{ "title": "Third", "user_id": abigail.id }]))
        .await
        .assert_ok();
    app.assert_database_has("posts", json!({ "title": "Third", "user_id": taylor.id }))
        .await;
    app.assert_database_count("posts", 3).await;

    // Only an admin may write in bulk.
    app.post("/api/restify/posts/bulk")
        .acting_as(&abigail)
        .json(json!([{ "title": "Fourth" }]))
        .await
        .assert_forbidden();
    app.assert_database_count("posts", 3).await;

    Ok(())
}

#[laravel::test]
async fn a_bulk_store_writes_nothing_when_one_item_is_invalid(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;

    // The first item is written before the second fails, so this proves the rollback.
    app.post("/api/restify/posts/bulk")
        .acting_as(&taylor)
        .json(json!([{ "title": "Valid" }, { "title": "", "votes": -1 }]))
        .await
        .assert_unprocessable()
        .assert_json_path_where("errors", |errors: Map<String, Value>| {
            errors.contains_key("1.title") && errors.contains_key("1.votes") && errors.len() == 2
        });

    // Posts are soft-deleted: the rows stay, with a `deleted_at`.
    assert!(Post::first_where(Post::deleted_at.is_null()).await?.is_none());

    Ok(())
}

/// A missing required key gets the input struct's own message in bulk too, as in a single create or full
/// update. Restify for PHP gives the default "The 1.title field is required." there: a PHP bug.
#[laravel::test]
async fn bulk_items_get_the_fields_own_messages(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.post("/api/restify/posts/bulk")
        .acting_as(&taylor)
        .json(json!([{ "title": "Fine" }, { "votes": 2 }]))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "A post needs a title.",
            "errors": { "1.title": ["A post needs a title."] },
        }));

    app.post("/api/restify/posts/bulk/update")
        .acting_as(&taylor)
        .json(json!([{ "id": first.id, "votes": 11 }]))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "A post needs a title.",
            "errors": { "0.title": ["A post needs a title."] },
        }));

    Ok(())
}

#[laravel::test]
async fn posts_are_updated_in_bulk(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let (first, second, _) = common::posts(&taylor).await?;

    app.post("/api/restify/posts/bulk/update")
        .acting_as(&taylor)
        .json(json!([
            { "id": first.id, "title": "Laravel for Rust", "votes": 11 },
            { "id": second.id.to_string(), "title": "Renamed" },
        ]))
        .await
        .assert_ok()
        .assert_exact_json(json!({}));

    app.assert_database_has("posts", json!({ "id": first.id, "votes": 11 }))
        .await;
    app.assert_database_has("posts", json!({ "id": second.id, "title": "Renamed" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_bulk_update_changes_nothing_when_one_item_is_refused(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let (mine, _, _) = common::posts(&taylor).await?;
    let (theirs, _, _) = common::posts(&abigail).await?;
    let update = async |items: Value| {
        app.post("/api/restify/posts/bulk/update")
            .acting_as(&taylor)
            .json(items)
            .await
    };

    // Only an admin may update in bulk.
    app.post("/api/restify/posts/bulk/update")
        .acting_as(&abigail)
        .json(json!([{ "id": theirs.id, "title": "Mine", "votes": 99 }]))
        .await
        .assert_forbidden();

    // Every record is found before any is changed.
    update(json!([{ "id": mine.id, "title": "Mine", "votes": 99 }, { "id": 999_999, "title": "Gone", "votes": 99 }]))
        .await
        .assert_not_found();

    update(json!([{ "id": mine.id, "title": "Mine", "votes": 99 }, { "title": "No key", "votes": 99 }]))
        .await
        .assert_unprocessable()
        .assert_json_path_where("errors", |errors: Map<String, Value>| errors.contains_key("1.id"));

    app.assert_database_has("posts", json!({ "id": mine.id, "votes": 10 }))
        .await;
    app.assert_database_missing("posts", json!({ "votes": 99 })).await;

    Ok(())
}

#[laravel::test]
async fn posts_are_deleted_in_bulk_or_not_at_all(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let (first, _, third) = common::posts(&taylor).await?;
    let delete = async |ids: Value| {
        app.delete("/api/restify/posts/bulk/delete")
            .acting_as(&taylor)
            .json(ids)
            .await
    };

    // Only an admin may delete in bulk.
    app.delete("/api/restify/posts/bulk/delete")
        .acting_as(&abigail)
        .json(json!([first.id]))
        .await
        .assert_forbidden();
    // Every record is found before any is deleted.
    delete(json!([first.id, 999_999])).await.assert_not_found();
    app.assert_database_count("posts", 3).await;

    // A key sent twice deletes its record once. The answer is an empty array, as in Restify for PHP.
    delete(json!([first.id, third.id.to_string(), first.id]))
        .await
        .assert_ok()
        .assert_exact_json(json!([]));

    // Posts are soft-deleted: the rows stay, with a `deleted_at`.
    for post in [&first, &third] {
        let post = Post::first_where(Post::id.eq(post.id)).await?.expect("the row stays");
        assert!(post.deleted_at.is_some());
    }
    app.assert_database_count("posts", 3).await;

    Ok(())
}

#[laravel::test]
async fn a_bulk_request_must_send_between_one_and_max_bulk_items(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let store = async |body: Value| app.post("/api/restify/posts/bulk").acting_as(&taylor).json(body).await;
    let too_many: Vec<Value> = (0..101).map(|n| json!({ "title": format!("Post {n}") })).collect();

    store(json!(too_many))
        .await
        .assert_unprocessable()
        .assert_json_structure(json!({ "errors": ["items"] }));
    store(json!([])).await.assert_unprocessable();
    store(json!({ "title": "Not a list" }))
        .await
        .assert_unprocessable()
        .assert_json_structure(json!({ "errors": ["items"] }));

    // Posts are soft-deleted: the rows stay, with a `deleted_at`.
    assert!(Post::first_where(Post::deleted_at.is_null()).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn bulk_endpoints_need_a_valid_api_token(app: Application) -> laravel::Result<()> {
    app.post("/api/restify/posts/bulk")
        .json(json!([{ "title": "Hello" }]))
        .await
        .assert_unauthorized();
    app.delete("/api/restify/posts/bulk/delete")
        .json(json!([1]))
        .await
        .assert_unauthorized();

    Ok(())
}

/// What a client sends to create a titled post. `title` has its own message for a wrong type, and
/// a rule before `required`, as `restify:import` writes PHP's `['max:200', 'required']`.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(restify::Schema)]
struct NewTitled {
    #[validate(
        max_length(255),
        required.message("A post needs a title."),
        invalid = "The :attribute field must be a string."
    )]
    title: String,
}

/// A rule with its own message is still a rule: the payload lists it by name, and the field is
/// required. `invalid = ".."` sets a message and is no rule.
#[test]
fn a_rule_with_its_own_message_is_listed_in_the_payload() {
    assert_eq!(
        <NewTitled as restify::Schema>::payload(),
        serde_json::json!({ "title": ["max:255", "required"] })
    );
    assert_eq!(<NewTitled as restify::Schema>::required(), ["title"]);
}

/// Posts created from `NewTitled`.
struct Titled;

impl restify::Repository for Titled {
    type Model = Post;
    type Store = NewTitled;
    type Update = app::models::EditPost;

    fn uri_key() -> String {
        "titled".to_owned()
    }

    fn fields() -> Vec<restify::Field<Post>> {
        vec![restify::Field::new(Post::title)]
    }

    async fn creating(
        create: laravel::model::CreateBuilder<Post>,
        _input: &NewTitled,
        _request: &Request,
    ) -> laravel::Result<laravel::model::CreateBuilder<Post>> {
        Ok(create.set(Post::user_id, 1))
    }

    async fn authorize(_action: restify::Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

fn titled() -> Application {
    app::testing::configure_with(app::restify().repository::<Titled>()).create()
}

/// A bulk item that leaves out a required key shows only that key's `required` message, as a
/// single create does. Its type isn't checked: Laravel skips a type rule on a missing value.
#[laravel::test(app = titled)]
async fn a_missing_key_in_a_bulk_item_is_only_required(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;

    app.post("/api/restify/titled")
        .acting_as(&taylor)
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "A post needs a title.",
            "errors": { "title": ["A post needs a title."] },
        }));
    app.post("/api/restify/titled/bulk")
        .acting_as(&taylor)
        .json(json!([{ "title": "Fine" }, {}]))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "A post needs a title.",
            "errors": { "1.title": ["A post needs a title."] },
        }));

    Ok(())
}

/// What a client sends to change a titled post, with a rule before `required`.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(restify::Schema)]
struct EditTitled {
    #[validate(
        max_length(255),
        required.message("A post needs a title."),
        invalid = "The :attribute field must be a string."
    )]
    title: laravel::validation::Sometimes<String>,
}

/// Posts changed with `EditTitled`.
struct EditsTitled;

impl restify::Repository for EditsTitled {
    type Model = Post;
    type Store = NewTitled;
    type Update = EditTitled;

    fn uri_key() -> String {
        "edits-titled".to_owned()
    }

    fn fields() -> Vec<restify::Field<Post>> {
        vec![restify::Field::new(Post::title)]
    }

    async fn authorize(_action: restify::Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

fn edits_titled() -> Application {
    app::testing::configure_with(app::restify().repository::<EditsTitled>()).create()
}

/// A full update and a bulk update that leave out a required key show only its `required`
/// message, even when a rule comes before `required`.
#[laravel::test(app = edits_titled)]
async fn a_missing_key_in_an_update_is_only_required(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.put(format!("/api/restify/edits-titled/{}", first.id))
        .acting_as(&taylor)
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "A post needs a title.",
            "errors": { "title": ["A post needs a title."] },
        }));
    app.post("/api/restify/edits-titled/bulk/update")
        .acting_as(&taylor)
        .json(json!([{ "id": first.id }]))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "A post needs a title.",
            "errors": { "0.title": ["A post needs a title."] },
        }));

    Ok(())
}

/// What a client sends to change a post, with Laravel's own `required` message.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(restify::Schema)]
struct EditRequired {
    #[validate(required)]
    title: laravel::validation::Sometimes<String>,
}

/// Posts changed with `EditRequired`.
struct EditsRequired;

impl restify::Repository for EditsRequired {
    type Model = Post;
    type Store = NewTitled;
    type Update = EditRequired;

    fn uri_key() -> String {
        "edits-required".to_owned()
    }

    fn fields() -> Vec<restify::Field<Post>> {
        vec![restify::Field::new(Post::title)]
    }

    async fn authorize(_action: restify::Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

fn edits_required() -> Application {
    app::testing::configure_with(app::restify().repository::<EditsRequired>()).create()
}

/// A full update with an empty body names the missing key the way Laravel does, with no prefix.
#[laravel::test(app = edits_required)]
async fn an_empty_update_names_the_missing_key(app: Application) -> laravel::Result<()> {
    let taylor = common::admin("Taylor").await?;
    let (first, _, _) = common::posts(&taylor).await?;

    app.put(format!("/api/restify/edits-required/{}", first.id))
        .acting_as(&taylor)
        .json(json!({}))
        .await
        .assert_unprocessable()
        .assert_exact_json(json!({
            "message": "The title field is required.",
            "errors": { "title": ["The title field is required."] },
        }));

    Ok(())
}

/// Posts that anyone may write in bulk. Only an admin may set `featured`.
struct OpenBulk;

impl restify::Repository for OpenBulk {
    type Model = Post;
    type Store = app::models::NewPost;
    type Update = app::models::EditPost;

    fn uri_key() -> String {
        "open-bulk".to_owned()
    }

    fn fields() -> Vec<restify::Field<Post>> {
        vec![
            restify::Field::new(Post::title),
            restify::Field::new(Post::featured)
                .can_store(app::models::is_admin)
                .can_update(app::models::is_admin),
        ]
    }

    async fn creating(
        create: laravel::model::CreateBuilder<Post>,
        _input: &app::models::NewPost,
        request: &Request,
    ) -> laravel::Result<laravel::model::CreateBuilder<Post>> {
        let user: app::models::User = request.user().await?.or_abort(401)?;

        Ok(create.set(Post::user_id, user.id))
    }

    async fn authorize(_action: restify::Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

fn open_bulk() -> Application {
    app::testing::configure_with(app::restify().repository::<OpenBulk>()).create()
}

#[laravel::test(app = open_bulk)]
async fn bulk_writes_ask_the_fields_write_gates(app: Application) -> laravel::Result<()> {
    let abigail = common::user("Abigail").await?;

    // `featured` is dropped from each item, as a single create drops it for someone not an admin.
    app.post("/api/restify/open-bulk/bulk")
        .acting_as(&abigail)
        .json(json!([{ "title": "Mine", "featured": true }]))
        .await
        .assert_ok();
    let post: Post = Post::query()
        .filter(Post::title.eq("Mine"))
        .first()
        .await?
        .expect("the post");
    assert!(!post.featured);

    app.post("/api/restify/open-bulk/bulk/update")
        .acting_as(&abigail)
        .json(json!([{ "id": post.id, "title": "Still mine", "featured": true }]))
        .await
        .assert_ok();
    let post = Post::find_or_fail(post.id).await?;
    assert_eq!(post.title, "Still mine");
    assert!(!post.featured);

    Ok(())
}
