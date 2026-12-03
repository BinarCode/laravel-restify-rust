//! Small helpers that write Rust the way `rustfmt` would, so a generated file needs no
//! formatting pass. `bin/check-import` checks the result with `cargo fmt --check`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::import::names::one_line;

/// The `use` lines of a file, collected while its code is written.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    paths: BTreeSet<String>,
}

impl Uses {
    /// Adds a path, such as `laravel::model::model` or `crate::models::User`.
    pub fn add(&mut self, path: &str) {
        self.paths.insert(path.to_owned());
    }

    /// The `use` lines: the crates first, then `crate::`, separated by a blank line, with the items
    /// of one module merged into one line as the framework's own code does.
    pub fn render(&self) -> String {
        let mut groups: [BTreeMap<String, BTreeSet<String>>; 2] = Default::default();

        for path in &self.paths {
            let (module, item) = path.rsplit_once("::").unwrap_or((path, ""));
            let group = usize::from(path.starts_with("crate::"));
            groups[group]
                .entry(module.to_owned())
                .or_default()
                .insert(item.to_owned());
        }

        let mut out = String::new();
        for group in groups.iter().filter(|group| !group.is_empty()) {
            if !out.is_empty() {
                out.push('\n');
            }
            // `rustfmt` compares paths one segment at a time, so `laravel::auth::policy` comes
            // before `laravel::db`: sort by the full path of each line, not by its module.
            let mut lines: Vec<_> = group.iter().collect();
            lines.sort_by_key(|(module, items)| {
                let mut segments: Vec<&str> = module.split("::").collect();
                if let [item] = items.iter().collect::<Vec<_>>().as_slice() {
                    segments.push(item);
                }
                segments
            });
            for (module, items) in lines {
                let items: Vec<&str> = items.iter().map(String::as_str).collect();
                let line = match items.as_slice() {
                    [item] => format!("use {module}::{item};"),
                    _ => format!("use {module}::{{{}}};", items.join(", ")),
                };
                out.push_str(&wrap_use(&line));
                out.push('\n');
            }
        }

        out
    }
}

/// A `use` line longer than 120 characters, broken as `rustfmt` breaks it.
fn wrap_use(line: &str) -> String {
    if line.len() <= MAX_WIDTH {
        return line.to_owned();
    }
    let Some((head, items)) = line.split_once('{') else {
        return line.to_owned();
    };
    let items = items.trim_end_matches("};");
    let mut out = format!("{head}{{\n");
    let mut current = String::from("   ");
    for item in items.split(", ") {
        if current.len() + item.len() + 2 > MAX_WIDTH {
            out.push_str(current.trim_end());
            out.push('\n');
            current = String::from("   ");
        }
        current.push(' ');
        current.push_str(item);
        current.push(',');
    }
    out.push_str(current.trim_end());
    out.push_str("\n};");
    out
}

/// `rustfmt.toml`'s `max_width`, the framework's.
pub(crate) const MAX_WIDTH: usize = 120;

/// Where doc comments wrap.
const DOC_WIDTH: usize = 100;

/// `rustfmt`'s default `chain_width`: a method chain longer than this goes one call per line.
/// With `max_width = 120`, that is 60% of it.
const CHAIN_WIDTH: usize = 72;

/// `rustfmt`'s default `fn_call_width`: the arguments of a call longer than this together go one
/// per line. 60% of `max_width`.
pub(crate) const FN_CALL_WIDTH: usize = 72;

/// `rustfmt`'s default `attr_fn_like_width`: the arguments of an attribute such as
/// `#[validate(..)]` longer than this go one per line. 70% of `max_width`.
const ATTRIBUTE_WIDTH: usize = 84;

/// `rustfmt`'s default `array_width`, which `vec![..]` follows too: items longer than this
/// together go one per line. 60% of `max_width`.
const ARRAY_WIDTH: usize = 72;

/// A `vec![..]` that is the body of a function, at 8 spaces. `items` is its items written one
/// per line, each at 12 spaces with its comma, and may hold `//` comments. It stays on one line
/// when `rustfmt` would keep it there.
pub(crate) fn vec_body(items: &str) -> String {
    vec_at(8, "", items, "")
}

/// A `match` arm whose value is a `vec![..]`, at 12 spaces, such as
/// `View::McpIndex => vec![Field::new(Comment::body)],`. `items` is one per line, each at 16
/// spaces with its comma.
pub(crate) fn match_arm(pattern: &str, items: &str) -> String {
    vec_at(12, &format!("{pattern} => "), items, ",")
}

/// `{head}vec![..]{tail}` at `indent` spaces, on one line when `rustfmt` would keep it there.
fn vec_at(indent: usize, head: &str, items: &str, tail: &str) -> String {
    let pad = " ".repeat(indent);
    let lines: Vec<&str> = items.lines().map(str::trim).collect();
    let simple = lines.iter().all(|line| line.ends_with(',') && !line.starts_with("//"));
    let inline = lines
        .iter()
        .map(|line| line.trim_end_matches(','))
        .collect::<Vec<_>>()
        .join(", ");
    let one_line = format!("{pad}{head}vec![{inline}]{tail}");

    if simple && inline.len() <= ARRAY_WIDTH && one_line.len() <= MAX_WIDTH {
        format!("{one_line}\n")
    } else {
        format!("{pad}{head}vec![\n{items}{pad}]{tail}\n")
    }
}

