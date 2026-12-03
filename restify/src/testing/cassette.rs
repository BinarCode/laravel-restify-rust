//! A cassette: the recording of what PHP Restify answered, step by step, and the divergences
//! a replay accepts.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A recording of what PHP Restify answered to a list of requests.
///
/// Read one with [`Cassette::from_json`]. The format is described in the oracle's `README.md`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Cassette {
    /// The version of the cassette format. This module reads version 1.
    pub version: u32,
    /// The scenario's name, such as `envelope`. [`Divergence::scenario`] refers to it.
    pub scenario: String,
    /// The seed the recording started from, such as `blog`, or `None` when it ran on an existing database.
    pub seed: Option<String>,
    /// The instant the clock was frozen at while recording. [`replay`](super::replay) freezes the
    /// application's clock there too.
    pub now: Timestamp,
    /// What the recording's database looked like, when it was recorded from an application's own database with
    /// `php artisan restify:record`. [`replay`](super::replay) compares it with the test's database and warns
    /// when they differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<RecordedDatabase>,
    /// The configuration values the recording set in PHP, such as another `restify.auth.user_model`. Replay doesn't
    /// read them: the test sets the application up the same way.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub config: Map<String, Value>,
    /// The requests, in the order they were sent, with what PHP answered.
    pub steps: Vec<Step>,
    /// The folder that the paths of the steps' files start from. [`Cassette::with_files`] sets it.
    #[serde(skip)]
    pub files: Option<PathBuf>,
}

/// The database a cassette was recorded on: its driver and, for each table the recording read, its columns (sorted)
/// and its number of rows.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[non_exhaustive]
pub struct RecordedDatabase {
    /// Laravel's name of the driver: `sqlite`, `mysql`, `mariadb` or `pgsql`.
    pub driver: String,
    /// The tables, by name.
    #[serde(default)]
    pub tables: BTreeMap<String, RecordedTable>,
}

/// One table of a [`RecordedDatabase`].
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[non_exhaustive]
pub struct RecordedTable {
    /// The table's columns, sorted by name.
    #[serde(default)]
    pub columns: Vec<String>,
    /// How many rows the table had.
    #[serde(default)]
    pub rows: u64,
}

impl Cassette {
    /// Reads a cassette from its JSON.
    ///
    /// # Errors
    ///
    /// Returns an error when the JSON is not a cassette, or is a version this module does not read.
    pub fn from_json(json: &str) -> laravel::Result<Self> {
        let cassette: Self = serde_json::from_str(json)
            .map_err(|error| laravel::Error::msg(format!("The cassette is not valid: {error}.")))?;

        if cassette.version != 1 {
            return Err(laravel::Error::msg(format!(
                "The cassette `{}` has format version {}, and this version of Restify reads version 1. Record it \
                 again with the PHP package this crate's version matches.",
                cassette.scenario, cassette.version
            )));
        }

        Ok(cassette)
    }

    /// Reads the files the steps upload from `folder`: the folder of the scenario the cassette was recorded from,
    /// such as `oracle/scenarios`. A step's file path, such as `../files/small.pdf`, starts from there.
    #[must_use]
    pub fn with_files(mut self, folder: impl Into<PathBuf>) -> Self {
        self.files = Some(folder.into());
        self
    }

    /// The users the cassette's requests act as: each `<user>` of a `{{token:<user>}}` placeholder in a request
    /// header, such as `ada@example.com` in `Bearer {{token:ada@example.com}}`. `restify:record` writes these instead
    /// of real tokens, so no token is ever written down.
    pub fn token_users(&self) -> BTreeSet<String> {
        self.steps
            .iter()
            .flat_map(|step| step.request.headers.values())
            .flat_map(|value| value.split("{{token:").skip(1))
            .filter_map(|rest| rest.split_once("}}").map(|(user, _)| user.to_owned()))
            .collect()
    }

