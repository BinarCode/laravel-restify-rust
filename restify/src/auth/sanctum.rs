//! A guard that accepts the personal access tokens of Laravel Sanctum, from the same
//! `personal_access_tokens` table, so a PHP application's clients keep their tokens.
//!
//! The reference is Sanctum 4.5's PHP source: `Guard.php` and `PersonalAccessToken.php`.

use std::any::Any;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use laravel::auth::{Authenticatable, RequestGuard};
use laravel::config::{Config, Env, Section};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::model::Model;
use laravel::prelude::*;
use laravel::time::{ExactDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Sanctum's table, as its migration creates it.
const TABLE: &str = "personal_access_tokens";

/// Where the guard keeps the request's token for [`AccessToken::current`].
const CONTEXT_KEY: &str = "restify.sanctum.token";

/// Sanctum's settings, under the names `config/sanctum.php` gives them.
///
/// [`Sanctum`] reads this section from the environment when you add it as a provider. Change it in
/// `src/app.rs` with `config.section_mut::<SanctumConfig>()`.
#[derive(Debug, Clone, Section)]
pub struct SanctumConfig {
    /// How long a token stays valid after it was created, or `None` for no limit. Sanctum's
    /// `expiration`, in minutes. Zero means no limit too, as in Sanctum.
    ///
    /// A token also stops working at its own `expires_at`, whatever this says.
    #[env("SANCTUM_EXPIRATION", minutes)]
    pub expiration: Option<ExactDuration>,

    /// Whether an authenticated request writes the time to the token's `last_used_at`.
    /// Sanctum's `last_used_at`, `true` by default.
    ///
    /// As in PHP, the guard writes only when the time differs from the stored one in the whole
    /// second: Sanctum's `save()` skips an attribute that didn't change at the database's
    /// `Y-m-d H:i:s` precision. So a token writes at most once a second, however many requests
    /// it sends. Turn it off to never write.
    #[section(default = true)]
    pub last_used_at: bool,

    /// How long this process remembers an accepted token and its user, in seconds, instead of
    /// reading both from the database on every request. `None`, the default, and zero read them
    /// every time, as Sanctum does. Sanctum has no such setting.
    ///
    /// While a token is remembered, this process doesn't see what changed in the database: a
    /// token deleted there keeps working, and a change to the user's row doesn't show, for up to
    /// this long. [`AccessToken::delete`], and so Restify's logout, forgets the token at once, in
    /// the process that runs it. A token's `expires_at` and [`expiration`](Self::expiration) are
    /// checked on every request all the same, and `last_used_at` is still written once a second.
    ///
    /// At most 10,000 tokens are remembered. More than that are read from the database.
    #[env("SANCTUM_CACHE", seconds)]
    pub cache: Option<ExactDuration>,

    /// Text put before the secret of each new token, such as `myapp_`, so that secret scanners
    /// recognise a leaked token. Sanctum's `token_prefix`, empty by default.
    ///
    /// Only [`Sanctum::create_token`] reads it. A token PHP made with a prefix is checked like
    /// any other, because the prefix is part of its secret.
    #[env("SANCTUM_TOKEN_PREFIX", default = "")]
    pub token_prefix: String,
}

/// Authenticates a request by its Sanctum personal access token, as `auth:sanctum` does in PHP.
///
/// `U` is your user model. Add the guard once as a provider, which registers it and reads
/// [`SanctumConfig`], then protect routes with it:
///
/// ```ignore
/// use laravel::auth::Authenticate;
/// use restify::Restify;
/// use restify::auth::Sanctum;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(Sanctum::<User>::new());
///     providers.add(Restify::new().authenticate(Authenticate::via::<Sanctum<User>>()));
/// })
/// ```
///
/// A token's `tokenable_type` must name `U`. By default the guard accepts `App\Models\User` (the
/// PHP class, for a model named `User`) and `user` (the model's morph name). Set others with
/// [`tokenable_types`](Self::tokenable_types).
pub struct Sanctum<U> {
    tokenable_types: Vec<String>,
    user: PhantomData<fn() -> U>,
}

impl<U: Model> Sanctum<U> {
    /// A guard for the users of model `U`, accepting the default `tokenable_type` names.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tokenable_types: vec![format!("App\\Models\\{}", U::META.name), U::META.morph.to_owned()],
            user: PhantomData,
        }
    }

    /// Replaces the `tokenable_type` values that mean model `U`.
    ///
    /// PHP stores the class name, such as `App\Models\Admin`, or the alias the application maps
    /// it to with `Relation::morphMap`. List what your table contains:
    /// `Sanctum::<User>::new().tokenable_types(["App\\Models\\Account"])`. The first name is the
    /// one [`create_token`](Self::create_token) stores.
    #[must_use]
    pub fn tokenable_types<I: IntoIterator<Item = S>, S: Into<String>>(mut self, names: I) -> Self {
        self.tokenable_types = names.into_iter().map(Into::into).collect();
        self
    }
}

