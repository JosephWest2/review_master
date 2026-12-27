//! Exact syntax for the two Rust library cards. A navigation ranking hint
//! discards qualification and patterns, so it cannot establish a string type.
use super::*;

/// The namespaces, as bits (types 1, values 2, macros 4), in which a
/// module-level macro call or attribute can add items that are not in the
/// source: any macro, or an attribute other than the built-in ones that mark
/// or check an item, or derive a standard trait. Bit 8 marks a macro call,
/// which can also declare a module.
pub(super) fn opens(node: Node<'_>, stack: &[Edge<'_>], source: &str) -> u8 {
    const MARKS: &str = "allow cfg cold deny deprecated doc expect forbid ignore inline \
        macro_export macro_use must_use no_mangle non_exhaustive path repr should_panic test \
        track_caller warn";
    const DERIVES: &str = "Clone Copy Debug Default Eq Hash Ord PartialEq PartialOrd";
    let kind = node.kind();
    if kind != "macro_invocation" && kind != "attribute_item" {
        return 0;
    }
    // `name!();` at module level is an expression statement.
    let mut up = stack.iter().rev().map(|e| e.node);
    let parent = up
        .next()
        .filter(|p| p.kind() != "expression_statement")
        .or_else(|| up.next());
    let module = parent.is_some_and(|p| p.kind() == "source_file");
    if !module || kind == "macro_invocation" {
        return if module { 15 } else { 0 };
    }
    let text = &source[node.byte_range()];
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'));
    let words = words
        .filter(|w| !w.is_empty())
        .map(|w| w.rsplit("::").next().unwrap_or(w));
    let has = |list: &str, w: &str| list.split_whitespace().any(|m| m == w);
    match words.collect::<Vec<_>>()[..] {
        ["derive", ref traits @ ..] => 7 * traits.iter().any(|t| !has(DERIVES, t)) as u8,
        // A procedural macro is a function: the macro is not a declaration.
        [
            "proc_macro" | "proc_macro_attribute" | "proc_macro_derive",
            ..,
        ] => 4,
        [head, ..] if !has(MARKS, head) && !text.contains("rustfmt::") => 7,
        _ => 0,
    }
}

