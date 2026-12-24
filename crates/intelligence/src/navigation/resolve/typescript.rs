//! Members of TypeScript namespaces and enums named through a path: `N.x`,
//! `Color.Red`, `ns.N.x`. Anything this cannot settle keeps the older answer.
use super::*;

/// A member of a TypeScript enum.
pub(in crate::navigation) fn enum_member(d: &Definition) -> bool {
    d.js_member && d.kind == Kind::Constant
}

/// An exported member of a TypeScript namespace: block scoped, yet named
/// from outside its block as `N.x`.
pub(super) fn namespace_export(f: &File, d: &Definition) -> bool {
    (d.exported || declaration_file(f))
        && family(f.symbols.grammar) == Grammar::Typescript
        && (f.symbols.containers.iter())
            .any(|(r, s)| d.owner.as_ref() == Some(s) && r.end == d.scope.end)
}

/// A namespace in a `.d.ts` file exports what it declares, with or without
/// `declare`. Only the path says so, and files with equal text share symbols.
fn declaration_file(f: &File) -> bool {
    [".d.ts", ".d.mts", ".d.cts"]
        .iter()
        .any(|end| f.path.ends_with(end))
}

/// Whether declaring `d` makes its name known where `n` stands. An enum
/// member is named only through its enum, and a namespace is not always
/// what a type or a call can name.
pub(super) fn declares(n: &Occurrence, d: &Definition) -> bool {
    !(enum_member(d) && n.receiver.is_none())
        && (d.kind != Kind::Module || accepts(Grammar::Typescript, n.role, d.kind))
}

// A type parameter has no value, even in a `typeof` query. Conversely
// a parameter or variable cannot hide the type side of an enum.
pub(super) fn binds(f: &File, d: &Definition, n: &Occurrence) -> bool {
    if n.kind == OccurrenceKind::Unbound && (d.type_parameter || d.kind == Kind::Module) {
        return false;
    }
    if d.type_parameter {
        // A misread file can turn a type into a value. The parameter then
        // competes with a value of its name, see `lexical`.
        let misread = f.symbols.parse_error && n.kind != OccurrenceKind::TypeQualifier;
        return n.receiver.is_none() && (n.role == Role::Type || misread);
    }
    // A misread `i < a.length >> 1` makes a value look like a qualifier.
    let qualifier = n.kind == OccurrenceKind::TypeQualifier && !f.symbols.parse_error;
    if n.role == Role::Type || qualifier {
        matches!(d.kind, Kind::Type | Kind::Module)
    } else {
        true
    }
}

impl Index {
    /// Whether `d` can be the first name of the path to `n`. In a type only a
    /// namespace or an enum can. In a value, an interface or alias cannot.
    fn qualifies(&self, f: &File, d: &Definition, n: &Occurrence) -> bool {
        let name = &f.symbols.names[d.pos as usize].name;
        if n.role == Role::Type || n.kind == OccurrenceKind::TypeQualifier {
            d.kind == Kind::Module || d.js_value_name && self.ts_enums.contains(name)
        } else {
            binds(f, d, n) && (d.kind != Kind::Type || d.js_value_name)
        }
    }

    pub(super) fn ts_member<'a>(&'a self, f: &'a File, n: &'a Occurrence) -> Option<Answer<'a>> {
        let mut segments = n.receiver.as_deref()?.split('.');
        let root = segments.next()?;
        // The root is declared around the use, or imported. An import whose
        // chain is unsure, or that an incomplete index may not have followed,
        // may name something else.
        let mut unsure = false;
        let bound = (f.named(root))
            .filter(|d| d.visible_at(n) && self.qualifies(f, d, n))
            .min_by_key(|d| d.scope.len());
        let mut decls = match bound {
            Some(d) => vec![(f, d)],
            None => {
                let i = (f.symbols.imports.iter())
                    .find(|i| i.alias == root && (i.global || i.visible_at(n)))?;
                let name = match &*i.name {
                    "*" => segments.next()?,
                    name => name,
                };
                let exported = self.js_imported(f, &i.module, name);
                unsure = exported.uncertain || self.incomplete;
                (exported.decls.iter())
                    .filter_map(|&d| self.js_declaration(d))
                    .collect()
            }
        };
        for segment in segments {
            decls = self.ts_members(&decls, segment)?;
        }
        let mut hits = self.ts_members(&decls, &n.name)?;
        // A type-only export cannot supply a property read on a merged value,
        // nor a namespace or value the type merged with it.
        hits.retain(|(_, d)| {
            enum_member(d)
                || if n.role == Role::Type {
                    d.kind == Kind::Type
                } else {
                    d.kind != Kind::Type || d.js_value_name
                }
        });
        if hits.is_empty() {
            return None;
        }
        // A file the parser misread may hold another member of that name.
        unsure |= hits.iter().any(|(o, _)| o.symbols.parse_error);
        let badge = if unsure {
            Badge::BestMatches
        } else {
            Badge::Resolved
        };
        Some(answer(hits, badge))
    }

    /// The exported namespace members and enum members called `name` of
    /// the namespaces and enums `decls` declare, with every declaration
    /// merged with them. None where a class or a namespace keeping the name
    /// to itself could also supply it.
    fn ts_members<'a>(&'a self, decls: &[Hit<'a>], name: &str) -> Option<Vec<Hit<'a>>> {
        let mut hits: Vec<Hit<'a>> = Vec::new();
        for &(o, d) in decls {
            let names = &o.symbols.names;
            let container = &*names[d.pos as usize].name;
            // Declarations of the same name in the same scope merge. Each
            // body contains its declaration name and starts in its scope.
            // A shadowing local must not borrow an outer or earlier body.
            let entries = &o.symbols.containers;
            let bodies = (o.named(container))
                .filter(|m| m.scope == d.scope)
                .filter_map(|m| {
                    let b = names[m.pos as usize].byte;
                    (entries[..entries.partition_point(|(r, _)| r.start <= b)]
                        .iter()
                        .rev())
                    .find(|(_, s)| **s == *container)
                    .filter(|(r, _)| d.scope.start <= r.start && r.contains(&b))
                })
                .map(|(r, _)| r.end)
                .collect::<Vec<_>>();
            for m in o.named(name) {
                // A body declares its members; a block nested in it declares
                // only locals.
                if m.type_parameter || !bodies.contains(&m.scope.end) {
                    continue;
                }
                // A class's member, or one the namespace keeps to itself.
                let property = matches!(m.kind, Kind::Field | Kind::Method);
                if !(enum_member(m) || m.exported || declaration_file(o) && !property) {
                    return None;
                }
                if !hits
                    .iter()
                    .any(|&(h, e)| std::ptr::eq(h, o) && std::ptr::eq(e, m))
                {
                    hits.push((o, m));
                }
            }
        }
        (!hits.is_empty()).then_some(hits)
    }
}
