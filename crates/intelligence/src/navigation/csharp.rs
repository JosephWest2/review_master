//! C# namespaces and partial types can each occupy several disjoint regions.
//! Record transitions at declaration boundaries so lookup only needs a byte offset.
use super::*;
use crate::{Limit, tree_sitter::Node};
use std::collections::BTreeMap;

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
    derived: Vec<u32>,
    // Name offsets of members eligible for using static.
    static_imports: HashSet<u32>,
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
        "identifier" => src[node.byte_range()].to_owned(),
        "generic_name" => format!("{}`{}", path(node.named_child(0)?, src)?, arity(node)),
        "qualified_name" => format!(
            "{}.{}",
            path(node.child_by_field_name("qualifier")?, src)?,
            path(node.child_by_field_name("name")?, src)?
        ),
        "alias_qualified_name" => format!(
            "{}::{}",
            path(node.child_by_field_name("alias")?, src)?,
            path(node.child_by_field_name("name")?, src)?
        ),
        _ => return None,
    })
}

impl Facts {
    pub fn derived(&self) -> impl Iterator<Item = &Scope> {
        self.derived.iter().map(|byte| &self.scopes[byte])
    }

    pub fn namespaces(&self) -> impl Iterator<Item = &str> {
        self.scopes
            .values()
            .filter(|s| s.owner.is_empty())
            .map(|s| s.namespace.as_str())
    }

    pub fn estimated_bytes(&self) -> usize {
        (self.arities.capacity() + self.static_imports.capacity()) * 16
            + self.derived.capacity() * 4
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

    fn record_static(&mut self, node: Node<'_>, src: &str) {
        // Assembly boundaries and protected access are unknown to the index.
        if node.kind() != "enum_member_declaration"
            && !(modifier(node, src, "public")
                && (modifier(node, src, "static") || modifier(node, src, "const")))
        {
            return;
        }
        // A using static brings extension methods into extension lookup only.
        if let Some(parameters) = node.child_by_field_name("parameters")
            && let Some(first) = parameters
                .named_children(&mut parameters.walk())
                .find(|n| n.kind() == "parameter")
            && modifier(first, src, "this")
        {
            return;
        }
        if let Some(name) = node.child_by_field_name("name") {
            self.static_imports.insert(name.start_byte() as u32);
        } else if let Some(fields) = node
            .named_children(&mut node.walk())
            .find(|n| n.kind() == "variable_declaration")
        {
            for field in fields.named_children(&mut fields.walk()) {
                if field.kind() == "variable_declarator"
                    && let Some(name) = field.child_by_field_name("name")
                {
                    self.static_imports.insert(name.start_byte() as u32);
                }
            }
        }
    }

    pub fn record(&mut self, node: Node<'_>, src: &str, is_type: bool) -> Result<(), Limit> {
        let start = node.start_byte() as u32;
        let kind = node.kind();
        if kind == "using_directive" {
            self.directives.insert(start, node.end_byte() as u32);
        }
        if kind == "generic_name" {
            self.arities.insert(start, arity(node));
            return Ok(());
        }
        if kind == "method_declaration"
            && let Some(name) = node.child_by_field_name("name")
        {
            let count = arity(node);
            if count != 0 {
                self.arities.insert(name.start_byte() as u32, count);
            }
        }
        if matches!(
            kind,
            "method_declaration"
                | "property_declaration"
                | "field_declaration"
                | "enum_member_declaration"
        ) {
            self.record_static(node, src);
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
                self.static_imports.insert(name.start_byte() as u32);
            }
            if modifier(node, src, "file") {
                inner.file_local = true;
                self.scopes.insert(start, inner.clone());
            }
            inner.enter_type(text, count);
            if inner.owner.len() > 512 {
                return Err(Limit::Captures);
            }
            if node
                .named_children(&mut node.walk())
                .any(|n| n.kind() == "base_list")
            {
                self.derived.push(name.end_byte() as u32);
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

    pub(super) fn cs_static_import(&self, d: &Definition, count: u32, role: Role) -> bool {
        let byte = self.symbols.names[d.pos as usize].byte;
        self.symbols.csharp.static_imports.contains(&byte)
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