/// Records a name whose namespace its role does not say. In a macro's tokens,
/// a name before `::` is a path, and one before `!`, `(` or `::<` a macro or
/// call. Any other could be a field or a binding, and a name in a pattern is
/// usually a new binding. An attribute's name is a macro or built in.
pub(super) fn namespace(
    out: &mut Symbols,
    node: Node<'_>,
    field: &str,
    stack: &[Edge<'_>],
    source: &str,
) {
    let mut up = stack.iter().rev().map(|e| e.node);
    let parent = up.next().map_or("", |p| p.kind());
    let tokens = matches!(parent, "token_tree" | "token_repetition");
    let derive = tokens
        && up.next().is_some_and(|a| {
            a.kind() == "attribute" && source[a.start_byte()..].starts_with("derive")
        });
    // Like a name that a `use` which is not read may bind, a const
    // parameter hides an import wherever it is in scope.
    if parent == "const_parameter"
        && field == "name"
        && let Some(item) = stack.iter().rev().nth(2)
    {
        out.rust_unread
            .push((range(item.node), source[node.byte_range()].into()));
    }
    let next = source[node.end_byte()..].trim_start();
    let segment = next.starts_with("::") && !next.starts_with("::<");
    let list = if field == "path"
        && matches!(parent, "scoped_identifier" | "scoped_type_identifier")
        || tokens && segment
    {
        &mut out.rust_paths
    } else if derive || parent == "attribute" {
        &mut out.rust_attributes
    } else if tokens && !next.starts_with(['!', '(']) && !next.starts_with("::<")
        || (field == "pattern" || parent.ends_with("_pattern")) && field != "type"
    {
        &mut out.rust_vague
    } else {
        return;
    };
    list.push(node.start_byte() as u32);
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

// Rust permits separators after each hex digit, including the last.
// The grammar can lose the entire include or attribute on such a string.
// Retry once with digit placeholders at the same byte offsets. All values,
// including raw strings, still use the original text.
pub(super) fn recover_paths(source: &str, deadline: Instant) -> Result<Option<Tree>, Limit> {
    if !source.contains("include") && !source.contains("path") {
        return Ok(None);
    }
    let mut retry = None;
    for (start, _) in source.match_indices("\\u{") {
        let start = start + 3;
        let rest = &source[start..];
        let Some(end) = rest.find(|c: char| !c.is_ascii_hexdigit() && c != '_') else {
            continue;
        };
        let hex = &rest[..end];
        if !rest[end..].starts_with('}')
            || hex.starts_with('_')
            || !hex.contains('_')
            || hex.bytes().filter(u8::is_ascii_hexdigit).count() > 6
        {
            continue;
        }
        let text = retry.get_or_insert_with(|| source.to_owned());
        for (i, _) in hex.match_indices('_') {
            text.replace_range(start + i..start + i + 1, "0");
        }
    }
    retry
        .map(|text| Grammar::Rust.parse(&text, deadline))
        .transpose()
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
        ("primitive_type", "str") if borrowed => Some(RustString::Typed("str")),
        ("type_identifier", "String") => Some(RustString::Typed("String")),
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
    fn rust_inner_attributes_keep_the_rest_of_the_line_and_original_positions() {
        for start in [
            "#! ",
            "\u{feff}#!\t",
            "// header\n  #!/* 雪 [ /* nested */ */ ",
            "#!\u{85}\u{200e}/* [ */\u{200f}\u{2028}\u{2029}",
            "#! // comment\r\n",
            "#!\n",
            "#![allow(unused)]\n#!\u{2029}\u{200f}/****/ ",
            "#!/usr/bin/env rust-script\n#!\u{2029}\u{200f}/****/ ",
            "#! [allow(unused)] #!\u{2029}\u{200f}/****/ ",
        ] {
            let source = format!(
                "{start}[no_std] use support::Ticket as str;\n\
                 fn f() {{ visit!(|s: &str| {{ s.chars() }}); }}\n"
            );
            let symbols = Grammar::Rust
                .symbols(&source, Instant::now() + Duration::from_secs(5))
                .unwrap();
            assert!(!symbols.uncertain_bindings, "{start:?}");
            assert!(
                symbols.imports.iter().any(|i| i.alias == "str"),
                "{start:?}"
            );
            let alias = symbols.names.iter().find(|n| &*n.name == "Ticket").unwrap();
            let prefix = source.split_once("Ticket").unwrap().0;
            assert_eq!(alias.byte as usize, prefix.len());
            assert_eq!(alias.span.line as usize, prefix.lines().count());
            assert_eq!(
                alias.span.columns[0] as usize,
                prefix.lines().last().unwrap().chars().count() + 1
            );
            assert_eq!(symbols.rust_calls.len(), 1);
        }
        for start in ["#!/usr/bin/env rust-script ", "#!/** doc */", "#!\u{a0}"] {
            let source = format!("{start}[no_std] use support::Ticket as str;\nfn main() {{}}");
            let symbols = Grammar::Rust
                .symbols(&source, Instant::now() + Duration::from_secs(5))
                .unwrap();
            assert!(!symbols.uncertain_bindings, "{start:?}");
            assert!(
                !symbols.imports.iter().any(|i| i.alias == "str"),
                "{start:?}"
            );
        }
    }

    #[test]
    fn rust_closure_recovery_keeps_calls_in_macros() {
        let source = r#"
            fn example() {
                visit!(|s: &str| { s.chars() });
                check!(run(|| { "text".chars() }));
            }
        "#;
        let symbols = Grammar::Rust
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        assert_eq!(symbols.rust_calls.len(), 2);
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
        let calls = &symbols.rust_calls;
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