impl<U: Model> Sanctum<U> {
    /// Creates a personal access token for `user`, as Sanctum's
    /// `$user->createToken($name, $abilities, $expiresAt)` does, and returns the token to give
    /// the client: `{id}|{secret}`.
    ///
    /// The row in `personal_access_tokens` is the one PHP would write, so a PHP application that
    /// shares the database accepts the token too. Its `tokenable_type` is the first name of
    /// [`tokenable_types`](Self::tokenable_types). Only the SHA-256 of the secret is stored, so
    /// nobody can read the token back later.
    ///
    /// ```ignore
    /// let sanctum = laravel::resolve::<Sanctum<User>>().await?;
    /// let token = sanctum.create_token(&user, "cli", &["posts:read"], None).await?;
    /// ```
    ///
    /// # Errors
    ///
    /// Fails when the model's key isn't an integer, as Sanctum's `tokenable_id` column requires,
    /// or when the row can't be written.
    pub async fn create_token(
        &self,
        user: &U,
        name: &str,
        abilities: &[&str],
        expires_at: Option<Timestamp>,
    ) -> laravel::Result<String> {
        let key = crate::model::key(user);
        let Ok(tokenable_id) = key.parse::<i64>() else {
            return Err(laravel::Error::msg(format!(
                "A Sanctum token can't be created for the {} with key `{key}`: Sanctum's \
                 `tokenable_id` column holds integers, so the model's key must be one.",
                U::META.name
            )));
        };
        let secret = secret(&settings(|config| config.token_prefix.clone())?);
        let tokenable_type = self.tokenable_types.first().map_or(U::META.morph, String::as_str);
        let now = laravel::now().timestamp();

        let id: i64 = db::table(TABLE)
            .insert_get_id(
                db::values! {
                    tokenable_type: tokenable_type,
                    tokenable_id: tokenable_id,
                    name: name,
                    token: sha256(&secret),
                    abilities: serde_json::to_string(abilities)?,
                    expires_at: expires_at,
                    created_at: now,
                    updated_at: now,
                },
                "id",
            )
            .await?;

        Ok(format!("{id}|{secret}"))
    }
}

impl<U: Model + Authenticatable> Sanctum<U> {
    /// Deletes every token of `user`, as Sanctum's `$user->tokens()->delete()` does, which logs
    /// them out on every device. A password reset calls it.
    pub(crate) async fn delete_tokens_of(&self, user: &U) -> laravel::Result<()> {
        let Ok(tokenable_id) = crate::model::key(user).parse::<i64>() else {
            return Ok(());
        };

        db::table(TABLE)
            .filter(db::col("tokenable_id").eq(tokenable_id))
            .filter(db::col("tokenable_type").is_in(self.tokenable_types.clone()))
            .delete()
            .await?;

        Ok(())
    }
}

