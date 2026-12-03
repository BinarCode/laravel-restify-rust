use laravel::model::{BelongsToMany, MorphKey, MorphMany, MorphToMany, join_row, model, morph};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{Rule, Sometimes};
use restify::{Action, Field, Pivot, Related, Repository, Schema};

use crate::models::{Note, NoteRepository, Tag, TagRepository, User, UserRepository, is_admin, php};

/// A group of users. Each member has a role on the team, kept in `team_user`.
#[model]
pub struct Team {
    pub id: i64,
    pub name: String,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,

    #[belongs_to_many]
    pub users: BelongsToMany<User, TeamUser>,
    #[morph_to_many(Tagging::taggable)]
    pub tags: MorphToMany<Tag>,
    #[morph_many(Note::notable)]
    pub notes: MorphMany<Note>,
}

/// A row of `team_user`: the member's role on the team.
#[join_row]
pub struct TeamUser {
    /// `owner` or `member`. The column's default is `member`.
    #[default]
    pub role: String,
}

/// The models a tag can be put on, through `taggables`.
#[morph]
pub enum Taggable {
    Team(Team),
}

/// A row of `taggables`: which model the tag is on.
#[join_row(table = "taggables")]
pub struct Tagging {
    pub taggable: MorphKey<Taggable>,
}

/// What a client sends to create a team.
#[laravel::input(fills = Team)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewTeam {
    /// The team's name.
    #[validate(required, max_length(50))]
    pub name: String,
}

/// What a client sends to rename a team.
#[laravel::input(fills = Team)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditTeam {
    /// The team's name.
    #[validate(required, max_length(50))]
    pub name: Sometimes<String>,
}

pub struct TeamRepository;

impl Repository for TeamRepository {
    type Model = Team;
    type Store = NewTeam;
    type Update = EditTeam;

    /// A team shown on its own lists two of its members, unless the client asks for more.
    const RELATABLE_PER_PAGE: u64 = 2;

    fn fields() -> Vec<Field<Team>> {
        vec![Field::new(Team::name)]
    }

    fn related() -> Vec<Related<Team>> {
        vec![
            Related::many::<UserRepository>(Team::users, |team| &team.users)
                .pivot(Pivot::new(TeamUser::role).rules([Rule::required(), Rule::one_of(["owner", "member"])])),
            Related::many::<TagRepository>(Team::tags, |team| &team.tags),
            Related::through::<NoteRepository>(Team::notes, |team| &team.notes),
        ]
    }

    /// Anyone reads teams. Admins change them. A user may add themselves to a team, and an admin
    /// may add anyone. Only admins remove members, replace the member list, or tag a team. Nobody
    /// may replace a team's tags.
    async fn authorize(action: Action, request: &Request, _team: Option<&Team>) -> laravel::Result<()> {
        let allowed = match action {
            Action::AllowRestify | Action::Index | Action::Show | Action::Store => true,
            Action::Attach("users") => {
                let user: User = request.user().await?.or_abort(401)?;
                let joins_alone = restify::relating::<User>(request)
                    .iter()
                    .all(|member| member.id == user.id);
                user.is_admin || joins_alone
            }
            Action::Update
            | Action::Delete
            | Action::Detach("users")
            | Action::Sync("users")
            | Action::Attach("tags")
            | Action::Detach("tags") => is_admin(request).await?,
            _ => false,
        };

        if allowed { Ok(()) } else { Err(laravel::abort(403)) }
    }
}
