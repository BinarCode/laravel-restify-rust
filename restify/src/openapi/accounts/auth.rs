//! The account operations that need the `sanctum` feature: register, login and logout
//! (`Restify::auth`), forgot and reset password (`Restify::password_reset`) and email
//! verification (`Restify::email_verification`).

use serde_json::{Value, json};

use super::{Account, json_body, operation};
use crate::describe::{Listed, require};
use crate::openapi::{Config, reference, response, responses};

impl Config {
    /// Lists register, login and logout, which `Restify::auth` serves for the user repository
    /// `user`. `register` and `login` are the schemas of the inputs their handlers validate.
    pub(crate) fn auth(&mut self, user: String, register: Value, login: Value) {
        self.accounts.push(Account::Auth { user, register, login });
    }

    /// Lists forgot and reset password, which `Restify::password_reset` serves, with the schemas
    /// of their inputs.
    pub(crate) fn password_reset(&mut self, forgot: Value, reset: Value) {
        self.accounts.push(Account::PasswordReset { forgot, reset });
    }

    /// Lists the verify link, which `Restify::email_verification` serves for the user repository
    /// `user`.
    pub(crate) fn email_verification(&mut self, user: String) {
        self.accounts.push(Account::EmailVerification { user });
    }
}

/// Adds the `{field}_confirmation` that Laravel's `confirmed` rule asks for next to `field`.
fn confirmed(mut schema: Value, field: &str) -> Value {
    require(
        &mut schema,
        &format!("{field}_confirmation"),
        json!({ "type": "string", "description": format!("The same {field} again.") }),
        Listed::Last,
    );

    schema
}

/// The answer `{ "message": .. }`.
fn message(description: &str) -> Value {
    json!({ "description": description, "content": { "application/json": { "schema": {
        "type": "object",
        "properties": { "message": { "type": "string" } },
        "required": ["message"],
    } } } })
}

/// The `429` of a route throttled by IP address, with how many tries a minute it allows.
fn throttled(per_minute: u32) -> Value {
    response(
        &format!("More than {per_minute} tries a minute from this IP address. Wait, then try again."),
        "Error",
    )
}

/// The user as the account endpoints answer it: the resource itself, without `data` around it.
/// Its `attributes` refer to the user repository's schema when the document lists that
/// repository.
pub(super) fn shown_user(user: &str, listed: &dyn Fn(&str) -> bool) -> Value {
    let attributes = if listed(user) {
        reference(&format!("{user}.attributes"))
    } else {
        json!({ "type": "object" })
    };

    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "type": { "type": "string" },
            "attributes": attributes,
            "meta": { "type": "object" },
        },
        "required": ["id", "type"],
    })
}

/// The user with a new token in `meta`, as register and login answer.
fn with_token(user: &Value) -> Value {
    let mut user = user.clone();
    user["properties"]["meta"] = json!({
        "type": "object",
        "properties": {
            "token": { "type": "string", "description": "A new Sanctum token. Send it as `Authorization: Bearer <token>`." },
            "expires_in": { "type": ["integer", "null"], "description": "Seconds until the token expires, or `null` when it doesn't." },
        },
        "required": ["token", "expires_in"],
    });
    user["required"] = json!(["id", "type", "meta"]);

    user
}

pub(super) fn register(input: &Value, user: &Value) -> Value {
    operation(
        "register",
        "Register a user",
        json!({
            "description": "Creates a user and logs it in: the answer holds a new token. The email must not belong to another user. Throttled to 6 tries a minute per IP address.",
            "requestBody": json_body(confirmed(input.clone(), "password")),
            "responses": {
                "200": { "description": "The new user, with a token. A column that only gets its database default, such as a flag, shows `null` here.", "content": { "application/json": { "schema": with_token(user) } } },
                "422": response("The input is invalid, or the email belongs to another user.", "ValidationError"),
                "429": throttled(6),
            },
        }),
    )
}

pub(super) fn login(input: &Value, user: &Value) -> Value {
    operation(
        "login",
        "Log in",
        json!({
            "description": "Checks the email and the password, and answers the user with a new token. Throttled to 30 tries a minute per IP address, and 6 a minute per email.",
            "requestBody": json_body(input.clone()),
            "responses": {
                "200": { "description": "The user, with a token.", "content": { "application/json": { "schema": with_token(user) } } },
                "401": response("The email or the password is wrong.", "Error"),
                "422": response("The input is invalid.", "ValidationError"),
                "429": throttled(30),
            },
        }),
    )
}

pub(super) fn logout() -> Value {
    operation(
        "logout",
        "Log out",
        json!({
            "description": "Deletes the token the request was sent with.",
            "responses": responses(json!({ "200": message("Logged out.") }), &["Unauthorized"]),
        }),
    )
}

pub(super) fn forgot_password(input: &Value) -> Value {
    operation(
        "forgotPassword",
        "Email a password reset link",
        json!({
            "description": "Emails a reset link to the user with this email. The answer is the same whether or not a user has the email, so it doesn't tell who has an account. Throttled to 6 tries a minute per IP address.",
            "requestBody": json_body(input.clone()),
            "responses": {
                "200": message("The link was sent, if a user has the email."),
                "422": response("The input is invalid, or `url` points to a host the application doesn't trust.", "ValidationError"),
                "429": throttled(6),
            },
        }),
    )
}

pub(super) fn reset_password(input: &Value) -> Value {
    operation(
        "resetPassword",
        "Reset a password",
        json!({
            "description": "Sets a new password with the token of a reset link, and deletes the user's other tokens. Throttled to 6 tries a minute per IP address.",
            "requestBody": json_body(confirmed(input.clone(), "password")),
            "responses": {
                "200": message("The password changed."),
                "400": response("The email or the token is wrong, or the token expired.", "Error"),
                "422": response("The input is invalid.", "ValidationError"),
                "429": throttled(6),
            },
        }),
    )
}

pub(super) fn verify(user: &Value) -> Value {
    let path = |name: &str, description: &str| json!({ "name": name, "in": "path", "required": true, "description": description, "schema": { "type": "string" } });
    let query = |name: &str, description: &str| json!({ "name": name, "in": "query", "required": true, "description": description, "schema": { "type": "string" } });
    let mut verified = user.clone();
    verified["properties"]["meta"] = json!({
        "type": "object",
        "properties": { "message": { "type": "string" } },
        "required": ["message"],
    });

    operation(
        "verify",
        "Verify a user's email",
        json!({
            "description": "Opens the signed link that register emailed, and marks the email as verified. The link is valid for an hour. When `RESTIFY_USER_VERIFY_URL` is set, every answer is a redirect there instead, with `success` and `message` in its query. Throttled to 6 tries a minute per IP address.",
            "parameters": [
                path("id", "The user's key."),
                path("hash", "The SHA-1 of the user's email."),
                query("expires", "When the link expires, as a Unix timestamp."),
                query("signature", "The link's signature."),
            ],
            "responses": {
                "200": { "description": "The user, with `meta.message`.", "content": { "application/json": { "schema": verified } } },
                "302": { "description": "A redirect to the frontend, when one is set." },
                "403": response("The link was changed, has expired, or was sent for another email.", "Error"),
                "404": response("No user has the key.", "Error"),
                "429": throttled(6),
            },
        }),
    )
}
