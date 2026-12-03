//! The `Registry`: every repository the provider registered, with its paths, fields, filters,
//! relationships, actions and tools. The endpoints, the MCP server, the OpenAPI document and the
//! `restify:list` command are built from it, so they all describe the same API.

use laravel::model::Model;
use serde::Serialize;

use crate::actions::Kind;
use crate::definition::{Definition, definition};
use crate::field::View;
use crate::provider::{api_path, own_prefix};
use crate::repository::Repository;

/// What the application serves through Restify: the paths and every repository.
///
/// Inject it with `Inject<Registry>` to describe the API, as the `restify:list` command does.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct Registry {
    /// The path of the HTTP endpoints, including the `api` group's prefix, such as `/api/restify`.
    pub prefix: String,
    /// The path of the MCP server, or `None` when it's turned off or the crate's `mcp` feature is
    /// off.
    pub mcp: Option<String>,
    /// The repositories, in the order they were registered.
    pub repositories: Vec<RepositoryInfo>,
    /// The path of the OpenAPI document, such as `/api/restify/openapi.json`, or `None` when it
    /// isn't served. The `restify:openapi` command prints it either way.
    pub openapi: Option<String>,
}

impl Registry {
    /// The path a repository's endpoints are under: its own prefix when it has one, else the
    /// registry's.
    #[must_use]
    pub fn prefix_of<'a>(&'a self, repository: &'a RepositoryInfo) -> &'a str {
        repository.prefix.as_deref().unwrap_or(&self.prefix)
    }

    /// The path of a repository's collection under the provider's prefix, such as
    /// `/api/restify/posts`. Restify for PHP's `uriTo` builds the links it answers with this way,
    /// even for a repository served under its own prefix.
    pub(crate) fn path_of(&self, uri_key: &str) -> String {
        format!("{}/{uri_key}", self.prefix)
    }
}

/// What one repository exposes.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct RepositoryInfo {
    /// The name in the repository's URLs and its tool names.
    pub uri_key: String,
    /// The path the repository is served under in place of the registry's `prefix`, such as
    /// `/api/v1`, when its `Repository::prefix` names one.
    pub prefix: Option<String>,
    /// The `type` of the repository's resources.
    pub resource_type: &'static str,
    /// The name of the model's struct.
    pub model: &'static str,
    /// The model's table.
    pub table: &'static str,
    /// The attributes a shown resource may have. A list may show fewer, and so may a request
    /// that doesn't pass a field's `can_see`.
    pub fields: Vec<&'static str>,
    /// The columns `?search=` looks in.
    pub search: Vec<&'static str>,
    /// The columns and scopes clients may filter by.
    pub matches: Vec<&'static str>,
    /// The columns and scopes clients may sort by.
    pub sort: Vec<&'static str>,
    /// The relationships clients may load with `?related=`.
    pub related: Vec<&'static str>,
    /// The relationships that have their own endpoints: nested routes, such as `/posts/1/comments`,
    /// and, for a many-to-many one, attach, detach and sync.
    pub relationships: Vec<RelationshipInfo>,
    /// How many models a page holds by default.
    pub per_page: u64,
    /// The names of the repository's MCP tools. Empty when the crate's `mcp` feature is off.
    pub tools: Vec<String>,
    /// The repository's actions, which may write.
    pub actions: Vec<CustomInfo>,
    /// The repository's getters, which only read.
    pub getters: Vec<CustomInfo>,
    /// How `GET /search` looks in the repository, when `Restify::global_search` added it.
    #[serde(skip)]
    pub(crate) global_search: Option<crate::query::Searcher>,
    /// What only the OpenAPI document shows. Only the `openapi` module reads it, so without
    /// that feature it holds nothing and nothing reads it.
    #[serde(skip)]
    #[cfg_attr(not(feature = "openapi"), allow(dead_code))]
    pub(crate) openapi: crate::openapi::Schemas,
}

/// A relationship with its own endpoints.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct RelationshipInfo {
    /// The relationship's name, such as `users`, which the attach, detach and sync URLs use.
    pub name: &'static str,
    /// The URL name of the related repository, which the nested routes use, such as `comments`
    /// in `/posts/1/comments`.
    pub repository: String,
    /// Whether a record may be created through the parent: `POST /posts/1/comments`.
    pub creates: bool,
    /// Whether the relationship has attach, detach and sync: it is declared with
    /// `Related::many`.
    pub many: bool,
    /// The columns of the join row an attach writes, such as `role`.
    pub pivots: Vec<&'static str>,
}

impl RelationshipInfo {
    fn of<M: Model + Serialize>(related: &crate::Related<M>) -> Option<Self> {
        let nested = related.nested()?;
        let writes = related.writes();

        Some(Self {
            name: related.name,
            repository: nested.uri_key(),
            creates: nested.creates(),
            many: writes.is_some(),
            pivots: writes.map(|writes| writes.pivots()).unwrap_or_default(),
        })
    }
}

/// One action or getter of a repository.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct CustomInfo {
    /// The name a listing shows, such as `Publish Posts Action`.
    pub name: &'static str,
    /// The key a client sends to run it, such as `publish-posts-action`.
    pub uri_key: String,
    /// The request that runs it, under the prefix, such as
    /// `/posts/actions?action=publish-posts-action` or `/posts/{id}/getters/word-count`.
    pub path: String,
    /// The name of its MCP tool, such as `posts-publish-posts-action-action-tool`, or `None`
    /// when the MCP server doesn't serve one: the repository has no `const MCP`, its tools leave
    /// actions or getters out, or the crate's `mcp` feature is off. The tools of
    /// [`RepositoryInfo::tools`] decide.
    pub tool: Option<String>,
    /// What only the OpenAPI document shows. Only the `openapi` module reads it, so without
    /// that feature it holds nothing and nothing reads it.
    #[serde(skip)]
    #[cfg_attr(not(feature = "openapi"), allow(dead_code))]
    pub(crate) openapi: crate::openapi::CustomSchema,
}

impl CustomInfo {
    fn list<R: Repository>(definition: &Definition<R>, kind: Kind) -> Vec<Self> {
        kind.list(definition)
            .iter()
            .map(|custom| Self {
                name: custom.name,
                uri_key: custom.uri_key.clone(),
                path: kind.path(&definition.uri_key, custom),
                tool: Some(kind.tool(&definition.uri_key, &custom.uri_key)),
                openapi: crate::openapi::CustomSchema::of(kind, custom),
            })
            .collect()
    }
}

impl RepositoryInfo {
    /// Describes a repository. The provider adds the names of its MCP tools.
    pub(crate) fn of<R: Repository>() -> Self {
        let definition = definition::<R>();

        Self {
            uri_key: definition.uri_key.clone(),
            prefix: R::prefix().and_then(own_prefix).map(|own| api_path(&own)),
            resource_type: R::resource_type(),
            model: R::Model::META.name,
            table: R::Model::META.table,
            fields: definition.shown_in(View::Show).map(|field| field.name).collect(),
            search: definition.names.search.clone(),
            matches: definition.names.matches.iter().map(|(name, _)| *name).collect(),
            sort: definition.names.sort.clone(),
            related: definition.related.iter().map(|related| related.name).collect(),
            relationships: definition.related.iter().filter_map(RelationshipInfo::of).collect(),
            per_page: R::PER_PAGE,
            tools: Vec::new(),
            actions: CustomInfo::list(&definition, Kind::Action),
            getters: CustomInfo::list(&definition, Kind::Getter),
            global_search: None,
            openapi: crate::openapi::Schemas::of(&definition),
        }
    }
}
