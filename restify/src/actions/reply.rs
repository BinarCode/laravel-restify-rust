//! What an action or getter answers.

use laravel::prelude::*;
use serde_json::{Value, json};

/// What an action or getter answers: a status and a JSON body. The endpoint sends both, and the
/// MCP tool returns the body.
///
/// The constructors are Restify for PHP's helpers:
///
/// | PHP | Rust | Body |
/// | --- | --- | --- |
/// | `ok()` | `Reply::ok()` | `[]` |
/// | `ok('Post published.')` | `Reply::message("Post published.")` | `{ "message": "Post published." }` |
/// | `data($value)` | `Reply::data(value)` | `{ "data": value }` |
/// | `response()->json($body, 201)` | `Reply::json(body).status(StatusCode::CREATED)` | `body` |
#[derive(Clone, Debug)]
pub struct Reply {
    pub(crate) status: StatusCode,
    pub(crate) body: Value,
}

impl Reply {
    /// Answers `200` with `[]`, as PHP's `ok()` does.
    #[must_use]
    pub fn ok() -> Self {
        Self::json(json!([]))
    }

    /// Answers `200` with `{ "message": text }`, as PHP's `ok($message)` does.
    #[must_use]
    pub fn message(text: impl Into<String>) -> Self {
        Self::json(json!({ "message": text.into() }))
    }

    /// Answers `200` with `{ "data": value }`, as PHP's `data($value)` does.
    #[must_use]
    pub fn data(value: Value) -> Self {
        Self::json(json!({ "data": value }))
    }

    /// Answers `200` with `body` as it is.
    #[must_use]
    pub fn json(body: Value) -> Self {
        Self {
            status: StatusCode::OK,
            body,
        }
    }

    /// Answers with another status, such as `StatusCode::ACCEPTED`.
    #[must_use]
    pub fn status(mut self, status: StatusCode) -> Self {
        self.status = status;
        self
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}
