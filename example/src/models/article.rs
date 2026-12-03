use laravel::db::{self, Builder, IntoExpr, col};
use laravel::model::Column;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::{Rule, Rules};
use restify::{Action, Field, Filter, Repository, Scope};
use serde_json::{Map, Value, json};

use crate::models::{EditPost, NewPost, Post, PostPolicy, is_admin, php};

/// A second repository over the posts, with advanced filters, a filter and a sort that aren't
/// columns, the author's name as a search and a sort, and grouping. It isn't in the global search.
pub struct ArticleRepository;

impl Repository for ArticleRepository {
    type Model = Post;
    type Store = NewPost;
    type Update = EditPost;

    fn uri_key() -> String {
        "articles".to_owned()
    }

    fn fields() -> Vec<Field<Post>> {
        vec![
            Field::query_only(Post::id).groupable(),
            Field::new(Post::title).searchable().sortable(),
            Field::new(Post::votes).matchable().sortable(),
            Field::new(Post::user_id).groupable(),
        ]
    }

    fn scopes() -> Vec<Scope<Post>> {
        vec![
            // `?popular=true` keeps the posts with at least 20 votes; `false` and `-popular` the others.
            Scope::matching("popular", |posts, value, negated| {
                if (value != "false") != negated {
                    posts.filter(Post::votes.ge(20))
                } else {
                    posts.filter(Post::votes.lt(20))
                }
            }),
            Scope::sorting("comments_count", |posts, descending| {
                let comments = db::table("comments")
                    .select([col("*").count()])
                    .filter(col("comments.post_id").eq(col("posts.id")));
                posts.order_by(if descending { comments.desc() } else { comments.asc() })
            }),
            // The author's name, as Restify for PHP's `BelongsTo::make('user')->sortable('name')`
            // and `->searchable('name')` name and search it.
            Scope::sorting("users.attributes.name", |posts, descending| {
                let name = author_name();
                posts.order_by(if descending { name.desc() } else { name.asc() })
            }),
            Scope::searching("user", |term| author_name().into_expr().like(format!("%{term}%"))),
            Scope::advanced(
                Filter::boolean("featureds", |posts, value, _| {
                    posts.filter(Post::featured.eq(truthy(value.get("featured"))))
                })
                .title("Featured Filter")
                .option("Featured", "featured")
                .rules(
                    json!({ "featured": ["required", "boolean"] }),
                    Rules::new().field("featured", [Rule::required(), Rule::custom(php::Boolean)]),
                ),
            ),
            Scope::advanced(
                Filter::select("status", |posts, value, _| match value.as_str() {
                    Some("published") => posts.filter(Post::published_at.is_not_null()),
                    Some("draft") => posts.filter(Post::published_at.is_null()),
                    _ => posts,
                })
                .title("Status")
                .description("Published or draft posts.")
                .option("Published", "published")
                .option("Draft", "draft"),
            ),
            Scope::advanced(
                Filter::timestamp("published-after", |posts, value, _| {
                    match value.as_str().and_then(|day| day.parse::<Date>().ok()) {
                        Some(day) => posts.filter(Post::published_at.expr().date().gt(day)),
                        None => posts,
                    }
                })
                .title("Published After Filter")
                .placeholder("YYYY-MM-DD"),
            ),
            Scope::advanced(
                Filter::multiselect("authors", |posts, value, _| {
                    let ids: Vec<i64> = match value {
                        Value::Array(ids) => ids.iter().filter_map(Value::as_i64).collect(),
                        other => other.as_i64().into_iter().collect(),
                    };
                    posts.filter(Post::user_id.is_in(ids))
                })
                .title("Authors Filter")
                .option("Ada Admin", 1)
                .option("Bob Writer", 2)
                .can_see(is_admin),
            ),
            Scope::advanced(
                Filter::value("votes", votes_compared)
                    .title("Votes Filter")
                    .meta("operators", [">=", "<=", "="]),
            ),
        ]
    }

    fn soft_deletes() -> Option<Column<Post, Option<Timestamp>>> {
        Some(Post::deleted_at)
    }

    async fn authorize(action: Action, request: &Request, post: Option<&Post>) -> laravel::Result<()> {
        match (action, post) {
            (Action::AllowRestify | Action::Index, _) => Ok(()),
            (Action::Show, Some(post)) => request.authorize(PostPolicy::show, post).await,
            _ => Err(laravel::abort(403)),
        }
    }
}

/// The name of the post's author, as a subquery.
fn author_name() -> db::Builder {
    db::table("users")
        .select([col("users.name")])
        .filter(col("users.id").eq(col("posts.user_id")))
        .limit(1)
}

/// The votes compared with the payload's `operator`, `>=` unless it is `<=` or `=`.
fn votes_compared(posts: Builder<Post>, value: &Value, rest: &Map<String, Value>) -> Builder<Post> {
    let votes = value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .unwrap_or_default();

    match rest.get("operator").and_then(Value::as_str) {
        Some("<=") => posts.filter(Post::votes.le(votes)),
        Some("=") => posts.filter(Post::votes.eq(votes)),
        _ => posts.filter(Post::votes.ge(votes)),
    }
}

/// Whether a JSON value is true as PHP's `(bool)` reads it.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty() && text != "0",
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(_)) => true,
        Some(Value::Null) | None => false,
    }
}
