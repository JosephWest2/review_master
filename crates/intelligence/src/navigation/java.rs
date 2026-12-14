//! Java instance calls. The variable's declared type identifies a method
//! contract even when the object assigned to it overrides that method.
use super::*;
use crate::tree_sitter::Node;
use std::{
    ops::Range,
    time::{Duration, Instant},
};

/// Java types cannot be extended by partial declarations. A skipped source
/// in a different package cannot add another declaration of api.View.
#[derive(Default)]
pub struct SkippedJava {
    packages: HashSet<String>,
    unknown: bool,
}

impl SkippedJava {
    pub fn record(&mut self, grammar: Grammar, bytes: Option<&[u8]>) {
        if self.unknown || grammar != Grammar::Java {
            return;
        }
        // Bound the extra state even for a snapshot full of unreadable files.
        if self.packages.len() < 1024
            && let Some(package) = bytes.and_then(package_prefix)
        {
            self.packages.insert(package.to_owned());
        } else {
            self.unknown = true;
            self.packages = HashSet::new();
        }
    }
}

// A bad byte later in a source file need not invalidate its package header.
// Only trust a complete declaration at the start, never the directory name.
fn package_prefix(bytes: &[u8]) -> Option<&str> {
    let bytes = &bytes[..bytes.len().min(8192)];
    let bytes = bytes.split(|&b| b == 0).next()?;
    let end = std::str::from_utf8(bytes).map_or_else(|e| e.valid_up_to(), str::len);
    let src = std::str::from_utf8(&bytes[..end]).ok()?;
    let tree = Grammar::Java
        .parse(src, Instant::now() + Duration::from_millis(20))
        .ok()?;
    let root = tree.root_node();
    let package = root
        .named_children(&mut root.walk())
        .find(|n| !matches!(n.kind(), "line_comment" | "block_comment"))?;
    if package.kind() != "package_declaration"
        || package.has_error()
        || src[..package.end_byte()].contains("\\u")
    {
        return None;
    }
    package_name(package, src)
}

pub(super) fn package_name<'s>(package: Node<'_>, src: &'s str) -> Option<&'s str> {
    let name = package
        .named_children(&mut package.walk())
        .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))?;
    path_text(name, src)
}

// Entries are appended in name-byte order by the normal symbol walk. The
// body's opening brace identifies a type even inside another namesake.
#[derive(Default)]
pub(super) struct Facts {
    types: Vec<Owner>,
    methods: Vec<Method>,
    bindings: Vec<Binding>,
    calls: Vec<Call>,
    parameters: Vec<(Name, Range<u32>)>,
    disjoint: Vec<(u32, u32)>,
    // Furthest enclosing derived body seen so far in the source-order walk.
    derived_until: u32,
    // Sorted by alias. The file limit is 1024 imports.
    imports: Vec<(u16, bool)>,
}

struct Owner {
    byte: u32,
    body: u32,
    public: bool,
    interface: bool,
    derived: bool,
}

struct Method {
    byte: u32,
    body: u32,
    required: u32,
    varargs: bool,
    public: bool,
    private: bool,
    is_static: bool,
}

impl Method {
    fn accepts(&self, name: &str, arity: u32, derived: bool) -> bool {
        if self.is_static || arity < self.required || !self.varargs && arity != self.required {
            return false;
        }
        // An inherited overload can win on argument types. A direct,
        // fixed zero-argument declaration settles the call by itself.
        if derived && (arity != 0 || self.varargs) {
            return false;
        }
        // Object contributes overloads even without an explicit base. Its
        // fixed zero-argument methods take priority over a varargs method.
        match name {
            "equals" | "wait" => false,
            "hashCode" | "toString" | "getClass" | "notify" | "notifyAll" | "clone"
            | "finalize" => !self.varargs || arity > 0,
            _ => true,
        }
    }
}

struct Binding {
    byte: u32,
    body: u32,
    ty: Name,
    constructed: bool,
    in_derived: bool,
}

struct Call {
    byte: u32,
    body: u32,
    arity: u32,
}

