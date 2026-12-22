//! C# name lookup walks enclosing types, then namespace segments. A using
//! belongs to one namespace body, even when another body has the same name.
use super::*;
use crate::navigation::csharp::Scope;
use std::hash::Hash;
use std::sync::PoisonError;

#[derive(Clone, Copy)]
struct Site<'a> {
    file: &'a File,
    byte: u32,
    in_using: bool,
    definition: bool,
}

impl<'a> Site<'a> {
    fn imports(
        self,
        index: &'a Index,
        namespace: &str,
    ) -> impl Iterator<Item = (&'a File, &'a Import)> + Clone {
        let facts = &self.file.symbols.csharp;
        let globals = index.globals.get(namespace).into_iter().flatten();
        self.file
            .symbols
            .imports
            .iter()
            .filter(move |i| i.scope.contains(&self.byte))
            .filter(move |i| facts.scope(i.byte).namespace == namespace)
            .map(move |i| (self.file, i))
            .chain(globals.filter_map(move |&(id, j)| {
                let other = &index.files[id];
                (!std::ptr::eq(self.file, other)).then(|| (other, &other.symbols.imports[j]))
            }))
    }

    fn scope(self) -> &'a Scope {
        self.file.symbols.csharp.scope(self.byte)
    }
}

// Directives and declarations examined, for the test of repeated work.
#[cfg(test)]
thread_local!(static WORK: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) });
fn tally(_kind: usize) {
    #[cfg(test)]
    WORK.with(|w| {
        let mut work = w.get();
        work[_kind] += 1;
        w.set(work);
    });
}

// A result of a lookup step that depends only on its key, with the work it
// took and whether it raised doubt, so that replaying it changes no answer.
struct Kept<T> {
    value: T,
    work: usize,
    uncertain: bool,
}

#[derive(PartialEq, Eq, Hash)]
struct ImportedKey {
    file: usize,
    namespace: String,
    // The file's own directives in scope at the site.
    own: Vec<usize>,
    name: Box<str>,
    count: u32,
    role: Role,
}

// Hits through directives, as files and places in their lists for the name.
type Places = Option<Vec<(usize, usize)>>;

// Kept for an unchanged index.
#[derive(Default)]
pub(crate) struct CsCache {
    targets: HashMap<usize, Kept<Option<Scope>>>,
    imported: HashMap<ImportedKey, Kept<Places>>,
}

enum Binding<'a> {
    Namespace(String),
    Definitions(Vec<Hit<'a>>),
    Outside(&'a File, &'a Import),
}

impl Binding<'_> {
    // Partial declarations may denote the same container. Distinct imports
    // cannot be disambiguated by trying the next component on each of them.
    fn container(self) -> Option<Scope> {
        match self {
            Self::Namespace(namespace) => Some(Scope {
                namespace,
                ..Scope::default()
            }),
            Self::Definitions(hits) => {
                let (file, def) = *hits.first()?;
                let mut scope = file.cs_scope(def).clone();
                if !hits
                    .iter()
                    .all(|(f, d)| d.kind == Kind::Type && f.cs_scope(d) == &scope)
                {
                    return None;
                }
                let name = &file.symbols.names[def.pos as usize].name;
                scope.enter_type(name, file.cs_arity(def));
                Some(scope)
            }
            Self::Outside(..) => None,
        }
    }
}

fn component(s: &str) -> (&str, u32) {
    s.split_once('`').map_or((s, 0), |(name, count)| {
        (name, count.parse().unwrap_or_default())
    })
}

impl Index {
    pub(super) fn csharp_definitions<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
    ) -> Option<Answer<'a>> {
        let site = Site {
            file: f,
            byte: n.byte,
            in_using: f.symbols.csharp.in_using(n.byte),
            definition: n.kind == OccurrenceKind::Definition,
        };
        let count = f.symbols.csharp.arity(n.byte);
        let mut lookup = Lookup {
            index: self,
            remaining: 1024,
            uncertain: false,
        };
        let binding = match n.receiver.as_deref() {
            Some("this") if !n.qualified => lookup.this_member(site, n, count),
            Some(path) => {
                let scope = lookup.path(site, path)?.container()?;
                lookup.direct(f, &scope, &n.name, count, n.role)
            }
            None => lookup.simple(site, &n.name, count, n.role, false),
        }?;
        if lookup.uncertain {
            return None;
        }
        match binding {
            Binding::Definitions(mut hits) => {
                if let ([hit], None) = (&hits[..], &n.receiver)
                    && let Some(color) = lookup.color(site, n, *hit)
                {
                    return Some(color);
                }
                hits.sort_by_key(|(other, _)| !std::ptr::eq(*other, f));
                let badge = if self.incomplete || lookup.remaining == 0 {
                    Badge::BestMatches
                } else if std::ptr::eq(hits.last()?.0, f) {
                    Badge::Scoped
                } else {
                    Badge::Resolved
                };
                Some(answer(hits, badge))
            }
            Binding::Outside(origin, i) if !self.incomplete && lookup.remaining != 0 => {
                Some(Answer::Outside {
                    path: Some(&origin.path),
                    line: Some(i.line),
                    statement: &i.statement,
                    reference: None,
                })
            }
            _ => None,
        }
    }
}

