//! C# namespaces and partial types can each occupy several disjoint regions.
//! Record transitions at declaration boundaries so lookup only needs a byte offset.
use super::*;
use crate::{
    Limit,
    tree_sitter::{Node, Tree},
};
use std::{borrow::Cow, collections::BTreeMap, ops::Range, time::Instant};

// Keep source spans and signatures verbatim. Only the lookup key loses
// the verbatim prefix and Unicode escapes.
pub(super) fn identifier(text: &str) -> Cow<'_, str> {
    let text = text.strip_prefix('@').unwrap_or(text);
    if !text.contains('\\') {
        return Cow::Borrowed(text);
    }
    let mut result = String::new();
    let mut rest = text;
    while let Some((prefix, escape)) = rest.split_once('\\') {
        let len = match escape.as_bytes().first() {
            Some(b'u') => 4,
            Some(b'U') => 8,
            _ => return Cow::Borrowed(text),
        };
        let Some(ch) = escape
            .get(1..=len)
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .and_then(char::from_u32)
        else {
            return Cow::Borrowed(text);
        };
        result.push_str(prefix);
        result.push(ch);
        rest = &escape[len + 1..];
    }
    result.push_str(rest);
    Cow::Owned(result)
}

// A generic extension header can make the grammar end the surrounding
// class at the first block's closing brace. Parse it as a generic method
// instead, preserving byte offsets, type parameters and constraints.
pub(super) fn extension_blocks(
    src: &str,
    tree: &Tree,
    deadline: Instant,
) -> Result<Option<Tree>, Limit> {
    let mut headers = Vec::new();
    let mut rewritten = None;
    for (start, keyword) in src.match_indices("extension") {
        let end = start + keyword.len();
        if Instant::now() >= deadline {
            return Err(Limit::Timeout);
        }
        if src[end..].trim_start().starts_with(['<', '/'])
            && tree
                .root_node()
                .descendant_for_byte_range(start, end)
                .is_some_and(|n| n.kind() == "identifier" && n.byte_range() == (start..end))
        {
            rewritten
                .get_or_insert_with(|| src.to_owned())
                .replace_range(start..end, "void ____");
            headers.push(start..end);
        }
    }
    let Some(mut rewritten) = rewritten else {
        return Ok(None);
    };
    let parsed = Grammar::CSharp.parse(&rewritten, deadline)?;
    // A file can also call or declare an ordinary method named extension.
    // Restore every occurrence that didn't produce a block in a static class.
    let mut blocks = 0;
    for range in &headers {
        if parsed
            .root_node()
            .descendant_for_byte_range(range.start, range.end)
            .is_some_and(|n| {
                generic_block(n, src)
                    && in_static_class(n, src)
                    && n.child_by_field_name("body")
                        .is_some_and(|body| body.kind() == "block")
            })
        {
            blocks += 1;
        } else {
            rewritten.replace_range(range.clone(), "extension");
        }
    }
    if blocks == 0 {
        return Ok(None);
    }
    Ok(Some(if blocks == headers.len() {
        parsed
    } else {
        Grammar::CSharp.parse(&rewritten, deadline)?
    }))
}

