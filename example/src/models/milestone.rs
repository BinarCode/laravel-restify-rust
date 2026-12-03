use laravel::model::{HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::{DatabaseRules, Rule, Rules, Sometimes, ValidatesRequest};
use restify::{Action, Field, McpTools, Related, Repository, Schema};

use crate::models::{Task, TaskRepository, php};

/// A milestone, due on a calendar day: `due_on` is a `date` column. Its key is `u64`, as a new
/// Laravel for Rust application writes it.
#[model]
pub struct Milestone {
    pub id: u64,
    pub title: String,
    pub due_on: Option<Date>,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,

    #[has_many]
    pub tasks: HasMany<Task>,
}

/// What a client sends to create a milestone.
#[laravel::input(fills = Milestone)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewMilestone {
    /// The milestone's title, which no other milestone has.
    #[validate(required, max_length(255), unique(Milestone::title))]
    pub title: String,
    /// The day it is due, such as `2026-11-20`.
    #[validate(invalid = "The :attribute field must be a valid date.")]
    pub due_on: Option<Date>,
}

/// What a client sends to change a milestone.
#[laravel::input(fills = Milestone)]
#[derive(Schema)]
pub struct EditMilestone {
    /// The milestone's title, which no other milestone has.
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    /// The day it is due. Send `null` to clear it.
    #[validate(invalid = "The :attribute field must be a valid date.")]
    pub due_on: Sometimes<Option<Date>>,
}

impl ValidatesRequest for EditMilestone {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        request.authenticated().await
    }

    /// The title is unique, but the milestone being changed keeps its own: `restify::updating`
    /// is that milestone, for the endpoint and the MCP tool alike.
    async fn rules(&self, request: &Request, rules: Rules) -> laravel::Result<Rules> {
        let changed = restify::updating::<Milestone>(request).map(|milestone| milestone.id);

        Ok(rules.field("title", [Rule::unique(Milestone::title).ignore(changed)]))
    }
}

/// Milestones, which any logged-in user reads and changes. The app doesn't serve it: a test adds
/// it with `app::testing::configure_with(app::restify().repository::<MilestoneRepository>())`.
pub struct MilestoneRepository;

impl Repository for MilestoneRepository {
    type Model = Milestone;
    type Store = NewMilestone;
    type Update = EditMilestone;

    const MCP: Option<McpTools> = Some(McpTools::ALL);

    fn uri_key() -> String {
        "milestones".to_owned()
    }

    fn fields() -> Vec<Field<Milestone>> {
        vec![
            Field::new(Milestone::title).searchable(),
            Field::new(Milestone::due_on).matchable().sortable(),
        ]
    }

    fn related() -> Vec<Related<Milestone>> {
        vec![Related::through::<TaskRepository>(Milestone::tasks, |milestone| {
            &milestone.tasks
        })]
    }

    async fn authorize(_action: Action, _request: &Request, _milestone: Option<&Milestone>) -> laravel::Result<()> {
        Ok(())
    }
}
