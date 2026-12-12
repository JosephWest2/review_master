mod builtins;
mod modules;
use super::*;
use builtins::builtin;
use std::cmp::Reverse;

const LIMIT: usize = 64;
type Hit<'a> = (&'a File, &'a Definition);

pub(super) fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}
pub(super) fn family(g: Grammar) -> Grammar {
    use Grammar::*;
    match g {
        Jsx | Javascript | Tsx => Typescript,
        Cpp => C,
        _ => g,
    }
}
fn compatible(a: &File, b: &File) -> bool {
    family(a.symbols.grammar) == family(b.symbols.grammar)
}
fn package(a: &File, b: &File) -> bool {
    use Grammar::*;
    let namespace = &a.symbols.package;
    namespace != "?"
        && namespace == &b.symbols.package
        && match a.symbols.grammar {
            Go => !namespace.is_empty() && directory(&a.path) == directory(&b.path),
            Java | Php => !namespace.is_empty() || directory(&a.path) == directory(&b.path),
            _ => false,
        }
}

impl File {
    fn location<'a>(&'a self, d: &'a Definition) -> Location<'a> {
        Location {
            path: &self.path,
            span: self.symbols.names[d.pos as usize].span,
            kind: Some(d.kind),
            signature: Some(&d.signature),
            container: d.owner.as_deref(),
            changed: self.changed,
        }
    }
    pub(super) fn named<'a>(
        &'a self,
        name: &str,
    ) -> impl Iterator<Item = &'a Definition> + use<'a> {
        self.symbols.definitions.get(name).into_iter().flatten()
    }
    fn owner(&self, n: &Occurrence) -> Option<&str> {
        self.symbols
            .containers
            .iter()
            .rev()
            .find(|(r, _)| r.contains(&n.byte))
            .map(|(_, s)| s.as_ref())
    }
}