// A conditional compilation branch doesn't introduce a new owner.
fn enclosing_declaration(node: Node<'_>) -> Option<Node<'_>> {
    let mut body = node.parent()?;
    while body.kind().starts_with("preproc_") {
        body = body.parent()?;
    }
    body.parent()
}

fn in_static_class(node: Node<'_>, src: &str) -> bool {
    enclosing_declaration(node)
        .is_some_and(|class| class.kind() == "class_declaration" && modifier(class, src, "static"))
}

pub(super) fn generic_block(node: Node<'_>, src: &str) -> bool {
    node.kind() == "method_declaration"
        && src[node.byte_range()].starts_with("extension")
        && node
            .child_by_field_name("name")
            .is_some_and(|n| n.end_byte() == node.start_byte() + "extension".len())
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub(super) struct Scope {
    pub namespace: String,
    // Include enclosing types and their arities. Panel and Panel<T> are distinct.
    pub owner: String,
    pub file_local: bool,
}

impl Scope {
    pub fn enter_type(&mut self, name: &str, count: u32) {
        self.owner.push_str(&format!(".{name}`{count}"));
    }
}

#[derive(Default)]
pub(super) struct Facts {
    scopes: BTreeMap<u32, Scope>,
    directives: BTreeMap<u32, u32>,
    arities: HashMap<u32, u32>,
    methods: HashMap<u32, Method>,
    this_calls: HashMap<u32, u32>,
    derived: Vec<u32>,
    // A class's first base entry, the only one that can name a class.
    bases: HashMap<u32, Option<String>>,
    // A join source and its right key run outside the preceding range variables.
    join_gaps: Vec<(Range<u32>, Range<u32>)>,
    // `Owner.Name` in `{ Owner.Name: "x" }`, in source order. It starts from
    // the matched value's members, never from a type.
    pattern_paths: Vec<Range<u32>>,
    // Uses of implicit accessor bindings in source order.
    pub(super) implicit_accessors: Vec<u32>,
    // Uses that cannot name a primary-constructor parameter, in source order.
    pub(super) outside_primary: Vec<u32>,
    // Name offsets of static members, and whether using static brings them in.
    statics: HashMap<u32, bool>,
}

pub(super) struct Method {
    pub extension: bool,
    pub parameterless_instance: bool,
    required: u32,
    maximum: u32,
}

impl Method {
    fn parameters(node: Node<'_>, src: &str, mut extension: bool) -> Option<Self> {
        let list = node.child_by_field_name("parameters")?;
        let mut required = 0;
        let mut maximum = 0;
        for child in list.children(&mut list.walk()) {
            // The grammar puts params directly on the list.
            if child.kind() == "params" {
                maximum = u32::MAX;
                break;
            }
            if child.kind() != "parameter" {
                continue;
            }
            if !extension && maximum == 0 && modifier(child, src, "this") {
                extension = true;
                continue;
            }
            maximum += 1;
            // An attribute can also make a parameter optional.
            if !child
                .children(&mut child.walk())
                .any(|c| matches!(c.kind(), "=" | "attribute_list"))
            {
                required += 1;
            }
        }
        if list.has_error() {
            required = 0;
            maximum = u32::MAX;
        }
        let parameterless_instance = maximum == 0
            && !extension
            && node.child_by_field_name("type_parameters").is_none()
            && !modifier(node, src, "static")
            && !node
                .named_children(&mut node.walk())
                .any(|c| c.kind() == "explicit_interface_specifier");
        Some(Self {
            extension,
            parameterless_instance,
            required,
            maximum,
        })
    }

    pub fn accepts(&self, arguments: u32) -> bool {
        (self.required..=self.maximum).contains(&arguments)
    }
}

fn modifier(node: Node<'_>, src: &str, keyword: &str) -> bool {
    node.named_children(&mut node.walk())
        .any(|n| n.kind() == "modifier" && &src[n.byte_range()] == keyword)
}

fn arity(node: Node<'_>) -> u32 {
    node.named_children(&mut node.walk())
        .find(|n| matches!(n.kind(), "type_argument_list" | "type_parameter_list"))
        .map_or(0, |list| {
            // Unbound types such as typeof(Pair<,>) have no named arguments.
            1 + list
                .children(&mut list.walk())
                .filter(|c| c.kind() == ",")
                .count() as u32
        })
}

// Use the same spelling for declarations, qualified uses and using targets.
// A generic argument list contributes its arity, never its argument names.
pub(super) fn path(node: Node<'_>, src: &str) -> Option<String> {
    if node.byte_range().len() > 512 || node.has_error() {
        return None;
    }
    Some(match node.kind() {
        "identifier" => identifier(&src[node.byte_range()]).into_owned(),
        "generic_name" => format!("{}`{}", path(node.named_child(0)?, src)?, arity(node)),
        "qualified_name" => format!(
            "{}.{}",
            path(node.child_by_field_name("qualifier")?, src)?,
            path(node.child_by_field_name("name")?, src)?
        ),
        "alias_qualified_name" => format!(
            "{}{}",
            qualifier(node, src)?,
            path(node.child_by_field_name("name")?, src)?
        ),
        _ => return None,
    })
}

pub(super) fn qualifier(node: Node<'_>, src: &str) -> Option<String> {
    if let Some(alias) = node.child_by_field_name("alias") {
        // Only literal global:: means the root. @global:: names an alias.
        return Some(if &src[alias.byte_range()] == "global" {
            "::".into()
        } else {
            format!("{}::", path(alias, src)?)
        });
    }
    path(node.child_by_field_name("qualifier")?, src)
}

impl Facts {
    pub fn derived(&self) -> impl Iterator<Item = &Scope> {
        self.derived.iter().map(|byte| &self.scopes[byte])
    }

    // None for a type that names no class it derives from.
    pub fn base(&self, byte: u32) -> Option<Option<&str>> {
        self.bases.get(&byte).map(Option::as_deref)
    }

    pub fn namespaces(&self) -> impl Iterator<Item = &str> {
        self.scopes
            .values()
            .filter(|s| s.owner.is_empty())
            .map(|s| s.namespace.as_str())
    }

    pub fn estimated_bytes(&self) -> usize {
        (self.arities.capacity() + self.statics.capacity() + self.this_calls.capacity()) * 16
            + self.methods.capacity() * 24
            + self.join_gaps.capacity() * 16
            + self.pattern_paths.capacity() * 8
            + (self.bases.values().flatten())
                .map(|b| 40 + b.len())
                .sum::<usize>()
            + (self.derived.capacity()
                + self.implicit_accessors.capacity()
                + self.outside_primary.capacity())
                * 4
            + self.directives.len() * 24
            + self
                .scopes
                .values()
                .chain(self.derived())
                .map(|s| 96 + s.namespace.len() + s.owner.len())
                .sum::<usize>()
    }

    pub fn scope(&self, byte: u32) -> &Scope {
        static GLOBAL: Scope = Scope {
            namespace: String::new(),
            owner: String::new(),
            file_local: false,
        };
        self.scopes
            .range(..=byte)
            .next_back()
            .map_or(&GLOBAL, |(_, scope)| scope)
    }

    pub fn in_using(&self, byte: u32) -> bool {
        self.directives
            .range(..=byte)
            .next_back()
            .is_some_and(|(_, end)| byte < *end)
    }

    pub fn arity(&self, byte: u32) -> u32 {
        self.arities.get(&byte).copied().unwrap_or(0)
    }

    pub fn this_arguments(&self, byte: u32) -> Option<u32> {
        self.this_calls.get(&byte).copied()
    }

    pub fn is_extension(&self, byte: u32) -> bool {
        self.methods.get(&byte).is_some_and(|m| m.extension)
    }

    fn record_method(&mut self, node: Node<'_>, src: &str, block_arity: Option<u32>) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let byte = name.start_byte() as u32;
        let count = arity(node) + block_arity.unwrap_or_default();
        if count != 0 {
            self.arities.insert(byte, count);
        }
        if let Some(method) = Method::parameters(node, src, block_arity.is_some()) {
            self.methods.insert(byte, method);
        }
        // A using static brings extensions into extension lookup only.
        self.record_static(node, src, !self.is_extension(byte));
    }

    fn record_static(&mut self, node: Node<'_>, src: &str, import: bool) {
        let member = node.kind() == "enum_member_declaration";
        if !member && !modifier(node, src, "static") && !modifier(node, src, "const") {
            return;
        }
        // Assembly boundaries and protected access are unknown to the index.
        let import = import && (member || modifier(node, src, "public"));
        if let Some(name) = node.child_by_field_name("name") {
            self.statics.insert(name.start_byte() as u32, import);
        } else if let Some(fields) = node
            .named_children(&mut node.walk())
            .find(|n| n.kind() == "variable_declaration")
        {
            for field in fields.named_children(&mut fields.walk()) {
                if field.kind() == "variable_declarator"
                    && let Some(name) = field.child_by_field_name("name")
                {
                    self.statics.insert(name.start_byte() as u32, import);
                }
            }
        }
    }

    pub fn in_pattern_path(&self, byte: u32) -> bool {
        let end = self.pattern_paths.partition_point(|r| r.start <= byte);
        self.pattern_paths[..end]
            .last()
            .is_some_and(|r| r.contains(&byte))
    }

    pub fn excluded_by_join(&self, declaration: u32, usage: u32) -> bool {
        self.join_gaps
            .iter()
            .any(|(bindings, gap)| bindings.contains(&declaration) && gap.contains(&usage))
    }

    // The grammar flattens continuations into the query. Close each group
    // together at `into`, without walking the remaining clauses for every name.
    pub fn query(&mut self, query: Node<'_>, bindings: &mut HashMap<u32, Range<u32>>) {
        let mut pending = Vec::new();
        let mut start = query.start_byte() as u32;
        for clause in query.children(&mut query.walk()).filter(|c| !c.is_extra()) {
            let end = clause.end_byte() as u32;
            match clause.kind() {
                "into" => {
                    for (name, visible) in pending.drain(..) {
                        bindings.insert(name, visible..clause.start_byte() as u32);
                    }
                    start = end;
                }
                "identifier" => pending.push((clause.start_byte() as u32, end)),
                "from_clause" => {
                    if let Some(name) = clause.child_by_field_name("name") {
                        pending.push((name.start_byte() as u32, end));
                    }
                }
                "let_clause" => {
                    if let Some(name) = clause
                        .named_children(&mut clause.walk())
                        .find(|n| !n.is_extra())
                    {
                        pending.push((name.start_byte() as u32, end));
                    }
                }
                "join_clause" => {
                    let mut cursor = clause.walk();
                    let mut parts = clause.children(&mut cursor).filter(|c| !c.is_extra());
                    let Some(name) = parts.find(|c| {
                        c.kind() == "identifier" && Some(*c) != clause.child_by_field_name("type")
                    }) else {
                        continue;
                    };
                    let Some(on) = parts.find(|c| c.kind() == "on") else {
                        continue;
                    };
                    let Some(equals) = parts.find(|c| c.kind() == "equals") else {
                        continue;
                    };
                    let previous = start..clause.start_byte() as u32;
                    let right = equals.end_byte() as u32;
                    self.join_gaps.push((
                        previous.clone(),
                        name.end_byte() as u32..on.start_byte() as u32,
                    ));
                    self.join_gaps.push((previous, right..end));
                    let byte = name.start_byte() as u32;
                    if let Some(group) = parts.find(|c| c.kind() == "join_into_clause") {
                        bindings.insert(byte, right..group.start_byte() as u32);
                        if let Some(name) = group
                            .named_children(&mut group.walk())
                            .find(|n| !n.is_extra())
                        {
                            pending.push((name.start_byte() as u32, end));
                        }
                    } else {
                        pending.push((byte, right));
                    }
                }
                _ => {}
            }
        }
        for (name, visible) in pending {
            bindings.insert(name, visible..query.end_byte() as u32);
        }
    }

    pub fn record(&mut self, node: Node<'_>, src: &str, is_type: bool) -> Result<(), Limit> {
        let start = node.start_byte() as u32;
        let kind = node.kind();
        if kind == "using_directive" {
            self.directives.insert(start, node.end_byte() as u32);
        }
        if kind == "subpattern"
            && let Some(path) = node.named_child(0)
            && path.kind() == "member_access_expression"
        {
            let range = path.byte_range();
            self.pattern_paths
                .push(range.start as u32..range.end as u32);
        }
        if kind == "generic_name" {
            self.arities.insert(start, arity(node));
            return Ok(());
        }
        if kind == "invocation_expression"
            && let Some(access) = node.child_by_field_name("function")
            && access.kind() == "member_access_expression"
            && let Some(receiver) = access.child_by_field_name("expression")
            && &src[receiver.byte_range()] == "this"
            && let Some(name) = access.child_by_field_name("name")
            && let Some(args) = node.child_by_field_name("arguments")
            && !args.has_error()
        {
            let count = args
                .named_children(&mut args.walk())
                .filter(|n| n.kind() == "argument")
                .count();
            self.this_calls
                .insert(name.start_byte() as u32, count as u32);
        }
        if kind == "method_declaration" {
            if !generic_block(node, src) {
                self.record_method(node, src, None);
            }
            return Ok(());
        }
        // The grammar treats a non-generic extension as a constructor.
        // Both shapes expose the immediate members as local functions.
        // A static class cannot have an instance constructor, even if it
        // is named extension.
        if kind == "local_function_statement"
            && !modifier(node, src, "static")
            && let Some(block) = enclosing_declaration(node)
            && (generic_block(block, src)
                || block.kind() == "constructor_declaration"
                    && !modifier(block, src, "static")
                    && block
                        .child_by_field_name("name")
                        .is_some_and(|n| &src[n.byte_range()] == "extension"))
            && in_static_class(block, src)
        {
            self.record_method(node, src, Some(arity(block)));
            return Ok(());
        }
        if matches!(
            kind,
            "property_declaration"
                | "field_declaration"
                | "enum_member_declaration"
                | "event_field_declaration"
                | "event_declaration"
        ) {
            self.record_static(node, src, !kind.starts_with("event"));
            return Ok(());
        }
        if !is_type
            && !matches!(
                kind,
                "namespace_declaration" | "file_scoped_namespace_declaration"
            )
        {
            return Ok(());
        }
        let Some(name) = node.child_by_field_name("name") else {
            return Ok(());
        };
        let outer = self.scope(start).clone();
        let mut inner = outer.clone();
        let text = &src[name.byte_range()];
        if is_type {
            let count = arity(node);
            if count != 0 {
                self.arities.insert(name.start_byte() as u32, count);
            }
            // A public nested type needs no static modifier.
            if !outer.owner.is_empty() && modifier(node, src, "public") {
                self.statics.insert(name.start_byte() as u32, true);
            }
            if modifier(node, src, "file") {
                inner.file_local = true;
                self.scopes.insert(start, inner.clone());
            }
            inner.enter_type(&identifier(text), count);
            if inner.owner.len() > 512 {
                return Err(Limit::Captures);
            }
            let list = (node.named_children(&mut node.walk())).find(|n| n.kind() == "base_list");
            if let Some(list) = list {
                self.derived.push(name.end_byte() as u32);
                let mut cursor = node.walk();
                let mut parts = node.children(&mut cursor);
                if kind == "class_declaration"
                    || kind == "record_declaration" && !parts.any(|c| c.kind() == "struct")
                {
                    let first = list.named_child(0);
                    let first = first.map(|t| t.child_by_field_name("type").unwrap_or(t));
                    let base = first.and_then(|t| path(t, src));
                    self.bases.insert(name.start_byte() as u32, base);
                }
            }
            // Type parameters belong to the type too. Its own name is
            // declared in the enclosing scope.
            self.scopes.insert(name.end_byte() as u32, inner);
        } else {
            if !inner.namespace.is_empty() {
                inner.namespace.push('.');
            }
            inner
                .namespace
                .push_str(&path(name, src).ok_or(Limit::Captures)?);
            if inner.namespace.len() > 512 {
                return Err(Limit::Captures);
            }
            if kind == "file_scoped_namespace_declaration" {
                self.scopes.insert(node.end_byte() as u32, inner);
                return Ok(());
            }
            self.scopes.insert(name.end_byte() as u32, inner);
        }
        self.scopes.insert(node.end_byte() as u32, outer);
        Ok(())
    }
}

impl File {
    pub(super) fn cs_method(&self, d: &Definition) -> Option<&Method> {
        self.symbols
            .csharp
            .methods
            .get(&self.symbols.names[d.pos as usize].byte)
    }

    pub(super) fn cs_scope(&self, d: &Definition) -> &Scope {
        self.symbols
            .csharp
            .scope(self.symbols.names[d.pos as usize].byte)
    }

    pub(super) fn cs_arity(&self, d: &Definition) -> u32 {
        self.symbols
            .csharp
            .arity(self.symbols.names[d.pos as usize].byte)
    }

    /// Whether the name of its type reaches the member.
    pub(super) fn cs_static(&self, d: &Definition) -> bool {
        let byte = self.symbols.names[d.pos as usize].byte;
        d.kind == Kind::Type || self.symbols.csharp.statics.contains_key(&byte)
    }

    pub(super) fn cs_static_import(&self, d: &Definition, count: u32, role: Role) -> bool {
        let byte = self.symbols.names[d.pos as usize].byte;
        self.symbols.csharp.statics.get(&byte) == Some(&true)
            && (count == 0 || self.cs_arity(d) == count)
            && !(role == Role::Call && d.kind == Kind::Type)
    }

    pub(super) fn cs_accepts(&self, d: &Definition, count: u32) -> bool {
        d.kind != Kind::Type || self.cs_arity(d) == count
    }

    pub(super) fn cs_visible_from(&self, d: &Definition, from: &File) -> bool {
        if std::ptr::eq(self, from) {
            return true;
        }
        let scope = self.cs_scope(d);
        if scope.file_local {
            return false;
        }
        // A file type also hides the ordinary type of that name and arity
        // within the same namespace, including when reached through using.
        if d.kind != Kind::Type || d.owner.is_some() {
            return true;
        }
        let name = &self.symbols.names[d.pos as usize].name;
        !from.named(name).any(|local| {
            let here = from.cs_scope(local);
            here.file_local
                && local.owner.is_none()
                && here.namespace == scope.namespace
                && local.kind == Kind::Type
                && from.cs_arity(local) == self.cs_arity(d)
        })
    }
}
