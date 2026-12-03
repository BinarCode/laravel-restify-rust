//! What the OpenAPI document keeps when the crate's `openapi` feature is off: nothing.
//!
//! It has the types and methods of the real `openapi` module that the provider and the registry
//! use, so they are written the same way in every build, and the feature's `#[cfg]` stays here,
//! at the module boundary.

use laravel::container::Registrar;
use laravel::routing::Router;
use serde_json::Value;

use crate::actions::{Custom, Kind};
use crate::definition::Definition;
use crate::registry::Registry;
use crate::repository::Repository;

/// No document, so no path.
#[derive(Clone, Default)]
pub(crate) struct Config;

impl Config {
    /// The document isn't served.
    pub(crate) fn path(&self, _prefix: &str) -> Option<String> {
        None
    }

    /// Nothing to register.
    pub(crate) fn register(&self, _app: &mut Registrar, _registry: &Registry) {}

    /// No route.
    pub(crate) fn route(&self, _route: &mut Router) {}

    /// No document to list the profile in.
    pub(crate) fn profile(&mut self, _user: String, _update: Value) {}
}

/// The account endpoints of the `sanctum` feature, which only `crate::auth` serves.
#[cfg(feature = "sanctum")]
impl Config {
    /// No document to list register, login and logout in.
    pub(crate) fn auth(&mut self, _user: String, _register: Value, _login: Value) {}

    /// No document to list forgot and reset password in.
    pub(crate) fn password_reset(&mut self, _forgot: Value, _reset: Value) {}

    /// No document to list the verify link in.
    pub(crate) fn email_verification(&mut self, _user: String) {}
}

/// No schemas of a repository.
#[derive(Clone, Debug)]
pub(crate) struct Schemas;

impl Schemas {
    pub(crate) fn of<R: Repository>(_definition: &Definition<R>) -> Self {
        Self
    }
}

/// No schema of an action or getter.
#[derive(Clone, Debug)]
pub(crate) struct CustomSchema;

impl CustomSchema {
    pub(crate) fn of<M>(_kind: Kind, _custom: &Custom<M>) -> Self {
        Self
    }
}
