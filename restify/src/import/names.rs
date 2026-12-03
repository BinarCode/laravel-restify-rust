//! Rust names for PHP classes, methods and columns, and the escaping of manifest text.
//!
//! The manifest is text from another program, so every string in it is untrusted. Each place a
//! string from it can land in the output has one function here, and only that function writes it:
//!
//! | Where the text goes | Function |
//! | --- | --- |
//! | A Rust identifier: a type, a field, a function, a module | [`ident`], and [`field`], [`module`], [`class`], [`function`] built on it |
//! | A Rust string literal | [`literal`], and [`raw_literal`] for a regular expression |
//! | A file name | [`ident`]: its characters are all safe in a file name |
//! | A `//` or `///` comment, or a line of `MIGRATION.md` | [`one_line`], which `code::comment` and `code::doc` call |
//! | A value quoted in a comment, a doc comment or `MIGRATION.md` | [`code`] |
//!
//! `tasks::fence` quotes PHP code in `MIGRATION.md`.

use laravel::str::Str;

use crate::import::actions::{input_fields, input_name};
use crate::import::manifest::Manifest;

/// The last part of a PHP class name, as text: `App\Models\Post` gives `Post`. For code, use
/// [`class`].
pub(crate) fn basename(class: &str) -> &str {
    class.rsplit('\\').next().unwrap_or(class)
}

/// The Rust type of a PHP class: `App\Models\Post` gives `Post`.
pub(crate) fn class(class: &str) -> String {
    ident(basename(class))
}

/// The Rust module of a PHP class: `App\Models\BlogPost` gives `blog_post`.
pub(crate) fn module(class: &str) -> String {
    ident(&basename(class).snake())
}

/// A Rust function name for a PHP method: `allowRestify` gives `allow_restify`.
pub(crate) fn function(method: &str) -> String {
    ident(&method.snake())
}

/// What the Restify repository is named without its `Repository` suffix, as a Rust name:
/// `PostRepository` gives `Post`. The input structs are named after it, such as `NewPost` and
/// `EditPost`.
pub(crate) fn repository_stem(class: &str) -> String {
    let name = basename(class);
    ident(
        name.strip_suffix("Repository")
            .filter(|stem| !stem.is_empty())
            .unwrap_or(name),
    )
}

/// The words Rust reserves, which no identifier can be.
const KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in",
    "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
    "trait", "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box",
    "do", "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen", "union",
];

/// The associated functions `#[model]` adds, which a model's field can't be named.
const MODEL_FUNCTIONS: &[&str] = &["query", "find", "create", "update", "delete"];

/// A valid Rust identifier for any text: each character other than an ASCII letter, a digit or
/// `_` becomes `_`, a leading digit gets a `_` before it, and a word Rust reserves gets a `_`
/// after it. `items.*.id` gives `items___id`, `2fa` gives `_2fa`, and `type` gives `type_`.
///
/// Only ASCII is kept. Rust accepts other letters too, but warns about some of them
/// (`uncommon_codepoints`, `confusable_idents`), and two names that look the same could then
/// be different items. A name with no ASCII letter or digit is refused before anything is
/// written, by [`check`].
pub(crate) fn ident(text: &str) -> String {
    let mut out: String = text
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if KEYWORDS.contains(&out.as_str()) {
        out.push('_');
    }
    // `_` alone isn't a name. The import refuses such a name before writing anything (`check`);
    // this keeps the code valid wherever else one might reach.
    if !out.chars().any(|c| c.is_ascii_alphanumeric()) {
        out = format!("_{out}_");
    }
    out
}

/// Whether a name from the manifest gives no Rust name: it has no ASCII letter or digit.
fn refused(text: &str) -> bool {
    !text.chars().any(|c| c.is_ascii_alphanumeric())
}

