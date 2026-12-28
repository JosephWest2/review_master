mod builtins;
mod cpp;
mod cs;
mod exports;
mod go;
mod java;
mod modules;
mod reexports;
mod rust_modules;
mod scopes;
mod typescript;
use super::*;
use builtins::builtin;
pub(super) use cs::CsCache;
pub(super) use exports::ExportMap;
pub(super) use modules::{GoBound, PythonNamed};
pub(super) use reexports::PythonExports;
pub(super) use rust_modules::RustExports;
pub(super) use scopes::Scopes;
use std::cmp::Reverse;
pub(super) use typescript::enum_member as ts_enum_member;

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
/// These names have no definition or uses.
fn blank(f: &File, n: &Occurrence) -> bool {
    f.cppm && f.symbols.cpp.directive_bytes.contains(&n.byte)
        || f.symbols.grammar == Grammar::Go && &*n.name == "_"
}
/// The line of the import that a Go package name leads to.
fn go_import_line(f: &File, answer: &Answer) -> Option<u32> {
    match answer {
        Answer::Jump { target, .. } if target.kind.is_none() => {
            (f.symbols.grammar == Grammar::Go).then_some(target.span.line)
        }
        _ => None,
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
    pub(super) fn location<'a>(&'a self, d: &'a Definition) -> Location<'a> {
        Location {
            path: &self.path,
            span: self.symbols.names[d.pos as usize].span,
            kind: Some(d.kind),
            signature: Some(&d.signature),
            excerpt: None,
            documentation: d.documentation.as_ref().map(|doc| &*doc.plain),
            documentation_lines: d
                .documentation
                .as_ref()
                .and_then(|doc| doc.lines.as_deref()),
            container: d.owner.as_deref(),
            skipped: false,
            changed: self.changed,
        }
    }
    /// The file itself, as a jump target: an empty span at its start, which
    /// no declaration can have.
    fn start(&self) -> Location<'_> {
        Location {
            path: &self.path,
            span: Span {
                line: 1,
                columns: [1, 0],
            },
            kind: None,
            signature: None,
            excerpt: None,
            documentation: None,
            documentation_lines: None,
            container: None,
            skipped: false,
            changed: self.changed,
        }
    }
    pub(super) fn named<'a>(
        &'a self,
        name: &str,
    ) -> impl Iterator<Item = &'a Definition> + use<'a> {
        self.symbols
            .definitions
            .get(name)
            .into_iter()
            .flatten()
            .inspect(|_| typescript::tally())
            .filter(|d| !(self.cppm && self.symbols.directive(d)))
    }
    fn require_binding(&self, d: &Definition, alias: &str, n: &Occurrence) -> Option<&Import> {
        if d.kind != Kind::Variable {
            return None;
        }
        let byte = self.symbols.names[d.pos as usize].byte;
        self.symbols
            .imports
            .iter()
            .find(|i| i.commonjs && i.byte == byte && i.alias == alias && i.visible_at(n))
    }

    fn owner(&self, n: &Occurrence) -> Option<&str> {
        self.symbols
            .containers
            .iter()
            .rev()
            .find(|(r, _)| r.contains(&n.byte))
            .map(|(_, s)| s.as_ref())
    }

    // Innermost first: the qualifiers of the out-of-line body around the
    // use, then the namespaces around it.
    fn cpp_owners(&self, n: &Occurrence) -> impl Iterator<Item = &str> {
        let cpp = &self.symbols.cpp;
        let end = cpp.bodies.partition_point(|(r, _)| r.start <= n.byte);
        let bodies = cpp.bodies[..end].iter().rev();
        let bodies = bodies.take_while(|(r, _)| r.contains(&n.byte));
        let bodies = bodies.map(|(_, s)| s.as_ref());
        // The last namespace opened before the use, or one around it.
        let mut next = cpp
            .namespaces
            .partition_point(|(r, ..)| r.start <= n.byte)
            .checked_sub(1);
        let namespaces = std::iter::from_fn(move || {
            while let Some((r, s, parent)) = next.map(|i| &cpp.namespaces[i]) {
                next = *parent;
                if r.contains(&n.byte) {
                    return Some(s.as_ref());
                }
            }
            None
        });
        bodies.chain(namespaces)
    }
}

