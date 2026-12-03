//! Fields: what a repository shows of a model, who sees it, and which columns clients may search,
//! filter and sort by.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::db::{Builder, Condition, Decode, Expr, Order};
use laravel::model::{Column, Model};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::files::{Shown, Upload};
use crate::query::Filter;
use crate::schema::Property;

pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where a resource is being shown. [`Repository::fields_for`](crate::Repository::fields_for)
/// gets it, and a field's `hide_from_*` methods refer to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum View {
    /// A list over HTTP, and the answer to a create or an update.
    Index,
    /// One record over HTTP.
    Show,
    /// A list an MCP tool returns, and the answer of the MCP tools that create or update.
    McpIndex,
    /// One record an MCP tool returns.
    McpShow,
}

impl View {
    /// Every view, in the order they are declared, which is how a
    /// [`Definition`](crate::definition::Definition) indexes them.
    pub(crate) const ALL: [Self; 4] = [Self::Index, Self::Show, Self::McpIndex, Self::McpShow];

    /// Whether the view lists records, where `hide_from_index` applies, or shows one.
    pub const fn is_index(self) -> bool {
        matches!(self, Self::Index | Self::McpIndex)
    }

    /// Whether an MCP tool is answering, where `hide_from_mcp` applies.
    pub const fn is_mcp(self) -> bool {
        matches!(self, Self::McpIndex | Self::McpShow)
    }
}

/// A check that depends on the request, such as on the logged-in user. Build one with
/// [`IntoGate`]: every method that takes a gate takes a `bool` or an async function.
pub type Gate =
    Arc<dyn for<'a> Fn(&'a Request) -> Pin<Box<dyn Future<Output = laravel::Result<bool>> + Send + 'a>> + Send + Sync>;

/// Asks an optional gate about the request. With no gate, the answer is `otherwise`.
pub(crate) async fn ask(gate: Option<&Gate>, request: &Request, otherwise: bool) -> laravel::Result<bool> {
    match gate {
        Some(gate) => gate(request).await,
        None => Ok(otherwise),
    }
}

