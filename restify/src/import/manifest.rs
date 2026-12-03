//! The parts of `restify-manifest.json` that the import reads.
//!
//! The PHP command `php artisan restify:export` writes the file. Its full shape is the JSON Schema
//! `oracle/manifest.schema.json` of the Restify for Rust repository. Keys the import doesn't read are
//! left out here, and every key it reads has a default, so a manifest from a newer PHP package
//! still loads.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

/// The whole manifest.
#[derive(Debug, Deserialize)]
pub(crate) struct Manifest {
    pub version: u32,
    pub app: App,
    #[serde(default)]
    pub models: Vec<Model>,
    #[serde(default)]
    pub repositories: Vec<Repository>,
    #[serde(default)]
    pub issues: Vec<Value>,
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
}

impl Manifest {
    /// Reads a manifest from its JSON.
    pub fn from_json(json: &str) -> laravel::Result<Self> {
        let manifest: Self = serde_json::from_str(json).map_err(|error| {
            laravel::Error::msg(format!(
                "The manifest is not one `php artisan restify:export` writes: {error}. Export it again."
            ))
        })?;

        if manifest.version != 1 {
            return Err(laravel::Error::msg(format!(
                "The manifest has version {}, and this version of Restify reads version 1. Update the \
                 `laravel-restify` crate, or export with the PHP package this crate's version matches.",
                manifest.version
            )));
        }

        Ok(manifest)
    }

    /// The model with this PHP class.
    pub fn model(&self, class: &str) -> Option<&Model> {
        self.models.iter().find(|model| model.class == class)
    }

    /// The repository with this PHP class.
    pub fn repository(&self, class: &str) -> Option<&Repository> {
        self.repositories.iter().find(|repository| repository.class == class)
    }

    /// The repositories of a model, sorted by `uri_key` as the manifest lists them.
    pub fn repositories_of<'a>(&'a self, model: &'a Model) -> impl Iterator<Item = &'a Repository> {
        self.repositories
            .iter()
            .filter(|repository| repository.model == model.class)
    }

    /// The disks the `File` and `Image` fields save to, sorted, each once.
    pub fn file_disks(&self) -> Vec<&str> {
        let disks: std::collections::BTreeSet<&str> = self
            .repositories
            .iter()
            .flat_map(|repository| &repository.fields)
            .filter_map(|field| field.file.as_ref())
            .map(|file| file.disk.as_str())
            .collect();

        disks.into_iter().collect()
    }

    /// The class of the model users log in as, from `config('restify.auth.user_model')`.
    pub fn user_model(&self) -> Option<&Model> {
        let class = self.app.config.pointer("/auth/user_model")?.as_str()?;

        self.model(class)
    }

    /// Whether the Restify routes need a Sanctum token: `auth:sanctum` is in `restify.middleware`.
    pub fn uses_sanctum(&self) -> bool {
        self.middleware().any(|middleware| middleware == "auth:sanctum")
    }

    /// Whether the Restify routes need a login: `restify.middleware` has `auth`, with Sanctum or
    /// another guard. Only then are guests refused.
    pub fn requires_login(&self) -> bool {
        self.middleware()
            .any(|middleware| middleware == "auth" || middleware.starts_with("auth:"))
    }

    /// `config('restify.middleware')`.
    pub fn middleware(&self) -> impl Iterator<Item = &str> {
        self.app
            .config
            .get("middleware")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    /// The quoted source of a span id, such as `app/Restify/PostRepository.php:75-75`.
    pub fn source(&self, span: &str) -> Option<&Source> {
        self.sources.get(span)
    }

    /// Whether the PHP application has a named route, such as `restify.login`.
    pub fn has_route(&self, name: &str) -> bool {
        self.app.routes.iter().any(|route| route.name.as_deref() == Some(name))
    }

    /// Whether PHP serves forgot password or reset password, which `Restify::password_reset` serves.
    pub fn resets_passwords(&self) -> bool {
        self.has_route("restify.forgotPassword") || self.has_route("restify.resetPassword")
    }

    /// Whether PHP emails a verification link at registration and serves the link: the verify route
    /// exists and the user model implements `MustVerifyEmail`. `Restify::email_verification` does
    /// both. Without `MustVerifyEmail`, PHP sends no link, so there is nothing to serve.
    pub fn verifies_email(&self) -> bool {
        self.has_route("restify.verify") && self.user_model().is_some_and(|user| user.must_verify_email)
    }
}

/// Application-wide settings.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct App {
    pub database: Database,
    pub config: Value,
    pub hashing: Hashing,
    pub sanctum: Option<Sanctum>,
    pub morph_map: BTreeMap<String, String>,
    pub routes: Vec<Route>,
    /// The repository classes in the order Restify registered them, which the MCP server lists
    /// them in. `repositories` is sorted by URI key. Exports before this key existed leave it empty.
    pub repository_order: Vec<String>,
    /// The `viewRestify` gate. Exports before this key existed leave it out.
    pub view_restify: Option<ViewRestify>,
    /// The callbacks the application gave Laravel's `VerifyEmail` notification. Exports before
    /// this key existed leave it out.
    pub verify_email: VerifyEmail,
    /// The MCP servers of Laravel MCP. Exports before this key existed leave it empty.
    pub mcp_servers: McpServers,
}