/// An attribute such as `#[validate(required, max_length(255))]` at `indent` spaces, with its
/// arguments on one line when `rustfmt` would keep them there, and one per line otherwise.
pub(crate) fn attribute(indent: usize, name: &str, arguments: &[String]) -> String {
    let pad = " ".repeat(indent);
    let inline = arguments.join(", ");
    let line = format!("{pad}#[{name}({inline})]");

    if inline.len() <= ATTRIBUTE_WIDTH && line.len() <= MAX_WIDTH {
        return format!("{line}\n");
    }

    let mut out = format!("{pad}#[{name}(\n");
    for argument in arguments {
        let _ = writeln!(out, "{pad}    {argument},");
    }
    // `rustfmt` leaves no comma after the last argument of an attribute.
    out.truncate(out.len() - 2);
    let _ = write!(out, "\n{pad})]\n");
    out
}

/// A function's first line, such as `fn name(a: A, b: B) -> R {`, at `indent` spaces, as `rustfmt`
/// writes it: on one line when it fits, or else with one parameter per line. `head` is what comes
/// before the parentheses, such as `async fn handle`, and `tail` what comes after them.
pub(crate) fn signature(indent: usize, head: &str, parameters: &[String], tail: &str) -> String {
    let pad = " ".repeat(indent);
    let line = format!("{pad}{head}({}){tail}", parameters.join(", "));
    if line.len() <= MAX_WIDTH {
        return line;
    }
    let parameters: String = parameters
        .iter()
        .map(|parameter| format!("{pad}    {parameter},\n"))
        .collect();

    format!("{pad}{head}(\n{parameters}{pad}){tail}")
}

/// A call such as `mcp_cassette!(a, b);` at `indent` spaces, followed by `suffix` and a new line.
/// Its arguments stay on one line when `rustfmt` would keep them there, and else go one per line.
pub(crate) fn call(indent: usize, name: &str, arguments: &[String], suffix: &str) -> String {
    let pad = " ".repeat(indent);
    let inline = arguments.join(", ");
    let line = format!("{pad}{name}({inline}){suffix}");
    if inline.len() <= FN_CALL_WIDTH && line.len() <= MAX_WIDTH {
        return format!("{line}\n");
    }
    let arguments: String = arguments
        .iter()
        .map(|argument| format!("{pad}    {argument},\n"))
        .collect();

    format!("{pad}{name}(\n{arguments}{pad}){suffix}\n")
}

/// A method chain such as `Field::new(Post::title).searchable()`, at `indent` spaces, followed
/// by `suffix` (such as `,`). It stays on one line when `rustfmt` would keep it there: `rustfmt`
/// holds a chain to `CHAIN_WIDTH` only when it has more than one call.
pub(crate) fn chain(indent: usize, head: &str, calls: &[String], suffix: &str) -> String {
    let pad = " ".repeat(indent);
    let one_line = format!("{head}{}", calls.concat());
    let fits_chain = calls.len() == 1 || one_line.len() <= CHAIN_WIDTH;

    if calls.is_empty() || (fits_chain && indent + one_line.len() + suffix.len() <= MAX_WIDTH) {
        return format!("{pad}{one_line}{suffix}\n");
    }

    let mut out = format!("{pad}{head}\n");
    for (index, call) in calls.iter().enumerate() {
        let end = if index + 1 == calls.len() { suffix } else { "" };
        out.push_str(&format!("{pad}    {call}{end}\n"));
    }
    out
}

/// Doc comment lines at `indent` spaces: `text` on one line, wrapped at 100 characters.
///
/// The text may hold the manifest's, so it can't break out of the comment: a line break becomes
/// a space ([`one_line`]), and a run of three backticks or tildes is broken up. Such a run at the
/// start of a line would open a code block, which `cargo test` runs as a doctest.
pub(crate) fn doc(indent: usize, text: &str) -> String {
    let pad = " ".repeat(indent);
    let text = break_fences(one_line(text).trim());
    let lines = if text.len() > DOC_WIDTH {
        wrap(&text, DOC_WIDTH)
    } else {
        text
    };
    lines.lines().map(|line| format!("{pad}/// {line}\n")).collect()
}

/// `text` with a space put inside each run of three backticks or tildes, so no line of a doc
/// comment can start a code block.
fn break_fences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = 0;
    let mut last = ' ';
    for c in text.chars() {
        run = if c == last { run + 1 } else { 1 };
        last = c;
        if matches!(c, '`' | '~') && run == 3 {
            out.push(' ');
            run = 1;
        }
        out.push(c);
    }
    out
}

/// `//` comment lines at `indent` spaces: `text` on one line, broken at a space before 120
/// characters. Comments aren't wrapped by `rustfmt`, but a long one reads badly.
pub(crate) fn comment(indent: usize, text: &str) -> String {
    let pad = " ".repeat(indent);
    let text = one_line(text);
    let text = text.trim();
    if indent + 3 + text.len() <= MAX_WIDTH {
        return format!("{pad}// {text}\n");
    }
    wrap(text, MAX_WIDTH - indent - 3)
        .lines()
        .map(|line| format!("{pad}// {line}\n"))
        .collect()
}

/// A template with each `{key}` of `values` replaced by its value, in one pass: text a value
/// brings in is never read for another key. A `{word}` that isn't a key stays as it is.
pub(crate) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let found = values.iter().find(|(key, _)| {
            after
                .strip_prefix('{')
                .and_then(|after| after.strip_prefix(key))
                .is_some_and(|after| after.starts_with('}'))
        });
        match found {
            Some((key, value)) => {
                out.push_str(value);
                rest = &after[key.len() + 2..];
            }
            None => {
                out.push('{');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A `//!` line at the top of a file, on one line and without a code block, as [`doc`] writes it.
pub(crate) fn module_doc(text: &str) -> String {
    format!("//! {}\n", break_fences(one_line(text).trim()))
}

/// Wraps text at about 100 characters, for doc comments and line comments.
pub(crate) fn wrap(text: &str, width: usize) -> String {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + word.len() + 1 > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines.join("\n")
}
