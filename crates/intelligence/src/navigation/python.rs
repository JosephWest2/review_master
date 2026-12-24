//! Python distinguishes a class-local name from a value currently in the class
//! dictionary. The former determines whether lookup can capture a function local.
use super::*;
use crate::tree_sitter::Node;

pub(super) struct ClassDeletion {
    class: ClassBinding,
    scope: std::ops::Range<u32>,
    at: u32,
}

impl Symbols {
    pub(super) fn record_deletion(
        &mut self,
        n: &Occurrence,
        class: ClassBinding,
        scope: std::ops::Range<u32>,
        at: u32,
    ) {
        self.class_deletions
            .entry(n.name.clone())
            .or_default()
            .push(ClassDeletion { class, scope, at });
    }
}

#[derive(Default)]
pub(super) struct ClassLookup {
    local: bool,
    deleted: u32,
    maybe_deleted: u32,
}

pub(super) fn binding(name: &str) -> &str {
    name.split_once('.')
        .map_or(name, |(root, _)| root.trim_end())
}

/// `binding(alias) == name`, without splitting every import of a file for
/// each name in it.
pub(super) fn binds(alias: &str, name: &str) -> bool {
    alias.starts_with(name) && binding(alias) == name
}

impl File {
    pub(super) fn class_lookup(&self, n: &Occurrence, name: &str) -> ClassLookup {
        let mut lookup = ClassLookup::default();
        if n.python_class == 0 {
            return lookup;
        }
        let here = |class: ClassBinding| class.depth == n.python_class;
        lookup.local = self
            .named_at(name, n.byte)
            .any(|d| d.class.is_some_and(here) && d.scope.contains(&n.byte))
            || self.symbols.imports.iter().any(|i| {
                binds(&i.alias, name) && i.class.is_some_and(here) && i.scope.contains(&n.byte)
            });
        for deletion in self.symbols.class_deletions.get(name).into_iter().flatten() {
            if !here(deletion.class) || !deletion.scope.contains(&n.byte) {
                continue;
            }
            lookup.local = true;
            if deletion.at <= n.byte {
                if n.byte < deletion.class.suite_end {
                    lookup.deleted = deletion.at;
                } else {
                    lookup.maybe_deleted = deletion.at;
                }
            }
        }
        lookup
    }
}

impl ClassLookup {
    // Choose the receiver's scope before asking whether it denotes a module.
    // A named import can be any object, even with an outer module of that name.
    pub(super) fn modules<'a>(
        &self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: &'a str,
        bound: Option<&Definition>,
        submodule: impl Fn(&Import) -> bool,
    ) -> Option<impl Iterator<Item = (&'a File, &'a Import)>> {
        let root = binding(receiver);
        let imports = f
            .symbols
            .imports
            .iter()
            .filter(move |i| binds(&i.alias, root) && self.import_visible(i, n));
        let inner = imports.clone().min_by_key(|i| i.scope.len())?;
        if bound.is_some_and(|d| d.scope.len() <= inner.scope.len()) {
            return None;
        }
        let imports = imports.filter(move |i| i.scope == inner.scope);
        if imports
            .clone()
            .any(|i| (i.name != "*" && !submodule(i)) || self.conditional(i.class, i.byte, n))
        {
            return None;
        }
        // A dotted import provides no proof about other package members.
        Some(
            imports
                .filter(move |i| i.alias == receiver)
                .map(move |i| (f, i)),
        )
    }

    pub(super) fn import_visible(&self, i: &Import, n: &Occurrence) -> bool {
        i.visible_at(n)
            && (i.byte <= n.byte || n.body_start > i.scope.start)
            && self.allows(i.class, &i.scope, i.byte)
    }

    pub(super) fn allows(
        &self,
        class: Option<ClassBinding>,
        scope: &std::ops::Range<u32>,
        byte: u32,
    ) -> bool {
        if class.is_some() {
            byte >= self.deleted
        } else {
            // Before the first assignment, or after deletion, a class-local
            // name falls back directly to the module, skipping function cells.
            !self.local || scope.start == 0
        }
    }

    pub(super) fn conditional(
        &self,
        class: Option<ClassBinding>,
        byte: u32,
        n: &Occurrence,
    ) -> bool {
        class.is_some_and(|c| n.byte >= c.suite_end || byte < self.maybe_deleted)
    }
}

