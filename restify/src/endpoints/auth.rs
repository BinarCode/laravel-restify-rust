//! `POST /api/register`, `/api/login` and `/api/logout`, which `Restify::auth` adds,
//! `/api/forgotPassword` and `/api/resetPassword`, which `Restify::password_reset` adds, and
//! `/api/verify/{id}/{hash}`, which `Restify::email_verification` adds. The behaviour is in
//! `auth/accounts.rs`, `auth/passwords.rs` and `auth/verification.rs`.

use laravel::auth::{Authenticatable, Authenticate};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::Value;

use laravel::time::ToSpan;

use crate::auth::{Sanctum, accounts, passwords, verification};
use crate::repository::Repository;

/// How many times a minute one IP address may register, as PHP's `restify.register` limiter
/// allows.
const REGISTERS_PER_MINUTE: u32 = 6;

/// How many times a minute one IP address may try to log in, whatever the email, as PHP's
/// `restify.login` limiter allows.
const LOGINS_PER_MINUTE: u32 = 30;

/// How many times a minute one IP address may ask for a reset link, reset a password, or open a
/// verification link, as PHP's `restify.forgotPassword`, `restify.resetPassword` and
/// `restify.verify` limiters allow.
const ACCOUNT_LINKS_PER_MINUTE: u32 = 6;

/// Adds the routes. Only logout needs a token, as in PHP, where it alone is behind
/// `auth:sanctum`. Register and login are throttled by IP address with PHP's limits. Login also
/// limits each email, in `accounts::login`, since only the handler reads the body.
pub(crate) fn routes<R: Repository>(route: &mut Router)
where
    R::Model: Authenticatable,
{
    route
        .post("/register", register::<R>)
        .middleware(Throttle::per_minute(REGISTERS_PER_MINUTE).bucket("restify.register"));
    route
        .post("/login", login::<R>)
        .middleware(Throttle::per_minute(LOGINS_PER_MINUTE).bucket("restify.login"));
    route
        .middleware(Authenticate::via::<Sanctum<R::Model>>())
        .group(|route| {
            route.post("/logout", logout);
        });
}

async fn register<R: Repository>(request: Request) -> laravel::Result<Json<Value>>
where
    R::Model: Authenticatable,
{
    Ok(Json(accounts::register::<R>(&request).await?))
}

async fn login<R: Repository>(request: Request) -> laravel::Result<Json<Value>>
where
    R::Model: Authenticatable,
{
    Ok(Json(accounts::login::<R>(&request).await?))
}

async fn logout() -> laravel::Result<Json<Value>> {
    Ok(Json(accounts::logout().await?))
}

/// Adds forgot password and reset password, each throttled by IP address with PHP's limit.
pub(crate) fn password_routes<R: Repository>(route: &mut Router)
where
    R::Model: Authenticatable,
{
    route
        .post("/forgotPassword", forgot_password::<R>)
        .middleware(Throttle::per_minute(ACCOUNT_LINKS_PER_MINUTE).bucket("restify.forgotPassword"));
    route
        .post("/resetPassword", reset_password::<R>)
        .middleware(Throttle::per_minute(ACCOUNT_LINKS_PER_MINUTE).bucket("restify.resetPassword"));
}

/// Adds the verify endpoint, throttled by IP address with PHP's limit. Its link is signed, so it
/// needs no token.
pub(crate) fn verification_routes<R: Repository>(route: &mut Router) {
    route
        .post("/verify/{id}/{hash}", verify::<R>)
        .middleware(Throttle::per_minute(ACCOUNT_LINKS_PER_MINUTE).bucket("restify.verify"));
}

/// The signed link to [`verify`] for the user with this key and email, valid for an hour, as
/// PHP's `VerifyEmail` notification builds it.
pub(crate) fn verification_link<R: Repository>(id: &str, email: &str) -> laravel::Result<String> {
    laravel::url::temporary_signed_route(
        verify::<R>,
        verification::LIFETIME_MINUTES.minutes(),
        [("id", id.to_owned()), ("hash", verification::hash(email))],
    )
}

async fn forgot_password<R: Repository>(request: Request) -> laravel::Result<Json<Value>>
where
    R::Model: Authenticatable,
{
    Ok(Json(passwords::forgot::<R>(&request).await?))
}

async fn reset_password<R: Repository>(request: Request) -> laravel::Result<Json<Value>>
where
    R::Model: Authenticatable,
{
    Ok(Json(passwords::reset::<R>(&request).await?))
}

async fn verify<R: Repository>(request: Request) -> laravel::Result<Response> {
    verification::verify::<R>(&request).await
}
