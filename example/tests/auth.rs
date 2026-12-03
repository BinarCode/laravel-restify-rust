//! The login, register and logout endpoints (`Restify::auth`), and soft deletes, beyond what the
//! oracle's cassettes record.

mod common;

use app::models::User;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use restify::RestifyConfig;
use serde_json::{Value, json};

/// Tokens made at login last 90 minutes.
fn app_with_token_ttl() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.section_mut::<RestifyConfig>().token_ttl = Some(90.minutes().into());
        })
        .create()
}

/// Stops the clock on a whole second, which the database stores exactly.
fn stop_the_clock(app: &Application) {
    app.travel_to("2026-01-15T10:00:00Z".parse::<Timestamp>().expect("a valid time"));
}

async fn login(app: &Application) -> Value {
    app.post("/api/login")
        .header("accept", "application/json")
        .json(json!({ "email": "taylor@example.com", "password": "password" }))
        .await
        .assert_ok()
        .json()
}

#[laravel::test]
async fn a_login_token_has_sanctums_format_and_authenticates(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;

    let token = login(&app).await["meta"]["token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    // `{id}|{40 letters and digits}{crc32b of those 40, in hex}`, as `HasApiTokens::createToken` makes it.
    let (id, secret) = token.split_once('|').expect("an id and a secret");
    assert_eq!(secret.len(), 48);
    assert!(secret[..40].chars().all(|c| c.is_ascii_alphanumeric()));
    assert!(
        secret[40..]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );

    // The row is the one PHP would write, so PHP's Sanctum accepts the token too.
    let row: (String, i64, String, String, String) = db::table("personal_access_tokens")
        .select(["tokenable_type", "tokenable_id", "name", "token", "abilities"])
        .filter(db::col("id").eq(id.parse::<i64>()?))
        .first()
        .await?
        .expect("the token's row");
    assert_eq!(
        row,
        (
            "App\\Models\\User".to_owned(),
            taylor.id,
            "login".to_owned(),
            User::hash_token(secret),
            r#"["*"]"#.to_owned()
        )
    );

    app.get("/api/restify/profile")
        .header("accept", "application/json")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", taylor.id.to_string());

    Ok(())
}

#[laravel::test(app = app_with_token_ttl)]
async fn a_configured_ttl_expires_the_token(app: Application) -> laravel::Result<()> {
    stop_the_clock(&app);
    common::user("Taylor").await?;

    let answer = login(&app).await;
    assert_eq!(answer["meta"]["expires_in"], 5400);

    let id: i64 = answer["meta"]["token"]
        .as_str()
        .unwrap_or_default()
        .split('|')
        .next()
        .unwrap_or_default()
        .parse()?;
    let expires_at: Option<Timestamp> = db::table("personal_access_tokens")
        .select(["expires_at"])
        .filter(db::col("id").eq(id))
        .first()
        .await?
        .expect("the token's row");
    assert_eq!(expires_at, Some(laravel::now().timestamp() + 90.minutes()));

    Ok(())
}

#[laravel::test]
async fn logout_revokes_the_token_and_answers_200(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;
    let token = login(&app).await["meta"]["token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    app.post("/api/logout")
        .header("accept", "application/json")
        .token(&token)
        .await
        .assert_ok()
        .assert_exact_json(json!({ "message": "Successfully logged out." }));

    app.get("/api/restify/profile")
        .header("accept", "application/json")
        .token(&token)
        .await
        .assert_unauthorized();

    Ok(())
}

/// The users of `Restify::auth`, with a field default on `is_admin`, as PHP's
/// `field('is_admin')->default(false)`. The example's own user repository has none.
struct UsersWithDefault;

impl restify::Repository for UsersWithDefault {
    type Model = User;
    type Store = app::models::NewUser;
    type Update = app::models::EditUser;

    fn uri_key() -> String {
        "members".to_owned()
    }

    fn fields() -> Vec<restify::Field<User>> {
        vec![
            restify::Field::new(User::name),
            restify::Field::new(User::is_admin).default(false),
        ]
    }
}

fn app_with_field_default() -> Application {
    app::testing::configure_with(restify::Restify::new().auth::<UsersWithDefault>()).create()
}

/// PHP answers a registration with the model it filled, so a column it didn't write is `null`
/// (the oracle's `auth` recording shows `is_admin: null`). Its `serializeToValue` then shows the
/// field's default instead of `null`: an app whose `role` field has `->default('member')` answers
/// `"member"`.
#[laravel::test(app = app_with_field_default)]
async fn register_shows_the_fields_default_for_a_column_it_did_not_write(app: Application) -> laravel::Result<()> {
    app.post("/api/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Nuno",
            "email": "nuno@example.com",
            "password": "secret-password",
            "password_confirmation": "secret-password",
        }))
        .await
        .assert_ok()
        .assert_json_path("attributes.name", "Nuno")
        .assert_json_path("attributes.is_admin", false);

    Ok(())
}