impl<U: Model> Default for Sanctum<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> Clone for Sanctum<U> {
    fn clone(&self) -> Self {
        Self {
            tokenable_types: self.tokenable_types.clone(),
            user: PhantomData,
        }
    }
}

impl<U: Model + Authenticatable> ServiceProvider for Sanctum<U> {
    fn config(&self, config: &mut Config, env: &Env) {
        // A second guard, for another user model, shares the section.
        if config.get::<SanctumConfig>().is_none() {
            config.set(SanctumConfig::from_env(env));
        }
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.clone());
        // One for the application, whatever the number of guards: `AccessToken::delete` forgets
        // a token without knowing its user model.
        app.instance(Memory::default());
    }
}

impl<U: Model + Authenticatable> RequestGuard for Sanctum<U> {
    type User = U;

    async fn user(&self, request: &Request) -> laravel::Result<Option<U>> {
        let Some(lookup) = request.bearer_token().and_then(Lookup::parse) else {
            return Ok(None);
        };
        let (expiration, last_used_at, cache) =
            settings(|config| (config.expiration, config.last_used_at, config.cache))?;
        let now = laravel::now().timestamp();
        let memory = match cache
            .and_then(|cache| now.checked_add(*cache).ok())
            .filter(|until| *until > now)
        {
            Some(until) => Some((laravel::resolve::<Memory>().await?, until)),
            None => None,
        };

        let seen = match memory.as_ref().and_then(|(memory, _)| memory.recall(&lookup, now)) {
            Some(seen) => seen,
            None => {
                let Some(found) = lookup.find::<U>().await? else {
                    return Ok(None);
                };
                let seen = Arc::new(Seen::new(found));
                if let Some((memory, until)) = &memory {
                    memory.remember(&lookup, &seen, *until, now);
                }

                seen
            }
        };
        let Found { token, user } = &seen.found;

        if !token.is_valid(expiration, now) || !self.tokenable_types.contains(&token.tokenable_type) {
            return Ok(None);
        }

        // Sanctum saves the token model, so `updated_at` changes too (`Guard.php:166`). Eloquent's
        // `save()` writes nothing when `last_used_at` is the same at its `Y-m-d H:i:s` precision
        // (`HasAttributes::originalIsEquivalent`), so a busy token writes once a second, not once a
        // request. On SQLite, which runs one write at a time, writing on every request made
        // concurrent requests wait on each other.
        if last_used_at && seen.used_before(now) {
            db::table(TABLE)
                .filter(db::col("id").eq(token.id))
                .update(db::values! { last_used_at: now, updated_at: now })
                .await?;
        }

        laravel::context::add_hidden(CONTEXT_KEY, AccessToken::from(token));

        Ok(Some(user.clone()))
    }
}