/// What a field's gate methods, such as [`Field::can_see`], take: a `bool`, or an async function
/// or closure from the request to `laravel::Result<bool>`.
///
/// ```ignore
/// async fn is_admin(request: &Request) -> laravel::Result<bool> {
///     Ok(request.user::<User>().await?.is_some_and(|user| user.is_admin))
/// }
///
/// Field::new(User::email).can_see(is_admin)
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` isn't a gate",
    label = "expected a `bool`, or an `async fn(&Request) -> laravel::Result<bool>`",
    note = "write `async fn is_admin(request: &Request) -> laravel::Result<bool>` and pass `is_admin`"
)]
pub trait IntoGate {
    /// Returns the gate.
    fn into_gate(self) -> Gate;
}

impl IntoGate for bool {
    fn into_gate(self) -> Gate {
        Arc::new(move |_| Box::pin(async move { Ok(self) }))
    }
}

impl<F: for<'a> GateFn<'a>> IntoGate for F {
    fn into_gate(self) -> Gate {
        Arc::new(move |request| Box::pin(self.check(request)))
    }
}

/// An async function from the request to whether it passes. It exists so that the function's
/// future may borrow the request.
#[doc(hidden)]
pub trait GateFn<'a>: Send + Sync + 'static {
    type Future: Future<Output = laravel::Result<bool>> + Send + 'a;

    fn check(&self, request: &'a Request) -> Self::Future;
}

impl<'a, F, Fut> GateFn<'a> for F
where
    F: Fn(&'a Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = laravel::Result<bool>> + Send + 'a,
{
    type Future = Fut;

    fn check(&self, request: &'a Request) -> Fut {
        self(request)
    }
}

/// An async function from a model and the request to a value, for [`Field::computed_with`]. It
/// exists so that the function's future may borrow both.
#[doc(hidden)]
pub trait ComputeFn<'a, M: 'a>: Send + Sync + 'static {
    type Value: Property + Serialize;
    type Future: Future<Output = laravel::Result<Self::Value>> + Send + 'a;

    fn compute(&self, model: &'a M, request: &'a Request) -> Self::Future;
}

impl<'a, M: 'a, F, Fut, V> ComputeFn<'a, M> for F
where
    F: Fn(&'a M, &'a Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = laravel::Result<V>> + Send + 'a,
    V: Property + Serialize,
{
    type Value = V;
    type Future = Fut;

    fn compute(&self, model: &'a M, request: &'a Request) -> Fut {
        self(model, request)
    }
}

/// How a `?column=value` filter compares a column. The names are those of Restify for PHP's
/// `RestifySearchable::MATCH_*` constants.
///
/// A column's type picks its kind through [`Property::MATCH`]; [`Field::matchable_as`] picks
/// another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MatchKind {
    /// A text value (`MATCH_TEXT`).
    Text,
    /// `true` or `false` (`MATCH_BOOL`).
    Bool,
    /// A whole number (`MATCH_INTEGER`).
    Integer,
    /// A date or a time (`MATCH_DATETIME`).
    Datetime,
    /// A range of two values (`MATCH_BETWEEN`).
    Between,
    /// A list of values (`MATCH_ARRAY`).
    Array,
}

type FromRequest<M> = Box<dyn for<'a> Fn(&'a M, &'a Request) -> BoxFuture<'a, laravel::Result<Value>> + Send + Sync>;
type Resolve<M> = Box<dyn Fn(Value, &M) -> Value + Send + Sync>;

/// Where a field's value comes from.
enum Source<M> {
    /// The model alone: a column, or [`Field::computed`].
    Model(Box<dyn Fn(&M) -> Value + Send + Sync>),
    /// The model and the request: [`Field::computed_with`].
    Request(FromRequest<M>),
    /// Nowhere: [`Field::query_only`] is never shown.
    None,
}

/// What a query needs of a field's column. It is captured in [`Field::new`], the one place that
/// knows the column's type.
pub(crate) struct ColumnQuery {
    /// The column's name, which the list's parameters use whatever the field's label is.
    pub(crate) name: &'static str,
    /// The column, qualified with its table, such as `"posts"."title"`.
    pub(crate) expr: Expr,
    /// How the column's type is matched, from [`Property::MATCH`].
    pub(crate) kind: Option<MatchKind>,
    /// Parses one query-string value into a typed query value: [`Property::parse`].
    pub(crate) parse: fn(&str) -> Option<Expr>,
    /// Orders by the column, descending when given `true`.
    pub(crate) order: Box<dyn Fn(bool) -> Order + Send + Sync>,
}

/// Whether clients may filter by a field, and how.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Matching {
    Off,
    /// As the column's type says.
    ByType,
    As(MatchKind),
}

/// The gates on writing a field's key, which `Repository::Store` and `Repository::Update` hold.
#[derive(Default)]
pub(crate) struct WriteGates {
    pub(crate) store: Option<Gate>,
    pub(crate) update: Option<Gate>,
    pub(crate) patch: Option<Gate>,
    pub(crate) readonly: Option<Gate>,
}

/// One attribute of a resource: where its value comes from, who sees it, and whether clients may
/// search, filter or sort by it.
///
/// List them in [`Repository::fields`](crate::Repository::fields). A response shows the fields in
/// that order, and nothing else of the model:
///
/// ```ignore
/// fn fields() -> Vec<Field<Post>> {
///     vec![
///         Field::new(Post::title).searchable().matchable().sortable(),
///         Field::new(Post::body).searchable().hide_from_index(),
///         Field::computed("excerpt", |post: &Post| excerpt(post.body.as_deref())),
///         Field::new(Post::featured).can_see(is_admin),
///     ]
/// }
/// ```
pub struct Field<M> {
    pub(crate) name: &'static str,
    source: Source<M>,
    schema: Value,
    hide_from_index: bool,
    hide_from_show: bool,
    hide_from_mcp: bool,
    pub(crate) can_see: Option<Gate>,
    default: Option<Value>,
    resolve: Vec<Resolve<M>>,
    pub(crate) write: WriteGates,
    /// Whether the PHP model has no cast for the column, as [`Field::as_integer`] says. The answer
    /// to a write then shows the value as the client sent it.
    pub(crate) uncast: bool,
    pub(crate) column: Option<ColumnQuery>,
    /// How a [`Field::file`] or [`Field::image`] stores its upload.
    pub(crate) upload: Option<Upload<M>>,
    /// The file-field methods called on a field that isn't a file field.
    misuse: Vec<&'static str>,
    searchable: bool,
    matching: Matching,
    sortable: bool,
    groupable: bool,
}

