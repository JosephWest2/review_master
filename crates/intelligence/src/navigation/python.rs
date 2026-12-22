//! Python distinguishes a class-local name from a value currently in the class
//! dictionary. The former determines whether lookup can capture a function local.
use super::*;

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
