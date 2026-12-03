//! The posts' actions and getters: the same ones as the PHP application in `php/tests/Oracle`.

use laravel::db::Builder;
use laravel::model::update;
use laravel::prelude::*;
use restify::{CustomAction, NoInput, Reply, Schema};
use serde_json::json;

use crate::models::{Post, PostPolicy, is_admin};

/// Publishes the posts listed in `repositories`. Each must be one the user may update.
pub struct PublishPostsAction;

impl CustomAction<Post> for PublishPostsAction {
    const NAME: &'static str = "Publish Posts Action";
    type Target = Builder<Post>;
    type Input = NoInput;

    async fn can_run(request: &Request, post: Option<&Post>) -> laravel::Result<bool> {
        match post {
            Some(post) => request.can(PostPolicy::update, post).await,
            None => Ok(false),
        }
    }

    async fn handle(_input: NoInput, _request: &Request, posts: Builder<Post>) -> laravel::Result<Reply> {
        let ids = posts.pluck(Post::id).await?;
        update!(Post::query().filter(Post::id.is_in(ids.clone())) {
            published_at: laravel::now(),
        })
        .await?;

        Ok(Reply::data(json!({ "published": ids })))
    }
}

/// Publishes the post in the URL.
pub struct PublishPostAction;

impl CustomAction<Post> for PublishPostAction {
    const NAME: &'static str = "Publish Post Action";
    type Target = Post;
    type Input = NoInput;

    async fn can_run(_request: &Request, _post: Option<&Post>) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn handle(_input: NoInput, _request: &Request, mut post: Post) -> laravel::Result<Reply> {
        update!(post {
            published_at: laravel::now()
        })
        .await?;

        Ok(Reply::message("Post published."))
    }
}

/// What a client sends to export the posts.
#[laravel::input]
#[validate(authenticated)]
#[derive(Schema)]
pub struct Export {
    /// The file format: `csv` or `json`.
    #[validate(required, one_of("csv", "json"))]
    pub format: String,
}

/// Exports the titles of every post. It runs on no post in particular.
pub struct ExportPostsAction;

impl CustomAction<Post> for ExportPostsAction {
    const NAME: &'static str = "Export Posts Action";
    type Target = Builder<Post>;
    type Input = Export;

    async fn can_run(_request: &Request, _post: Option<&Post>) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn handle(input: Export, _request: &Request, posts: Builder<Post>) -> laravel::Result<Reply> {
        let titles = posts.oldest(Post::id).pluck(Post::title).await?;

        Ok(Reply::data(json!({ "format": input.format, "titles": titles })))
    }
}

/// Deletes the posts listed in `repositories`. Only admins see it.
pub struct ArchivePostsAction;

impl CustomAction<Post> for ArchivePostsAction {
    const NAME: &'static str = "Archive Posts Action";
    const DESTRUCTIVE: bool = true;
    type Target = Builder<Post>;
    type Input = NoInput;

    async fn can_see(request: &Request) -> laravel::Result<bool> {
        is_admin(request).await
    }

    async fn can_run(_request: &Request, _post: Option<&Post>) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn handle(_input: NoInput, _request: &Request, posts: Builder<Post>) -> laravel::Result<Reply> {
        let ids = posts.pluck(Post::id).await?;
        update!(Post::query().filter(Post::id.is_in(ids)) { deleted_at: laravel::now() }).await?;

        Ok(Reply::ok())
    }
}

/// Counts the posts, the published ones, and their votes.
pub struct PostStatsGetter;

impl CustomAction<Post> for PostStatsGetter {
    const NAME: &'static str = "Post Stats Getter";
    type Target = Builder<Post>;
    type Input = NoInput;

    fn uri_key() -> String {
        "stats".to_owned()
    }

    async fn can_run(_request: &Request, _post: Option<&Post>) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn handle(_input: NoInput, _request: &Request, posts: Builder<Post>) -> laravel::Result<Reply> {
        let total = posts.count().await?;
        let published = posts.clone().filter(Post::published_at.is_not_null()).count().await?;
        let votes: Option<i64> = posts.sum(Post::votes).await?;

        Ok(Reply::json(json!({
            "data": { "total": total, "published": published, "votes": votes.unwrap_or(0) },
        })))
    }
}

/// Counts the words of the post in the URL.
pub struct PostWordCountGetter;

impl CustomAction<Post> for PostWordCountGetter {
    const NAME: &'static str = "Post Word Count Getter";
    type Target = Post;
    type Input = NoInput;

    fn uri_key() -> String {
        "word-count".to_owned()
    }

    async fn can_run(_request: &Request, _post: Option<&Post>) -> laravel::Result<bool> {
        Ok(true)
    }

    async fn handle(_input: NoInput, _request: &Request, post: Post) -> laravel::Result<Reply> {
        // PHP's `str_word_count`: a word is a run of letters, `'` and `-`.
        let words = post
            .body
            .unwrap_or_default()
            .split(|c: char| !(c.is_ascii_alphabetic() || c == '\'' || c == '-'))
            .filter(|word| !word.is_empty())
            .count();

        Ok(Reply::data(json!({ "words": words })))
    }
}
