//! Retain the type *as written*, including its path. A short name extracted
//! from a generic argument, a destructuring pattern or a trait is only a hint.
use super::*;
use std::ops::Range;

struct ImportPath {
    scope: Range<u32>,
    path: Option<Name>,
    renamed: bool,
}

// Type paths are needed only while extracting a blob. Keep the general import
// and offline-reference rules unchanged, including for unsupported use trees.
#[derive(Default)]
pub(in crate::navigation) struct Imports {
    names: HashMap<String, Vec<ImportPath>>,
    macro_args: HashMap<String, u32>,
    count: usize,
    opaque_until: u32,
    conditional_until: usize,
}

impl Imports {
    pub(in crate::navigation) fn record(&mut self, node: Node<'_>, src: &str, scope: Range<u32>) {
        let Some(root) = node.child_by_field_name("argument") else {
            return;
        };
        let direct = node
            .parent()
            .is_some_and(|p| p.kind() == "source_file" || p.kind() == "block")
            && !conditional(node, src);
        let mut clauses = vec![(root, String::new())];
        while let Some((item, mut prefix)) = clauses.pop() {
            if self.count >= 1024 {
                return;
            }
            let part = |node: Node<'_>| &src[node.byte_range()];
            match item.kind() {
                "scoped_use_list" => {
                    if let Some(path) = item.child_by_field_name("path") {
                        prefix.push_str(part(path));
                    }
                    prefix.push_str("::");
                    if let Some(list) = item.child_by_field_name("list") {
                        clauses.push((list, prefix));
                    }
                }
                "use_list" => {
                    for child in item
                        .named_children(&mut item.walk())
                        .filter(|c| !c.is_extra())
                    {
                        clauses.push((child, prefix.clone()));
                    }
                }
                "use_wildcard" => {} // Already recorded as uncertain by the symbol walk.
                _ => {
                    self.count += 1;
                    let alias = item.child_by_field_name("alias");
                    let name = alias
                        .or_else(|| item.child_by_field_name("name"))
                        .map_or_else(|| part(item), part);
                    let name = if name == "self" && !prefix.is_empty() {
                        prefix
                            .trim_end_matches("::")
                            .rsplit("::")
                            .next()
                            .unwrap_or("")
                    } else {
                        name
                    };
                    let raw = name.starts_with("r#");
                    let name = name.strip_prefix("r#").unwrap_or(name).to_owned();
                    let target = item
                        .child_by_field_name("path")
                        .filter(|_| alias.is_some())
                        .unwrap_or(item);
                    let path =
                        (direct && !raw && prefix.len() + part(target).len() <= 512).then(|| {
                            prefix.push_str(part(target));
                            Name::from(prefix)
                        });
                    self.names.entry(name).or_default().push(ImportPath {
                        scope: scope.clone(),
                        path,
                        renamed: alias.is_some(),
                    });
                }
            }
        }
    }

    // A pattern macro can introduce a new binding. The cursor visits the
    // pattern before its body, so only subsequent calls in this scope lose
    // their evidence. A macro used as a value does not hide the receiver.
    pub(super) fn pattern_macro(&mut self, site: &Site<'_, '_, '_>) {
        if site.field == "pattern"
            || site.ancestors.iter().rev().any(|e| {
                e.node.kind().ends_with("_pattern") || e.node.kind() == "closure_parameters"
            })
        {
            let scope = site.ancestors.iter().rev().find(|e| {
                matches!(
                    e.node.kind(),
                    "match_arm"
                        | "if_expression"
                        | "while_expression"
                        | "for_expression"
                        | "closure_expression"
                        | "block"
                        | "function_item"
                )
            });
            if let Some(scope) = scope {
                self.opaque_until = self.opaque_until.max(scope.node.end_byte() as u32);
            }
        }
    }

    // A statement macro can emit a let using an identifier it was passed.
    // Follow nested token trees, but not through a surrounding expression
    // (e.g. a macro used as a value in an initializer).
    pub(super) fn statement_argument(&mut self, site: &Site<'_, '_, '_>, symbols: &Symbols) {
        let name = &site.source[site.node.byte_range()];
        let name = name.strip_prefix("r#").unwrap_or(name);
        if !symbols.definitions.contains_key(name) {
            return;
        }
        let mut parents = site.ancestors.iter().rev();
        // The alternate parse for closure arguments replaces the bang with
        // a space. The original source still distinguishes the invocation.
        // In outer!(inner!(x), || {}), outer can bind x directly.
        while parents.any(|e| {
            if e.node.kind() == "call_expression"
                && let Some(function) = e.node.child_by_field_name("function")
                && let Some(args) = e.node.child_by_field_name("arguments")
            {
                return site.source[function.end_byte()..args.start_byte()].contains('!');
            }
            e.node.kind() == "macro_invocation"
        }) {
            if let Some(block) = parents
                .clone()
                .find(|e| e.node.kind() != "expression_statement")
                && block.node.kind() == "block"
            {
                let end = block.node.end_byte() as u32;
                let until = self.macro_args.entry(name.to_owned()).or_default();
                *until = (*until).max(end);
            }
        }
    }

