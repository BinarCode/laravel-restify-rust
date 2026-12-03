//! The OpenAPI 3.1 document of the endpoints Restify serves, built from the [`Registry`].
//!
//! Each family of endpoints is one file with an `operations` function, and [`operations`] lists
//! them. To describe a new family, add its file and one line there. This file holds what the
//! families share: the document, its schemas, and the helpers that build an operation.

mod accounts;
mod actions;
mod bulk;
mod crud;
mod filters;
mod relations;

use std::path::PathBuf;

use laravel::axum::body::Bytes;
use laravel::axum::http::header::CONTENT_TYPE;
use laravel::console::{Console, command};
use laravel::container::{Inject, Registrar};
use laravel::prelude::*;
use laravel::routing::Router;
use serde_json::{Map, Value, json};

use self::accounts::Account;
use crate::actions::{Custom, Kind, Place};
use crate::definition::Definition;
use crate::describe;
use crate::field::View;
use crate::provider::{Restify, api_path};
use crate::registry::{Registry, RepositoryInfo};
use crate::repository::Repository;
use crate::schema::{Schema, into_object};

/// One operation of the document: its path, its method, and the operation object.
type Operation = (String, &'static str, Value);

/// What the provider keeps for the document: where it's served, if anywhere, and its version.
#[derive(Clone)]
pub(crate) struct Config {
    path: Option<String>,
    version: String,
    /// The account endpoints the provider serves, which belong to no repository.
    accounts: Vec<Account>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            path: None,
            version: "1.0.0".to_owned(),
            accounts: Vec::new(),
        }
    }
}

impl Config {
    /// The path of the document under the `api` group, such as `/api/restify/openapi.json`.
    pub(crate) fn path(&self, prefix: &str) -> Option<String> {
        self.path.as_ref().map(|path| api_path(&format!("{prefix}{path}")))
    }

    /// Registers the document, built once from the registry the first time something asks for it.
    pub(crate) fn register(&self, app: &mut Registrar, registry: &Registry) {
        let registry = registry.clone();
        let version = self.version.clone();
        let accounts = self.accounts.clone();

        app.singleton(move |_| {
            let document = document(&registry, &accounts, &version);
            async move { Document::new(document) }
        });
    }

    /// Lists the profile, which `Restify::profile` serves for the user repository `user`, whose
    /// update takes the input `update`.
    pub(crate) fn profile(&mut self, user: String, update: Value) {
        self.accounts.push(Account::Profile { user, update });
    }

    /// Adds the document's route inside the provider's prefix and middleware, when it's served.
    pub(crate) fn route(&self, route: &mut Router) {
        if let Some(path) = &self.path {
            route.get(path, serve);
        }
    }
}

impl Restify {
    /// Serves the OpenAPI document of the endpoints at a path inside the prefix, such as
    /// `.openapi("/openapi.json")` for `/api/restify/openapi.json`, behind the provider's
    /// middleware. It isn't served by default.
    #[must_use]
    pub fn openapi(mut self, path: impl Into<String>) -> Self {
        self.openapi.path = Some(path.into());
        self
    }

    /// Changes the `info.version` of the OpenAPI document, which is `1.0.0` by default, such as
    /// to `env!("CARGO_PKG_VERSION")`.
    #[must_use]
    pub fn openapi_version(mut self, version: impl Into<String>) -> Self {
        self.openapi.version = version.into();
        self
    }
}

/// What the document shows of a repository beyond its [`RepositoryInfo`]: the JSON Schemas of its
/// input and attributes, and its bulk limit.
#[derive(Clone, Debug)]
pub(crate) struct Schemas {
    /// The list's parameters, which the `-index` MCP tool takes too.
    list: Value,
    store: Value,
    update: Value,
    /// A resource's `attributes`.
    attributes: Value,
    /// The most items a bulk request may hold.
    max_bulk: usize,
}