/// The profile's users. Nobody may rename themselves with a full update.
struct FixedNames;

impl restify::Repository for FixedNames {
    type Model = User;
    type Store = app::models::NewUser;
    type Update = app::models::EditUser;

    fn fields() -> Vec<restify::Field<User>> {
        vec![
            restify::Field::new(User::name).can_update(false),
            restify::Field::new(User::email),
        ]
    }

    async fn authorize(_action: restify::Action, _request: &Request, _user: Option<&User>) -> laravel::Result<()> {
        Ok(())
    }
}

fn app_with_fixed_names() -> Application {
    app::testing::configure_with(
        restify::Restify::new()
            .authenticate(laravel::auth::Authenticate::via::<restify::auth::Sanctum<User>>())
            .profile::<FixedNames>()
            .repository::<FixedNames>(),
    )
    .create()
}

/// `PUT /profile` is a full update, as in PHP, so it asks the fields' `can_update`.
#[laravel::test(app = app_with_fixed_names)]
async fn the_profile_update_asks_the_fields_can_update(app: Application) -> laravel::Result<()> {
    let taylor = common::user("Taylor").await?;

    app.put("/api/restify/profile")
        .acting_as(&taylor)
        .json(json!({ "name": "Renamed", "email": "new@example.com" }))
        .await
        .assert_ok();
    let taylor = User::find_or_fail(taylor.id).await?;
    assert_eq!(taylor.name, "Taylor");
    assert_eq!(taylor.email, "new@example.com");

    Ok(())
}

/// PHP's limits: 6 login tries a minute for one email from one IP address, 30 from one IP address
/// whatever the email, and 6 registrations a minute from one IP address. Each try counts, right
/// or wrong.
#[laravel::test]
async fn login_and_register_are_throttled_as_in_php(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;
    let try_login = |email: &str, ip: [u8; 4]| {
        app.post("/api/login")
            .with_ip(ip)
            .header("accept", "application/json")
            .json(json!({ "email": email, "password": "wrong" }))
    };

    for _ in 0..6 {
        try_login("taylor@example.com", [203, 0, 113, 1])
            .await
            .assert_status(401);
    }
    // The same email in another case is the same email.
    try_login("Taylor@Example.com", [203, 0, 113, 1])
        .await
        .assert_status(429);
    // Another IP address, or another email, has tries left.
    try_login("taylor@example.com", [203, 0, 113, 2])
        .await
        .assert_status(401);
    try_login("abigail@example.com", [203, 0, 113, 1])
        .await
        .assert_status(401);

    // 30 tries from one IP address, whatever the email.
    for index in 0..30 {
        try_login(&format!("guest{index}@example.com"), [203, 0, 113, 3])
            .await
            .assert_status(401);
    }
    try_login("someone@example.com", [203, 0, 113, 3])
        .await
        .assert_status(429);

    let register = |index: u32| {
        app.post("/api/register")
            .with_ip([203, 0, 113, 4])
            .header("accept", "application/json")
            .json(json!({
                "name": "Guest",
                "email": format!("new{index}@example.com"),
                "password": "secret-password",
                "password_confirmation": "secret-password",
            }))
    };
    for index in 0..6 {
        register(index).await.assert_ok();
    }
    register(6).await.assert_status(429);

    // The tries come back over time.
    app.travel(1.minutes());
    try_login("taylor@example.com", [203, 0, 113, 1])
        .await
        .assert_status(401);
    register(7).await.assert_ok();

    Ok(())
}