impl<M: Model> Field<M> {
    fn from(name: &'static str, source: Source<M>, schema: Value, column: Option<ColumnQuery>) -> Self {
        Self {
            name,
            source,
            schema,
            hide_from_index: false,
            hide_from_show: false,
            hide_from_mcp: false,
            can_see: None,
            default: None,
            resolve: Vec::new(),
            write: WriteGates::default(),
            uncast: false,
            column,
            upload: None,
            misuse: Vec::new(),
            searchable: false,
            matching: Matching::Off,
            sortable: false,
            groupable: false,
        }
    }

    fn query_of<T: Property + Decode + Send + Sync + 'static>(column: Column<M, T>) -> ColumnQuery {
        ColumnQuery {
            name: column.name(),
            expr: column.expr(),
            kind: T::MATCH,
            parse: T::parse,
            order: Box::new(move |descending| if descending { column.desc() } else { column.asc() }),
        }
    }

    /// Shows a column of the model, such as `Field::new(Post::title)`. The attribute is named
    /// after the column, and its JSON is what [`Property::wire`] writes for the column's type.
    pub fn new<T>(column: Column<M, T>) -> Self
    where
        T: Property + Serialize + Decode + Send + Sync + 'static,
    {
        Self::from(
            column.name(),
            Source::Model(Box::new(move |model| crate::model::read(&column, model).wire())),
            T::property(),
            Some(Self::query_of(column)),
        )
    }

    /// Shows a value computed from the model, such as an excerpt of a post's body. Clients can't
    /// write it, search it, filter by it or sort by it.
    pub fn computed<V, F>(name: &'static str, value: F) -> Self
    where
        V: Property + Serialize,
        F: Fn(&M) -> V + Send + Sync + 'static,
    {
        Self::from(
            name,
            Source::Model(Box::new(move |model| value(model).wire())),
            V::property(),
            None,
        )
    }

    /// Shows a value computed from the model and the request, such as whether the logged-in user
    /// wrote the post. `value` is an `async fn(&Post, &Request) -> laravel::Result<V>`, and it
    /// runs once for each record a response shows.
    pub fn computed_with<F>(name: &'static str, value: F) -> Self
    where
        F: for<'a> ComputeFn<'a, M>,
    {
        Self::from(
            name,
            Source::Request(Box::new(move |model, request| {
                let value = value.compute(model, request);
                Box::pin(async move { Ok(value.await?.wire()) })
            })),
            <F as ComputeFn<'_, M>>::Value::property(),
            None,
        )
    }

    /// Lets clients filter or sort by a column that no response shows. Follow it with
    /// [`matchable`](Self::matchable) or [`sortable`](Self::sortable).
    pub fn query_only<T>(column: Column<M, T>) -> Self
    where
        T: Property + Decode + Send + Sync + 'static,
    {
        Self::from(column.name(), Source::None, T::property(), Some(Self::query_of(column)))
    }

    /// Stores a file the client uploads, as Restify for PHP's `File` field does, and shows the
    /// file's path on the disk, such as `documents/7kQ2…x9.pdf`.
    ///
    /// The column holds the path. The upload itself is a field of the repository's input structs
    /// with the column's name, of type `UploadedFile` (or `Sometimes<UploadedFile>`), marked
    /// `#[fill(skip)]` and carrying the file's rules, such as
    /// `#[validate(mimes("pdf"), max_kilobytes(1024))]`. A client sends it in a
    /// `multipart/form-data` body. Restify stores it on the `public` disk under a random name,
    /// unless [`disk`](Self::disk), [`path`](Self::path) or [`store_as`](Self::store_as) say
    /// otherwise.
    ///
    /// ```ignore
    /// Field::file(Document::attachment)
    ///     .path("documents")
    ///     .store_original_name(Document::attachment_name)
    ///     .store_size(Document::attachment_size)
    ///     .prunable()
    /// ```
    pub fn file(column: Column<M, Option<String>>) -> Self {
        let mut field = Self::new(column);
        field.upload = Some(Upload::new(column, Shown::Path));
        field
    }

    /// Stores an image the client uploads, as [`file`](Self::file) does, and shows the image's
    /// URL on the disk, as Restify for PHP's `Image` field does. While the file is missing from
    /// the disk the attribute is `null`, or the field's [`default`](Self::default).
    ///
    /// Check the upload with the `image` rule on the input's field: the field itself accepts any
    /// file, as PHP's does.
    pub fn image(column: Column<M, Option<String>>) -> Self {
        let mut field = Self::new(column);
        field.upload = Some(Upload::new(column, Shown::Image));
        field
    }

    /// Applies `change` to the settings of a file field. On any other field it is a mistake,
    /// which the application refuses to start with.
    fn upload_with(mut self, method: &'static str, change: impl FnOnce(&mut Upload<M>)) -> Self {
        match &mut self.upload {
            Some(upload) => change(upload),
            None => self.misuse.push(method),
        }
        self
    }

    /// Stores the file field's uploads on this disk of `laravel::storage`, such as `"s3"`,
    /// instead of `"public"`.
    #[must_use]
    pub fn disk(self, name: &'static str) -> Self {
        self.upload_with("disk", |upload| upload.disk(name))
    }

    /// Stores the file field's uploads in this folder of the disk, such as `"avatars"`, instead of
    /// at the disk's root.
    #[must_use]
    pub fn path(self, folder: &'static str) -> Self {
        self.upload_with("path", |upload| upload.path(folder))
    }

    /// Stores the file field's uploads under this name instead of a random one. The extension of
    /// the client's file name is added when the name doesn't end with it, as in PHP, so
    /// `store_as("avatar")` stores `photo.png` as `avatar.png`. Each upload replaces the file of
    /// that name.
    #[must_use]
    pub fn store_as(self, name: &'static str) -> Self {
        self.upload_with("store_as", |upload| upload.store_as(name))
    }

    /// Writes the name of the client's file, such as `report.pdf`, to this column on each upload.
    /// The name never holds a folder: the framework keeps only what follows the last `/` or `\`.
    #[must_use]
    pub fn store_original_name(self, column: Column<M, Option<String>>) -> Self {
        self.upload_with("store_original_name", |upload| upload.original_name(column))
    }

    /// Writes the size of each upload, in bytes, to this column.
    #[must_use]
    pub fn store_size(self, column: Column<M, Option<i64>>) -> Self {
        self.upload_with("store_size", |upload| upload.size(column))
    }

    /// Deletes the old file when a new upload replaces it, and when the model is deleted, as
    /// PHP's `prunable()` does. A bulk delete leaves the files, as in PHP.
    #[must_use]
    pub fn prunable(self) -> Self {
        self.upload_with("prunable", |upload| upload.prunable = true)
    }

    /// Whether clients may delete the file with `DELETE /api/restify/{repository}/{id}/field/{column}`,
    /// which needs the update permission. A file field is deletable unless this says `false`.
    #[must_use]
    pub fn deletable(self, deletable: bool) -> Self {
        self.upload_with("deletable", |upload| upload.deletable = deletable)
    }

    /// Shows the file's URL on its disk instead of its path, as PHP's `resolveUsingFullUrl()`
    /// does. An image field always shows its URL.
    #[must_use]
    pub fn url(self) -> Self {
        self.upload_with("url", Upload::show_url)
    }

    /// Shows the attribute under another name than the column's.
    #[must_use]
    pub fn label(mut self, name: &'static str) -> Self {
        self.name = name;
        self
    }

    /// Leaves the attribute out of lists, and out of the answer to a create or an update.
    #[must_use]
    pub fn hide_from_index(mut self) -> Self {
        self.hide_from_index = true;
        self
    }

    /// Leaves the attribute out when one record is shown.
    #[must_use]
    pub fn hide_from_show(mut self) -> Self {
        self.hide_from_show = true;
        self
    }

    /// Leaves the attribute out of what the MCP tools return.
    #[must_use]
    pub fn hide_from_mcp(mut self) -> Self {
        self.hide_from_mcp = true;
        self
    }

    /// Shows the attribute only to the requests that pass `gate`, such as only to admins. The gate
    /// runs once for a request, not once for each record.
    #[must_use]
    pub fn can_see(mut self, gate: impl IntoGate) -> Self {
        self.can_see = Some(gate.into_gate());
        self
    }

    /// Shows `value` when the attribute would be `null`.
    #[must_use]
    pub fn default(mut self, value: impl Serialize) -> Self {
        self.default = Some(serde_json::to_value(value).unwrap_or(Value::Null));
        self
    }

    /// Changes the attribute's JSON before it is shown. `with` gets the JSON and the model.
    #[must_use]
    pub fn resolve(mut self, with: impl Fn(Value, &M) -> Value + Send + Sync + 'static) -> Self {
        self.resolve.push(Box::new(with));
        self
    }

    /// Shows a boolean as `0` or `1`.
    ///
    /// Use it when the PHP application's model doesn't cast the column to `boolean` and its
    /// database is SQLite or MySQL: Restify for PHP then shows what the database returns.
    ///
    /// The answer to a create or an update shows the value as the request sent it, such as `true`,
    /// because Restify for PHP answers with the model it just filled.
    #[must_use]
    pub fn as_integer(mut self) -> Self {
        self.schema = json!({ "type": "integer", "enum": [0, 1] });
        self.uncast = true;
        self.resolve(|value, _| match value {
            Value::Bool(value) => Value::from(u8::from(value)),
            other => other,
        })
    }

    /// Shows a number as a string with exactly `count` decimals, such as `"4.50"`, as Eloquent's
    /// `decimal:2` cast does. Further digits are rounded away.
    #[must_use]
    pub fn decimals(mut self, count: u32) -> Self {
        let nullable = match &self.schema["type"] {
            Value::Array(types) => types.iter().any(|kind| kind == "null"),
            _ => false,
        };
        self.schema = if nullable {
            json!({ "type": ["string", "null"] })
        } else {
            json!({ "type": "string" })
        };
        self.resolve(move |value, _| with_decimals(value, count))
    }

    /// Describes the attribute in the OpenAPI document.
    #[must_use]
    pub fn description(mut self, text: &'static str) -> Self {
        if let Value::Object(schema) = &mut self.schema {
            schema.insert("description".to_owned(), text.into());
        }
        self
    }

    /// Lets only the requests that pass `gate` set the field when creating a record. The gate is on
    /// the key of [`Repository::Store`](crate::Repository::Store) with the column's name.
    ///
    /// Restify validates the whole input first, then drops the key when the gate refuses, so the
    /// record is created without it. The key must be optional in the input, such as
    /// `Sometimes<T>`; the application refuses to start otherwise. A bulk create asks the gate too,
    /// for each item.
    #[must_use]
    pub fn can_store(mut self, gate: impl IntoGate) -> Self {
        self.write.store = Some(gate.into_gate());
        self
    }

    /// Lets only the requests that pass `gate` set the field with `PUT` or `POST /{id}`. The gate is
    /// on the key of [`Repository::Update`](crate::Repository::Update) with the column's name.
    ///
    /// When the gate refuses, the key is dropped and the rest of the update goes through. A
    /// `PATCH` doesn't ask this gate, as in Restify for PHP: use [`can_patch`](Self::can_patch) for
    /// it. A bulk update asks the gate too, for each item.
    #[must_use]
    pub fn can_update(mut self, gate: impl IntoGate) -> Self {
        self.write.update = Some(gate.into_gate());
        self
    }

    /// Lets only the requests that pass `gate` set the field with `PATCH`. When the gate refuses,
    /// the key is dropped and the rest of the update goes through.
    #[must_use]
    pub fn can_patch(mut self, gate: impl IntoGate) -> Self {
        self.write.patch = Some(gate.into_gate());
        self
    }

    /// Ignores what the requests that pass `gate` send for the field, in a create and an update,
    /// bulk ones included. The key must be optional in the input, as for
    /// [`can_store`](Self::can_store).
    #[must_use]
    pub fn readonly_when(mut self, gate: impl IntoGate) -> Self {
        self.write.readonly = Some(gate.into_gate());
        self
    }

    /// Lets `?search=` look in the column.
    #[must_use]
    pub fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    /// Lets clients filter by the column, such as `?votes=10`, compared as the column's type
    /// says in [`Property::MATCH`].
    #[must_use]
    pub fn matchable(mut self) -> Self {
        self.matching = Matching::ByType;
        self
    }

    /// Lets clients filter by the column, compared as `kind` says rather than as its type does.
    #[must_use]
    pub fn matchable_as(mut self, kind: MatchKind) -> Self {
        self.matching = Matching::As(kind);
        self
    }

    /// Lets clients sort by the column, such as `?sort=-votes`.
    #[must_use]
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }

    /// Lets clients group the list by the column, such as `?group_by=user_id`: Restify for PHP's
    /// `$groupBy`.
    #[must_use]
    pub fn groupable(mut self) -> Self {
        self.groupable = true;
        self
    }
}