fn answer(mut hits: Vec<Hit<'_>>, badge: Badge) -> Answer<'_> {
    // A C macro replaces an enum constant of its name, as in
    // `enum { X = 1 }; #define X X`.
    if badge != Badge::BestMatches
        && hits.iter().any(|(_, d)| d.kind == Kind::Macro)
        && hits.iter().any(|(f, d)| c_enum_constant(f, d))
    {
        hits.retain(|(f, d)| !c_enum_constant(f, d));
    }
    merge_namespaces(&mut hits);
    if badge != Badge::BestMatches {
        c_one_declaration(&mut hits);
    }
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
/// A TypeScript namespace merged with another declaration of its name only
/// adds members to it.
fn merge_namespaces(hits: &mut Vec<Hit<'_>>) {
    fn name<'f>(o: &'f File, e: &Definition) -> &'f Name {
        &o.symbols.names[e.pos as usize].name
    }
    let others: Vec<_> = (hits.iter().copied())
        .filter(|(_, d)| d.kind != Kind::Module)
        .collect();
    let merged = |&(f, d): &Hit<'_>| {
        d.kind == Kind::Module
            && family(f.symbols.grammar) == Grammar::Typescript
            && (others.iter()).any(|&(o, e)| {
                typescript::tally();
                std::ptr::eq(o, f) && name(o, e) == name(f, d)
            })
    };
    if hits.iter().any(merged) {
        let keep = hits.iter().map(|h| !merged(h)).collect::<Vec<_>>();
        let mut keep = keep.into_iter();
        hits.retain(|_| keep.next().unwrap_or(true));
    }
}
/// In C, `typedef struct Foo {…} Foo` declares one type twice, and
/// prototypes beside a function's definition declare one function. When one
/// file holds all the declarations found, a use means the struct, or the
/// definition. Two definitions, declarations in different `#if` arms,
/// functions whose parameter types differ, as overloads in C++ read with the
/// C grammar do, or functions the grammar did not read as written, stay a
/// list.
fn c_one_declaration(hits: &mut Vec<Hit<'_>>) {
    let [(file, first), ..] = hits[..] else {
        return;
    };
    if file.symbols.grammar != Grammar::C
        || hits.len() < 2
        || hits
            .iter()
            .any(|(f, d)| !std::ptr::eq(*f, file) || d.c_key != first.c_key)
        || first.c_key == u32::MAX
    {
        return;
    }
    let name = &*file.symbols.names[first.pos as usize].name;
    let tag = |tag: &Definition, alias: &Definition| {
        tag.kind == Kind::Type
            && alias.kind == Kind::Type
            && (tag.hint.as_deref().zip(alias.hint.as_deref()))
                .is_some_and(|(keyword, full)| full == format!("{keyword} {name}"))
    };
    let one = match hits[..] {
        [(_, a), (_, b)] if tag(a, b) => Some(0),
        [(_, a), (_, b)] if tag(b, a) => Some(1),
        _ if hits
            .iter()
            .all(|(_, d)| matches!(d.kind, Kind::Function | Kind::Declaration)) =>
        {
            let mut functions =
                (hits.iter().enumerate()).filter(|(_, (_, d))| d.kind == Kind::Function);
            match (functions.next(), functions.next()) {
                (Some((i, _)), None) => Some(i),
                _ => None,
            }
        }
        _ => None,
    };
    if let Some(i) = one {
        hits.swap(0, i);
        hits.truncate(1);
    }
}
fn accepts(g: Grammar, role: Role, kind: Kind) -> bool {
    use Kind::*;
    match role {
        // A TypeScript namespace is never a type by itself.
        Role::Type => kind == Type || kind == Module && family(g) != Grammar::Typescript,
        Role::Qualifier => matches!(kind, Type | Parameter | Variable | Field | Constant),
        // Java and PHP look a called name up among methods and functions
        // only: a variable is never called by its bare name. A PHP call
        // through a variable, `$f()`, is a read of `$f`.
        Role::Call if matches!(g, Grammar::Java | Grammar::Php) => {
            matches!(kind, Method | Function | Declaration | Type | Macro)
        }
        Role::Call => matches!(
            kind,
            Method | Function | Declaration | Type | Macro | Variable | Field | Parameter
        ),
        Role::Label => kind == Label,
        Role::Lifetime => kind == Lifetime,
        Role::Macro => kind == Macro,
        // A Go embedded field is named by its type.
        Role::Member => matches!(kind, Field | Method) || g == Grammar::Go && kind == Type,
        Role::Read | Role::Key => !matches!(kind, Label | Lifetime),
        Role::Variable => !matches!(kind, Label | Lifetime | Constant),
    }
}
/// A C enum constant named outside its enum, from the end of its enumerator,
/// keeps its enum as owner, for display, but is named without it.
pub(super) fn c_enum_constant(f: &File, d: &Definition) -> bool {
    f.symbols.grammar == Grammar::C && d.kind == Kind::Constant && d.hidden.end > 0
}
/// The declaration whose own name `n` is, other than a parameter.
fn own_declaration<'a>(f: &'a File, n: &Occurrence) -> Option<&'a Definition> {
    f.named_at(&n.name, n.byte)
        .find(|d| d.kind != Kind::Parameter && f.symbols.names[d.pos as usize].byte == n.byte)
}
/// A trait's associated type is named at its own declaration or through
/// `Self::` in the trait. A bare or otherwise qualified name never finds it.
fn trait_type_hidden(f: &File, n: &Occurrence, other: &File, d: &Definition) -> bool {
    d.kind == Kind::Type
        && d.owner.is_some()
        && d.scope.is_empty()
        && !(std::ptr::eq(f, other) && other.symbols.names[d.pos as usize].byte == n.byte)
}
/// A Java type parameter is named only where a type is.
/// The grammar reads a C++ `template <C T>` as a value parameter: a type
/// there is a parameter constrained by the concept `C`.
fn accepts_definition(f: &File, n: &Occurrence, d: &Definition) -> bool {
    let g = f.symbols.grammar;
    (accepts_use(g, n, d.kind)
        || g == Grammar::Cpp && d.type_parameter && n.role == Role::Type
        || d.java_accessor && n.role == Role::Call)
        && (family(g) != Grammar::Typescript || typescript::binds(f, d, n))
        && !(g == Grammar::Java && d.type_parameter && matches!(n.role, Role::Call | Role::Read))
        // A qualified name, as in `ns::N<1>`, is never a template parameter,
        // nor a global where the file declares a type of that name in a
        // namespace.
        && !(g == Grammar::Cpp
            && n.qualified
            && (d.type_parameter || d.owner.is_none() && namespace_type(f, &n.name)))
        && !go_bare_field(f, n, d)
}
/// Whether the file declares a type of this name in a namespace, which can
/// be opened more than once.
fn namespace_type(f: &File, name: &str) -> bool {
    let namespaces = &f.symbols.cpp.namespaces;
    f.named(name).any(|o| {
        o.kind == Kind::Type
            && namespaces
                .iter()
                .any(|(_, s, _)| Some(s) == o.owner.as_ref())
    })
}
/// A member of a Go anonymous struct or interface is named through a value
/// or as a key, never by a bare name, such as the qualifier of a parameter's
/// type beside it. A file the grammar misreads keeps the older answer.
fn go_bare_field(f: &File, n: &Occurrence, d: &Definition) -> bool {
    f.symbols.grammar == Grammar::Go
        && !f.symbols.parse_error
        && matches!(d.kind, Kind::Field | Kind::Method)
        && d.owner.is_none()
        && matches!(n.role, Role::Read | Role::Call | Role::Qualifier)
        && n.receiver.is_none()
        && n.kind != OccurrenceKind::Definition
}
/// A Java call through a receiver other than `this` may name a method that
/// is generated from a field (a Lombok builder setter, a record accessor),
/// so the field stays a candidate there.
/// A PHP constant is named without `$`, bare or after `::`, never after `->`.
/// A variable is always named with it.
fn accepts_use(g: Grammar, n: &Occurrence, kind: Kind) -> bool {
    (accepts(g, n.role, kind)
        || g == Grammar::Java
            && n.role == Role::Call
            && kind == Kind::Field
            && n.receiver.as_deref().is_some_and(|r| r != "this"))
        && (g != Grammar::Php
            || match kind {
                Kind::Constant => (n.receiver.as_deref()).is_none_or(|r| r.ends_with([':', '\\'])),
                Kind::Variable | Kind::Parameter => n.role != Role::Read,
                _ => true,
            })
}

/// Whether a Go name read as a type can be a value of its package. The grammar
/// can't tell in `new(archive.Uncompressed)` or `table[level.High][level.Low]`.
fn go_value_as_type(g: Grammar, n: &Occurrence, kind: Kind) -> bool {
    g == Grammar::Go
        && n.role == Role::Type
        && n.receiver.is_some()
        && matches!(kind, Kind::Constant | Kind::Variable | Kind::Function)
}

/// The candidates of a name, ranked once for all uses that differ only in the
/// type of their receiver.
pub(super) struct Ranked<'a> {
    all: Vec<Hit<'a>>,
    first: List<'a>,
    /// The members by the type that owns them, once a use needs them.
    owned: Option<HashMap<&'a str, List<'a>>>,
}
/// Hits, and the place of their list in the response once a use has it.
type List<'a> = (Vec<Hit<'a>>, Option<usize>);

