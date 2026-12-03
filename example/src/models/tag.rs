use laravel::model::{BelongsToMany, join_row, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, Related, Repository, Schema};

use crate::models::{Post, is_admin, php};

/// A label on posts, such as `rust`. Admins manage tags.
#[model]
pub struct Tag {
    pub id: i64,
    pub name: String,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub posts: BelongsToMany<Post, PostTag>,
}

/// A row of `post_tag`: where the tag appears among the post's tags.
#[join_row]
pub struct PostTag {
    #[default]
    pub position: i64,
}

/// What a client sends to create a tag.
#[laravel::input(fills = Tag)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewTag {
    /// The tag's name, which no other tag has.
    #[validate(required, max_length(50), unique(Tag::name))]
    pub name: String,
}

/// What a client sends to rename a tag.
#[laravel::input(fills = Tag)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditTag {
    /// The tag's name, which no other tag has.
    #[validate(required, max_length(50), unique(Tag::name))]
    pub name: Sometimes<String>,
}

pub struct TagRepository;

impl Repository for TagRepository {
    type Model = Tag;
    type Store = NewTag;
    type Update = EditTag;

    fn fields() -> Vec<Field<Tag>> {
        vec![Field::new(Tag::name).searchable()]
    }

    fn related() -> Vec<Related<Tag>> {
        vec![Related::raw(Tag::posts)]
    }

    /// Only an admin may use the repository at all, and an admin may do everything.
    async fn authorize(action: Action, request: &Request, _tag: Option<&Tag>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify if !is_admin(request).await? => Err(laravel::abort(403)),
            Action::AllowRestify | Action::Index | Action::Show | Action::Store | Action::Update | Action::Delete => {
                Ok(())
            }
            _ => Err(laravel::abort(403)),
        }
    }
}

/// The global search shows the key as the title, as Restify for PHP does by default.
impl restify::GlobalSearch for TagRepository {}