impl Schemas {
    pub(crate) fn of<R: Repository>(definition: &Definition<R>) -> Self {
        Self {
            list: crate::query::index_schema(definition),
            store: R::Store::schema(),
            update: R::Update::schema(),
            attributes: attributes_schema(definition),
            max_bulk: R::MAX_BULK,
        }
    }
}

/// Returns the schema of a resource's `attributes`: every field that the show or the list shows.
/// No field is required, because a list shows fewer than a show, and a field with `can_see` is
/// left out for the requests that don't pass it.
fn attributes_schema<R: Repository>(definition: &Definition<R>) -> Value {
    let mut properties = Map::new();

    for field in definition.shown_in(View::Show).chain(definition.shown_in(View::Index)) {
        if !properties.contains_key(field.name) {
            properties.insert(field.name.to_owned(), field.schema().clone());
        }
    }

    json!({
        "type": "object",
        "description": "The fields the repository shows. A list may leave some out, and so may a request that isn't allowed to see one.",
        "properties": properties,
    })
}

/// What the document shows of an action or getter: what it does, where it runs, and its body.
#[derive(Clone, Debug)]
pub(crate) struct CustomSchema {
    /// Empty when the operation doesn't say.
    description: &'static str,
    place: Place,
    /// The body on the list.
    body: Value,
    /// The body on one model.
    show_body: Value,
}

impl CustomSchema {
    pub(crate) fn of<M>(kind: Kind, custom: &Custom<M>) -> Self {
        Self {
            description: custom.description,
            place: custom.place,
            body: kind.body_schema(custom, false),
            show_body: kind.body_schema(custom, true),
        }
    }
}

/// The document, built once. The endpoint sends the JSON text as it is.
pub(crate) struct Document {
    value: Value,
    json: Bytes,
}

impl Document {
    fn new(value: Value) -> laravel::Result<Self> {
        let json = Bytes::from(serde_json::to_vec(&value)?);

        Ok(Self { value, json })
    }
}

/// Print the OpenAPI document of the endpoints Restify serves, or write it to a file.
#[command("restify:openapi")]
pub async fn print(
    /// Write the document to this file instead of printing it.
    #[arg(long)]
    output: Option<PathBuf>,
    console: &mut Console,
    document: Inject<Document>,
) -> laravel::Result<()> {
    let document = serde_json::to_string_pretty(&document.value)?;

    match output {
        Some(path) => {
            std::fs::write(&path, document + "\n")?;
            console.success(format!("Wrote the OpenAPI document to `{}`.", path.display()));
        }
        None => console.line(document),
    }

    Ok(())
}

/// Serves the document, when the provider was given `.openapi(..)`.
async fn serve(document: Inject<Document>) -> Response {
    ([(CONTENT_TYPE, "application/json")], document.json.clone()).into_response()
}

/// Returns the document: the application's name as the title, and its `APP_URL` as the server.
fn document(registry: &Registry, accounts: &[Account], version: &str) -> Value {
    let app = &laravel::config().app;
    let mut paths = Map::new();
    let mut schemas = shared_schemas();

    for repository in &registry.repositories {
        schemas.extend(repository_schemas(repository));

        for (path, method, operation) in operations(registry.prefix_of(repository), repository) {
            let item = paths.entry(path).or_insert_with(|| json!({}));
            item[method] = operation;
        }
    }
    let listed = |uri_key: &str| {
        registry
            .repositories
            .iter()
            .any(|repository| repository.uri_key == uri_key)
    };
    for (path, method, operation) in accounts::operations(&registry.prefix, accounts, &listed) {
        let item = paths.entry(path).or_insert_with(|| json!({}));
        item[method] = operation;
    }
    let mut tags: Vec<Value> = registry
        .repositories
        .iter()
        .map(|repository| json!({ "name": repository.uri_key, "description": format!("The {} model.", repository.model) }))
        .collect();
    if !accounts.is_empty() {
        tags.push(json!({ "name": accounts::TAG, "description": "Register, log in, reset a password, verify an email, and the logged-in user's own record." }));
    }

    json!({
        "openapi": "3.1.0",
        "info": { "title": app.name, "version": version },
        "servers": [{ "url": app.url }],
        "tags": tags,
        "paths": paths,
        "components": {
            "schemas": schemas,
            "parameters": {
                "id": { "name": "id", "in": "path", "required": true, "description": describe::ID, "schema": { "type": "string" } },
            },
            "responses": {
                "Unauthorized": response("The middleware found no user.", "Error"),
                "Forbidden": response("`authorize`, a policy, or the input's own check refused.", "Error"),
                "NotFound": response("No record has the key, or the repository's `query` leaves it out.", "Error"),
                "UnprocessableEntity": response("The input is invalid, a list parameter names a column the repository doesn't list or a value of the wrong type, or `related` names a relationship it doesn't list.", "ValidationError"),
            },
        },
    })
}

