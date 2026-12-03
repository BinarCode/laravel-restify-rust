use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, Column, CreateBuilder, HasMany, UpdateBuilder, model};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{
    Action, Custom, EloquentTimestamp, Field, GlobalSearch, MatchKind, McpTools, Related, Repository, Schema,
};

use crate::models::{
    ArchivePostsAction, Comment, CommentRepository, ExportPostsAction, PostStatsGetter, PostTag, PostWordCountGetter,
    PublishPostAction, PublishPostsAction, Tag, User, UserRepository, is_admin, php,
};

#[model]
pub struct Post {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
    pub body: Option<String>,
    #[default]
    pub votes: i64,
    #[default]
    #[serde(serialize_with = "php::integer")]
    pub featured: bool,
    pub internal_notes: Option<String>,
    #[serde(serialize_with = "php::timestamp")]
    pub published_at: Option<Timestamp>,
    /// Readers' average rating.
    #[serde(serialize_with = "php::two_decimals")]
    pub rating: Option<Decimal>,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,
    /// When the post was soft-deleted.
    #[serde(serialize_with = "php::timestamp")]
    pub deleted_at: Option<Timestamp>,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many]
    pub comments: HasMany<Comment>,
    #[belongs_to_many]
    pub tags: BelongsToMany<Tag, PostTag>,
}

pub struct PostPolicy;

#[policy]
impl PostPolicy {
    /// An admin sees every post, an author sees their own, and everyone sees a published one.
    pub fn show(user: &User, post: &Post) -> bool {
        user.is_admin || user.id == post.user_id || post.published_at.is_some()
    }

    pub fn update(user: &User, post: &Post) -> bool {
        user.is_admin || user.id == post.user_id
    }

    pub fn delete(user: &User, post: &Post) -> bool {
        user.is_admin || (user.id == post.user_id && !post.featured)
    }

    /// Only an admin may create, change or delete many posts in one request.
    pub fn bulk(user: &User) -> bool {
        user.is_admin
    }
}

/// What a client sends to create a post. Only these fields can be written.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewPost {
    /// The post's headline.
    #[validate(required.message("A post needs a title."), max_length(255))]
    pub title: String,
    /// The post's text.
    pub body: Option<String>,
    #[validate(min_value(0))]
    pub votes: Sometimes<i64>,
    /// Whether the post is featured. Only an admin may set it: see the field's `can_store`.
    pub featured: Sometimes<bool>,
    /// Readers' average rating, from 0 to 10.
    #[validate(between(0, 10), invalid = "The :attribute field must be a number.")]
    pub rating: Option<Decimal>,
    /// When the post was published. `creating` sets the column.
    #[fill(skip)]
    #[validate(invalid = "The :attribute field must be a valid date.")]
    pub published_at: Option<EloquentTimestamp>,
}

/// What a client sends to change a post. `PATCH` changes the fields it sends; `PUT` must also send
/// the title.
#[laravel::input(fills = Post)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditPost {
    /// The post's headline.
    #[validate(required.message("A post needs a title."), max_length(255))]
    pub title: Sometimes<String>,
    /// The post's text. Send `null` to clear it.
    pub body: Sometimes<Option<String>>,
    #[validate(min_value(0))]
    pub votes: Sometimes<i64>,
    /// Whether the post is featured. Only an admin may set it with `PUT`: see the field's
    /// `can_update`.
    pub featured: Sometimes<bool>,
    /// Readers' average rating, from 0 to 10.
    #[validate(between(0, 10), invalid = "The :attribute field must be a number.")]
    pub rating: Sometimes<Option<Decimal>>,
    /// When the post was published. `updating` sets the column.
    #[fill(skip)]
    #[validate(invalid = "The :attribute field must be a valid date.")]
    pub published_at: Sometimes<Option<EloquentTimestamp>>,
}

pub struct PostRepository;

impl Repository for PostRepository {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    /// Agents may do everything with posts that the endpoints allow.
    const MCP: Option<McpTools> = Some(McpTools::ALL);

    fn fields() -> Vec<Field<Post>> {
        vec![
            // No response shows the key as an attribute: it is the resource's `id`.
            // Searching, filtering and sorting take the fields in this order, which is the order
            // of the PHP application's `$search`, `$match` and `$sort`, so `/posts/filters`
            // lists them in the same order.
            Field::query_only(Post::id).searchable().matchable().sortable(),
            Field::new(Post::title).searchable().matchable().sortable(),
            Field::new(Post::user_id).matchable_as(MatchKind::Array),
            Field::new(Post::votes).matchable().sortable(),
            // The column is an integer in the PHP application this one mirrors, so it is shown as
            // `0` or `1`. Only an admin sees it, creates a post with it, or sets it with `PUT`.
            Field::new(Post::featured)
                .as_integer()
                .matchable()
                .can_see(is_admin)
                .can_store(is_admin)
                .can_update(is_admin),
            Field::new(Post::rating).decimals(2).matchable_as(MatchKind::Between),
            Field::new(Post::published_at).matchable().sortable(),
            Field::new(Post::body).searchable().matchable().hide_from_index(),
            Field::computed("excerpt", |post: &Post| {
                post.body.as_deref().unwrap_or_default().limit(20)
            }),
            Field::new(Post::created_at).sortable(),
        ]
    }

    fn related() -> Vec<Related<Post>> {
        vec![
            Related::through::<UserRepository>(Post::user, |post| &post.user),
            Related::through::<CommentRepository>(Post::comments, |post| &post.comments),
            Related::raw(Post::tags),
        ]
    }

    fn actions() -> Vec<Custom<Post>> {
        vec![
            Custom::index::<PublishPostsAction>(),
            Custom::show::<PublishPostAction>(),
            Custom::standalone::<ExportPostsAction>(),
            Custom::index::<ArchivePostsAction>(),
        ]
    }

    fn getters() -> Vec<Custom<Post>> {
        vec![
            Custom::index::<PostStatsGetter>(),
            Custom::show::<PostWordCountGetter>(),
        ]
    }

    /// Deleted posts stay in the table with a `deleted_at`, and no request reaches them.
    fn soft_deletes() -> Option<Column<Post, Option<Timestamp>>> {
        Some(Post::deleted_at)
    }

    /// A new post belongs to the user who creates it, whatever the input says.
    async fn creating(
        create: CreateBuilder<Post>,
        input: &NewPost,
        request: &Request,
    ) -> laravel::Result<CreateBuilder<Post>> {
        let user: User = request.user().await?.or_abort(401)?;
        let published_at = input.published_at.map(EloquentTimestamp::timestamp);

        Ok(create.set(Post::user_id, user.id).set(Post::published_at, published_at))
    }

    async fn updating<'a>(
        update: UpdateBuilder<'a, Post>,
        input: &EditPost,
        _request: &Request,
    ) -> laravel::Result<UpdateBuilder<'a, Post>> {
        Ok(match input.published_at {
            Sometimes::Present(published_at) => {
                update.set(Post::published_at, published_at.map(EloquentTimestamp::timestamp))
            }
            Sometimes::Missing => update,
        })
    }

    /// Any logged-in user may list and create posts. Reading, changing and deleting one is up to
    /// [`PostPolicy`], and so are the bulk requests.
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

/// The global search shows a post's title, its votes under it, and at most three posts.
impl GlobalSearch for PostRepository {
    const RESULTS: u64 = 3;

    fn title(post: &Post) -> String {
        post.title.clone()
    }

    fn subtitle(post: &Post) -> Option<String> {
        Some(format!("{} votes", post.votes))
    }
}
