//! Exact syntax for the two Rust library cards. A navigation ranking hint
//! discards qualification and patterns, so it cannot establish a string type.
use super::*;
use unicode_normalization::{UnicodeNormalization, is_nfc};

// Read the bound name, not every path component. Only root declarations
// can redirect a child's import, but a literal include! can use a local name.
pub(super) fn record_root(out: &mut Symbols, node: Node<'_>, stack: &[Edge<'_>], source: &str) {
    use RustOverride::*;
    let (name, kind, at_root) = match stack {
        [_] => match node.kind() {
            "extern_crate_declaration" => (field_text(node, "alias", source), AllEditions, true),
            "mod_item" => (field_text(node, "name", source), Rust2015, true),
            _ => return,
        },
        [_, .., parent] if matches!(parent.node.kind(), "use_declaration" | "use_list") => {
            let at_root = stack[1].node.kind() == "use_declaration";
            let name = match node.kind() {
                "use_as_clause" => field_text(node, "alias", source),
                "identifier" => Some(&source[node.byte_range()]),
                "scoped_identifier" => field_text(node, "name", source),
                // use foreign::core::{self} binds core.
                "self" => stack
                    .iter()
                    .rev()
                    .find(|e| e.node.kind() == "scoped_use_list")
                    .and_then(|e| e.node.child_by_field_name("path"))
                    .map(|p| field_text(p, "name", source).unwrap_or(&source[p.byte_range()])),
                "use_wildcard" => {
                    if at_root {
                        for root in &mut out.rust_roots {
                            root.get_or_insert(Rust2015);
                        }
                    }
                    Some("*")
                }
                _ => return,
            };
            (name, Rust2015, at_root)
        }
        _ => return,
    };
    let Some(name) = name else { return };
    let name = name.strip_prefix("r#").unwrap_or(name);
    if let Some(methods) = &mut out.rust_methods
        && let Some(ty) = ["str", "String", "*"].into_iter().find(|&ty| name == ty)
        && let Some(scope) = stack
            .iter()
            .rev()
            .find(|e| matches!(e.node.kind(), "source_file" | "block" | "declaration_list"))
    {
        methods.type_imports.push((range(scope.node), ty));
    }
    if at_root && let Some(i) = RUST_LIBRARIES.iter().position(|&root| root == name) {
        out.rust_roots[i] = out.rust_roots[i].max(Some(kind));
    }
}

impl RustMethods {
    /// Rust compares identifiers in NFC. Retain original source spans and
    /// withhold method cards only for names with competing spellings.
    pub(super) fn check_spellings(
        &mut self,
        pool: &Pool<'_>,
        oversized: &[&str],
        deadline: Instant,
    ) -> Result<(), Limit> {
        let mut alternatives = HashMap::new();
        for (i, name) in pool.values().enumerate() {
            if i % 512 == 0 && Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            if name.is_ascii() || is_nfc(name) {
                continue;
            }
            let key: String = name.nfc().collect();
            // Two non-NFC spellings can coincide even if the normalized
            // identifier never occurs in the source.
            if let Some(other) = pool
                .get(key.as_str())
                .or_else(|| alternatives.insert(key, name))
            {
                self.uncertain.insert(other.clone());
                self.uncertain.insert(name.clone());
            }
        }
        // A skipped spelling can normalize to a short, indexed name. Match
        // it without retaining the oversized token or changing source spans.
        for name in oversized {
            if Instant::now() >= deadline {
                return Err(Limit::Timeout);
            }
            let key: String = name.strip_prefix("r#").unwrap_or(name).nfc().collect();
            if let Some(original) = pool
                .get(key.as_str())
                .or_else(|| alternatives.get(&key).copied())
            {
                self.uncertain.insert(original.clone());
            }
        }
        Ok(())
    }
}