impl<M> Field<M> {
    /// Whether `view` may show the field at all, before its `can_see` gate is asked.
    pub(crate) fn shown_in(&self, view: View) -> bool {
        let hidden = if view.is_index() {
            self.hide_from_index
        } else {
            self.hide_from_show
        };

        !matches!(self.source, Source::None) && !hidden && !(view.is_mcp() && self.hide_from_mcp)
    }

    /// Returns the attribute's JSON for one model.
    pub(crate) async fn value(&self, model: &M, request: &Request) -> laravel::Result<Value> {
        let mut value = match &self.source {
            Source::Model(read) => read(model),
            Source::Request(read) => read(model, request).await?,
            Source::None => Value::Null,
        };
        if let (Some(upload), Value::String(path)) = (&self.upload, &value) {
            value = upload.show(path).await?;
        }

        Ok(self.shown(value, model))
    }

    /// Returns what the attribute shows for a stored `value`: the `resolve` changes, then the
    /// [`default`](Self::default) when the result is `null`, as PHP's `Field::serializeToValue`
    /// does (`$this->value ?? $this->resolveDefaultValue($request)`).
    ///
    /// A write's answer passes `null` for a column the write didn't fill, because PHP answers with
    /// the model it filled, whose unfilled attributes are `null`.
    pub(crate) fn shown(&self, mut value: Value, model: &M) -> Value {
        for resolve in &self.resolve {
            value = resolve(value, model);
        }

        match (&self.default, value) {
            (Some(default), Value::Null) => default.clone(),
            (_, value) => value,
        }
    }

