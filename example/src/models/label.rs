use laravel::http::{MiddlewareGroup, Next, Response, middleware};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, Repository, Schema};

use crate::models::{is_admin, php};

/// The rows of `tags` again, with their own repository: anyone reads labels, guests included, and
/// only admins change them.
#[model(table = "tags")]
pub struct Label {
    pub id: i64,
    pub name: String,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,
}

/// What a client sends to create a label.
#[laravel::input(fills = Label)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewLabel {
    /// The label's name.
    #[validate(required, max_length(50))]
    pub name: String,
}

/// What a client sends to rename a label.
#[laravel::input(fills = Label)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditLabel {
    /// The label's name.
    #[validate(required, max_length(50))]
    pub name: Sometimes<String>,
}

/// Refuses a request that carries the `x-locked` header.
#[middleware]
pub async fn refuse_locked_requests(request: Request, next: Next) -> laravel::Result<Response> {
    if request.header("x-locked").is_some() {
        return Err(laravel::abort_with(423, "The labels are locked."));
    }

    Ok(next.run(request).await)
}

pub struct LabelRepository;

impl Repository for LabelRepository {
    type Model = Label;
    type Store = NewLabel;
    type Update = EditLabel;

    /// The list, the show and the getters answer guests too.
    const PUBLIC: bool = true;

    fn uri_key() -> String {
        "labels".to_owned()
    }

    fn fields() -> Vec<Field<Label>> {
        vec![Field::new(Label::name)]
    }

    fn middleware() -> MiddlewareGroup {
        MiddlewareGroup::default().with(refuse_locked_requests)
    }

    /// Anyone reads labels. Only an admin creates, changes or deletes one.
    async fn authorize(action: Action, request: &Request, _label: Option<&Label>) -> laravel::Result<()> {
        match action {
            Action::AllowRestify | Action::Index | Action::Show => Ok(()),
            Action::Store | Action::Update | Action::Delete if is_admin(request).await? => Ok(()),
            _ => Err(laravel::abort(403)),
        }
    }
}