/// A name in a function's `global` or `nonlocal` statement.
pub(super) struct Declared {
    pub(super) scope: u32,
    pub(super) name: Name,
    pub(super) global: bool,
}

impl Symbols {
    /// After `global` or `nonlocal`, the function's writes and imports to the
    /// name rebind the module's or the enclosing function's binding, so they
    /// are uses of it rather than local bindings. A global that no module-level
    /// statement binds is created by the functions that assign it: their
    /// assignments stay as they are, since there is nothing else to reach.
    pub(super) fn bind_declared(&mut self, declared: Vec<Declared>) {
        for Declared {
            scope,
            name,
            global,
        } in declared
        {
            let module = |d: &Definition| !d.local && d.class.is_none() && d.scope.start == 0;
            if global
                && !self
                    .definitions
                    .get(&name)
                    .is_some_and(|defs| defs.iter().any(module))
                && !self.imports.iter().any(|i| {
                    !i.local
                        && i.class.is_none()
                        && i.scope.start == 0
                        && binding(&i.alias) == &*name
                })
            {
                continue;
            }
            // An import into the name rebinds it the same way as an assignment.
            let rebinds = self.imports.extract_if(.., |i| {
                i.local
                    && i.class.is_none()
                    && i.scope.start == scope
                    && binding(&i.alias) == &*name
            });
            self.declared_imports.extend(rebinds);
            let Some(defs) = self.definitions.get_mut(&name) else {
                continue;
            };
            defs.retain(|d| {
                let rebinds = d.local && d.class.is_none() && d.scope.start == scope;
                if rebinds {
                    self.names[d.pos as usize].kind = OccurrenceKind::Reference;
                }
                !rebinds
            });
        }
    }
}

/// What a module's `__all__` lists, which is what `from module import *`
/// takes from it.
pub(super) enum All {
    /// String literals, and the names of `from M import __all__ as name`
    /// bindings whose lists are added to them.
    Listed {
        names: Vec<Box<str>>,
        parts: Vec<Box<str>>,
    },
    /// Built or changed in a way that is not read, such as in a loop, under
    /// a condition or from a call.
    Dynamic,
}

impl All {
    pub(super) fn estimated_bytes(&self) -> usize {
        match self {
            All::Listed { names, parts } => names
                .iter()
                .chain(parts)
                .map(|n| 16 + n.len())
                .sum::<usize>(),
            All::Dynamic => 0,
        }
    }
}

/// Reads `__all__` from the module's own statements, in order: an assignment
/// or `+=` of lists, tuples and `+`, or `.extend` and `.append` with
/// literals. Any other statement that names `__all__` makes it dynamic.
pub(super) fn read_all(root: Node, src: &str) -> Option<Box<All>> {
    if !src.contains("__all__") {
        return None;
    }
    let mut all = None;
    for statement in root.named_children(&mut root.walk()) {
        if !src[statement.byte_range()].contains("__all__") {
            continue;
        }
        let step = (statement.kind() == "expression_statement")
            .then(|| statement.named_child(0))
            .flatten();
        let text = |n: Option<Node>| n.map(|n| &src[n.byte_range()]);
        let left = |s: Node| text(s.child_by_field_name("left"));
        // Whether the step replaces the list, and what it adds.
        let change = match step {
            Some(s) if s.kind() == "assignment" && left(s) == Some("__all__") => Some((
                true,
                s.child_by_field_name("right").and_then(|r| listed(r, src)),
            )),
            Some(s) if s.kind() == "augmented_assignment" && left(s) == Some("__all__") => {
                let add = text(s.child_by_field_name("operator")) == Some("+=");
                Some((
                    false,
                    s.child_by_field_name("right")
                        .filter(|_| add)
                        .and_then(|r| listed(r, src)),
                ))
            }
            Some(s) if s.kind() == "call" => {
                let args = s.child_by_field_name("arguments").map(|a| {
                    a.named_children(&mut a.walk())
                        .filter(|n| !n.is_extra())
                        .collect::<Vec<_>>()
                });
                let added = match (text(s.child_by_field_name("function")), args.as_deref()) {
                    (Some("__all__.extend"), Some([arg])) => listed(*arg, src),
                    (Some("__all__.append"), Some([arg])) => {
                        literal(*arg, src).map(|name| (vec![name.into()], Vec::new()))
                    }
                    _ => None,
                };
                (added.is_some() || names_all(statement, src)).then_some((false, added))
            }
            _ => names_all(statement, src).then_some((false, None)),
        };
        let Some((reset, added)) = change else {
            continue;
        };
        all = Some(match (all.take(), added) {
            (_, None) => All::Dynamic,
            (_, Some((names, parts))) if reset => All::Listed { names, parts },
            (
                Some(All::Listed {
                    mut names,
                    mut parts,
                }),
                Some((more, others)),
            ) => {
                names.extend(more);
                parts.extend(others);
                All::Listed { names, parts }
            }
            // Adding to a list that is not read, or not yet bound.
            _ => All::Dynamic,
        });
    }
    all.map(Box::new)
}