/// Returns every operation of a repository, family by family. The account endpoints belong to
/// no repository, so `accounts::operations` lists them once, after the repositories.
fn operations(prefix: &str, repository: &RepositoryInfo) -> Vec<Operation> {
    [
        crud::operations,
        actions::operations,
        bulk::operations,
        filters::operations,
        relations::operations,
    ]
    .into_iter()
    .flat_map(|family| family(prefix, repository))
    .collect()
}

/// Returns a query parameter from a property of the list's schema, which the MCP tools share.
fn query_parameter(name: &str, schema: &Value) -> Value {
    let mut schema = schema.clone();
    let description = schema.as_object_mut().and_then(|schema| schema.remove("description"));
    let mut parameter = json!({ "name": name, "in": "query", "schema": schema });
    if let Some(description) = description {
        parameter["description"] = description;
    }

    parameter
}

fn id() -> Value {
    json!({ "$ref": "#/components/parameters/id" })
}

/// Returns an operation with its id, such as `posts.index`, its tag and its summary.
fn operation(repository: &RepositoryInfo, name: &str, summary: String, mut operation: Value) -> Value {
    operation["operationId"] = json!(format!("{}.{name}", repository.uri_key));
    operation["tags"] = json!([repository.uri_key]);
    operation["summary"] = json!(summary);

    operation
}

fn responses(mut responses: Value, errors: &[&str]) -> Value {
    let status = |error: &str| match error {
        "Unauthorized" => "401",
        "Forbidden" => "403",
        "NotFound" => "404",
        _ => "422",
    };
    for error in errors {
        responses[status(error)] = json!({ "$ref": format!("#/components/responses/{error}") });
    }

    responses
}

/// Returns a response with a JSON body.
fn response(description: &str, schema: &str) -> Value {
    json!({ "description": description, "content": { "application/json": { "schema": reference(schema) } } })
}

fn body(schema: &str) -> Value {
    json!({ "required": true, "content": { "application/json": { "schema": reference(schema) } } })
}

fn reference(schema: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{schema}") })
}

/// The schemas of one repository, named after it, such as `posts.resource`.
fn repository_schemas(repository: &RepositoryInfo) -> Map<String, Value> {
    let key = &repository.uri_key;
    let mut resource = json!({
        "type": "object",
        "properties": {
            "id": describe::id_schema(),
            "type": { "const": repository.resource_type },
            "attributes": reference(&format!("{key}.attributes")),
            "meta": reference("ResourceMeta"),
        },
        "required": ["id", "type"],
    });
    if !repository.related.is_empty() {
        let relationships: Map<String, Value> = repository
            .related
            .iter()
            .map(|name| ((*name).to_owned(), reference("Relationship")))
            .collect();
        resource["properties"]["relationships"] = json!({
            "type": "object",
            "description": "The relationships the request named with `related`. Left out when it named none.",
            "properties": relationships,
            "additionalProperties": false,
        });
    }
    let schemas = json!({
        format!("{key}.attributes"): repository.openapi.attributes,
        format!("{key}.resource"): resource,
        format!("{key}.document"): {
            "type": "object",
            "properties": { "data": reference(&format!("{key}.resource")) },
            "required": ["data"],
        },
        format!("{key}.page"): {
            "type": "object",
            "properties": {
                "meta": reference("PageMeta"),
                "links": reference("PageLinks"),
                "data": { "type": "array", "items": reference(&format!("{key}.resource")) },
            },
            "required": ["meta", "links", "data"],
        },
        format!("{key}.store"): repository.openapi.store,
        format!("{key}.update"): repository.openapi.update,
        format!("{key}.list"): {
            "type": "object",
            "properties": { "data": { "type": "array", "items": reference(&format!("{key}.resource")) } },
            "required": ["data"],
        },
    });

    into_object(schemas)
}