impl Index {
    // `Widget.Make()`, `Color.Red`: a member reached through its type's name
    // answers with that type's own members, where the qualifier is surely the
    // type and every declaration involved was read without a parse error.
    // Anything less keeps the ranked list.
    pub(super) fn csharp_type_member<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
    ) -> Option<Answer<'a>> {
        let path = n.receiver.as_deref()?;
        if f.symbols.parse_error {
            return None;
        }
        // A skipped C# file that names the type could hold more of it, or
        // another type of the name.
        let unread = |word: &str| self.cs_unread_words.contains(word);
        if self.cs_unread || path.split('.').any(unread) {
            return None;
        }
        let head = path.split('.').next()?;
        // A local, parameter, member or type parameter in scope hides the type.
        let hides = |d: &Definition| d.kind != Kind::Type || d.local;
        if f.named(head).any(|d| hides(d) && d.scope.contains(&n.byte)) {
            return None;
        }
        let site = Site {
            file: f,
            byte: n.byte,
            in_using: false,
            definition: false,
        };
        let mut lookup = Lookup {
            index: self,
            remaining: 1024,
            uncertain: false,
        };
        let types = match lookup.simple(site, head, 0, Role::Read, false)? {
            Binding::Definitions(h) if h.iter().any(|(_, d)| d.kind != Kind::Type) => return None,
            // One name: no need to look it up again.
            Binding::Definitions(h) if head == path => h,
            _ => match lookup.path(site, path)? {
                Binding::Definitions(types) => types,
                _ => return None,
            },
        };
        // A part read past a parse error may hold members the parser missed,
        // and a skipped file that names the type, however it was reached,
        // may hold another part.
        let skipped = |(o, d): &Hit| unread(&o.symbols.names[d.pos as usize].name);
        if types.iter().any(|h| h.0.symbols.parse_error || skipped(h)) {
            return None;
        }
        let scope = Binding::Definitions(types.clone()).container()?;
        let count = f.symbols.csharp.arity(n.byte);
        let Some(Binding::Definitions(mut hits)) =
            lookup.member(site, &scope, &n.name, count, n.role)
        else {
            return None;
        };
        // A call may bind to an overload of a base class that was not read.
        let method = hits.iter().any(|(_, d)| d.kind == Kind::Method);
        if method && !lookup.bases_read(&types, 32) {
            return None;
        }
        // Doubt about the qualifier or the member leaves other candidates.
        if lookup.uncertain {
            return None;
        }
        hits.sort_by_key(|(other, _)| !std::ptr::eq(*other, f));
        let here = hits.iter().all(|(other, _)| std::ptr::eq(*other, f));
        Some(answer(
            hits,
            if here { Badge::Scoped } else { Badge::Resolved },
        ))
    }
}

// It comes before its scope, which starts after its parameter list.
pub(super) fn primary(f: &File, d: &Definition) -> bool {
    f.symbols.grammar == Grammar::CSharp
        && d.kind == Kind::Parameter
        && f.symbols.names[d.pos as usize].byte < d.scope.start
}

pub(super) fn outside_primary(f: &File, n: &Occurrence, d: &Definition) -> bool {
    let skip = &f.symbols.csharp.outside_primary;
    primary(f, d) && skip.binary_search(&n.byte).is_ok()
}

// The member access after a value named like its type: `Color.Red`.
fn type_named<'a>(f: &'a File, n: &Occurrence, d: &Definition) -> Option<&'a Occurrence> {
    let names = &f.symbols.names;
    let next = names.get(names.binary_search_by_key(&n.byte, |o| o.byte).ok()? + 1)?;
    (d.hint.as_deref() == Some(&*n.name) && next.receiver.as_deref() == Some(&*n.name))
        .then_some(next)
}