type Listed = (Vec<Box<str>>, Vec<Box<str>>);

/// The names of a list built from literals and `+`. A name in the sum is a
/// part, whose list is another module's `__all__`.
fn listed(n: Node, src: &str) -> Option<Listed> {
    let mut out = (Vec::new(), Vec::new());
    collect(n, src, &mut out).then_some(out)
}

fn collect(n: Node, src: &str, out: &mut Listed) -> bool {
    let mut children = n
        .named_children(&mut n.walk())
        .filter(|c| !c.is_extra())
        .collect::<Vec<_>>()
        .into_iter();
    match n.kind() {
        "list" | "tuple" => children.all(|c| {
            literal(c, src)
                .map(|name| out.0.push(name.into()))
                .is_some()
        }),
        "parenthesized_expression" => children
            .next()
            .is_some_and(|inner| collect(inner, src, out)),
        "binary_operator" => {
            n.child_by_field_name("operator")
                .is_some_and(|o| o.kind() == "+")
                && n.child_by_field_name("left")
                    .is_some_and(|l| collect(l, src, out))
                && n.child_by_field_name("right")
                    .is_some_and(|r| collect(r, src, out))
        }
        "identifier" if &src[n.byte_range()] != "__all__" => {
            out.1.push(src[n.byte_range()].into());
            true
        }
        _ => false,
    }
}

/// The identifier a plain string literal spells.
fn literal<'s>(n: Node, src: &'s str) -> Option<&'s str> {
    if n.kind() != "string" || n.named_child_count() > 3 {
        return None;
    }
    let text = src[n.byte_range()].trim_start_matches(['u', 'U', 'r', 'R']);
    let quote = text.chars().next().filter(|q| matches!(q, '\'' | '"'))?;
    let inner = text.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inner.is_empty() && inner.chars().all(|c| c.is_alphanumeric() || c == '_')).then_some(inner)
}

/// Whether a statement names `__all__` other than to rename another
/// module's, as in `from m import __all__ as m_all`: it may bind, change or
/// delete the list.
fn names_all(statement: Node, src: &str) -> bool {
    let mut cursor = statement.walk();
    loop {
        let node = cursor.node();
        if node.kind() == "identifier"
            && &src[node.byte_range()] == "__all__"
            && !node.parent().is_some_and(|p| {
                p.kind() == "dotted_name"
                    && p.parent().is_some_and(|a| {
                        a.kind() == "aliased_import" && a.child_by_field_name("alias").is_some()
                    })
            })
        {
            return true;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() || cursor.node() == statement {
                return false;
            }
        }
    }
}

/// The names a module-level `del` removes, also under `if`, `try`, `for`
/// and `with`, which do not create a scope.
pub(super) fn module_deletions(root: Node, src: &str) -> Vec<Box<str>> {
    if !src.contains("del ") {
        return Vec::new();
    }
    let mut deleted = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        for child in node.named_children(&mut node.walk()) {
            match child.kind() {
                "function_definition" | "class_definition" | "decorated_definition" => {}
                "delete_statement" => {
                    let mut targets = vec![child];
                    while let Some(t) = targets.pop() {
                        for n in t.named_children(&mut t.walk()) {
                            match n.kind() {
                                "identifier" => deleted.push(src[n.byte_range()].into()),
                                "expression_list"
                                | "tuple"
                                | "list"
                                | "parenthesized_expression" => targets.push(n),
                                _ => {}
                            }
                        }
                    }
                }
                "if_statement" | "elif_clause" | "else_clause" | "try_statement"
                | "except_clause" | "finally_clause" | "for_statement" | "while_statement"
                | "with_statement" | "block" => pending.push(child),
                _ => {}
            }
        }
    }
    deleted
}
