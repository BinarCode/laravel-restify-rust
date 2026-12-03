//! The operations of the account endpoints, which belong to no repository: register, login and
//! logout (`Restify::auth`), forgot and reset password (`Restify::password_reset`) and email
//! verification (`Restify::email_verification`), all directly under `/api`, and the profile
//! (`Restify::profile`), under the prefix.
//!
//! The provider records each family it serves with the schemas of the input structs its handlers
//! validate, so the document shows exactly what those handlers accept.

#[cfg(feature = "sanctum")]
mod auth;

use serde_json::{Value, json};

#[cfg(feature = "sanctum")]
use self::auth::{forgot_password, login, logout, register, reset_password, shown_user, verify};
use super::{Operation, reference, responses};

/// The tag of every account operation.
pub(super) const TAG: &str = "accounts";

/// One family of account endpoints the provider serves. `user` is the `uri_key` of the user
/// repository that answers it.
#[derive(Clone, Debug)]
pub(crate) enum Account {
    /// Register, login and logout, with the schemas of their inputs.
    #[cfg(feature = "sanctum")]
    Auth {
        user: String,
        register: Value,
        login: Value,
    },
    /// Forgot and reset password, with the schemas of their inputs.
    #[cfg(feature = "sanctum")]
    PasswordReset { forgot: Value, reset: Value },
    /// The verify link that register emails.
    #[cfg(feature = "sanctum")]
    EmailVerification { user: String },
    /// The logged-in user's own record, with the schema of its update.
    Profile { user: String, update: Value },
}

/// Returns the operations of every account family the provider serves. `prefix` is Restify's,
/// such as `/api/restify`, and `listed` says whether a repository is in the document, so its
/// schemas may be referred to.
pub(super) fn operations(prefix: &str, accounts: &[Account], listed: &dyn Fn(&str) -> bool) -> Vec<Operation> {
    let mut operations = Vec::new();

    for account in accounts {
        match account {
            #[cfg(feature = "sanctum")]
            Account::Auth { user, register, login } => {
                // Register answers the new model as it was built, before the database filled its
                // defaults, so a column with a default shows `null` there, as in Restify for PHP.
                // Its attributes can't promise the user repository's schema.
                let registered = shown_user(user, &|_| false);
                let user = shown_user(user, listed);
                operations.push((
                    "/api/register".to_owned(),
                    "post",
                    self::register(register, &registered),
                ));
                operations.push(("/api/login".to_owned(), "post", self::login(login, &user)));
                operations.push(("/api/logout".to_owned(), "post", logout()));
            }
            #[cfg(feature = "sanctum")]
            Account::PasswordReset { forgot, reset } => {
                operations.push(("/api/forgotPassword".to_owned(), "post", forgot_password(forgot)));
                operations.push(("/api/resetPassword".to_owned(), "post", reset_password(reset)));
            }
            #[cfg(feature = "sanctum")]
            Account::EmailVerification { user } => {
                let user = shown_user(user, listed);
                operations.push(("/api/verify/{id}/{hash}".to_owned(), "post", verify(&user)));
            }
            Account::Profile { user, update } => {
                let path = format!("{prefix}/profile");
                operations.push((path.clone(), "get", profile_show(user, listed)));
                operations.push((path, "put", profile_update(user, update, listed)));
            }
        }
    }

    operations
}

/// An account operation: its id, its tag, its summary and the rest.
fn operation(id: &str, summary: &str, mut operation: Value) -> Value {
    operation["operationId"] = json!(id);
    operation["tags"] = json!([TAG]);
    operation["summary"] = json!(summary);

    operation
}

/// A JSON body with this schema.
fn json_body(schema: Value) -> Value {
    json!({ "required": true, "content": { "application/json": { "schema": schema } } })
}

/// The user's record as its repository's show answers it, when the document lists that
/// repository.
fn document_of(user: &str, listed: &dyn Fn(&str) -> bool) -> Value {
    if listed(user) {
        reference(&format!("{user}.document"))
    } else {
        json!({ "type": "object", "properties": { "data": { "type": "object" } }, "required": ["data"] })
    }
}

fn profile_show(user: &str, listed: &dyn Fn(&str) -> bool) -> Value {
    operation(
        "profile.show",
        "Show the logged-in user",
        json!({
            "description": format!("Shows the logged-in user as `GET /{user}/{{id}}` does, after the user repository's middleware."),
            "responses": responses(
                json!({ "200": { "description": "The user.", "content": { "application/json": { "schema": document_of(user, listed) } } } }),
                &["Unauthorized", "Forbidden"],
            ),
        }),
    )
}

fn profile_update(user: &str, update: &Value, listed: &dyn Fn(&str) -> bool) -> Value {
    let input = if listed(user) {
        reference(&format!("{user}.update"))
    } else {
        update.clone()
    };

    operation(
        "profile.update",
        "Update the logged-in user",
        json!({
            "description": format!("Changes the logged-in user as `PUT /{user}/{{id}}` does: a field with a `required` rule must be sent. `POST` on the same path does the same."),
            "requestBody": json_body(input),
            "responses": responses(
                json!({ "200": { "description": "The changed user.", "content": { "application/json": { "schema": document_of(user, listed) } } } }),
                &["Unauthorized", "Forbidden", "UnprocessableEntity"],
            ),
        }),
    )
}