/// How a bearer token finds its row, after Sanctum's format checks (`Guard::isValidBearerToken`).
enum Lookup<'a> {
    /// `id|secret`: the row by its id, then the secret's hash compared.
    Id(i64, &'a str),
    /// A token without `|`: the row by the hash of the whole token.
    Hash(&'a str),
}

impl<'a> Lookup<'a> {
    fn parse(token: &'a str) -> Option<Self> {
        // PHP's `empty()` treats "0" as empty, so Sanctum refuses it (`Guard.php:108, 112`).
        let present = |text: &str| !text.is_empty() && text != "0";

        match token.split_once('|') {
            // Everything after the first `|` is the secret, even another `|`.
            Some((id, secret)) => {
                let digits = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
                if !digits || !present(secret) {
                    return None;
                }

                // An id too large for the column can't match a row.
                Some(Self::Id(id.parse().ok()?, secret))
            }
            None => present(token).then_some(Self::Hash(token)),
        }
    }

    /// `PersonalAccessToken::findToken`, with the token's user (`$accessToken->tokenable`).
    ///
    /// Sanctum runs two queries. On a database server each is a round trip, which is what a
    /// token costs, so there the user is read by the same query. On SQLite a query is a function
    /// call, and the joined one measured slower than the two (`bench/README.md`, "What a token
    /// costs, and why"), so SQLite keeps Sanctum's two.
    ///
    /// A token whose user is gone finds nothing, which the guard refuses as Sanctum does.
    async fn find<U: Model>(&self) -> laravel::Result<Option<Found<U>>> {
        let tokens = match *self {
            Self::Hash(token) => db::table(TABLE).filter(db::col(format!("{TABLE}.token")).eq(sha256(token))),
            Self::Id(id, _) => db::table(TABLE).filter(db::col(format!("{TABLE}.id")).eq(id)),
        };
        let user_key = db::col(format!("{}.{}", U::META.table, U::META.key.name()));
        let tokenable_id = db::col(format!("{TABLE}.tokenable_id"));

        // A user model on a connection of its own can't be joined to the tokens, which are on
        // the default one.
        let one_query = U::META.connection.is_none() && db::default_connection()?.driver() != db::Driver::Sqlite;

        let found = if one_query {
            tokens
                .join(U::META.table, user_key.eq(tokenable_id))
                .select(Found::<U>::columns())
                .first()
                .await?
        } else {
            let token: Option<TokenRow> = tokens.select(TokenRow::columns().collect::<Vec<_>>()).first().await?;
            let user = match &token {
                Some(token) => {
                    crate::model::query::<U>()
                        .filter(user_key.eq(token.tokenable_id))
                        .first()
                        .await?
                }
                None => None,
            };

            token.zip(user).map(|(token, user)| Found { token, user })
        };

        Ok(found.filter(|found| match *self {
            Self::Id(_, secret) => found.token.has_secret(secret),
            Self::Hash(_) => true,
        }))
    }
}

/// A token's row and its user.
struct Found<U> {
    token: TokenRow,
    user: U,
}

/// What the guard found for a token, and the second it last wrote the token's `last_used_at` in.
/// The guard keeps it for one request, or in [`Memory`] for many.
struct Seen<U> {
    found: Found<U>,
    used: AtomicI64,
}

impl<U> Seen<U> {
    fn new(found: Found<U>) -> Self {
        let used = found.token.last_used_at.map_or(i64::MIN, Timestamp::as_second);

        Self {
            found,
            used: AtomicI64::new(used),
        }
    }

    /// Whether `last_used_at` is missing or in another second than `now`, so that Sanctum would
    /// write it. The caller writes it then, so the answer is `true` once a second.
    fn used_before(&self, now: Timestamp) -> bool {
        self.used.swap(now.as_second(), Ordering::Relaxed) != now.as_second()
    }
}

/// The tokens the guard accepted, remembered until a time: [`SanctumConfig::cache`]. Empty
/// unless that is set.
///
/// A plain map is enough: an entry is read far more often than written, a reader holds the lock
/// only to copy an `Arc`, and the map is bounded by [`Memory::CAPACITY`].
#[derive(Default)]
struct Memory(RwLock<HashMap<i64, Remembered>>);

/// Until when a token is remembered, and its [`Seen`], whose user type the map can't name.
type Remembered = (Timestamp, Arc<dyn Any + Send + Sync>);

impl Memory {
    /// How many tokens are remembered at most. A token that finds the map full of others still
    /// remembered is read from the database on each request.
    const CAPACITY: usize = 10_000;

    /// Returns what was remembered for the token, when the request's secret is the token's.
    /// Only a token with its id is remembered: the id is what [`AccessToken::delete`] knows.
    fn recall<U: Model>(&self, lookup: &Lookup<'_>, now: Timestamp) -> Option<Arc<Seen<U>>> {
        let Lookup::Id(id, secret) = *lookup else {
            return None;
        };
        let seen = {
            let tokens = self.0.read().unwrap_or_else(PoisonError::into_inner);
            let (until, seen) = tokens.get(&id)?;

            (*until > now).then(|| Arc::clone(seen))?
        };
        // A token of another guard's user model isn't this guard's.
        let seen = seen.downcast::<Seen<U>>().ok()?;

        seen.found.token.has_secret(secret).then_some(seen)
    }

    fn remember<U: Model>(&self, lookup: &Lookup<'_>, seen: &Arc<Seen<U>>, until: Timestamp, now: Timestamp) {
        if !matches!(lookup, Lookup::Id(..)) {
            return;
        }
        let mut tokens = self.0.write().unwrap_or_else(PoisonError::into_inner);

        if tokens.len() >= Self::CAPACITY {
            tokens.retain(|_, (until, _)| *until > now);
        }
        if tokens.len() < Self::CAPACITY {
            tokens.insert(
                seen.found.token.id,
                (until, Arc::clone(seen) as Arc<dyn Any + Send + Sync>),
            );
        }
    }

    fn forget(&self, id: i64) {
        self.0.write().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }
}

impl<U: Model> Found<U> {
    /// The columns the query selects: the user's own under their names, as the model reads them,
    /// and the token's under [`TokenRow`]'s prefixed names, since both tables have an `id`.
    fn columns() -> Vec<String> {
        let user = U::META
            .columns
            .iter()
            .map(|column| format!("{}.{}", U::META.table, column.name));

        user.chain(TokenRow::columns()).collect()
    }
}

impl<U: Model> db::FromRow for Found<U> {
    fn from_row(row: &db::AnyRow) -> laravel::Result<Self> {
        Ok(Self {
            token: TokenRow::from_row(row)?,
            user: U::from_row(row)?,
        })
    }

    fn __read_from(&mut self, connection: &std::sync::Arc<str>) {
        crate::model::read_from(&mut self.user, connection);
    }
}

/// The columns of `personal_access_tokens` the guard reads.
#[derive(db::FromRow)]
struct TokenRow {
    #[db(rename = "restify_token_id")]
    id: i64,
    #[db(rename = "restify_token_tokenable_type")]
    tokenable_type: String,
    #[db(rename = "restify_token_tokenable_id")]
    tokenable_id: i64,
    #[db(rename = "restify_token_name")]
    name: String,
    #[db(rename = "restify_token_token")]
    token: String,
    #[db(rename = "restify_token_abilities")]
    abilities: Option<String>,
    #[db(rename = "restify_token_expires_at")]
    expires_at: Option<Timestamp>,
    #[db(rename = "restify_token_created_at")]
    created_at: Option<Timestamp>,
    #[db(rename = "restify_token_last_used_at")]
    last_used_at: Option<Timestamp>,
}

impl TokenRow {
    const COLUMNS: [&'static str; 9] = [
        "id",
        "tokenable_type",
        "tokenable_id",
        "name",
        "token",
        "abilities",
        "expires_at",
        "created_at",
        "last_used_at",
    ];

    /// The columns as a query selects them, each under the prefixed name the row reads it by:
    /// the users table has an `id` and a `name` too.
    fn columns() -> impl Iterator<Item = String> {
        Self::COLUMNS
            .iter()
            .map(|column| format!("{TABLE}.{column} as restify_token_{column}"))
    }

    /// Whether `secret` is the token's: its SHA-256 is the stored one, compared in constant time
    /// (`hash_equals` in `PersonalAccessToken::findToken`).
    fn has_secret(&self, secret: &str) -> bool {
        self.token.as_bytes().ct_eq(sha256(secret).as_bytes()).into()
    }

    /// `Guard::isValidAccessToken`: not past the configured `expiration`, nor its own `expires_at`.
    fn is_valid(&self, expiration: Option<ExactDuration>, now: Timestamp) -> bool {
        let fresh = match expiration.filter(|expiration| !expiration.is_zero()) {
            None => true,
            Some(expiration) => self
                .created_at
                .is_some_and(|created_at| match now.checked_sub(*expiration) {
                    Ok(oldest) => created_at > oldest,
                    Err(_) => true,
                }),
        };

        fresh && self.expires_at.is_none_or(|expires_at| expires_at >= now)
    }
}

/// The token that authenticated the current request: Sanctum's `currentAccessToken()`.
///
/// Read it in a handler, a policy or a repository with [`AccessToken::current`]. PHP's
/// `$user->tokenCan('posts:write')` is
/// `AccessToken::current().is_some_and(|token| token.can("posts:write"))`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessToken {
    /// The token's row id in `personal_access_tokens`, the number before `|` in the token.
    pub id: i64,
    /// The name the token was created with.
    pub name: String,
    /// What the token may do. `*` means everything.
    pub abilities: Vec<String>,
}

