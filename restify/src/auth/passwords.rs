//! Forgot password and reset password, as Restify for PHP's `Route::restifyAuth()` serves them
//! (`src/Http/Controllers/Auth/{ForgotPassword,ResetPassword}Controller.php`).
//!
//! The tokens live where Laravel for PHP keeps them, in the `password_reset_tokens` table, hashed
//! with bcrypt as its `DatabaseTokenRepository` hashes them. So a link that PHP emailed before an
//! application moved to Rust still works afterwards, and the other way round. The framework's own
//! `Passwords` keeps its tokens in the cache instead, so it can't read PHP's.
//!
//! The endpoints in `endpoints/auth.rs` only call these functions.

use std::future::Future;
use std::time::{Duration, Instant};

use laravel::auth::{Authenticatable, ResetPasswordEmail};
use laravel::db;
use laravel::hash::{self, PasswordHash};
use laravel::mail;
use laravel::model::Model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{Field, Rule, RuleError, Rules, ValidatesRequest, ValidationRule};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::Sanctum;
use super::accounts::find_by_email;
use crate::config::RestifyConfig;

/// Laravel's table of reset tokens: one row per email, with the token's bcrypt hash.
const TABLE: &str = "password_reset_tokens";

/// How long a reset link works: Laravel's `auth.passwords.users.expire`, 60 minutes.
const LIFETIME: i64 = 60 * 60;

/// How long after a link is sent that asking for another one sends nothing: Laravel's
/// `auth.passwords.users.throttle`, 60 seconds.
const RESEND_AFTER: i64 = 60;

/// The length of the random `remember_token` a reset writes, as PHP's controller does.
const REMEMBER_TOKEN_LENGTH: usize = 60;

/// What `POST /api/forgotPassword` answers, whether or not the email has an account.
const LINK_SENT: &str = "Reset password link sent to your email.";

/// What `POST /api/resetPassword` answers when the password changed.
const PASSWORD_RESET: &str = "Your password has been successfully reset.";

/// The default link, after the frontend's URL: `config/restify.php`'s `password_reset_url`.
const DEFAULT_RESET_PATH: &str = "/password/reset?token={token}&email={email}";

/// What `POST /api/forgotPassword` accepts: `ForgotPasswordController`'s rules. The OpenAPI
/// document shows its schema.
#[laravel::input]
#[derive(crate::Schema)]
pub(crate) struct ForgotPassword {
    /// The email of the user who forgot the password.
    #[validate(required, email)]
    email: String,
    /// A link of the client's own, with `{token}` and `{email}` in it. Only to a host the
    /// application trusts (`AllowedResetUrlHost`).
    #[validate(max_length(2048))]
    url: Option<String>,
}

impl ValidatesRequest for ForgotPassword {
    async fn authorize(_request: &Request) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("url", [Rule::custom(AllowedResetHost::from_config())]))
    }
}

/// What `POST /api/resetPassword` accepts: `ResetPasswordController`'s rules. PHP sets no
/// minimum length for the new password, so neither does this.
#[laravel::input]
#[validate(anyone)]
#[derive(crate::Schema)]
pub(crate) struct ResetPassword {
    /// The user's email, as in the reset link.
    #[validate(required, email)]
    email: String,
    /// The token of the reset link.
    #[validate(required)]
    token: String,
    /// The new password, sent twice: also as `password_confirmation`.
    #[validate(required, confirmed)]
    password: String,
}

/// Emails a reset link to the user with this email, and answers the same whether or not there is
/// one, so the answer doesn't tell who has an account.
///
/// Nothing is sent when a link went to the user less than a minute ago. A new link replaces the
/// user's previous one. If the email can't be queued, the error is reported and the answer is the
/// same, as in PHP.
pub(crate) async fn forgot<R: crate::Repository>(request: &Request) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    let input: ForgotPassword = request.validate().await?;

    timebox(async {
        if let Some((_, email)) = find_by_email::<R::Model>(&input.email).await?
            && let Err(error) = send_link(&email, input.url.as_deref()).await
        {
            laravel::report(error);
        }

        Ok(json!({ "message": LINK_SENT }))
    })
    .await
}

