use laravel::model::{Column, CreateBuilder};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, Repository, Schema};

use crate::models::{Post, PostPolicy, User};

/// What a client sends to create an bulletin.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewBulletin {
    /// The bulletin's headline.
    #[validate(required, max_length(255))]
    pub title: String,
    /// The bulletin's text.
    pub body: Option<String>,
}

/// What a client sends to change an bulletin.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditBulletin {
    /// The bulletin's headline.
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    /// The bulletin's text. Send `null` to clear it.
    pub body: Sometimes<Option<String>>,
}

/// The posts again, served under their own prefix: `/api/v1/bulletins` in place of
/// `/api/restify/bulletins`.
pub struct BulletinRepository;

impl Repository for BulletinRepository {
    type Model = Post;
    type Store = NewBulletin;
    type Update = EditBulletin;

    fn uri_key() -> String {
        "bulletins".to_owned()
    }

    fn prefix() -> Option<&'static str> {
        Some("/v1")
    }

    fn fields() -> Vec<Field<Post>> {
        vec![Field::new(Post::title), Field::new(Post::body)]
    }

    fn soft_deletes() -> Option<Column<Post, Option<Timestamp>>> {
        Some(Post::deleted_at)
    }

    /// A new bulletin belongs to the user who creates it.
    async fn creating(
        create: CreateBuilder<Post>,
        _input: &NewBulletin,
        request: &Request,
    ) -> laravel::Result<CreateBuilder<Post>> {
        let user: User = request.user().await?.or_abort(401)?;

        Ok(create.set(Post::user_id, user.id))
    }

    /// The posts' rules: [`PostPolicy`] decides.
    async fn authorize(action: Action, request: &Request, post: Option<&Post>) -> laravel::Result<()> {
        match (action, post) {
            (Action::AllowRestify | Action::Index | Action::Store, _) => Ok(()),
            (Action::Show, Some(post)) => request.authorize(PostPolicy::show, post).await,
            (Action::Update, Some(post)) => request.authorize(PostPolicy::update, post).await,
            (Action::Delete, Some(post)) => request.authorize(PostPolicy::delete, post).await,
            (Action::StoreBulk | Action::UpdateBulk | Action::DeleteBulk, _) => {
                request.authorize(PostPolicy::bulk, ()).await
            }
            _ => Err(laravel::abort(403)),
        }
    }
}
