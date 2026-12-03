//! The derive macro for Restify.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Attribute, Data, DeriveInput, Expr, ExprLit, Field, Fields, Lit, LitStr, Meta, Token, parse_macro_input};

/// Derives `restify::Schema`: the JSON Schema of an input struct, which tells AI agents what a
/// tool takes.
///
/// Each field's type gives its JSON type and whether it's required. Doc comments become
/// descriptions, and the `#[validate(..)]` rules `min_length`, `max_length`, `min_value`,
/// `max_value`, `email`, and `url` become constraints. `#[serde(rename = "..")]` and the struct's
/// `#[serde(rename_all = "..")]` rename properties, `#[serde(default)]` makes one optional, and
/// `#[serde(skip)]` leaves it out.
///
/// It also writes `Schema::payload`: every field's `#[validate(..)]` rules as Laravel writes them,
/// such as `["required", "in:csv,json"]` for `#[validate(required, one_of("csv", "json"))]`.
/// `Schema::required` lists the fields whose rules include `required`, and `Schema::upload`
/// returns the file that a field of type `UploadedFile` holds.
#[proc_macro_derive(Schema)]
pub fn derive_schema(input: TokenStream) -> TokenStream {
    schema(&parse_macro_input!(input as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn schema(input: &DeriveInput) -> syn::Result<Tokens> {
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "`Schema` can only be derived for a struct",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "`Schema` needs a struct with named fields",
        ));
    };

    let mut rename_all = None;
    for meta in serde(&input.attrs)? {
        if let Meta::NameValue(pair) = &meta
            && pair.path.is_ident("rename_all")
            && let Some(rule) = string(&pair.value)
        {
            rename_all = Some(rule.clone());
        }
    }

    let properties = fields
        .named
        .iter()
        .map(|field| property(field, rename_all.as_ref()))
        .collect::<syn::Result<Vec<_>>>()?;
    let required: Vec<&String> = properties
        .iter()
        .filter_map(|property| property.required.as_ref())
        .collect();
    let uploads: Vec<Tokens> = properties
        .iter()
        .filter_map(|property| {
            let (name, ident) = property.input.as_ref()?;
            Some(quote! { #name => ::restify::Property::upload(&self.#ident), })
        })
        .collect();
    let rules: Vec<&Tokens> = properties.iter().map(|property| &property.rules).collect();
    let properties: Vec<&Tokens> = properties.iter().map(|property| &property.property).collect();
    let name = &input.ident;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();

    Ok(quote! {
        impl #impl_generics ::restify::Schema for #name #type_generics #where_clause {
            fn schema() -> ::restify::__private::Value {
                let mut schema = ::restify::__private::ObjectSchema::new();
                #(#properties)*
                schema.finish()
            }

            fn payload() -> ::restify::__private::Value {
                let mut schema = ::restify::__private::ObjectSchema::new();
                #(#rules)*
                schema.finish_payload()
            }

            fn required() -> &'static [&'static str] {
                &[#(#required),*]
            }

            fn upload(&self, key: &str) -> ::core::option::Option<&::restify::__private::UploadedFile> {
                match key {
                    #(#uploads)*
                    _ => ::core::option::Option::None,
                }
            }
        }
    })
}

/// What the derive writes for one field of the struct.
struct Described {
    /// The code that adds the field to the schema.
    property: Tokens,
    /// The code that adds the field's Laravel rules to the payload.
    rules: Tokens,
    /// The field's name in the input, when its rules include `required`.
    required: Option<String>,
    /// The field's name in the input and in the struct, when serde reads the field.
    input: Option<(String, syn::Ident)>,
}

/// Describes one field of the struct: the code that adds it to the schema, and its names.
fn property(field: &Field, rename_all: Option<&LitStr>) -> syn::Result<Described> {
    let Some(ident) = field.ident.as_ref() else {
        return Err(syn::Error::new_spanned(
            field,
            "`Schema` needs a struct with named fields",
        ));
    };
    let mut name = renamed(ident.to_string().trim_start_matches("r#"), rename_all)?;
    let mut optional = false;
    let mut required = false;
    let mut description = Vec::new();
    let mut constraints = Vec::new();
    let mut rules = Vec::new();

    for attribute in &field.attrs {
        if attribute.path().is_ident("doc") {
            if let Meta::NameValue(doc) = &attribute.meta
                && let Some(text) = string(&doc.value)
            {
                description.push(text.value().trim().to_owned());
            }
        } else if attribute.path().is_ident("validate") {
            let validate = validate_rules(attribute);
            constraints.extend(validate.iter().filter_map(keyword));
            rules.extend(validate.iter().filter_map(laravel_rule));
            required |= validate
                .iter()
                .any(|rule| matches!(rule, Expr::Path(path) if path.path.is_ident("required")));
        }
    }

    for meta in serde(&field.attrs)? {
        let key = meta.path();
        // A field serde never reads isn't in the input's JSON.
        if key.is_ident("skip") || key.is_ident("skip_deserializing") {
            return Ok(Described {
                property: Tokens::new(),
                rules: Tokens::new(),
                required: None,
                input: None,
            });
        }
        optional |= key.is_ident("default");
        if let Meta::NameValue(pair) = &meta
            && pair.path.is_ident("rename")
            && let Some(renamed) = string(&pair.value)
        {
            name = renamed.value();
        }
    }

    let ty = &field.ty;
    let description = description.join(" ");
    let typed_required = quote!(!#optional && <#ty as ::restify::Property>::REQUIRED);
    Ok(Described {
        property: quote! {
            schema.property::<#ty>(#name, #typed_required, #description, &[#(#constraints),*]);
        },
        rules: quote! {
            schema.rules(#name, &[#(#rules),*]);
        },
        required: required.then(|| name.clone()),
        input: Some((name, ident.clone())),
    })
}

/// Returns the rules of a `#[validate(..)]` attribute, read once for everything the derive writes.
/// A rule's own message, as in `required.message("..")`, is left off, so the rule is `required`.
/// Settings such as `label = ".."` are left in, and are no rule to the functions that read these.
fn validate_rules(attribute: &Attribute) -> Vec<Expr> {
    let Ok(rules) = attribute.parse_args_with(Punctuated::<Expr, Token![,]>::parse_terminated) else {
        return Vec::new();
    };

    rules
        .into_iter()
        .map(|mut rule| {
            while let Expr::MethodCall(call) = rule {
                rule = *call.receiver;
            }
            rule
        })
        .collect()
}

/// Returns a rule as Laravel writes it, such as `max:255` for `max_length(255)`. Restify for PHP
/// lists an action's rules this way in its `payload`.
fn laravel_rule(rule: &Expr) -> Option<String> {
    let (function, arguments) = match rule {
        Expr::Path(path) => (path, None),
        Expr::Call(call) => match &*call.func {
            Expr::Path(function) => (function, Some(&call.args)),
            _ => return None,
        },
        _ => return None,
    };
    let name = function.path.get_ident()?.to_string();
    let name = match name.as_str() {
        "min_length" | "min_value" | "min_kilobytes" => "min",
        "max_length" | "max_value" | "max_kilobytes" => "max",
        "one_of" => "in",
        "not_one_of" => "not_in",
        name => name,
    };
    let Some(arguments) = arguments else {
        return Some(name.to_owned());
    };
    let arguments: Vec<String> = arguments
        .iter()
        .map(|argument| match string(argument) {
            Some(text) => text.value(),
            None => quote!(#argument).to_string(),
        })
        .collect();

    Some(format!("{name}:{}", arguments.join(",")))
}

/// Returns the JSON Schema keyword of a rule, such as `maxLength` for `max_length(255)`. Rules
/// without one, such as `required` or `unique(Post::title)`, have none.
fn keyword(rule: &Expr) -> Option<Tokens> {
    let (keyword, value) = match rule {
        Expr::Path(path) if path.path.is_ident("email") => ("format", quote!("email")),
        Expr::Path(path) if path.path.is_ident("url") => ("format", quote!("uri")),
        Expr::Call(call) => {
            let Expr::Path(function) = &*call.func else {
                return None;
            };
            let keyword = match function.path.get_ident()?.to_string().as_str() {
                "min_length" => "minLength",
                "max_length" => "maxLength",
                "min_value" => "minimum",
                "max_value" => "maximum",
                _ => return None,
            };
            let [
                value @ Expr::Lit(ExprLit {
                    lit: Lit::Int(_) | Lit::Float(_),
                    ..
                }),
            ] = call.args.iter().collect::<Vec<_>>()[..]
            else {
                return None;
            };
            (keyword, quote!(#value))
        }
        _ => return None,
    };

    Some(quote! { (#keyword, ::restify::__private::Value::from(#value)) })
}

/// Returns the options of every `#[serde(..)]` attribute in `attributes`.
fn serde(attributes: &[Attribute]) -> syn::Result<Vec<Meta>> {
    let mut options = Vec::new();
    for attribute in attributes.iter().filter(|attribute| attribute.path().is_ident("serde")) {
        options.extend(attribute.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?);
    }

    Ok(options)
}

/// Returns the string literal `value` is, such as the `".."` of `rename = ".."`.
fn string(value: &Expr) -> Option<&LitStr> {
    match value {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text), ..
        }) => Some(text),
        _ => None,
    }
}

/// Returns a snake_case field's name as serde's `rename_all` rule writes it.
fn renamed(field: &str, rule: Option<&LitStr>) -> syn::Result<String> {
    let Some(rule) = rule else {
        return Ok(field.to_owned());
    };
    let capitalize = |word: &str| {
        let mut chars = word.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
            .unwrap_or_default()
    };
    let pascal: String = field.split('_').map(capitalize).collect();

    Ok(match rule.value().as_str() {
        "lowercase" | "snake_case" => field.to_owned(),
        "UPPERCASE" | "SCREAMING_SNAKE_CASE" => field.to_uppercase(),
        "kebab-case" => field.replace('_', "-"),
        "SCREAMING-KEBAB-CASE" => field.to_uppercase().replace('_', "-"),
        "PascalCase" => pascal,
        "camelCase" => {
            let mut chars = pascal.chars();
            chars
                .next()
                .map(|first| first.to_lowercase().chain(chars).collect())
                .unwrap_or_default()
        }
        _ => {
            return Err(syn::Error::new_spanned(
                rule,
                "serde doesn't know this `rename_all` rule",
            ));
        }
    })
}
