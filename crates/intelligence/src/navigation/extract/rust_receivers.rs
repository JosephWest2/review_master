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
    item_macro_until: usize,
    pub(in crate::navigation) opaque_imports: Vec<Range<u32>>,
}

impl Imports {
    pub(in crate::navigation) fn record(&mut self, node: Node<'_>, src: &str, scope: Range<u32>) {
        // Like a use, an extern crate binding is visible throughout its
        // block, even before the declaration. It cannot prove a local path.
        if node.kind() == "extern_crate_declaration" {
            if let Some(binding) = node
                .child_by_field_name("alias")
                .or_else(|| node.child_by_field_name("name"))
            {
                let name = &src[binding.byte_range()];
                self.names
                    .entry(name.strip_prefix("r#").unwrap_or(name).into())
                    .or_default()
                    .push(ImportPath {
                        scope,
                        path: None,
                        renamed: true,
                    });
            }
            return;
        }
        let Some(root) = node.child_by_field_name("argument") else {
            return;
        };
        let direct = node
            .parent()
            .is_some_and(|p| p.kind() == "source_file" || p.kind() == "block")
            && !conditional(node, src);
        let mut clauses = vec![(root, String::new(), None)];
        while let Some((item, mut prefix, group_name)) = clauses.pop() {
            if self.count >= 1024 {
                return;
            }
            let part = |node: Node<'_>| &src[node.byte_range()];
            match item.kind() {
                "scoped_use_list" => {
                    // A grouped self imports the last identifier of this path.
                    // The written prefix can contain spaces or comments after ::.
                    let group_name = item.child_by_field_name("path").map(|path| {
                        prefix.push_str(part(path));
                        part(path.child_by_field_name("name").unwrap_or(path))
                    });
                    prefix.push_str("::");
                    if let Some(list) = item.child_by_field_name("list") {
                        clauses.push((list, prefix, group_name));
                    }
                }
                "use_list" => {
                    for child in item
                        .named_children(&mut item.walk())
                        .filter(|c| !c.is_extra())
                    {
                        clauses.push((child, prefix.clone(), group_name));
                    }
                }
                "use_wildcard" => {} // Already recorded as uncertain by the symbol walk.
                _ => {
                    self.count += 1;
                    let alias = item.child_by_field_name("alias");
                    let name = alias
                        .or_else(|| item.child_by_field_name("name"))
                        .map_or_else(|| part(item), part);
                    let name = if name == "self" {
                        group_name.unwrap_or(name)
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

    // A macro in statement position can introduce items (even without
    // arguments) that hide a type anywhere in the block. Check the block
    // on entry so the item's position relative to a let doesn't matter.
    pub(super) fn macros<'s>(
        &mut self,
        site: &Site<'_, '_, 's>,
        pool: &mut Pool<'s>,
        symbols: &mut Symbols,
    ) {
        let node = site.node;
        for statement in node.named_children(&mut node.walk()) {
            let expr = if statement.kind() == "expression_statement" {
                statement.named_child(0).unwrap_or(statement)
            } else {
                statement
            };
            if !is_invocation(expr, site.source) {
                continue;
            }
            if node.kind() == "source_file" {
                symbols.rust_file_macro = true;
                return;
            }
            self.item_macro_until = self.item_macro_until.max(node.end_byte());
            let name = expr
                .child_by_field_name("macro")
                .or_else(|| expr.child_by_field_name("function"))
                // A qualified name can be a re-export under another name.
                // Its final component alone tells us nothing about the rule.
                .filter(|m| m.kind() == "identifier")
                .map(|m| &site.source[m.byte_range()])
                .unwrap_or_default()
                .trim()
                .trim_start_matches("r#");
            let name = (!name.is_empty()
                && name.len() <= 512
                && !may_emit_item(&site.source[expr.byte_range()])
                && !self.imported_prefix(name, expr.start_byte() as u32))
            .then(|| intern(pool, name));
            symbols.rust_block_macros.push(RustMacro {
                byte: expr.start_byte() as u32,
                scope: range(node),
                name,
            });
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
        while parents.any(|e| is_invocation(e.node, site.source)) {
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
        if applies("macro_use") {
            symbols.rust_macro_use = true;
        }
        if applies("path") {
            site.rust_paths(symbols);
        }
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
        let target = first.path.as_ref().ok_or(())?;
        // Resolve the first component where the use was declared. An
        // inner extern crate does not change an outer use of model::A.
        if self.imported_prefix(target, first.scope.start) {
            return Err(());
        }
        Ok(Some((target, first.renamed)))
    }

    fn imported_prefix(&self, path: &str, at: u32) -> bool {
        let first = path.split("::").next().unwrap_or_default();
        self.names
            .get(first)
            .is_some_and(|bindings| bindings.iter().any(|binding| binding.scope.contains(&at)))
    }
}

// The rule or the invocation can supply the tokens of an item. Another
// bang can call a nested macro whose output is unknown without expansion.
fn may_emit_item(text: &str) -> bool {
    let Some((_, tokens)) = text.split_once('!') else {
        return true;
    };
    tokens.contains('!')
        || tokens
            .split(|c: char| c != '_' && !c.is_alphanumeric())
            .any(|word| {
                matches!(
                    word,
                    "trait"
                        | "impl"
                        | "use"
                        | "const"
                        | "static"
                        | "struct"
                        | "extern"
                        | "mod"
                        | "type"
                )
            })
}

fn is_invocation(node: Node<'_>, src: &str) -> bool {
    if node.kind() == "call_expression"
        && let Some(function) = node.child_by_field_name("function")
        && let Some(args) = node.child_by_field_name("arguments")
    {
        return src[function.end_byte()..args.start_byte()].contains('!');
    }
    node.kind() == "macro_invocation"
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

// Inner attributes at the start of a function body apply to the function
// itself. The normal cursor walk hasn't reached them at the declaration.
fn conditional_body(item: Node<'_>, src: &str) -> bool {
    let Some(body) = item.child_by_field_name("body") else {
        return false;
    };
    for node in body
        .named_children(&mut body.walk())
        .filter(|n| !n.is_extra())
    {
        if node.kind() != "inner_attribute_item" {
            break;
        }
        let Some(attr) = node.named_child(0) else {
            return true;
        };
        if matches!(attribute_name(attr, src), None | Some("cfg" | "cfg_attr"))
            && &src[attr.byte_range()] != "cfg(all())"
        {
            return true;
        }
    }
    false
}

// A more specific restriction still permits the defining module and its
// descendants. Don't infer access elsewhere from an arbitrary path.
fn visibility(item: Node<'_>, src: &str) -> Visibility {
    let Some(vis) = item
        .named_child(0)
        .filter(|v| v.kind() == "visibility_modifier")
    else {
        return Visibility::Local;
    };
    match &src[vis.byte_range()] {
        "pub" | "pub(crate)" | "pub(in crate)" => Visibility::Exported,
        "pub(super)" | "pub(in super)" => Visibility::Parent,
        _ => Visibility::Local,
    }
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

fn receiver(node: Node<'_>) -> RustSelfKind {
    if node.child(0).is_none_or(|n| n.kind() != "&") {
        RustSelfKind::Value
    } else if node
        .named_children(&mut node.walk())
        .any(|n| n.kind() == "mutable_specifier")
    {
        RustSelfKind::Mutable
    } else {
        RustSelfKind::Shared
    }
}

fn instance_arguments(item: Node<'_>) -> Option<(RustSelfKind, u8)> {
    let params = item.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    let mut args = params.named_children(&mut cursor).filter(|n| !n.is_extra());
    let first = args.next()?;
    if first.kind() != "self_parameter" {
        return None;
    }
    let count = args.try_fold(0u8, |count, arg| {
        (arg.kind() == "parameter")
            .then_some(count)
            .and_then(|n| n.checked_add(1))
    })?;
    Some((receiver(first), count))
}

fn literal_path<'a>(node: Node<'_>, src: &'a str) -> Option<&'a str> {
    if !matches!(node.kind(), "string_literal" | "raw_string_literal") {
        return None;
    }
    let (_, quoted) = src[node.byte_range()].split_once('"')?;
    let (path, _) = quoted.rsplit_once('"')?;
    (node.kind() == "raw_string_literal" || !path.contains('\\')).then_some(path)
}

impl<'s> Site<'_, '_, 's> {
    // include! resolves relative to its invoking file, even in an inline
    // module. An alias can be re-exported. Its use clause has no literal
    // and cannot establish which file will invoke it.
    pub(super) fn rust_include(&self, field: &str, symbols: &mut Symbols) {
        let Some(name) = self.node.child_by_field_name(field) else {
            return;
        };
        let name = name.child_by_field_name("name").unwrap_or(name);
        if self.source[name.byte_range()].trim_start_matches("r#") != "include" {
            return;
        }
        let literal = self
            .node
            .named_children(&mut self.node.walk())
            .find(|n| n.kind() == "token_tree")
            .and_then(|args| {
                args.named_children(&mut args.walk())
                    .find(|n| !n.is_extra())
            })
            .and_then(|n| literal_path(n, self.source))
            .map(Box::from);
        symbols.rust_paths.push(RustPath {
            literal,
            inline: false,
            directory: false,
        });
    }

    // Tokens in a macro rule or its arguments can become a source edge at
    // the invocation site. The file containing the rule is no path base.
    pub(super) fn rust_macro_redirect(
        &self,
        symbols: &mut Symbols,
        macro_token: bool,
        last_include_or_bang: &mut Option<(usize, &'static str)>,
    ) {
        let token = self.source[self.node.byte_range()].trim_start_matches("r#");
        // In $($i)*!(...) the repetition itself occupies the macro slot.
        let slot = matches!(self.node.kind(), "metavariable" | "token_repetition");
        if !slot && !matches!(token, "include" | "path" | "!") {
            return;
        }
        if !macro_token
            && !self
                .ancestors
                .iter()
                .any(|e| is_invocation(e.node, self.source))
            || self.ancestors.iter().any(|e| e.node.kind() == "attribute")
        {
            return;
        }
        let forwarded = &mut symbols.rust_forwarding;
        // Look for both tokens in the same argument tree, in either
        // order. The outer invocation's bang, comments and strings do
        // not count. The cursor visits each tree's tokens consecutively.
        if matches!(token, "include" | "!")
            && let Some(args) = self
                .ancestors
                .iter()
                .find(|e| matches!(e.node.kind(), "token_tree" | "arguments"))
        {
            let tree = args.node.id();
            let kind = self.node.kind();
            forwarded.split_include |= last_include_or_bang
                .replace((tree, kind))
                .is_some_and(|(prior, other)| prior == tree && other != kind);
        }
        if token == "!" {
            return;
        }
        let mut rest = std::iter::successors(self.node.next_sibling(), |n| n.next_sibling())
            .filter(|n| !n.is_extra());
        let following = rest.next();
        let next = following.map(|n| n.kind());
        // A format argument such as path = file isn't an attribute. Look
        // for the bracketed token tree or a rule forwarding an entire meta.
        let attribute = || {
            self.ancestors
                .iter()
                .rev()
                .take_while(|e| matches!(e.node.kind(), "token_tree" | "token_repetition"))
                .any(|e| {
                    e.node.child(0).is_some_and(|n| n.kind() == "[")
                        && e.node
                            .parent()
                            .is_some_and(|n| n.kind() != "macro_invocation")
                })
        };
        if slot {
            match next {
                // In `$i $($args)*` or `$i $bang $group` the bang can
                // arrive separately. Formatting rules also use adjacent
                // slots, so require evidence of both tokens together.
                Some("metavariable" | "token_repetition") => {
                    forwarded.adjacent_slots = true;
                    // In `$i $(!($p))*` the rule itself supplies the bang.
                    if let Some(repeat) = following.filter(|n| n.kind() == "token_repetition") {
                        forwarded.callback |= repeat
                            .children(&mut repeat.walk())
                            .find(|n| !n.is_extra() && !matches!(n.kind(), "$" | "(" | "$("))
                            .is_some_and(|n| n.kind() == "!");
                    }
                }
                // include! needs a string, possibly supplied by an argument
                // or another macro. A trailing bare identifier cannot supply one.
                Some("!") => {
                    let last = rest.next().and_then(|args| {
                        args.named_child(args.named_child_count().checked_sub(1)? as u32)
                    });
                    forwarded.callback |= last.is_none_or(|n| n.kind() != "identifier");
                }
                // Look for a use, not a cast such as $kind as u16.
                // Grouped imports and repetitions can nest the alias.
                Some("as") => {
                    let mut before = std::iter::successors(Some(self.node), |n| {
                        n.prev_sibling().or_else(|| {
                            n.parent()
                                .filter(|p| matches!(p.kind(), "token_tree" | "token_repetition"))
                        })
                    })
                    .take_while(|n| n.kind() != ";")
                    .fuse();
                    forwarded.callback |= before.by_ref().take(64).any(|n| n.kind() == "use")
                        || before.next().is_some();
                }
                Some("=") => forwarded.attribute |= attribute(),
                Some("]" | ")" | ",") => forwarded.meta |= attribute(),
                _ => {}
            }
            return;
        }
        forwarded.include |= token == "include";
        forwarded.path |= token == "path";
        forwarded.path_value |= token == "path"
            && next == Some("=")
            && rest.next().is_some_and(|n| {
                matches!(
                    n.kind(),
                    "string_literal" | "raw_string_literal" | "metavariable"
                )
            });
        if token == "include"
            && matches!(next, Some("!" | "as" | "metavariable" | "token_repetition"))
            || token == "path" && next == Some("=") && attribute()
        {
            symbols.rust_paths.push(RustPath {
                literal: None,
                inline: false,
                directory: false,
            });
        }
    }

    // Keep literal targets with the shared parse until it has a file
    // path. A cfg_attr can contain several alternatives and other strings.
    fn rust_paths(&self, symbols: &mut Symbols) {
        let mut prefix = String::new();
        for module in self
            .ancestors
            .iter()
            .filter(|e| e.node.kind() == "mod_item")
        {
            // The enclosing module can itself replace its directory. Its
            // name no longer proves the base of the inner attribute.
            if conditional(module.node, self.source) {
                symbols.rust_paths.push(RustPath {
                    literal: None,
                    inline: true,
                    directory: false,
                });
                return;
            }
            if let Some(name) = module.node.child_by_field_name("name") {
                prefix.push_str(self.source[name.byte_range()].trim_start_matches("r#"));
                prefix.push('/');
            }
        }
        // On an inline module the literal names its child directory. On
        // an external module it names a file whose siblings can be children.
        let directory = self
            .ancestors
            .last()
            .and_then(|attr| {
                std::iter::successors(attr.node.next_named_sibling(), |n| n.next_named_sibling())
                    .take(64)
                    .find(|n| !n.is_extra() && n.kind() != "attribute_item")
            })
            .is_some_and(|n| n.kind() == "mod_item" && n.child_by_field_name("body").is_some());
        let mut pending = vec![self.node];
        while let Some(node) = pending.pop() {
            for child in node.named_children(&mut node.walk()) {
                if child.kind() == "token_tree" {
                    pending.push(child);
                    continue;
                }
                if !matches!(child.kind(), "string_literal" | "raw_string_literal") {
                    continue;
                }
                let key =
                    std::iter::successors(child.prev_named_sibling(), |n| n.prev_named_sibling())
                        .find(|n| !n.is_extra());
                if !key.is_some_and(|n| matches!(&self.source[n.byte_range()], "path" | "r#path")) {
                    continue;
                }
                let literal = literal_path(child, self.source)
                    .map(|path| format!("{prefix}{path}").into_boxed_str());
                symbols.rust_paths.push(RustPath {
                    literal,
                    inline: !prefix.is_empty(),
                    directory,
                });
            }
        }
    }

    pub(super) fn rust_declaration(
        &self,
        def: &mut Definition,
        imports: &Imports,
        pool: &mut Pool<'s>,
        declared: &mut HashMap<u32, Name>,
    ) {
        let Some((edge, outer)) = self.ancestors.split_last() else {
            return;
        };
        if def.kind == Kind::Macro && edge.node.kind() == "macro_definition" {
            if !conditional(edge.node, self.source)
                && !may_emit_item(&self.source[edge.node.byte_range()])
            {
                def.rust = RustDecl::NonItemMacro;
            }
            return;
        }
        if self.node.start_byte() < imports.item_macro_until
            || self.node.start_byte() < imports.conditional_until
            || self.source[self.node.byte_range()].starts_with("r#")
        {
            return;
        }
        let item = edge.node;
        let top = outer.len() == 1;
        let mut tag = RustDecl::Typed(RustSelfKind::Value);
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
                if def.kind == Kind::Field {
                    def.visibility = visibility(item, self.source);
                }
                tag = RustDecl::Typed(receiver(ty));
                while ty.kind() == "reference_type" {
                    let Some(inner) = ty.child_by_field_name("type") else {
                        return;
                    };
                    ty = inner;
                    if ty.kind() == "reference_type" {
                        tag = RustDecl::Typed(RustSelfKind::Nested);
                    }
                }
                ty
            }
            (Kind::Parameter, "self_parameter")
            | (Kind::Method, "function_item" | "function_signature_item") => {
                let [_, imp, body, rest @ ..] = outer else {
                    return;
                };
                if def.kind == Kind::Method && conditional_body(item, self.source) {
                    return;
                }
                if imp.node.kind() == "trait_item" {
                    // Only an unconditional trait declaration can establish
                    // that an imported method would tie or come later.
                    if rest.is_empty()
                        && !conditional(imp.node, self.source)
                        && !conditional(item, self.source)
                        && let Some((mode, _)) = instance_arguments(item)
                    {
                        def.rust = RustDecl::TraitMethod(mode);
                    }
                    return;
                }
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
                    let Some((mode, count)) = instance_arguments(item) else {
                        return;
                    };
                    def.visibility = visibility(item, self.source);
                    tag = if trait_impl {
                        RustDecl::Competitor
                    } else {
                        match mode {
                            RustSelfKind::Value => RustDecl::ValueMethod(count),
                            RustSelfKind::Shared => RustDecl::SharedMethod(count),
                            RustSelfKind::Mutable => RustDecl::MutMethod(count),
                            RustSelfKind::Nested => return,
                        }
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
        let mut path_name = intern(pool, raw);
        if path.kind() == "type_identifier" {
            let Ok(import) = imports.declared(raw, path.start_byte() as u32) else {
                return;
            };
            if let Some((target, renamed)) = import {
                if !target.contains("::") {
                    return;
                }
                tag = match (tag, renamed) {
                    (RustDecl::ValueMethod(n), false) => RustDecl::ImportedValueMethod(n),
                    (RustDecl::SharedMethod(n), false) => RustDecl::ImportedSharedMethod(n),
                    (RustDecl::MutMethod(n), false) => RustDecl::ImportedMutMethod(n),
                    (RustDecl::Typed(mode), false) => RustDecl::Imported(mode),
                    (_, _) if def.kind == Kind::Method => RustDecl::ImportedCompetitor,
                    _ => return,
                };
                path_name = target.clone();
            }
        } else if let Some((first, _)) = raw.split_once("::")
            && !matches!(first, "crate" | "super" | "self")
            && !unshadowed(first)
        {
            return;
        }
        // Most simple annotations already store exactly this spelling.
        if def.hint.as_ref() != Some(&path_name) {
            declared.insert(def.pos, path_name);
        }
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
                .any(|d| d.local && d.rust.receiver().is_some())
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
            statement_macro: self.node.start_byte() < imports.item_macro_until,
            opaque_import: imports
                .opaque_imports
                .iter()
                .any(|scope| scope.contains(&n.byte))
                || symbols
                    .imports
                    .iter()
                    .any(|i| i.visible_at(n) && imports.imported_prefix(&i.module, i.byte)),
        })
    }
}

// Keep the search in declaration order. Each branch covers the union's
// enclosing range and points past both children, so lookup needs no stack.
pub(super) fn scope_index(defs: &[Definition], names: &[Occurrence]) -> Vec<RustBindingRange> {
    fn append(tree: &mut Vec<RustBindingRange>, bounds: &[Range<u32>], first: usize) -> Range<u32> {
        let i = tree.len();
        tree.push(RustBindingRange {
            bytes: 0..0,
            first: first as u32,
            after: 0,
        });
        let bytes = if let [only] = bounds {
            only.clone()
        } else {
            let mid = bounds.len() / 2;
            let left = append(tree, &bounds[..mid], first);
            let right = append(tree, &bounds[mid..], first + mid);
            left.start.min(right.start)..left.end.max(right.end)
        };
        tree[i].bytes = bytes.clone();
        tree[i].after = tree.len() as u32;
        bytes
    }

    let sequential = |d: &Definition| d.local && d.kind == Kind::Variable && d.hidden.start == 0;
    let mut next = HashMap::new();
    let mut bounds: Vec<_> = defs.iter().map(|d| d.scope.clone()).collect();
    for (d, range) in defs.iter().zip(&mut bounds).rev() {
        if !sequential(d) {
            continue;
        }
        // Keep the declaration itself and leave its initializer to the
        // previous binding. Alternatives in one pattern take effect together.
        let own = names[d.pos as usize].byte;
        range.start = range.start.max(own.min(d.hidden.end));
        let (start, end) = next.entry(&d.scope).or_insert((d.hidden.end, d.scope.end));
        if d.hidden.end < *start {
            *end = *start;
            *start = d.hidden.end;
        }
        range.end = range.end.min(*end);
    }
    // When a different kind of declaration ties in this exact scope,
    // bare names also list earlier lets. Keep enough of that prefix for
    // the full list and its truncation flag, alongside the active binding.
    let mut mixed: HashMap<_, _> = defs
        .iter()
        .filter(|d| !sequential(d))
        .map(|d| (&d.scope, resolve::LIMIT + 1))
        .collect();
    for (d, range) in defs.iter().zip(&mut bounds) {
        if sequential(d)
            && let Some(left) = mixed.get_mut(&d.scope)
            && *left > 0
        {
            range.end = d.scope.end;
            *left -= 1;
        }
    }
    let mut tree = Vec::with_capacity(2 * defs.len() - 1);
    append(&mut tree, &bounds, 0);
    tree
}
