//! The profile tool, as Restify for PHP's `ProfileTool`. The provider adds it for the repository
//! that `Restify::profile` names, since only that one knows its model is the user.

use laravel::auth::Authenticatable;
use laravel::model::Model;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Operation, Tool, object, params_of, text};
use crate::definition::definition;
use crate::field::View;
use crate::ops;
use crate::repository::Repository;

/// Returns the profile tool of `R`, or none when `R` keeps out of the MCP server.
pub(crate) fn tools<R: Repository>() -> Vec<Tool>
where
    R::Model: Authenticatable,
{
    if R::MCP.is_none() {
        return Vec::new();
    }
    let definition = definition::<R>();
    let names: Vec<&str> = definition.related.iter().map(|related| related.name).collect();
    let model = R::Model::META.name;

    vec![Tool {
        name: format!("{}-profile-tool", definition.uri_key),
        title: "Profile Tool".to_owned(),
        description: format!(
            "Get the current authenticated user profile including {model} and relationship information."
        ),
        input_schema: object(
            json!({
                "include": text(format!(
                    "Comma-separated list of relationships to include in the response. Available options: {}",
                    names.join(", ")
                )),
            }),
            &[],
        ),
        operation: Operation::Profile,
        repository: definition.uri_key.clone(),
        model,
        key: None,
        destructive: false,
        visible: None,
        call: Box::new(|request, arguments| Box::pin(profile::<R>(request, arguments))),
    }]
}

/// Answers as PHP's tool does: it runs the repository's list with the user's key as `id`. So it
/// lists every user the list shows, unless the repository filters by `id`.
async fn profile<R: Repository>(request: &mut Request, mut arguments: Value) -> laravel::Result<Value>
where
    R::Model: Authenticatable,
{
    let Some(user) = request.user::<R::Model>().await? else {
        return Err(crate::error::no_user());
    };
    arguments["id"] = json!(crate::model::key(&user));

    ops::index::<R>(request, &params_of(&arguments), View::McpIndex).await
}
