use laravel::db::{self, Builder};
use laravel::prelude::*;
use restify::{Action, Field, Repository, Scope, View};
use serde_json::Value;

use crate::models::{EditPost, NewPost, Post, User};

/// The logged-in user's own unpublished posts: a second repository over the `posts` table, with
/// its own URLs, fields and rules.
pub struct DraftRepository;

async fn is_mine(post: &Post, request: &Request) -> laravel::Result<bool> {
    let user: Option<User> = request.user().await?;

    Ok(user.is_some_and(|user| user.id == post.user_id))
}

impl Repository for DraftRepository {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    fn uri_key() -> String {
        "drafts".to_owned()
    }

    fn resource_type() -> &'static str {
        "drafts"
    }

    fn fields() -> Vec<Field<Post>> {
        vec![
            Field::new(Post::title).label("headline").sortable(),
            Field::new(Post::body).default("Nothing written yet."),
            Field::new(Post::votes).hide_from_mcp(),
            Field::computed_with("is_mine", is_mine),
        ]
    }

    /// A list shows the headline in capitals, and nothing else of a draft but its votes.
    fn fields_for(view: View) -> Vec<Field<Post>> {
        if view.is_index() {
            return vec![
                Field::new(Post::title)
                    .label("headline")
                    .resolve(|title, _post| Value::from(title.as_str().unwrap_or_default().to_uppercase())),
                Field::new(Post::votes),
            ];
        }

        Self::fields()
    }

    fn scopes() -> Vec<Scope<Post>> {
        vec![
            // `?longer_than=100` keeps the drafts whose body has more than 100 characters.
            Scope::matching("longer_than", |query, value, negated| {
                let length = value.parse::<i64>().unwrap_or(0);

                query.filter(if negated {
                    db::raw!("length(coalesce(body, '')) <= {length}")
                } else {
                    db::raw!("length(coalesce(body, '')) > {length}")
                })
            }),
            // `?sort=popular` puts the drafts with the most votes first.
            Scope::sorting("popular", |query, descending| {
                query.order_by(if descending {
                    Post::votes.asc()
                } else {
                    Post::votes.desc()
                })
            }),
        ]
    }

    /// Only the logged-in user's unpublished posts, whatever the request is for.
    async fn query(query: Builder<Post>, request: &Request, _action: Action) -> laravel::Result<Builder<Post>> {
        let user: User = request.user().await?.or_abort(401)?;

        Ok(query.filter(Post::user_id.eq(user.id) & Post::published_at.is_null() & Post::deleted_at.is_null()))
    }

    /// Drafts are read here and written through the posts repository.
    async fn authorize(action: Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify | Action::Index | Action::Show => Ok(()),
            _ => Err(laravel::abort(403)),
        }
    }
}
