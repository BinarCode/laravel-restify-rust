#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

// Lets `#[derive(Schema)]`, whose code names `::restify`, describe the crate's own input structs.
extern crate self as restify;

mod actions;
#[cfg(feature = "sanctum")]
pub mod auth;
mod authorize;
mod bulk;
mod config;
mod console;
mod definition;
#[cfg(any(feature = "mcp", feature = "openapi"))]
mod describe;
mod endpoints;
mod error;
mod field;
mod files;
#[cfg(feature = "import")]
mod import;
#[cfg(feature = "mcp")]
mod mcp;
#[cfg(not(feature = "mcp"))]
#[path = "off/mcp.rs"]
mod mcp;
mod model;
#[cfg(feature = "openapi")]
mod openapi;
#[cfg(not(feature = "openapi"))]
#[path = "off/openapi.rs"]
mod openapi;
mod ops;
mod provider;
mod query;
mod registry;
mod related;
mod repository;
mod resource;
mod schema;
mod soft_deletes;
#[cfg(feature = "testing")]
pub mod testing;
mod timestamp;

pub use actions::{Custom, CustomAction, NoInput, Reply};
pub use config::{McpMode, RestifyConfig};
pub use field::{Field, Gate, IntoGate, MatchKind, Scope, View};
pub use ops::updating;
pub use provider::Restify;
pub use query::{Filter, GlobalSearch};
pub use registry::{CustomInfo, Registry, RelationshipInfo, RepositoryInfo};
pub use related::{Loaded, ManyRelation, Pivot, Related, relating};
pub use repository::{Action, Fills, McpTools, Repository};
pub use restify_macros::Schema;
pub use schema::{Property, Schema};
pub use timestamp::EloquentTimestamp;

#[doc(hidden)]
pub mod __private {
    pub use laravel::http::UploadedFile;
    pub use serde_json::Value;

    pub use crate::schema::ObjectSchema;
}
