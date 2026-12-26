//! Expand translated templates to ordinary Rust format! calls. Preserve the
//! call site's span for implicit captures, and never inspect formatted data.
use proc_macro::{Delimiter, Group, Literal, TokenStream, TokenTree};
use std::collections::HashMap;
use std::sync::LazyLock;

const FORMATS: &str = include_str!("../formats.tsv");

type Catalog = HashMap<&'static str, [&'static str; 2]>;
static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    FORMATS.lines().filter_map(|line| {
        let mut fields = line.split('\t');
        let en = fields.next()?;
        if en.is_empty() || en.starts_with('#') {
            return None;
        }
        Some((en, [fields.next().unwrap_or(""), fields.next().unwrap_or("")]))
    }).collect()
});

// A translator may move named fields, but changing a format specifier or
// dropping a field must never change what the application displays.
fn placeholders(template: &str) -> Option<(Vec<&str>, Vec<&str>)> {
    let mut positional = Vec::new();
    let mut named = Vec::new();
    let mut remaining = template;
    while let Some(index) = remaining.find(['{', '}']) {
        remaining = &remaining[index..];
        if remaining.starts_with("{{") || remaining.starts_with("}}") {
            remaining = &remaining[2..];
            continue;
        }
        let (field, rest) = remaining.strip_prefix('{')?.split_once('}')?;
        if field.contains('{') {
            return None;
        }
        if field.is_empty() || field.starts_with(':') {
            positional.push(field);
        } else {
            named.push(field);
        }
        remaining = rest;
    }
    named.sort_unstable();
    Some((positional, named))
}

/// Called by ui_format!(zh, en, ...). The argument token trees retain
/// their syntax contexts, including closures, borrows and named arguments.
#[proc_macro]
pub fn translated_format(input: TokenStream) -> TokenStream {
    let mut tokens = input.into_iter();
    let index = match tokens.next().map(|t| t.to_string()).as_deref() {
        Some("ja") => 0,
        Some("de") => 1,
        _ => panic!("expected ja or de"),
    };
    tokens.next(); // comma
    let original = tokens.next().expect("expected an English format literal");
    let spelling = original.to_string();
    // Unrecognised literals, including raw strings and escaped templates
    // absent from the catalog, stay in their original Rust representation.
    let localized = spelling.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        .and_then(|en| {
            let translation = CATALOG.get(en)?[index];
            if translation.trim().is_empty() || placeholders(translation)? != placeholders(en)? {
                return None;
            }
            let mut literal = Literal::string(translation);
            literal.set_span(original.span());
            Some(TokenTree::Literal(literal))
        })
        .unwrap_or(original);
    let args = std::iter::once(localized).chain(tokens).collect();
    let mut invocation = "::std::format!".parse::<TokenStream>().unwrap();
    invocation.extend([TokenTree::Group(Group::new(Delimiter::Parenthesis, args))]);
    invocation
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_arguments_can_move_but_implicit_format_specs_cannot() {
        assert_eq!(placeholders("{title} {time}"), placeholders("{time} {title}"));
        assert_ne!(placeholders("{} {:02}"), placeholders("{:02} {}"));
        assert_eq!(placeholders("{{}}"), placeholders(""));
        assert_eq!(placeholders("{bad"), None);
    }

    #[test]
    fn entries_preserve_format_specifiers() {
        let mut seen = std::collections::HashSet::new();
        for line in FORMATS.lines().filter(|s| !s.is_empty() && !s.starts_with('#')) {
            let cols = line.split('\t').collect::<Vec<_>>();
            assert_eq!(cols.len(), 3, "{line}");
            assert!(seen.insert(cols[0]), "duplicate translation for {}", cols[0]);
            let expected = placeholders(cols[0]).unwrap();
            for value in &cols[1..] {
                if !value.is_empty() {
                    assert_eq!(placeholders(value).unwrap(), expected, "{line}");
                }
            }
        }
    }
}
