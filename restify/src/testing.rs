//! Proves that an application answers exactly what a Restify for Laravel (PHP) application answered.
//!
//! A *cassette* is a recording of PHP Restify's answers to a list of requests, made by the PHP package's
//! `Binaryk\LaravelRestify\Oracle\Recorder`. [`replay`] sends the same requests to this application, in order, and
//! fails when an answer differs. Turn the module on with the crate's `testing` feature, in `[dev-dependencies]`:
//!
//! ```toml
//! [dev-dependencies]
//! laravel-restify = { version = "*", features = ["testing"] }
//! ```
//!
//! A test loads the database the recording started from, then replays the cassette:
//!
//! ```no_run
//! use laravel::testing::prelude::*;
//! use restify::testing::{Cassette, Divergence, replay, seed};
//!
//! #[laravel::test]
//! async fn posts_answer_like_php(app: Application) -> laravel::Result<()> {
//!     seed(include_str!("../oracle/seeds/blog.json")).await?;
//!
//!     let cassette = Cassette::from_json(include_str!("../oracle/cassettes/errors.json"))?;
//!     let divergences: Vec<Divergence> = serde_json::from_str(include_str!("../oracle/divergences.json"))?;
//!
//!     replay(&app, &cassette, &divergences).await;
//!
//!     Ok(())
//! }
//! ```
//!
//! # How answers are compared
//!
//! Each answer is compared as one JSON document, `{"status", "headers": {"content-type", "location"}, "body",
//! "mail"}`, after four rules and nothing else:
//!
//! 1. Bodies are compared as parsed JSON. The order of an object's keys does not matter; the order of an array's
//!    items does, and so does the kind of a number (`1` is not `1.0`).
//! 2. URLs in the body's `links` object, the body's `meta.path`, the `location` header and the emailed links are compared as their path
//!    plus the decoded query parameters in any order. The scheme and host are left out.
//! 3. The JSON pointers a step lists in `volatile`, such as a login token, only have to hold the same JSON type.
//!    The pointers it lists in `hashed` hold a stored file's path. The file's random 40-character name is replaced
//!    with `{hash}` on both sides first, so `documents/<40 random characters>.pdf` is compared as
//!    `documents/{hash}.pdf`.
//! 4. Each [`Divergence`] allows one named difference at one pointer of one step. The pointer covers everything
//!    under it and nothing beside it: `/body` covers the whole body, but not `/status`. Replay fails when a listed
//!    divergence no longer differs, so the list only ever holds real differences.
//!
//! Each step starts with an empty cache, as each PHP step started with a fresh application, so a throttle such as
//! six reset tries a minute never counts the steps before.
//!
//! Only the media type of `content-type` is compared, so `application/json; charset=utf-8` equals
//! `application/json`.
//!
//! `mail` lists the links the step emailed, each with who it went to: Restify's password reset and email verification
//! emails, which the framework's [`ResetPasswordEmail`](laravel::auth::ResetPasswordEmail) and
//! [`VerificationEmail`](laravel::auth::VerificationEmail) carry. [`replay`] turns on the framework's mail fake to read
//! them, so nothing is sent. The value of a link's `token` query parameter is random, so both sides write it as
//! `{token}`. A later step uses a link through a placeholder in its path or body: `{{mail:<step id>}}` is the link's path
//! and query, and `{{mail:<step id>:<name>}}` is the value of one of its query parameters, such as `token`.
//!
//! A step that uploads files lists them in `request.files`, each with a path relative to the scenario's folder.
//! Tell the cassette where that folder is with [`Cassette::with_files`].
//!
//! With the `mcp` feature, [`replay_mcp`] replays the steps a cassette sent to PHP's MCP server, and
//! compares them as an MCP client sees them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use laravel::Application;
use laravel::http::Method;
use laravel::http::client::Attachment;
use laravel::testing::MakesHttpRequests;
use serde_json::{Value, json};

use compare::{differences, keep_type_only, pretty, without_hashed_name};
use seed::compare_database;

mod cassette;
mod compare;
#[cfg(feature = "mcp")]
mod mcp;
mod seed;

pub use cassette::{
    Cassette, Divergence, MailedLink, RecordedDatabase, RecordedTable, Step, StepFile, StepHeaders, StepRequest,
    StepResponse,
};
#[cfg(feature = "mcp")]
pub use mcp::replay_mcp;
pub use seed::{sanctum_tokens, seed};