fn path_text<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let text = &source[node.byte_range()];
    (text.len() <= 512
        && !text.contains(['/', '<', '@', '\\'])
        && !text.contains(char::is_whitespace))
    .then_some(text)
}

fn type_name<'s>(mut node: Node<'_>, source: &'s str) -> Option<&'s str> {
    if node.kind() == "generic_type" {
        node = node.named_child(0)?;
    }
    match node.kind() {
        "type_identifier" | "scoped_type_identifier" => path_text(node, source),
        _ => None,
    }
}

fn constructed<'s>(mut node: Node<'_>, source: &'s str) -> Option<&'s str> {
    while node.kind() == "parenthesized_expression" {
        node = node.named_child(0)?;
    }
    if node.kind() != "object_creation_expression"
        || node.child(0)?.kind() != "new"
        || node.child(node.child_count() as u32 - 1)?.kind() != "argument_list"
    {
        return None;
    }
    type_name(node.child_by_field_name("type")?, source)
}

fn declared<'s>(
    node: Node<'_>,
    parent: Option<Node<'_>>,
    source: &'s str,
) -> Option<(&'s str, bool)> {
    if node.child_by_field_name("dimensions").is_some() {
        return None;
    }
    let ty = match node.kind() {
        "formal_parameter" | "enhanced_for_statement" | "resource" => {
            node.child_by_field_name("type")?
        }
        "variable_declarator" => parent?.child_by_field_name("type")?,
        "catch_formal_parameter" => {
            let catch = node
                .named_children(&mut node.walk())
                .find(|n| n.kind() == "catch_type")?;
            if catch.named_child_count() != 1 {
                return None;
            }
            catch.named_child(0)?
        }
        _ => return None,
    };
    let ty = type_name(ty, source)?;
    if ty == "var" {
        if node.kind() != "resource" {
            let declaration = parent?;
            if declaration.kind() != "local_variable_declaration"
                || declaration
                    .children_by_field_name("declarator", &mut declaration.walk())
                    .nth(1)
                    .is_some()
            {
                return None;
            }
        }
        Some((
            constructed(node.child_by_field_name("value")?, source)?,
            true,
        ))
    } else {
        Some((ty, false))
    }
}

fn body<'t>(mut parents: impl Iterator<Item = Node<'t>>) -> Option<u32> {
    parents
        .find(|p| {
            matches!(
                p.kind(),
                "class_body" | "interface_body" | "enum_body" | "annotation_type_body"
            )
        })
        .map(|n| n.start_byte() as u32)
}

fn modifier(node: Node<'_>, kind: &str) -> bool {
    node.named_child(0).is_some_and(|mods| {
        mods.kind() == "modifiers" && mods.children(&mut mods.walk()).any(|m| m.kind() == kind)
    })
}

impl Facts {
    pub(super) fn estimated_bytes(&self) -> usize {
        size_of::<Self>()
            // Include space in the per-snapshot package table.
            + self.types.capacity() * size_of::<Owner>() + self.types.len() * 128
            + self.methods.capacity() * size_of::<Method>()
            + self.bindings.capacity() * size_of::<Binding>()
            + self.calls.capacity() * size_of::<Call>()
            + self.parameters.capacity() * size_of::<(Name, Range<u32>)>()
            + self.disjoint.capacity() * size_of::<(u32, u32)>()
            + self.imports.capacity() * size_of::<(u16, bool)>()
    }

    pub(super) fn import(&mut self, node: Node<'_>, slot: usize) {
        let is_static = node
            .children(&mut node.walk())
            .any(|n| n.kind() == "static");
        self.imports.push((slot as u16, is_static));
    }