/// Sets a new password for the user with this email, when the token is the one their last link
/// held and is younger than an hour.
///
/// The token is deleted, so a link works once. Every Sanctum token the user has is deleted too,
/// unless [`RestifyConfig::revoke_tokens_on_reset`] is `false`, and the user's `remember_token`
/// changes, so they are logged out everywhere.
pub(crate) async fn reset<R: crate::Repository>(request: &Request) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    let input: ResetPassword = request.validate().await?;

    timebox(async {
        let found = find_by_email::<R::Model>(&input.email).await?;
        let Some((user, email)) = found else {
            return Err(crate::error::invalid_reset_token());
        };
        if !token_matches(&email, &input.token).await? {
            return Err(crate::error::invalid_reset_token());
        }

        let password = hash::make(&input.password).await?;
        let key = R::Model::META.key.name();
        // Restify's auth endpoints need an integer key, as Sanctum's `tokenable_id` does. Sending it
        // as a number matters on PostgreSQL, which won't compare a `bigint` column with text.
        let id: i64 = crate::model::key(&user)
            .parse()
            .map_err(|_| laravel::Error::msg("Password reset needs a user model with an integer key."))?;
        let now = laravel::now().timestamp();
        let revoke = RestifyConfig::read(|config| config.revoke_tokens_on_reset);

        db::transaction(async |_| {
            db::table(R::Model::META.table)
                .filter(db::col(key).eq(id))
                // As PHP's `$user->save()`, which also sets `updated_at`.
                .update(db::values! {
                    password: password,
                    remember_token: laravel::str::random(REMEMBER_TOKEN_LENGTH),
                    updated_at: now,
                })
                .await?;
            db::table(TABLE)
                .filter(db::col("email").eq(email.clone()))
                .delete()
                .await?;
            if revoke {
                laravel::resolve::<Sanctum<R::Model>>()
                    .await?
                    .delete_tokens_of(&user)
                    .await?;
            }

            Ok(())
        })
        .await?;

        Ok(json!({ "message": PASSWORD_RESET }))
    })
    .await
}

/// A reset token's row: the token's hash and when it was made.
#[derive(db::FromRow)]
struct TokenRow {
    token: PasswordHash,
    created_at: Option<Timestamp>,
}

/// The row of the reset token sent to `email`, if there is one.
async fn token_of(email: &str) -> laravel::Result<Option<TokenRow>> {
    db::table(TABLE)
        .select(["token", "created_at"])
        .filter(db::col("email").eq(email.to_owned()))
        .first()
        .await
}

/// Whether `token` is the token sent to `email` and is younger than an hour, as Laravel's
/// `DatabaseTokenRepository::exists` checks. `hash::check` compares in constant time.
async fn token_matches(email: &str, token: &str) -> laravel::Result<bool> {
    let Some(row) = token_of(email).await? else {
        return Ok(false);
    };
    let fresh = row.created_at.is_some_and(|created| age(created) < LIFETIME);

    Ok(fresh && hash::check(token, &row.token).await)
}

/// Makes a new token for `email`, stores its hash, and queues the email with the link. `url` is
/// the client's own link, already checked by [`AllowedResetHost`].
async fn send_link(email: &str, url: Option<&str>) -> laravel::Result<()> {
    if let Some(row) = token_of(email).await?
        && row.created_at.is_some_and(|created| age(created) < RESEND_AFTER)
    {
        return Ok(());
    }

    // Like Laravel's `createNewToken`: 64 hexadecimal characters.
    let token = hex::encode(Sha256::digest(laravel::str::random(40)));

    db::table(TABLE)
        .filter(db::col("email").eq(email.to_owned()))
        .delete()
        .await?;
    db::table(TABLE)
        .insert(db::values! {
            email: email,
            token: hash::make(&token).await?,
            created_at: laravel::now().timestamp(),
        })
        .await?;

    let template = match url {
        Some(url) => url.to_owned(),
        None => reset_url(),
    };
    let url = template
        .replace("{token}", &raw_url_encode(&token))
        .replace("{email}", &raw_url_encode(email));

    mail::to(email).queue(ResetPasswordEmail { url, token }).await
}