fn answer(hits: Vec<Hit<'_>>, badge: Badge) -> Answer<'_> {
    if let [(f, d)] = hits.as_slice()
        && badge != Badge::BestMatches
    {
        return Answer::Jump {
            badge,
            target: f.location(d),
        };
    }
    let truncated = hits.len() > LIMIT;
    let targets = hits
        .into_iter()
        .take(LIMIT)
        .map(|(f, d)| f.location(d))
        .collect();
    Answer::Matches {
        badge,
        targets,
        truncated,
    }
}
fn accepts(role: Role, kind: Kind) -> bool {
    use Kind::*;
    match role {
        Role::Type => matches!(kind, Type | Module),
        Role::Qualifier => matches!(kind, Type | Parameter | Variable | Field | Constant),
        Role::Call => matches!(
            kind,
            Method | Function | Declaration | Type | Macro | Variable | Field | Parameter
        ),
        Role::Label => kind == Label,
        Role::Macro => kind == Macro,
        Role::Read => kind != Label,
    }
}

impl Index {
    fn candidates<'a>(&'a self, file: &'a File, name: &'a str) -> impl Iterator<Item = Hit<'a>> {
        self.definitions
            .get(&family(file.symbols.grammar))
            .and_then(|by_name| by_name.get(name))
            .into_iter()
            .flatten()
            .map(|&id| &self.files[id])
            .flat_map(move |f| f.named(name).filter(|d| !d.local).map(move |d| (f, d)))
            .filter(move |(other, d)| {
                file.symbols.grammar != Grammar::CSharp || other.cs_visible_from(d, file)
            })
    }

    pub(super) fn resolve<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        expand: bool,
    ) -> Answer<'a> {
        use Grammar::*;
        let g = f.symbols.grammar;
        let name = &*n.name;
        let known = self
            .definitions
            .get(&family(g))
            .is_some_and(|map| map.contains_key(name));
        let mut hint = None;
        if let Some(receiver) = n.receiver.as_deref() {
            if matches!(
                (g, receiver),
                (Rust, "self" | "Self")
                    | (Python, "self")
                    | (Php, "$this" | "self")
                    | (
                        Java | CSharp | Cpp | Typescript | Tsx | Javascript | Jsx,
                        "this"
                    )
            ) && let Some(owner) = f.owner(n)
            {
                if g == CSharp {
                    if let Some(answer) = self.csharp_definitions(f, n) {
                        return answer;
                    }
                    return self.ranked(f, n, known, expand, Some(owner));
                }
                let hits = f
                    .named(name)
                    .filter(|d| {
                        !d.local && d.owner.as_deref() == Some(owner) && accepts(n.role, d.kind)
                    })
                    .map(|d| (f, d))
                    .collect::<Vec<_>>();
                if !hits.is_empty() {
                    return answer(hits, Badge::Scoped);
                }
                hint = Some(owner)
            } else {
                let receiver = receiver.trim_start_matches('$');
                let bound = f
                    .named(receiver)
                    .filter(|d| d.visible_at(n))
                    .min_by_key(|d| d.scope.len());
                hint = bound.and_then(|d| d.hint.as_deref());
                if (bound.is_none()
                    || family(g) == Typescript
                        && bound.is_some_and(|d| {
                            d.kind == Kind::Variable
                                && f.symbols.imports.iter().any(|i| {
                                    i.alias == receiver
                                        && i.name.is_empty()
                                        && i.line == f.symbols.names[d.pos as usize].span.line
                                })
                        }))
                    && !receiver.is_empty()
                {
                    if let Some(result) = self.imported(f, n, Some(receiver)) {
                        return result;
                    }
                    if receiver.starts_with(char::is_uppercase) {
                        hint = Some(receiver)
                    }
                }
            }
        } else {
            if let Some(result) = self.lexical(f, n, known) {
                return result;
            }
        }
        self.ranked(f, n, known, expand, hint)
    }

    fn lexical<'a>(&'a self, f: &'a File, n: &'a Occurrence, known: bool) -> Option<Answer<'a>> {
        use Grammar::*;
        let g = f.symbols.grammar;
        let name = &*n.name;
        let mut scoped = Vec::new();
        let mut depth = usize::MAX;
        for d in f.named(name) {
            if g == CSharp && !d.local {
                continue;
            }
            if !d.scope.contains(&n.byte)
                || (d.hidden_at(n) && f.symbols.names[d.pos as usize].byte != n.byte)
                || !accepts(n.role, d.kind)
            {
                continue;
            }
            if !d.local
                && d.owner.is_some()
                && (d.owner.as_deref() != f.owner(n)
                    || matches!(
                        g,
                        Rust | Go | Python | Php | Typescript | Tsx | Javascript | Jsx
                    ))
            {
                continue;
            }
            if d.scope.len() < depth {
                scoped.clear();
                depth = d.scope.len()
            }
            if d.scope.len() == depth {
                if (d.hidden.end..d.loop_body_end).contains(&n.byte) {
                    scoped.clear();
                }
                scoped.push((f, d))
            }
        }
        // Sequential Rust lets and Python comprehension clauses shadow earlier
        // ones. Bindings from the same pattern (e.g. Ok(x) | Err(x)) tie.
        if matches!(g, Rust | Python)
            && scoped.len() > 1
            && scoped.iter().all(|(_, d)| {
                d.kind == Kind::Variable && d.local && (g == Rust || d.hidden.start != 0)
            })
        {
            let latest = scoped.last()?.1.hidden.end;
            scoped.retain(|(_, d)| d.hidden.end == latest);
        }
        if g == CSharp && scoped.is_empty() {
            return self
                .csharp_definitions(f, n)
                .or_else(|| self.imported(f, n, None));
        }
        let shared = matches!(g, Go | Java | Php);
        if family(g) == Typescript
            && scoped.len() == 1
            && scoped[0].1.kind == Kind::Variable
            && f.symbols.imports.iter().any(|i| {
                i.alias == name
                    && i.line == f.symbols.names[scoped[0].1.pos as usize].span.line
                    && !i.module.starts_with('.')
            })
        {
            if let Some(result) = self.imported(f, n, None) {
                return Some(result);
            }
            scoped.clear();
        }
        // A block use or Python import binds the alias in that scope, even
        // when resolution fails. Only the innermost imports can compete.
        if matches!(g, Rust | Python) {
            let local = f.symbols.imports.iter().filter(|i| {
                i.visible_at(n)
                    && i.alias == name
                    && match g {
                        Rust => i.local,
                        _ => i.byte <= n.byte || n.python_scope > i.scope.start,
                    }
            });
            if let Some(inner) = local.clone().min_by_key(|i| i.scope.len())
                && (inner.scope.len() < depth
                    || g == Python && inner.scope.len() == depth && !n.definition)
            {
                // Python can assign or import the same local on different
                // paths. Rust lets hide an item in the same block.
                let local = local.filter(|i| i.scope == inner.scope);
                if inner.scope.len() < depth
                    && (inner.class_suite_end.is_none()
                        || !local.clone().any(|i| i.conditional_at(n)))
                {
                    scoped.clear();
                }
                if inner.class_suite_end.is_some() {
                    // Class attributes normally stay out of lexical lookup.
                    // A competing assignment here can rebind the import.
                    scoped.extend(
                        f.named(name)
                            .filter(|d| {
                                d.scope == inner.scope
                                    && f.symbols.names[d.pos as usize].byte < n.byte
                            })
                            .map(|d| (f, d)),
                    );
                }
                return self.resolve_imports(f, n, None, local.map(|i| (f, i)), scoped);
            }
        }
        if !scoped.is_empty()
            && (!shared
                || scoped
                    .iter()
                    .any(|(_, d)| d.local || n.role == Role::Qualifier && d.kind == Kind::Field))
        {
            return Some(answer(scoped, Badge::Scoped));
        }
        // A single-type import binds the simple name even if its target is
        // missing. Neither a sibling nor a wildcard can fill in for it.
        if matches!(g, Java | Php)
            && matches!(n.role, Role::Type | Role::Qualifier)
            && scoped.is_empty()
        {
            let mut explicit = f
                .symbols
                .imports
                .iter()
                .filter(|i| {
                    i.scope.contains(&n.byte)
                        && (i.alias == name || g == Php && i.alias.eq_ignore_ascii_case(name))
                })
                .map(|i| (f, i))
                .peekable();
            if explicit.peek().is_some() {
                return self.resolve_imports(f, n, None, explicit, scoped);
            }
        }
        if shared && known {
            for (other, d) in self.candidates(f, name) {
                if !std::ptr::eq(other, f)
                    && package(f, other)
                    && accepts(n.role, d.kind)
                    && d.owner.is_none()
                {
                    scoped.push((other, d));
                    if scoped.len() > LIMIT {
                        break;
                    }
                }
            }
            if !scoped.is_empty() {
                let badge = if scoped.iter().all(|(file, _)| std::ptr::eq(*file, f)) {
                    Badge::Scoped
                } else {
                    Badge::Resolved
                };
                return Some(answer(
                    scoped,
                    if self.incomplete {
                        Badge::BestMatches
                    } else {
                        badge
                    },
                ));
            }
        }
        self.imported(f, n, None)
    }

    // A partial type can span files and separate blocks of the same namespace.
    // Apply the same owner check to this.M and bare M after local lookup.
    fn csharp_definitions<'a>(&'a self, f: &'a File, n: &'a Occurrence) -> Option<Answer<'a>> {
        let here = f.symbols.csharp.scope(n.byte);
        let count = f.symbols.csharp.arity(n.byte);
        let mut hits = Vec::new();
        for (other, d) in self.candidates(f, &n.name) {
            if !accepts(n.role, d.kind) || !other.cs_accepts(d, count) {
                continue;
            }
            let scope = other.cs_scope(d);
            if here.namespace != scope.namespace {
                continue;
            }
            if d.owner.is_some() {
                if here.owner != scope.owner || here.file_local != scope.file_local {
                    continue;
                }
            } else if n.receiver.is_some() {
                continue;
            }
            hits.push((other, d));
            if hits.len() > LIMIT {
                break;
            }
        }
        if hits.is_empty() {
            return None;
        }
        hits.sort_by_key(|(other, _)| !std::ptr::eq(*other, f));
        let badge = if self.incomplete {
            Badge::BestMatches
        } else if std::ptr::eq(hits.last()?.0, f) {
            Badge::Scoped
        } else {
            Badge::Resolved
        };
        Some(answer(hits, badge))
    }

    fn ranked<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        known: bool,
        expand: bool,
        hint: Option<&str>,
    ) -> Answer<'a> {
        let g = f.symbols.grammar;
        let name = &*n.name;
        if !known {
            return if builtin(g, n) {
                Answer::Outside {
                    path: None,
                    line: None,
                    statement: "Language built-in",
                }
            } else {
                Answer::None
            };
        }
        if !expand {
            return Answer::NameOnly;
        }
        let mut hits = self
            .candidates(f, name)
            .filter(|(other, d)| {
                accepts(n.role, d.kind)
                    && (g != Grammar::CSharp || other.cs_accepts(d, f.symbols.csharp.arity(n.byte)))
            })
            .collect::<Vec<_>>();
        if hits.is_empty() {
            return Answer::None;
        }
        hits.sort_by_cached_key(|(other, d)| {
            let same_dir = directory(&other.path) == directory(&f.path);
            let common = other
                .path
                .split('/')
                .zip(f.path.split('/'))
                .take_while(|(a, b)| a == b)
                .count();
            (
                Reverse(hint.is_some() && d.owner.as_deref() == hint),
                Reverse(
                    n.receiver.is_some()
                        && !n.qualified
                        && matches!(d.kind, Kind::Method | Kind::Field),
                ),
                Reverse(n.qualified && d.kind == Kind::Function),
                Reverse(matches!(
                    (n.role, d.kind),
                    (Role::Call, Kind::Function | Kind::Method) | (Role::Type, Kind::Type)
                )),
                Reverse(other.path == f.path),
                Reverse(same_dir),
                Reverse(if g == Grammar::CSharp {
                    f.symbols.csharp.scope(n.byte).namespace == other.cs_scope(d).namespace
                } else {
                    package(f, other)
                }),
                Reverse(common),
                Reverse(other.changed),
                &other.path,
                d.pos,
            )
        });
        answer(hits, Badge::BestMatches)
    }

    pub fn references(&self, path: &str, line: u32, column: u32, offset: usize) -> Answer<'_> {
        let Some((file, at)) = self.at(path, line, column) else {
            return Answer::None;
        };
        // A local binding can only be used in its own lexical region.
        // Keep unknown receivers syntactic rather than treating them as locals.
        let target = match self.resolve(file, at, false) {
            Answer::Jump { target, .. } => Some(target),
            _ => None,
        };
        let local = target.as_ref().and_then(|t| {
            file.named(&at.name).find(|d| {
                d.local
                    && t.path == file.path
                    && file.symbols.names[d.pos as usize].span.line == t.span.line
                    && file.symbols.names[d.pos as usize].span.columns == t.span.columns
            })
        });
        let mut targets = Vec::new();
        let mut skip = offset;
        for changed in [true, false] {
            for &(id, pos) in self.references.get(&at.name).into_iter().flatten() {
                let f = &self.files[id as usize];
                if f.changed != changed || !compatible(file, f) {
                    continue;
                }
                let site = &f.symbols.names[pos as usize];
                if target
                    .as_ref()
                    .and_then(|t| t.kind)
                    .is_some_and(|kind| !accepts(site.role, kind))
                {
                    continue;
                }
                if let Some(d) = local
                    && (f.path != file.path || site.receiver.is_some() || !d.visible_at(site))
                {
                    continue;
                }
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                if targets.len() == LIMIT {
                    return Answer::Matches {
                        badge: Badge::Syntactic,
                        targets,
                        truncated: true,
                    };
                }
                targets.push(Location {
                    path: &f.path,
                    span: f.symbols.names[pos as usize].span,
                    kind: None,
                    signature: None,
                    container: None,
                    changed,
                });
            }
        }
        Answer::Matches {
            badge: Badge::Syntactic,
            targets,
            truncated: false,
        }
    }
}