// Where used also keeps a use in another part of the partial type that no
// declaration there claims, which the compiler can bind to a
// primary-constructor parameter but go-to does not answer.
pub(super) fn primary_use(i: &Index, f: &File, d: &Definition, o: &File, n: &Occurrence) -> bool {
    let skip = &o.symbols.csharp.outside_primary;
    primary(f, d)
        && n.receiver.is_none()
        && n.kind == OccurrenceKind::Reference
        && skip.binary_search(&n.byte).is_err()
        && if o.path != f.path || !d.scope.contains(&n.byte) {
            let own = f.symbols.csharp.scope(f.symbols.names[d.pos as usize].byte);
            let at = o.symbols.csharp.scope(n.byte);
            let ty = own.owner.rsplit(['.', '`']).nth(1).unwrap_or_default();
            at.namespace == own.namespace
                && at.owner == own.owner
                && (o.named(ty)).any(|t| t.kind == Kind::Type && t.signature.contains("partial "))
                && !matches!(i.resolve(o, n, Expansion::Names), Answer::Jump { .. })
        } else {
            false
        }
}

impl Index {
    // Members any base type could supply. Constructors are never inherited.
    fn cs_inherited<'a>(
        &'a self,
        file: &'a File,
        name: &'a str,
        count: u32,
        role: Role,
    ) -> impl Iterator<Item = Hit<'a>> {
        self.candidates(file, name).filter(move |(other, d)| {
            d.owner
                .as_deref()
                .is_some_and(|owner| d.kind != Kind::Method || owner != name)
                && accepts(Grammar::CSharp, role, d.kind)
                && other.cs_accepts(d, count)
        })
    }

    // Where used for a primary-constructor parameter keeps a use whose answer
    // is the parameter, alone or in a list.
    pub(super) fn resolves_to(&self, f: &File, n: &Occurrence, d: &Definition) -> bool {
        let at = f.symbols.names[d.pos as usize].span;
        let is = |t: &Location| {
            t.path == f.path && t.span.line == at.line && t.span.columns == at.columns
        };
        match self.resolve(f, n, Expansion::Names) {
            Answer::Jump { target, .. } => is(&target),
            Answer::Matches { targets, .. } => targets.iter().any(is),
            _ => false,
        }
    }

    // A member of a primary-constructor parameter's type, or of a type nested
    // in it, hides the parameter in a member body and at its own declaration.
    pub(super) fn csharp_member_over<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        param: Hit<'a>,
    ) -> Option<Answer<'a>> {
        let d = param.1;
        let byte = f.symbols.names[d.pos as usize].byte;
        let definition = n.kind == OccurrenceKind::Definition;
        let site = Site {
            file: f,
            byte: n.byte,
            in_using: false,
            definition,
        };
        let mut lookup = Lookup {
            index: self,
            remaining: 1024,
            uncertain: false,
        };
        if let Some(color) = lookup.color(site, n, param) {
            return Some(color);
        }
        if !primary(f, d) || byte == n.byte || !definition && n.body_start <= d.scope.start {
            return None;
        }
        let facts = &f.symbols.csharp;
        let own = facts.scope(byte);
        let mut scope = site.scope().clone();
        let until = own.owner.rfind('.')?;
        let count = facts.arity(n.byte);
        match lookup.enclosing(site, &mut scope, &n.name, count, n.role, until) {
            // The full lookup reaches the same member first.
            Some(_) => self.csharp_definitions(f, n),
            _ if lookup.uncertain => {
                let inherited = self.cs_inherited(f, &n.name, count, n.role);
                Some(answer(
                    [param].into_iter().chain(inherited).collect(),
                    Badge::BestMatches,
                ))
            }
            _ => None,
        }
    }
}

struct Lookup<'a> {
    index: &'a Index,
    // A directive may itself use an alias from an outer namespace. Bound
    // work across all such paths, including repeated imports.
    remaining: usize,
    // Doubt about a qualifier or import carries through to the final name.
    uncertain: bool,
}

// `X X`: not qualified, generic or nullable, so the same type as `X` names.
fn bare(d: &Definition, name: &str) -> bool {
    let line = &d.signature;
    let word = |c: char| c.is_alphanumeric() || "_.:@<?".contains(c);
    (line.match_indices(&format!("{name} {name}")))
        .any(|(i, s)| !line[..i].ends_with(word) && !line[i + s.len()..].starts_with(word))
}