    /// The attribute's JSON Schema, for the OpenAPI document.
    #[cfg(feature = "openapi")]
    pub(crate) fn schema(&self) -> &Value {
        &self.schema
    }

    /// The column `?search=` looks in, when the field is searchable.
    pub(crate) fn search(&self) -> Option<&ColumnQuery> {
        self.column.as_ref().filter(|_| self.searchable)
    }

    /// The column clients may filter by and how it's compared, when the field is matchable.
    pub(crate) fn matching(&self) -> Option<(MatchKind, &ColumnQuery)> {
        let column = self.column.as_ref()?;
        let kind = match self.matching {
            Matching::Off => None,
            Matching::ByType => column.kind,
            Matching::As(kind) => Some(kind),
        };

        kind.map(|kind| (kind, column))
    }

    /// The column clients may sort by, when the field is sortable.
    pub(crate) fn sorting(&self) -> Option<&ColumnQuery> {
        self.column.as_ref().filter(|_| self.sortable)
    }

    /// The column clients may group by, when the field is groupable.
    pub(crate) fn grouping(&self) -> Option<&ColumnQuery> {
        self.column.as_ref().filter(|_| self.groupable)
    }

    /// Makes each column searchable, matchable, sortable and groupable through one field at most:
    /// the first that says so. PHP lists a column once in `$search`, `$match` and `$sort`, but two
    /// fields may name the same column, such as one shown and one hidden. Without this, the column
    /// would be listed twice, in the MCP tools' descriptions and in `/filters`.
    pub(crate) fn declare_each_column_once(fields: &mut [Self]) {
        let mut searched = Vec::new();
        let mut matched = Vec::new();
        let mut sorted = Vec::new();
        let mut grouped = Vec::new();

        for field in fields {
            let Some(name) = field.column.as_ref().map(|column| column.name) else {
                continue;
            };
            field.searchable = first(&mut searched, name, field.searchable);
            field.sortable = first(&mut sorted, name, field.sortable);
            field.groupable = first(&mut grouped, name, field.groupable);
            if !first(&mut matched, name, field.matching != Matching::Off) {
                field.matching = Matching::Off;
            }
        }
    }