impl AccessToken {
    /// The token the [`Sanctum`] guard accepted for this request, or `None` when the request was
    /// not authenticated by it, such as in a test that uses `acting_as`.
    ///
    /// # Panics
    ///
    /// Panics outside the application, as `laravel::context` does.
    #[must_use]
    pub fn current() -> Option<Self> {
        laravel::context::get_hidden(CONTEXT_KEY)
    }

    /// Whether the token has `ability`, or `*` (`PersonalAccessToken::can`).
    #[must_use]
    pub fn can(&self, ability: &str) -> bool {
        self.abilities
            .iter()
            .any(|granted| granted == "*" || granted == ability)
    }

    /// Whether the token lacks `ability` (`PersonalAccessToken::cant`).
    #[must_use]
    pub fn cant(&self, ability: &str) -> bool {
        !self.can(ability)
    }

    /// Deletes the token, so it stops working: PHP's `currentAccessToken()->delete()`, which is
    /// how a client logs out.
    ///
    /// # Errors
    ///
    /// Fails when the row can't be deleted.
    pub async fn delete(&self) -> laravel::Result<()> {
        db::table(TABLE).filter(db::col("id").eq(self.id)).delete().await?;

        // Without the guard's provider nothing is remembered, so there is nothing to forget.
        if let Ok(memory) = laravel::resolve::<Memory>().await {
            memory.forget(self.id);
        }

        Ok(())
    }
}