    fn imports<'a>(
        &'a self,
        imports: &'a [Import],
        name: &'a str,
    ) -> impl Iterator<Item = (&'a Import, bool)> {
        let start = self
            .imports
            .partition_point(|&(i, _)| imports[i as usize].alias.as_str() < name);
        self.imports[start..]
            .iter()
            .map(|&(i, is_static)| (&imports[i as usize], is_static))
            .take_while(move |(i, _)| i.alias == name)
    }

    pub(super) fn record<'s, 't>(
        &mut self,
        node: Node<'t>,
        field: &str,
        src: &'s str,
        mut parents: impl Iterator<Item = Node<'t>> + Clone,
        mut intern: impl FnMut(&'s str) -> Name,
    ) -> Option<()> {
        let parent = parents.next()?;
        let byte = node.start_byte() as u32;
        if parent.kind() == "type_parameter" && node.kind() == "type_identifier" {
            let scope = parents.nth(1)?;
            self.parameters.push((
                intern(&src[node.byte_range()]),
                scope.start_byte() as u32..scope.end_byte() as u32,
            ));
        }
        if field != "name" {
            return None;
        }
        match parent.kind() {
            "class_declaration" | "interface_declaration" => {
                let derived = parent.named_children(&mut parent.walk()).any(|n| {
                    matches!(
                        n.kind(),
                        "superclass" | "super_interfaces" | "extends_interfaces"
                    )
                });
                if derived {
                    self.derived_until = self.derived_until.max(parent.end_byte() as u32);
                }
                self.types.push(Owner {
                    byte,
                    body: parent.child_by_field_name("body")?.start_byte() as u32,
                    public: modifier(parent, "public"),
                    interface: parent.kind() == "interface_declaration",
                    derived,
                });
            }
            "method_declaration" => {
                let owner = parents.next()?;
                if !matches!(owner.kind(), "class_body" | "interface_body") {
                    return None;
                }
                let params = parent.child_by_field_name("parameters")?;
                let mut required = 0;
                let mut varargs = false;
                for param in params.named_children(&mut params.walk()) {
                    match param.kind() {
                        "formal_parameter" => required += 1,
                        "spread_parameter" => varargs = true,
                        _ => {}
                    }
                }
                self.methods.push(Method {
                    byte,
                    body: owner.start_byte() as u32,
                    required,
                    varargs,
                    public: modifier(parent, "public") || owner.kind() == "interface_body",
                    private: modifier(parent, "private"),
                    is_static: modifier(parent, "static"),
                });
            }
            "method_invocation" => {
                let object = parent.child_by_field_name("object")?;
                if parent.child_by_field_name("type_arguments").is_some()
                    || parent
                        .named_children(&mut parent.walk())
                        .any(|n| n.kind() == "super")
                {
                    return None;
                }
                let body = body(parents)?;
                match object.kind() {
                    "identifier" => {}
                    "field_access" if object.child_by_field_name("object")?.kind() == "this" => {}
                    _ => self.bindings.push(Binding {
                        byte,
                        body,
                        ty: intern(constructed(object, src)?),
                        constructed: true,
                        in_derived: byte < self.derived_until,
                    }),
                }
                let args = parent.child_by_field_name("arguments")?;
                let arity = args
                    .named_children(&mut args.walk())
                    .filter(|n| !n.is_extra())
                    .count() as u32;
                self.calls.push(Call { byte, body, arity });
            }
            _ => {
                let (ty, constructed) = declared(parent, parents.clone().next(), src)?;
                self.bindings.push(Binding {
                    byte,
                    ty: intern(ty),
                    constructed,
                    in_derived: byte < self.derived_until,
                    body: body(parents)?,
                });
            }
        }
        Some(())
    }

    pub(super) fn finish(
        &mut self,
        definitions: &HashMap<Name, Vec<Definition>>,
        imports: &[Import],
    ) {
        self.imports
            .sort_unstable_by_key(|&(i, _)| &imports[i as usize].alias);
        self.parameters.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        // A name repeated in thousands of methods can also be a field.
        // Keep up to two runs of disjoint scopes, searched independently.
        // More overlaps use the ordinary scan, so a tie stays visible.
        for defs in definitions.values().filter(|defs| defs.len() > 8) {
            let mut splits = defs
                .windows(2)
                .enumerate()
                .filter(|(_, pair)| pair[0].scope.end > pair[1].scope.start);
            let split = splits.next().map_or(0, |(i, _)| i as u32 + 1);
            if splits.next().is_none() {
                self.disjoint.push((defs[0].pos, split));
            }
        }
        self.disjoint.sort_unstable();
    }

    pub(super) fn in_scope<'a>(
        &self,
        defs: &'a [Definition],
        byte: u32,
    ) -> (&'a [Definition], &'a [Definition]) {
        if defs.len() > 8
            && let Ok(i) = self.disjoint.binary_search_by_key(&defs[0].pos, |d| d.0)
        {
            let (a, b) = defs.split_at(self.disjoint[i].1 as usize);
            let search = |run: &'a [Definition]| {
                let i = run.partition_point(|d| d.scope.end <= byte);
                &run[i..(i + 1).min(run.len())]
            };
            (search(a), search(b))
        } else {
            (defs, &[])
        }
    }

    fn binding(&self, byte: u32) -> Option<&Binding> {
        self.bindings
            .binary_search_by_key(&byte, |b| b.byte)
            .ok()
            .map(|i| &self.bindings[i])
    }
}

