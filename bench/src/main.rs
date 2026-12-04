//! The benchmark server: the same posts served twice, by handlers written by hand under
//! `/api/plain/posts` (the baseline) and by Restify under `/api/restify/posts`, with the MCP
//! server at `/mcp/restify`. `bench/run.sh` drives it; `bench/README.md` says how.
//!
//! Neither side has middleware, authentication or hooks, so the difference between them is what
//! Restify itself adds. Both answer with the same JSON: `run.sh` checks that before measuring.
//!
//! `/api/restify/token-posts` serves the same posts again behind a Sanctum token, as a PHP
//! application's `auth:sanctum` routes are, to measure what checking a token costs.

use std::process::ExitCode;

use app::models::{Post, User};
use laravel::Application;
use laravel::auth::Authenticate;
use laravel::http::Created;
use laravel::http::MiddlewareGroup;
use laravel::model::{CreateBuilder, create};
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::time::Timestamp;
use restify::auth::Sanctum;
use restify::{Action, Field, Repository, Restify, Schema};

/// What a client sends to create a post. Anyone may send it, as the benchmark has no users.
#[laravel::input(fills = Post)]
#[validate(anyone)]
#[derive(Schema)]
pub struct NewPost {
    #[validate(required, max_length(255))]
    pub title: String,
    pub body: Option<String>,
    #[serde(default)]
    #[validate(min_value(0))]
    pub votes: i64,
}

/// The user every created post belongs to. `run.sh` seeds it.
const AUTHOR: i64 = 1;

/// The Restify side: a repository that allows everything and adds nothing.
pub struct BenchPosts;

impl Repository for BenchPosts {
    type Model = Post;
    type Store = NewPost;
    type Update = NewPost;

    /// The attributes the baseline writes, in the same order.
    fn fields() -> Vec<Field<Post>> {
        vec![
            Field::new(Post::body),
            Field::new(Post::created_at),
            Field::new(Post::featured),
            Field::new(Post::published_at),
            Field::new(Post::title),
            Field::new(Post::updated_at),
            Field::new(Post::user_id),
            Field::new(Post::votes),
        ]
    }

    async fn creating(
        create: CreateBuilder<Post>,
        _input: &NewPost,
        _request: &Request,
    ) -> laravel::Result<CreateBuilder<Post>> {
        Ok(create.set(Post::user_id, AUTHOR))
    }

    async fn authorize(_action: Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

/// The Restify side behind a Sanctum token: each request finds the token and its user, and writes
/// the token's `last_used_at` as Sanctum does. `run.sh` seeds the token.
pub struct TokenPosts;

impl Repository for TokenPosts {
    type Model = Post;
    type Store = NewPost;
    type Update = NewPost;

    fn uri_key() -> String {
        "token-posts".to_owned()
    }

    fn fields() -> Vec<Field<Post>> {
        BenchPosts::fields()
    }

    fn middleware() -> MiddlewareGroup {
        MiddlewareGroup::default().with(Authenticate::via::<Sanctum<User>>())
    }

    async fn creating(
        create: CreateBuilder<Post>,
        _input: &NewPost,
        _request: &Request,
    ) -> laravel::Result<CreateBuilder<Post>> {
        Ok(create.set(Post::user_id, AUTHOR))
    }

    async fn authorize(_action: Action, _request: &Request, _post: Option<&Post>) -> laravel::Result<()> {
        Ok(())
    }
}

/// The baseline: what a developer writes without Restify, with typed structs as the framework's
/// guides show, in the same JSON:API shape.
mod plain {
    use serde::Serialize;

    use super::*;

    /// Writes a timestamp as Eloquent does, and so Restify: six decimals of a second.
    fn eloquent<S: serde::Serializer>(at: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&at.strftime("%Y-%m-%dT%H:%M:%S%.6fZ"))
    }

    #[allow(clippy::ref_option, reason = "serde passes the field by reference")]
    fn eloquent_or_null<S: serde::Serializer>(at: &Option<&Timestamp>, serializer: S) -> Result<S::Ok, S::Error> {
        match at {
            Some(at) => eloquent(at, serializer),
            None => serializer.serialize_none(),
        }
    }

    #[derive(Serialize)]
    pub struct Attributes<'a> {
        body: Option<&'a str>,
        #[serde(serialize_with = "eloquent")]
        created_at: &'a Timestamp,
        featured: bool,
        #[serde(serialize_with = "eloquent_or_null")]
        published_at: Option<&'a Timestamp>,
        title: &'a str,
        #[serde(serialize_with = "eloquent")]
        updated_at: &'a Timestamp,
        user_id: i64,
        votes: i64,
    }

