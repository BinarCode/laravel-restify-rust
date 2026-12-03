//! `restify::auth::Sanctum`: the tokens that PHP's Sanctum created still authenticate, and every way Sanctum refuses
//! a token refuses it here too.
//!
//! Each test loads the oracle's seed (`oracle/seeds/blog.json`), whose tokens real PHP Sanctum created, then
//! calls `GET /api/sanctum/me`, a route of this file's own behind `Authenticate::via::<Sanctum<User>>()`. The
//! example app's own guard is not involved.

use app::models::User;
use laravel::auth::Authenticate;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::routing::Router;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use restify::auth::{AccessToken, Sanctum, SanctumConfig};
use serde_json::{Value, json};

/// The time the oracle's recordings were made at: Bob's second token expired on 2026-01-10.
const NOW: &str = "2026-01-15T10:00:00Z";

fn app() -> Application {
    with_guard(Sanctum::<User>::new()).create()
}

/// Tokens expire 60 minutes after they were created.
fn app_with_expiration() -> Application {
    with_guard(Sanctum::<User>::new())
        .with_config(|config, _| {
            config.section_mut::<SanctumConfig>().expiration = Some(60.minutes().into());
        })
        .create()
}

/// The guard does not write `last_used_at`.
fn app_without_last_used_at() -> Application {
    with_guard(Sanctum::<User>::new())
        .with_config(|config, _| config.section_mut::<SanctumConfig>().last_used_at = false)
        .create()
}

/// The guard remembers an accepted token and its user for 30 seconds.
fn app_with_cache() -> Application {
    with_guard(Sanctum::<User>::new())
        .with_config(|config, _| config.section_mut::<SanctumConfig>().cache = Some(30.seconds().into()))
        .create()
}

/// A PHP app whose morph map names users `account`.
fn app_with_account_alias() -> Application {
    with_guard(Sanctum::<User>::new().tokenable_types(["account"])).create()
}

fn with_guard(guard: Sanctum<User>) -> ApplicationBuilder {
    app::testing::configure()
        .with_providers(|providers| {
            providers.add(guard);
        })
        .with_routing(|routing, _| {
            routing.api(routes);
        })
}

fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<Sanctum<User>>()).group(|route| {
        route.get("/sanctum/me", me);
        route.delete("/sanctum/token", revoke);
    });
}

/// Who the token authenticated, and what the token may do.
async fn me(Authenticated(user): Authenticated<User>) -> Json<Value> {
    let token = AccessToken::current();
    let can_write = token.as_ref().is_some_and(|token| token.can("posts:write"));

    Json(json!({ "id": user.id, "token": token, "can_write": can_write }))
}

/// Deletes the request's token, as a logout does.
async fn revoke() -> laravel::Result<StatusCode> {
    if let Some(token) = AccessToken::current() {
        token.delete().await?;
    }

    Ok(StatusCode::NO_CONTENT)
}

/// Deletes a token's row behind the guard's back, as another process or the PHP application would.
async fn delete_token(id: i64) -> laravel::Result<()> {
    db::table("personal_access_tokens")
        .filter(db::col("id").eq(id))
        .delete()
        .await?;

    Ok(())
}

async fn last_used_at(id: i64) -> laravel::Result<Option<Timestamp>> {
    db::table("personal_access_tokens")
        .filter(db::col("id").eq(id))
        .value("last_used_at")
        .await
}

/// Loads the seed and stops the clock where the recordings stopped it.
async fn seed(app: &Application) -> laravel::Result<()> {
    let path = format!("{}/../oracle/seeds/blog.json", env!("CARGO_MANIFEST_DIR"));
    restify::testing::seed(&std::fs::read_to_string(path)?).await?;

    app.travel_to(NOW.parse::<Timestamp>().expect("a valid time"));

    Ok(())
}

async fn me_with(app: &Application, token: &str) -> TestResponse {
    app.get("/api/sanctum/me")
        .header("accept", "application/json")
        .token(token)
        .await
}

/// Stores a token as Sanctum's `createToken` does: the SHA-256 of the secret, the abilities as JSON. Returns the
/// token a client sends, `{id}|{secret}`.
async fn store_token(
    tokenable_type: &str,
    user_id: i64,
    secret: &str,
    abilities: &str,
    expires_at: Option<Timestamp>,
) -> laravel::Result<String> {
    let now = laravel::now().timestamp();
    let id: i64 = db::table("personal_access_tokens")
        .insert_get_id(
            db::values! {
                tokenable_type: tokenable_type,
                tokenable_id: user_id,
                name: "test",
                token: User::hash_token(secret),
                abilities: abilities,
                expires_at: expires_at,
                created_at: now,
                updated_at: now,
            },
            "id",
        )
        .await?;

    Ok(format!("{id}|{secret}"))
}

