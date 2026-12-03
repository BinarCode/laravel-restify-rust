use laravel::auth::Authenticatable;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::routing::Router;

use laravel::http::{IntoMiddleware, MiddlewareGroup};

use crate::definition::definition;
use crate::endpoints;
use crate::registry::{Registry, RepositoryInfo};
use crate::repository::Repository;
use crate::schema::Schema;

/// A function that adds routes to a router.
type AddRoutes = fn(&mut Router);

/// The service provider that serves your repositories.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(Restify::new().repository::<PostRepository>());
/// })
/// ```
pub struct Restify {
    prefix: String,
    /// The functions that add each repository's routes under the prefix, behind every middleware.
    routes: Vec<fn(&mut Router)>,
    /// The functions that add the routes of public repositories that skip the authentication
    /// middleware: their list, show and getters.
    public_routes: Vec<fn(&mut Router)>,
    /// The repositories served under their own prefix, such as `/v1`, each with the function that
    /// adds its routes there.
    prefixed: Vec<(String, AddRoutes)>,
    /// The functions that add routes directly under `/api`, outside the prefix and the
    /// middleware, such as the login endpoint that `auth` adds.
    pub(crate) auth_routes: Vec<fn(&mut Router)>,
    /// The signed link of the verify endpoint, which registering emails, when
    /// `email_verification` is on.
    #[cfg(feature = "sanctum")]
    pub(crate) verification_link: Option<crate::auth::verification::SignLink>,
    repositories: Vec<RepositoryInfo>,
    middleware: MiddlewareGroup,
    /// The middleware without the ones `authenticate` added, for the public routes.
    public_middleware: MiddlewareGroup,
    /// What's wrong with the repositories' declarations, which stops the application in `boot`.
    problems: Vec<String>,
    /// The MCP server. Its methods, such as `without_mcp`, are in `mcp.rs`.
    pub(crate) mcp: crate::mcp::Config,
    /// The OpenAPI document. Its methods, such as `openapi`, are in `openapi.rs`.
    pub(crate) openapi: crate::openapi::Config,
}

impl Default for Restify {
    fn default() -> Self {
        Self::new()
    }
}

impl Restify {
    /// Returns a provider with no repositories, serving under `/api/restify`, with the MCP server
    /// at `/mcp/restify` when the crate's `mcp` feature is on.
    #[must_use]
    pub fn new() -> Self {
        Self {
            prefix: "/restify".to_owned(),
            routes: Vec::new(),
            public_routes: Vec::new(),
            prefixed: Vec::new(),
            auth_routes: Vec::new(),
            #[cfg(feature = "sanctum")]
            verification_link: None,
            repositories: Vec::new(),
            middleware: MiddlewareGroup::default(),
            public_middleware: MiddlewareGroup::default(),
            problems: Vec::new(),
            // `Default::default()`: without its feature, each is an empty stand-in from `src/off/`.
            mcp: Default::default(),
            openapi: Default::default(),
        }
    }

    /// Changes the prefix the repositories are served under, inside the `api` group.
    #[must_use]
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self
    }

    /// Runs a middleware before every endpoint and every MCP request. Call it again to add
    /// another; they run in the order they were added, together with those of
    /// [`authenticate`](Self::authenticate).
    ///
    /// ```ignore
    /// Restify::new().authenticate(Authenticate::via::<Sanctum<User>>()).middleware(ViewRestify)
    /// ```
    #[must_use]
    pub fn middleware(mut self, middleware: impl IntoMiddleware) -> Self {
        let middleware = middleware.into_group();
        self.public_middleware = self.public_middleware.with(middleware.clone());
        self.middleware = self.middleware.with(middleware);
        self
    }

    /// Runs a middleware that authenticates the user, such as Restify for PHP's `auth:sanctum`,
    /// before every endpoint and every MCP request, except the list, the show and the getters of
    /// a repository whose [`PUBLIC`](Repository::PUBLIC) is `true`.
    ///
    /// ```ignore
    /// Restify::new().authenticate(Authenticate::via::<Sanctum<User>>())
    /// ```
    #[must_use]
    pub fn authenticate(mut self, middleware: impl IntoMiddleware) -> Self {
        self.middleware = self.middleware.with(middleware);
        self
    }

    /// Serves a repository's endpoints and MCP tools.
    #[must_use]
    pub fn repository<R: Repository>(mut self) -> Self {
        match R::prefix().and_then(own_prefix) {
            Some(prefix) => {
                self.prefixed.push((prefix, endpoints::repository::<R>));
                self.routes.push(endpoints::moved::<R>);
            }
            None if R::PUBLIC => {
                self.routes.push(endpoints::authenticated::<R>);
                self.public_routes.push(endpoints::unauthenticated::<R>);
            }
            None => self.routes.push(endpoints::repository::<R>),
        }
        self.problems.extend(definition::<R>().problems());

        let mut repository = RepositoryInfo::of::<R>();
        repository.tools = self.mcp.add::<R>();
        // An action or getter has a tool only when the MCP server serves it.
        let tools = repository.tools.clone();
        for custom in repository.actions.iter_mut().chain(&mut repository.getters) {
            custom.tool = custom.tool.take().filter(|tool| tools.contains(tool));
        }
        self.repositories.push(repository);
        self
    }

    /// Serves `GET`, `PUT` and `POST` at `/api/restify/profile`: the logged-in user, shown and
    /// changed through `R`, the repository of your user model, as PHP Restify's profile routes
    /// do. Off until you call it.
    ///
    /// ```ignore
    /// Restify::new().profile::<UserRepository>().repository::<UserRepository>()
    /// ```
    ///
    /// The routes are behind the provider's middleware, and `R`'s `authorize` decides as for
    /// `/users/{id}`: `Show` for `GET`, `Update` for `PUT` and `POST`.
    #[must_use]
    pub fn profile<R: Repository>(mut self) -> Self
    where
        R::Model: Authenticatable,
    {
        self.routes.push(endpoints::profile::routes::<R>);
        self.mcp.add_profile::<R>();
        self.openapi.profile(R::uri_key(), R::Update::schema());
        self
    }

    /// Adds a repository to `GET /api/restify/search`, the global search, as PHP Restify's
    /// `$globallySearchable` does. The route is served once the first repository is added.
    /// Call [`repository`](Self::repository) for `R` first.
    ///
    /// ```ignore
    /// Restify::new().repository::<PostRepository>().global_search::<PostRepository>()
    /// ```
    #[must_use]
    pub fn global_search<R: crate::GlobalSearch>(mut self) -> Self {
        let uri_key = definition::<R>().uri_key.clone();
        let first = !self
            .repositories
            .iter()
            .any(|repository| repository.global_search.is_some());
        match self.repositories.iter_mut().find(|repository| repository.uri_key == uri_key) {
            Some(repository) => {
                repository.global_search = Some(crate::query::Searcher::of::<R>());
                if first {
                    self.routes.push(endpoints::search::routes);
                }
            }
            None => self.problems.push(format!(
                "`global_search` was called for the {uri_key} repository before `repository` served it. Call `.repository::<{}>()` first.",
                std::any::type_name::<R>()
            )),
        }
        self
    }
}

