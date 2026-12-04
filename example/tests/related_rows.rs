//! The rows a request reaches through another repository: those the related repository's
//! `Repository::query` lets it reach, as on that repository's own endpoints.

mod common;

use app::models::{DraftRepository, EditTeam, EditUser, NewTeam, NewUser, Team, User};
use laravel::db::Builder;
use laravel::model::create;
use laravel::testing::prelude::*;
use restify::{Action, Field, Related, Repository};

/// Users, each with their posts shown through `DraftRepository`, whose `query` keeps only the
/// logged-in user's own unpublished posts.
struct Authors;

impl Repository for Authors {
    type Model = User;
    type Store = NewUser;
    type Update = EditUser;

    fn uri_key() -> String {
        "authors".to_owned()
    }

    fn fields() -> Vec<Field<User>> {
        vec![Field::new(User::name)]
    }

    fn related() -> Vec<Related<User>> {
        vec![Related::through::<DraftRepository>(User::posts, |user| &user.posts)]
    }

    async fn authorize(action: Action, _request: &Request, _user: Option<&User>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify | Action::Index | Action::Show => Ok(()),
            _ => Err(laravel::abort(403)),
        }
    }
}

/// Users as the logged-in user sees them: only themselves.
struct Colleagues;

impl Repository for Colleagues {
    type Model = User;
    type Store = NewUser;
    type Update = EditUser;

    fn uri_key() -> String {
        "colleagues".to_owned()
    }

    fn fields() -> Vec<Field<User>> {
        vec![Field::new(User::name)]
    }

    async fn query(query: Builder<User>, request: &Request, _action: Action) -> laravel::Result<Builder<User>> {
        let user: User = request.user().await?.or_abort(401)?;

        Ok(query.filter(User::id.eq(user.id)))
    }

    async fn authorize(action: Action, _request: &Request, _user: Option<&User>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify | Action::Index | Action::Show => Ok(()),
            _ => Err(laravel::abort(403)),
        }
    }
}

/// Teams whose members are attached through `Colleagues`. Anyone may attach.
struct Crews;

impl Repository for Crews {
    type Model = Team;
    type Store = NewTeam;
    type Update = EditTeam;

    fn uri_key() -> String {
        "crews".to_owned()
    }

    fn fields() -> Vec<Field<Team>> {
        vec![Field::new(Team::name)]
    }

    fn related() -> Vec<Related<Team>> {
        vec![Related::many::<Colleagues>(Team::users, |team| &team.users)]
    }

    async fn authorize(action: Action, _request: &Request, _team: Option<&Team>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify | Action::Index | Action::Show | Action::Attach("users") => Ok(()),
            _ => Err(laravel::abort(403)),
        }
    }
}

fn app() -> Application {
    app::testing::configure_with(
        app::restify()
            .repository::<Authors>()
            .repository::<Colleagues>()
            .repository::<Crews>(),
    )
    .create()
}

#[laravel::test(app = app)]
async fn a_relationship_shows_only_the_rows_the_related_repository_reaches(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    common::posts(&taylor).await?;

    // Taylor's posts are unpublished: drafts, which only Taylor reaches.
    app.get(format!("/api/restify/authors/{}?related=posts", taylor.id))
        .acting_as(&taylor)
        .await
        .assert_ok()
        .assert_json_count_at("data.relationships.posts", 3);
    app.get(format!("/api/restify/authors/{}?related=posts", taylor.id))
        .acting_as(&abigail)
        .await
        .assert_ok()
        .assert_json_count_at("data.relationships.posts", 0);
    // In the list too: neither author has a post Abigail reaches.
    app.get("/api/restify/authors?related=posts")
        .acting_as(&abigail)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_count_at("data.0.relationships.posts", 0)
        .assert_json_count_at("data.1.relationships.posts", 0);

    Ok(())
}

#[laravel::test(app = app)]
async fn an_attach_finds_only_the_rows_the_related_repository_reaches(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let crew = create!(Team { name: "Core" }).await?;

    // Abigail isn't among the colleagues Taylor reaches, so she is missing, as an id no user has.
    app.post(format!("/api/restify/crews/{}/attach/users", crew.id))
        .acting_as(&taylor)
        .json(json!({ "users": [abigail.id] }))
        .await
        .assert_not_found()
        .assert_json_path("message", format!("No query results for model [User] {}", abigail.id));
    app.post(format!("/api/restify/crews/{}/attach/users", crew.id))
        .acting_as(&taylor)
        .json(json!({ "users": [taylor.id] }))
        .await
        .assert_created();

    Ok(())
}

/// The join table has a unique index on its two keys, as the framework's guide says to add. A second
/// attach of the same user is a `422` that names it, not the database's error.
#[laravel::test]
async fn attaching_an_attached_model_again_is_refused(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let team = create!(Team { name: "Core" }).await?;
    let attach = format!("/api/restify/teams/{}/attach/users", team.id);

    app.post(&attach)
        .acting_as(&taylor)
        .json(json!({ "users": [taylor.id], "role": "member" }))
        .await
        .assert_created();
    app.post(&attach)
        .acting_as(&taylor)
        .json(json!({ "users": [taylor.id], "role": "owner" }))
        .await
        .assert_unprocessable()
        .assert_json(json!({
            "errors": {
                "users": [format!("User {} is already attached to this Team. Leave it out, or detach it first.", taylor.id)],
            },
        }));
    app.assert_database_has(
        "team_user",
        json!({ "team_id": team.id, "user_id": taylor.id, "role": "member" }),
    )
    .await;

    // One id twice in one request is refused too, before anything is written.
    let other = create!(Team { name: "Docs" }).await?;
    app.post(format!("/api/restify/teams/{}/attach/users", other.id))
        .acting_as(&taylor)
        .json(json!({ "users": [taylor.id, taylor.id], "role": "member" }))
        .await
        .assert_unprocessable()
        .assert_json_path(
            "errors.users.0",
            format!("User {} is sent more than once. Send each id once.", taylor.id),
        );
    app.assert_database_missing("team_user", json!({ "team_id": other.id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_refused_change_is_refused_before_missing_ids_are_named(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;
    let abigail = common::user("Abigail").await?;
    let team = create!(Team { name: "Core" }).await?;

    // A user may add only themselves. Adding Abigail is refused before the missing id is named.
    app.post(format!("/api/restify/teams/{}/attach/users", team.id))
        .acting_as(&taylor)
        .json(json!({ "users": [abigail.id, 999_999], "role": "member" }))
        .await
        .assert_forbidden();

    // With no id found, the answer is PHP's `404`.
    app.post(format!("/api/restify/teams/{}/attach/users", team.id))
        .acting_as(&taylor)
        .json(json!({ "users": [999_999], "role": "member" }))
        .await
        .assert_not_found();

    Ok(())
}
