use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use restify::{Action, Field, MatchKind, McpTools, Related, Repository, Schema};

use crate::models::php;
use crate::models::{Milestone, MilestoneRepository, User};

/// A task in a milestone. Its keys are `u64`, as a new Laravel for Rust application writes them.
#[model]
pub struct Task {
    pub id: u64,
    pub milestone_id: u64,
    pub title: String,
    /// The hours the task should take.
    pub estimate: Option<u32>,
    #[serde(serialize_with = "php::timestamp")]
    pub created_at: Timestamp,
    #[serde(serialize_with = "php::timestamp")]
    pub updated_at: Timestamp,

    #[belongs_to]
    pub milestone: BelongsTo<Milestone>,
}

pub struct TaskPolicy;

#[policy]
impl TaskPolicy {
    /// Anyone may change a task until its milestone is past due. After that, only an admin may.
    /// It reads the milestone from the database, so it is `async`. The admin check comes first:
    /// an admin's request never loads the milestone.
    pub async fn update(user: &User, task: &Task) -> laravel::Result<bool> {
        if user.is_admin {
            return Ok(true);
        }
        let milestone = Milestone::find_or_fail(task.milestone_id).await?;

        Ok(milestone.due_on.is_none_or(|day| day >= laravel::time::today()))
    }
}

/// What a client sends to create a task.
#[laravel::input(fills = Task)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct NewTask {
    /// The id of the milestone the task is in.
    #[validate(required, exists(Milestone::id))]
    pub milestone_id: u64,
    /// The task's title.
    #[validate(required, max_length(255))]
    pub title: String,
    /// The hours the task should take.
    pub estimate: Option<u32>,
}

/// What a client sends to change a task.
#[laravel::input(fills = Task)]
#[validate(authenticated)]
#[derive(Schema)]
pub struct EditTask {
    /// The task's title.
    #[validate(required, max_length(255))]
    pub title: Sometimes<String>,
    /// The hours the task should take. Send `null` to clear it.
    pub estimate: Sometimes<Option<u32>>,
}

/// Tasks, which any logged-in user reads and changes, until the task's milestone is past due
/// (`TaskPolicy::update`). The app doesn't serve it: a test adds it with
/// `app::testing::configure_with(app::restify().repository::<TaskRepository>())`.
pub struct TaskRepository;

impl Repository for TaskRepository {
    type Model = Task;
    type Store = NewTask;
    type Update = EditTask;

    const MCP: Option<McpTools> = Some(McpTools::ALL);

    fn uri_key() -> String {
        "tasks".to_owned()
    }

    fn fields() -> Vec<Field<Task>> {
        vec![
            Field::query_only(Task::id).searchable().matchable().sortable(),
            Field::new(Task::milestone_id).matchable().sortable(),
            Field::new(Task::title).searchable(),
            Field::new(Task::estimate).matchable_as(MatchKind::Between),
        ]
    }

    fn related() -> Vec<Related<Task>> {
        vec![Related::through::<MilestoneRepository>(Task::milestone, |task| {
            &task.milestone
        })]
    }

    async fn authorize(action: Action, request: &Request, task: Option<&Task>) -> laravel::Result<()> {
        match (action, task) {
            (Action::Update, Some(task)) => request.authorize(TaskPolicy::update, task).await,
            _ => Ok(()),
        }
    }
}