    /// Returns what's wrong with how the field was declared, for the application to refuse to
    /// start with.
    pub(crate) fn problems(&self, repository: &str) -> Vec<String> {
        let name = self.name;
        let mut problems = Vec::new();

        if self.column.is_none()
            && (self.searchable || self.sortable || self.groupable || self.matching != Matching::Off)
        {
            problems.push(format!(
                "The {repository} field `{name}` is computed, so clients can't search, filter, sort or group by it: no column holds it. Remove `searchable`, `matchable`, `sortable` and `groupable` from it, or list a `Scope` in `Repository::scopes`."
            ));
        }
        // A type without `Property::MATCH` has no `Property::parse` either, so no filter value
        // could equal a row: whatever kind `matchable_as` names, every filter would keep no row.
        let unreadable = self.column.as_ref().is_some_and(|column| column.kind.is_none());
        match self.matching {
            Matching::ByType if unreadable => problems.push(format!(
                "The {repository} field `{name}` is `matchable`, but its column's type doesn't say how to compare it. Set `Property::MATCH` and `Property::parse` for the type, or filter with a `Scope::matching` in `Repository::scopes`."
            )),
            Matching::As(kind) if unreadable => problems.push(format!(
                "The {repository} field `{name}` is `matchable_as(MatchKind::{kind:?})`, but its column's type can't read a filter's value, so every filter would keep no row. Set `Property::MATCH` and `Property::parse` for the type, or filter with a `Scope::matching` in `Repository::scopes`."
            )),
            _ => {}
        }
        for method in &self.misuse {
            problems.push(format!(
                "The {repository} field `{name}` calls `{method}`, which only a file field has. Declare it with `Field::file` or `Field::image`, or remove `{method}`."
            ));
        }

        problems
    }
}

