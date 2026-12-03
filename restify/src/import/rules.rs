//! Laravel validation rules, as PHP writes them (`max:255`), translated to the framework's
//! `#[validate(..)]` rules (`max_length(255)`).
//!
//! [`translate`] lists every rule the import translates. Any other rule becomes a task in
//! `MIGRATION.md`, and the field gets [`REFUSE`] until the task is done, so nothing is checked less
//! strictly than in PHP unless a person or an agent decides it.

use crate::import::columns::Base;
use crate::import::manifest::Rule;
use crate::import::names::{field, literal, raw_literal};

/// The rule a field with an untranslated rule gets until its task is done: `prohibited`, which
/// refuses any value the client sends. The field can't be written until its rules are.
pub(crate) const REFUSE: &str = "prohibited";

/// A field's rules, translated.
#[derive(Debug, Default)]
pub(crate) struct Translated {
    /// What goes in `#[validate(..)]`, in PHP's order, such as `max_length(255)`.
    pub rules: Vec<String>,
    /// Laravel's message for a value of the wrong type, for `invalid = ".."`.
    pub invalid: Option<String>,
    pub required: bool,
    pub nullable: bool,
    /// PHP's `date` rule: the input reads every date form PHP clients send.
    pub date: bool,
    /// The rules that weren't translated, as PHP wrote them.
    pub untranslated: Vec<String>,
}

/// Translates the rules of a field whose column has the type `base`. `message` gives PHP's
/// custom message of a rule, by rule name.
pub(crate) fn translate<'a>(rules: &'a [Rule], base: Base, message: impl Fn(&str) -> Option<&'a str>) -> Translated {
    let mut translated = Translated::default();

    // PHP's `File` field writes its rules as one `sometimes|file` text, so the rules of a text are
    // read one by one. A pattern may hold a `|` of its own, so a `regex` rule is kept whole.
    let texts = rules.iter().flat_map(|rule| match rule {
        Rule::Text(text) if !text.contains("regex:") => text.split('|').map(Ok).collect::<Vec<_>>(),
        Rule::Text(text) | Rule::Object { string: Some(text), .. } => vec![Ok(text.as_str())],
        Rule::Object { class, .. } => vec![Err(class.as_deref().unwrap_or("custom"))],
    });

    for text in texts {
        let text = match text {
            Ok(text) => text,
            Err(class) => {
                translated.untranslated.push(format!("a `{class}` rule object"));
                continue;
            }
        };
        let (name, arguments) = text.split_once(':').unwrap_or((text, ""));
        let with_message = |rule: String| match message(name) {
            Some(message) => format!("{rule}.message({})", literal(message)),
            None => rule,
        };

        match one(name, arguments, base, &mut translated) {
            Some(Outcome::Rule(rule)) => translated.rules.push(with_message(rule)),
            Some(Outcome::Type(text)) => {
                translated.invalid = Some(message(name).map_or_else(|| text.to_owned(), str::to_owned));
            }
            Some(Outcome::Nothing) => {}
            None => translated.untranslated.push(text.to_owned()),
        }
    }
    if !translated.untranslated.is_empty() {
        translated.rules.push(REFUSE.to_owned());
    }

    translated
}

