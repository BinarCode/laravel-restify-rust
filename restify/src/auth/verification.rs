//! Email verification, as Restify for PHP serves it: registering emails a signed link, and
//! `POST /api/verify/{id}/{hash}` (`src/Http/Controllers/Auth/VerifyController.php`) checks it.
//!
//! The link is a temporary signed URL, signed with `APP_KEY` the way Laravel for PHP signs one, and
//! `{hash}` is the SHA-1 of the user's email, as in Laravel. So a link that PHP emailed before an
//! application moved to Rust still works afterwards, as long as `APP_KEY` and the host stay the
//! same. The framework's `EmailVerification` needs a logged-in user and the session; this endpoint
//! needs neither, as in PHP.
//!
//! The user model doesn't have to derive the framework's `MustVerifyEmail`: calling
//! `Restify::email_verification` is the opt-in, and the email is read from the `email` column, as
//! Laravel's default `getEmailForVerification()` reads it. Deriving it would also make the
//! framework ask a session guard for a verification page, which a Restify API doesn't have.
//!
//! The endpoint in `endpoints/auth.rs` only calls these functions.

use laravel::auth::VerificationEmail;
use laravel::db;
use laravel::mail;
use laravel::model::Model;
use laravel::prelude::*;
use serde_json::Value;
use sha1::{Digest, Sha1};
use subtle::ConstantTimeEq;

use crate::config::RestifyConfig;
use crate::repository::Repository;

/// How long a verification link works, in minutes: Laravel's `auth.verification.expire`.
pub(crate) const LIFETIME_MINUTES: i64 = 60;

/// The default page users are sent to, after the frontend's URL: `config/restify.php`'s
/// `user_verify_url`.
const DEFAULT_VERIFY_PATH: &str = "/verify/{id}/{emailHash}";

/// The answer to a link that was changed, never signed, or has expired.
const INVALID_LINK: &str = "Invalid or expired verification link.";

/// The answer to a link for an email the user no longer has.
const INVALID_HASH: &str = "Invalid hash";

/// The answer to a link that verified the email.
const VERIFIED: &str = "Email verified successfully.";

/// The message a registration adds to its answer when it emails a verification link.
const LINK_SENT: &str = "Registration successful. Please check your email to verify your account.";

/// Builds the signed verification link of the user with this key and email. `Restify::email_verification`
/// sets it, and registering uses it.
pub(crate) type SignLink = fn(&str, &str) -> laravel::Result<String>;

/// The link builder of the verify endpoint, or `None` when `Restify::email_verification` wasn't
/// called and registering sends no email. The provider registers it in the container.
#[derive(Clone, Copy)]
pub(crate) struct VerificationLinks(pub(crate) Option<SignLink>);

/// Emails a new user the link that verifies their email, when email verification is on, and says
/// whether it did. `id` is the user's key and `email` the address they registered with.
pub(crate) async fn send_link(id: &str, email: &str) -> laravel::Result<bool> {
    let Some(sign) = laravel::resolve::<VerificationLinks>().await?.0 else {
        return Ok(false);
    };

    mail::to(email)
        .queue(VerificationEmail { url: sign(id, email)? })
        .await?;

    Ok(true)
}

/// What registering adds to its answer's `meta` when it emailed a verification link.
pub(crate) fn sent_meta(meta: &mut Value) {
    meta["email_verification_sent"] = Value::Bool(true);
    meta["message"] = Value::String(LINK_SENT.to_owned());
}

/// The `{hash}` of a verification link: the SHA-1 of the email, in hexadecimal, as Laravel's
/// `sha1($user->getEmailForVerification())`.
pub(crate) fn hash(email: &str) -> String {
    hex::encode(Sha1::digest(email.as_bytes()))
}

