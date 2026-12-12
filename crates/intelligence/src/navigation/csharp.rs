//! C# namespaces and partial types can each occupy several disjoint regions.
//! Record transitions at declaration boundaries so lookup only needs a byte offset.
use super::*;
use crate::{Limit, tree_sitter::Node};
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Scope {
    pub namespace: String,
    // Include enclosing types and their arities. Panel and Panel<T> are distinct.
    pub owner: String,
    pub file_local: bool,
}

#[derive(Default)]
pub(super) struct Facts {
    scopes: BTreeMap<u32, Scope>,
    arities: HashMap<u32, u32>,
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

impl Facts {
    pub fn estimated_bytes(&self) -> usize {
        self.arities.capacity() * 16
            + self
                .scopes
                .values()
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

    pub fn arity(&self, byte: u32) -> u32 {
        self.arities.get(&byte).copied().unwrap_or(0)
    }

    pub fn record(&mut self, node: Node<'_>, src: &str, is_type: bool) -> Result<(), Limit> {
        let start = node.start_byte() as u32;
        let kind = node.kind();
        if kind == "generic_name" {
            self.arities.insert(start, arity(node));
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
            if node
                .named_children(&mut node.walk())
                .any(|n| n.kind() == "modifier" && &src[n.byte_range()] == "file")
            {
                inner.file_local = true;
                self.scopes.insert(start, inner.clone());
            }
            inner.owner.push_str(&format!(".{text}`{count}"));
            if inner.owner.len() > 512 {
                return Err(Limit::Captures);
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
                .extend(text.chars().filter(|c| !c.is_whitespace()));
            if inner.namespace.len() > 512 {
                return Err(Limit::Captures);
            }
            if kind == "file_scoped_namespace_declaration" {
                self.scopes.insert(node.end_byte() as u32, inner);
                return Ok(());
            }
            self.scopes.insert(start, inner);
        }
        self.scopes.insert(node.end_byte() as u32, outer);
        Ok(())
    }
}

// An alias has no type arguments at its use site. Read them from its target.
pub(super) fn alias<'a>(node: Node<'_>, src: &'a str) -> Option<(&'a str, &'a str, u32)> {
    let target = node
        .named_children(&mut node.walk())
        .filter(|n| !n.is_extra())
        .last()?;
    let name = target.child_by_field_name("name").unwrap_or(target);
    let module = target
        .child_by_field_name("qualifier")
        .map_or("", |q| &src[q.byte_range()]);
    let id = if name.kind() == "generic_name" {
        name.named_child(0)?
    } else {
        name
    };
    Some((
        module.trim_start_matches("global::"),
        &src[id.byte_range()],
        arity(name),
    ))
}

impl File {
    pub(super) fn cs_scope(&self, d: &Definition) -> &Scope {
        self.symbols
            .csharp
            .scope(self.symbols.names[d.pos as usize].byte)
    }

    fn cs_arity(&self, d: &Definition) -> u32 {
        self.symbols
            .csharp
            .arity(self.symbols.names[d.pos as usize].byte)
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