enum Outcome {
    Rule(String),
    /// A rule the field's type checks, with Laravel's message for a value of the wrong type.
    Type(&'static str),
    Nothing,
}

fn one(name: &str, arguments: &str, base: Base, translated: &mut Translated) -> Option<Outcome> {
    let list: Vec<&str> = if arguments.is_empty() {
        Vec::new()
    } else {
        arguments.split(',').collect()
    };
    let strings = || list.iter().map(|item| literal(item)).collect::<Vec<_>>().join(", ");
    // Another field of the input, by the name of its column, such as `password` for `same:password`.
    let is_field = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    // A URL scheme, such as `https`, as the framework's `url` rule takes it.
    let is_scheme = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_alphabetic())
            && text.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    };
    // A number as Rust writes it: `-` and digits, with decimals or not. Not `+1`, `1e3` or `NaN`.
    let is_number = |text: &str| {
        let digits = text.strip_prefix('-').unwrap_or(text);
        let (whole, decimals) = digits.split_once('.').unwrap_or((digits, "0"));
        [whole, decimals]
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
    };

    Some(match (name, list.as_slice()) {
        ("required", []) => {
            translated.required = true;
            Outcome::Rule("required".to_owned())
        }
        ("nullable", []) => {
            translated.nullable = true;
            Outcome::Nothing
        }
        ("sometimes", []) => Outcome::Nothing,
        ("string", []) => Outcome::Type("The :attribute field must be a string."),
        ("integer" | "int", []) => Outcome::Type("The :attribute field must be an integer."),
        ("numeric", []) => Outcome::Type("The :attribute field must be a number."),
        ("boolean" | "bool", []) => Outcome::Type("The :attribute field must be true or false."),
        ("array", []) => Outcome::Type("The :attribute field must be an array."),
        // An array whose keys are 0, 1, 2 and so on. The framework's rule checks the same.
        ("list", []) => Outcome::Rule("list".to_owned()),
        ("date", []) => {
            translated.date = true;
            Outcome::Type("The :attribute field must be a valid date.")
        }
        ("max" | "min", [limit]) if is_number(limit) => {
            let kind = match base {
                Base::Upload => "kilobytes",
                Base::Text => "length",
                Base::Json => "items",
                _ if base.is_number() => "value",
                _ => return None,
            };
            Outcome::Rule(format!("{name}_{kind}({limit})"))
        }
        ("file" | "image", []) if base == Base::Upload => Outcome::Rule(name.to_owned()),
        ("mimes" | "extensions", values) if base == Base::Upload && !values.is_empty() => {
            Outcome::Rule(format!("{name}({})", strings()))
        }
        ("between", [low, high]) if base.is_number() && is_number(low) && is_number(high) => {
            Outcome::Rule(format!("between({low}, {high})"))
        }
        ("in", values) if !values.is_empty() => Outcome::Rule(format!("one_of({})", strings())),
        ("not_in", values) if !values.is_empty() => Outcome::Rule(format!("not_one_of({})", strings())),
        (
            "email" | "url" | "uuid" | "ulid" | "ip" | "ipv4" | "ipv6" | "mac_address" | "json" | "timezone"
            | "hex_color" | "alpha" | "alpha_num" | "alpha_dash" | "ascii" | "lowercase" | "uppercase" | "accepted"
            | "declined" | "present" | "filled" | "prohibited" | "missing" | "confirmed" | "bail",
            [],
        ) => Outcome::Rule(name.to_owned()),
        (
            "same"
            | "different"
            | "gt"
            | "gte"
            | "lt"
            | "lte"
            | "required_if_accepted"
            | "required_if_declined"
            | "prohibited_if_accepted"
            | "prohibited_if_declined",
            [other],
        ) if is_field(other) => Outcome::Rule(format!("{name}({})", field(other))),
        (
            "required_with"
            | "required_with_all"
            | "required_without"
            | "required_without_all"
            | "present_with"
            | "present_with_all"
            | "missing_with"
            | "missing_with_all"
            | "prohibits",
            others,
        ) if !others.is_empty() && others.iter().all(|other| is_field(other)) => Outcome::Rule(format!(
            "{name}({})",
            others.iter().map(|other| field(other)).collect::<Vec<_>>().join(", ")
        )),
        // Not `required_if` and the other rules that compare a field with a value: PHP compares
        // loosely, so `1` matches `true`, and takes several values. The framework's rule
        // compares one value exactly, so it would check less than PHP does.
        ("url", schemes) if !schemes.is_empty() && schemes.iter().all(|scheme| is_scheme(scheme)) => {
            Outcome::Rule(format!("url({})", strings()))
        }
        ("uuid", [version]) if matches!(*version, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8") => {
            Outcome::Rule(format!("uuid({version})"))
        }
        // Not `current_password`: the framework's rule checks the session's user, and Restify's
        // requests carry a token.
        ("digits" | "min_digits" | "max_digits" | "multiple_of", [count]) if is_number(count) => {
            Outcome::Rule(format!("{name}({count})"))
        }
        ("digits_between" | "decimal", numbers) if !numbers.is_empty() && numbers.iter().all(|n| is_number(n)) => {
            Outcome::Rule(format!("{name}({})", numbers.join(", ")))
        }
        ("starts_with" | "ends_with" | "doesnt_start_with" | "doesnt_end_with", values) if !values.is_empty() => {
            Outcome::Rule(format!("{name}({})", strings()))
        }
        ("regex" | "not_regex", _) => Outcome::Rule(format!("{name}({})", regex(arguments)?)),
        ("date_format", [format]) => Outcome::Rule(format!("date_format({})", literal(&strftime(format)?))),
        ("after" | "before" | "after_or_equal" | "before_or_equal", ["today"]) => Outcome::Rule(
            match name {
                "after" => "after_today",
                "before" => "before_today",
                "after_or_equal" => "today_or_after",
                _ => "today_or_before",
            }
            .to_owned(),
        ),
        ("after" | "before" | "after_or_equal" | "before_or_equal" | "date_equals", [other]) if is_field(other) => {
            Outcome::Rule(format!("{name}({})", field(other)))
        }
        ("exists" | "unique", [table]) => Outcome::Rule(format!("{name}({})", literal(table))),
        ("exists" | "unique", [table, column]) => {
            Outcome::Rule(format!("{name}({}, {})", literal(table), literal(column)))
        }
        _ => return None,
    })
}