    /// Replaces each `{{token:<user>}}` placeholder with the user's token from `tokens`, keyed by `<user>`.
    ///
    /// With the `sanctum` feature, [`sanctum_tokens`](super::sanctum_tokens) creates the tokens.
    ///
    /// # Errors
    ///
    /// Returns an error naming the user when `tokens` has no token for one of [`token_users`](Self::token_users).
    pub fn with_tokens(mut self, tokens: &BTreeMap<String, String>) -> laravel::Result<Self> {
        for user in self.token_users() {
            let Some(token) = tokens.get(&user) else {
                return Err(laravel::Error::msg(format!(
                    "The cassette `{}` acts as the user `{user}`, and no token was given for them. Create one, such \
                     as with `restify::testing::sanctum_tokens`, after the database has that user.",
                    self.scenario
                )));
            };
            let placeholder = format!("{{{{token:{user}}}}}");
            for step in &mut self.steps {
                for value in step.request.headers.values_mut() {
                    *value = value.replace(&placeholder, token);
                }
            }
        }

        Ok(self)
    }
}

/// One request and what PHP answered to it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Step {
    /// A name for the step, unique in its cassette, such as `posts-index-as-admin`.
    pub id: String,
    /// What was sent.
    pub request: StepRequest,
    /// What PHP answered.
    pub response: StepResponse,
    /// JSON pointers into the body whose value only has to keep its JSON type, such as `/meta/token`.
    #[serde(default)]
    pub volatile: Vec<String>,
    /// JSON pointers into the body that hold a stored file's path, whose random name changes on every run, such
    /// as `/data/attributes/avatar`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hashed: Vec<String>,
}

/// A request of a [`Step`].
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct StepRequest {
    /// The HTTP method, such as `GET`.
    pub method: String,
    /// The path and query string, such as `/api/restify/posts?perPage=2`.
    pub path: String,
    /// Every header sent, by lowercase name.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The JSON body, or `null` when the request had none. With [`files`](Self::files), the form's other fields.
    #[serde(default)]
    pub body: Value,
    /// The files sent in a `multipart/form-data` body, by field name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, StepFile>,
}

/// A file that a [`StepRequest`] uploads.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct StepFile {
    /// Where the file's bytes are, starting from the scenario's folder ([`Cassette::with_files`]).
    pub path: String,
    /// The file name the client sent, which may differ from the name in `path`.
    pub name: String,
    /// The content type the client sent, such as `application/pdf`.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
}

/// What PHP answered to a [`Step`].
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct StepResponse {
    /// The status code, such as `200`.
    pub status: u16,
    /// The two headers that are compared.
    pub headers: StepHeaders,
    /// The body as JSON, a string when it was not JSON, or `null` when it was empty.
    pub body: Value,
    /// The links the step emailed, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mail: Vec<MailedLink>,
}

/// A link that a [`Step`] emailed, such as a password reset link.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct MailedLink {
    /// The addresses the email went to.
    pub to: Vec<String>,
    /// The link, with the value of its `token` query parameter written as `{token}`, or `None` when the email had no
    /// link.
    pub url: Option<String>,
}

/// The headers of a [`StepResponse`] that are compared.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct StepHeaders {
    /// The `content-type` header, or `None` when there was none.
    #[serde(rename = "content-type")]
    pub content_type: Option<String>,
    /// The `location` header, or `None` when there was none.
    pub location: Option<String>,
}

/// A difference from PHP that is accepted on purpose, such as a message that names a PHP class.
///
/// The oracle keeps them in `divergences.json`, a JSON list of these objects. Each allows the value at one pointer
/// of one step to differ. The pointer points into the compared document,
/// `{"status", "headers": {"content-type", "location"}, "body"}`, so `/body/message` is the body's message and
/// `/status` is the status code.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[non_exhaustive]
pub struct Divergence {
    /// A short name for the difference, shown when it no longer differs.
    pub id: String,
    /// The [`Cassette::scenario`] it applies to.
    pub scenario: String,
    /// The [`Step::id`] it applies to.
    pub step: String,
    /// The JSON pointer that may differ, such as `/body/message`.
    pub pointer: String,
    /// Why the difference is accepted.
    pub reason: String,
}

impl Divergence {
    /// A difference that a test lists itself, instead of `divergences.json`: the step, the pointer
    /// and the reason, for the cassette `scenario`. Replay fails when it no longer differs, as it
    /// does for any other divergence.
    pub fn new(scenario: &str, step: &str, pointer: &str, reason: &str) -> Self {
        Self {
            id: "listed in the test".to_owned(),
            scenario: scenario.to_owned(),
            step: step.to_owned(),
            pointer: pointer.to_owned(),
            reason: reason.to_owned(),
        }
    }
}
