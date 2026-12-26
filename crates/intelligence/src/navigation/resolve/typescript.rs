//! Members of TypeScript namespaces and enums named through a path: `N.x`,
//! `Color.Red`, `ns.N.x`. Anything this cannot settle keeps the older answer.
use super::*;

// Declarations examined, for the test of repeated work.
#[cfg(test)]
thread_local!(static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
pub(super) fn tally() {
    #[cfg(test)]
    WORK.with(|w| w.set(w.get() + 1));
}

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
    if n.role == Role::Type || n.kind == OccurrenceKind::TypeQualifier {
        matches!(d.kind, Kind::Type | Kind::Module)
    } else {
        true
    }
}

/// Whether `n` ends or continues a path of types and namespaces, where no
/// property or variable can stand before it.
fn type_path(n: &Occurrence) -> bool {
    n.role == Role::Type
        || matches!(
            n.kind,
            OccurrenceKind::TypeQualifier | OccurrenceKind::Alias
        )
}

impl Index {
    /// Whether an enum called `name` with members is in the index.
    pub(super) fn ts_enum(&self, f: &File, name: &str) -> bool {
        self.ts_enums.contains(name) || {
            self.unsure(f.symbols.grammar, name);
            false
        }
    }

    /// Whether `d` can be the first name of the path to `n`. In a type only a
    /// namespace or an enum can. In a value, an interface or alias cannot.
    fn qualifies(&self, f: &File, d: &Definition, n: &Occurrence) -> bool {
        if type_path(n) {
            d.kind == Kind::Module
                || d.js_value_name && self.ts_enum(f, &f.symbols.names[d.pos as usize].name)
        } else {
            binds(f, d, n) && (d.kind != Kind::Type || d.js_value_name)
        }
    }

    pub(super) fn ts_member<'a>(&'a self, f: &'a File, n: &'a Occurrence) -> Option<Answer<'a>> {
        let mut segments = n.receiver.as_deref()?.split('.');
        let root = segments.next()?;
        // The root is declared around the use, or imported. An import whose
        // chain is unsure, or that an unread file may change, may name
        // something else.
        let mut unsure = false;
        let bound = (f.named(root))
            .filter(|d| d.visible_at(n) && self.qualifies(f, d, n))
            .min_by_key(|d| d.scope.len());
        let roots = match bound {
            Some(d) => vec![(f, d)],
            None => {
                let i = (f.symbols.imports.iter())
                    .find(|i| i.alias == root && (i.global || i.visible_at(n)))?;
                let name = match &*i.name {
                    "*" => segments.next()?,
                    name => name,
                };
                let exported = self.js_imported(f, &i.module, name);
                unsure = exported.uncertain
                    || self.note(exported.unread)
                    || self.unsure_import(f.symbols.grammar, &n.name, i);
                (exported.decls.iter())
                    .filter_map(|&d| self.js_declaration(d))
                    .collect()
            }
        };
        let types = type_path(n);
        let mut hits = ts_members(&roots, &segments.collect::<Vec<_>>(), &n.name, types)?;
        // A type-only export cannot supply a property read on a merged value,
        // nor a namespace or value the type merged with it. An alias names all.
        hits.retain(|(_, d)| {
            enum_member(d)
                || n.kind == OccurrenceKind::Alias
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
}

/// The exported members called `name` that `path` leads to from the namespaces
/// and enums `roots`, or from a declaration merged with one of them. None where
/// a class or a namespace keeping the name to itself could also supply it.
/// `types` looks for a type or a name in its path, which no property can be.
///
/// A file can reopen a namespace hundreds of times. So this starts from the
/// declarations of `name` and follows the blocks around each one outwards.
fn ts_members<'a>(
    roots: &[Hit<'a>],
    path: &[&str],
    name: &str,
    types: bool,
) -> Option<Vec<Hit<'a>>> {
    let mut hits: Vec<Hit<'a>> = Vec::new();
    for (i, &(o, root)) in roots.iter().enumerate() {
        let declared = |d: &Definition| &o.symbols.names[d.pos as usize];
        let same =
            |d: &Definition| d.scope == root.scope && declared(d).name == declared(root).name;
        if roots[..i]
            .iter()
            .any(|&(f, d)| std::ptr::eq(f, o) && same(d))
        {
            continue;
        }
        // The names around the member from the inside out, each with its
        // declarations. A constant only merges with a namespace that has no
        // value, so it supplies the property itself.
        let around = path.iter().rev().copied().chain([&*declared(root).name]);
        let around = around
            .map(|name| {
                let named = &**o.symbols.definitions.get(name)?;
                let values = if types { &[][..] } else { named };
                let constants = values.iter().filter(|d| {
                    tally();
                    d.kind == Kind::Variable
                });
                Some((name, named, constants.collect::<Vec<_>>()))
            })
            .collect::<Option<Vec<_>>>()?;
        for m in o.named(name) {
            // The list is cut there, and another block changes nothing in it.
            if hits.len() > LIMIT && m.kind == Kind::Module {
                continue;
            }
            let mut open = true;
            let outermost = around
                .iter()
                .try_fold(m, |member, (name, named, constants)| {
                    let property = matches!(member.kind, Kind::Field | Kind::Method);
                    open &=
                        enum_member(member) || member.exported || declaration_file(o) && !property;
                    let d = ts_container(o, member, name, named)?;
                    open &= !(constants.iter())
                        .any(|c| c.owner == d.owner && c.scope.contains(&declared(d).byte));
                    Some(d)
                });
            if m.type_parameter
                || types && matches!(m.kind, Kind::Field | Kind::Method)
                || outermost.is_none_or(|d| d.scope != root.scope)
            {
                continue;
            }
            if !open {
                return None;
            }
            hits.push((o, m));
        }
    }
    (!hits.is_empty()).then_some(hits)
}

