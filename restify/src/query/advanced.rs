//! Advanced filters: `?filters=`, a base64-encoded JSON list such as
//! `[{"key": "status", "value": "draft"}]`, and the same list in the body of
//! `POST /{repository}/apply-restify-advanced-filters`. Each item names one of the repository's
//! [`Filter`]s by its key, as Restify for PHP's `AdvancedFiltersCollection` reads them.

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use laravel::db::Builder;
use laravel::prelude::*;
use laravel::validation::Rules;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::Params;
use crate::definition::Definition;
use crate::error;
use crate::field::{Gate, IntoGate, ScopeKind, ask};
use crate::repository::Repository;

type Apply<M> = Box<dyn Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync>;

/// A filter a client applies by its key, with a value of any JSON shape: Restify for PHP's
/// advanced filters, such as `SelectFilter` and `BooleanFilter`.
///
/// List each in [`Repository::scopes`](crate::Repository::scopes) with
/// [`Scope::advanced`](crate::Scope::advanced). `GET /posts/filters` lists them for a frontend to
/// draw, and `?filters=` applies them:
///
/// ```ignore
/// fn scopes() -> Vec<Scope<Post>> {
///     vec![Scope::advanced(
///         Filter::select("status", |posts, value, _rest| match value.as_str() {
///             Some("published") => posts.filter(Post::published_at.is_not_null()),
///             Some("draft") => posts.filter(Post::published_at.is_null()),
///             _ => posts,
///         })
///         .title("Status")
///         .option("Published", "published")
///         .option("Draft", "draft"),
///     )]
/// }
/// ```
///
/// The function gets the query, the item's `value` (`null` when the item has none), and the
/// item's other keys, such as an `operator` the frontend sends next to the value.
pub struct Filter<M> {
    pub(crate) key: &'static str,
    kind: &'static str,
    title: Option<&'static str>,
    description: &'static str,
    placeholder: &'static str,
    options: Vec<(Value, Value)>,
    rules: Option<(Value, Rules)>,
    meta: Map<String, Value>,
    can_see: Option<Gate>,
    apply: Apply<M>,
}

impl<M> Filter<M> {
    fn of(
        kind: &'static str,
        key: &'static str,
        apply: impl Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self {
            key,
            kind,
            title: None,
            description: "",
            placeholder: "",
            options: Vec::new(),
            rules: None,
            meta: Map::new(),
            can_see: None,
            apply: Box::new(apply),
        }
    }

    /// A filter whose value is anything the frontend sends: PHP's plain `AdvancedFilter`, listed
    /// with the type `value`.
    pub fn value(
        key: &'static str,
        apply: impl Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self::of("value", key, apply)
    }

    /// A filter of yes-or-no choices, listed with the type `boolean`: PHP's `BooleanFilter`. Its
    /// value is usually an object such as `{"featured": true}`, one key for each option.
    pub fn boolean(
        key: &'static str,
        apply: impl Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self::of("boolean", key, apply)
    }

    /// A filter whose value is one of its options, listed with the type `select`: PHP's
    /// `SelectFilter`.
    pub fn select(
        key: &'static str,
        apply: impl Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self::of("select", key, apply)
    }

    /// A filter whose value is a list of its options, listed with the type `multiselect`: PHP's
    /// `MultiSelectFilter`.
    pub fn multiselect(
        key: &'static str,
        apply: impl Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self::of("multiselect", key, apply)
    }

    /// A filter whose value is a date or a time, listed with the type `timestamp`: PHP's
    /// `TimestampFilter`.
    pub fn timestamp(
        key: &'static str,
        apply: impl Fn(Builder<M>, &Value, &Map<String, Value>) -> Builder<M> + Send + Sync + 'static,
    ) -> Self {
        Self::of("timestamp", key, apply)
    }

    /// The title the listing shows. Defaults to the key in words, such as `Published After` for
    /// `published-after`.
    #[must_use]
    pub fn title(mut self, title: &'static str) -> Self {
        self.title = Some(title);
        self
    }