#[laravel::test(app = app)]
async fn tokens_that_php_created_authenticate_as_their_users(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    for (token, user) in [("1|ada-token", 1), ("2|bob-token", 2), ("4|cleo-token", 3)] {
        me_with(&app, token).await.assert_ok().assert_json_path("id", user);
    }

    Ok(())
}

#[laravel::test(app = app)]
async fn a_token_without_its_id_is_found_by_its_hash(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    me_with(&app, "ada-token").await.assert_ok().assert_json_path("id", 1);

    Ok(())
}

#[laravel::test(app = app)]
async fn the_scheme_is_matched_in_any_case(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    app.get("/api/sanctum/me")
        .header("accept", "application/json")
        .header("authorization", "bearer 1|ada-token")
        .await
        .assert_ok()
        .assert_json_path("id", 1);

    Ok(())
}

#[laravel::test(app = app)]
async fn unknown_tokens_are_refused(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    // An id with no row, a hash with no row, and a real id with another token's secret.
    for token in ["9|nope", "nope", "2|ada-token"] {
        me_with(&app, token)
            .await
            .assert_unauthorized()
            .assert_json(json!({ "message": "Unauthenticated." }));
    }

    Ok(())
}

#[laravel::test(app = app)]
async fn a_request_without_a_bearer_token_is_refused(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    app.get("/api/sanctum/me")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/api/sanctum/me")
        .header("accept", "application/json")
        .header("authorization", "Basic YWRhQGV4YW1wbGUuY29tOnBhc3N3b3Jk")
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app)]
async fn malformed_tokens_are_refused(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    let malformed = [
        "|",
        "abc|",
        "|abc",
        "1|",
        "x1|ada-token",
        "1a|ada-token",
        "-1|ada-token",
        "+1|ada-token",
        "99999999999999999999|ada-token",
        // Everything after the first `|` is the secret, so this secret is `ada-token|1`.
        "1|ada-token|1",
        // PHP's `empty("0")` is true, so Sanctum refuses "0" as a token or a secret.
        "0",
        "1|0",
    ];

    for token in malformed {
        me_with(&app, token).await.assert_unauthorized();
    }

    Ok(())
}

