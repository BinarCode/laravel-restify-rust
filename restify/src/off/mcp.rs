//! What the provider keeps for the MCP server when the crate's `mcp` feature is off: nothing.
//!
//! It has the methods of the real `mcp::Config`, so the provider calls them the same way in every
//! build, and the feature's `#[cfg]` stays here, at the module boundary.

use laravel::auth::Authenticatable;
use laravel::container::Registrar;
use laravel::http::MiddlewareGroup;

use crate::registry::Registry;
use crate::repository::Repository;

/// No server, so no path and no tools.
#[derive(Default)]
pub(crate) struct Config;

impl Config {
    /// No server is served.
    pub(crate) fn path(&self) -> Option<String> {
        None
    }

    /// No tools, so no names. `R` is unused, but kept so the provider calls it as it calls the
    /// real one.
    #[allow(clippy::extra_unused_type_parameters)]
    pub(crate) fn add<R: Repository>(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// No profile tool.
    pub(crate) fn add_profile<R: Repository>(&mut self)
    where
        R::Model: Authenticatable,
    {
    }

    /// Nothing to register.
    pub(crate) fn register(&self, _app: &mut Registrar, _registry: &Registry, _middleware: MiddlewareGroup) {}
}