/// The declaration in `named`, those of `name`, whose body declares `m`
/// directly. That body is the last container to start before the scope of `m`,
/// and both end together: a block nested in it declares only locals.
fn ts_container<'a>(
    o: &File,
    m: &Definition,
    name: &str,
    named: &'a [Definition],
) -> Option<&'a Definition> {
    let entries = &o.symbols.containers;
    let after = entries.partition_point(|(r, _)| r.start <= m.scope.start);
    let (body, container) = entries[..after].last()?;
    if body.end != m.scope.end || **container != *name {
        return None;
    }
    // The first declaration of its name in there is its own.
    let byte = |d: &Definition| o.symbols.names[d.pos as usize].byte;
    let own = named.partition_point(|d| byte(d) < body.start);
    named.get(own).filter(|d| body.contains(&byte(d)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    // @types/woosmap.map reopens one namespace 256 times, and @types/winrt a
    // nested one. Going through every block for each block took over six times
    // the resolve budget. Every declaration `File::named` gives is counted.
    #[test]
    fn reopened_namespaces_do_not_repeat_lookup_work() {
        let work = |head: &str, tail: &str, blocks: usize| {
            let text: String = (0..blocks)
                .map(|k| {
                    format!("{head} {{ interface T{k} {{ a: a.b.T{k}; b: typeof a.b }} }}{tail}\n")
                })
                .collect();
            let mut index = Index::default();
            let deadline = Instant::now() + Duration::from_secs(5);
            let symbols = Grammar::Typescript.symbols(&text, deadline).unwrap();
            index.insert("index.d.ts".into(), Arc::new(symbols), false);
            WORK.with(|w| w.set(0));
            let jumps = (index.links("index.d.ts"))
                .filter(|l| matches!(&l.answer, Answer::Jump { target, .. } if target.span.line == l.span.line))
                .count();
            assert!(jumps >= blocks, "{jumps} jumps");
            WORK.with(|w| w.get()) / blocks
        };
        for (head, tail) in [
            ("declare namespace a.b", ""),
            ("declare namespace a { namespace b", " }"),
        ] {
            // The work for one block may grow with the blocks, not their square.
            let [few, many] = [64, 256].map(|blocks| work(head, tail, blocks));
            assert!(many <= few * 5, "{head}: {few} then {many} for each block");
        }
    }

    // SymPy's tests use a few imported names thousands of times, and those of
    // Kubernetes one member name with many receiver types and in many literals.
    // Going through the declarations of a name for each use took many times the
    // resolve budget.
    #[test]
    fn uses_of_a_name_share_the_work_in_a_response() {
        let work = |[head, one, other]: [&str; 3], end: &str, uses: usize| {
            let mut index = Index::default();
            let mut add = |path: String, text: &str| {
                let deadline = Instant::now() + Duration::from_secs(5);
                let symbols = Grammar::indexed(&path, "").unwrap().symbols(text, deadline);
                index.insert(path, Arc::new(symbols.unwrap()), false);
            };
            let uses: String = (0..uses)
                .map(|k| one.replace('#', &k.to_string()))
                .collect();
            add(format!("use.{end}"), &format!("{head}{uses}"));
            for k in 0..100 {
                add(format!("m{k}/a.{end}"), other);
            }
            WORK.with(|w| w.set(0));
            assert!(index.links(&format!("use.{end}")).count() > 0);
            WORK.with(|w| w.get())
        };
        for (shape, end) in [
            (
                ["from m1.a import same\n", "same()\n", "def same(): pass\n"],
                "py",
            ),
            (
                [
                    "package p\n",
                    "func f#(a# T#) { a#.Same() }\n",
                    "package x\ntype T struct{}\nfunc (T) Same() {}\n",
                ],
                "go",
            ),
            (
                [
                    "",
                    "class U# { void F#(T# a#) { a#.Same(); } }\n",
                    "class T { void Same() {} }\n",
                ],
                "cs",
            ),
            (
                [
                    "package p\nimport \"example.com/x\"\n",
                    "var v# = x.T{Same: 1}\n",
                    "package x\ntype U struct{ Same int }\n",
                ],
                "go",
            ),
        ] {
            let [few, many] = [10, 40].map(|uses| work(shape, end, uses));
            assert!(few >= 100 && many < few * 2, "{shape:?}: {few} then {many}");
        }
    }

    // A list is cut at its limit, but what the blocks are merged with counts.
    #[test]
    fn a_function_after_many_blocks_is_still_the_answer() {
        let mut text = "declare namespace a.b { type T = 1 }\n".repeat(LIMIT + 5);
        text += "declare namespace a { function b(): void }\ndeclare let x: typeof a.b;";
        let mut index = Index::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        let symbols = Grammar::Typescript.symbols(&text, deadline).unwrap();
        index.insert("index.d.ts".into(), Arc::new(symbols), false);
        let last = LIMIT as u32 + 7;
        let answer = index.lookup("index.d.ts", last, 25);
        assert!(
            matches!(&answer, Answer::Jump { target, .. } if target.span.line == last - 1),
            "{answer:?}"
        );
    }
}