/// Sends every step of the cassette to the application and panics when an answer differs from PHP's.
///
/// The application's clock is frozen at [`Cassette::now`] first. All steps run, even after one fails, and the panic
/// message lists every failing step: the request, one entry per difference, then both answers in full. Load the
/// cassette's seed with [`seed`] before calling this.
///
/// # Panics
///
/// Panics when an answer differs from the cassette in a way that no [`Divergence`] allows, or when a divergence
/// listed for this cassette no longer differs.
pub async fn replay(app: &Application, cassette: &Cassette, divergences: &[Divergence]) {
    for warning in database_differences(cassette).await {
        eprintln!("warning: cassette `{}`: {warning}", cassette.scenario);
    }

    app.travel_to(cassette.now);

    let mut mailbox = Mailbox::new();
    let mut links = BTreeMap::new();
    let mut report = String::new();

    for step in &cassette.steps {
        let mut request = step.request.clone();
        request.path = with_links(&request.path, &links);
        with_links_in(&mut request.body, &links);

        // PHP's recorder starts a fresh application for every step, with an empty cache, so a throttle never counts
        // the steps before. Replay empties the cache too.
        laravel::cache::flush()
            .await
            .expect("the cache can be emptied before a step");

        let mut expected = expected(step);
        let mut actual = send(app, &request, cassette.files.as_deref()).await;

        let mailed = mailbox.new_links();
        if let Some(url) = mailed.first().and_then(|link| link.url.clone()) {
            links.insert(step.id.clone(), url);
        }
        actual["mail"] = mail_document(
            &mailed
                .into_iter()
                .map(|link| MailedLink {
                    url: link.url.as_deref().map(without_token),
                    ..link
                })
                .collect::<Vec<_>>(),
        );

        for pointer in &step.hashed {
            let pointer = format!("/body{pointer}");
            without_hashed_name(&mut expected, &pointer);
            without_hashed_name(&mut actual, &pointer);
        }
        for pointer in &step.volatile {
            let pointer = format!("/body{pointer}");
            keep_type_only(&mut expected, &pointer);
            keep_type_only(&mut actual, &pointer);
        }

        let mut problems = compare::allow(
            divergences,
            &cassette.scenario,
            &step.id,
            |pointer| vec![pointer.to_owned()],
            &mut expected,
            &mut actual,
        );
        differences(&expected, &actual, &mut String::new(), &mut problems);
        if let Some(hint) = compare::status_hint(divergences, &cassette.scenario, &step.id, &problems) {
            problems.push(hint);
        }

        if !problems.is_empty() {
            let request = &step.request;
            let _ = write!(
                report,
                "\n\n=== Step `{}`: {} {}\n{}\n--- PHP:\n{}\n--- Rust:\n{}",
                step.id,
                request.method,
                request.path,
                problems.join("\n"),
                pretty(&expected),
                pretty(&actual),
            );
        }
    }

    assert!(
        report.is_empty(),
        "The application does not answer what PHP answered in the cassette `{}`.{report}",
        cassette.scenario
    );
}

/// How the test's database differs from the one PHP recorded the cassette on, one line per
/// difference: another driver, a missing table, other columns, or another number of rows. Empty
/// when the cassette recorded no database, or nothing differs.
///
/// [`replay`] prints these lines as warnings before the first step. A difference doesn't fail the
/// replay, because the answers may still match; when a step fails, these lines often say why.
pub async fn database_differences(cassette: &Cassette) -> Vec<String> {
    match &cassette.database {
        Some(recorded) => compare_database(recorded).await,
        None => Vec::new(),
    }
}

/// PHP's answer as the compared document, after rule 2, with the links it emailed.
fn expected(step: &Step) -> Value {
    let response = &step.response;

    let mut expected = document(
        response.status,
        response.headers.content_type.as_deref(),
        response.headers.location.as_deref(),
        response.body.clone(),
    );
    expected["mail"] = mail_document(&response.mail);

    expected
}

/// Reads what the application emails through the framework's mail fake: the links of Restify's password reset and
/// email verification emails.
struct Mailbox {
    fake: laravel::mail::MailFake,
    resets: usize,
    verifications: usize,
}

impl Mailbox {
    fn new() -> Self {
        Self {
            fake: laravel::mail::fake(),
            resets: 0,
            verifications: 0,
        }
    }

    /// The links emailed since the last call, with their real tokens.
    fn new_links(&mut self) -> Vec<MailedLink> {
        let to = |email: &laravel::mail::Email| email.to().iter().map(|address| address.email().to_owned()).collect();

        let resets = self.fake.queued::<laravel::auth::ResetPasswordEmail>();
        let verifications = self.fake.queued::<laravel::auth::VerificationEmail>();
        let mut links: Vec<MailedLink> = resets[self.resets..]
            .iter()
            .map(|queued| MailedLink {
                to: to(queued),
                url: Some(queued.mailable().url.clone()),
            })
            .collect();
        links.extend(verifications[self.verifications..].iter().map(|queued| MailedLink {
            to: to(queued),
            url: Some(queued.mailable().url.clone()),
        }));
        self.resets = resets.len();
        self.verifications = verifications.len();

        links
    }
}

