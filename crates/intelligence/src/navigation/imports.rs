//! Import syntax is read once, without resolving relative paths until the
//! file has a place in a snapshot. Only literal module names participate.
use super::*;
use crate::{
    Limit,
    tree_sitter::{Node, Query, QueryCursor, QueryCursorOptions, StreamingIterator, Tree},
};
use std::{sync::OnceLock, time::Instant};

fn query(g: Grammar) -> &'static Query {
    macro_rules! statements {
        ($q:literal) => {{
            static Q: OnceLock<Query> = OnceLock::new();
            Q.get_or_init(|| {
                Query::new(&g.language(), concat!($q, " @statement")).expect("bundled import query")
            })
        }};
    }
    use Grammar::*;
    match g {
        Rust => statements!("(use_declaration)"),
        Typescript => statements!(
            "[(import_statement) (export_statement) (variable_declarator) (class_declaration)]"
        ),
        Tsx => statements!(
            "[(import_statement) (export_statement) (variable_declarator) (class_declaration)]"
        ),
        Javascript | Jsx => {
            statements!(
                "[(import_statement) (export_statement) (variable_declarator) (class_declaration)]"
            )
        }
        Python => statements!("[(import_statement) (import_from_statement)]"),
        Go => statements!("[(import_spec) (package_clause)]"),
        C => statements!("(preproc_include)"),
        Cpp => statements!("(preproc_include)"),
        Java => statements!("[(package_declaration) (import_declaration)]"),
        CSharp => statements!("(using_directive)"),
        Php => statements!(
            "[(namespace_definition) (namespace_use_declaration) (require_expression) (require_once_expression) (include_expression) (include_once_expression)]"
        ),
        _ => unreachable!(),
    }
}

pub(super) fn unquote(s: &str) -> Option<&str> {
    let s = s.trim().trim_end_matches(';').trim();
    let quote = s.chars().next()?;
    if !matches!(quote, '\'' | '"' | '`') {
        return None;
    }
    let value = s.strip_prefix(quote)?.strip_suffix(quote)?;
    (!value.contains([quote, '$', '\\'])).then_some(value)
}