/// The `viewRestify` gate, which PHP's `AuthorizeRestify` middleware asks on every request.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ViewRestify {
    /// Whether the gate exists at all.
    pub defined: bool,
    /// The gate's closure, when the application wrote it. `None` for the package's default gate,
    /// which lets nobody in.
    pub source: Option<String>,
    /// The callback the application gave `Restify::auth()` instead of the provider's, which asks
    /// the gate.
    pub check: Option<String>,
}

/// The callbacks the application gave Laravel's `VerifyEmail` notification, which Restify's
/// register endpoint sends, as span ids of `sources`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct VerifyEmail {
    /// The callback given to `VerifyEmail::toMailUsing()`, which writes the email.
    pub to_mail: Option<String>,
    /// The callback given to `VerifyEmail::createUrlUsing()`, which builds the link.
    pub create_url: Option<String>,
}

/// The MCP servers of Laravel MCP: `Mcp::web()` routes and `Mcp::local()` handles.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct McpServers {
    pub web: Vec<McpServer>,
    pub local: Vec<String>,
}

/// One `Mcp::web()` server.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct McpServer {
    /// Without a leading slash, such as `mcp/restify`.
    pub uri: String,
    /// The server class, such as Restify's `RestifyServer`.
    pub server: String,
    /// As declared, without Laravel MCP's own protocol middleware.
    pub middleware: Vec<String>,
}

