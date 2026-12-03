//! Register, login and logout, as Restify for PHP's `Route::restifyAuth()` serves them
//! (`src/Http/Controllers/Auth/{Register,Login,Logout}Controller.php`).
//!
//! The endpoints in `endpoints/auth.rs` only call these functions.

use std::marker::PhantomData;

use laravel::auth::Authenticatable;
use laravel::db;
use laravel::hash;
use laravel::model::Model;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::{Value, json};

use super::{AccessToken, Sanctum};
use crate::config::RestifyConfig;
use crate::definition::{FieldSet, definition};
use crate::field::View;
use crate::repository::Repository;
use crate::{related, resource};

/// The name PHP gives the tokens it creates at login and registration.
const TOKEN_NAME: &str = "login";

/// The columns a registration writes, as PHP's `forceCreate` does, besides the key.
const REGISTERED: [&str; 5] = ["name", "email", "password", "created_at", "updated_at"];

/// What `POST /api/register` accepts: `RestifyRegisterRequest`'s rules. The OpenAPI document
/// shows its schema.
#[laravel::input]
#[derive(crate::Schema)]
pub(crate) struct Registration<U> {
    /// The user's name.
    name: Option<String>,
    // PHP lowercases the email before the rules run (`prepareForValidation`).
    /// The user's email, which no other user may have. It is stored in lower case.
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    /// At least 6 characters, sent twice: also as `password_confirmation`.
    #[validate(required, confirmed, min_length(6))]
    password: String,
    #[serde(skip)]
    user: PhantomData<fn() -> U>,
}

impl<U: Model> ValidatesRequest for Registration<U> {
    async fn authorize(_request: &Request) -> laravel::Result<bool> {
        Ok(true)
    }

    /// The email must be new in the user model's table.
    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("email", [Rule::unique_in::<String>(U::META.table, "email")]))
    }
}

/// What `POST /api/login` accepts: `LoginController`'s rules. The OpenAPI document shows its
/// schema.
#[laravel::input]
#[validate(anyone)]
#[derive(crate::Schema)]
pub(crate) struct Credentials {
    /// The user's email.
    #[validate(required, email)]
    email: String,
    /// The user's password.
    #[validate(required)]
    password: String,
}

/// Creates a user from the request and answers with it and a new token.
///
/// As in PHP, which answers with the model it filled and not the row read back, a column the
/// registration didn't write is `null` in the answer, even when the database gave it a default.
/// The field's [`Field::default`](crate::Field::default) still applies, as PHP's
/// `serializeToValue` shows `value ?? default`: a `role` field with `.default("member")` shows
/// `"member"`.
pub(crate) async fn register<R: Repository>(request: &Request) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    let input: Registration<R::Model> = request.validate().await?;
    let now = laravel::now().timestamp();
    let key = R::Model::META.key.name();
    let email = input.email.clone();

    // PHP's `forceCreate` writes these three columns and the timestamps, whatever the model's
    // other columns are, so the row is written by name.
    let id: i64 = db::table(R::Model::META.table)
        .insert_get_id(
            db::values! {
                name: input.name,
                email: input.email,
                password: hash::make(&input.password).await?,
                created_at: now,
                updated_at: now,
            },
            key,
        )
        .await?;
    let user = crate::model::query::<R::Model>()
        .filter(db::col(key).eq(id))
        .first()
        .await?
        .or_abort(500)?;

    let mut resource = answer::<R>(&user, request).await?;
    let definition = definition::<R>();
    if let Some(attributes) = resource["attributes"].as_object_mut() {
        let unwritten = definition.shown_in(View::Show).filter(|field| {
            field
                .column
                .as_ref()
                .is_some_and(|column| !REGISTERED.contains(&column.name))
        });
        for field in unwritten {
            if let Some(attribute) = attributes.get_mut(field.name) {
                *attribute = field.shown(Value::Null, &user);
            }
        }
    }

    // As PHP does when the user model implements `MustVerifyEmail`.
    if super::verification::send_link(&id.to_string(), &email).await? {
        super::verification::sent_meta(&mut resource["meta"]);
    }

    Ok(resource)
}

/// How many times a minute one email may try to log in from one IP address, as PHP's
/// `restify.login` limiter allows. The route's own throttle allows 30 a minute from one IP
/// address, whatever the email.
pub(crate) const LOGINS_PER_EMAIL_PER_MINUTE: u32 = 6;