/// Checks the link the request opened and marks the user's email as verified.
///
/// In order, as in PHP: a link that was changed, never signed, or has expired fails; a user who
/// no longer exists answers `404`; a link for another email than the user's current one fails.
/// Opening a good link again verifies again and answers the same.
///
/// Each answer is a redirect to [`RestifyConfig::user_verify_url`] with `success` and `message`
/// in the query. When that URL is empty, the failures answer `403` with the message, and success
/// answers the user, shown through `R`, with the message in its `meta`.
pub(crate) async fn verify<R: Repository>(request: &Request) -> laravel::Result<Response> {
    let id = request.route("id").unwrap_or_default().to_owned();
    let hash = request.route("hash").unwrap_or_default().to_owned();
    let frontend = frontend_url(&id, &hash);

    if request.validate_signature(&[]).is_err() {
        return failure(frontend, INVALID_LINK);
    }

    // Found through the model, so its scopes apply, as with PHP's `findOrFail`.
    let key = id.parse::<i64>().ok();
    let user = match key {
        Some(key) => find::<R::Model>(key).await?,
        None => None,
    };
    let (Some(key), Some(_)) = (key, user) else {
        return Err(crate::error::not_found(format!(
            "No query results for model [{}] {id}",
            R::Model::META.name
        )));
    };

    let expected = self::hash(&email_of::<R::Model>(key).await?);
    if !bool::from(hash.as_bytes().ct_eq(expected.as_bytes())) {
        return failure(frontend, INVALID_HASH);
    }

    // As Laravel's `markEmailAsVerified`, which writes the column again when it is already set.
    let now = laravel::now().timestamp();
    db::table(R::Model::META.table)
        .filter(db::col(R::Model::META.key.name()).eq(key))
        .update(db::values! { email_verified_at: now, updated_at: now })
        .await?;

    if let Some(url) = frontend {
        return Ok(Redirect::to(with_outcome(&url, true, VERIFIED)).into_response());
    }

    let user = find::<R::Model>(key).await?.or_abort(404)?;
    let mut resource = super::accounts::show::<R>(&user, request).await?;
    resource["meta"]["message"] = Value::String(VERIFIED.to_owned());

    Ok(Json(resource).into_response())
}

/// The email of the user with this key, from the `email` column.
async fn email_of<U: Model>(key: i64) -> laravel::Result<String> {
    let row: Option<(String,)> = db::table(U::META.table)
        .select(["email"])
        .filter(db::col(U::META.key.name()).eq(key))
        .first()
        .await?;

    Ok(row.map(|(email,)| email).unwrap_or_default())
}

/// The user with this key, or `None` when there is none.
async fn find<U: Model>(key: i64) -> laravel::Result<Option<U>> {
    crate::model::query::<U>()
        .filter(db::col(U::META.key.name()).eq(key))
        .first()
        .await
}

/// The page to send the user to, with `{id}` and `{emailHash}` filled in, or `None` when
/// [`RestifyConfig::user_verify_url`] is empty and the endpoint answers JSON.
fn frontend_url(id: &str, hash: &str) -> Option<String> {
    let template = RestifyConfig::read(|config| {
        config.user_verify_url.clone().unwrap_or_else(|| {
            format!(
                "{}{DEFAULT_VERIFY_PATH}",
                config.frontend_app_url.as_deref().unwrap_or_default()
            )
        })
    });

    (!template.is_empty()).then(|| template.replace("{id}", id).replace("{emailHash}", hash))
}

/// A failed verification: a redirect that says so, or a `403` with the message.
fn failure(frontend: Option<String>, message: &str) -> laravel::Result<Response> {
    match frontend {
        Some(url) => Ok(Redirect::to(with_outcome(&url, false, message)).into_response()),
        None => Err(laravel::abort_with(403, message)),
    }
}

/// The page's URL with `?success=..&message=..` added, the message encoded as PHP's `urlencode`
/// encodes it.
fn with_outcome(url: &str, success: bool, message: &str) -> String {
    let message: String = url::form_urlencoded::byte_serialize(message.as_bytes()).collect();

    format!("{url}?success={success}&message={message}")
}
