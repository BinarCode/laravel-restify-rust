//! `?page=` and `?perPage=`, or JSON:API's `?page[number]=` and `?page[size]=`: which page of the
//! list to return, and how many models it holds.

use super::Params;
use super::params::positive;
use crate::config::RestifyConfig;
use crate::repository::Repository;

/// Returns the page the request asked for, if any, and the size of a page, as Restify for PHP's
/// `RestifyRequest::pagination` reads them.
///
/// `page[size]` wins over `perPage`. Once any `page[..]` parameter is sent, `page` is a group and
/// only `page[number]` names the page. A value that isn't a positive number is ignored: the page
/// is the first, and the size is `Repository::PER_PAGE`. The configured `max_per_page` caps the
/// size. `per_page` isn't read, as PHP doesn't read it.
pub(super) fn of<R: Repository>(params: &Params) -> (Option<u64>, u64) {
    let grouped = params.iter().any(|(name, _)| name.starts_with("page["));
    let page = if grouped {
        params.get("page[number]")
    } else {
        params.get("page")
    };
    let per_page = params
        .get("page[size]")
        .or_else(|| params.get("perPage"))
        .and_then(positive)
        .unwrap_or(R::PER_PAGE);

    match RestifyConfig::read(|config| config.max_per_page).filter(|max| *max > 0) {
        Some(max) => (page.and_then(positive), per_page.min(max)),
        None => (page.and_then(positive), per_page),
    }
}
