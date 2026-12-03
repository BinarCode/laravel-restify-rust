//! Restify's configuration section, with the defaults of Restify for PHP's `config/restify.php`.
//!
//! This is the one place that declares a setting. The rest of the crate only reads them, through
//! [`RestifyConfig::read`].

use std::str::FromStr;

use laravel::config::Section;
use laravel::time::ExactDuration;

/// Restify's settings. Each has the default of Restify for PHP, and most read an environment
/// variable.
///
/// The provider loads the section, so an application changes a setting in its `.env`, or in
/// `src/app.rs`:
///
/// ```ignore
/// Application::configure().with_config(|config, _| {
///     config.section_mut::<RestifyConfig>().max_per_page = Some(100);
/// })
/// ```
///
/// PHP's `base` key isn't here: the path is the provider's `Restify::prefix`.
#[derive(Debug, Clone, Section)]
#[non_exhaustive]
pub struct RestifyConfig {
    /// The most models a list may hold in one page, whatever `?perPage=` asks for. `None`, the
    /// default, and `0` mean no limit. PHP's `pagination.max_per_page`, read from `RESTIFY_MAX_PER_PAGE`.
    #[env("RESTIFY_MAX_PER_PAGE")]
    pub max_per_page: Option<u64>,

    /// The most relationships one chain of `?related=` (or `include`) may go through: `3` allows
    /// `posts.comments.user` and refuses a fourth level with `422`. `0` means no limit. Read from
    /// `RESTIFY_RELATED_MAX_DEPTH`.
    ///
    /// Restify for PHP has no limit. Without one, two repositories that relate to each other,
    /// such as `users.posts.user.posts`, let one request load their rows again at every level.
    #[env("RESTIFY_RELATED_MAX_DEPTH", default = 3)]
    pub related_max_depth: usize,

    /// The most relationships one request may name, counting each one inside another:
    /// `comments.user,tags` names three. More answers `422`. `0` means no limit. Read from
    /// `RESTIFY_RELATED_MAX_PATHS`. Restify for PHP has no limit.
    #[env("RESTIFY_RELATED_MAX_PATHS", default = 20)]
    pub related_max_paths: usize,

    /// Whether each resource of a list carries the `meta` object of what the user may do with it.
    /// `?withMeta=true` adds it whatever this says. PHP's `repositories.serialize_index_meta`.
    #[env("RESTIFY_SERIALIZE_INDEX_META", default = false)]
    pub serialize_index_meta: bool,

    /// Whether a shown resource carries the `meta` object of what the user may do with it. PHP's
    /// `repositories.serialize_show_meta`. `?withMeta=true` adds it whatever this says.
    #[env("RESTIFY_SERIALIZE_SHOW_META", default = true)]
    pub serialize_show_meta: bool,

    /// Whether `?search=` compares the column as the database does, PHP's `search.case_sensitive`.
    ///
    /// `true`, the default, compares with `like`: SQLite and PostgreSQL ignore case, and MySQL and
    /// MariaDB follow the column's collation, so a `_bin` or `_cs` column tells upper from lower
    /// case. `false` compares `upper(column)` with the term in capitals, which ignores case on every
    /// database and with any collation.
    #[env("RESTIFY_SEARCH_CASE_SENSITIVE", default = true)]
    pub search_case_sensitive: bool,

    /// How long a token made by the login endpoint lasts. `None`, the default, means it never
    /// expires. PHP's `auth.token_ttl`, read from `RESTIFY_TOKEN_TTL` as a number of minutes.
    /// Zero means it never expires too, as in PHP.
    #[env("RESTIFY_TOKEN_TTL", minutes)]
    pub token_ttl: Option<ExactDuration>,

    /// The URL of the frontend application. PHP's `auth.frontend_app_url`, read from
    /// `FRONTEND_APP_URL`.
    ///
    /// It starts the default [`password_reset_url`](Self::password_reset_url) and
    /// [`user_verify_url`](Self::user_verify_url). Reset links that a client asks for with `url` on
    /// `POST /api/forgotPassword` may go to its host. When it is `None`, they may go to the host of
    /// `APP_URL`, as in PHP.
    #[env("FRONTEND_APP_URL")]
    pub frontend_app_url: Option<String>,

    /// The link that `POST /api/forgotPassword` emails. `{token}` and `{email}` are replaced.
    /// PHP's `auth.password_reset_url`, read from `RESTIFY_PASSWORD_RESET_URL`.
    ///
    /// `None`, the default, means PHP's default: the frontend's URL followed by
    /// `/password/reset?token={token}&email={email}`.
    #[env("RESTIFY_PASSWORD_RESET_URL")]
    pub password_reset_url: Option<String>,

    /// Where `POST /api/verify/{id}/{hash}` sends the user, with `?success=..&message=..` added.
    /// `{id}` and `{emailHash}` are replaced. PHP's `auth.user_verify_url`, read from
    /// `RESTIFY_USER_VERIFY_URL`.
    ///
    /// `None`, the default, means PHP's default: the frontend's URL followed by
    /// `/verify/{id}/{emailHash}`. An empty URL makes the endpoint answer JSON instead, as PHP does
    /// when the setting is empty. An empty environment variable counts as not set, so set an empty
    /// URL in `src/app.rs`.
    #[env("RESTIFY_USER_VERIFY_URL")]
    pub user_verify_url: Option<String>,

    /// The shortest time, in microseconds, that `POST /api/forgotPassword` and
    /// `POST /api/resetPassword` take to answer, so the time they take doesn't tell whether an
    /// account exists. PHP's `auth.password_reset_timebox`, read from
    /// `RESTIFY_PASSWORD_RESET_TIMEBOX`.
    #[env("RESTIFY_PASSWORD_RESET_TIMEBOX", default = 200_000)]
    pub password_reset_timebox: u64,

    /// Whether a password reset deletes every Sanctum token of the user, which logs them out
    /// everywhere. PHP's `auth.revoke_tokens_on_reset`, read from `RESTIFY_REVOKE_TOKENS_ON_RESET`.
    #[env("RESTIFY_REVOKE_TOKENS_ON_RESET", default = true)]
    pub revoke_tokens_on_reset: bool,

    /// How the MCP server lists its tools: four discovery tools (`wrapper`, the default) or one tool
    /// per operation (`direct`). PHP's `mcp.mode`, read from `RESTIFY_MCP_MODE`.
    #[env("RESTIFY_MCP_MODE", default = McpMode::Wrapper)]
    pub mcp_mode: McpMode,

    /// Whether the MCP server refuses every operation that writes: create, update, delete and the
    /// actions. Their tools aren't listed, and `execute-operation` refuses them. PHP's
    /// `mcp.read_only`, read from `RESTIFY_MCP_READ_ONLY`.
    #[env("RESTIFY_MCP_READ_ONLY", default = false)]
    pub mcp_read_only: bool,
}

impl RestifyConfig {
    /// Reads from the running application's settings.
    pub(crate) fn read<T>(read: impl FnOnce(&Self) -> T) -> T {
        read(laravel::config().section::<Self>())
    }
}

/// How the MCP server lists a repository's tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum McpMode {
    /// One tool for each operation of each repository (`direct`).
    Direct,
    /// A few tools that discover and run the operations of every repository (`wrapper`).
    Wrapper,
}

impl FromStr for McpMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "direct" => Ok(Self::Direct),
            "wrapper" => Ok(Self::Wrapper),
            _ => Err(format!("`{value}` isn't an MCP mode. Use `direct` or `wrapper`.")),
        }
    }
}