impl McpServer {
    /// The path, with its leading slash, such as `/mcp/restify`.
    pub fn path(&self) -> String {
        format!("/{}", self.uri.trim_start_matches('/'))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Database {
    pub driver: String,
}

impl Database {
    /// Whether the database answers a boolean column as `0` or `1`, which is what PHP then shows
    /// for a column the model doesn't cast to `boolean`.
    pub fn booleans_are_integers(&self) -> bool {
        matches!(self.driver.as_str(), "sqlite" | "mysql" | "mariadb")
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Hashing {
    pub driver: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Sanctum {
    pub expiration: Option<Value>,
    pub token_prefix: Option<String>,
    /// Whether the `api` group logs single-page apps in with the session, as Sanctum's
    /// `statefulApi()` does.
    pub stateful: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Route {
    pub uri: String,
    pub name: Option<String>,
    pub middleware: Vec<String>,
}

/// An Eloquent model.
#[derive(Debug, Deserialize)]
pub(crate) struct Model {
    pub class: String,
    /// `None` for a model outside the application, such as Sanctum's `PersonalAccessToken`.
    pub file: Option<String>,
    pub table: String,
    pub key: Key,
    #[serde(default)]
    pub traits: Vec<String>,
    /// The names of the model's global scopes, without `SoftDeletingScope`. `None` for an export
    /// before this key existed, which is different from `Some` of an empty list: then the import
    /// can only guess from the model's code and traits.
    #[serde(default)]
    pub global_scopes: Option<Vec<String>>,
    /// Whether the model implements Laravel's `MustVerifyEmail`. Exports before this key existed
    /// leave it out.
    #[serde(default)]
    pub must_verify_email: bool,
    pub timestamps: Option<Timestamps>,
    pub soft_deletes: Option<SoftDeletes>,
    #[serde(default)]
    pub casts: BTreeMap<String, Value>,
    #[serde(default)]
    pub hidden: Vec<String>,
    #[serde(default)]
    pub appends: Vec<String>,
    #[serde(default)]
    pub columns: Vec<Column>,
    #[serde(default)]
    pub indexes: Vec<Index>,
    #[serde(default)]
    pub relations: Vec<Relation>,
    #[serde(default)]
    pub methods: Vec<Method>,
}

impl Model {
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|column| column.name == name)
    }

    /// The cast of a column as text, such as `decimal:2`, or `None` when there is none.
    pub fn cast(&self, column: &str) -> Option<&str> {
        self.casts.get(column).and_then(Value::as_str)
    }

    /// Whether the column is one of the model's managed timestamps or its soft-delete column,
    /// which Eloquent shows as dates without a cast.
    pub fn is_date_column(&self, column: &str) -> bool {
        let timestamps = self.timestamps.as_ref();
        timestamps.is_some_and(|t| t.created_at.as_deref() == Some(column) || t.updated_at.as_deref() == Some(column))
            || self.soft_deletes.as_ref().is_some_and(|soft| soft.column == column)
    }

    pub fn relation(&self, name: &str) -> Option<&Relation> {
        self.relations.iter().find(|relation| relation.name == name)
    }

    /// Whether the application wrote the model, as opposed to a package such as Sanctum.
    pub fn is_app_model(&self) -> bool {
        self.file.is_some()
    }

    /// A method the application wrote on the model, such as `booted`.
    pub fn method(&self, name: &str) -> Option<&Method> {
        self.methods.iter().find(|method| method.name == name)
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Key {
    pub name: String,
    /// Eloquent's `$keyType`: `int`, or `string` for a UUID or another text key.
    #[serde(rename = "type", default)]
    pub key_type: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Timestamps {
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SoftDeletes {
    pub column: String,
}

/// A column, as `Schema::getColumns()` describes it.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Column {
    pub name: String,
    pub type_name: String,
    #[serde(rename = "type")]
    pub full_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    #[serde(default)]
    pub auto_increment: bool,
}

/// An index, as `Schema::getIndexes()` describes it.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Index {
    /// The index's name in the PHP database, such as `posts_user_id_index`.
    #[serde(default)]
    pub name: Option<String>,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Relation {
    pub name: String,
    pub kind: String,
    pub related: String,
    #[serde(default)]
    pub keys: BTreeMap<String, Value>,
    pub pivot: Option<Pivot>,
}

impl Relation {
    pub fn key(&self, name: &str) -> Option<&str> {
        self.keys.get(name).and_then(Value::as_str)
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Pivot {
    pub table: String,
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub timestamps: bool,
    /// The pivot table's columns. Exports before this key existed leave it empty.
    #[serde(default)]
    pub table_columns: Vec<Column>,
    #[serde(default)]
    pub table_indexes: Vec<Index>,
}

/// A method the application wrote, with the span of its source.
#[derive(Debug, Deserialize)]
pub(crate) struct Method {
    pub name: String,
    #[serde(default)]
    pub overrides: bool,
    /// How many parameters the method takes. Exports before this key existed leave it out.
    #[serde(default)]
    pub parameters: Option<usize>,
    pub source: Option<String>,
    /// What the body does when it is one a generator leaves, such as `restify:repository`'s
    /// `indexQuery` that only returns its query: `returns_argument`, `returns_true`,
    /// `returns_false` or `calls_parent`. Exports before this key existed leave it out.
    #[serde(default)]
    pub trivial: Option<String>,
}

impl Method {
    /// Whether the method changes nothing: it only returns one of its arguments, or only calls
    /// the parent's method of the same name. The import writes nothing for it.
    pub fn does_nothing(&self) -> bool {
        matches!(self.trivial.as_deref(), Some("returns_argument" | "calls_parent"))
    }

    /// The answer of a method that only returns `true` or `false`, such as a generated policy
    /// method.
    pub fn always(&self) -> Option<bool> {
        match self.trivial.as_deref() {
            Some("returns_true") => Some(true),
            Some("returns_false") => Some(false),
            _ => None,
        }
    }
}

/// A repository.
#[derive(Debug, Deserialize)]
pub(crate) struct Repository {
    pub class: String,
    pub file: Option<String>,
    pub uri_key: String,
    #[serde(rename = "type")]
    pub resource_type: Option<String>,
    pub model: String,
    #[serde(rename = "static", default)]
    pub statics: BTreeMap<String, Value>,
    #[serde(default)]
    pub traits: Vec<String>,
    #[serde(default)]
    pub methods: Vec<Method>,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub views: BTreeMap<String, Option<Vec<usize>>>,
    #[serde(default)]
    pub related: Vec<RelatedEntry>,
    #[serde(default)]
    pub matches: Vec<Filter>,
    #[serde(default)]
    pub sorts: Vec<Filter>,
    #[serde(default)]
    pub searchables: Vec<Filter>,
    #[serde(default)]
    pub actions: Vec<Custom>,
    #[serde(default)]
    pub getters: Vec<Custom>,
    /// The advanced filters of `filters()`. Exports before this key existed leave it empty.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub filters: Vec<AdvancedFilter>,
    pub policy: Option<Policy>,
}

impl Repository {
    /// A public static property, such as `defaultPerPage`.
    pub fn statics(&self, name: &str) -> Option<&Value> {
        self.statics.get(name).filter(|value| !value.is_null())
    }

    /// A method the application wrote on the repository, such as `indexQuery`.
    pub fn method(&self, name: &str) -> Option<&Method> {
        self.methods.iter().find(|method| method.name == name)
    }

    /// A static list of strings, such as `groupBy` or `middleware`. Empty when it isn't set.
    pub fn static_strings(&self, name: &str) -> Vec<&str> {
        self.statics(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }

    /// Whether the repository uses a PHP trait, such as `HasMcpTools`, by its short name.
    pub fn uses_trait(&self, name: &str) -> bool {
        self.traits
            .iter()
            .any(|class| crate::import::names::basename(class) == name)
    }

    /// The fields of one kind of request, such as `store`, by their position in `fields`, or
    /// `None` when the manifest has no such view, so every field is in it. A view the export
    /// couldn't build is `null`, and has no field: it shows and writes nothing, since PHP's list
    /// is unknown. The export's issue says why, in `--check` and `MIGRATION.md`.
    pub fn view(&self, name: &str) -> Option<&[usize]> {
        self.views.get(name).map(|view| view.as_deref().unwrap_or(&[]))
    }
}

/// An option: a plain value, a closure or an object.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Opt {
    pub kind: String,
    #[serde(default)]
    pub value: Value,
    pub source: Option<String>,
    /// The class of an object option, such as a sort of the application's own.
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub negate: bool,
}

/// An on/off setting: a plain boolean, or the closure or object that decides it for each request.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Toggle {
    Fixed(bool),
    Dynamic(Opt),
}

impl Default for Toggle {
    fn default() -> Self {
        Self::Fixed(false)
    }
}

impl Toggle {
    pub fn is_on(&self) -> bool {
        matches!(self, Self::Fixed(true))
    }

    pub fn dynamic(&self) -> Option<&Opt> {
        match self {
            Self::Dynamic(option) => Some(option),
            Self::Fixed(_) => None,
        }
    }
}

/// A rule as written in PHP: a string such as `max:255`, or a rule object.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Rule {
    Text(String),
    Object {
        class: Option<String>,
        string: Option<String>,
    },
}

/// A field of a repository.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Field {
    pub attribute: Option<String>,
    pub key: String,
    #[serde(default)]
    pub class: String,
    pub computed: Option<Opt>,
    pub relation: Option<Value>,
    #[serde(default)]
    pub rules: BTreeMap<String, Vec<Rule>>,
    /// Custom messages by rule name. PHP writes an empty one as `[]`.
    #[serde(default)]
    pub messages: Value,
    #[serde(default)]
    pub hidden: Toggle,
    #[serde(default)]
    pub readonly: Toggle,
    #[serde(default = "on")]
    pub show_on_index: Toggle,
    #[serde(default = "on")]
    pub show_on_show: Toggle,
    #[serde(default)]
    pub hide_from_mcp: Toggle,
    pub default: Option<Opt>,
    pub value: Option<Opt>,
    pub description: Option<Opt>,
    #[serde(default)]
    pub callbacks: BTreeMap<String, Opt>,
    /// The pivot fields of a many-to-many field's `withPivot()`.
    #[serde(default)]
    pub pivots: Option<Vec<Field>>,
    /// How a `File` or `Image` field stores its upload. `None` for any other field.
    #[serde(default)]
    pub file: Option<FileField>,
}

/// How a `File` or `Image` field stores its upload: the manifest's `file` object.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct FileField {
    pub disk: String,
    /// The folder on the disk. PHP's default is `/`, the disk's root.
    pub path: String,
    /// The name every upload is stored under (`storeAs`): a fixed one, or a closure.
    pub store_as: Option<Opt>,
    /// The column that keeps the client's file name (`storeOriginalName`).
    pub original_name: Option<String>,
    /// The column that keeps the file's size (`storeSize`).
    pub size: Option<String>,
    pub prunable: bool,
    pub deletable: bool,
    /// The application's own code that stores the upload (`store(..)`). `None` when the field
    /// stores it itself.
    pub store: Option<Opt>,
    /// How the field shows the file: `full` (its URL), `temporary` (a temporary URL), or `None`
    /// (its path).
    pub url: Option<String>,
}

fn on() -> Toggle {
    Toggle::Fixed(true)
}

impl Field {
    /// The model attribute the field reads, which is its key when PHP gives no attribute.
    pub fn attribute(&self) -> &str {
        self.attribute.as_deref().unwrap_or(&self.key)
    }

    /// The custom message of a rule, such as the one for `required`.
    pub fn message(&self, rule: &str) -> Option<&str> {
        self.messages.get(rule).and_then(Value::as_str)
    }

    /// The rules of one kind of write, such as `store`.
    pub fn rules(&self, kind: &str) -> &[Rule] {
        self.rules.get(kind).map_or(&[], Vec::as_slice)
    }
}

/// An entry of `related()`.
#[derive(Debug, Deserialize)]
pub(crate) struct RelatedEntry {
    pub key: String,
    pub kind: String,
    pub relation: Option<String>,
    pub field: Option<Field>,
    pub using: Option<Opt>,
}

/// A match, a sort or a searchable column.
#[derive(Debug, Deserialize)]
pub(crate) struct Filter {
    /// `None` for a search through a relation, such as the author's name.
    pub column: Option<String>,
    /// The PHP class, such as `MatchFilter`, or the application's own filter class.
    #[serde(default)]
    pub class: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub relation: Option<Value>,
    pub using: Option<Opt>,
    pub can_see: Option<Opt>,
}

impl Filter {
    /// The column, or an empty text for a search through a relation.
    pub fn column(&self) -> &str {
        self.column.as_deref().unwrap_or_default()
    }
}

/// An advanced filter of `filters()`, such as a select of statuses.
#[derive(Debug, Deserialize)]
pub(crate) struct AdvancedFilter {
    pub class: String,
    pub file: Option<String>,
    /// The key clients name it by in `?filters=`.
    pub key: String,
    /// What `GET /{repository}/filters` lists for it: `type`, `title`, `options` and so on.
    #[serde(default)]
    pub listing: serde_json::Map<String, Value>,
    pub can_see: Option<Opt>,
    /// The span of its `filter()` method.
    pub filter: Option<String>,
    #[serde(default)]
    pub methods: Vec<Method>,
}

impl AdvancedFilter {
    /// A text of the listing, such as `title`, or `None` when it is empty.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.listing
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    }
}

/// Reads `null` as an empty list, as PHP writes a part it couldn't read.
fn null_as_empty<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

/// An action or a getter.
#[derive(Debug, Deserialize)]
pub(crate) struct Custom {
    pub class: String,
    pub file: Option<String>,
    pub uri_key: String,
    pub name: String,
    #[serde(default)]
    pub standalone: bool,
    #[serde(default)]
    pub destructive: bool,
    #[serde(default)]
    pub show_on_index: bool,
    #[serde(default)]
    pub show_on_show: bool,
    /// The rules of `rules()`, by attribute. PHP writes an empty list as `[]`.
    #[serde(default)]
    pub rules: Value,
    pub can_see: Option<Opt>,
    pub can_run: Option<Opt>,
    pub handle: Option<String>,
    #[serde(default)]
    pub excluded_middleware: Vec<Value>,
    #[serde(default)]
    pub methods: Vec<Method>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Policy {
    pub class: String,
    #[serde(default)]
    pub methods: Vec<Method>,
}

impl Policy {
    pub fn method(&self, name: &str) -> Option<&Method> {
        self.methods.iter().find(|method| method.name == name)
    }
}

/// The quoted code of a closure or a method.
#[derive(Debug, Deserialize)]
pub(crate) struct Source {
    pub file: String,
    pub start: u32,
    pub end: u32,
    pub code: String,
}
