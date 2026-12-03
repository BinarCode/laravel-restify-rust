//! `GET /{repository}/filters`: the advanced filters a request may use, and on demand the
//! columns it may filter, sort and search by, as Restify for PHP's `RepositoryFilterController`
//! lists them.

use laravel::model::Model;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::Params;
use crate::authorize;
use crate::definition::{Definition, definition};
use crate::field::MatchKind;
use crate::repository::Repository;

/// Lists the advanced filters the request may see, then what `?include=` names, such as
/// `?include=matches,sortables,searchables`. `?only=` lists just what it names, without the
/// advanced filters. A name the listing doesn't know adds nothing.
///
/// # Errors
///
/// Returns a `403` when the request may not use the repository.
pub(crate) async fn listing<R: Repository>(request: &Request, params: &Params) -> laravel::Result<Value> {
    authorize::repository::<R>(request).await?;
    let definition = definition::<R>();

    let named = |parameter: &str| -> Vec<Value> {
        params
            .get(parameter)
            .unwrap_or_default()
            .split(',')
            .flat_map(|kind| basic(&definition, kind))
            .collect()
    };

    let filters = if params.has("only") {
        named("only")
    } else {
        let mut filters: Vec<Value> = super::advanced::visible(&definition, request)
            .await?
            .into_iter()
            .map(|filter| filter.listed())
            .collect();
        if params.has("include") {
            filters.extend(named("include"));
        }
        filters
    };

    Ok(json!({ "data": filters }))
}

/// Lists one kind of the list's own parameters: `matches`, `sortables` or `searchables`.
///
/// A scope named with a dot, such as `users.attributes.name`, sorts by a related model's column
/// and isn't listed, and neither is a [`Scope::searching`](crate::Scope::searching): PHP lists
/// only its `$sort` and `$search`, not the sorts and searches of its relationships.
fn basic<R: Repository>(definition: &Definition<R>, kind: &str) -> Vec<Value> {
    let names = &definition.names;

    match kind {
        "matches" => {
            let mut matches: Vec<Value> = names
                .matches
                .iter()
                .map(|&(name, kind)| {
                    let description = described(kind.unwrap_or(MatchKind::Text), name);
                    listed("matches", kind.map_or("value", type_of), name, &description)
                })
                .collect();
            // Restify for PHP's default `$match` is the key, compared as a `string`.
            if matches.is_empty() {
                let key = R::Model::META.key.name();
                matches.push(listed("matches", "string", key, &described(MatchKind::Text, key)));
            }
            matches
        }
        "sortables" => names
            .sort
            .iter()
            .copied()
            .filter(|name| !name.contains('.'))
            .chain(names.default_sort.as_deref())
            .map(|name| listed("sortables", "value", name, ""))
            .collect(),
        "searchables" => names
            .search
            .iter()
            .map(|name| listed("searchables", "value", name, ""))
            .collect(),
        _ => Vec::new(),
    }
}

/// One of the list's own parameters, as PHP serializes its `MatchFilter`, `SortableFilter` and
/// `SearchableFilter`.
fn listed(key: &str, kind: &str, column: &str, description: &str) -> Value {
    json!({
        "type": kind,
        "advanced": false,
        "title": words(column),
        "description": description,
        "placeholder": "",
        "column": column,
        "key": key,
    })
}

/// The type a match is listed with: the name of PHP's `RestifySearchable::MATCH_*` constant.
fn type_of(kind: MatchKind) -> &'static str {
    match kind {
        MatchKind::Text => "text",
        MatchKind::Bool => "bool",
        MatchKind::Integer => "integer",
        MatchKind::Datetime => "datetime",
        MatchKind::Between => "between",
        MatchKind::Array => "array",
    }
}

/// The description PHP's `MatchFilter::defaultDescription` gives a match of this kind.
fn described(kind: MatchKind, name: &str) -> String {
    match kind {
        MatchKind::Between => {
            format!("Range match on {name} ({name}=min,max). Prefix with '-' to negate (-{name}=min,max).")
        }
        MatchKind::Datetime => format!(
            "Date match on {name} ({name}=YYYY-MM-DD, or {name}=start,end for a range). Prefix with '-' to negate (-{name}=YYYY-MM-DD)."
        ),
        MatchKind::Bool => {
            format!("Boolean match on {name} ({name}=true or {name}=false). Prefix with '-' to negate (-{name}=true).")
        }
        MatchKind::Array => format!(
            "Array match on {name} ({name}=value1,value2 matches any listed value). Prefix with '-' to negate (-{name}=value1,value2)."
        ),
        MatchKind::Text | MatchKind::Integer => {
            format!("Exact match on {name} ({name}=value). Prefix with '-' to negate (-{name}=value).")
        }
    }
}

/// A name in words, as PHP's `Str::title(Str::snake(Str::studly($name), ' '))` writes it:
/// `user_id` is `User Id`, `published-after` is `Published After`, `blog-posts` is `Blog Posts`,
/// and `tags.id` is `Tags.id`. The repository's `label` in the MCP tools' titles too.
pub(crate) fn words(name: &str) -> String {
    let studly = name.studly();

    studly
        .split_upper()
        .into_iter()
        .map(|word| word.to_lowercase().upper_first())
        .collect::<Vec<_>>()
        .join(" ")
}