fn unique<T>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

impl File {
    fn java_binding(&self, site: &Occurrence, receiver: &str, call: &Call) -> Option<&Binding> {
        let facts = self.symbols.java.as_ref()?;
        if let Some(inline) = facts.binding(site.byte) {
            return Some(inline);
        }
        let field = receiver.strip_prefix("this.");
        let mut depth = usize::MAX;
        let mut best = None;
        for d in self.scoped(field.unwrap_or(receiver), site.byte) {
            if !matches!(d.kind, Kind::Variable | Kind::Parameter | Kind::Field)
                || field.is_some() && d.kind != Kind::Field
                || !d.visible_at(site)
            {
                continue;
            }
            let len = d.scope.len();
            if len <= depth {
                best = (len < depth && site.byte < d.uncertain_from).then_some(d);
                depth = len;
            }
        }
        let binding = facts.binding(self.symbols.names[best?.pos as usize].byte)?;
        (binding.body == call.body).then_some(binding)
    }
}

// Per snapshot, key top-level type declarations by package first. Hundreds
// of packages can have an Output, and one file can call output.render()
// thousands of times. None marks a duplicate, even if only one declaration
// has a method with the right name.
type Package = HashMap<Name, Option<(usize, u32)>>;

#[derive(Default)]
pub(super) struct Types {
    named: HashMap<String, Package>,
    unnamed: HashMap<String, Package>,
    members: HashSet<Name>,
}

impl Types {
    pub(super) fn insert(&mut self, id: usize, path: &str, symbols: &Symbols) {
        let package = if symbols.package.is_empty() {
            self.unnamed
                .entry(resolve::directory(path).into())
                .or_default()
        } else {
            self.named.entry(symbols.package.clone()).or_default()
        };
        for (name, defs) in &symbols.definitions {
            for d in defs.iter().filter(|d| d.kind == Kind::Type && !d.local) {
                if d.owner.is_some() {
                    self.members.insert(name.clone());
                } else {
                    let byte = symbols.names[d.pos as usize].byte;
                    package
                        .entry(name.clone())
                        .and_modify(|v| *v = None)
                        .or_insert(Some((id, byte)));
                }
            }
        }
    }

    fn package(&self, file: &File) -> Option<&Package> {
        if file.symbols.package.is_empty() {
            self.unnamed.get(resolve::directory(&file.path))
        } else {
            self.named.get(&file.symbols.package)
        }
    }
}

impl Index {
    /// Only publish this after visiting every entry in the snapshot.
    pub fn set_skipped_java(&mut self, skipped: SkippedJava) {
        self.skipped_java = Some(skipped);
    }

    fn java_package_covered(&self, package: &str) -> bool {
        !self.incomplete
            || self
                .skipped_java
                .as_ref()
                .is_some_and(|missing| !missing.unknown && !missing.packages.contains(package))
    }