/// Checks, before anything is written, that each name the import turns into Rust gives a name of
/// its own: not one with no letter or digit, and not one another name gives too, such as two
/// models `App\Models\Post` and `App\Legacy\Post`, or two columns `first-name` and `first_name`.
/// Such a manifest is refused with every problem named, since the code wouldn't compile.
pub(crate) fn check(manifest: &Manifest, derived: &[(String, String)]) -> laravel::Result<()> {
    let mut problems = Vec::new();
    // The types every model's module declares, which `src/models/mod.rs` puts side by side.
    let mut types = Names::default();
    let mut modules = Names::default();

    for model in manifest.models.iter().filter(|model| model.is_app_model()) {
        let at = format!("the model {}", code(&model.class));
        types.add(&mut problems, &at, &model.class, &class(&model.class));
        modules.add(&mut problems, &at, &model.class, &module(&model.class));
        let mut fields = Names::default();
        for column in &model.columns {
            fields.add(
                &mut problems,
                &format!("a column of {at}"),
                &column.name,
                &field(&column.name),
            );
        }
        for relation in &model.relations {
            fields.add(
                &mut problems,
                &format!("a relationship of {at}"),
                &relation.name,
                &field(&relation.name),
            );
        }
    }

    for repository in &manifest.repositories {
        let at = format!("the repository {}", code(&repository.class));
        types.add(&mut problems, &at, &repository.class, &class(&repository.class));
        let stem = repository_stem(&repository.class);
        for input in [format!("New{stem}"), format!("Edit{stem}")] {
            types.add(&mut problems, &at, &repository.class, &input);
        }
        if let Some(policy) = &repository.policy {
            types.add(
                &mut problems,
                &format!("the policy of {at}"),
                &policy.class,
                &class(&policy.class),
            );
        }
        // The stubs of the fields and of the advanced filters are named after their keys.
        let mut fields = Names::default();
        for item in &repository.fields {
            let name = field(&item.key).trim_end_matches('_').to_owned();
            fields.add(&mut problems, &format!("a field of {at}"), &item.key, &name);
        }
        let mut filters = Names::default();
        for filter in &repository.filters {
            let name = ident(&filter.key.replace('-', "_").snake());
            filters.add(
                &mut problems,
                &format!("an advanced filter of {at}"),
                &filter.key,
                &name,
            );
        }

        for custom in repository.actions.iter().chain(&repository.getters) {
            let at = format!("the action or getter {}", code(&custom.class));
            types.add(&mut problems, &at, &custom.class, &class(&custom.class));
            let Some(rules) = custom.rules.as_object().filter(|rules| !rules.is_empty()) else {
                continue;
            };
            types.add(&mut problems, &at, &custom.class, &input_name(&custom.class));
            let mut inputs = Names::default();
            for (key, ..) in input_fields(rules) {
                inputs.add(&mut problems, &format!("a rule of {at}"), key, &field(key));
            }
        }
    }

    // A join row or a morph enum is named after a table or a relationship: it can't take the name
    // of a model or a repository.
    for (name, origin) in derived {
        types.add(&mut problems, origin, origin, name);
    }

    if problems.is_empty() {
        return Ok(());
    }
    Err(laravel::Error::msg(format!(
        "Nothing was written. The manifest has names that give no Rust name, or the same one: {}. Rename them in \
         the PHP application, or export it again if the manifest was edited, then run the import again.",
        problems.join("; ")
    )))
}

/// The Rust names given so far in one scope, with the manifest's name each came from.
#[derive(Default)]
struct Names(Vec<(String, String)>);

impl Names {
    /// Adds the Rust name `rust` of the manifest's `raw`, found at `at`, and records a problem when
    /// it gives no name or one another name already gave.
    fn add(&mut self, problems: &mut Vec<String>, at: &str, raw: &str, rust: &str) {
        if refused(rust) {
            problems.push(format!("{} in {at} has no ASCII letter or digit", code(raw)));
        } else if let Some((_, other)) = self.0.iter().find(|(name, other)| name == rust && other != raw) {
            problems.push(format!("{} in {at} and {} both give `{rust}`", code(raw), code(other)));
        } else {
            self.0.push((rust.to_owned(), raw.to_owned()));
        }
    }
}