impl Symbols {
    // Collect the JavaScript receivers with a known identity in this pass.
    // A closure that writes a class or module can precede its declaration.
    pub(super) fn read_imports<'s>(
        &mut self,
        src: &'s str,
        tree: &Tree,
        deadline: Instant,
    ) -> Result<HashSet<&'s str>, Limit> {
        let mut receivers = HashSet::new();
        let mut angled = Vec::new();
        let mut php_const_imports = HashSet::new();
        let mut cursor = QueryCursor::new();
        let mut check = |_: &crate::tree_sitter::QueryCursorState| crate::progress(deadline);
        let mut statements = cursor.captures_with_options(
            query(self.grammar),
            tree.root_node(),
            src.as_bytes(),
            QueryCursorOptions::new().progress_callback(&mut check),
        );
        while let Some((m, i)) = statements.next() {
            let node = m.captures[*i].node;
            let field = |key: &str| node.child_by_field_name(key).map(|v| &src[v.byte_range()]);
            let line = node.start_position().row as u32 + 1;
            let k = node.kind();
            if k == "use_declaration" {
                // The names a `use` in an inline module binds stay inside it.
                let module = std::iter::successors(node.parent(), |p| p.parent())
                    .find(|p| p.parent().is_some_and(|m| m.kind() == "mod_item"))
                    .map_or(0..u32::MAX, |m| m.start_byte() as u32..m.end_byte() as u32);
                let statement = node.start_byte() as u32..node.end_byte() as u32;
                self.rust_uses.push((statement, module));
            }
            if k == "class_declaration" {
                if let Some(name) = field("name").filter(|name| name.len() <= 512) {
                    receivers.insert(name);
                }
                continue;
            }
            if matches!(
                k,
                "namespace_definition" | "package_clause" | "package_declaration"
            ) {
                let package = field("name")
                    .or_else(|| node.named_child(0).map(|n| &src[n.byte_range()]))
                    .unwrap_or("");
                if package.len() <= 512 {
                    if self.package.is_empty() {
                        self.package = package.into()
                    } else if self.package != package {
                        self.package = "?".into()
                    }
                }
                continue;
            }
            // Read before the size limit: a long exported class is still
            // the module's export.
            if k == "export_statement" && node.parent().is_some_and(|p| p.kind() == "program") {
                self.read_export(node, src);
            }
            if node.byte_range().len() > 8192 {
                self.uncertain_bindings = true;
                continue;
            }
            let text = src[node.byte_range()].trim().trim_end_matches(';');
            let global = self.grammar == Grammar::CSharp
                && node.child(0).is_some_and(|c| c.kind() == "global");
            let mut scope = 0..u32::MAX;
            let mut local = false;
            let mut class = None;
            let mut parent = node.parent();
            if k == "variable_declarator" {
                // Hoisting makes the name visible, not the value. Only later
                // code in the same statement list has passed the initializer.
                if !field("value").is_some_and(|v| v.starts_with("require(")) {
                    continue;
                }
                let mut list = parent.and_then(|decl| decl.parent());
                if let Some(export) = list.filter(|n| n.kind() == "export_statement") {
                    list = export.parent();
                }
                let Some(list) = list else { continue };
                if !matches!(
                    list.kind(),
                    "program"
                        | "statement_block"
                        | "switch_case"
                        | "switch_default"
                        | "for_statement"
                ) {
                    continue;
                }
                scope = node.end_byte() as u32..list.end_byte() as u32;
                // Inside a block or function, it may not run.
                local = list.kind() != "program";
                parent = None;
            }
            while let Some(p) = parent {
                // Python control-flow suites do not create lexical scopes.
                if (self.grammar != Grammar::Python || p.kind() != "block")
                    && matches!(
                        p.kind(),
                        "block"
                            | "statement_block"
                            | "function_definition"
                            | "class_definition"
                            | "namespace_declaration"
                            | "compound_statement"
                    )
                {
                    scope = extract::scope_range(self.grammar, p);
                    if self.grammar == Grammar::Python && p.kind() == "class_definition" {
                        let depth = std::iter::successors(p.parent(), |a| a.parent())
                            .take(256)
                            .count();
                        let depth = u8::try_from(depth).map_err(|_| Limit::Captures)?;
                        class = node.parent().map(|suite| ClassBinding {
                            depth,
                            suite_end: suite.end_byte() as u32,
                        });
                    }
                    local = matches!(
                        (self.grammar, p.kind()),
                        (Grammar::Rust, "block") | (Grammar::Python, "function_definition")
                    );
                    break;
                }
                parent = p.parent();
            }
            let conditional = self.grammar == Grammar::Python
                && node.parent().is_none_or(|suite| {
                    suite.kind() != "module"
                        && suite.parent().is_none_or(|p| {
                            !matches!(p.kind(), "function_definition" | "class_definition")
                        })
                });
            let function = std::cell::Cell::new(false);
            let star = std::cell::Cell::new(false);
            let implicit = std::cell::Cell::new(false);
            // The bytes of the module path a Python import names.
            let path = std::cell::Cell::new(0..0);
            let imported = std::cell::Cell::new(0..0);
            let binding = std::cell::Cell::new(node.start_byte() as u32);
            let mut add = |module: &str, name: &str, alias: &str| {
                if self.imports.len() + self.python_stars.len() < 1024
                    && module.len() <= 512
                    && name.len() <= 512
                    && alias.len() <= 512
                {
                    let list = if star.get() {
                        &mut self.python_stars
                    } else {
                        &mut self.imports
                    };
                    list.push(Import {
                        module: module.into(),
                        name: name.into(),
                        alias: alias.into(),
                        line,
                        byte: binding.get(),
                        statement: text.chars().take(240).collect(),
                        global,
                        conditional,
                        commonjs: k == "variable_declarator",
                        local,
                        function: function.get(),
                        implicit: implicit.get(),
                        class,
                        scope: scope.clone(),
                        path: path.take(),
                        imported: imported.take(),
                        reach: match self.grammar {
                            Grammar::Rust => Reach::of(node, src),
                            _ => Reach::Module,
                        },
                    });
                } else {
                    self.uncertain_bindings = true;
                }
            };
            use Grammar::*;
            match self.grammar {
                Rust => {
                    let Some(path) = field("argument") else {
                        continue;
                    };
                    // A trait can add a method without importing its name,
                    // even in a nested use list or with an anonymous alias.
                    let root = path.trim_start_matches("::").split("::").next();
                    let library_root = RUST_LIBRARIES
                        .into_iter()
                        .position(|name| Some(name) == root);
                    if node.parent().is_some_and(|p| p.kind() == "source_file") {
                        self.rust_exports.trait_import(library_root);
                    }
                    if let Some(methods) = &mut self.rust_methods {
                        // Keep the root until lookup. A module or extern crate
                        // declared later can shadow the standard library.
                        let import = RustTraitImport {
                            scope: node
                                .parent()
                                .filter(|p| p.kind() == "declaration_list")
                                .map_or_else(
                                    || scope.clone(),
                                    |module| extract::scope_range(Rust, module),
                                ),
                            library_root,
                        };
                        if methods.trait_imports.last() != Some(&import) {
                            methods.trait_imports.push(import);
                        }
                    }
                    let (prefix, items) = path
                        .split_once("::{")
                        .map_or(("", path), |(p, r)| (p, r.trim_end_matches('}')));
                    if items.contains(['{', '}']) {
                        // Not read, so a name it may bind is not looked up in
                        // other crates.
                        // In an inline module, only there. A segment before
                        // `::` binds nothing, unless `self` binds it.
                        let inline =
                            std::iter::successors(node.parent(), |p| p.parent()).find(|p| {
                                p.kind() == "declaration_list"
                                    && p.parent().is_some_and(|m| m.kind() == "mod_item")
                            });
                        let scope = match inline {
                            Some(p) if scope.start == 0 => {
                                p.start_byte() as u32..p.end_byte() as u32
                            }
                            _ => scope.clone(),
                        };
                        let flat = path.split_whitespace().collect::<Vec<_>>().join(" ");
                        let word = |c: char| c.is_alphanumeric() || c == '_';
                        let mut rest = &flat[..];
                        while let Some(start) = rest.find(word) {
                            let end = rest[start..]
                                .find(|c| !word(c))
                                .map_or(rest.len(), |e| start + e);
                            let (w, after) = (&rest[start..end], &rest[end..]);
                            // `a as b` binds only `b`.
                            if (flat.contains("self") || !after.starts_with("::"))
                                && !after.starts_with(" as ")
                            {
                                self.rust_unread.push((scope.clone(), w.into()));
                            }
                            rest = after;
                        }
                        if path.contains('*') {
                            self.rust_unread.push((scope.clone(), "*".into()));
                        }
                        continue;
                    }
                    for item in items.split(',') {
                        let (path, alias) = alias(item);
                        let (sub, name) = path.rsplit_once("::").unwrap_or(("", path));
                        let module = [prefix, sub]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join("::");
                        // `as _` binds no name.
                        let alias = alias.rsplit("::").next().unwrap_or(alias);
                        let at = (alias.as_ptr() as usize - src.as_ptr() as usize) as u32;
                        imported.set(at..at + alias.len() as u32);
                        if alias != "_" {
                            add(&module, name, alias);
                        }
                    }
                }
                Typescript | Tsx | Javascript | Jsx => {
                    if k == "export_statement" {
                        continue;
                    }
                    if k == "variable_declarator" {
                        let pattern = node.child_by_field_name("name");
                        if let Some(p) = pattern.filter(|p| p.kind() == "object_pattern")
                            && let Some(module) = (field("value")).and_then(|v| {
                                unquote(v.strip_prefix("require(")?.strip_suffix(')')?)
                            })
                            && module.starts_with('.')
                            && (node.parent().and_then(|d| d.child(0)))
                                .is_some_and(|c| c.kind() == "const")
                        {
                            receivers.insert("require");
                            // `const { a, b: c } = require("./m")`, not of a package or
                            // a binding that can be reassigned
                            for property in p.named_children(&mut p.walk()) {
                                let key = property.child_by_field_name("key").unwrap_or(property);
                                let value = property.child_by_field_name("value").unwrap_or(key);
                                binding.set(value.start_byte() as u32);
                                add(module, &src[key.byte_range()], &src[value.byte_range()]);
                            }
                        } else if let (Some(local), Some(v)) = (field("name"), field("value"))
                            && let Some(rest) = v.strip_prefix("require(")
                            && let Some((path, prop)) = rest.split_once(')')
                            && let Some(module) = unquote(path)
                            && (prop.is_empty() || prop.starts_with('.'))
                        {
                            receivers.extend(["require", local]);
                            add(module, prop.trim_start_matches('.'), local)
                        }
                        continue;
                    }
                    let Some(module) = field("source").and_then(unquote) else {
                        continue;
                    };
                    let Some((clause, _)) = text.rsplit_once("from") else {
                        continue;
                    };
                    let clause = clause
                        .split_once(char::is_whitespace)
                        .map_or("", |(_, s)| s)
                        .trim()
                        .trim_start_matches("type ");
                    let (default, named) = clause.split_once('{').unwrap_or((clause, ""));
                    let default = default.trim().trim_end_matches(',').trim();
                    if let Some(local) = default.strip_prefix("* as ") {
                        add(module, "*", local)
                    } else if !default.is_empty() {
                        add(module, "default", default)
                    }
                    for spec in named.trim().trim_end_matches('}').split(',') {
                        let (name, alias) = alias(spec.trim().trim_start_matches("type "));
                        if !name.is_empty() {
                            add(module, name, alias)
                        }
                    }
                }
                Python => {
                    let module = field("module_name");
                    if let Some(m) = module
                        && node
                            .children(&mut node.walk())
                            .any(|c| c.kind() == "wildcard_import")
                    {
                        let range = |n: Node| n.start_byte() as u32..n.end_byte() as u32;
                        star.set(true);
                        path.set(node.child_by_field_name("module_name").map_or(0..0, range));
                        add(m, "*", "*");
                        continue;
                    }
                    let mut walk = node.walk();
                    for item in node.children_by_field_name("name", &mut walk) {
                        let value =
                            |key| item.child_by_field_name(key).map(|v| &src[v.byte_range()]);
                        let name = value("name").unwrap_or(&src[item.byte_range()]);
                        // Keep the full receiver for pkg.sub.total().
                        // Only the first component binds a local name.
                        let alias = value("alias").unwrap_or(name);
                        let range = |n: Node| n.start_byte() as u32..n.end_byte() as u32;
                        if let Some(m) = module {
                            path.set(node.child_by_field_name("module_name").map_or(0..0, range));
                            imported.set(range(item.child_by_field_name("name").unwrap_or(item)));
                            add(m, name, alias)
                        } else {
                            path.set(range(item.child_by_field_name("name").unwrap_or(item)));
                            add(name, "*", alias)
                        }
                    }
                }
                Go => {
                    if let Some(path) = field("path").and_then(unquote) {
                        implicit.set(field("name").is_none());
                        add(
                            path,
                            "*",
                            field("name")
                                .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path)),
                        )
                    }
                }
                C | Cpp => {
                    let path = field("path");
                    if let Some(path) = path.and_then(unquote) {
                        add(path, "*", "*")
                    } else if let Some(path) =
                        path.and_then(|p| p.strip_prefix('<')?.strip_suffix('>'))
                    {
                        angled.push(path.into());
                    }
                }
                Java => {
                    let mut walk = node.walk();
                    let mut parts = node.named_children(&mut walk).filter(|n| !n.is_extra());
                    let Some(path) = parts.next() else { continue };
                    // `import static a.b.C.m;` imports the member `m` of the
                    // type `a.b.C`, under the name `static` that C#'s
                    // `using static` also takes.
                    let member = node
                        .children(&mut node.walk())
                        .any(|n| n.kind() == "static");
                    if parts.next().is_some_and(|n| n.kind() == "asterisk") {
                        add(
                            &src[path.byte_range()],
                            if member { "static" } else { "*" },
                            "*",
                        )
                    } else if let (Some(package), Some(name)) = (
                        path.child_by_field_name("scope"),
                        path.child_by_field_name("name"),
                    ) {
                        let name = &src[name.byte_range()];
                        add(
                            &src[package.byte_range()],
                            if member { "static" } else { name },
                            name,
                        )
                    }
                }
                CSharp => {
                    let target = node
                        .named_children(&mut node.walk())
                        .filter(|n| !n.is_extra())
                        .last()
                        .and_then(|n| csharp::path(n, src))
                        .unwrap_or_default();
                    if let Some(alias) = field("name") {
                        add(&target, "alias", &csharp::identifier(alias))
                    } else if node
                        .children(&mut node.walk())
                        .any(|n| n.kind() == "static")
                    {
                        add(&target, "static", "*")
                    } else {
                        add(&target, "*", "*")
                    }
                }
                Php if k == "namespace_use_declaration" => {
                    // Of a `use const` only the name is kept, and only where
                    // it is not a global constant's own.
                    let kind = |n: Node<'_>| n.child_by_field_name("type").map(|t| t.kind());
                    let group = node.child_by_field_name("body");
                    let prefix = group.and_then(|_| {
                        node.named_children(&mut node.walk())
                            .find(|p| p.kind() == "namespace_name")
                            .map(|p| &src[p.byte_range()])
                    });
                    let mut walk = node.walk();
                    for clause in group.unwrap_or(node).named_children(&mut walk) {
                        if clause.kind() != "namespace_use_clause" {
                            continue;
                        }
                        function.set(kind(node).or(kind(clause)) == Some("function"));
                        let Some(path) = clause
                            .named_children(&mut clause.walk())
                            .find(|p| matches!(p.kind(), "qualified_name" | "name"))
                        else {
                            continue;
                        };
                        let path = src[path.byte_range()].trim_start_matches('\\');
                        let grouped = prefix.map(|p| format!("{p}\\{path}"));
                        let path = grouped.as_deref().unwrap_or(path);
                        let (ns, name) = path.rsplit_once('\\').unwrap_or(("", path));
                        let alias = clause
                            .child_by_field_name("alias")
                            .map_or(name, |a| &src[a.byte_range()]);
                        if kind(node).or(kind(clause)) == Some("const") {
                            if !ns.is_empty() {
                                php_const_imports.insert(alias.into());
                            }
                            continue;
                        }
                        add(ns, name, alias)
                    }
                }
                // `require 'x.php'`, `require('x.php')` and
                // `require __DIR__ . '/x.php'` name a file beside this one.
                Php => {
                    let mut e = node.named_child(0);
                    while let Some(p) = e.filter(|e| e.kind() == "parenthesized_expression") {
                        e = p.named_child(0);
                    }
                    let mut dir = false;
                    if let Some(b) = e.filter(|b| b.kind() == "binary_expression")
                        && b.child_by_field_name("operator")
                            .is_some_and(|o| o.kind() == ".")
                        && let Some(left) = b.child_by_field_name("left")
                        && src[left.byte_range()].eq_ignore_ascii_case("__DIR__")
                    {
                        e = b.child_by_field_name("right");
                        dir = true;
                    }
                    let path = e.and_then(|e| unquote(&src[e.byte_range()]));
                    if let Some(path) =
                        path.and_then(|p| if dir { p.strip_prefix('/') } else { Some(p) })
                    {
                        add(path, "*", "*")
                    }
                }
                _ => {}
            }
        }
        drop(statements);
        self.cpp.angled = angled;
        self.php_const_imports = php_const_imports;
        if Instant::now() >= deadline {
            return Err(Limit::Timeout);
        }
        if self.imports.len() + self.python_stars.len() >= 1024 || cursor.did_exceed_match_limit() {
            return Err(Limit::Captures);
        }
        if resolve::family(self.grammar) == Grammar::Typescript {
            self.read_commonjs(tree.root_node(), src);
            if self.commonjs.contains_key("*") {
                receivers.insert("require");
            }
        }
        Ok(receivers)
    }
}