impl ServiceProvider for Restify {
    /// Loads [`RestifyConfig`](crate::RestifyConfig) from the environment.
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));

        let registry = Registry {
            prefix: api_path(&self.prefix),
            mcp: self.mcp.path(),
            repositories: self.repositories.clone(),
            openapi: self.openapi.path(&self.prefix),
        };
        self.openapi.register(app, &registry);
        self.mcp.register(app, &registry, self.middleware.clone());
        let mut prefixes = vec![registry.prefix.clone()];
        prefixes.extend(self.prefixed.iter().map(|(own, _)| api_path(own)));
        crate::error::render(app.errors(), prefixes);
        #[cfg(feature = "sanctum")]
        app.instance(crate::auth::verification::VerificationLinks(self.verification_link));
        app.singleton(move |_| {
            let registry = registry.clone();
            async move { Ok(registry) }
        });

        let prefix = self.prefix.clone();
        let routes = self.routes.clone();
        let public_routes = self.public_routes.clone();
        let prefixed = self.prefixed.clone();
        let auth_routes = self.auth_routes.clone();
        let middleware = self.middleware.clone();
        let public_middleware = self.public_middleware.clone();
        let openapi = self.openapi.clone();

        app.routing().api(move |route| {
            for register in &auth_routes {
                register(route);
            }
            route.prefix(&prefix).middleware(middleware.clone()).group(|route| {
                for register in &routes {
                    register(route);
                }
                route.fallback(crate::error::fallback);
                openapi.route(route);
            });
            route.prefix(&prefix).middleware(public_middleware).group(|route| {
                for register in &public_routes {
                    register(route);
                }
            });
            for (own, register) in &prefixed {
                route.prefix(own).middleware(middleware.clone()).group(|route| {
                    register(route);
                    route.fallback(crate::error::route_not_found);
                });
            }
        });
    }

    /// Refuses to start an application whose repositories are declared wrongly, or would answer at
    /// the same URL.
    async fn boot(&self, _app: &laravel::container::Container) -> laravel::Result<()> {
        if let Some(problem) = self.problems.first() {
            return Err(crate::error::startup(problem.clone()));
        }

        let mut seen = std::collections::HashSet::new();

        for repository in &self.repositories {
            if !seen.insert(&repository.uri_key) {
                return Err(crate::error::duplicate_uri_key(&repository.uri_key));
            }
        }

        Ok(())
    }
}

/// A repository's own prefix as a path inside the `api` group, such as `/v1`, or `None` when it
/// has none. Slashes around it are ignored, and a prefix that is only slashes is none, as in
/// Restify for PHP.
pub(crate) fn own_prefix(prefix: &str) -> Option<String> {
    let prefix = prefix.trim_matches('/');

    (!prefix.is_empty()).then(|| format!("/{prefix}"))
}

/// The full path of a prefix inside the `api` group, which adds `/api` in front of it: `/restify`
/// is served at `/api/restify`.
pub(crate) fn api_path(prefix: &str) -> String {
    format!("/api{prefix}")
}