fn ungroup(mut node: Node<'_>) -> Option<Node<'_>> {
    while node.kind() == "parenthesized_expression" {
        node = node
            .named_children(&mut node.walk())
            .find(|n| !n.is_extra())?;
    }
    Some(node)
}

fn literal(node: Node<'_>, source: &str) -> bool {
    // Byte strings and C strings share these node kinds.
    matches!(node.kind(), "string_literal" | "raw_string_literal")
        && source[node.byte_range()].starts_with(['"', 'r'])
}

pub(super) fn included_file(node: Node<'_>, source: &str) -> Option<Box<str>> {
    let mac = node.child_by_field_name("macro")?;
    let name = field_text(mac, "name", source).unwrap_or(&source[mac.byte_range()]);
    if !matches!(name, "include" | "r#include") {
        return None;
    }
    let args = node
        .named_children(&mut node.walk())
        .find(|n| n.kind() == "token_tree")?;
    let path = args
        .named_children(&mut args.walk())
        .find(|n| !n.is_extra())?;
    if !literal(path, source) {
        return None;
    }
    if path.kind() == "raw_string_literal" {
        return Some(source[path.named_child(0)?.byte_range()].into());
    }
    // The path is the value of the string, not the spelling of its escapes.
    let mut rest = source[path.byte_range()]
        .strip_prefix('"')?
        .strip_suffix('"')?;
    let mut result = String::new();
    while let Some((text, escape)) = rest.split_once('\\') {
        result.push_str(text);
        let (kind, tail) = escape.split_at_checked(1)?;
        rest = tail;
        result.push(match kind {
            "x" => {
                let (hex, tail) = rest.split_at_checked(2)?;
                rest = tail;
                u8::from_str_radix(hex, 16).ok()? as char
            }
            "u" => {
                let (hex, tail) = rest.strip_prefix('{')?.split_once('}')?;
                rest = tail;
                char::from_u32(u32::from_str_radix(&hex.replace('_', ""), 16).ok()?)?
            }
            "\n" | "\r" => {
                rest = rest.trim_start_matches([' ', '\t', '\n', '\r']);
                continue;
            }
            "t" => '\t',
            "n" => '\n',
            "r" => '\r',
            "\\" | "\"" | "'" => kind.chars().next()?,
            _ => return None,
        });
    }
    result.push_str(rest);
    Some(result.into())
}

pub(super) fn string_binding(p: Node<'_>, name: Node<'_>, source: &str) -> Option<RustString> {
    if !matches!(p.kind(), "parameter" | "let_declaration")
        || p.child_by_field_name("pattern")? != name
    {
        return None;
    }
    // A cfg attribute can remove this declaration and expose an older one.
    if std::iter::successors(p.prev_named_sibling(), |s| s.prev_named_sibling())
        .find(|s| !s.is_extra())
        .is_some_and(|s| s.kind() == "attribute_item")
    {
        return None;
    }
    let Some(ty) = p.child_by_field_name("type") else {
        let value = ungroup(p.child_by_field_name("value")?)?;
        return literal(value, source).then_some(RustString::Literal);
    };
    let borrowed = ty.kind() == "reference_type";
    let inner = if borrowed {
        ty.child_by_field_name("type")?
    } else {
        ty
    };
    match (inner.kind(), &source[inner.byte_range()]) {
        ("primitive_type", "str") if borrowed => Some(RustString::Slice {
            mutable: ty
                .named_children(&mut ty.walk())
                .any(|c| c.kind() == "mutable_specifier"),
        }),
        ("type_identifier", "String") => Some(RustString::Owned),
        _ => None,
    }
}

impl Site<'_, '_, '_> {
    pub(super) fn rust_receiver(
        &self,
        n: &Occurrence,
        names: &[Occurrence],
    ) -> Option<RustReceiver> {
        if n.role != Role::Call || !matches!(&*n.name, "chars" | "count") {
            return None;
        }
        let [.., call, member] = self.ancestors else {
            return None;
        };
        if self.field != "field"
            || member.node.kind() != "field_expression"
            || member.field != "function"
            || call.node.kind() != "call_expression"
        {
            return None;
        }
        let args = call.node.child_by_field_name("arguments")?;
        if args.named_children(&mut args.walk()).any(|n| !n.is_extra()) {
            return None;
        }
        let value = ungroup(member.node.child_by_field_name("value")?)?;
        let position = |node: Node<'_>| {
            names
                .binary_search_by_key(&(node.start_byte() as u32), |n| n.byte)
                .ok()
                .map(|i| i as u32)
        };
        if &*n.name == "count" {
            // Recheck the inner call through the resolver on the same side.
            // Parentheses and comments need no textual matching.
            let inner = value.child_by_field_name("function")?;
            if value.kind() == "call_expression"
                && inner.kind() == "field_expression"
                && field_text(inner, "field", self.source) == Some("chars")
            {
                return Some(RustReceiver::Chars(position(
                    inner.child_by_field_name("field")?,
                )?));
            }
        } else if literal(value, self.source) {
            return Some(RustReceiver::Literal);
        } else if value.kind() == "identifier" && !self.source[value.byte_range()].starts_with("r#")
        {
            // A nested item cannot capture the surrounding function's locals.
            let item = self.ancestors.iter().rev().find(|e| {
                matches!(
                    e.node.kind(),
                    "function_item" | "const_item" | "static_item" | "mod_item"
                )
            })?;
            return Some(RustReceiver::Name {
                pos: position(value)?,
                item: item.node.start_byte() as u32,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rust_includes_record_literal_source_paths_only() {
        let source = r##"
            include!("../receipt.rs");
            std :: include!(/* path */ r#"parts/label.rs"#);
            include!("..\x2fre\u{63}\
                eipt.rs");
            include_str!("text.rs");
            include_bytes!("data.rs");
            include!(concat!("prefix", "suffix.rs"));
            // include!("comment.rs");
        "##;
        let symbols = Grammar::Rust
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        let methods = symbols.rust_methods.unwrap();
        let paths: Vec<_> = methods.includes.iter().map(|(_, path)| &**path).collect();
        assert_eq!(paths, ["../receipt.rs", "parts/label.rs", "../receipt.rs"]);
    }

    #[test]
    fn rust_call_facts_link_the_exact_receiver_through_comments_and_grouping() {
        let source = r#"fn measure(雪: &str) {
    (雪 /* first */)
        .chars(/* all */)
        .count();
    "🍐".chars();
    object.雪.chars(); 雪.chars; 雪.chars(42); 雪.count();
    (雪.chars)(); chars(); str::chars(雪); b"bytes".chars();
}"#;
        let symbols = Grammar::Rust
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        assert!(!symbols.uncertain_bindings);
        let calls = &symbols.rust_methods.as_ref().unwrap().calls;
        let receiver = |at: &str| &calls[&(source.find(at).unwrap() as u32)];
        assert_eq!(calls.len(), 3);
        let RustReceiver::Name { pos, .. } = receiver("chars(") else {
            panic!()
        };
        assert_eq!(
            symbols.names[*pos as usize].byte as usize,
            source.find("雪 /*").unwrap()
        );
        let RustReceiver::Chars(pos) = receiver("count(") else {
            panic!()
        };
        assert_eq!(
            symbols.names[*pos as usize].byte as usize,
            source.find("chars(").unwrap()
        );
        assert!(matches!(receiver("chars();"), RustReceiver::Literal));
    }
}