impl Symbols {
    /// Record what a top-level JavaScript or TypeScript export statement
    /// exports, other than a declaration with its own export keyword.
    fn read_export(&mut self, node: Node<'_>, src: &str) {
        let text = |n: Node<'_>| {
            let s = &src[n.byte_range()];
            unquote(s).unwrap_or(s)
        };
        let module = node.child_by_field_name("source").map(text);
        let default = node
            .children(&mut node.walk())
            .any(|c| c.kind() == "default");
        // An entry a limit drops leaves the module's exports incomplete, and
        // a lookup through it gives a list.
        let mut add = |name: &str, local: &str, declaration: Option<u32>| {
            if self.js_exports.len() >= 1024
                || name.len() > 512
                || local.len() > 512
                || module.is_some_and(|m| m.len() > 512)
            {
                self.js_exports_cut = true;
                return;
            }
            self.js_exports.push(JsExport {
                name: name.into(),
                local: local.into(),
                module: module.map(Into::into),
                declaration,
            });
        };
        if let Some(declaration) = node.child_by_field_name("declaration") {
            if default {
                match declaration.child_by_field_name("name") {
                    Some(name) => add("default", text(name), Some(name.start_byte() as u32)),
                    None => add("default", "", None),
                }
            }
            return;
        }
        if default {
            match node.child_by_field_name("value") {
                Some(value) if value.kind() == "identifier" => add("default", text(value), None),
                _ => add("default", "", None),
            }
            return;
        }
        let mut walk = node.walk();
        for child in node.named_children(&mut walk) {
            match child.kind() {
                "export_clause" => {
                    let mut specifiers = child.walk();
                    for spec in child.named_children(&mut specifiers) {
                        if let Some(name) = spec.child_by_field_name("name") {
                            let local = text(name);
                            let alias = spec.child_by_field_name("alias").map_or(local, text);
                            add(alias, local, None)
                        }
                    }
                    return;
                }
                // `export * as ns from "./a"`
                "namespace_export" => {
                    if let Some(name) = child.named_children(&mut child.walk()).last() {
                        add(text(name), "*", None)
                    }
                    return;
                }
                _ => {}
            }
        }
        if module.is_some() && node.children(&mut node.walk()).any(|c| c.kind() == "*") {
            add("*", "*", None)
        }
    }
}

