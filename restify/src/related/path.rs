//! What a request asks for: the relationships `?related=` names, as a tree, and how many related
//! models `?relatablePerPage=` loads.

use super::PARAMETER;
use crate::config::RestifyConfig;
use crate::error;
use crate::query::Params;

/// The other name of the `related` parameter. Restify for PHP reads it only when `related` is
/// absent (`RelatedDto::query`).
pub(crate) const INCLUDE: &str = "include";

/// The parameter that limits how many models a relationship that holds a list loads for each
/// record.
pub(crate) const PER_PAGE: &str = "relatablePerPage";

/// One relationship a request names, such as `comments[body].user` in
/// `?related=comments[body].user`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Path {
    pub(super) name: String,
    /// The columns of `comments[body|user_id]`, or `None` for every column.
    pub(super) columns: Option<Vec<String>>,
    /// The relationships to load into each related model, such as `user`.
    pub(super) nested: Vec<Path>,
}

impl Path {
    /// Reads one segment, such as `comments` or `comments[body|user_id]`.
    fn segment(token: &str) -> Self {
        let (name, columns) = match token.split_once('[') {
            Some((name, rest)) => {
                let columns = rest.rsplit_once(']').map_or(rest, |(columns, _)| columns);
                (name, Some(columns.split('|').map(str::to_owned).collect()))
            }
            None => (token, None),
        };

        Self {
            name: name.to_owned(),
            columns,
            nested: Vec::new(),
        }
    }
}

/// Returns the relationships the request names, as a tree: `?related=comments.user,tags` is
/// `comments` with `user` in it, and `tags`. Spaces are ignored, and naming one relationship twice
/// names it once.
///
/// # Errors
///
/// A `422` when a chain is deeper than `related_max_depth`, or the request names more
/// relationships than `related_max_paths` (see [`RestifyConfig`]). Two repositories that relate
/// to each other would otherwise let one request load their rows again at every level.
pub(super) fn requested(params: &Params) -> laravel::Result<Vec<Path>> {
    let (name, value) = match params.values(PARAMETER).last() {
        Some(value) => (PARAMETER, value),
        None => (INCLUDE, params.values(INCLUDE).last().unwrap_or_default()),
    };
    let value = value.replace(' ', "");
    let (max_depth, max_paths) = RestifyConfig::read(|config| (config.related_max_depth, config.related_max_paths));
    let mut paths = Vec::new();

    for chain in value.split(',') {
        let segments: Vec<&str> = chain.split('.').filter(|token| !token.is_empty()).collect();
        if max_depth > 0 && segments.len() > max_depth {
            return Err(error::invalid(
                name,
                format!(
                    "`{chain}` goes {} relationships deep, and at most {max_depth} are allowed. Ask for the deeper relationships in another request, starting from the related repository. The limit is `RESTIFY_RELATED_MAX_DEPTH`.",
                    segments.len()
                ),
            ));
        }
        add(&mut paths, segments.into_iter().map(Path::segment));
    }
    let count = count(&paths);
    if max_paths > 0 && count > max_paths {
        return Err(error::invalid(
            name,
            format!(
                "The request names {count} relationships, counting each one inside another, and at most {max_paths} are allowed. Ask for fewer, or split them over several requests. The limit is `RESTIFY_RELATED_MAX_PATHS`."
            ),
        ));
    }

    Ok(paths)
}

/// Returns how many relationships the tree names, those inside others included.
fn count(paths: &[Path]) -> usize {
    paths.iter().map(|path| 1 + count(&path.nested)).sum()
}

/// Adds a chain of segments, such as `comments` then `user`, merging it into the paths that start
/// the same way.
fn add(paths: &mut Vec<Path>, mut chain: impl Iterator<Item = Path>) {
    let Some(path) = chain.next() else {
        return;
    };
    let index = if let Some(index) = paths.iter().position(|known| known.name == path.name) {
        index
    } else {
        paths.push(path);
        paths.len() - 1
    };

    add(&mut paths[index].nested, chain);
}

/// Returns how many models the list relationship at `path`, such as `posts.comments`, loads for
/// each record.
///
/// As Restify for PHP does, a list of records limits its relationships only when the request
/// sends `relatablePerPage` or the configuration sets `max_per_page`, and one record shown on its
/// own always limits them (`RepositorySearchService::limitedEagerLoads`, `HasMany::resolve`). The
/// parameter is a number, or one number per path: `relatablePerPage[posts.comments]=5`. A value
/// that isn't a positive number falls back to `default`, and `max_per_page` caps it.
pub(super) fn per_page(params: &Params, path: &str, default: u64, one: bool) -> Option<u64> {
    let max = RestifyConfig::read(|config| config.max_per_page);
    let by_path = params
        .iter()
        .any(|(name, _)| name.starts_with(PER_PAGE) && name[PER_PAGE.len()..].starts_with('['));
    let name = format!("{PER_PAGE}[{path}]");
    let requested = if by_path {
        params.values(&name).last()
    } else {
        params.values(PER_PAGE).last()
    };
    let asked = by_path || requested.is_some_and(|value| !value.trim().is_empty());

    if !one && !asked && max.is_none() {
        return None;
    }
    let per_page = requested.and_then(positive).unwrap_or(default);

    Some(max.map_or(per_page, |max| per_page.min(max)))
}

/// Reads a number as PHP's `(int)` cast of a numeric string does: `2.7` is `2`. Returns `None`
/// when the text isn't a number or the number is less than 1.
fn positive(text: &str) -> Option<u64> {
    let number = text.trim().parse::<f64>().ok().filter(|number| number.is_finite())?;

    // Truncating is the point: PHP's `(int) "2.7"` is 2.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a page size")]
    let number = number.trunc() as u64;

    (number > 0).then_some(number)
}
