//! The errors Restify answers with. Every error the crate itself raises is built here, so the
//! status and the wording of each are decided in one place. The texts are Restify for PHP's, so
//! a client written for PHP reads the same messages.

use laravel::container::Inject;
use laravel::errors::Errors;
use laravel::model::{Model, ModelNotFound};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::registry::Registry;

/// A `422` with every error of a validation, keyed by field.
pub(crate) fn unprocessable(errors: InvalidInput) -> laravel::Error {
    laravel::Error::new(StatusCode::UNPROCESSABLE_ENTITY, errors)
}

/// A `422` about one field or parameter, in the shape of a validation error.
pub(crate) fn invalid(name: &str, message: String) -> laravel::Error {
    unprocessable(InvalidInput::new().with(name, message))
}

/// The `422` of a field that must be sent, with Laravel's text, such as "The id field is
/// required.".
pub(crate) fn required(name: &str) -> laravel::Error {
    invalid(name, format!("The {name} field is required."))
}

/// The `422` of `?group_by=` naming a column the repository doesn't group by, with Restify for
/// PHP's text and the columns it may use.
pub(crate) fn not_groupable(name: &str, allowed: &[&str]) -> laravel::Error {
    laravel::abort_with(
        422,
        format!(
            "The column [{name}] is not allowed for grouping. Allowed columns are: {}",
            allowed.join(", ")
        ),
    )
}

/// The `401` of a login whose email or password is wrong.
#[cfg(feature = "sanctum")]
pub(crate) fn invalid_credentials() -> laravel::Error {
    laravel::abort_with(401, "Invalid credentials.")
}

/// The `400` of a password reset whose email or token is wrong, with Restify for PHP's text.
#[cfg(feature = "sanctum")]
pub(crate) fn invalid_reset_token() -> laravel::Error {
    laravel::abort_with(400, "Provided invalid token.")
}

/// The `401` of the MCP profile tool called without a logged-in user, with PHP's text.
#[cfg(feature = "mcp")]
pub(crate) fn no_user() -> laravel::Error {
    laravel::abort_with(401, "No authenticated user found")
}

/// The `404` of an action or getter that no operation listed for the request has. PHP's text,
/// such as "Action not found.", so it doesn't say which keys exist. `word` is `action` or
/// `getter`.
pub(crate) fn custom_not_found(word: &str) -> laravel::Error {
    not_found(format!("{} not found.", word.upper_first()))
}

/// The `403` of an action or getter whose `can_see` hides it from the request.
pub(crate) fn custom_hidden(word: &str) -> laravel::Error {
    laravel::abort_with(403, format!("You don't have permission to run this {word}."))
}

/// The `403` of an action or getter whose `can_run` refuses the request.
pub(crate) fn custom_refused(word: &str) -> laravel::Error {
    laravel::abort_with(403, format!("Not authorized to run this {word}."))
}

/// The `400` of a create through a parent, such as `POST /posts/1/tags`, whose relationship can't
/// put the parent's key on the new row.
pub(crate) fn not_creatable(related: &str, parent: &str) -> laravel::Error {
    laravel::abort_with(
        400,
        format!(
            "Creating [{related}] through [{parent}] is only supported for has-one and has-many relations. Use the attach endpoint for many-to-many relations."
        ),
    )
}

/// The `403` of a relationship to one model that the related repository refuses to show.
pub(crate) fn relationship_hidden(relationship: &str, repository: &str) -> laravel::Error {
    laravel::abort_with(
        403,
        format!(
            "You are not authorized to see the {relationship} relationship: the {repository} repository refuses to show it. Check what its `authorize` answers for `Action::Show`."
        ),
    )
}

/// The error that stops an application from starting: a repository declared wrongly. `problem`
/// says what and how to fix it.
pub(crate) fn startup(problem: String) -> laravel::Error {
    laravel::abort_with(500, problem)
}

/// The startup error of two repositories with the same `uri_key`.
pub(crate) fn duplicate_uri_key(uri_key: &str) -> laravel::Error {
    startup(format!(
        "Two Restify repositories are both named `{uri_key}`. Give one of them another name by overriding `Repository::uri_key`."
    ))
}

/// The `403` of a request that may not do what it asked, with Laravel's text.
pub(crate) fn forbidden() -> laravel::Error {
    laravel::abort_with(403, "This action is unauthorized.")
}

/// The `403` of a request that may not use the repository at all: its `AllowRestify` was refused.
pub(crate) fn not_allowed(uri_key: &str) -> laravel::Error {
    laravel::abort_with(
        403,
        format!("Unauthorized to view repository {uri_key}. Check \"allowRestify\" policy."),
    )
}

/// The `403` of a request to a repository's path under the provider's prefix when the repository
/// is served under its own `prefix`. `uri` is the path and query the client sent.
pub(crate) fn route_unauthorized(uri: &str) -> laravel::Error {
    laravel::abort_with(403, format!("Unauthorized to use the route {uri}. Check prefix."))
}