impl Symbols {
    /// Read the CommonJS exports one top-level `module.exports = …` writes,
    /// when the source spells their shape. Any other use of the export
    /// object that could change it leaves every export uncertain.
    fn read_commonjs(&mut self, root: Node<'_>, src: &str) {
        let text = |n: Node<'_>| &src[n.byte_range()];
        let mut assigned = None;
        let top = |a: Node<'_>| {
            a.kind() == "assignment_expression"
                && a.parent().is_some_and(|s| {
                    s.kind() == "expression_statement"
                        && s.parent().is_some_and(|r| r.kind() == "program")
                })
        };
        // Until every use checks out, even a previously seen property can be stale.
        let mut entries = Vec::new();
        for (at, _) in src.match_indices("module") {
            if let Some(m) = root.descendant_for_byte_range(at, at + 6)
                && matches!(
                    m.kind(),
                    "identifier"
                        | "shorthand_property_identifier"
                        | "shorthand_property_identifier_pattern"
                )
                && text(m) == "module"
                && m.parent().is_none_or(|p| p.kind() != "member_expression")
            {
                return;
            }
        }
        for (at, _) in src.match_indices("exports") {
            let Some(mut e) = root.descendant_for_byte_range(at, at + 7) else {
                continue;
            };
            if text(e) != "exports" {
                continue;
            }
            if matches!(
                e.kind(),
                "shorthand_property_identifier" | "shorthand_property_identifier_pattern"
            ) {
                return;
            }
            let bare = e.kind() == "identifier";
            if !bare {
                let Some(p) = e.parent().filter(|p| {
                    p.child_by_field_name("object")
                        .is_some_and(|o| text(o) == "module")
                }) else {
                    continue;
                };
                e = p;
            }
            let Some(p) = e.parent() else { continue };
            match p.kind() {
                "member_expression" => {
                    let Some(key) = p.child_by_field_name("property") else {
                        return;
                    };
                    if bare && assigned.is_some()
                        || !p
                            .parent()
                            .is_some_and(|a| top(a) && a.child_by_field_name("left") == Some(p))
                    {
                        return;
                    }
                    entries.push((text(key), CommonJs::Property(key.start_byte() as u32)));
                }
                "assignment_expression"
                    if !bare && assigned.is_none() && entries.is_empty() && top(p) =>
                {
                    assigned = Some(p)
                }
                "arguments"
                    if p.parent()
                        .and_then(|n| n.child_by_field_name("function"))
                        .is_some_and(|c| text(c) == "Object.defineProperty")
                        && p.named_child(0) == Some(e)
                        && p.named_child(1).and_then(|k| unquote(text(k)))
                            == Some("__esModule") => {}
                _ => return,
            }
        }
        if root
            .named_children(&mut root.walk())
            .any(|n| n.kind() == "export_statement")
        {
            return;
        }
        let rhs = assigned.and_then(|a| a.child_by_field_name("right"));
        match rhs.map(|r| (r, r.kind())) {
            None => {}
            Some((object, "object")) => {
                for p in object.named_children(&mut object.walk()) {
                    let key =
                        p.child_by_field_name(if p.kind() == "pair" { "key" } else { "name" });
                    let value = p.child_by_field_name("value");
                    match (p.kind(), key.filter(|k| k.kind() == "property_identifier")) {
                        ("shorthand_property_identifier", _) => {
                            entries.push((text(p), CommonJs::Local(text(p).into())))
                        }
                        ("pair", Some(k)) if value.is_some_and(|v| v.kind() == "identifier") => {
                            entries.push((text(k), CommonJs::Local(value.map_or("", text).into())))
                        }
                        ("pair" | "method_definition", Some(k)) => {
                            entries.push((text(k), CommonJs::Property(k.start_byte() as u32)))
                        }
                        ("comment", _) => {}
                        _ => return,
                    }
                }
            }
            Some((n, "identifier")) => {
                entries.push(("module.exports", CommonJs::Local(text(n).into())))
            }
            Some((_, "function_expression" | "arrow_function" | "class")) => {
                entries.push(("module.exports", CommonJs::Anonymous))
            }
            Some((call, _))
                if entries.is_empty()
                    && let Some(module) = text(call)
                        .strip_prefix("require(")
                        .and_then(|s| s.strip_suffix(')'))
                        .and_then(unquote) =>
            {
                entries.push(("*", CommonJs::Forward(module.into())))
            }
            _ => return,
        }
        for (key, value) in entries {
            if self.commonjs.insert(key.into(), value).is_some() {
                self.commonjs.clear();
                return;
            }
        }
    }
}