    /// The description the listing shows. Defaults to none.
    #[must_use]
    pub fn description(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    /// The placeholder the listing shows, such as `YYYY-MM-DD`. Defaults to none.
    #[must_use]
    pub fn placeholder(mut self, placeholder: &'static str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Adds an option to the listing: what a person reads, and the value the frontend sends.
    ///
    /// The listing shows it as Restify for PHP does, with the two swapped:
    /// `{"label": value, "property": label}`.
    #[must_use]
    pub fn option(mut self, label: impl Serialize, value: impl Serialize) -> Self {
        self.options.push((
            serde_json::to_value(label).unwrap_or(Value::Null),
            serde_json::to_value(value).unwrap_or(Value::Null),
        ));
        self
    }

    /// Validates the value before the filter runs, when it is an object or a list, as Restify for
    /// PHP validates it. An invalid value answers `422`, as a create does.
    ///
    /// `listed` is what the listing shows as the filter's `rules`, such as
    /// `json!({"featured": ["required", "boolean"]})`: the framework's `Rules` can't be written
    /// out as PHP's rule names.
    #[must_use]
    pub fn rules(mut self, listed: Value, rules: Rules) -> Self {
        self.rules = Some((listed, rules));
        self
    }

    /// Adds a key to the filter in the listing, such as the operators a frontend offers. PHP's
    /// `meta()`.
    #[must_use]
    pub fn meta(mut self, key: &str, value: impl Serialize) -> Self {
        self.meta
            .insert(key.to_owned(), serde_json::to_value(value).unwrap_or(Value::Null));
        self
    }

    /// Lists and applies the filter only for the requests that pass `gate`, such as only for
    /// admins. Other requests don't see it, and an item that names it is ignored.
    #[must_use]
    pub fn can_see(mut self, gate: impl IntoGate) -> Self {
        self.can_see = Some(gate.into_gate());
        self
    }

    /// The filter as `GET /{repository}/filters` lists it.
    pub(super) fn listed(&self) -> Value {
        let mut listed = json!({
            "type": self.kind,
            "advanced": true,
            "title": self.title.map_or_else(|| super::listing::words(self.key), str::to_owned),
            "description": self.description,
            "placeholder": self.placeholder,
            "column": null,
            "key": self.key,
            "rules": self.rules.as_ref().map_or_else(|| json!([]), |(listed, _)| listed.clone()),
            "options": self.options.iter().map(|(label, value)| json!({ "label": value, "property": label })).collect::<Vec<_>>(),
        });
        if let Value::Object(listed) = &mut listed {
            listed.extend(self.meta.clone());
        }

        listed
    }
}

/// Returns the advanced filters the request may see, in the order the repository lists them.
pub(super) async fn visible<'d, R: Repository>(
    definition: &'d Definition<R>,
    request: &Request,
) -> laravel::Result<Vec<&'d Filter<R::Model>>> {
    let mut visible = Vec::new();

    for scope in &definition.scopes {
        if let ScopeKind::Advanced(filter) = &scope.kind
            && ask(filter.can_see.as_ref(), request, true).await?
        {
            visible.push(filter.as_ref());
        }
    }

    Ok(visible)
}

/// Applies the filters the request names.
///
/// Every item is read and validated first, in order, then each filter runs. An item that isn't an
/// object, or whose `key` names no filter the request may see, is ignored.
///
/// # Errors
///
/// Returns a `422` when a value fails its filter's rules, or when the filters can't be read:
/// `?filters=` that isn't a base64-encoded JSON list, or a body's `filters` that isn't a list.
/// Restify for PHP answers the second with a `500`, a PHP bug.
pub(super) async fn apply<R: Repository>(
    definition: &Definition<R>,
    params: &Params,
    request: &Request,
    mut query: Builder<R::Model>,
) -> laravel::Result<Builder<R::Model>> {
    let items = sent(params)?;
    if items.is_empty() {
        return Ok(query);
    }

    let filters = visible(definition, request).await?;
    let mut chosen = Vec::new();
    for item in items {
        let Value::Object(mut rest) = item else {
            continue;
        };
        let Some(filter) = filters
            .iter()
            .find(|filter| rest.get("key").and_then(Value::as_str) == Some(filter.key))
        else {
            continue;
        };
        rest.remove("key");
        let value = rest.remove("value").unwrap_or(Value::Null);
        validate(filter, &value).await?;
        chosen.push((filter, value, rest));
    }

    for (filter, value, rest) in chosen {
        query = (filter.apply)(query, &value, &rest);
    }

    Ok(query)
}

/// Validates an object or list value with the filter's rules. Any other value isn't validated, as
/// in PHP.
async fn validate<M>(filter: &Filter<M>, value: &Value) -> laravel::Result<()> {
    let input: Map<String, Value> = match value {
        Value::Object(input) => input.clone(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect(),
        _ => return Ok(()),
    };

    match &filter.rules {
        Some((_, rules)) => Ok(rules.validate(&input).await?),
        None => Ok(()),
    }
}

/// Returns the items the request sends: the body's list for `apply-restify-advanced-filters`, or
/// else the decoded `?filters=`. A JSON object counts as the list of its values, and `null` as an
/// empty list, as PHP's collections read them.
fn sent(params: &Params) -> laravel::Result<Vec<Value>> {
    let (decoded, in_body) = match (params.filters(), params.get("filters")) {
        (Some(filters), _) => (filters.clone(), true),
        (None, Some(text)) => (decode(text).ok_or_else(|| error::malformed_filters(false))?, false),
        (None, None) => return Ok(Vec::new()),
    };

    match decoded {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => Ok(items),
        Value::Object(items) => Ok(items.into_iter().map(|(_, item)| item).collect()),
        _ => Err(error::malformed_filters(in_body)),
    }
}

/// Decodes `?filters=` as PHP's `base64_decode` does when it isn't strict: characters outside the
/// base64 alphabet, padding included, are skipped, and a last character that can't make a byte
/// is dropped. Returns `None` when the text isn't base64-encoded JSON.
fn decode(text: &str) -> Option<Value> {
    let mut letters: String = text
        .chars()
        .filter(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '+' | '/'))
        .collect();
    if letters.len() % 4 == 1 {
        letters.pop();
    }
    let lenient = GeneralPurpose::new(
        &STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::RequireNone),
    );
    let bytes = lenient.decode(letters).ok()?;

    serde_json::from_slice(&bytes).ok()
}
