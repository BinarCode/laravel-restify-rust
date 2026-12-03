//! The parameters of a list request, whoever sent them: an HTTP client in the query string, or an
//! AI agent as a tool's arguments.
//!
//! A parameter is read as Laravel reads it after its default middleware: the last of several with
//! one name wins, the value is trimmed, and an empty value counts as absent. A parameter nothing
//! reads is ignored, as Restify for PHP ignores it.

use laravel::prelude::*;
use serde_json::Value;

/// The name and value of each parameter, in the order sent, and the advanced filters a request
/// body sent.
pub(crate) struct Params {
    pairs: Vec<(String, String)>,
    filters: Option<Value>,
}

/// Collects the parameters from names and values, as the MCP tools do from their arguments.
impl FromIterator<(String, String)> for Params {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(pairs: I) -> Self {
        Self {
            pairs: pairs.into_iter().collect(),
            filters: None,
        }
    }
}

impl Params {
    /// Reads the parameters of the request's query string.
    pub(crate) fn of_request(request: &Request) -> Self {
        url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes())
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect()
    }

    /// Uses `filters` as the advanced filters, in place of `?filters=`: the decoded list that
    /// `POST /{repository}/apply-restify-advanced-filters` sends in its body.
    pub(crate) fn with_filters(mut self, filters: Value) -> Self {
        self.filters = Some(filters);
        self
    }

    /// The advanced filters a request body sent, if any.
    pub(crate) fn filters(&self) -> Option<&Value> {
        self.filters.as_ref()
    }

    /// Returns every parameter with its value.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.pairs.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// Returns the values of the parameters with this name.
    pub(crate) fn values<'a, 'n>(&'a self, name: &'n str) -> impl Iterator<Item = &'a str> + use<'a, 'n> {
        self.iter()
            .filter_map(move |(other, value)| (other == name).then_some(value))
    }

    /// Returns the value of the last parameter with this name, trimmed, or `None` when it's absent
    /// or empty. Laravel's `TrimStrings` and `ConvertEmptyStringsToNull` middleware do the same to
    /// what Restify for PHP reads.
    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.values(name)
            .last()
            .map(|value| value.trim_matches(PHP_WHITESPACE))
            .filter(|value| !value.is_empty())
    }

    /// Whether a parameter with this name was sent, even empty.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.values(name).next().is_some()
    }
}

/// The characters PHP's `trim` and numeric strings treat as whitespace.
const PHP_WHITESPACE: &[char] = &[' ', '\t', '\n', '\r', '\u{0b}', '\u{0c}', '\0'];

/// Reads a number as PHP's `(int)` cast does: the whole number at the start of the text, after
/// any whitespace, or `0` when there is none. `"10,20"` is `10`, `"2.9"` is `2`, `"1e3"` is
/// `1000`, `"abc"` is `0`, and a number too large saturates.
pub(crate) fn php_int(text: &str) -> i64 {
    let number = numeric_prefix(text.trim_start_matches(PHP_WHITESPACE));

    // `as` saturates a float that's out of range, as PHP does.
    #[allow(clippy::cast_possible_truncation)]
    number
        .parse::<i64>()
        .unwrap_or_else(|_| number.parse::<f64>().map_or(0, |number| number as i64))
}

/// Reads a positive whole number as Restify for PHP reads `page` and `perPage`: the text must be a
/// number (PHP's `is_numeric`), which is then cut to a whole number. Anything else, and anything
/// below 1, is `None`.
pub(crate) fn positive(text: &str) -> Option<u64> {
    let trimmed = text.trim_matches(PHP_WHITESPACE);
    let numeric = !trimmed.is_empty() && numeric_prefix(trimmed).len() == trimmed.len();

    numeric
        .then(|| php_int(trimmed))
        .and_then(|number| u64::try_from(number).ok())
        .filter(|number| *number > 0)
}

/// Returns the longest start of `text` that is a number: a sign, digits with an optional
/// fraction, and an optional exponent.
fn numeric_prefix(text: &str) -> &str {
    let bytes = text.as_bytes();
    let digits_from = |start: usize| bytes[start..].iter().take_while(|byte| byte.is_ascii_digit()).count();

    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits_from(end);
    end += whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits_from(end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return "";
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits_from(end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }

    &text[..end]
}