    pub(super) fn attribute(&mut self, site: &Site<'_, '_, '_>, symbols: &mut Symbols) {
        let name = attribute_name(site.node, site.source);
        let applies = |key| {
            name == Some(key)
                || name == Some("cfg_attr")
                    && site.source[site.node.byte_range()]
                        .split(|c: char| c != '_' && !c.is_alphanumeric())
                        .any(|part| part == key)
        };
        symbols.rust_path_attribute |= applies("path");
        // An inner cfg applies to the containing file or inline module.
        if applies("cfg")
            && let [.., scope, item] = site.ancestors
            && item.node.kind() == "inner_attribute_item"
        {
            self.conditional_until = self.conditional_until.max(scope.node.end_byte());
        }
    }

    // No import leaves a local type available. A conflicting, unsupported
    // or truncated import must never be mistaken for no import.
    fn declared(&self, name: &str, at: u32) -> Result<Option<(&Name, bool)>, ()> {
        if self.count >= 1024 {
            return Err(());
        }
        let mut imports = self
            .names
            .get(name)
            .into_iter()
            .flatten()
            .filter(|i| i.scope.contains(&at));
        let Some(first) = imports.next() else {
            return Ok(None);
        };
        if imports.next().is_some() {
            return Err(());
        }
        Ok(Some((first.path.as_ref().ok_or(())?, first.renamed)))
    }
}

fn attribute_name<'s>(attribute: Node<'_>, src: &'s str) -> Option<&'s str> {
    let id = attribute
        .named_children(&mut attribute.walk())
        .find(|c| !c.is_extra())?;
    let name = &src[id.byte_range()];
    Some(name.strip_prefix("r#").unwrap_or(name))
}

fn conditional(item: Node<'_>, src: &str) -> bool {
    let mut previous = item.prev_named_sibling();
    for _ in 0..64 {
        let Some(node) = previous else { return false };
        if node.kind() == "attribute_item" {
            let name = node.named_child(0).and_then(|a| attribute_name(a, src));
            if matches!(name, None | Some("cfg" | "cfg_attr" | "path")) {
                return true;
            }
        } else if !node.is_extra() {
            return false;
        }
        previous = node.prev_named_sibling();
    }
    true
}

