use laravel::auth::{Authenticatable, RememberToken, policy};
use laravel::db::{self, Builder, col};
use laravel::hash::PasswordHash;
use laravel::http::{Next, Response, middleware};
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, McpTools, Related, Repository, Schema};
use sha2::{Digest, Sha256};

use crate::models::{Post, PostRepository};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// When the user confirmed their email address.
    #[serde(skip)]
    pub email_verified_at: Option<Timestamp>,
    /// Whether the user administers the blog.
    #[serde(skip)]
    #[default]
    pub is_admin: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    /// The user's posts, without the soft-deleted ones, as Eloquent's `SoftDeletes` leaves them out.
    #[has_many(filter = Post::deleted_at.is_null())]
    pub posts: HasMany<Post>,
}

impl User {
    /// Returns the hash Sanctum stores a token's secret as, in `personal_access_tokens.token`.
    /// The tests use it to give a user a token.
    pub fn hash_token(token: &str) -> String {
        hex::encode(Sha256::digest(token))
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            password: "password"
        })
    }
}

/// The application's `viewRestify` gate, as a middleware that runs after the authentication:
/// everyone may use Restify, guests included, except Mallory. A guest only gets this far on a
/// public repository's routes, which skip the authentication.
#[middleware]
pub async fn view_restify(request: Request, next: Next) -> laravel::Result<Response> {
    if request.authenticated().await? {
        let user: Option<User> = request.user().await?;

        if user.is_some_and(|user| user.email == "mallory@example.com") {
            return Err(laravel::abort_with(401, "Unauthorized to view restify."));
        }
    }

    Ok(next.run(request).await)
}

/// Whether the request's user administers the blog. Fields use it as their `can_see`.
pub async fn is_admin(request: &Request) -> laravel::Result<bool> {
    // The login and register routes have no guard, and there `request.user()` fails. A guest
    // isn't an admin.
    if !request.authenticated().await? {
        return Ok(false);
    }
    let user: Option<User> = request.user().await?;

    Ok(user.is_some_and(|user| user.is_admin))
}

pub struct UserPolicy;

#[policy]
impl UserPolicy {
    pub fn update(user: &User, other: &User) -> bool {
        user.is_admin || user.id == other.id
    }

    /// An admin may delete anyone but themselves.
    pub fn delete(user: &User, other: &User) -> bool {
        user.is_admin && user.id != other.id
    }
}

/// What a client would send to create a user. No request may: users register elsewhere.
#[laravel::input(fills = User)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewUser {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, email)]
    pub email: String,
}

/// What a client sends to change a user. A field left out keeps its value.
#[laravel::input(fills = User)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditUser {
    #[validate(required, max_length(255))]
    pub name: Sometimes<String>,
    #[validate(required, email)]
    pub email: Sometimes<String>,
}

pub struct UserRepository;

impl Repository for UserRepository {
    type Model = User;
    type Store = NewUser;
    type Update = EditUser;

    /// Agents may list users. As the profile repository, it also gets the profile tool.
    const MCP: Option<McpTools> = Some(McpTools::INDEX);

    fn fields() -> Vec<Field<User>> {
        vec![
            Field::new(User::name).searchable().sortable(),
            // Only an admin sees email addresses.
            Field::new(User::email).searchable().matchable().can_see(is_admin),
            Field::new(User::is_admin).matchable(),
            Field::new(User::email_verified_at).hide_from_index(),
            Field::new(User::created_at),
        ]
    }

    fn related() -> Vec<Related<User>> {
        vec![Related::through::<PostRepository>(User::posts, |user| &user.posts)]
    }

    /// Any logged-in user may read users. Nobody creates one here.
    async fn authorize(action: Action, request: &Request, user: Option<&User>) -> laravel::Result<()> {
        match (action, user) {
            (Action::AllowRestify | Action::Index | Action::Show, _) => Ok(()),
            (Action::Update, Some(user)) => request.authorize(UserPolicy::update, user).await,
            (Action::Delete, Some(user)) => request.authorize(UserPolicy::delete, user).await,
            _ => Err(laravel::abort(403)),
        }
    }
}

/// The global search shows the key as the title, as Restify for PHP does by default.
impl restify::GlobalSearch for UserRepository {}

/// The users again, as a list of authors: PHP's `indexQuery` with
/// `$query->where('id', $request->user()->id)->orWhereHas('posts')`. The app doesn't serve it: a
/// test adds it with `app::testing::configure_with(app::restify().repository::<AuthorRepository>())`.
pub struct AuthorRepository;

impl Repository for AuthorRepository {
    type Model = User;
    type Store = NewUser;
    type Update = EditUser;

    fn uri_key() -> String {
        "authors".to_owned()
    }

    fn fields() -> Vec<Field<User>> {
        vec![Field::new(User::name).sortable()]
    }

    /// The list shows the logged-in user, and every user with a post that isn't deleted.
    async fn query(query: Builder<User>, request: &Request, action: Action) -> laravel::Result<Builder<User>> {
        if action != Action::Index {
            return Ok(query);
        }
        let user: User = request.user().await?.or_abort(401)?;
        // PHP's `whereHas('posts')` leaves out soft-deleted posts, so the subquery does too.
        let wrote = db::exists(
            db::table("posts")
                .filter(col("posts.user_id").eq(col("users.id")))
                .filter(col("posts.deleted_at").is_null()),
        );

        Ok(query.filter(User::id.eq(user.id) | wrote))
    }

    /// Any logged-in user may read the authors. Nobody changes one here.
    async fn authorize(action: Action, _request: &Request, _user: Option<&User>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify | Action::Index | Action::Show => Ok(()),
            _ => Err(laravel::abort(403)),
        }
    }
}