/// The schemas every repository shares: the errors, a page's `meta` and `links`, a loaded
/// relationship, and what an action or getter returns.
fn shared_schemas() -> Map<String, Value> {
    let integer = json!({ "type": "integer" });
    let nullable = |kind: &str| json!({ "type": [kind, "null"] });
    let schemas = json!({
        "Error": {
            "type": "object",
            "properties": { "message": { "type": "string" } },
            "required": ["message"],
        },
        "ValidationError": {
            "type": "object",
            "properties": {
                "message": { "type": "string" },
                "errors": {
                    "type": "object",
                    "description": "The messages for each invalid field or parameter.",
                    "additionalProperties": { "type": "array", "items": { "type": "string" } },
                },
            },
            "required": ["message", "errors"],
        },
        "Output": {
            "description": "What the action or getter answered: the JSON its `handle` returned, such as `[]`, `{ \"message\": .. }` or `{ \"data\": .. }`.",
        },
        "ResourceMeta": {
            "type": "object",
            "description": "What the user may do with the record. A shown record has it by default, a listed one with `?withMeta=true`.",
            "properties": {
                "authorizedToShow": { "type": "boolean" }, "authorizedToStore": { "type": "boolean" },
                "authorizedToUpdate": { "type": "boolean" }, "authorizedToDelete": { "type": "boolean" },
            },
            "required": ["authorizedToShow", "authorizedToStore", "authorizedToUpdate", "authorizedToDelete"],
        },
        "RelatedResource": {
            "type": "object",
            "description": "A related model: its key as `id`, its table as `type`, and its other serialized fields as `attributes`.",
            "properties": {
                "id": { "type": "string" },
                "type": { "type": "string" },
                "attributes": { "type": "object" },
            },
            "required": ["id", "type", "attributes"],
        },
        "Relationship": {
            "description": "One related record, a list of them, or null when an optional one has no row.",
            "anyOf": [
                reference("RelatedResource"),
                { "type": "array", "items": reference("RelatedResource") },
                { "type": "null" },
            ],
        },
        "PageMeta": {
            "type": "object",
            "properties": {
                "current_page": integer, "from": nullable("integer"), "last_page": integer,
                "path": { "type": "string" }, "per_page": integer, "to": nullable("integer"), "total": integer,
            },
            "required": ["current_page", "from", "last_page", "path", "per_page", "to", "total"],
        },
        "SearchResult": {
            "type": "object",
            "description": "One record the global search found.",
            "properties": {
                "repositoryName": { "type": "string" }, "repositoryTitle": { "type": "string" },
                "title": { "type": "string" }, "subTitle": nullable("string"),
                "repositoryId": { "description": "The record's key." }, "link": { "type": "string" },
            },
            "required": ["repositoryName", "repositoryTitle", "title", "subTitle", "repositoryId", "link"],
        },
        "PageLinks": {
            "type": "object",
            "properties": {
                "first": { "type": "string" }, "next": nullable("string"), "path": { "type": "string" },
                "prev": nullable("string"), "filters": { "type": "string" },
            },
            "required": ["first", "next", "path", "prev", "filters"],
        },
    });

    into_object(schemas)
}