/// The Rust field of a column: the column's own name, or [`ident`]'s, with a `_` after a name the
/// framework reserves. The caller writes `#[column("..")]` when the two differ.
pub(crate) fn field(column: &str) -> String {
    let name = ident(column);
    if MODEL_FUNCTIONS.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

/// A Rust string literal of any text. Rust's own escaping writes every quote, backslash and line
/// break as an escape; a character that changes the direction of text, which Rust refuses in a
/// literal, is escaped too. So the literal is one line of plain characters.
pub(crate) fn literal(text: &str) -> String {
    format!("{text:?}")
        .chars()
        .map(|c| {
            if is_unsafe(c) {
                format!("\\u{{{:x}}}", u32::from(c))
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// A raw string literal, `r"..."`, when the text reads the same in one, and else [`literal`]. For
/// a regular expression, whose backslashes read better unescaped.
pub(crate) fn raw_literal(text: &str) -> String {
    if text.chars().all(|c| c.is_ascii_graphic() || c == ' ') && !text.contains('"') {
        format!("r\"{text}\"")
    } else {
        literal(text)
    }
}

/// Text on one line: each line break, control character and character that changes the direction
/// of text becomes a space. Rust refuses the last in a comment, and a line break would end one.
pub(crate) fn one_line(text: &str) -> String {
    text.chars().map(|c| if is_unsafe(c) { ' ' } else { c }).collect()
}

/// Whether a character can't stay in a comment or a line of `MIGRATION.md`.
fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            // Line and paragraph separators, and the characters Rust's
            // `text_direction_codepoint_in_comment` lint refuses.
            '\u{2028}' | '\u{2029}' | '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// A value from the manifest, quoted as inline code: `` `posts` ``. On one line, and with each
/// backtick replaced by `'`, so the value can't end the quote early, start a code block in
/// `MIGRATION.md` or in a doc comment, or read as text of ours.
pub(crate) fn code(value: &str) -> String {
    format!("`{}`", one_line(value).replace('`', "'"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Text no PHP application has, but an edited manifest may.
    pub(crate) const ODD: &[&str] = &[
        "/^é+$/",
        "éa",
        "",
        " ",
        "_",
        "type",
        "Self",
        "2fa",
        "items.*.id",
        "a\nb",
        "a\r\nb",
        "\"quoted\"",
        "`tick`",
        "```",
        "../x",
        "*/",
        "/*",
        "é",
        "\u{202e}x",
        "\u{2028}",
        "r#\"",
        "\\",
        "\0",
        "#",
        "{}",
    ];

    #[test]
    fn every_text_gives_a_valid_identifier() {
        for text in ODD {
            let name = ident(text);
            assert!(!name.is_empty(), "{text:?}");
            assert!(
                name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "{text:?}: {name}"
            );
            assert!(!name.starts_with(|c: char| c.is_ascii_digit()), "{text:?}: {name}");
            assert!(!KEYWORDS.contains(&name.as_str()) && name != "_", "{text:?}: {name}");
            assert_eq!(refused(&name), !text.chars().any(|c| c.is_ascii_alphanumeric()));
        }
        assert_eq!(ident("title"), "title");
        assert_eq!(ident("type"), "type_");
        assert_eq!(ident("2fa"), "_2fa");
        assert_eq!(field("query"), "query_");
        assert_eq!(class("App\\Models\\Post"), "Post");
        assert_eq!(repository_stem("App\\Restify\\PostRepository"), "Post");
    }

    #[test]
    fn a_literal_is_one_line_with_no_invisible_character() {
        for text in ODD {
            for out in [literal(text), raw_literal(text)] {
                assert!(out.chars().all(|c| !is_unsafe(c)), "{text:?}: {out}");
                assert!(!out.contains('\n'), "{text:?}: {out}");
            }
        }
        assert_eq!(raw_literal("^[a-z]+\\d$"), "r\"^[a-z]+\\d$\"");
        assert_eq!(literal("\u{202e}"), "\"\\u{202e}\"");
    }

    #[test]
    fn quoted_text_stays_on_one_line_and_inside_its_quote() {
        for text in ODD {
            let quoted = code(text);
            assert!(quoted.chars().all(|c| !is_unsafe(c)), "{text:?}: {quoted}");
            assert_eq!(quoted.matches('`').count(), 2, "{text:?}: {quoted}");
            assert!(one_line(text).chars().all(|c| !is_unsafe(c)), "{text:?}");
        }
    }
}