/// Whether a field that says `on` keeps it: only when no earlier field said so for `column`,
/// which `seen` lists.
fn first(seen: &mut Vec<&'static str>, column: &'static str, on: bool) -> bool {
    if !on || seen.contains(&column) {
        return false;
    }
    seen.push(column);

    true
}

/// Returns a number, or a string that holds one, as a string with exactly `count` decimals. A
/// half rounds away from zero, as Eloquent's `decimal` cast rounds.
fn with_decimals(value: Value, count: u32) -> Value {
    let text = match &value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return value,
    };
    let (Ok(number), Ok(half)) = (
        text.parse::<Decimal>(),
        format!("0.{}5", "0".repeat(count as usize)).parse::<Decimal>(),
    ) else {
        return value;
    };
    // `with_scale` cuts the further digits off, so adding half of the last shown digit first
    // rounds the magnitude half up.
    let magnitude = [number.abs(), half]
        .into_iter()
        .sum::<Decimal>()
        .with_scale(i64::from(count));
    let rounded = if number == number.abs() { magnitude } else { -magnitude };

    Value::String(rounded.to_string())
}

type MatchScope<M> = Box<dyn Fn(Builder<M>, &str, bool) -> Builder<M> + Send + Sync>;
type SortScope<M> = Box<dyn Fn(Builder<M>, bool) -> Builder<M> + Send + Sync>;
type SearchScope = Box<dyn Fn(&str) -> Condition + Send + Sync>;