impl<'a> Lookup<'a> {
    // `X.M` written where no value X is in scope reaches M through the type.
    fn through_type(&mut self, n: &Occurrence, member: &Occurrence) -> bool {
        let index = self.index;
        let uses = index.references.get(&member.name).into_iter().flatten();
        uses.map(|&(id, pos)| (&index.files[id as usize], pos as usize))
            .any(|(f, pos)| {
                let (m, x) = (&f.symbols.names[pos], &f.symbols.names[pos.max(1) - 1]);
                // An initializer's member names its type, not a qualifier.
                if pos == 0 || m.role == Role::Member || m.receiver.as_deref() != Some(&*n.name) {
                    return false;
                }
                // `nameof` reaches instance members through the type too.
                let nameof = pos
                    .checked_sub(2)
                    .is_some_and(|p| &*f.symbols.names[p].name == "nameof");
                if x.name != n.name || nameof || f.named(&x.name).any(|d| d.local) {
                    return false;
                }
                let site = Site {
                    file: f,
                    byte: x.byte,
                    in_using: false,
                    definition: false,
                };
                self.uncertain = false;
                let found = self.simple(site, &x.name, 0, Role::Read, false);
                let value = |(_, d): &Hit| d.kind != Kind::Type;
                // Code outside any type is most often past a parse error.
                !self.uncertain
                    && !site.scope().owner.is_empty()
                    && !matches!(found, Some(Binding::Definitions(h)) if h.iter().any(value))
            })
    }

    // A value named like its type is the type before a static member, nested
    // type or enum member, and the value before an instance member. Where the
    // tree shows neither, it may be either. None keeps the value.
    fn color(&mut self, site: Site<'a>, n: &'a Occurrence, value: Hit<'a>) -> Option<Answer<'a>> {
        let next = type_named(site.file, n, value.1)?;
        let types = match self.path(site, &n.name) {
            Some(Binding::Definitions(types)) => types,
            // A type the tree lacks is read where the declaration spells it as
            // the value's name and the same access is written with no value.
            _ if bare(value.1, &n.name) && self.through_type(n, next) => {
                return Some(Answer::None);
            }
            _ if !primary(value.0, value.1) => return None,
            _ => Vec::new(),
        };
        let count = site.file.symbols.csharp.arity(next.byte);
        let scope = Binding::Definitions(types.clone()).container();
        let members = scope.and_then(|s| self.direct(site.file, &s, &next.name, count, next.role));
        // The signature is the declaration's line, which may hold others.
        let fixed = |(_, d): &Hit| {
            let head = d.signature.split(&*next.name).next().unwrap_or_default();
            let head = head.rsplit([';', '{']).next().unwrap_or_default();
            matches!(d.kind, Kind::Type | Kind::Constant)
                || head
                    .split_whitespace()
                    .any(|w| w == "static" || w == "const")
        };
        match members {
            Some(Binding::Definitions(m)) if !self.uncertain && m.iter().all(fixed) => {
                Some(answer(types, Badge::Resolved))
            }
            Some(Binding::Definitions(m)) if !self.uncertain && !m.iter().any(fixed) => None,
            _ => Some(answer(
                [value].into_iter().chain(types).collect(),
                Badge::BestMatches,
            )),
        }
    }

    fn direct(
        &self,
        from: &'a File,
        scope: &Scope,
        name: &'a str,
        count: u32,
        role: Role,
    ) -> Option<Binding<'a>> {
        if scope.owner.is_empty() && count == 0 {
            let ns = if scope.namespace.is_empty() {
                name.to_owned()
            } else {
                format!("{}.{name}", scope.namespace)
            };
            if self.index.cs_namespaces.contains(&ns) {
                return Some(Binding::Namespace(ns));
            }
        }
        let index = self.index;
        let declared = (index.cs_declared.get(name)).and_then(|s| s.get(&Index::cs_key(scope)));
        let hits: Vec<_> = (declared.into_iter().flatten())
            .filter_map(|&(id, j)| {
                tally(1);
                let other = &index.files[id as usize];
                Some((other, other.named(name).nth(j as usize)?))
            })
            .filter(|(other, d)| other.cs_visible_from(d, from))
            .filter(|(other, d)| {
                let found = other.cs_scope(d);
                found.namespace == scope.namespace
                    && found.owner == scope.owner
                    && (scope.owner.is_empty() || found.file_local == scope.file_local)
                    && accepts(Grammar::CSharp, role, d.kind)
                    && other.cs_accepts(d, count)
            })
            .take(LIMIT + 1)
            .collect();
        (!hits.is_empty()).then_some(Binding::Definitions(hits))
    }