    fn java_type<'a>(
        &'a self,
        from: &'a File,
        binding: &'a Binding,
    ) -> Option<(&'a File, &'a Owner)> {
        let s = &from.symbols;
        let facts = s.java.as_ref()?;
        let byte = binding.byte;
        let text = binding.ty.as_ref();
        let (qualified, name) = text
            .rsplit_once('.')
            .map_or((None, text), |(p, n)| (Some(p), n));
        let first = text.split('.').next()?;
        let start = facts
            .parameters
            .partition_point(|(p, _)| p.as_ref() < first);
        if facts.parameters[start..]
            .iter()
            .take_while(|(p, _)| p.as_ref() == first)
            .any(|(_, range)| range.contains(&byte))
        {
            return None;
        }
        // An inherited member type can hide even a single-type import.
        // Without a class hierarchy, a competing member declaration keeps
        // lookup on the list path inside derived classes.
        if binding.in_derived && self.java_types.members.contains(first) {
            return None;
        }
        let nested = || {
            from.scoped(first, byte).filter(|d| {
                d.kind == Kind::Type
                    && (d.local || d.owner.is_some())
                    && d.scope.contains(&byte)
                    && (!d.local || s.names[d.pos as usize].byte <= byte)
            })
        };
        let mut imports = facts.imports(&s.imports, first);
        let siblings = self.java_types.package(from)?;
        let top_level = |pkg: &str| {
            if !self.java_package_covered(pkg) {
                return None;
            }
            let (id, byte) = (*self.java_types.named.get(pkg)?.get(name)?)?;
            Some((&self.files[id], byte))
        };
        let (file, byte) = if let Some(pkg) = qualified {
            // The leading component could denote a type instead of a package.
            if !self.java_package_covered(&s.package)
                || nested().next().is_some()
                || imports.next().is_some()
                || siblings.contains_key(first)
            {
                return None;
            }
            top_level(pkg)?
        } else if let Some(inner) = nested().min_by_key(|d| d.scope.len()) {
            let def = unique(nested().filter(|d| d.scope.len() == inner.scope.len()))?;
            (from, s.names[def.pos as usize].byte)
        } else if let Some((explicit, is_static)) = imports.next() {
            if imports.next().is_some()
                || is_static
                || from
                    .scoped(name, byte)
                    .any(|d| d.kind == Kind::Type && d.owner.is_none())
            {
                return None;
            }
            top_level(&explicit.module)?
        } else if let Some(hit) = siblings.get(name) {
            let (id, byte) = (*hit)?;
            let file = &self.files[id];
            if !std::ptr::eq(from, file) && !self.java_package_covered(&s.package) {
                return None;
            }
            (file, byte)
        } else {
            if self.incomplete {
                return None;
            }
            let (import, is_static) = unique(facts.imports(&s.imports, "*"))?;
            if is_static {
                return None;
            }
            top_level(&import.module)?
        };
        let owner = &file.symbols;
        if owner.uncertain_bindings || owner.package == "?" {
            return None;
        }
        let types = &owner.java.as_ref()?.types;
        let ty = &types[types.binary_search_by_key(&byte, |t| t.byte).ok()?];
        (ty.public || owner.package == s.package).then_some((file, ty))
    }

    pub(super) fn java_method<'a>(
        &'a self,
        from: &'a File,
        site: &'a Occurrence,
        receiver: &str,
    ) -> Option<(&'a File, &'a Definition)> {
        if from.symbols.uncertain_bindings || from.symbols.package == "?" {
            return None;
        }
        let calls = &from.symbols.java.as_ref()?.calls;
        let call = &calls[calls.binary_search_by_key(&site.byte, |c| c.byte).ok()?];
        let binding = from.java_binding(site, receiver, call)?;
        let (file, owner) = self.java_type(from, binding)?;
        let methods = &file.symbols.java.as_ref()?.methods;
        let (def, method) = unique(file.scoped(&site.name, owner.body).filter_map(|d| {
            let byte = file.symbols.names[d.pos as usize].byte;
            let m = &methods[methods.binary_search_by_key(&byte, |m| m.byte).ok()?];
            (m.body == owner.body && d.kind == Kind::Method).then_some((d, m))
        }))?;
        if !method.accepts(&site.name, call.arity, owner.derived)
            || method.private && (!std::ptr::eq(from, file) || call.body != owner.body)
            || !method.public && file.symbols.package != from.symbols.package
            || owner.interface && binding.constructed
        {
            return None;
        }
        Some((file, def))
    }
}
