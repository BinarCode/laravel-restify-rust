use laravel::model::{MorphTo, MorphType, model, morph};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, Repository, Schema};

use crate::models::{Post, Team, is_admin, php};

/// The models a note can be written on.
#[morph]
pub enum Notable {
    Post(Post),
    Team(Team),
}

/// A short note on a team or a post. Clients create one through its parent, such as
/// `POST /teams/1/notes`, which sets `notable_type` and `notable_id`.
#[model]
pub struct Note {
    pub id: i64,
    pub notable_type: MorphType<Notable>,
    pub notable_id: i64,
    pub body: String,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,

    #[morph_to]
    pub notable: MorphTo<Notable>,
}

/// What a client sends to write a note.
#[laravel::input(fills = Note)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewNote {
    /// The note's text.
    #[validate(required, min_length(2))]
    pub body: String,
}

/// What a client sends to change a note.
#[laravel::input(fills = Note)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditNote {
    /// The note's text.
    #[validate(required, min_length(2))]
    pub body: Sometimes<String>,
}

pub struct NoteRepository;

impl Repository for NoteRepository {
    type Model = Note;
    type Store = NewNote;
    type Update = EditNote;

    /// The parent's columns are shown but no input sets them: a create through the parent does.
    fn fields() -> Vec<Field<Note>> {
        vec![
            Field::computed("notable_type", |note: &Note| note.notable_type.to_string()),
            Field::new(Note::notable_id),
            Field::new(Note::body),
        ]
    }

    /// Anyone reads and writes notes. Admins change and delete them.
    async fn authorize(action: Action, request: &Request, _note: Option<&Note>) -> laravel::Result<()> {
        let allowed = match action {
            Action::AllowRestify | Action::Index | Action::Show | Action::Store => true,
            Action::Update | Action::Delete => is_admin(request).await?,
            _ => false,
        };

        if allowed { Ok(()) } else { Err(laravel::abort(403)) }
    }
}