#[laravel::test(app = app)]
async fn a_secret_may_contain_a_bar(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let token = store_token("user", 2, "left|right", r#"["*"]"#, None).await?;

    me_with(&app, &token).await.assert_ok().assert_json_path("id", 2);

    Ok(())
}

#[laravel::test(app = app)]
async fn a_token_past_its_expires_at_is_refused(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let now = laravel::now().timestamp();
    let later = store_token("user", 1, "later", r#"["*"]"#, Some(now.plus(1.minute()))).await?;
    let earlier = store_token("user", 1, "earlier", r#"["*"]"#, Some(now.minus(1.second()))).await?;

    // Bob's seeded token expired on 2026-01-10.
    me_with(&app, "3|bob-expired-token").await.assert_unauthorized();
    me_with(&app, &earlier).await.assert_unauthorized();
    me_with(&app, &later).await.assert_ok();

    app.travel(2.minutes());

    me_with(&app, &later).await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app_with_expiration)]
async fn the_configured_expiration_counts_from_created_at(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let fresh = store_token("user", 1, "fresh", r#"["*"]"#, None).await?;

    // The seeded tokens were created two weeks before `NOW`.
    me_with(&app, "1|ada-token").await.assert_unauthorized();
    me_with(&app, &fresh).await.assert_ok();

    app.travel(59.minutes());
    me_with(&app, &fresh).await.assert_ok();

    // Sanctum keeps a token while `created_at` is after now minus the expiration, so at 60 minutes it is gone.
    app.travel(1.minute());
    me_with(&app, &fresh).await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app)]
async fn the_tokenable_type_must_name_the_user_model(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let class_name = store_token("App\\Models\\User", 1, "class-name", r#"["*"]"#, None).await?;
    let a_post = store_token("post", 1, "a-post", r#"["*"]"#, None).await?;
    let another_class = store_token("App\\Models\\Post", 1, "another-class", r#"["*"]"#, None).await?;

    me_with(&app, &class_name).await.assert_ok().assert_json_path("id", 1);
    me_with(&app, &a_post).await.assert_unauthorized();
    me_with(&app, &another_class).await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app_with_account_alias)]
async fn the_accepted_tokenable_types_can_be_replaced(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let account = store_token("account", 2, "account", r#"["*"]"#, None).await?;

    me_with(&app, &account).await.assert_ok().assert_json_path("id", 2);
    // The seeded tokens say `user`, which this app no longer accepts.
    me_with(&app, "2|bob-token").await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app)]
async fn the_token_of_a_deleted_user_is_refused(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    db::table("users").filter(db::col("id").eq(3)).delete().await?;

    me_with(&app, "4|cleo-token").await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app)]
async fn a_prefixed_token_authenticates_with_its_prefix(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    // `HasApiTokens::generateTokenString`: the prefix, 40 random characters and their crc32b (PHP's
    // `hash('crc32b', ..)` gives `fcca43d2` for these 40), all hashed together.
    let secret = "restify_0123456789abcdefghijABCDEFGHIJ0123456789fcca43d2";
    let token = store_token("user", 3, secret, r#"["*"]"#, None).await?;

    me_with(&app, &token).await.assert_ok().assert_json_path("id", 3);

    // The prefix is part of the secret, so the token without it is someone else's guess.
    let id = token.split_once('|').map(|(id, _)| id).unwrap_or_default();
    me_with(&app, &format!("{id}|{}", &secret["restify_".len()..]))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app)]
async fn an_accepted_token_records_when_it_was_used(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    me_with(&app, "1|ada-token").await.assert_ok();
    me_with(&app, "2|ada-token").await.assert_unauthorized();

    let now = laravel::now().timestamp();
    let ada: (Option<Timestamp>, Timestamp) = db::table("personal_access_tokens")
        .select(["last_used_at", "updated_at"])
        .filter(db::col("id").eq(1))
        .first()
        .await?
        .expect("Ada's token");
    let bob: Option<Timestamp> = db::table("personal_access_tokens")
        .filter(db::col("id").eq(2))
        .value("last_used_at")
        .await?;

    assert_eq!(ada, (Some(now), now));
    assert_eq!(bob, None, "a refused request does not touch the token it named");

    Ok(())
}

#[laravel::test(app = app_without_last_used_at)]
async fn last_used_at_can_be_turned_off(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    me_with(&app, "1|ada-token").await.assert_ok();

    let last_used_at: Option<Timestamp> = db::table("personal_access_tokens")
        .filter(db::col("id").eq(1))
        .value("last_used_at")
        .await?;
    assert_eq!(last_used_at, None);

    Ok(())
}

#[laravel::test(app = app)]
async fn the_handler_reads_the_tokens_abilities(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let reader = store_token("user", 2, "reader", r#"["posts:read"]"#, None).await?;
    let id: i64 = reader
        .split_once('|')
        .and_then(|(id, _)| id.parse().ok())
        .expect("an id");

    me_with(&app, &reader).await.assert_ok().assert_json(json!({
        "id": 2,
        "token": { "id": id, "name": "test", "abilities": ["posts:read"] },
        "can_write": false,
    }));

    // The seeded tokens were created with `*`, which grants every ability.
    me_with(&app, "1|ada-token").await.assert_ok().assert_json(json!({
        "token": { "id": 1, "name": "seed", "abilities": ["*"] },
        "can_write": true,
    }));

    Ok(())
}

#[laravel::test(app = app)]
async fn a_deleted_token_is_refused_at_once(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    me_with(&app, "1|ada-token").await.assert_ok();

    delete_token(1).await?;

    me_with(&app, "1|ada-token").await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app_with_cache)]
async fn a_remembered_token_works_until_the_cache_time_passes(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    me_with(&app, "1|ada-token").await.assert_ok().assert_json_path("id", 1);

    delete_token(1).await?;

    app.travel(29.seconds());
    me_with(&app, "1|ada-token").await.assert_ok().assert_json_path("id", 1);

    app.travel(1.second());
    me_with(&app, "1|ada-token").await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app_with_cache)]
async fn a_remembered_token_still_needs_its_secret(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    me_with(&app, "1|ada-token").await.assert_ok();

    me_with(&app, "1|bob-token").await.assert_unauthorized();
    me_with(&app, "1|ada-token").await.assert_ok().assert_json_path("id", 1);

    Ok(())
}

#[laravel::test(app = app_with_cache)]
async fn deleting_the_current_token_forgets_it_at_once(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    me_with(&app, "1|ada-token").await.assert_ok();

    app.delete("/api/sanctum/token")
        .header("accept", "application/json")
        .token("1|ada-token")
        .await
        .assert_no_content();

    me_with(&app, "1|ada-token").await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app_with_cache)]
async fn a_remembered_token_is_refused_once_it_expires(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let soon = laravel::now().timestamp().checked_add(10.seconds())?;
    let token = store_token("user", 3, "short", r#"["*"]"#, Some(soon)).await?;

    me_with(&app, &token).await.assert_ok();

    app.travel(11.seconds());
    me_with(&app, &token).await.assert_unauthorized();

    Ok(())
}

#[laravel::test(app = app_with_cache)]
async fn a_remembered_token_still_records_when_it_was_used(app: Application) -> laravel::Result<()> {
    seed(&app).await?;

    me_with(&app, "1|ada-token").await.assert_ok();
    assert_eq!(last_used_at(1).await?, Some(laravel::now().timestamp()));

    app.travel(5.seconds());
    me_with(&app, "1|ada-token").await.assert_ok();
    assert_eq!(last_used_at(1).await?, Some(laravel::now().timestamp()));

    Ok(())
}
