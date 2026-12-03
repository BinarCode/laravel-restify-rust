//! Comparing an answer with PHP's: what a step may leave out, and every value that differs.

use std::collections::BTreeSet;

use serde_json::Value;

use super::Divergence;

/// An answer's body as compared: `null` when empty, its JSON, or else its text.
pub(super) fn body(text: String) -> Value {
    if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }
}

/// The media type of a `content-type` header, such as `application/json` for
/// `application/json; charset=UTF-8`.
pub(super) fn media_type(content_type: Option<&str>) -> Option<String> {
    content_type.map(|value| value.split(';').next().unwrap_or_default().trim().to_ascii_lowercase())
}

/// A URL as its path and its decoded query parameters, sorted: the origin and the order of the
/// parameters don't matter, their values do.
pub(super) fn path_and_query(url: &url::Url) -> String {
    let mut pairs: Vec<String> = url
        .query_pairs()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    pairs.sort();

    if pairs.is_empty() {
        url.path().to_owned()
    } else {
        format!("{}?{}", url.path(), pairs.join("&"))
    }
}

/// Leaves out of both documents what this step's divergences allow. Returns a line for each
/// divergence that no longer differs, because it should be removed. `pointers` turns a
/// divergence's pointer into the pointers it covers in the documents.
pub(super) fn allow(
    divergences: &[Divergence],
    scenario: &str,
    step: &str,
    pointers: impl Fn(&str) -> Vec<String>,
    expected: &mut Value,
    actual: &mut Value,
) -> Vec<String> {
    let mut stale = Vec::new();
    for divergence in divergences
        .iter()
        .filter(|divergence| divergence.scenario == scenario && divergence.step == step)
    {
        let differing: Vec<String> = pointers(&divergence.pointer)
            .into_iter()
            .filter(|pointer| expected.pointer(pointer) != actual.pointer(pointer))
            .collect();
        if differing.is_empty() {
            stale.push(format!(
                "The divergence `{}` at {} no longer differs ({}). Remove it from the divergences.",
                divergence.id, divergence.pointer, divergence.reason
            ));
        }
        for pointer in differing {
            remove(expected, &pointer);
            remove(actual, &pointer);
        }
    }

    stale
}

/// A hint when the status differs and this step's only divergences are under `/body`: a pointer covers what
/// is under it and nothing beside it, which is easy to miss. `problems` are the lines [`differences`] wrote.
pub(super) fn status_hint(
    divergences: &[Divergence],
    scenario: &str,
    step: &str,
    problems: &[String],
) -> Option<String> {
    if !problems.iter().any(|problem| problem.starts_with("/status:")) {
        return None;
    }
    let body = divergences.iter().find(|divergence| {
        divergence.scenario == scenario && divergence.step == step && divergence.pointer.starts_with("/body")
    })?;

    Some(format!(
        "`/status` differs too. The divergence `{}` at {} doesn't cover it: a pointer covers only what is under it. \
         If the status difference is accepted too, add an entry with the pointer `/status`.",
        body.id, body.pointer
    ))
}

/// Rule 3: replaces the value at `pointer`, when there is one, with the name of its JSON type.
pub(super) fn keep_type_only(document: &mut Value, pointer: &str) {
    if let Some(value) = document.pointer_mut(pointer) {
        let kind = match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        *value = Value::String(format!("<volatile {kind}>"));
    }
}

/// Rule 3: in the stored file's path at `pointer`, replaces the random 40-character name with `{hash}`, as the PHP
/// recorder's `Recorder::withoutHashedNames` does: `documents/<40 characters>.pdf` becomes `documents/{hash}.pdf`.
/// Only a whole path segment of 40 letters and digits, before an optional extension, counts as a random name.
pub(super) fn without_hashed_name(document: &mut Value, pointer: &str) {
    let Some(Value::String(path)) = document.pointer_mut(pointer) else {
        return;
    };
    let segments: Vec<String> = path
        .split('/')
        .map(|segment| {
            let (stem, extension) = segment.split_at(segment.find('.').unwrap_or(segment.len()));
            if stem.len() == 40 && stem.chars().all(|char| char.is_ascii_alphanumeric()) {
                format!("{{hash}}{extension}")
            } else {
                segment.to_owned()
            }
        })
        .collect();
    *path = segments.join("/");
}

/// Rule 4: takes the value at `pointer` out of the document, so an accepted difference is not compared.
fn remove(document: &mut Value, pointer: &str) {
    let Some((parent, key)) = pointer.rsplit_once('/') else {
        return;
    };
    let key = key.replace("~1", "/").replace("~0", "~");

    match document.pointer_mut(parent) {
        Some(Value::Object(object)) => {
            object.remove(&key);
        }
        Some(Value::Array(items)) => {
            if let Some(item) = key.parse::<usize>().ok().and_then(|index| items.get_mut(index)) {
                *item = Value::Null;
            }
        }
        _ => {}
    }
}

/// Adds one line per difference between PHP's document and this application's, such as
/// `/body/data/0/attributes/title: PHP "A", Rust "B"`. Object keys are compared in any order and array items in
/// order. `1` differs from `1.0`, because `serde_json` keeps the kind of a number.
pub(super) fn differences(php: &Value, rust: &Value, pointer: &mut String, out: &mut Vec<String>) {
    match (php, rust) {
        (Value::Object(php), Value::Object(rust)) => {
            let keys: BTreeSet<&String> = php.keys().chain(rust.keys()).collect();
            for key in keys {
                let token = key.replace('~', "~0").replace('/', "~1");
                child(php.get(key), rust.get(key), &token, pointer, out);
            }
        }
        (Value::Array(php), Value::Array(rust)) => {
            for index in 0..php.len().max(rust.len()) {
                child(php.get(index), rust.get(index), &index.to_string(), pointer, out);
            }
        }
        _ if php == rust => {}
        _ => out.push(format!("{pointer}: PHP {}, Rust {}", short(php), short(rust))),
    }
}

/// Compares the values at `key` of two objects or arrays, where either side may not have one.
fn child(php: Option<&Value>, rust: Option<&Value>, key: &str, pointer: &mut String, out: &mut Vec<String>) {
    let length = pointer.len();
    pointer.push('/');
    pointer.push_str(key);

    match (php, rust) {
        (Some(php), Some(rust)) => differences(php, rust, pointer, out),
        (Some(php), None) => out.push(format!("{pointer}: PHP {}, Rust has none", short(php))),
        (None, Some(rust)) => out.push(format!("{pointer}: PHP has none, Rust {}", short(rust))),
        (None, None) => {}
    }

    pointer.truncate(length);
}

/// A value as compact JSON, cut at 120 characters, since the full documents follow the list.
fn short(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(120) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

pub(super) fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}