fn simple_type(mut ty: Node<'_>) -> Option<Node<'_>> {
    if ty.kind() == "generic_type" {
        let args = ty.child_by_field_name("type_arguments")?;
        if !args
            .named_children(&mut args.walk())
            .all(|c| c.kind() == "lifetime")
        {
            return None;
        }
        ty = ty.child_by_field_name("type")?;
    }
    matches!(ty.kind(), "type_identifier" | "scoped_type_identifier").then_some(ty)
}

fn nominal(item: Node<'_>, src: &str) -> bool {
    !conditional(item, src)
        && item
            .child_by_field_name("type_parameters")
            .is_none_or(|params| {
                params
                    .named_children(&mut params.walk())
                    .all(|c| c.kind() == "lifetime_parameter")
            })
}

fn instance_arguments(item: Node<'_>) -> Option<u8> {
    let params = item.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    let mut args = params.named_children(&mut cursor).filter(|n| !n.is_extra());
    if args.next()?.kind() != "self_parameter" {
        return None;
    }
    args.try_fold(0u8, |count, arg| {
        (arg.kind() == "parameter")
            .then_some(count)
            .and_then(|n| n.checked_add(1))
    })
}

impl<'s> Site<'_, '_, 's> {
    pub(super) fn rust_declaration(
        &self,
        def: &mut Definition,
        imports: &Imports,
        pool: &mut Pool<'s>,
    ) {
        let Some((edge, outer)) = self.ancestors.split_last() else {
            return;
        };
        if self.node.start_byte() < imports.conditional_until
            || self.source[self.node.byte_range()].starts_with("r#")
        {
            return;
        }
        let item = edge.node;
        let top = outer.len() == 1;
        let mut tag = RustDecl::Typed;
        let unshadowed = |name| {
            matches!(
                imports.declared(name, self.node.start_byte() as u32),
                Ok(None)
            )
        };
        let ty = match (def.kind, item.kind()) {
            (Kind::Type, "struct_item" | "enum_item")
                if top
                    && nominal(item, self.source)
                    && unshadowed(&self.source[self.node.byte_range()]) =>
            {
                def.rust = RustDecl::Nominal;
                return;
            }
            (Kind::Module, "mod_item")
                if outer
                    .iter()
                    .skip(1)
                    .all(|e| matches!(e.node.kind(), "mod_item" | "declaration_list"))
                    && !conditional(item, self.source)
                    && unshadowed(&self.source[self.node.byte_range()]) =>
            {
                def.rust = if item.child_by_field_name("body").is_some() {
                    RustDecl::InlineModule
                } else {
                    RustDecl::Module
                };
                return;
            }
            (Kind::Parameter, "parameter")
            | (Kind::Variable, "let_declaration")
            | (Kind::Field, "field_declaration") => {
                let Some(mut ty) = item.child_by_field_name("type") else {
                    return;
                };
                if !matches!(self.field, "name" | "pattern") || conditional(item, self.source) {
                    return;
                }
                while ty.kind() == "reference_type" {
                    let Some(inner) = ty.child_by_field_name("type") else {
                        return;
                    };
                    ty = inner;
                }
                ty
            }
            (Kind::Parameter, "self_parameter") | (Kind::Method, "function_item") => {
                let [_, imp, body, rest @ ..] = outer else {
                    return;
                };
                if imp.node.kind() != "impl_item"
                    || body.node.kind() != "declaration_list"
                    || !nominal(imp.node, self.source)
                {
                    return;
                }
                let trait_impl = imp.node.child_by_field_name("trait").is_some();
                if def.kind == Kind::Method {
                    if !rest.is_empty() || conditional(item, self.source) {
                        return;
                    }
                    let Some(count) = instance_arguments(item) else {
                        return;
                    };
                    tag = if trait_impl {
                        RustDecl::Competitor
                    } else {
                        RustDecl::Method(count)
                    };
                } else if trait_impl
                    || !matches!(rest, [f, params] if f.node.kind()=="function_item" && params.node.kind()=="parameters")
                {
                    return;
                }
                let Some(ty) = imp.node.child_by_field_name("type") else {
                    return;
                };
                ty
            }
            _ => return,
        };
        let Some(path) = simple_type(ty) else { return };
        if path.byte_range().len() > 512 || outer.iter().any(|e| e.node.kind() == "mod_item") {
            return;
        }
        let raw = &self.source[path.byte_range()];
        if raw.contains("r#") {
            return;
        }
        let mut hint = intern(pool, raw);
        if path.kind() == "type_identifier" {
            let Ok(import) = imports.declared(raw, path.start_byte() as u32) else {
                return;
            };
            if let Some((target, renamed)) = import {
                if !target.contains("::") {
                    return;
                }
                tag = match (tag, renamed) {
                    (RustDecl::Method(count), false) => RustDecl::ImportedMethod(count),
                    (RustDecl::Method(_) | RustDecl::Competitor, _) => RustDecl::ImportedCompetitor,
                    (_, true) => return,
                    _ => RustDecl::Imported,
                };
                hint = target.clone();
            }
        } else if let Some((first, _)) = raw.split_once("::")
            && !matches!(first, "crate" | "super" | "self")
            && !unshadowed(first)
        {
            return;
        }
        def.hint = Some(hint);
        def.rust = tag;
    }

    pub(super) fn rust_call(
        &self,
        n: &Occurrence,
        imports: &Imports,
        symbols: &Symbols,
    ) -> Option<RustCall> {
        let receiver = n.receiver.as_deref()?;
        if n.byte < imports.opaque_until
            || receiver.is_empty()
            || receiver == "self"
            || receiver.contains("r#")
            || n.qualified
            || self.field != "field"
        {
            return None;
        }
        // Parameters and let bindings precede uses. Skip untyped calls without
        // retaining anything per occurrence. A nearer block use can hide a value.
        let local = receiver.split('.').next()?.trim();
        // A capitalized pattern may be a constant or variant. The binding
        // walk skips it, so the apparent outer type isn't reliable.
        if local.starts_with(char::is_uppercase)
            || imports
                .macro_args
                .get(local)
                .is_some_and(|end| n.byte < *end)
            || !symbols
                .definitions
                .get(local)?
                .iter()
                .any(|d| d.local && d.rust.typed())
            || !matches!(imports.declared(local, n.byte), Ok(None))
        {
            return None;
        }
        let (access, outer) = self.ancestors.split_last()?;
        if access.node.kind() != "field_expression" || access.field != "function" {
            return None;
        }
        let value = access.node.child_by_field_name("value")?;
        match value.kind() {
            "identifier" => {}
            "field_expression"
                if value
                    .child_by_field_name("value")
                    .is_some_and(|n| matches!(n.kind(), "self" | "identifier")) => {}
            _ => return None,
        }
        let (parent, rest) = outer.split_last()?;
        if parent.node.kind() != "call_expression" {
            return None;
        }
        let args = parent.node.child_by_field_name("arguments")?;
        let count = args
            .named_children(&mut args.walk())
            .filter(|c| !c.is_extra())
            .count();
        let function = rest.iter().rev().find(|e| {
            matches!(
                e.node.kind(),
                "function_item" | "const_item" | "static_item" | "const_block"
            )
        })?;
        (function.node.kind() == "function_item").then_some(RustCall {
            byte: n.byte,
            function: function.node.start_byte() as u32,
            arguments: u8::try_from(count).ok()?,
        })
    }
}