/// Checks an email and password, and answers with the user and a new token.
///
/// Each try counts, right or wrong, as in PHP. The seventh try within a minute for the same email
/// from the same IP address answers `429`.
///
/// PHP logs the user in before it answers, so the answer shows the fields the user may see. The
/// framework has no public way to set the user of a request that no guard authenticated, so here
/// the answer shows what a guest may see.
pub(crate) async fn login<R: Repository>(request: &Request) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    let credentials: Credentials = request.validate().await?;
    let key = format!("restify.login|{}|{}", credentials.email.to_lowercase(), request.ip());
    rate_limit::attempt(&key, Limit::per_minute(LOGINS_PER_EMAIL_PER_MINUTE)).await??;

    let user = find_by_email::<R::Model>(&credentials.email)
        .await?
        .map(|(user, _)| user);
    let password = user.as_ref().and_then(Authenticatable::auth_password);
    let valid = match password {
        Some(password) => hash::check(&credentials.password, password).await,
        None => {
            // Hashing with the configured rounds takes as long as checking, so the time of the
            // answer doesn't tell which emails have an account. It is what the framework's own
            // `hash::check_login` does, which `laravel-rust` 0.1 doesn't make public.
            let _ = hash::make(&credentials.password).await;
            false
        }
    };
    let Some(user) = user.filter(|_| valid) else {
        return Err(crate::error::invalid_credentials());
    };

    answer::<R>(&user, request).await
}

/// Deletes the token the request was authenticated with, and answers `200`. Restify for PHP
/// deletes the token too, then answers `500`: its controller calls `Auth::logout()`, which
/// Sanctum's guard doesn't have. That is a PHP bug, so it isn't copied.
pub(crate) async fn logout() -> laravel::Result<Value> {
    if let Some(token) = AccessToken::current() {
        token.delete().await?;
    }

    Ok(json!({ "message": "Successfully logged out." }))
}

/// `FindsUserByEmail`: the user with exactly this email, or else the one with it in lower case,
/// with the email as the user has it.
///
/// The email is read back from the row: on MySQL and MariaDB, whose usual collations ignore case,
/// `ADA@example.com` finds the user whose email is `ada@example.com`, and the reset link goes to
/// the address the user has, as in PHP.
pub(crate) async fn find_by_email<U: Model>(email: &str) -> laravel::Result<Option<(U, String)>> {
    for email in [email.to_owned(), email.to_lowercase()] {
        let user = crate::model::query::<U>()
            .filter(db::col("email").eq(email.clone()))
            .first()
            .await?;
        if let Some(user) = user {
            let table = db::table(U::META.table);
            let table = match U::META.connection {
                Some(name) => table.connection(name),
                None => table,
            };
            let stored = table
                .filter(db::col("email").eq(email.clone()))
                .value::<String>("email")
                .await?
                .unwrap_or(email);
            return Ok(Some((user, stored)));
        }
    }

    Ok(None)
}

/// The answer to a login or a registration: the user as its repository shows it, without a
/// `data` wrapper, with the token and its lifetime in seconds added to its `meta`.
async fn answer<R: Repository>(user: &R::Model, request: &Request) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    let ttl = RestifyConfig::read(|config| config.token_ttl).filter(|ttl| !ttl.is_zero());
    let expires_at = match ttl {
        Some(ttl) => Some(laravel::now().timestamp().checked_add(*ttl)?),
        None => None,
    };
    let sanctum = laravel::resolve::<Sanctum<R::Model>>().await?;
    let token = sanctum.create_token(user, TOKEN_NAME, &["*"], expires_at).await?;

    let mut resource = show::<R>(user, request).await?;

    // Added to whatever `meta` the resource already has, as PHP's `indexMeta` does.
    resource["meta"]["token"] = json!(token);
    resource["meta"]["expires_in"] = json!(ttl.map(|ttl| ttl.as_secs()));

    Ok(resource)
}

/// The user as its repository shows it, without a `data` wrapper, as Restify for PHP's
/// `rest($user)` answers.
pub(crate) async fn show<R: Repository>(user: &R::Model, request: &Request) -> laravel::Result<Value> {
    let definition = definition::<R>();
    let fields = FieldSet::resolve(&definition, request, View::Show).await?;

    resource::render::<R>(user, &fields, &related::Plan::none(), request).await
}