    #[derive(Serialize)]
    pub struct Resource<'a> {
        attributes: Attributes<'a>,
        id: String,
        #[serde(rename = "type")]
        kind: &'static str,
        /// Only one post shown on its own has it.
        #[serde(skip_serializing_if = "Option::is_none")]
        meta: Option<Allowed>,
    }

    /// What a post shown on its own says the client may do. The bench's client has no user, and
    /// Restify refuses a guest every flag without asking the policy.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Allowed {
        authorized_to_show: bool,
        authorized_to_store: bool,
        authorized_to_update: bool,
        authorized_to_delete: bool,
    }

    const GUEST: Allowed = Allowed {
        authorized_to_show: false,
        authorized_to_store: false,
        authorized_to_update: false,
        authorized_to_delete: false,
    };

    impl<'a> From<&'a Post> for Resource<'a> {
        fn from(post: &'a Post) -> Self {
            Self {
                attributes: Attributes {
                    body: post.body.as_deref(),
                    created_at: &post.created_at,
                    featured: post.featured,
                    published_at: post.published_at.as_ref(),
                    title: &post.title,
                    updated_at: &post.updated_at,
                    user_id: post.user_id,
                    votes: post.votes,
                },
                id: post.id.to_string(),
                kind: "posts",
                meta: None,
            }
        }
    }

    #[derive(Serialize)]
    pub struct One<'a> {
        data: Resource<'a>,
    }

    /// The links Restify for PHP writes: no `last`, page URLs without the other parameters, and
    /// the list's filters.
    #[derive(Serialize)]
    pub struct Links {
        first: String,
        next: Option<String>,
        path: String,
        prev: Option<String>,
        filters: &'static str,
    }

    #[derive(Serialize)]
    pub struct Meta {
        current_page: u64,
        from: Option<u64>,
        last_page: u64,
        path: String,
        per_page: u64,
        to: Option<u64>,
        total: u64,
    }

    #[derive(Serialize)]
    pub struct Page<'a> {
        data: Vec<Resource<'a>>,
        links: Links,
        meta: Meta,
    }

    #[laravel::query]
    pub struct List {
        #[serde(rename = "perPage")]
        per_page: Option<u64>,
    }

    pub async fn index(Query(list): Query<List>, request: Request) -> laravel::Result<Response> {
        let per_page = list.per_page.unwrap_or(15).clamp(1, 100);
        let page: Paginator<Post> = Post::query().order_by(Post::id.desc()).paginate(per_page).await?;
        let count = page.items().len() as u64;
        let from = (count > 0).then(|| (page.current_page() - 1) * per_page + 1);
        let path = request.url();

        Ok(Json(Page {
            data: page.items().iter().map(Resource::from).collect(),
            links: Links {
                first: page.url(1),
                next: page.next_page_url(),
                path: path.clone(),
                prev: page.previous_page_url(),
                filters: "/api/plain/posts/filters",
            },
            meta: Meta {
                current_page: page.current_page(),
                from,
                last_page: page.last_page(),
                path,
                per_page,
                to: from.map(|from| from + count - 1),
                total: page.total(),
            },
        })
        .into_response())
    }

    /// What Restify answers the token's user, whom the repository's `authorize` allows everything.
    const ALLOWED: Allowed = Allowed {
        authorized_to_show: true,
        authorized_to_store: true,
        authorized_to_update: true,
        authorized_to_delete: true,
    };

    fn one(post: &Post, allowed: Allowed) -> Response {
        Json(One {
            data: Resource {
                meta: Some(allowed),
                ..Resource::from(post)
            },
        })
        .into_response()
    }

    pub async fn show(post: Post) -> Response {
        one(&post, GUEST)
    }

    /// `show` behind the Sanctum guard.
    pub async fn show_with_token(post: Post) -> Response {
        one(&post, ALLOWED)
    }

    pub async fn store(Valid(input): Valid<NewPost>) -> laravel::Result<Response> {
        let post = create!(Post {
            user_id: AUTHOR,
            ..input
        })
        .await?;

        Ok(Created(One {
            data: Resource::from(&post),
        })
        .into_response())
    }
}

/// Restify with both repositories. SQLite's write-ahead log is the `journal_mode=wal` of
/// `DATABASE_URL`, which `run.sh` adds for a `-wal` scenario.
fn restify() -> Restify {
    Restify::new().repository::<BenchPosts>().repository::<TokenPosts>()
}

laravel::db::migrations!(fn migrations = "../example/database/migrations");

fn main() -> ExitCode {
    Application::configure()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(Sanctum::<User>::new());
            providers.add(restify());
        })
        .with_routing(|routing, _| {
            routing.health("/up");
            routing.api(|route| {
                route.get("/plain/posts", plain::index);
                route.post("/plain/posts", plain::store);
                route.get("/plain/posts/{post}", plain::show);
                route.middleware(Authenticate::via::<Sanctum<User>>()).group(|route| {
                    route.get("/plain/token-posts", plain::index);
                    route.post("/plain/token-posts", plain::store);
                    route.get("/plain/token-posts/{post}", plain::show_with_token);
                });
            });
        })
        .run()
}