/// What a [`Scope`] does to the list's query.
pub(crate) enum ScopeKind<M> {
    /// Filters by the value of `?name=value`. The `bool` is `true` for `?-name=value`.
    Match(MatchScope<M>),
    /// Sorts for `?sort=name`. The `bool` is `true` for `?sort=-name`.
    Sort(SortScope<M>),
    /// One more way `?search=` finds a row, given the term.
    Search(SearchScope),
    /// An advanced filter, which `?filters=` applies.
    Advanced(Box<Filter<M>>),
}

/// A filter, a sort or a search that isn't one column, such as posts with at least a number of
/// comments, or an advanced filter.
///
/// List them in [`Repository::scopes`](crate::Repository::scopes):
///
/// ```ignore
/// fn scopes() -> Vec<Scope<Post>> {
///     vec![Scope::matching("published", |posts, value, negated| {
///         if (value == "true") != negated {
///             posts.filter(Post::published_at.is_not_null())
///         } else {
///             posts.filter(Post::published_at.is_null())
///         }
///     })]
/// }
/// ```
pub struct Scope<M> {
    pub(crate) name: &'static str,
    pub(crate) kind: ScopeKind<M>,
}

impl<M: Model> Scope<M> {
    /// Filters the list when the request has `?name=value`. `apply` gets the query, the value,
    /// and whether the client negated the filter with `?-name=value`.
    pub fn matching(
        name: &'static str,
        apply: impl Fn(Builder<M>, &str, bool) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name,
            kind: ScopeKind::Match(Box::new(apply)),
        }
    }

    /// Sorts the list when the request has `?sort=name`. `apply` gets the query, and whether the
    /// client asked for the descending order with `?sort=-name`.
    pub fn sorting(name: &'static str, apply: impl Fn(Builder<M>, bool) -> Builder<M> + Send + Sync + 'static) -> Self {
        Self {
            name,
            kind: ScopeKind::Sort(Box::new(apply)),
        }
    }

    /// Adds a condition to `?search=`: a row is kept when it meets this condition or any
    /// searchable column contains the term. `condition` gets the term. Use it to search a related
    /// model's column, such as the author's name, with a subquery. `name` is what the
    /// `/filters` listing shows.
    pub fn searching(name: &'static str, condition: impl Fn(&str) -> Condition + Send + Sync + 'static) -> Self {
        Self {
            name,
            kind: ScopeKind::Search(Box::new(condition)),
        }
    }

    /// Lets clients apply an advanced filter with `?filters=`. See [`Filter`].
    pub fn advanced(filter: Filter<M>) -> Self {
        Self {
            name: filter.key,
            kind: ScopeKind::Advanced(Box::new(filter)),
        }
    }
}