impl Index {
    fn candidates<'a, 'n>(
        &'a self,
        file: &'a File,
        name: &'n str,
    ) -> impl Iterator<Item = Hit<'a>> + use<'a, 'n> {
        // Type hints, bases and receiver types can differ from the name
        // under the pointer. Go checks these in their package directory.
        if file.symbols.grammar != Grammar::Go {
            self.unsure(file.symbols.grammar, name);
        }
        self.indexed(file, name)
    }

    /// The same hits, for a caller that records what an unread file could
    /// add only where that can change its answer.
    fn indexed<'a, 'n>(
        &'a self,
        file: &'a File,
        name: &'n str,
    ) -> impl Iterator<Item = Hit<'a>> + use<'a, 'n> {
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

    /// Whether the repository declares `name` in a form that `n` could name.
    fn declared(&self, f: &File, n: &Occurrence, name: &str) -> bool {
        let g = family(f.symbols.grammar);
        (self.definitions.get(&g)).is_some_and(|map| map.contains_key(name))
            && (g != Grammar::Typescript
                || (self.indexed(f, name)).any(|(_, d)| typescript::declares(n, d)))
    }

    /// The hits `candidates` gives in files with `f`'s package name, the
    /// only ones `package` accepts, in the same order.
    fn package_candidates<'a, 'n>(
        &'a self,
        f: &'a File,
        name: &'n str,
    ) -> impl Iterator<Item = Hit<'a>> + use<'a, 'n> {
        let g = family(f.symbols.grammar);
        let declaring = (self.definitions.get(&g))
            .and_then(|by_name| by_name.get(name))
            .map_or(0, Vec::len);
        let same = (self.package_files.get(&g))
            .and_then(|by_package| by_package.get(&f.symbols.package))
            .filter(|ids| ids.len() < declaring);
        let files = same.into_iter().flatten().map(|&id| &self.files[id]);
        let narrow =
            files.flat_map(move |o| o.named(name).filter(|d| !d.local).map(move |d| (o, d)));
        let wide = same.is_none().then(|| self.candidates(f, name));
        narrow.chain(wide.into_iter().flatten())
    }

    pub(super) fn resolve<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        expand: Expansion<'a, '_>,
    ) -> Answer<'a> {
        let g = f.symbols.grammar;
        if !self.unread.contains_key(&family(g)) {
            return self.resolve_known(f, n, expand);
        }
        // Collect each nested lookup separately. Its caller inherits the
        // doubt but cannot turn a partial answer back into a jump.
        let (result, touched) = unread::noting(|| self.resolve_known(f, n, expand));
        if touched {
            self.note(true);
            match result {
                Answer::Jump { target, .. } => {
                    return Answer::Matches {
                        badge: Badge::BestMatches,
                        targets: vec![target],
                        truncated: false,
                    };
                }
                Answer::Outside { .. } => return Answer::None,
                _ => {}
            }
        }
        // Ranking is a fallback. A missing edge can change which rule
        // succeeds before ranking, even if it changes no candidate.
        if matches!(
            result,
            Answer::None
                | Answer::NameOnly
                | Answer::Candidates { .. }
                | Answer::Matches {
                    badge: Badge::BestMatches,
                    ..
                }
        ) {
            self.unread_family(g);
        }
        result
    }

    fn resolve_known<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        mut expand: Expansion<'a, '_>,
    ) -> Answer<'a> {
        use Grammar::*;
        if blank(f, n) {
            return Answer::None;
        }
        // In Java a member type in scope comes before imports and the package.
        if f.symbols.grammar == Java
            && n.role == Role::Type
            && n.receiver.is_none()
            && let Some(hits) = self.java_member_type(f, n, &mut expand)
        {
            return answer(hits, Badge::Scoped);
        }
        let g = f.symbols.grammar;
        let name = &*n.name;
        let known = self.declared(f, n, name);
        // Which declaration of a custom property applies depends on the page.
        if g == Css {
            let mut hits = self.candidates(f, name);
            return match (hits.next(), hits.next()) {
                (Some(hit), None) => answer(vec![hit], Badge::Resolved),
                _ => self.ranked(f, n, known, expand, None),
            };
        }
        // A namespace in a PHP name declares nothing. The first one can be
        // a `use` alias.
        if g == Php && n.qualified && n.receiver.as_deref().is_none_or(|r| !r.ends_with('\\')) {
            let mut alias = (f.symbols.imports.iter())
                .filter(|i| {
                    n.receiver.is_none()
                        && !i.function
                        && i.scope.contains(&n.byte)
                        && i.alias.eq_ignore_ascii_case(name)
                })
                .map(|i| (f, i))
                .peekable();
            return match alias.peek() {
                Some(_) => self.resolve_imports(f, n, None, alias, Vec::new(), &mut expand),
                None => None,
            }
            .unwrap_or(Answer::None);
        }
        if f.cppm && f.symbols.cpp.directives.contains(name) {
            return self.ranked(f, n, known, expand, None);
        }
        let mut hint = None;
        if n.role == Role::Key
            && let Some(ty) = n.receiver.as_deref()
        {
            let hits = match self.go_key(f, n.byte, ty, name, 0) {
                go::Key::Fields(hits) => Some(hits),
                // An embedded field is named by its type: one of the struct's
                // package, or an imported one, which gets the list. A key the
                // struct does not embed can be promoted, and gets it too.
                go::Key::Struct(Some((o, s))) => {
                    let hint = s.hint.as_deref().unwrap_or_default();
                    Some(match hint.split(' ').skip(1).any(|e| e == name) {
                        true => {
                            self.unsure_in_package(directory(&o.path), name);
                            (self.package_candidates(o, name))
                                .filter(|(other, d)| {
                                    d.kind == Kind::Type && d.owner.is_none() && package(o, other)
                                })
                                .collect()
                        }
                        false => Vec::new(),
                    })
                }
                go::Key::Struct(None) => Some(Vec::new()),
                // Read as any other name.
                go::Key::Value => None,
            };
            if let Some(hits) = hits {
                if hits.is_empty() {
                    return self.go_fields(f, name, expand);
                }
                let here = hits.iter().all(|(other, _)| std::ptr::eq(*other, f));
                // Fields of several copies of a Go package.
                let dir = |h: &Hit<'a>| directory(&h.0.path);
                let copies = hits.iter().any(|h| dir(h) != dir(&hits[0]));
                // What an unread file could change was noted with the type.
                let badge = match here {
                    _ if copies || self.incomplete => Badge::BestMatches,
                    true => Badge::Scoped,
                    false => Badge::Resolved,
                };
                return answer(hits, badge);
            }
        }
        if let Some(receiver) = n.receiver.as_deref()
            && n.role != Role::Key
        {
            // A binding in `Trait<X = …>` names the associated type of the
            // trait its module declares. Only a Rust trait's has no scope.
            if g == Rust && n.role == Role::Type && !n.qualified {
                let hits = f
                    .named(name)
                    .filter(|d| d.owner.as_deref() == Some(receiver) && d.scope.is_empty())
                    .map(|d| (f, d))
                    .collect::<Vec<_>>();
                if !hits.is_empty() {
                    return answer(hits, Badge::Scoped);
                }
            }
            if g == Java && n.qualified {
                return self.java_qualified(f, n, receiver, known, expand);
            }
            if g == CSharp && (n.qualified || receiver == "this") {
                return self
                    .csharp_definitions(f, n)
                    .unwrap_or_else(|| self.ranked(f, n, known, expand, Some(receiver)));
            }
            // It checks the names a skipped file must spell to change its
            // answer, so doubt met along the way is dropped.
            if g == CSharp
                && known
                && let (Some(answer), _) = unread::noting(|| self.csharp_type_member(f, n))
            {
                return answer;
            }
            if family(g) == Typescript
                && receiver != "this"
                && let Some(result) = self.ts_member(f, n)
            {
                return result;
            }
            if family(g) == Typescript && receiver == "this" {
                // A subclass instance inherits this method but has its own constructor.
                if name != "constructor"
                    && let Some(identity) = f.symbols.js_this.get(&n.byte)
                    && let Some(class) = identity.class
                {
                    let hits = f
                        .named(name)
                        .filter(|d| {
                            let site = &f.symbols.names[d.pos as usize];
                            d.js_member
                                && f.symbols.js_this.get(&site.byte) == Some(identity)
                                && accepts_use(g, n, d.kind)
                        })
                        .map(|d| (f, d))
                        .collect::<Vec<_>>();
                    // Class syntax identifies the receiver, but a write can
                    // replace that member. An inherited own property also
                    // wins over a method on the derived prototype.
                    let key = Some(n.name.clone());
                    let public = !name.starts_with('#');
                    let written = f.symbols.js_writes.contains(&(*identity, key.clone()))
                        || public
                            && (f.symbols.js_writes.contains(&(*identity, None))
                                || f.symbols.js_dynamic_methods.contains(identity));
                    let inherited = public
                        && !identity.is_static
                        && f.symbols.js_derived.contains(&class)
                        && hits.iter().any(|(_, d)| d.kind == Kind::Method)
                        && (self.unread_family(g)
                            || self.js_instance_properties.contains(&key)
                            || self.js_instance_properties.contains(&None));
                    if !hits.is_empty() && !written && !inherited {
                        return answer(hits, Badge::Scoped);
                    }
                }
                return self.ranked(f, n, known, expand, None);
            }
            if g == Php
                && let Some(scope) = receiver.strip_suffix("::")
            {
                return (self.php_class_constant(f, n, scope))
                    .unwrap_or_else(|| self.ranked(f, n, known, expand, None));
            }
            if g == Php && receiver.ends_with('\\') {
                // `\TOP` is the constant `TOP` with no namespace before it.
                return (receiver == "\\")
                    .then(|| self.php_constant(f, n))
                    .flatten()
                    .or_else(|| self.php_qualified(f, n, receiver))
                    .unwrap_or_else(|| self.ranked(f, n, known, expand, None));
            }
            if (matches!(
                (g, receiver),
                (Rust, "self" | "Self")
                    | (Python, "self")
                    | (Php, "$this" | "self")
                    | (Java | Cpp, "this")
            ) || g == Php && receiver == "static" && n.role != Role::Call)
                && let Some(owner) = f.owner(n)
            {
                // PHP names a method only in a call, so `self::$count` and
                // `$this->count` are the property beside a method `count()`.
                let hits = f
                    .named(name)
                    .filter(|d| {
                        !d.local
                            && d.owner.as_deref() == Some(owner)
                            && accepts_use(g, n, d.kind)
                            && !(g == Php && n.role != Role::Call && d.kind == Kind::Method)
                    })
                    .map(|d| (f, d))
                    .collect::<Vec<_>>();
                if !hits.is_empty() {
                    // `static::$count` reads the property of the class the
                    // code runs in, which a subclass can redeclare. Without
                    // the whole snapshot, the subclasses are not known.
                    if receiver == "static" {
                        let mut hits = hits;
                        hits.extend(self.php_redeclared(f, n, owner));
                        let badge = if self.unsure(g, name) {
                            Badge::BestMatches
                        } else {
                            Badge::Scoped
                        };
                        return answer(hits, badge);
                    }
                    return answer(hits, Badge::Scoped);
                }
                hint = Some(owner)
            } else {
                let receiver = if family(g) == Typescript {
                    receiver
                } else {
                    receiver.trim_start_matches('$')
                };
                let binding = if g == Python {
                    python::binding(receiver)
                } else {
                    receiver
                };
                let class = f.class_lookup(n, binding);
                let bound = f
                    .named_at(binding, n.byte)
                    .filter(|d| {
                        d.visible_at(n)
                            && class.allows(d.class, &d.scope, f.symbols.names[d.pos as usize].byte)
                    })
                    .min_by_key(|d| d.scope.len());
                hint = bound.and_then(|d| d.hint.as_deref());
                if g == Python {
                    if let Some(imports) = class.modules(f, n, receiver, bound, |i| {
                        self.python_submodule(f, i).is_some()
                    }) && let Some(result) =
                        self.resolve_imports(f, n, Some(receiver), imports, Vec::new(), &mut expand)
                    {
                        return result;
                    }
                } else if family(g) == Typescript
                    && let Some(binding) = bound
                {
                    if let Some(i) = f.require_binding(binding, receiver, n)
                        && i.name.is_empty()
                        && !f
                            .symbols
                            .written_members
                            .contains(&(binding.pos, n.name.clone()))
                        && let Some(result) = self.resolve_imports(
                            f,
                            n,
                            Some(receiver),
                            std::iter::once((f, i)),
                            Vec::new(),
                            &mut expand,
                        )
                    {
                        return result;
                    }
                } else if bound.is_none() && !receiver.is_empty() {
                    if g != CSharp
                        && let Some(result) = self.imported(f, n, Some(receiver), &mut expand)
                    {
                        return result;
                    }
                    if receiver.starts_with(char::is_uppercase) {
                        hint = Some(receiver)
                    }
                }
            }
        } else {
            // The constant an import takes from a namespace is not looked up.
            // No `define` declares it.
            if g == Php && n.role == Role::Read && f.symbols.php_const_imports.contains(name) {
                return self.ranked(f, n, known, expand, None);
            }
            if g == Php
                && let Some(result) = self.php_constant(f, n)
            {
                return result;
            }
            // A name an import statement spells is its module's.
            let spelled = (family(g) == Typescript)
                .then(|| {
                    (f.symbols.imports.iter())
                        .find(|i| i.name == *name && !i.commonjs && i.statement_has(n))
                })
                .flatten();
            if let Some(i) = spelled
                && let Some(result) =
                    self.resolve_imports(f, n, None, [(f, i)].into_iter(), vec![], &mut expand)
            {
                // A package alias may point into this tree through a path map.
                if i.alias != i.name && matches!(result, Answer::Outside { .. }) {
                    return self.rank_candidates(f, n, known, expand, None, true);
                }
                return result;
            }
            if spelled.is_none()
                && let Some(result) = self.lexical(f, n, known, &mut expand)
            {
                return result;
            }
        }
        if let Some(result) = self.cpp_namespace_member(f, n) {
            return result;
        }
        self.ranked(f, n, known, expand, hint)
    }

    /// `self::RATE`, `Tax::RATE` and `Suit::Hearts` name a constant or enum
    /// case of the enclosing class or of the class the qualifier jumps to,
    /// and `Tax::class` the class's own name. A constant the class inherits,
    /// `static::` and `parent::`, and a qualifier that gives a list keep the
    /// list any other member gets. A class outside the repository has its
    /// constants outside too.
    fn php_class_constant<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        scope: &str,
    ) -> Option<Answer<'a>> {
        if &*n.name == "class" {
            return Some(Answer::None);
        }
        let constants = |other: &'a File, class: &str| {
            (other.named(&n.name))
                .filter(|d| d.kind == Kind::Constant && d.owner.as_deref() == Some(class))
                .map(|d| (other, d))
                .collect::<Vec<_>>()
        };
        if scope == "self" {
            let class = f.owner(n)?;
            let hits = constants(f, class);
            return (!hits.is_empty()).then(|| answer(hits, Badge::Scoped));
        }
        let names = &f.symbols.names;
        let q = &names[names.partition_point(|o| o.byte < n.byte).checked_sub(1)?];
        if q.role != Role::Type || !scope.ends_with(&*q.name) {
            return None;
        }
        let target = match self.resolve(f, q, Expansion::Full) {
            Answer::Jump { target, .. } => target,
            outside @ (Answer::Outside { .. } | Answer::External { .. } | Answer::None) => {
                return Some(outside);
            }
            _ => return None,
        };
        let other = &self.files[*self.paths.get(target.path)?];
        let hits = constants(other, &q.name);
        let badge = match std::ptr::eq(f, other) {
            true => Badge::Scoped,
            false => Badge::Resolved,
        };
        (!hits.is_empty()).then(|| answer(hits, badge))
    }

    /// A name that a `define` and another `define` or `const` declare is a
    /// list of them, a `const` of any namespace included. PHP or an extension
    /// may supply the constant instead, and then a `define` in an `if` or a
    /// function does not run. So one is a jump only where it has run (see
    /// `extract::php_define_reach`) and is the only one, or where all are
    /// `define`s and it is alone in the use's file and before the use.
    fn php_constant<'a>(&'a self, f: &'a File, n: &'a Occurrence) -> Option<Answer<'a>> {
        if n.role != Role::Read
            || !accepts_use(Grammar::Php, n, Kind::Constant)
            || own_declaration(f, n).is_some_and(|d| d.kind != Kind::Constant || d.owner.is_some())
        {
            return None;
        }
        let define = |(o, d): &Hit<'a>| {
            let byte = o.symbols.names[d.pos as usize].byte;
            Some((byte, o.symbols.php_defines.get(&byte)?))
        };
        let hits = (self.candidates(f, &n.name))
            .filter(|(_, d)| d.kind == Kind::Constant && d.owner.is_none())
            .collect::<Vec<_>>();
        if !hits.iter().any(|hit| define(hit).is_some()) {
            return None;
        }
        let mut here = hits.iter().filter(|(o, _)| std::ptr::eq(*o, f));
        if let (Some(&hit), None) = (here.next(), here.next())
            && hits.iter().all(|hit| define(hit).is_some())
            && let Some((byte, block)) = define(&hit)
            && byte <= n.byte
            && block.contains(&n.byte)
        {
            return Some(answer(vec![hit], Badge::Scoped));
        }
        if let [(o, d)] = hits[..]
            && define(&hits[0]).is_some_and(|(_, block)| *block != (0..u32::MAX))
        {
            return Some(Answer::Matches {
                badge: Badge::BestMatches,
                targets: vec![o.location(d)],
                truncated: false,
            });
        }
        let badge = match self.unsure(Grammar::Php, &n.name) {
            true => Badge::BestMatches,
            false => Badge::Resolved,
        };
        Some(answer(hits, badge))
    }

    fn lexical<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        known: bool,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<Answer<'a>> {
        use Grammar::*;
        let g = f.symbols.grammar;
        let name = &*n.name;
        let class = f.class_lookup(n, name);
        // The name an import under `global` or `nonlocal` takes is still what
        // that statement imports, never the outer binding.
        if g == Python
            && n.kind == OccurrenceKind::Other
            && let Some(i) =
                (f.symbols.declared_imports.iter()).find(|i| i.imported.contains(&n.byte))
        {
            return self.python_imported(f, n, i);
        }
        // A name on an import line names what that statement imports: the
        // module its path spells up to the name, or the name it takes.
        if g == Python
            && n.kind == OccurrenceKind::Other
            && let Some(path) = reexports::python_import_at(f, n)
        {
            let module = if path.imported.contains(&n.byte) {
                self.python_imported(f, n, path)
            } else {
                let imports = f.symbols.imports.iter().filter(|i| {
                    python::binds(&i.alias, name)
                        && class.import_visible(i, n)
                        && self.binds_path_module(f, n, path, i)
                });
                self.resolve_imports(f, n, None, imports.map(|i| (f, i)), Vec::new(), expand)
            };
            // Outside from the statement itself only means that it found
            // nothing: then the name answers as any other does.
            if !matches!(module, Some(Answer::Outside { line, .. }) if line == Some(path.line)) {
                return module;
            }
        }
        // A declaration's own name is never a use of another declaration. A
        // PHP method or property, a Go field or method, or a Rust method,
        // field, variant, associated item or type parameter skips the lexical
        // and package lookup, which can find a function, class, type, module
        // or import of that name, and gives the list other member
        // declarations give. In Go, Rust, C and C# a function's or method's
        // skips its parameters, as Java's and PHP's do through their scope.
        let own_declaration = own_declaration(f, n);
        if own_declaration
            .is_some_and(|d| matches!(g, Php | Go | Rust) && d.owner.is_some() && !d.local)
        {
            return None;
        }
        if let Some(d) = own_declaration.filter(|d| c_enum_constant(f, d)) {
            return Some(answer(vec![(f, d)], Badge::Scoped));
        }
        // A macro replaces an enum constant of its name from where it is
        // defined, which neither scope says.
        let defined = |d: &Definition| f.symbols.names[d.pos as usize].byte <= n.byte;
        let macro_named = g == C && f.named(name).any(|d| d.kind == Kind::Macro && defined(d));
        let enum_named = g == C
            && (f.named(name))
                .any(|d| c_enum_constant(f, d) && d.scope.contains(&n.byte) && !d.hidden_at(n));
        let own_function = own_declaration.is_some_and(|d| {
            matches!(g, Go | Rust | C | CSharp) && matches!(d.kind, Kind::Function | Kind::Method)
        });
        let mut scoped = Vec::new();
        let mut possible = Vec::new();
        // What a namespace of this name can be merged with.
        let mut others = None;
        let mut depth = usize::MAX;
        // Inside a closure that captures `$x` with `use ($x)` and also assigns
        // it, a read can mean either value. So its assignments add to what
        // the capture names instead of hiding it.
        let mut recaptured = Vec::new();
        // Every other declaration of the name is skipped below.
        for d in f.named_at(name, n.byte) {
            let byte = f.symbols.names[d.pos as usize].byte;
            let own = byte == n.byte;
            if own_function && d.kind == Kind::Parameter
                || macro_named && c_enum_constant(f, d)
                || enum_named && d.kind == Kind::Macro && !defined(d)
            {
                continue;
            }
            // A Go case variable is declared before its scope begins.
            // A TypeScript type parameter's name is not a use of its list, and
            // an inferred one is declared before its true branch.
            if d.js_member
                || own
                    && (g == Go && !d.scope.contains(&n.byte)
                        || d.type_parameter && family(g) == Typescript && byte < d.uncertain_from)
            {
                if own {
                    return Some(answer(vec![(f, d)], Badge::Scoped));
                }
                continue;
            }
            // A namespace merged with a declaration of its name adds to it.
            if family(g) == Typescript
                && d.kind == Kind::Module
                && others
                    .get_or_insert_with(|| {
                        (f.named(name))
                            .filter(|e| {
                                e.kind != Kind::Module
                                    && e.scope.contains(&n.byte)
                                    && accepts_definition(f, n, e)
                            })
                            .collect::<Vec<_>>()
                    })
                    .iter()
                    .any(|e| e.owner == d.owner)
            {
                continue;
            }
            // A TypeScript type alias or interface cannot supply a runtime constructor.
            if family(g) == Typescript
                && n.role == Role::Call
                && d.kind == Kind::Type
                && !d.js_value_name
            {
                continue;
            }
            if g == CSharp && (!d.local || cs::outside_primary(f, n, d)) {
                continue;
            }
            if !(d.scope.contains(&n.byte) || matches!(g, Python | CSharp) && own)
                || (d.hidden_at(n) && !own)
                // A closure's `use ($x)` does not see the closure's own `$x`.
                || g == Php && n.body_start > 0 && d.scope.start >= n.body_start
                || d.type_parameter
                    && (f.symbols.python_defaults.iter())
                        .any(|(r, item)| r.contains(&n.byte) && *item == d.scope.start)
                // Range variables become visible after their declaration clause.
                || g == CSharp && byte < d.scope.start && f.symbols.csharp.excluded_by_join(byte, n.byte)
                // A class binding the same name sends lookups in its body past
                // function scopes, but a declaration's own name is not a lookup.
                || !own && !class.allows(d.class, &d.scope, byte)
                || !accepts_definition(f, n, d)
            {
                continue;
            }
            if !d.local
                && d.owner.is_some()
                && d.class.is_none()
                && !c_enum_constant(f, d)
                // A JavaScript or TypeScript block names bare what it declares,
                // such as a namespace's members or a class's type parameters.
                && family(g) != Typescript
                && (d.owner.as_deref() != f.owner(n) || matches!(g, Rust | Go | Python | Php))
            {
                continue;
            }
            if n.byte >= d.uncertain_from && !(family(g) == Typescript && d.type_parameter) {
                possible.push((f, d));
                continue;
            }
            if g == Php
                && !f.symbols.php_captures.is_empty()
                && (f.symbols.php_captures).contains(&(d.scope.start, n.name.clone()))
            {
                recaptured.push((f, d));
                continue;
            }
            if d.scope.len() < depth {
                // A conditional class assignment can still fall back to a global.
                if !class.conditional(d.class, byte, n) {
                    scoped.clear();
                }
                depth = d.scope.len()
            }
            if d.scope.len() == depth {
                if (d.hidden.end..d.suite_end).contains(&n.byte) {
                    scoped.clear();
                }
                scoped.push((f, d))
            }
        }
        recaptured.retain(|(_, d)| d.scope.len() < depth);
        scoped.extend(recaptured);
        // Alone, a class's type parameter is no answer for a value.
        if family(g) == Typescript
            && n.role != Role::Type
            && scoped
                .iter()
                .all(|(_, d)| d.type_parameter && d.owner.is_some())
        {
            scoped.clear();
        }
        // A record component's name is also its accessor's, and each
        // declaration's own name names itself.
        if g == Java
            && scoped.iter().any(|(_, d)| d.java_component)
            && let Some(&own) = scoped
                .iter()
                .find(|(_, d)| f.symbols.names[d.pos as usize].byte == n.byte)
        {
            scoped = vec![own];
        }
        // A C++ namespace's or class's declaration names itself, never an
        // outer namesake that lookup reaches instead.
        if let Some(d) = own_declaration.filter(|d| {
            !d.local && (d.owner.as_ref()).is_some_and(|w| f.symbols.cpp.scopes.contains_key(w))
        }) && !scoped.is_empty()
            && !scoped.iter().any(|(_, s)| std::ptr::eq(*s, d))
        {
            return Some(answer(vec![(f, d)], Badge::Scoped));
        }
        if !possible.is_empty() {
            possible.retain(|(_, d)| d.scope.len() <= depth);
            if !possible.is_empty() {
                possible.extend(scoped);
                return Some(answer(possible, Badge::BestMatches));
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
        if g == CSharp {
            // An inner parameter can shadow value, a primary-constructor one
            // cannot. Otherwise the implicit binding has no declaration span
            // and hides same-named members.
            if (name == "field" || name == "value" && scoped.iter().all(|(f, d)| cs::primary(f, d)))
                && f.symbols
                    .csharp
                    .implicit_accessors
                    .binary_search(&n.byte)
                    .is_ok()
            {
                return Some(Answer::None);
            }
            if let [hit] = scoped[..]
                && let Some(member) = self.csharp_member_over(f, n, hit)
            {
                return Some(member);
            }
            if scoped.is_empty() {
                return self.csharp_definitions(f, n);
            }
        }
        let shared = matches!(g, Go | Java | Php);
        if family(g) == Typescript
            && let [(_, d)] = scoped[..]
            && let Some(i) = f.require_binding(d, name, n)
        {
            if !i.module.starts_with('.') {
                return self.resolve_imports(
                    f,
                    n,
                    None,
                    std::iter::once((f, i)),
                    Vec::new(),
                    expand,
                );
            }
            if let Some(result) = self.required(f, i, i.required_name()) {
                return Some(result);
            }
        }
        let conditional = scoped
            .iter()
            .any(|(_, d)| class.conditional(d.class, f.symbols.names[d.pos as usize].byte, n));
        // A block use or Python import binds the alias even when its target
        // is unknown. A conditional class binding may still fall back to
        // a module definition or import.
        if matches!(g, Rust | Python) {
            let imports = f.symbols.imports.iter().filter(|i| match g {
                Rust => i.alias == name && i.local && i.visible_at(n),
                _ => python::binds(&i.alias, name) && class.import_visible(i, n),
            });
            if let Some(inner) = imports.clone().min_by_key(|i| i.scope.len())
                && (inner.scope.len() < depth
                    || g == Python
                        && n.kind != OccurrenceKind::Definition
                        && (inner.scope.len() == depth || conditional))
            {
                let fallback = inner.class.is_some()
                    && imports
                        .clone()
                        .any(|i| i.scope == inner.scope && class.conditional(i.class, i.byte, n));
                if inner.scope.len() < depth && !fallback {
                    scoped.clear();
                }
                let imports =
                    imports.filter(|i| i.scope == inner.scope || fallback && i.scope.start == 0);
                return self.resolve_imports(f, n, None, imports.map(|i| (f, i)), scoped, expand);
            }
        }
        // In an expression, a C++ class or namespace variable or function
        // hides a global one of the same name inside the namespace and in
        // the class's out-of-line function bodies.
        let value = |d: &Definition| {
            !d.local
                && matches!(
                    d.kind,
                    Kind::Variable
                        | Kind::Field
                        | Kind::Constant
                        | Kind::Function
                        | Kind::Method
                        | Kind::Declaration
                )
        };
        if g == Cpp
            && n.kind != OccurrenceKind::Definition
            && matches!(n.role, Role::Read | Role::Call)
            && !scoped.is_empty()
            && scoped.iter().all(|(_, d)| value(d) && d.owner.is_none())
        {
            let cpp = &f.symbols.cpp;
            let named = f
                .named(name)
                .filter(|d| d.owner.is_some() && f.symbols.names[d.pos as usize].byte < n.byte);
            let named = named.collect::<Vec<_>>();
            for owner in f.cpp_owners(n) {
                // A name for two classes or namespaces, such as a::detail and
                // b::detail, or for one declared in another file.
                let Some(Some((scope, namespace))) = cpp.scopes.get(owner) else {
                    break;
                };
                // Argument-dependent lookup can find a function in the
                // namespace of an argument instead.
                if *namespace && cpp.calls.contains(&n.byte) {
                    break;
                }
                let members = named
                    .iter()
                    .filter(|d| {
                        let byte = f.symbols.names[d.pos as usize].byte;
                        let friend = cpp.friends.partition_point(|r| r.start <= byte);
                        // Declared in the scope itself: not in an unnamed
                        // struct inside it, and not as a friend.
                        d.owner.as_deref() == Some(owner)
                            && d.scope == *scope
                            && value(d)
                            && accepts(g, n.role, d.kind)
                            && !friend
                                .checked_sub(1)
                                .is_some_and(|i| cpp.friends[i].contains(&byte))
                    })
                    .copied()
                    .map(|d| (f, d))
                    .collect::<Vec<_>>();
                if !members.is_empty() {
                    return Some(answer(members, Badge::Scoped));
                }
            }
        }
        if g == Python
            && n.kind != OccurrenceKind::Definition
            && let Some(star) = self.python_star_answer(f, n, &scoped)
        {
            return Some(star);
        }
        if !scoped.is_empty()
            && (!shared
                || scoped
                    .iter()
                    .any(|(_, d)| d.local || n.role == Role::Qualifier && d.kind == Kind::Field))
        {
            return Some(answer(
                scoped,
                if conditional {
                    Badge::BestMatches
                } else {
                    Badge::Scoped
                },
            ));
        }
        // A single-type import binds the simple name even if its target is
        // missing. Neither a sibling nor a wildcard can fill in for it. A PHP
        // `use function` binds a called name the same way.
        let call = g == Php && n.role == Role::Call;
        if matches!(g, Java | Php)
            && (call || matches!(n.role, Role::Type | Role::Qualifier))
            && scoped.is_empty()
        {
            let mut explicit = f
                .symbols
                .imports
                .iter()
                .filter(|i| {
                    i.scope.contains(&n.byte)
                        && i.function == call
                        && (i.alias == name || g == Php && i.alias.eq_ignore_ascii_case(name))
                })
                .map(|i| (f, i))
                .peekable();
            if explicit.peek().is_some() {
                return self.resolve_imports(f, n, None, explicit, scoped, expand);
            }
        }
        if shared && known {
            for (other, d) in self.package_candidates(f, name) {
                if !std::ptr::eq(other, f)
                    && package(f, other)
                    && accepts_definition(f, n, d)
                    && d.owner.is_none()
                    // Another file cannot name an anonymous struct's field.
                    && !(n.role == Role::Member && d.kind == Kind::Field)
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
                    if self.unsure_unqualified(f, name) {
                        Badge::BestMatches
                    } else {
                        badge
                    },
                ));
            }
        }
        // Python imports already competed with local bindings above. Retrying
        // without those visibility checks would resurrect deleted names. No
        // import is a label.
        if g == Python || n.role == Role::Label {
            return None;
        }
        let imported = self.imported(f, n, None, expand);
        // A Java declaration's own name, such as a for-each variable's
        // before its scope, names that declaration and never an import.
        if g == Java
            && let Some(own) = f
                .named(name)
                .find(|d| f.symbols.names[d.pos as usize].byte == n.byte)
            && let Some(other) = &imported
            && !matches!(other, Answer::Jump { target, .. }
                if target.path == f.path && target.span == f.location(own).span)
        {
            return Some(answer(vec![(f, own)], Badge::Scoped));
        }
        imported
    }

    /// The properties named like `n` in classes that extend `owner`, directly
    /// or through others. Only the declarations of that name and the classes
    /// on the way up are read.
    fn php_redeclared<'a>(&'a self, f: &'a File, n: &Occurrence, owner: &str) -> Vec<Hit<'a>> {
        (self.candidates(f, &n.name))
            .filter(|(_, d)| {
                d.kind == Kind::Field
                    && (d.owner.as_deref())
                        .is_some_and(|o| o != owner && self.php_extends(f, o, owner))
            })
            .collect()
    }

    /// Whether `class` extends `base`, read from the `extends` on each class's
    /// declaration line.
    fn php_extends(&self, f: &File, class: &str, base: &str) -> bool {
        let mut class = class;
        for _ in 0..16 {
            let mut parent = None;
            for (_, d) in self
                .candidates(f, class)
                .filter(|(_, d)| d.kind == Kind::Type)
            {
                let mut words = d.signature.split_whitespace();
                if let Some(name) = words.by_ref().find(|w| *w == "extends").and(words.next()) {
                    let name = name.trim_end_matches('{').rsplit('\\').next().unwrap_or("");
                    if name.eq_ignore_ascii_case(base) {
                        return true;
                    }
                    parent = Some(name);
                }
            }
            match parent {
                Some(p) if !p.is_empty() => class = p,
                _ => return false,
            }
        }
        false
    }

    /// PHP's `\\App\\User`, `Models\\User` after `use App\\Models` and
    /// `namespace\\User` name a declaration in that namespace. With none in
    /// the repository the name keeps the list.
    fn php_qualified<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        prefix: &str,
    ) -> Option<Answer<'a>> {
        let path = prefix.trim_end_matches('\\');
        let here = &*f.symbols.package;
        let namespace = if let Some(path) = path.strip_prefix('\\') {
            path.to_owned()
        } else if here == "?" {
            // A file with several namespaces has none of its own.
            return None;
        } else {
            let (first, rest) = path
                .split_once('\\')
                .map_or((path, None), |(a, b)| (a, Some(b)));
            let base = if first.eq_ignore_ascii_case("namespace") {
                here.to_owned()
            } else if let Some(i) = f.symbols.imports.iter().find(|i| {
                !i.function && i.scope.contains(&n.byte) && i.alias.eq_ignore_ascii_case(first)
            }) {
                [&*i.module, &*i.name].join("\\")
            } else {
                [here, first].join("\\")
            };
            let base = base.trim_start_matches('\\');
            rest.map_or(base.to_owned(), |rest| format!("{base}\\{rest}"))
        };
        self.depends_on(Grammar::Php, &namespace);
        let hits = (self.candidates(f, &n.name))
            .filter(|(other, d)| {
                other.symbols.package == namespace
                    && d.owner.is_none()
                    && !matches!(d.kind, Kind::Variable | Kind::Parameter)
                    && accepts_definition(f, n, d)
            })
            .collect::<Vec<_>>();
        let badge = match hits.iter().all(|(other, _)| std::ptr::eq(*other, f)) {
            _ if self.unsure(f.symbols.grammar, &n.name) => Badge::BestMatches,
            true => Badge::Scoped,
            false => Badge::Resolved,
        };
        (!hits.is_empty()).then(|| answer(hits, badge))
    }

    fn ranked<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        known: bool,
        expand: Expansion<'a, '_>,
        hint: Option<&'a str>,
    ) -> Answer<'a> {
        self.rank_candidates(f, n, known, expand, hint, false)
    }

    fn rank_candidates<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        known: bool,
        mut expand: Expansion<'a, '_>,
        hint: Option<&'a str>,
        unplaced_import: bool,
    ) -> Answer<'a> {
        let g = f.symbols.grammar;
        let name = &*n.name;
        // Local method replacements aren't in the snapshot name index.
        // Offer them alongside the module's exports only in their scope.
        let js = (family(g) == Grammar::Typescript && n.receiver.is_some())
            .then(|| f.named(name))
            .into_iter()
            .flatten()
            .filter(|d| {
                d.local
                    && d.js_member
                    && d.scope.contains(&n.byte)
                    && f.symbols.names[d.pos as usize].receiver == n.receiver
            });
        // So is a C enum constant in a block of the file, which an `#if` or a
        // misread can leave a use outside of.
        let c = (g == Grammar::C)
            .then(|| f.named(name))
            .into_iter()
            .flatten();
        let mut replacements = js
            .chain(c.filter(|d| d.local && c_enum_constant(f, d)))
            .peekable();
        // An enum member is named only through its enum.
        // A local value hiding Color also rules out Color.Red in a list.
        let shadow = n
            .receiver
            .as_deref()
            .filter(|root| self.ts_enums.contains(*root))
            .and_then(|root| {
                f.named(root)
                    .filter(|d| d.visible_at(n))
                    .min_by_key(|d| d.scope.len())
            })
            .filter(|d| matches!(d.kind, Kind::Variable | Kind::Parameter));
        let bare_enum = |d: &Definition| typescript::enum_member(d) && n.receiver.is_none();
        let known = known
            && (g != Grammar::Rust
                || self
                    .candidates(f, name)
                    .any(|(o, d)| !trait_type_hidden(f, n, o, d)));
        if !known && replacements.peek().is_none() {
            if g == Grammar::Rust
                && !self.unsure(g, name)
                && let Some(key) = self.rust_method(f, n, &mut expand)
            {
                return Answer::Outside {
                    path: None,
                    line: None,
                    statement: "Rust standard library",
                    reference: Some(key),
                };
            }
            // A star import can supply the name instead.
            return if !(self.unsure_unqualified(f, name)
                || g == Grammar::Python && self.python_star_may_supply(f, n))
                && let Some(key) = builtin(f, n)
            {
                Answer::Outside {
                    path: None,
                    line: None,
                    statement: "Language built-in",
                    reference: Some(key),
                }
            } else {
                Answer::None
            };
        }
        let page = match expand {
            Expansion::Names => return Answer::NameOnly,
            Expansion::Full => None,
            Expansion::Page(lists) => {
                // Visible JS writes are position-specific.
                let scope = (unplaced_import || shadow.is_some() || replacements.peek().is_some())
                    .then_some(n.byte);
                let key = RankKey {
                    path: &f.path,
                    name,
                    role: n.role,
                    declares: g == Grammar::Go && n.kind == OccurrenceKind::Definition,
                    // Beyond this its text does not matter below, except
                    // where `scope` tells the uses apart.
                    receiver: n.receiver.as_deref().map(|r| match r {
                        "" | "this" => r,
                        _ if g == Grammar::Php && r.ends_with([':', '\\']) => ":",
                        _ => ".",
                    }),
                    qualified: n.qualified,
                    csharp: (g == Grammar::CSharp).then(|| {
                        let own = &f.symbols.csharp;
                        (own.arity(n.byte), &*own.scope(n.byte).namespace)
                    }),
                    scope,
                };
                Some((&mut lists.answers, lists.ranked.entry(key)))
            }
        };
        let find = || {
            let mut hits = self
                .candidates(f, name)
                .chain(replacements.map(|d| (f, d)))
                .filter(|(other, d)| {
                    accepts_use(g, n, d.kind)
                    // An unrelated namespace or abstract class introduced by
                    // TypeScript member lookup cannot establish a package export.
                    && !(unplaced_import && (d.kind == Kind::Module || d.js_abstract_class))
                    && !bare_enum(d)
                    && !go_bare_field(f, n, d)
                    && !trait_type_hidden(f, n, other, d)
                    && (g != Grammar::CSharp || other.cs_accepts(d, f.symbols.csharp.arity(n.byte)))
                })
                .collect::<Vec<_>>();
            if let Some(binding) = shadow
                && hits
                    .iter()
                    .any(|(_, d)| typescript::enum_member(d) && d.owner == n.receiver)
            {
                hits.retain(|(o, d)| {
                    !typescript::enum_member(d)
                        && (!binding.js_inline_object
                            || std::ptr::eq(*o, f)
                                && binding
                                    .scope
                                    .contains(&o.symbols.names[d.pos as usize].byte))
                });
            }
            merge_namespaces(&mut hits);
            hits
        };
        let js_member = family(g) == Grammar::Typescript
            && n.receiver.as_deref().is_some_and(|r| !r.is_empty());
        // What the order takes from the file. A file's hits follow each other.
        let near = |other: &File| {
            (
                Reverse(directory(&other.path) == directory(&f.path)),
                Reverse(package(f, other)),
                Reverse(
                    (other.path.split('/').zip(f.path.split('/')))
                        .take_while(|(a, b)| a == b)
                        .count(),
                ),
            )
        };
        let mut last = None;
        let mut key = |hint: Option<&str>, (other, d): Hit<'a>| {
            let (same_dir, same_package, common) = match last {
                Some((file, near)) if std::ptr::eq(file, other) => near,
                _ => last.insert((other, near(other))).1,
            };
            (
                // Keep a visible replacement and possible module sources
                // ahead of unrelated methods when the list is capped.
                Reverse((
                    js_member && other.path == f.path,
                    js_member && n.receiver.as_deref() != Some("this") && d.exported,
                )),
                Reverse(hint.is_some() && d.owner.as_deref() == hint),
                Reverse(
                    n.receiver.is_some()
                        && n.role != Role::Key
                        && !n.qualified
                        && matches!(d.kind, Kind::Method | Kind::Field),
                ),
                Reverse(n.qualified && d.kind == Kind::Function),
                Reverse(matches!(
                    (n.role, d.kind),
                    (Role::Call, Kind::Function | Kind::Method) | (Role::Type, Kind::Type)
                )),
                Reverse(other.path == f.path),
                same_dir,
                if g == Grammar::CSharp {
                    let here = &f.symbols.csharp.scope(n.byte).namespace;
                    Reverse(*here == other.cs_scope(d).namespace)
                } else {
                    same_package
                },
                common,
                Reverse(other.changed),
                &other.path,
                d.pos,
            )
        };
        // A list shows its first entries, so only those are put in order. One
        // more says that there are others.
        let mut first = |hint: Option<&str>, hits: Vec<Hit<'a>>| {
            let mut keyed: Vec<_> = hits.into_iter().map(|hit| (key(hint, hit), hit)).collect();
            if keyed.len() > LIMIT + 1 {
                keyed.select_nth_unstable_by(LIMIT, |a, b| a.0.cmp(&b.0));
                keyed.truncate(LIMIT + 1);
            }
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            keyed.into_iter().map(|(_, hit)| hit).collect::<Vec<_>>()
        };
        let rank = || {
            let all = find();
            let list = first(None, all.clone());
            let owned = None;
            Ranked {
                all,
                first: (list, None),
                owned,
            }
        };
        let mut own;
        let (ranked, answers) = match page {
            Some((answers, entry)) => (entry.or_insert_with(rank), Some(answers)),
            None => {
                own = rank();
                (&mut own, None)
            }
        };
        if ranked.all.is_empty() {
            return Answer::None;
        }
        // The members of the hinted type go first and the others keep their
        // order, so those that fit are in the list without a hint.
        let members = hint.and_then(|hint| {
            let owned = ranked.owned.get_or_insert_with(|| {
                let mut owned = HashMap::<_, (Vec<_>, _)>::new();
                for &(other, d) in &ranked.all {
                    if let Some(owner) = d.owner.as_deref() {
                        owned.entry(owner).or_default().0.push((other, d));
                    }
                }
                owned
            });
            owned.get_mut(hint)
        });
        let (base, base_id) = &mut ranked.first;
        let (members, id) = match members {
            Some((members, id)) => (&members[..], id),
            None => (&[][..], base_id),
        };
        if let Some(id) = *id {
            return Answer::Candidates { id };
        }
        let mut hits = base.clone();
        if !members.is_empty() {
            // Files with the same content share their definitions.
            let new =
                |m: &&Hit| !(base.iter()).any(|h| std::ptr::eq(h.0, m.0) && std::ptr::eq(h.1, m.1));
            hits.extend(members.iter().filter(new));
            hits = first(hint, hits);
        }
        let choices = answer(hits, Badge::BestMatches);
        let Some(answers) = answers else {
            return choices;
        };
        answers.push(choices);
        *id = Some(answers.len() - 1);
        Answer::Candidates {
            id: answers.len() - 1,
        }
    }

    /// Whether a use leads to the declaration at `to` and nowhere else.
    fn jumps_to(&self, f: &File, n: &Occurrence, to: Option<&Location<'_>>) -> bool {
        match self.resolve(f, n, Expansion::Names) {
            Answer::Jump { target, .. } => {
                to.is_some_and(|to| (to.path, to.span) == (target.path, target.span))
            }
            _ => false,
        }
    }

    pub fn references(&self, path: &str, line: u32, column: u32, offset: usize) -> Answer<'_> {
        self.references_in(path, line, column, offset, |_, _| true)
    }

    /// The uses that `keep` accepts, such as those in the files a partial
    /// SCIP export does not cover.
    pub fn references_in(
        &self,
        path: &str,
        line: u32,
        column: u32,
        offset: usize,
        keep: impl Fn(&str, Span) -> bool,
    ) -> Answer<'_> {
        let Some((file, at)) = self.at(path, line, column).filter(|(f, n)| !blank(f, n)) else {
            return Answer::None;
        };
        // A local binding can only be used in its own lexical region.
        // Keep unknown receivers syntactic rather than treating them as locals.
        let answer = self.resolve(file, at, Expansion::Names);
        // The name an import binds is known only in its file.
        let import = go_import_line(file, &answer);
        let target = match answer {
            Answer::Jump { target, .. } => Some(target),
            _ => None,
        };
        // From a use that reaches a namespace member, the uses are those its
        // own declaration lists.
        let namespace = self.cpp_namespace_member(file, at).is_some();
        let local = target.as_ref().and_then(|t| {
            file.named(&at.name).find(|d| {
                d.local
                    && !typescript::namespace_export(file, d)
                    && t.path == file.path
                    && file.symbols.names[d.pos as usize].span.line == t.span.line
                    && file.symbols.names[d.pos as usize].span.columns == t.span.columns
            })
        });
        // The declaration's uses under another spelling, through a renamed
        // import. From a use of such an alias, its own uses are added too.
        let declaration = target
            .as_ref()
            .filter(|t| local.is_none() && t.kind.is_some());
        let declaration = declaration
            .and_then(|t| Some((t, &self.at(t.path, t.span.line, t.span.columns[0])?.1.name)));
        let reverse = declaration.filter(|(_, name)| {
            **name != at.name
                && (file.symbols.imports.iter()).any(|i| i.alias == *at.name && i.visible_at(at))
        });
        let mut targets = Vec::new();
        let mut skip = offset;
        for changed in [true, false] {
            let spelled = self.references.get(&at.name).into_iter().flatten().copied();
            let declared = reverse.and_then(|(_, name)| self.references.get(name));
            // Collected only once a page reaches them.
            let aliases = declaration.into_iter().flat_map(|(t, name)| {
                let sites = self.aliases(file, name, t, changed).into_iter();
                sites.filter(|&(id, pos)| {
                    self.files[id as usize].symbols.names[pos as usize].name != at.name
                })
            });
            let declared = declared.into_iter().flatten().copied();
            for (id, pos) in spelled.chain(declared).chain(aliases) {
                let f = &self.files[id as usize];
                let site = &f.symbols.names[pos as usize];
                if f.changed != changed || !compatible(file, f) || !keep(&f.path, site.span) {
                    continue;
                }
                if import.is_some()
                    && (f.path != file.path
                        || import != go_import_line(f, &self.resolve(f, site, Expansion::Names)))
                {
                    continue;
                }
                if local.is_none()
                    && !namespace
                    && target.as_ref().and_then(|t| t.kind).is_some_and(|kind| {
                        // An assignment can declare a Python type alias. Resolving
                        // its import must keep uses in annotations. A TypeScript
                        // enum member is both a value and a type.
                        let g = f.symbols.grammar;
                        let accepted = matches!(
                            (family(g), site.role, kind),
                            (Grammar::Python, Role::Type, Kind::Variable)
                                | (Grammar::Typescript, Role::Type, Kind::Constant)
                        ) || accepts_use(g, site, kind)
                            || go_value_as_type(g, site, kind)
                                && self.jumps_to(f, site, target.as_ref());
                        !accepted
                    })
                {
                    continue;
                }
                // A Go type switch variable has one definition per case.
                if let Some(d) = local
                    && !cs::primary_use(self, file, d, f, site)
                    && (f.path != file.path
                        || !accepts_definition(f, site, d)
                        || site.receiver.is_some() && site.role != Role::Key
                        || !file
                            .named(&at.name)
                            .any(|other| other.pos == d.pos && other.visible_at(site))
                        // A member can hide a C# primary-constructor parameter.
                        || cs::primary(file, d) && !self.resolves_to(file, site, d))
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
                    excerpt: None,
                    documentation: None,
                    documentation_lines: None,
                    container: None,
                    skipped: false,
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

    /// The uses of the declaration `t`, named `name`, through a renamed import
    /// in the files whose `changed` matches. Include unresolved CommonJS
    /// members under an exported key in the syntactic list. A Python import
    /// can list the declaration alongside a competing submodule.
    fn aliases(&self, from: &File, name: &str, t: &Location, changed: bool) -> Vec<(u32, u32)> {
        // An exported object key is also a spelling of its declaration.
        // Like the declaration name, keep syntactic member uses where the
        // receiver is unknown, but exclude jumps to a different declaration.
        let mut keys = HashSet::new();
        for (id, f) in self.files.iter().enumerate() {
            for key in f.symbols.commonjs.keys().filter(|k| k.as_ref() != name) {
                if let Some(target) = self.commonjs_target(id, key, exports::JS_DEPTH)
                    && target.path == t.path
                    && target.span == t.span
                {
                    keys.insert(&**key);
                }
            }
        }
        let js = family(from.symbols.grammar) == Grammar::Typescript;
        let mut bound = Vec::new();
        for (id, f) in self.files.iter().enumerate() {
            if f.changed != changed || !compatible(from, f) {
                continue;
            }
            for i in f.symbols.imports.iter().filter(|i| i.alias != name) {
                if i.name == name
                    // C# `using Alias = N.Work;`
                    || i.name == "alias" && i.module.rsplit('.').next() == Some(name)
                    || i.commonjs
                    || i.name == "default" && family(f.symbols.grammar) == Grammar::Typescript
                    || keys.contains(&*i.name)
                {
                    bound.push((&*i.alias, id as u32));
                }
            }
        }
        bound.sort_unstable();
        let mut spellings = keys.iter().copied().collect::<Vec<_>>();
        spellings.extend(bound.iter().map(|&(alias, _)| alias));
        spellings.sort_unstable();
        spellings.dedup();
        let mut sites = Vec::new();
        for alias in spellings {
            for &(id, pos) in self.references.get(alias).into_iter().flatten() {
                let f = &self.files[id as usize];
                // Only JavaScript follows an alias past the file that binds it.
                if !js && bound.binary_search(&(alias, id)).is_err() {
                    continue;
                }
                let site = &f.symbols.names[pos as usize];
                let member = keys.contains(alias)
                    && f.symbols
                        .imports
                        .iter()
                        .any(|i| Some(i.alias.as_str()) == site.receiver.as_deref());
                let same = |u: &Location| u.path == t.path && u.span == t.span;
                if match self.resolve(f, site, Expansion::Names) {
                    Answer::Jump { target, .. } => same(&target),
                    Answer::Matches { targets, .. } if f.symbols.grammar == Grammar::Python => {
                        // A name another import takes is not a use of this alias.
                        reexports::python_import_at(f, site).is_none() && targets.iter().any(same)
                    }
                    _ => member,
                } {
                    sites.push((id, pos));
                }
            }
        }
        sites
    }
}