/// The text with each `{{mail:<step id>}}` and `{{mail:<step id>:<name>}}` replaced by the link that step emailed:
/// its path and query, or the value of its query parameter `<name>`.
///
/// A placeholder whose step emailed no link stays as it is. The step then fails, and the report shows the earlier
/// step whose email is missing.
fn with_links(text: &str, links: &BTreeMap<String, String>) -> String {
    let mut result = String::new();
    let mut rest = text;

    while let Some(start) = rest.find("{{mail:") {
        let Some(length) = rest[start..].find("}}") else { break };
        let placeholder = &rest[start..start + length + 2];
        let inside = &placeholder["{{mail:".len()..placeholder.len() - 2];
        let (step, name) = inside
            .split_once(':')
            .map_or((inside, None), |(step, name)| (step, Some(name)));

        result.push_str(&rest[..start]);
        match links.get(step).and_then(|link| link_part(link, name)) {
            Some(part) => result.push_str(&part),
            None => result.push_str(placeholder),
        }
        rest = &rest[start + placeholder.len()..];
    }

    result.push_str(rest);
    result
}

/// The link's path and query, or the value of its query parameter `name`.
fn link_part(link: &str, name: Option<&str>) -> Option<String> {
    let url = url::Url::parse("http://origin.invalid")
        .and_then(|base| base.join(link))
        .ok()?;

    match name {
        Some(name) => url
            .query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned()),
        None => Some(match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_owned(),
        }),
    }
}

/// [`with_links`] in every string of a JSON value.
fn with_links_in(value: &mut Value, links: &BTreeMap<String, String>) {
    match value {
        Value::String(text) => *text = with_links(text, links),
        Value::Array(items) => items.iter_mut().for_each(|item| with_links_in(item, links)),
        Value::Object(object) => object.values_mut().for_each(|item| with_links_in(item, links)),
        _ => {}
    }
}

/// The link with the value of its `token` query parameter written as `{token}`, as the PHP recorder's
/// `Recorder::withoutToken` writes a mailed link.
fn without_token(url: &str) -> String {
    let mut result = String::with_capacity(url.len());
    let mut rest = url;

    while let Some(start) = rest.find("token=") {
        let follows_separator = start > 0 && matches!(rest.as_bytes()[start - 1], b'?' | b'&');
        let value_start = start + "token=".len();
        result.push_str(&rest[..value_start]);
        rest = &rest[value_start..];
        if follows_separator {
            let end = rest.find(['&', '#']).unwrap_or(rest.len());
            result.push_str("{token}");
            rest = &rest[end..];
        }
    }

    result.push_str(rest);
    result
}

/// Sends the step's request and returns the application's answer as the compared document, after rule 2. A request
/// with files sends its body as the fields of a `multipart/form-data` form, as the recorder did. `files` is the folder
/// the files' paths start from.
async fn send(app: &Application, request: &StepRequest, files: Option<&Path>) -> Value {
    let method = Method::from_bytes(request.method.as_bytes()).unwrap_or_else(|_| {
        panic!(
            "The cassette has a request with the method `{}`, which is not one.",
            request.method
        )
    });

    let mut test = app.request(method, &request.path);
    for (name, value) in &request.headers {
        test = test.header(name, value);
    }
    if !request.files.is_empty() {
        let folder = files.unwrap_or_else(|| {
            panic!(
                "The cassette uploads files but doesn't say where they are. Call `Cassette::with_files` with the \
                 folder of its scenario."
            )
        });
        if !request.body.is_null() {
            test = test.form(&request.body);
        }
        for (field, file) in &request.files {
            let mut attachment = Attachment::from_path(folder.join(&file.path)).named(file.name.as_str());
            if let Some(content_type) = &file.content_type {
                attachment = attachment.mime(content_type.as_str());
            }
            test = test.attach(field, attachment);
        }
    } else if !request.body.is_null() {
        test = test
            .header("content-type", "application/json")
            .body(request.body.to_string());
    }

    let response = test.await;
    let body = compare::body(response.text());

    document(
        response.status().as_u16(),
        response.header("content-type"),
        response.header("location"),
        body,
    )
}

/// The compared document, with rule 2 applied: only the media type of `content-type`, and URLs as path and query.
fn document(status: u16, content_type: Option<&str>, location: Option<&str>, mut body: Value) -> Value {
    if let Some(links) = body.get_mut("links").and_then(Value::as_object_mut) {
        for link in links.values_mut() {
            normalize_url(link);
        }
    }
    if let Some(path) = body.pointer_mut("/meta/path") {
        normalize_url(path);
    }

    let mut location = location.map_or(Value::Null, |location| Value::String(location.to_owned()));
    normalize_url(&mut location);

    json!({
        "status": status,
        "headers": {
            "content-type": compare::media_type(content_type),
            "location": location,
        },
        "body": body,
    })
}

/// The `mail` of the compared document, its links after rule 2.
fn mail_document(mail: &[MailedLink]) -> Value {
    let mut document = json!(mail);
    for link in document.as_array_mut().into_iter().flatten() {
        normalize_url(&mut link["url"]);
    }

    document
}

/// Rewrites a URL string, absolute or not, as [`compare::path_and_query`] writes it.
fn normalize_url(value: &mut Value) {
    let Some(text) = value.as_str() else { return };
    let Ok(url) = url::Url::parse("http://origin.invalid").and_then(|base| base.join(text)) else {
        return;
    };

    *value = Value::String(compare::path_and_query(&url));
}
