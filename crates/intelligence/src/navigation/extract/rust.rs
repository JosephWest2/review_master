//! Exact syntax for the two Rust library cards. A navigation ranking hint
//! discards qualification and patterns, so it cannot establish a string type.
use super::*;
use unicode_normalization::{UnicodeNormalization, is_nfc};

pub(super) fn scope(stack: &[Edge<'_>]) -> std::ops::Range<u32> {
    stack
        .iter()
        .rev()
        .find(|e| matches!(e.node.kind(), "block" | "declaration_list"))
        .map_or(0..u32::MAX, |e| range(e.node))
}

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

// Read the bound name, not every path component. Only root declarations
// can redirect a child's import, but a literal include! can use a local name.
pub(super) fn record_root(out: &mut Symbols, node: Node<'_>, stack: &[Edge<'_>], source: &str) {
    use RustOverride::*;
    if matches!(node.kind(), "function_item" | "function_signature_item")
        && let [outer @ .., owner, _] = stack
        && owner.node.kind() == "trait_item"
        && matches!(
            field_text(node, "name", source),
            Some("chars" | "r#chars" | "count" | "r#count")
        )
    {
        // Declaring the trait in an included fragment also puts it in scope.
        if outer.len() == 1 {
            out.rust_exports.extension = true;
        } else if let Some(methods) = &mut out.rust_methods {
            methods.trait_imports.push(RustTraitImport {
                scope: scope(outer),
                library_root: None,
            });
        }
        return;
    }
    let (name, kind, at_root) = match stack {
        _ if node.kind() == "extern_crate_declaration" => (
            field_text(node, "alias", source),
            AllEditions,
            stack.len() == 1,
        ),
        _ if node.kind() == "mod_item" => {
            (field_text(node, "name", source), Rust2015, stack.len() == 1)
        }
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
                        for root in &mut out.rust_exports.roots {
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
    if at_root && let Some(i) = RUST_LIBRARIES.iter().position(|&root| root == name) {
        let root = &mut out.rust_exports.roots[i];
        *root = (*root).max(Some(kind));
    } else if let Some(ty) = ["str", "String", "*"]
        .into_iter()
        .chain(RUST_LIBRARIES)
        .find(|&ty| name == ty)
    {
        if at_root {
            out.rust_exports.shadow(ty);
        } else if let Some(methods) = &mut out.rust_methods {
            methods.type_imports.push((scope(stack), ty));
        }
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

// Rust permits separators after each hex digit, including the last.
// The grammar can lose the entire include or attribute on such a string.
// Retry once with digit placeholders at the same byte offsets. All values,
// including raw strings and literal_path below, still use the original text.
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
    literal_path(path, source)
}

fn literal_path(path: Node<'_>, source: &str) -> Option<Box<str>> {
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

// Both #[path] before an inline module and #![path] inside it select a
// directory for its children. The walk visits both before the first child.
// Keep the literal alternatives from cfg_attr as well as the default name.
#[derive(Default)]
pub(super) struct Modules {
    attributes: HashMap<usize, Locations>,
    generated: usize,
}

#[derive(Default)]
struct Locations {
    fixed: bool,
    literals: Vec<Box<str>>,
    unknown: bool,
}

impl Modules {
    pub(super) fn attribute(&mut self, site: &Site<'_, '_, '_>, i: usize) {
        fn next(n: Node<'_>) -> Option<Node<'_>> {
            std::iter::successors(n.next_sibling(), |s| s.next_sibling()).find(|s| !s.is_extra())
        }
        let (stack, node, source) = (site.ancestors, site.node, site.source);
        let attr = stack[i].node;
        let Some(name) = attr
            .named_children(&mut attr.walk())
            .find(|n| !n.is_extra())
        else {
            return;
        };
        let fixed = name == node;
        let conditional = matches!(&source[name.byte_range()], "cfg_attr" | "r#cfg_attr")
            && std::iter::successors(node.prev_sibling(), |s| s.prev_sibling())
                .find(|s| !s.is_extra())
                .is_some_and(|s| s.kind() == ",");
        if !fixed && !conditional {
            return;
        }
        let item = stack[i - 1].node;
        let target = match item.kind() {
            "attribute_item" => {
                std::iter::successors(item.next_named_sibling(), |s| s.next_named_sibling())
                    .find(|s| !s.is_extra() && s.kind() != "attribute_item")
            }
            "inner_attribute_item" => stack[..i]
                .iter()
                .rev()
                .find(|e| e.node.kind() == "mod_item")
                .map(|e| e.node),
            _ => None,
        };
        let Some(target) = target.filter(|t| t.kind() == "mod_item") else {
            return;
        };
        let choices = self.attributes.entry(target.id()).or_default();
        choices.fixed |= fixed;
        let value = next(node).filter(|n| n.kind() == "=").and_then(next);
        if let Some(path) = value.and_then(|n| literal_path(n, source)) {
            choices.literals.push(path);
        } else {
            choices.unknown = true;
        }
    }

    pub(super) fn declare(
        &mut self,
        node: Node<'_>,
        stack: &[Edge<'_>],
        source: &str,
        out: &mut Symbols,
    ) {
        const MAX_GENERATED: usize = 16 << 20;
        if self.generated > MAX_GENERATED {
            return;
        }
        let modules = &mut out
            .rust_methods
            .get_or_insert_with(Box::default)
            .module_paths;
        let mut prefixes = vec![(String::new(), false)];
        for item in stack
            .iter()
            .map(|e| e.node)
            .filter(|n| n.kind() == "mod_item")
            .chain([node])
        {
            let choices = self.attributes.get(&item.id());
            if choices.is_some_and(|c| c.unknown) {
                modules.push(RustModulePath::Unknown);
            }
            let explicit = choices
                .into_iter()
                .flat_map(|c| &c.literals)
                .map(|s| (&**s, false));
            let implicit = field_text(item, "name", source)
                .filter(|_| choices.is_none_or(|c| !c.fixed))
                .map(|name| {
                    let name = name.strip_prefix("r#").unwrap_or(name);
                    if name.is_ascii() {
                        std::borrow::Cow::Borrowed(name)
                    } else {
                        std::borrow::Cow::Owned(name.nfc().collect::<String>())
                    }
                });
            let mut next = Vec::new();
            for (component, implicit) in explicit.chain(implicit.as_deref().map(|s| (s, true))) {
                for (prefix, nested) in &prefixes {
                    // Bound the product of nested conditional choices before
                    // allocating paths. Keep ordinary navigation on exhaustion.
                    self.generated += prefix.len() + component.len() + 32;
                    if self.generated > MAX_GENERATED {
                        *modules = vec![RustModulePath::Truncated];
                        return;
                    }
                    let nested = if prefix.is_empty() { implicit } else { *nested };
                    if item != node {
                        next.push((format!("{prefix}{component}/"), nested));
                        continue;
                    }
                    let path = format!("{prefix}{component}").into();
                    modules.push(if implicit {
                        RustModulePath::Conventional { nested, path }
                    } else {
                        RustModulePath::Literal { nested, path }
                    });
                }
            }
            prefixes = next;
        }
    }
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
            assert!(symbols.rust_exports.no_std, "{start:?}");
            assert!(symbols.rust_exports.slice_shadowed, "{start:?}");
            let alias = symbols.names.iter().find(|n| &*n.name == "Ticket").unwrap();
            let prefix = source.split_once("Ticket").unwrap().0;
            assert_eq!(alias.byte as usize, prefix.len());
            assert_eq!(alias.span.line as usize, prefix.lines().count());
            assert_eq!(
                alias.span.columns[0] as usize,
                prefix.lines().last().unwrap().chars().count() + 1
            );
            assert_eq!(symbols.rust_methods.unwrap().calls.len(), 1);
        }
        for start in ["#!/usr/bin/env rust-script ", "#!/** doc */", "#!\u{a0}"] {
            let source = format!("{start}[no_std] use support::Ticket as str;\nfn main() {{}}");
            let symbols = Grammar::Rust
                .symbols(&source, Instant::now() + Duration::from_secs(5))
                .unwrap();
            assert!(!symbols.uncertain_bindings, "{start:?}");
            assert!(!symbols.rust_exports.no_std, "{start:?}");
            assert!(!symbols.rust_exports.slice_shadowed, "{start:?}");
        }
    }

    #[test]
    fn rust_includes_record_literal_source_paths_only() {
        let source = r##"
            include!("../receipt.rs");
            std :: include!(/* path */ r#"parts/label.rs"#);
            include!("..\x2fre\u{63}\
                eipt.rs");
            include!("rece\u{0_0_0_0_6_9_}pt.rs");
            include!(r"rece\u{6_9}pt.rs");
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
        assert_eq!(
            paths,
            [
                "../receipt.rs",
                "parts/label.rs",
                "../receipt.rs",
                "receipt.rs",
                r"rece\u{6_9}pt.rs"
            ]
        );
    }

    #[test]
    fn rust_closure_recovery_keeps_literal_includes() {
        let source = r##"
            include!(
                // Columns: {description} | {price}
                "receipt.rs"
            );
            ::std::r#include!(r#"{shop}|labels.rs"# /* |x| { x } */);
            fn example() {
                visit!(|s: &str| { s.chars() });
                check!(run(|| { "text".chars() }));
            }
        "##;
        let symbols = Grammar::Rust
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        let methods = symbols.rust_methods.unwrap();
        let paths: Vec<_> = methods.includes.iter().map(|(_, path)| &**path).collect();
        assert_eq!(paths, ["receipt.rs", "{shop}|labels.rs"]);
        assert_eq!(methods.calls.len(), 2);
    }

    #[test]
    fn rust_module_identifiers_use_nfc_but_literal_directories_keep_their_spelling() {
        // Do not depend on whether the host filesystem can store both names.
        let source = concat!(
            "mod r#K { mod cafe\u{301} { mod 각; } }\n",
            r#"mod K { #![r#path="K"] #[path="cafe\u{301}"] mod part; }"#,
        );
        let symbols = Grammar::Rust
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        assert_eq!(
            symbols.rust_module_paths().collect::<Vec<_>>(),
            [
                &RustModulePath::Conventional {
                    nested: true,
                    path: "K/café/각".into()
                },
                &RustModulePath::Literal {
                    nested: false,
                    path: "K/cafe\u{301}".into()
                },
            ]
        );
    }

    #[test]
    fn rust_includes_keep_import_only_files_and_module_scopes() {
        let parse = |source| {
            Grammar::Rust
                .symbols(source, Instant::now() + Duration::from_secs(5))
                .unwrap()
        };
        let imports = parse("pub use shop::{support::{Ticket as r#str, Tally as _}};");
        assert!(imports.rust_exports.slice_shadowed && imports.rust_exports.extension);
        let nested = parse("mod tests { use super::*; use shop::Ticket as str; }");
        assert!(!nested.rust_exports.slice_shadowed && !nested.rust_exports.extension);

        let source = r##"#[path = "mapped"] mod r#part {
            #[cfg_attr(all(), path = r#"caller.entry"#)] mod source;
            ::std::r#include!("receipt.rs");
        }"##;
        let caller = parse(source);
        assert_eq!(
            caller.rust_module_paths().collect::<Vec<_>>(),
            [
                &RustModulePath::Literal {
                    nested: false,
                    path: "mapped/caller.entry".into()
                },
                &RustModulePath::Conventional {
                    nested: false,
                    path: "mapped/source".into()
                }
            ]
        );
        let choices = parse(
            r#"#[cfg_attr(any(), path = "mapped")] mod part {
            #[path = "caller.entry"] mod source;
        }"#,
        );
        assert_eq!(
            choices.rust_module_paths().collect::<Vec<_>>(),
            [
                &RustModulePath::Literal {
                    nested: false,
                    path: "mapped/caller.entry".into()
                },
                &RustModulePath::Literal {
                    nested: true,
                    path: "part/caller.entry".into()
                }
            ]
        );
        let methods = caller.rust_methods.unwrap();
        let (scope, path) = &methods.includes[0];
        assert_eq!(&**path, "receipt.rs");
        assert_eq!(scope.start as usize, source.find('{').unwrap());
        assert_eq!(scope.end as usize, source.len());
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