fn alias(s: &str) -> (&str, &str) {
    let s = s.trim();
    s.split_once(" as ")
        .map_or((s, s), |(a, b)| (a.trim(), b.trim()))
}

// Look only at macro tokens, including nested groups. Punctuation in a
// comment or string must not turn a literal include! into an ordinary call.
fn closure_tokens(args: Node<'_>) -> bool {
    let mut cursor = args.walk();
    let mut pipe = false;
    let mut block = false;
    loop {
        match cursor.node().kind() {
            "token_tree" if cursor.goto_first_child() => continue,
            "|" | "||" => pipe = true,
            "{" => block = true,
            _ => {}
        }
        if pipe && block {
            return true;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
        }
    }
}

pub(super) fn closure_arguments(src: &str, tree: &Tree, deadline: Instant) -> Option<Tree> {
    static QUERY: OnceLock<Query> = OnceLock::new();
    let q = QUERY.get_or_init(|| {
        Query::new(
            &Grammar::Rust.language(),
            "(macro_invocation \"!\" @bang (token_tree) @args)",
        )
        .expect("Rust macro query")
    });
    let mut cursor = QueryCursor::new();
    let mut check = |_: &crate::tree_sitter::QueryCursorState| crate::progress(deadline);
    let mut matches = cursor.matches_with_options(
        q,
        tree.root_node(),
        src.as_bytes(),
        QueryCursorOptions::new().progress_callback(&mut check),
    );
    let mut rewritten = None;
    while let Some(m) = matches.next() {
        let args = m.captures[1].node;
        let text = &src[args.byte_range()];
        if text.starts_with('(') && text.contains('|') && text.contains('{') && closure_tokens(args)
        {
            rewritten
                .get_or_insert_with(|| src.to_owned())
                .replace_range(m.captures[0].node.byte_range(), " ");
        }
    }
    let tree = Grammar::Rust.parse(&rewritten?, deadline).ok()?;
    (!tree.root_node().has_error()).then_some(tree)
}