    fn path(&mut self, site: Site<'a>, path: &'a str) -> Option<Binding<'a>> {
        if path.is_empty() {
            return None;
        }
        let (mut binding, tail) = if let Some((alias, tail)) = path.split_once("::") {
            let root = if alias.is_empty() {
                Binding::Namespace(String::new())
            } else {
                self.simple(site, alias, 0, Role::Type, true)?
            };
            (root, tail)
        } else {
            let (head, tail) = path.split_once('.').unwrap_or((path, ""));
            let (name, count) = component(head);
            (self.simple(site, name, count, Role::Type, false)?, tail)
        };
        if !tail.is_empty() {
            for part in tail.split('.') {
                let (name, count) = component(part);
                binding = self.direct(site.file, &binding.container()?, name, count, Role::Type)?;
            }
        }
        Some(binding)
    }

    // No skipped file names the type, so none holds a part of it.
    fn read(&self, f: &File, d: &Definition) -> bool {
        !(self.index.cs_unread_words).contains(&*f.symbols.names[d.pos as usize].name)
    }

    // Every class the types derive from, all the way up, is in the snapshot
    // and read whole. Any method of the name such a class declares already
    // raises doubt in `member`. Later base entries can only be interfaces,
    // whose static members a class's name does not reach.
    fn bases_read(&mut self, types: &[Hit<'a>], depth: u32) -> bool {
        types.iter().all(|&(file, d)| {
            let byte = file.symbols.names[d.pos as usize].byte;
            let Some(base) = file.symbols.csharp.base(byte) else {
                return true;
            };
            let site = Site {
                file,
                byte,
                in_using: false,
                definition: false,
            };
            match base.and_then(|b| self.path(site, b)) {
                Some(Binding::Definitions(h)) => {
                    depth > 0
                        && h.iter()
                            .all(|&(f, d)| !f.symbols.parse_error && self.read(f, d))
                        && self.bases_read(&h, depth - 1)
                }
                _ => false,
            }
        })
    }

    fn this_member(
        &mut self,
        site: Site<'a>,
        n: &'a Occurrence,
        count: u32,
    ) -> Option<Binding<'a>> {
        let binding = self.member(site, site.scope(), &n.name, count, n.role)?;
        if let Binding::Definitions(hits) = &binding
            && (n.role == Role::Call || hits.iter().any(|(_, d)| d.kind == Kind::Method))
        {
            // Only an explicit receiver permits extension lookup. Argument
            // counts can rule a method out, but cannot settle conversions,
            // named arguments or the target type of a method group.
            let args = site.file.symbols.csharp.this_arguments(n.byte);
            if args == Some(0)
                && hits
                    .iter()
                    .any(|(f, d)| f.cs_method(d).is_some_and(|m| m.parameterless_instance))
            {
                return Some(binding);
            }
            let incompatible = args.is_some_and(|a| {
                hits.iter()
                    .all(|(f, d)| f.cs_method(d).is_some_and(|m| !m.accepts(a)))
            });
            if incompatible
                || self.index.candidates(site.file, &n.name).any(|(f, d)| {
                    f.cs_method(d).is_some_and(|m| {
                        m.extension
                            && (count == 0 || f.cs_arity(d) == count)
                            && args.is_none_or(|a| m.accepts(a))
                    })
                })
            {
                return None;
            }
        }
        Some(binding)
    }

    fn member(
        &mut self,
        site: Site<'a>,
        scope: &Scope,
        name: &'a str,
        count: u32,
        role: Role,
    ) -> Option<Binding<'a>> {
        let binding = self.direct(site.file, scope, name, count, role)?;
        if !site.definition
            && let Binding::Definitions(hits) = &binding
        {
            // A call can infer type arguments, but an explicit list must fit.
            // Keep incompatible hits as evidence of doubt, never filter an
            // overload set down to a jump.
            if count != 0 && hits.iter().any(|(f, d)| f.cs_arity(d) != count) {
                self.uncertain = true;
            }
            // Even a direct hit may not apply to the arguments or delegate.
            // Without tracing base chains any other type could supply a method.
            if (role == Role::Call || hits.iter().any(|(_, d)| d.kind == Kind::Method))
                && self.index.cs_derived.contains(scope)
                && self.index.candidates(site.file, name).any(|(other, d)| {
                    d.kind == Kind::Method
                        && d.owner.as_deref() != Some(name)
                        && other.cs_scope(d) != scope
                })
            {
                self.uncertain = true;
            }
        }
        Some(binding)
    }

    // Walk out through enclosing types while the owner is longer than `until`.
    fn enclosing(
        &mut self,
        site: Site<'a>,
        scope: &mut Scope,
        name: &'a str,
        count: u32,
        role: Role,
        until: usize,
    ) -> Option<Binding<'a>> {
        while scope.owner.len() > until {
            if let Some(hit) = self.member(site, scope, name, count, role) {
                return Some(hit);
            }
            // An inherited member would win before we leave this type.
            // We don't resolve base chains, so keep possible members in the list.
            if self.index.cs_derived.contains(scope)
                && self
                    .index
                    .cs_inherited(site.file, name, count, role)
                    .next()
                    .is_some()
            {
                self.uncertain = true;
                return None;
            }
            scope.owner.truncate(scope.owner.rfind('.')?);
        }
        None
    }

    fn simple(
        &mut self,
        site: Site<'a>,
        name: &'a str,
        count: u32,
        role: Role,
        alias_only: bool,
    ) -> Option<Binding<'a>> {
        let mut scope = site.scope().clone();
        if alias_only {
            scope.owner.clear();
        } else if let Some(hit) = self.enclosing(site, &mut scope, name, count, role, 0) {
            return Some(hit);
        } else if self.uncertain {
            return None;
        }
        loop {
            if !alias_only && let Some(hit) = self.direct(site.file, &scope, name, count, role) {
                return Some(hit);
            }
            // Directives at this level are peers, never in scope for one another.
            if !site.in_using || scope.namespace != site.scope().namespace {
                let imports = site.imports(self.index, &scope.namespace);
                if count == 0 {
                    let mut aliases = imports.clone().filter(|(_, i)| i.alias == name);
                    if let Some((origin, i)) = aliases.next() {
                        if aliases.next().is_some() {
                            return None;
                        }
                        return self.target(origin, i).or(Some(Binding::Outside(origin, i)));
                    }
                }
                if !alias_only
                    && let Some(found) = self.imported(site, &scope.namespace, name, count, role)
                {
                    return Some(found);
                }
            }
            if scope.namespace.is_empty() {
                return None;
            }
            scope
                .namespace
                .truncate(scope.namespace.rfind('.').unwrap_or(0));
        }
    }

    // Names repeat through a file, and each is looked up through every
    // directive in scope.
    fn imported(
        &mut self,
        site: Site<'a>,
        namespace: &str,
        name: &'a str,
        count: u32,
        role: Role,
    ) -> Option<Binding<'a>> {
        let index = self.index;
        let own = (site.file.symbols.imports.iter().enumerate())
            .filter(|(_, i)| i.scope.contains(&site.byte))
            .map(|(k, _)| k);
        let key = ImportedKey {
            file: std::ptr::from_ref(site.file) as usize,
            namespace: namespace.to_owned(),
            own: own.collect(),
            name: name.into(),
            count,
            role,
        };
        // Every hit is a declaration of the name in some file's list.
        let place = |(f, d): Hit| {
            let j = f.named(name).position(|o| std::ptr::eq(o, d));
            (index.paths[&f.path], j.unwrap_or_default())
        };
        let compute = |lookup: &mut Self| {
            let imports = site.imports(index, namespace);
            let hits = lookup.imported_live(site, imports, name, count, role)?;
            Some(hits.into_iter().map(place).collect::<Vec<_>>())
        };
        let hits = self.kept(|c| &mut c.imported, key, compute)?;
        let hits = hits.into_iter().filter_map(|(id, j)| {
            let f = &index.files[id];
            Some((f, f.named(name).nth(j)?))
        });
        Some(Binding::Definitions(hits.collect()))
    }

    fn imported_live(
        &mut self,
        site: Site<'a>,
        imports: impl Iterator<Item = (&'a File, &'a Import)>,
        name: &'a str,
        count: u32,
        role: Role,
    ) -> Option<Vec<Hit<'a>>> {
        // A namespace import exposes types, never child namespaces. Static
        // imports expose members and nested types of their exact owner.
        let mut hits: Vec<Hit> = Vec::new();
        // Global usings repeat across projects. A target already searched
        // can only find the same hits again.
        let mut searched = HashSet::new();
        for (origin, i) in imports.filter(|(_, i)| i.alias == "*") {
            tally(0);
            let Some(target) = self.import_scope(origin, i) else {
                continue;
            };
            if (i.name == "static") == target.owner.is_empty() {
                continue;
            }
            if searched.contains(&target) {
                continue;
            }
            let found = self.direct(site.file, &target, name, count, role);
            searched.insert(target);
            let Some(Binding::Definitions(found)) = found else {
                continue;
            };
            for hit in found {
                if i.name == "static" && !hit.0.cs_static_import(hit.1, count, role) {
                    // Another import or an outer declaration could supply the
                    // name. Rank all matches instead of picking either one.
                    self.uncertain = true;
                    return None;
                }
                if !hits
                    .iter()
                    .any(|&(f, d)| std::ptr::eq(f, hit.0) && std::ptr::eq(d, hit.1))
                {
                    hits.push(hit);
                }
                if hits.len() > LIMIT {
                    return Some(hits);
                }
            }
        }
        (!hits.is_empty()).then_some(hits)
    }

    // A directive's target is the same for every name looked up through it.
    fn import_scope(&mut self, file: &'a File, i: &'a Import) -> Option<Scope> {
        let key = std::ptr::from_ref(i) as usize;
        let compute = |lookup: &mut Self| lookup.target(file, i).and_then(Binding::container);
        self.kept(|c| &mut c.targets, key, compute)
    }

    // A result reached without doubt and without running out of work is the
    // same from any start that can afford its work, so it is kept for the
    // index and replayed with that work.
    fn kept<K: Hash + Eq, T: Clone>(
        &mut self,
        map: fn(&mut CsCache) -> &mut HashMap<K, Kept<T>>,
        key: K,
        compute: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let cache = &self.index.cs_cache;
        let lock = || cache.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.uncertain
            && let Some(known) = map(&mut lock()).get(&key)
            && self.remaining >= known.work
        {
            self.remaining -= known.work;
            self.uncertain = known.uncertain;
            return known.value.clone();
        }
        let (before, doubt) = (self.remaining, self.uncertain);
        let value = compute(self);
        if !doubt && self.remaining != 0 {
            let work = before - self.remaining;
            let uncertain = self.uncertain;
            let mut cache = lock();
            let map = map(&mut cache);
            if map.len() >= 1 << 16 {
                map.clear();
            }
            let value = value.clone();
            map.insert(
                key,
                Kept {
                    value,
                    work,
                    uncertain,
                },
            );
        }
        value
    }

    fn target(&mut self, file: &'a File, i: &'a Import) -> Option<Binding<'a>> {
        self.remaining = self.remaining.checked_sub(1)?;
        self.path(
            Site {
                file,
                byte: i.byte,
                in_using: true,
                definition: false,
            },
            &i.module,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    // Every use of a name is looked up through each enclosing level and each
    // directive in scope. A 5,000-line C# file took over ten times the resolve
    // budget while that work was repeated for each use.
    #[test]
    fn repeated_names_do_not_repeat_lookup_work() {
        let mut index = Index::default();
        let symbols = |text: &str| {
            let deadline = Instant::now() + Duration::from_secs(5);
            Arc::new(Grammar::CSharp.symbols(text, deadline).unwrap())
        };
        let mut app = String::new();
        for k in 0..30 {
            let lib =
                format!("namespace N{k} {{ public class T{k} {{ public void Run() {{}} }} }}");
            index.insert(format!("Lib{k}.cs"), symbols(&lib), false);
            app += &format!("using N{k};\n");
        }
        app += "namespace App { class C { void M() {\n";
        app += &"T29 a = null; Run();\n".repeat(300);
        app += "} } }\n";
        index.insert("App.cs".into(), symbols(&app), false);
        WORK.with(|w| w.set([0; 2]));
        let jumps = index.links("App.cs").filter(
            |l| matches!(&l.answer, Answer::Jump { target, .. } if target.path == "Lib29.cs"),
        );
        assert_eq!(jumps.count(), 300);
        // Repeated for each use, these were about 18,000 and 29,000.
        let [directives, declarations] = WORK.with(|w| w.get());
        assert!(directives <= 200, "{directives} directives examined");
        assert!(declarations <= 200, "{declarations} declarations examined");
    }

    // While the index is built, the viewer reads answers from the files indexed
    // so far. A lookup kept from then must not outlive the next insert.
    #[test]
    fn an_insert_replaces_kept_lookups() {
        let symbols = |text: &str| {
            let deadline = Instant::now() + Duration::from_secs(5);
            Arc::new(Grammar::CSharp.symbols(text, deadline).unwrap())
        };
        let answer = |index: &Index, text: &str, needle: &str| {
            let (row, line) = (text.lines().enumerate())
                .find(|(_, l)| l.contains(needle))
                .unwrap();
            let column = line[..line.find(needle).unwrap()].chars().count() as u32 + 1;
            match index.lookup("App.cs", row as u32 + 1, column) {
                Answer::Jump { target, .. } => format!("jump {}", target.path),
                Answer::Matches { targets, .. } => format!("{} matches", targets.len()),
                other => format!("{other:?}"),
            }
        };
        // (case, first files, the name asked first, the file inserted next,
        // the name asked after, its answer before and after the insert)
        let cases = [
            (
                "a search through a directive finds a type added to its namespace",
                vec![("U.cs", "namespace N { class U {} }")],
                "T t",
                ("T.cs", "namespace N { class T {} }"),
                "T t",
                "jump T.cs",
            ),
            (
                "a directive reaches a namespace added later",
                vec![],
                "X x",
                ("T.cs", "namespace A.B { class T {} }"),
                "T t",
                "jump T.cs",
            ),
            (
                "a second declaration of an imported type makes a list",
                vec![("T.cs", "namespace N { class T {} }")],
                "T t",
                ("Other.cs", "namespace N { class T {} }"),
                "T t",
                "2 matches",
            ),
            (
                "a global using added later reaches the type",
                vec![("T.cs", "namespace N { class T {} }")],
                "T t",
                ("Global.cs", "global using N;"),
                "T t",
                "jump T.cs",
            ),
        ];
        let mut stale = Vec::new();
        for (case, files, first, (path, added), then, after) in cases {
            let app = match case {
                "a directive reaches a namespace added later" => {
                    "using A.B;\nnamespace App { class C {\nX x;\nT t;\n} }\n"
                }
                "a global using added later reaches the type" => {
                    "namespace App { class C {\nT t;\n} }\n"
                }
                _ => "using N;\nnamespace App { class C {\nT t;\n} }\n",
            };
            let mut index = Index::default();
            for (path, text) in files {
                index.insert(path.into(), symbols(text), false);
            }
            index.insert("App.cs".into(), symbols(app), false);
            let before = answer(&index, app, first);
            assert_ne!(before, after, "{case}: already answered before the insert");
            index.insert(path.into(), symbols(added), false);
            let now = answer(&index, app, then);
            if now != after {
                stale.push(format!("{case}: {now}, not {after}"));
            }
        }
        assert!(stale.is_empty(), "{stale:#?}");
    }

    // Where used from `Keys.Tag` lists what its declaration lists.
    #[test]
    fn where_used_through_a_type_name_matches_the_declaration() {
        let deadline = Instant::now() + Duration::from_secs(5);
        let app = "namespace A.Tag { class Tag : System.Attribute {} }\nclass Keys { public const string Tag = \"t\"; }\n[A.Tag.Tag] class U { string M() => Keys.Tag; }\n";
        let mut index = Index::default();
        index.insert(
            "App.cs".into(),
            Arc::new(Grammar::CSharp.symbols(app, deadline).unwrap()),
            false,
        );
        // A skipped file of another language: the declaration's own
        // where-used is every use spelled `Tag`.
        index.incomplete = true;
        let column = |line: usize, needle: &str| {
            app.lines().nth(line).unwrap().find(needle).unwrap() as u32 + 1
        };
        let uses = |line: u32, column: u32| match index.references("App.cs", line, column, 0) {
            Answer::Matches { targets, .. } => targets
                .iter()
                .map(|t| (t.span.line, t.span.columns[0]))
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        let from_use = column(2, "Tag;");
        assert!(matches!(
            index.lookup("App.cs", 3, from_use),
            Answer::Jump { .. }
        ));
        let from_declaration = uses(2, column(1, "Tag"));
        assert_eq!(uses(3, from_use), from_declaration);
        assert_eq!(from_declaration.len(), 4, "{from_declaration:?}");
        assert_eq!(from_declaration[3], (3, from_use));
    }
}
