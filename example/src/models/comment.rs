use laravel::auth::policy;
use laravel::model::{BelongsTo, CreateBuilder, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, McpTools, Related, Repository, Schema, View};

use crate::models::{Post, User, UserRepository};

#[model]
pub struct Comment {
    pub id: i64,
    pub post_id: i64,
    /// The comment's author. No repository shows it.
    #[serde(skip)]
    pub user_id: Option<i64>,
    pub body: String,
    #[serde(skip)]
    pub flagged_reason: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<Option<User>>,
    #[belongs_to]
    pub post: BelongsTo<Post>,
}

pub struct CommentPolicy;

#[policy]
impl CommentPolicy {
    /// Only an admin sees a comment that was flagged.
    pub fn show(user: &User, comment: &Comment) -> bool {
        user.is_admin || comment.flagged_reason.is_none()
    }

    pub fn update(user: &User, comment: &Comment) -> bool {
        comment.user_id == Some(user.id)
    }

    pub fn delete(user: &User, comment: &Comment) -> bool {
        user.is_admin || comment.user_id == Some(user.id)
    }
}

/// What a client sends to comment on a post.
#[laravel::input(fills = Comment)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewComment {
    /// The id of the post the comment is on.
    #[validate(required, exists(Post::id))]
    pub post_id: i64,
    /// The comment's text.
    #[validate(required, min_length(2))]
    pub body: String,
}

/// What a client sends to change a comment. A field left out keeps its value, but a full update
/// (`PUT`) must send `post_id`, as Restify for PHP's oracle app requires.
#[laravel::input(fills = Comment)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditComment {
    /// The id of the post the comment is on.
    #[validate(required, exists(Post::id))]
    pub post_id: Sometimes<i64>,
    /// The comment's text.
    #[validate(required, min_length(2))]
    pub body: Sometimes<String>,
}

pub struct CommentRepository;

impl Repository for CommentRepository {
    type Model = Comment;
    type Store = NewComment;
    type Update = EditComment;

    fn fields() -> Vec<Field<Comment>> {
        vec![
            Field::new(Comment::post_id).matchable(),
            Field::new(Comment::body).searchable(),
            Field::new(Comment::created_at),
        ]
    }

    /// Agents get a shorter list: only the text of each comment.
    fn fields_for(view: View) -> Vec<Field<Comment>> {
        match view {
            View::McpIndex => vec![Field::new(Comment::body)],
            _ => Self::fields(),
        }
    }

    /// Agents may list comments and read one.
    const MCP: Option<McpTools> = Some(McpTools::INDEX.show(true));

    fn related() -> Vec<Related<Comment>> {
        vec![
            Related::through::<UserRepository>(Comment::user, |comment| &comment.user),
            Related::raw(Comment::post),
        ]
    }

    /// A new comment belongs to the user who writes it. No field shows the author, and no input
    /// can set it.
    async fn creating(
        create: CreateBuilder<Comment>,
        _input: &NewComment,
        request: &Request,
    ) -> laravel::Result<CreateBuilder<Comment>> {
        let user: User = request.user().await?.or_abort(401)?;

        Ok(create.set(Comment::user_id, user.id))
    }

    async fn authorize(action: Action, request: &Request, comment: Option<&Comment>) -> laravel::Result<()> {
        match (action, comment) {
            (Action::AllowRestify | Action::Index | Action::Store, _) => Ok(()),
            (Action::Show, Some(comment)) => request.authorize(CommentPolicy::show, comment).await,
            (Action::Update, Some(comment)) => request.authorize(CommentPolicy::update, comment).await,
            (Action::Delete, Some(comment)) => request.authorize(CommentPolicy::delete, comment).await,
            _ => Err(laravel::abort(403)),
        }
    }
}

/// The global search shows the key as the title, as Restify for PHP does by default.
impl restify::GlobalSearch for CommentRepository {}