impl From<&TokenRow> for AccessToken {
    fn from(row: &TokenRow) -> Self {
        // Sanctum stores the abilities as a JSON list. A row without one grants nothing.
        let abilities = row
            .abilities
            .as_deref()
            .and_then(|abilities| serde_json::from_str(abilities).ok())
            .unwrap_or_default();

        Self {
            id: row.id,
            name: row.name.clone(),
            abilities,
        }
    }
}

/// Reads the [`SanctumConfig`] section.
fn settings<T>(read: impl FnOnce(&SanctumConfig) -> T) -> laravel::Result<T> {
    let config = laravel::config();
    let Some(config) = config.get::<SanctumConfig>() else {
        return Err(laravel::Error::msg(
            "Sanctum has no settings: add the guard as a provider too, with \
             `providers.add(restify::auth::Sanctum::<User>::new())` in `src/app.rs`.",
        ));
    };

    Ok(read(config))
}

/// A new token's secret, as Sanctum's `generateTokenString` makes it: the prefix, 40 random
/// letters and digits, and the CRC32 of those 40 in hex (PHP's `hash('crc32b', ..)`).
fn secret(prefix: &str) -> String {
    const CRC32: crc::Crc<u32> = crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC);

    let entropy = laravel::str::random(40);

    format!("{prefix}{entropy}{:08x}", CRC32.checksum(entropy.as_bytes()))
}

/// The hex SHA-256 of `text`, as PHP's `hash('sha256', $text)` gives it.
fn sha256(text: &str) -> String {
    hex::encode(Sha256::digest(text))
}
