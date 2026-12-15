mod builtins;
mod cs;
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
    same_package(a, b, &a.symbols.package, &b.symbols.package)
}

// Normalizing a package for type lookup must not reorder the fallback
// list for unrelated names or push a previous match past the cutoff.
fn package_spelling(file: &File) -> &str {
    file.symbols
        .java
        .as_ref()
        .and_then(|j| j.package_spelling.as_deref())
        .unwrap_or(&file.symbols.package)
}

fn same_package(a: &File, b: &File, namespace: &str, other: &str) -> bool {
    use Grammar::*;
    namespace != "?"
        && namespace == other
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
            documentation: d.documentation.as_ref().map(|doc| &*doc.plain),
            documentation_lines: d
                .documentation
                .as_ref()
                .and_then(|doc| doc.lines.as_deref()),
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
    pub(super) fn scoped<'a>(
        &'a self,
        name: &str,
        byte: u32,
    ) -> impl Iterator<Item = &'a Definition> + use<'a> {
        let defs = self
            .symbols
            .definitions
            .get(name)
            .map_or(&[][..], Vec::as_slice);
        let (first, second) = match &self.symbols.java {
            Some(java) => java.in_scope(defs, byte),
            None => (defs, &[][..]),
        };
        first.iter().chain(second)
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
        // The symbol walk visits containing declarations in source order.
        let containers = &self.symbols.containers;
        let end = containers.partition_point(|(r, _)| r.start <= n.byte);
        containers[..end]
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
    // In Java, `int count = count();` invokes a method even though the
    // local already binds values. An incomplete index offers nonlocals
    // only as candidates, so keep their usual order and membership.
    fn accepts_binding(&self, g: Grammar, n: &Occurrence, d: &Definition) -> bool {
        if g == Grammar::Java
            && n.role == Role::Call
            && n.receiver.is_none()
            && (d.local || !self.incomplete)
        {
            // Anonymous class methods can be recorded as local functions.
            matches!(d.kind, Kind::Method | Kind::Function)
        } else {
            accepts(n.role, d.kind)
        }
    }

    fn defining_files<'a>(
        &'a self,
        file: &'a File,
        name: &'a str,
    ) -> impl Iterator<Item = &'a File> {
        self.definitions
            .get(&family(file.symbols.grammar))
            .and_then(|by_name| by_name.get(name))
            .into_iter()
            .flatten()
            .map(|&id| &self.files[id])
    }

    fn candidates<'a>(&'a self, file: &'a File, name: &'a str) -> impl Iterator<Item = Hit<'a>> {
        self.defining_files(file, name)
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
            if g == Java
                && n.role == Role::Call
                && let Some((owner, method)) = self.java_method(f, n, receiver)
            {
                return Answer::Jump {
                    badge: if std::ptr::eq(f, owner) {
                        Badge::Scoped
                    } else {
                        Badge::Resolved
                    },
                    target: owner.location(method),
                };
            }
            if g == CSharp && (n.qualified || receiver == "this") {
                return self
                    .csharp_definitions(f, n)
                    .unwrap_or_else(|| self.ranked(f, n, known, expand, Some(receiver)));
            }
            if family(g) == Typescript && receiver == "this" {
                if let Some(identity) = f.symbols.js_this.get(&n.byte)
                    && let Some(class) = identity.class
                {
                    let hits = f
                        .named(name)
                        .filter(|d| {
                            let site = &f.symbols.names[d.pos as usize];
                            d.js_member
                                && f.symbols.js_this.get(&site.byte) == Some(identity)
                                && accepts(n.role, d.kind)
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
                        && (self.incomplete
                            || self.js_instance_properties.contains(&key)
                            || self.js_instance_properties.contains(&None));
                    if !hits.is_empty() && !written && !inherited {
                        return answer(hits, Badge::Scoped);
                    }
                }
                return self.ranked(f, n, known, expand, None);
            }
            if matches!(
                (g, receiver),
                (Rust, "self" | "Self")
                    | (Python, "self")
                    | (Php, "$this" | "self")
                    | (Java | Cpp, "this")
            ) && let Some(owner) = f.owner(n)
            {
                let hits = f
                    .named(name)
                    .filter(|d| {
                        !d.local && d.owner.as_deref() == Some(owner) && accepts(n.role, d.kind)
                    })
                    .map(|d| (f, d))
                    .collect::<Vec<_>>();
                if g == Java
                    && match hits.as_slice() {
                        [] => false,
                        [(_, d)] => !f.java_this_target(n, d),
                        _ => f
                            .java_local_members(&n.name)
                            .any(|d| f.java_this_member(n, d)),
                    }
                {
                    return self.ranked(f, n, known, expand, Some(owner));
                }
                if !hits.is_empty() {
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
                    .scoped(binding, n.byte)
                    .filter(|d| {
                        d.visible_at(n)
                            && class.allows(d.class, &d.scope, f.symbols.names[d.pos as usize].byte)
                    })
                    .min_by_key(|d| d.scope.len());
                hint = bound.and_then(|d| d.hint.as_deref());
                if g == Python {
                    if let Some(imports) = class.modules(f, n, receiver, bound)
                        && let Some(result) =
                            self.resolve_imports(f, n, Some(receiver), imports, Vec::new())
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
                        )
                    {
                        return result;
                    }
                } else if bound.is_none() && !receiver.is_empty() {
                    if g != CSharp
                        && let Some(result) = self.imported(f, n, Some(receiver))
                    {
                        return result;
                    }
                    if receiver.starts_with(char::is_uppercase) {
                        hint = Some(receiver)
                    }
                }
            }
        } else if let Some(result) = self.lexical(f, n, known) {
            // A type parameter or inherited member can hide a package
            // sibling or import. Check the proposed target, since a type
            // can also occur as a qualifier or an annotation name.
            if g == Java
                && n.kind == OccurrenceKind::Reference
                && let Answer::Jump { target, .. } = &result
                && target.kind == Some(Kind::Type)
                && (target.path != f.path || target.container.is_none())
                && self.java_type_may_be_hidden(f, n)
            {
                return self.ranked(f, n, known, expand, None);
            }
            return result;
        }
        self.ranked(f, n, known, expand, hint)
    }

    // In View.draw(), View.x or View::draw, a field can hide a type.
    // Keep the ordinary candidate order as well as the full set of
    // candidates: promoting the type can evict the field at the limit.
    fn java_value_qualifier<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
    ) -> java::FieldVisibility<'a> {
        use java::FieldVisibility::*;
        if n.role != Role::Qualifier {
            return Absent;
        }
        let visibility = self.java_field_visibility(f, n);
        if !matches!(visibility, Absent)
            && self.candidates(f, &n.name).any(|(_, d)| {
                matches!(d.kind, Kind::Field | Kind::Constant)
                    && (!matches!(visibility, UnknownStatic { .. }) || !d.java_instance_field)
            })
        {
            visibility
        } else {
            Absent
        }
    }

    fn lexical<'a>(&'a self, f: &'a File, n: &'a Occurrence, known: bool) -> Option<Answer<'a>> {
        use Grammar::*;
        let g = f.symbols.grammar;
        let name = &*n.name;
        let class = f.class_lookup(n, name);
        let mut scoped = Vec::new();
        let mut possible = Vec::new();
        // The scope index can omit a narrowed declaration entirely.
        // Check the remaining target even if we never see its namesake.
        let narrowed = n.kind == OccurrenceKind::Reference
            && f.symbols
                .java
                .as_ref()
                .is_some_and(|java| java.has_narrowed_name(n));
        let mut check_java_binding =
            narrowed && matches!(n.role, Role::Call | Role::Read | Role::Qualifier);
        let mut depth = usize::MAX;
        for d in f.scoped(name, n.byte) {
            let byte = f.symbols.names[d.pos as usize].byte;
            let own = byte == n.byte;
            if d.js_member {
                if own {
                    return Some(answer(vec![(f, d)], Badge::Scoped));
                }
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
            if g == CSharp && !d.local {
                continue;
            }
            if !(d.scope.contains(&n.byte) || matches!(g, Python | CSharp) && own)
                || (d.hidden_at(n) && !own)
                // Range variables become visible after their declaration clause.
                || g == CSharp && byte < d.scope.start && f.symbols.csharp.excluded_by_join(byte, n.byte)
                || !class.allows(d.class, &d.scope, byte)
            {
                continue;
            }
            if !self.accepts_binding(g, n, d) {
                check_java_binding |= g == Java && n.role == Role::Call && accepts(n.role, d.kind);
                continue;
            }
            if !d.local
                && d.owner.is_some()
                && d.class.is_none()
                && (d.owner.as_deref() != f.owner(n)
                    || matches!(
                        g,
                        Rust | Go | Python | Php | Typescript | Tsx | Javascript | Jsx
                    ))
            {
                continue;
            }
            if n.byte >= d.uncertain_from {
                possible.push((f, d));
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
            // An inner parameter can shadow value. Otherwise the implicit
            // binding has no declaration span and hides same-named members.
            if (name == "field" || name == "value" && scoped.is_empty())
                && f.symbols
                    .csharp
                    .implicit_accessors
                    .binary_search(&n.byte)
                    .is_ok()
            {
                return Some(Answer::None);
            }
            if scoped.is_empty() {
                return self.csharp_definitions(f, n);
            }
        }
        let shared = matches!(g, Go | Java | Php);
        if family(g) == Typescript
            && scoped.len() == 1
            && let Some(i) = f.require_binding(scoped[0].1, name, n)
            && !i.module.starts_with('.')
        {
            return self.resolve_imports(f, n, None, std::iter::once((f, i)), Vec::new());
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
                _ => python::binding(&i.alias) == name && class.import_visible(i, n),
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
                return self.resolve_imports(f, n, None, imports.map(|i| (f, i)), scoped);
            }
        }
        if known
            && scoped.is_empty()
            && !matches!(
                self.java_value_qualifier(f, n),
                java::FieldVisibility::Absent
            )
        {
            return None;
        }
        // A newly exposed type import may still be hidden by an
        // inherited member. A qualifier may also denote a value.
        if narrowed
            && (n.role == Role::Qualifier && scoped.is_empty()
                || n.role == Role::Type && self.java_type_may_be_hidden(f, n))
        {
            return None;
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
        let local = !shared
            || scoped
                .iter()
                .any(|(_, d)| d.local || n.role == Role::Qualifier && d.kind == Kind::Field);
        // A package or type import cannot bind a bare value such as an
        // enum case or an annotation element. Preserve lexical bindings
        // and let lookup rank all namesakes when the value is unknown.
        let value = g == Java && n.role == Role::Read && n.kind == OccurrenceKind::Reference;
        if value && known && scoped.is_empty() {
            return None;
        }
        if !local && known && !value {
            // Exclude this file before enumerating its definitions. It may
            // have thousands of identically named fields in different types.
            for (other, d) in self
                .defining_files(f, name)
                .filter(|other| !std::ptr::eq(*other, f) && package(f, other))
                .flat_map(|other| other.named(name).map(move |d| (other, d)))
            {
                if d.local || d.owner.is_some() || !accepts(n.role, d.kind) {
                    continue;
                }
                // Java has no package functions. A method outside an
                // explicit class belongs to that file's implicit class.
                if g == Java && n.role == Role::Call && !self.incomplete {
                    check_java_binding = true;
                    continue;
                }

                scoped.push((other, d));
                if scoped.len() > LIMIT {
                    break;
                }
            }
        }
        // Use the same eligibility as the badge below. Even in a partial
        // index a field qualifier can get a scoped jump like a local.
        if check_java_binding {
            if scoped.is_empty() {
                return None;
            }
            if let [(file, d)] = scoped.as_slice()
                && (local || !self.incomplete)
                && (!std::ptr::eq(*file, f) || f.check_java_binding(n, d).is_none())
            {
                // Local anonymous members have no global index entry.
                return (!known).then(|| answer(scoped, Badge::BestMatches));
            }
        }
        if !scoped.is_empty() && (local || known) {
            let badge = if conditional || !local && self.incomplete {
                Badge::BestMatches
            } else if local || scoped.iter().all(|(file, _)| std::ptr::eq(*file, f)) {
                Badge::Scoped
            } else {
                Badge::Resolved
            };
            return Some(answer(scoped, badge));
        }
        // Python imports already competed with local bindings above. Retrying
        // without those visibility checks would resurrect deleted names.
        if g == Python {
            None
        } else {
            self.imported(f, n, None)
        }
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
        // A local Java member can be reached through the object even
        // outside its body. Bare calls and this still require that scope.
        let java = g == Grammar::Java
            && (n.role == Role::Call || n.role == Role::Read && n.receiver.is_some());
        let anonymous = java.then(|| f.java_anonymous_receiver(n)).flatten();
        let members = java
            .then(|| f.java_local_members(&n.name))
            .into_iter()
            .flatten()
            .filter(|d| match n.receiver.as_deref() {
                None => d.kind == Kind::Function && d.scope.contains(&n.byte),
                Some("this") => f.java_this_member(n, d),
                Some(_) => anonymous == Some(d.scope.start),
            });
        let mut replacements = (family(g) == Grammar::Typescript && n.receiver.is_some())
            .then(|| f.named(name))
            .into_iter()
            .flatten()
            .filter(|d| {
                d.local
                    && d.js_member
                    && d.scope.contains(&n.byte)
                    && f.symbols.names[d.pos as usize].receiver == n.receiver
            })
            .chain(members)
            .peekable();
        if !known && replacements.peek().is_none() {
            if g == Grammar::Rust
                && !self.incomplete
                && let Some(key) = self.rust_method(f, n)
            {
                return Answer::Outside {
                    path: None,
                    line: None,
                    statement: "Rust standard library",
                    reference: Some(key),
                };
            }
            return if !self.incomplete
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
        if !expand {
            return Answer::NameOnly;
        }
        let mut hits = self
            .candidates(f, name)
            .chain(replacements.map(|d| (f, d)))
            .filter(|(other, d)| {
                accepts(n.role, d.kind)
                    && (g != Grammar::CSharp || other.cs_accepts(d, f.symbols.csharp.arity(n.byte)))
            })
            .collect::<Vec<_>>();
        if hits.is_empty() {
            return Answer::None;
        }
        let js_member = family(g) == Grammar::Typescript
            && n.receiver.as_deref().is_some_and(|r| !r.is_empty());
        // Visibility checks can rule out a jump without ruling out the
        // declaration. Preserve the original syntactic match before the
        // cutoff, in single-import, sibling, then wildcard order. Newly
        // normalized names alone should not displace an existing candidate.
        use java::FieldVisibility::*;
        let visibility = self.java_value_qualifier(f, n);
        let mut preferred = HashSet::new();
        let mut siblings = false;
        if let Some(java) = &f.symbols.java
            && n.receiver.is_none()
            && matches!(n.role, Role::Type | Role::Qualifier)
            && !matches!(visibility, Found(_))
            && !f
                .named(name)
                .any(|d| d.kind == Kind::Type && !d.local && d.owner.is_none())
        {
            preferred.extend(java.candidate_imports(&f.symbols.imports, name));
            // A single static import can name an inherited field even
            // when the written owner is missing or its bases are opaque.
            // Preserve the ordinary ranking ahead of wildcard types.
            if preferred.is_empty()
                && !(matches!(visibility, UnknownStatic { .. } | UnknownBase(_))
                    && java
                        .imports(&f.symbols.imports, name)
                        .any(|(_, is_static)| is_static))
            {
                siblings = true;
                preferred.extend(java.candidate_imports(&f.symbols.imports, "*"));
            }
        }
        hits.sort_by_cached_key(|(other, d)| {
            // The only local Java hits here are anonymous members. Their
            // lexical kind must not demote them below other files at the cap.
            let kind = match (java && d.local, d.kind) {
                (true, Kind::Function) => Kind::Method,
                (true, Kind::Variable) => Kind::Field,
                _ => d.kind,
            };
            let same_dir = directory(&other.path) == directory(&f.path);
            let same_namespace = if g == Grammar::CSharp {
                f.symbols.csharp.scope(n.byte).namespace == other.cs_scope(d).namespace
            } else {
                same_package(f, other, package_spelling(f), package_spelling(other))
            };
            let top_level = d.kind == Kind::Type && d.owner.is_none();
            let common = other
                .path
                .split('/')
                .zip(f.path.split('/'))
                .take_while(|(a, b)| a == b)
                .count();
            (
                // Keep a visible replacement and possible module sources
                // ahead of unrelated methods when the list is capped.
                Reverse((
                    top_level && siblings && same_namespace,
                    top_level && preferred.contains(package_spelling(other)),
                    js_member && other.path == f.path,
                    js_member && n.receiver.as_deref() != Some("this") && d.exported,
                )),
                Reverse(hint.is_some() && d.owner.as_deref() == hint),
                Reverse(
                    n.receiver.is_some()
                        && !n.qualified
                        && matches!(kind, Kind::Method | Kind::Field),
                ),
                Reverse(n.qualified && kind == Kind::Function),
                Reverse(matches!(
                    (n.role, kind),
                    (Role::Call, Kind::Function | Kind::Method) | (Role::Type, Kind::Type)
                )),
                Reverse(other.path == f.path),
                Reverse(same_dir),
                Reverse(same_namespace),
                Reverse(common),
                Reverse(other.changed),
                &other.path,
                d.pos,
            )
        });
        // A declaration found through an owner is stronger evidence
        // than any other field of the same kind. Preserve the relative
        // order of the retained candidates on both sides of the cutoff.
        if hits.len() > LIMIT
            && let Some(facts) = &f.symbols.java
        {
            let mut keep = match visibility {
                Found(field) => [hits.iter().position(|(_, d)| std::ptr::eq(*d, field)), None],
                UnknownStatic { .. } | UnknownBase(_) => {
                    // The syntactic type matches already rank first. A
                    // normalized explicit import can still be a candidate.
                    let explicit = facts
                        .imports(&f.symbols.imports, name)
                        .filter(|(_, is_static)| !is_static)
                        .map(|(i, _)| i.module.as_str())
                        .collect::<HashSet<_>>();
                    let class = hits.iter().position(|(other, d)| {
                        d.kind == Kind::Type
                            && d.owner.is_none()
                            && explicit.contains(other.symbols.package.as_str())
                    });
                    let Some(owners) = facts.candidate_owners(self, f, n, visibility) else {
                        return answer(hits, Badge::BestMatches);
                    };
                    let static_only = matches!(visibility, UnknownStatic { .. });
                    let mut fields = hits.iter().enumerate().filter(|(_, (other, d))| {
                        let same_package = other.symbols.package == f.symbols.package;
                        matches!(d.kind, Kind::Field | Kind::Constant)
                            && (!static_only || !d.java_instance_field)
                            && d.java_access
                                .visible(same_package, !static_only || same_package)
                    });
                    // Never displace an owner match with a newly
                    // normalized import. Spelling only affects the list.
                    if let Some((i, _)) = fields.clone().find(|(_, (other, d))| {
                        d.owner.as_deref().is_some_and(|owner| {
                            other
                                .java_owner_prefix(d)
                                .is_some_and(|prefix| owners.contains(&(prefix.as_ref(), owner)))
                        })
                    }) {
                        [Some(i), None]
                    } else {
                        // With several possible declarations the inherited
                        // one may already be last. Keep the ranked prefix
                        // intact instead of reserving a slot for the type.
                        let field = fields.next().map(|(i, _)| i);
                        if fields.next().is_some() {
                            return answer(hits, Badge::BestMatches);
                        }
                        [class, field]
                    }
                }
                Absent => [None, None],
            };
            keep.sort_unstable();
            // Copy both before moving either. The first may already
            // occupy the last slot needed by the second.
            let retained = keep.map(|index| index.map(|i| (i, hits[i])));
            for ((index, hit), slot) in retained.into_iter().rev().flatten().zip((0..LIMIT).rev()) {
                if index > slot {
                    hits[slot] = hit;
                }
            }
        }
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
                    documentation: None,
                    documentation_lines: None,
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
