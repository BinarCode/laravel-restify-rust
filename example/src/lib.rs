mod config;
pub mod models;
pub mod testing;

use laravel::Application;
use laravel::auth::Authenticate;
use laravel::foundation::ApplicationBuilder;
use restify::Restify;
use restify::auth::Sanctum;

use crate::models::{
    ArticleRepository, BulletinRepository, CommentRepository, DocumentRepository, DraftRepository, LabelRepository,
    NoteRepository, PostRepository, TagRepository, TeamRepository, User, UserRepository, view_restify,
};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    configure_with(restify())
}

/// The application with `restify` as its Restify provider. A test that needs a repository of its
/// own passes `app::restify().repository::<Its>()`.
pub fn configure_with(restify: Restify) -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_providers(|providers| {
            // Accepts the Sanctum tokens of `personal_access_tokens`, as PHP's `auth:sanctum` does.
            providers.add(Sanctum::<User>::new());
            providers.add(restify);
        })
        .with_routing(|routing, _| {
            routing.health("/up");
        })
}

/// The example's Restify provider: every repository, the auth routes, password reset and the
/// profile. Email verification is off, as in the PHP fixture's default: a test turns it on with
/// `app::restify().email_verification::<UserRepository>()`.
pub fn restify() -> Restify {
    let restify = Restify::new()
        .authenticate(Authenticate::via::<Sanctum<User>>())
        .middleware(view_restify)
        .auth::<UserRepository>()
        .password_reset::<UserRepository>()
        .profile::<UserRepository>()
        .repository::<PostRepository>()
        .repository::<UserRepository>()
        .repository::<CommentRepository>()
        .repository::<TagRepository>()
        .repository::<DraftRepository>()
        .repository::<ArticleRepository>()
        .repository::<BulletinRepository>()
        .repository::<LabelRepository>()
        .repository::<TeamRepository>()
        .repository::<NoteRepository>()
        .repository::<DocumentRepository>()
        .global_search::<PostRepository>()
        .global_search::<UserRepository>()
        .global_search::<CommentRepository>()
        .global_search::<TagRepository>();
    #[cfg(feature = "openapi")]
    let restify = restify
        .openapi("/openapi.json")
        .openapi_version(env!("CARGO_PKG_VERSION"));

    restify
}

pub fn create() -> Application {
    configure().create()
}