/// The link the email holds when the client sends none: [`RestifyConfig::password_reset_url`], or
/// PHP's default after the frontend's URL.
fn reset_url() -> String {
    RestifyConfig::read(|config| {
        config.password_reset_url.clone().unwrap_or_else(|| {
            format!(
                "{}{DEFAULT_RESET_PATH}",
                config.frontend_app_url.as_deref().unwrap_or_default()
            )
        })
    })
}

/// How many seconds ago `created` was.
fn age(created: Timestamp) -> i64 {
    laravel::now().timestamp().as_second() - created.as_second()
}

/// Runs `work`, then waits until [`RestifyConfig::password_reset_timebox`] has passed since it
/// started, whatever it returned, as PHP's `Timebox` does. A known and an unknown email then take
/// the same time to answer.
async fn timebox<T>(work: impl Future<Output = laravel::Result<T>>) -> laravel::Result<T> {
    let started = Instant::now();
    let shortest = Duration::from_micros(RestifyConfig::read(|config| config.password_reset_timebox));

    let result = work.await;

    if let Some(remaining) = shortest.checked_sub(started.elapsed()) {
        laravel::task::sleep(remaining).await;
    }

    result
}

/// Encodes every byte but letters, digits and `-_.~`, as PHP's `rawurlencode` does.
fn raw_url_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }

    encoded
}

/// The rule that keeps a client's `url` on a host the application trusts, as Restify for PHP's
/// `AllowedResetUrlHost` does: the host of the reset link, or of the frontend's URL (`APP_URL`
/// when there is none). Without it, anyone could have a user's reset token emailed to a link of
/// their own.
struct AllowedResetHost {
    /// The trusted origins, such as `https://app.example.com`.
    origins: Vec<String>,
}

impl AllowedResetHost {
    fn from_config() -> Self {
        let frontend = RestifyConfig::read(|config| config.frontend_app_url.clone())
            .unwrap_or_else(|| laravel::config().app.url.clone());
        let mut origins: Vec<String> = [reset_url(), frontend].iter().filter_map(|url| origin(url)).collect();
        origins.dedup();

        Self { origins }
    }
}

impl ValidationRule for AllowedResetHost {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let allowed = field
            .value
            .and_then(|value| value.as_str())
            .filter(|url| rest_is_safe(url))
            .and_then(origin)
            .is_some_and(|origin| {
                self.origins
                    .iter()
                    .any(|allowed| bool::from(allowed.as_bytes().ct_eq(origin.as_bytes())))
            });

        if allowed {
            Ok(())
        } else {
            Err(field.reject("The :attribute host is not allowed."))
        }
    }
}

/// The `scheme://host[:port]` of an `http` or `https` URL, lowercased and without a default port,
/// or `None` for anything else. A URL with a user name, a backslash, white space or a control
/// character has none: browsers read those parts differently from parsers, which is how
/// `https://evil.com\@good.com` can pass for `good.com`.
fn origin(url: &str) -> Option<String> {
    if url
        .chars()
        .any(|char| char == '\\' || char.is_whitespace() || char.is_control())
    {
        return None;
    }

    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => "80",
        "https" => "443",
        _ => return None,
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => (host, Some(port)),
        _ => (authority, None),
    };
    if host.is_empty() {
        return None;
    }

    let host = host.to_ascii_lowercase();
    Some(match port {
        Some(port) if !port.is_empty() && port != default_port => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    })
}

/// Whether the path, query and fragment of a client's URL hold only characters that can't end the
/// link in the email's Markdown or HTML, once the `{token}` and `{email}` placeholders are out.
fn rest_is_safe(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let rest = &rest[rest.find(['/', '?', '#']).unwrap_or(rest.len())..];

    rest.replace("{token}", "")
        .replace("{email}", "")
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-._~!$&*+,;=:@/?#%".contains(&byte))
}
