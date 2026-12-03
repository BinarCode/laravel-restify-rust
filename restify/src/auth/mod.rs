//! Authentication that existing Restify for PHP applications already use, so their clients keep
//! their tokens and their emailed links after the move to Rust: the Sanctum guard, and the
//! endpoints of PHP's `Route::restifyAuth()`: register, login and logout (`accounts.rs`), forgot
//! and reset password (`passwords.rs`), and email verification (`verification.rs`).
//!
//! Behind the `sanctum` Cargo feature. The guides are `docs/sanctum.md` and
//! `docs/authentication.md`.

pub(crate) mod accounts;
pub(crate) mod passwords;
mod sanctum;
pub(crate) mod verification;

use laravel::auth::Authenticatable;

pub use sanctum::{AccessToken, Sanctum, SanctumConfig};

use crate::provider::Restify;
use crate::repository::Repository;
use crate::schema::Schema;

impl Restify {
    /// Serves `POST /api/register`, `POST /api/login` and `POST /api/logout`, as PHP's
    /// `Route::restifyAuth()` does. Off until you call it.
    ///
    /// `R` is the repository of your user model. The login and register answers show the user
    /// through its fields, with a new Sanctum token in `meta.token`. Add the [`Sanctum`] guard as
    /// a provider too: logout is behind it, and it creates the tokens.
    ///
    /// ```ignore
    /// providers.add(Sanctum::<User>::new());
    /// providers.add(Restify::new().auth::<UserRepository>().repository::<UserRepository>());
    /// ```
    ///
    /// These routes sit directly under `/api`, outside Restify's prefix and middleware, so a guest
    /// can register and log in.
    #[must_use]
    pub fn auth<R: Repository>(mut self) -> Self
    where
        R::Model: Authenticatable,
    {
        self.auth_routes.push(crate::endpoints::auth::routes::<R>);
        self.openapi.auth(
            R::uri_key(),
            accounts::Registration::<R::Model>::schema(),
            accounts::Credentials::schema(),
        );
        self
    }

    /// Serves `POST /api/forgotPassword` and `POST /api/resetPassword`, as PHP's
    /// `Route::restifyAuth()` does. Off until you call it.
    ///
    /// `R` is the repository of your user model. Forgot password emails a reset link with the
    /// framework's mailer; reset password sets the new password and logs the user out everywhere.
    /// The tokens are in Laravel's `password_reset_tokens` table, as in PHP, so links that PHP
    /// emailed keep working. Add the [`Sanctum`] guard as a provider too: a reset deletes the
    /// user's tokens with it.
    ///
    /// ```ignore
    /// providers.add(Restify::new().auth::<UserRepository>().password_reset::<UserRepository>());
    /// ```
    #[must_use]
    pub fn password_reset<R: Repository>(mut self) -> Self
    where
        R::Model: Authenticatable,
    {
        self.auth_routes.push(crate::endpoints::auth::password_routes::<R>);
        self.openapi
            .password_reset(passwords::ForgotPassword::schema(), passwords::ResetPassword::schema());
        self
    }

    /// Serves `POST /api/verify/{id}/{hash}`, and makes `POST /api/register` email the new user
    /// the link to it, as PHP does for a user model that implements `MustVerifyEmail`. Off until
    /// you call it.
    ///
    /// `R` is the repository of your user model, which needs an `email` and an `email_verified_at`
    /// column. The model doesn't have to derive the framework's `MustVerifyEmail`: calling this
    /// method is the opt-in. The link is signed with `APP_KEY`, as PHP signs it, so links that PHP
    /// emailed keep working.
    ///
    /// ```ignore
    /// providers.add(Restify::new().auth::<UserRepository>().email_verification::<UserRepository>());
    /// ```
    #[must_use]
    pub fn email_verification<R: Repository>(mut self) -> Self {
        self.auth_routes.push(crate::endpoints::auth::verification_routes::<R>);
        self.verification_link = Some(crate::endpoints::auth::verification_link::<R>);
        self.openapi.email_verification(R::uri_key());
        self
    }
}