/// Hashing as slow as in production, so the time a login takes can be measured.
fn app_with_production_hashing() -> Application {
    app::testing::configure()
        .with_config(|config, _| config.hashing.rounds = 12)
        .create()
}

/// Returns how long a failed login for `email` takes.
async fn failed_login(app: &Application, email: &str) -> std::time::Duration {
    let started = std::time::Instant::now();
    app.post("/api/login")
        .header("accept", "application/json")
        .json(json!({ "email": email, "password": "wrong" }))
        .await
        .assert_status(401);

    started.elapsed()
}

#[laravel::test(app = app_with_production_hashing)]
async fn a_login_for_an_unknown_email_takes_as_long_as_a_wrong_password(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    // The first request also pays for what the application does once, so it isn't measured.
    failed_login(&app, "taylor@example.com").await;
    // Other tests run at the same time and can only make a request slower, so the fastest of a
    // few tries, taken in turns, is the time of the work itself.
    let (mut wrong_password, mut unknown_email) = (std::time::Duration::MAX, std::time::Duration::MAX);
    for _ in 0..3 {
        wrong_password = wrong_password.min(failed_login(&app, "taylor@example.com").await);
        unknown_email = unknown_email.min(failed_login(&app, "nobody@example.com").await);
    }

    // Both check a hash of the same cost. Half leaves room for a busy machine; without the
    // check, the unknown email answers in a few milliseconds.
    assert!(
        unknown_email * 2 >= wrong_password,
        "an unknown email answered in {unknown_email:?}, a wrong password in {wrong_password:?}"
    );

    Ok(())
}

/// An input that takes a new password. The framework hashes it into the `PasswordHash` column.
#[laravel::input(fills = User)]
#[validate(authenticated)]
#[derive(restify::Schema)]
#[allow(dead_code, reason = "only its schema is read")]
struct NewPassword {
    #[validate(required, min_length(8))]
    password: laravel::hash::Password,
}

/// A password is a string that clients send and no answer shows.
#[test]
fn a_password_is_a_write_only_string() {
    use restify::Schema;

    assert_eq!(
        NewPassword::schema()["properties"]["password"],
        json!({ "type": "string", "format": "password", "writeOnly": true, "minLength": 8 })
    );
}

#[laravel::test]
async fn an_email_in_another_case_logs_in_and_registers_lowercased(app: Application) -> laravel::Result<()> {
    common::user("Taylor").await?;

    app.post("/api/login")
        .header("accept", "application/json")
        .json(json!({ "email": "Taylor@Example.com", "password": "password" }))
        .await
        .assert_ok();

    app.post("/api/register")
        .header("accept", "application/json")
        .json(json!({
            "name": "Taylor Again",
            "email": "TAYLOR@example.com",
            "password": "secret-password",
            "password_confirmation": "secret-password",
        }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.email.0", "The email has already been taken.");

    Ok(())
}

#[laravel::test]
async fn a_soft_delete_keeps_the_row_and_stamps_it(app: Application) -> laravel::Result<()> {
    stop_the_clock(&app);
    let taylor = common::admin("Taylor").await?;
    let (post, _, _) = common::posts(&taylor).await?;

    app.delete(format!("/api/restify/posts/{}", post.id))
        .header("accept", "application/json")
        .token("taylor-token")
        .await
        .assert_no_content();

    let now = laravel::now().timestamp();
    let row: (Option<Timestamp>, Timestamp) = db::table("posts")
        .select(["deleted_at", "updated_at"])
        .filter(db::col("id").eq(post.id))
        .first()
        .await?
        .expect("the row stays");
    assert_eq!(row, (Some(now), now));

    Ok(())
}