/// The `403` of a create that was refused.
pub(crate) fn store_refused() -> laravel::Error {
    laravel::abort_with(403, "Unauthorized to store.")
}

/// The `403` of a bulk create that was refused.
pub(crate) fn store_bulk_refused() -> laravel::Error {
    laravel::abort_with(403, "Unauthorized to store bulk.")
}

/// The `403` of an attach that was refused. `related` and `parent` are the models' names, where
/// Restify for PHP writes their classes.
pub(crate) fn attach_refused(related: &str, parent: &str) -> laravel::Error {
    laravel::abort_with(
        403,
        format!("You cannot attach model:{related}, to the model:{parent}, check your permissions."),
    )
}

/// The `403` of a sync that was refused, with Restify for PHP's text.
pub(crate) fn sync_refused(parent: &str) -> laravel::Error {
    laravel::abort_with(
        403,
        format!("You cannot sync key to the model:{parent}, check your permissions."),
    )
}

/// The `400` of an attach, detach or sync whose relationship the parent's repository doesn't
/// declare with `Related::many`, or the request may not use. The text is Restify for PHP's.
pub(crate) fn not_many(name: &str, repository: &str) -> laravel::Error {
    laravel::abort_with(
        400,
        format!(
            "Missing BelongsToMany or MorphToMany related for [{name}]. This relationship should be in the related of the [{repository}] class. Or you are not authorized to use that repository (see `allowRestify` policy method)."
        ),
    )
}

/// The `403` of a nested route, such as `/posts/1/tags`, whose relationship the parent's
/// repository doesn't show through a repository, or the request may not use.
pub(crate) fn not_nested(parent: &str) -> laravel::Error {
    laravel::abort_with(
        403,
        format!("Eager field missing from the parent [{parent}] related fields."),
    )
}

/// The `422` of advanced filters that can't be read: `?filters=` that isn't a base64-encoded JSON
/// list, or a body's `filters` that isn't a list. It is a `422`, like a column `?group_by=` may not
/// use, in the shape of a validation error so that an MCP tool's result shows the message too.
/// Restify for PHP answers both with a `500`, which is a PHP bug.
pub(crate) fn malformed_filters(in_body: bool) -> laravel::Error {
    let message = if in_body {
        "The body's `filters` must be a JSON list such as [{\"key\": \"status\", \"value\": \"draft\"}]."
    } else {
        "`filters` must be a JSON list encoded in base64, such as btoa(JSON.stringify([{\"key\": \"status\", \"value\": \"draft\"}]))."
    };

    invalid("filters", message.to_owned())
}

/// A `404` that says what wasn't found.
pub(crate) fn not_found(message: String) -> laravel::Error {
    laravel::abort_with(404, message)
}

/// The `404` of a key that matches no row of the model, or can't be a key of it.
pub(crate) fn model_not_found<M: Model>() -> laravel::Error {
    ModelNotFound {
        model: M::META.name,
        key: None,
    }
    .into()
}

/// Answers a path under Restify's prefix that no route serves with a `404`. A path whose first
/// segment names no repository says so: `Repository widgets not found.`, the text of Restify for
/// PHP's exception. PHP answers that path with a `500`, which is a PHP bug. Any other path gets
/// Laravel's text.
pub(crate) async fn fallback(registry: Inject<Registry>, request: Request) -> laravel::Result<()> {
    let path = request.uri().path();
    let name = path
        .strip_prefix(registry.prefix.as_str())
        .unwrap_or(path)
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();

    if registry
        .repositories
        .iter()
        .any(|repository| repository.uri_key == name)
    {
        return Err(not_found(format!(
            "The route {} could not be found.",
            path.trim_start_matches('/')
        )));
    }

    Err(not_found(format!("Repository {name} not found.")))
}

/// Answers a path under a repository's own `prefix` that no route serves, with Laravel's text.
pub(crate) async fn route_not_found(request: Request) -> laravel::Result<()> {
    Err(not_found(format!(
        "The route {} could not be found.",
        request.uri().path().trim_start_matches('/')
    )))
}

/// Renders the framework's errors under Restify's `prefixes` with the texts of Restify for PHP:
/// the provider's, and those of repositories served under their own. Only a missing model needs
/// it: Laravel's `401` and `403` texts are already the framework's.
pub(crate) fn render(errors: &mut Errors, prefixes: Vec<String>) {
    errors.render(move |error: &ModelNotFound, request, status| {
        let path = request.uri().path();
        if !prefixes.iter().any(|prefix| path.starts_with(prefix.as_str())) || !request.wants_json() {
            return None;
        }
        let message = format!("No query results for model [{}].", error.model);

        Some((status, Json(json!({ "message": message }))))
    });
}
