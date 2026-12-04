use laravel::foundation::ApplicationBuilder;
use laravel::{Application, model};

use crate::models::User;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(crate::restify_provider::sanctum());
            providers.add(crate::restify_provider::restify());
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.health("/up");
        })
}

pub fn create() -> Application {
    configure().create()
}