/// A PHP regular expression, such as `/^[a-z]+$/i`, as a Rust string with its flags inline:
/// `r"(?i)^[a-z]+$"`. `None` when its delimiters or flags aren't ones Rust has.
fn regex(pattern: &str) -> Option<String> {
    let delimiter = pattern.chars().next()?;
    let start = delimiter.len_utf8();
    let end = pattern.rfind(delimiter).filter(|end| *end >= start)?;
    let (body, flags) = (&pattern[start..end], &pattern[end + start..]);

    if !flags.chars().all(|flag| matches!(flag, 'i' | 'm' | 's' | 'x' | 'u')) {
        return None;
    }
    let flags: String = flags.chars().filter(|flag| *flag != 'u').collect();
    let inline = if flags.is_empty() {
        String::new()
    } else {
        format!("(?{flags})")
    };

    Some(raw_literal(&format!("{inline}{body}")))
}

/// PHP's date format, such as `Y-m-d`, as a strftime format, `%Y-%m-%d`. `None` when it uses a
/// letter strftime has no equivalent of.
fn strftime(format: &str) -> Option<String> {
    let mut out = String::new();
    let mut characters = format.chars();

    while let Some(character) = characters.next() {
        let directive = match character {
            'd' => "%d",
            'D' => "%a",
            'j' => "%-d",
            'l' => "%A",
            'w' => "%w",
            'z' => "%j",
            'F' => "%B",
            'm' => "%m",
            'M' => "%b",
            'n' => "%-m",
            'Y' => "%Y",
            'y' => "%y",
            'a' => "%P",
            'A' => "%p",
            'g' => "%-I",
            'G' => "%-H",
            'h' => "%I",
            'H' => "%H",
            'i' => "%M",
            's' => "%S",
            'O' => "%z",
            'P' => "%:z",
            'T' => "%Z",
            '\\' => {
                out.push(characters.next()?);
                continue;
            }
            '%' => "%%",
            letter if letter.is_ascii_alphabetic() => return None,
            other => {
                out.push(other);
                continue;
            }
        };
        out.push_str(directive);
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::names::tests::ODD;

    /// Every rule name with every odd argument: no panic, and each rule written is plain Rust.
    #[test]
    fn no_rule_text_panics_or_writes_broken_code() {
        let names = [
            "required",
            "max",
            "min",
            "between",
            "in",
            "not_in",
            "same",
            "after",
            "digits",
            "decimal",
            "regex",
            "not_regex",
            "date_format",
            "exists",
            "unique",
            "starts_with",
            "mimes",
            "url",
            "uuid",
            "required_with",
            "required_if_accepted",
            "unknown",
        ];
        for name in names {
            for argument in ODD {
                for base in [Base::Text, Base::Integer("i64"), Base::Upload, Base::Json] {
                    let text = format!("{name}:{argument}");
                    let rules = [Rule::Text(text.clone()), Rule::Text(format!("{argument}|{text}"))];
                    let translated = translate(&rules, base, |_| Some(*argument));
                    for rule in &translated.rules {
                        assert!(!rule.contains('\n'), "{text:?}: {rule}");
                    }
                    assert_eq!(
                        translated.untranslated.is_empty(),
                        !translated.rules.iter().any(|rule| rule == REFUSE),
                        "{text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_regex_with_any_delimiter_is_read_without_panicking() {
        assert_eq!(regex("/^[a-z]+$/i").as_deref(), Some("r\"(?i)^[a-z]+$\""));
        assert_eq!(regex("é^a+$é").as_deref(), Some("r\"^a+$\""));
        assert_eq!(regex("/a\"b/").as_deref(), Some("\"a\\\"b\""));
        for pattern in ["é", "éé", "/", "", "/x/z"] {
            let _ = regex(pattern);
        }
    }

    #[test]
    fn a_number_or_a_field_must_be_one_rust_reads() {
        let one = |name: &str, argument: &str| {
            translate(
                &[Rule::Text(format!("{name}:{argument}"))],
                Base::Integer("i64"),
                |_| None,
            )
        };
        assert_eq!(one("max", "10").rules, ["max_value(10)"]);
        assert_eq!(one("min", "-1.5").rules, ["min_value(-1.5)"]);
        for odd in ["+1", "1e3", "NaN", "inf", "1.", ".5"] {
            assert_eq!(one("max", odd).rules, [REFUSE], "{odd}");
        }
        assert_eq!(one("same", "type").rules, ["same(type_)"]);
        assert_eq!(one("same", "1abc").rules, [REFUSE]);
    }

    /// Each rule the framework also has is translated, in `#[validate(..)]` and as a `Rule` built
    /// in code. A rule that compares with a value, such as `required_if`, isn't: PHP compares
    /// loosely and the framework exactly, so Rust would check less.
    #[test]
    fn the_framework_rules_are_translated_in_both_forms() {
        use crate::import::repository::rule_call;

        let field_and_call = |text: &str| {
            let translated = translate(&[Rule::Text(text.to_owned())], Base::Text, |_| None);
            let call = translated.rules.first().and_then(|rule| rule_call(rule));
            (translated.rules, call)
        };
        for (text, attribute, call) in [
            ("url:https", "url(\"https\")", Some("Rule::url([\"https\"])")),
            ("url", "url", Some("Rule::url([\"http\", \"https\"])")),
            ("uuid:7", "uuid(7)", Some("Rule::uuid(7)")),
            ("uuid", "uuid", Some("Rule::uuid(None)")),
            ("list", "list", Some("Rule::list()")),
            (
                "required_with:a,b",
                "required_with(a, b)",
                Some("Rule::required_with([\"a\", \"b\"])"),
            ),
            ("prohibits:a", "prohibits(a)", Some("Rule::prohibits([\"a\"])")),
            (
                "required_if_accepted:terms",
                "required_if_accepted(terms)",
                Some("Rule::required_if_accepted(\"terms\")"),
            ),
            ("same:password", "same(password)", Some("Rule::same(\"password\")")),
            ("same:type", "same(type_)", None),
            (
                "starts_with:a,b",
                "starts_with(\"a\", \"b\")",
                Some("Rule::starts_with([\"a\", \"b\"])"),
            ),
            ("decimal:1,2", "decimal(1, 2)", Some("Rule::decimal_between(1, 2)")),
            ("regex:/^a$/", "regex(r\"^a$\")", None),
            ("exists:users", "exists(\"users\")", None),
        ] {
            let (rules, written) = field_and_call(text);
            assert_eq!(rules, [attribute], "{text}");
            assert_eq!(written.as_deref(), call, "{text}");
        }
        for closed in ["required_if:a,1", "uuid:9", "url:http://", "current_password"] {
            assert_eq!(field_and_call(closed).0, [REFUSE], "{closed}");
        }
    }
}
