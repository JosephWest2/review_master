//! Java names a type by its package and the types around it, and a static
//! import names a member by the same path.
use super::*;

/// The package and the types around `d`, as in `a.b.Outer` for a member or
/// a nested type of `Outer`. None where the file's own record of the types
/// around it disagrees with the declaration.
fn owner_path(file: &File, d: &Definition) -> Option<String> {
    let symbols = &file.symbols;
    if symbols.package == "?" {
        return None;
    }
    let at = symbols.names[d.pos as usize].byte;
    let mut types = (symbols.containers.iter())
        .filter(|(r, _)| r.contains(&at))
        .map(|(_, name)| &**name)
        .collect::<Vec<_>>();
    // A type's own declaration contains its name.
    if d.kind == Kind::Type && !d.type_parameter && types.pop() != Some(d_name(file, d)) {
        return None;
    }
    if types.last().copied() != d.owner.as_deref() {
        return None;
    }
    let mut path = symbols.package.clone();
    for name in types {
        if !path.is_empty() {
            path.push('.');
        }
        path.push_str(name);
    }
    Some(path)
}

fn d_name<'a>(file: &'a File, d: &Definition) -> &'a str {
    &file.symbols.names[d.pos as usize].name
}

/// The full name of `d`, as in `a.b.Outer.Inner`.
fn full_name(file: &File, d: &Definition) -> Option<String> {
    let mut path = owner_path(file, d)?;
    if !path.is_empty() {
        path.push('.');
    }
    path.push_str(d_name(file, d));
    Some(path)
}

/// Whether `d` has the full name `path`, as in `a.b.Outer.Inner`.
fn named(file: &File, d: &Definition, path: &str) -> bool {
    path.strip_suffix(d_name(file, d))
        .and_then(|p| p.strip_suffix('.'))
        .is_some_and(|owner| owner_path(file, d).as_deref() == Some(owner))
}

/// Whether import `i` names `d`: a type or member of a package or type
/// (`import a.b.C;`, `import a.b.Outer.Inner;`, `import a.b.*;`), or a
/// member of a type (`import static a.b.C.m;`, `import static a.b.C.*;`).
pub(super) fn imports(file: &File, d: &Definition, i: &Import) -> bool {
    let member = i.name == "static";
    (if member {
        d.owner.is_some()
    } else {
        d.owner.is_none() || d.kind == Kind::Type
    }) && owner_path(file, d).is_some_and(|p| p == i.module)
}

/// Whether `path` is a plain dotted name, unlike one with type arguments
/// or a comment inside it.
fn plain(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        })
}

/// What a type's name denotes where it is written.
enum TypeRef<'a> {
    Found(&'a File, &'a Definition),
    /// Imported from outside the snapshot, by this statement if it is one.
    Outside(Option<&'a Import>),
    /// Nothing, or more than one type.
    Unknown,
}

impl Index {
    /// Whether `path` can name something in the snapshot: it is a package
    /// that a Java, Kotlin, Groovy or Scala file declares, or lies in one.
    /// A type there may be one the index does not record, such as an
    /// annotation type or a Kotlin class. Java gives an outside answer only
    /// where this is false.
    pub(super) fn java_known(&self, path: &str) -> bool {
        self.note(self.jvm_unread)
            || (path
                .match_indices('.')
                .map(|(i, _)| &path[..i])
                .chain([path]))
            .any(|prefix| self.packages.contains(prefix) || self.spells_all(Grammar::Java, prefix))
    }

    /// Whether a declaration in the snapshot can take `n` before an import
    /// does: a member that a type around `n` declares or inherits from a type
    /// it finds, or the enum constant a `case` label names.
    pub(super) fn java_binds_first(&self, f: &File, n: &Occurrence) -> bool {
        self.java_hidden(f, n, false)
            .is_none_or(|hidden| !hidden.is_empty())
            || f.symbols.java_cases.contains(&n.byte)
                && (self.candidates(f, &n.name)).any(|(_, d)| d.kind == Kind::Constant)
    }

    /// The part `n` of a qualified name `receiver.n`: `a.b.Outer.Inner` with
    /// a package, or `Outer.Inner` with a type found by its simple name. The
    /// declarations with that full name, or the list any qualified name gets.
    pub(super) fn java_qualified<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: &'a str,
        known: bool,
        expand: Expansion<'a, '_>,
    ) -> Answer<'a> {
        if plain(receiver) {
            self.depends_on(Grammar::Java, receiver);
            let mut hits = self.java_named(f, n, &format!("{receiver}.{}", n.name));
            let (head, rest) = receiver.split_once('.').unwrap_or((receiver, ""));
            if hits.is_empty() {
                match self.java_simple_type(f, n.byte, head) {
                    TypeRef::Found(o, d) => {
                        if let Some(path) = full_name(o, d) {
                            let path = [path.as_str(), rest, &n.name]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(".");
                            hits = self.java_named(f, n, &path);
                        }
                    }
                    // Answer with the import that took the head outside.
                    TypeRef::Outside(Some(i)) => {
                        return Answer::Outside {
                            path: Some(&f.path),
                            line: Some(i.line),
                            statement: &i.statement,
                            reference: None,
                        };
                    }
                    _ => {}
                }
            }
            if !hits.is_empty() {
                let badge = if self.unsure(f.symbols.grammar, &n.name) {
                    Badge::BestMatches
                } else if hits.iter().all(|(o, _)| std::ptr::eq(*o, f)) {
                    Badge::Scoped
                } else {
                    Badge::Resolved
                };
                return answer(hits, badge);
            }
        }
        self.ranked(f, n, known, expand, None)
    }

    fn java_named<'a>(&'a self, f: &'a File, n: &Occurrence, path: &str) -> Vec<Hit<'a>> {
        self.candidates(f, &n.name)
            .filter(|(other, d)| {
                (n.role != Role::Type || d.kind == Kind::Type) && named(other, d, path)
            })
            .collect()
    }

    /// The type that the simple name `head` denotes at byte `at` of `f`.
    fn java_simple_type<'a>(&'a self, f: &'a File, at: u32, head: &str) -> TypeRef<'a> {
        let first = Occurrence {
            name: head.into(),
            span: Span {
                line: 0,
                columns: [0, 0],
            },
            byte: at,
            python_class: 0,
            body_start: 0,
            role: Role::Type,
            receiver: None,
            kind: OccurrenceKind::Reference,
            qualified: false,
            php_variable: false,
        };
        let (path, span) = match self.resolve(f, &first, Expansion::Names) {
            Answer::Jump { target, .. } => (target.path.to_owned(), target.span),
            Answer::Outside { .. } => {
                return TypeRef::Outside(
                    (f.symbols.imports.iter())
                        .find(|i| i.alias == head && i.name != "static" && i.scope.contains(&at)),
                );
            }
            _ => return TypeRef::Unknown,
        };
        let Some(&id) = self.paths.get(&path) else {
            return TypeRef::Unknown;
        };
        let other = &self.files[id];
        match other
            .named(head)
            .find(|d| d.kind == Kind::Type && other.symbols.names[d.pos as usize].span == span)
        {
            Some(d) => TypeRef::Found(other, d),
            None => TypeRef::Unknown,
        }
    }

    /// The type that `text`, as in `Outer.Inner`, denotes at byte `at` of `f`.
    fn java_type<'a>(&'a self, f: &'a File, at: u32, text: &str) -> TypeRef<'a> {
        if !plain(text) {
            return TypeRef::Unknown;
        }
        let Some((qualifier, name)) = text.rsplit_once('.') else {
            return self.java_simple_type(f, at, text);
        };
        let types = |path: &str| {
            self.candidates(f, name)
                .filter(|(o, d)| d.kind == Kind::Type && named(o, d, path))
                .collect::<Vec<_>>()
        };
        let mut found = types(text);
        if found.is_empty() {
            let (head, rest) = qualifier.split_once('.').unwrap_or((qualifier, ""));
            match self.java_simple_type(f, at, head) {
                TypeRef::Found(o, d) => {
                    let Some(path) = full_name(o, d) else {
                        return TypeRef::Unknown;
                    };
                    let path = [path.as_str(), rest, name]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(".");
                    found = types(&path);
                }
                outside @ TypeRef::Outside(_) => return outside,
                TypeRef::Unknown => {}
            }
        }
        match found[..] {
            [(o, d)] => TypeRef::Found(o, d),
            _ => TypeRef::Unknown,
        }
    }

    /// Members that can hide a statically imported one at `n`: one of the
    /// same kind that a type around `n` declares or inherits from a type in
    /// the snapshot. A type outside it is taken to declare none. Where a
    /// supertype cannot be found, any member of that name can if `unknown`;
    /// otherwise each type it can be is searched, and None means one of them
    /// cannot be.
    pub(super) fn java_hidden<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        unknown: bool,
    ) -> Option<Vec<Hit<'a>>> {
        // Finding a supertype by its name can pass through a static import
        // again. That inner lookup takes the import as it is.
        thread_local!(static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        if ACTIVE.replace(true) {
            return Some(Vec::new());
        }
        let hidden = self.java_hidden_walk(f, n, unknown);
        ACTIVE.set(false);
        hidden
    }

    fn java_hidden_walk<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        unknown: bool,
    ) -> Option<Vec<Hit<'a>>> {
        let kind = |d: &Definition| match n.role {
            Role::Call => d.kind == Kind::Method,
            Role::Type => d.kind == Kind::Type,
            Role::Qualifier => matches!(d.kind, Kind::Type | Kind::Field | Kind::Constant),
            _ => matches!(d.kind, Kind::Field | Kind::Constant),
        };
        // The types around the use, an anonymous class among them, each
        // with the range of its declaration.
        let mut pending = Vec::new();
        for (r, _) in f
            .symbols
            .containers
            .iter()
            .filter(|(r, _)| r.contains(&n.byte))
        {
            pending.push((f, r));
        }
        for (r, ..) in f.symbols.java_derived.iter() {
            if r.contains(&n.byte) && !f.symbols.containers.iter().any(|(c, _)| c == r) {
                pending.push((f, r));
            }
        }
        let mut hidden = Vec::new();
        let mut seen = HashSet::new();
        while let Some((o, range)) = pending.pop() {
            // Declared in this type itself.
            hidden.extend(
                (o.named(&n.name))
                    .filter(|d| kind(d) && member_of(o, d, range))
                    .map(|d| (o, d)),
            );
            for s in supertypes(o, range) {
                self.depends_on(Grammar::Java, s);
                let types = match self.java_type(o, range.start, s) {
                    TypeRef::Found(t, d) => vec![(t, d)],
                    TypeRef::Outside(_) => vec![],
                    TypeRef::Unknown if !unknown => self.java_unfound(o, s)?,
                    TypeRef::Unknown => {
                        return Some(
                            (self.candidates(f, &n.name))
                                .filter(|(_, d)| kind(d) && d.owner.is_some())
                                .collect(),
                        );
                    }
                };
                enqueue(&mut pending, &mut seen, types);
            }
        }
        Some(hidden)
    }

    /// The member types that the simple type name `n` names: those of the
    /// types whose body holds it, innermost first, each before those it
    /// inherits. None where a supertype that cannot be read is met first, as
    /// it could declare one, or where there is none.
    pub(super) fn java_member_type<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<Vec<Hit<'a>>> {
        // A synthetic qualifier or supertype lookup uses the ordinary rules.
        if n.span.line == 0
            || excluded(f, n.byte)
            || (f.named(&n.name)).any(|d| d.local && d.scope.contains(&n.byte))
        {
            return None;
        }
        if !(self.indexed(f, &n.name)).any(|(_, d)| d.kind == Kind::Type && d.owner.is_some()) {
            self.unsure(Grammar::Java, &n.name);
            return None;
        }
        let mut around = (f.symbols.java_derived.iter())
            .filter(|(r, body, _)| *body <= n.byte && n.byte < r.end)
            .collect::<Vec<_>>();
        around.sort_by_key(|(r, ..)| std::cmp::Reverse(r.start));
        // Cache only after checking position-dependent exclusions and locals.
        let cache = match expand {
            Expansion::Batch(m) => Some(&mut **m),
            Expansion::Page(page) => Some(&mut page.java_members),
            _ => None,
        };
        let key = (f.path.as_str(), around.first()?.0.start, &*n.name);
        if let Some((hits, unread)) = cache.as_ref().and_then(|m| m.get(&key)) {
            self.note(*unread);
            return hits.clone();
        }
        let types = around.into_iter().map(|(r, ..)| r);
        let (result, unread) = unread::noting(|| self.java_member_walk(f, &n.name, types));
        self.note(unread);
        if let Some(cache) = cache {
            cache.insert(key, (result.clone(), unread));
        }
        result
    }

    /// Searches `types`, the declarations around a use in `f`, for `name`.
    fn java_member_walk<'a>(
        &'a self,
        f: &'a File,
        name: &str,
        types: impl Iterator<Item = &'a std::ops::Range<u32>>,
    ) -> Option<Vec<Hit<'a>>> {
        for r in types {
            let (mut found, mut seen) = (Vec::new(), HashSet::new());
            let mut pending = vec![(f, r, true)];
            'walk: while let Some((o, range, same_package)) = pending.pop() {
                let own = std::ptr::eq(o, f) && range == r;
                for d in (o.named(name)).filter(|d| d.kind == Kind::Type && !d.local) {
                    // The nearest body includes anonymous classes and excludes
                    // the member type's own header.
                    let at = o.symbols.names[d.pos as usize].byte;
                    let owner = (o.symbols.java_derived.iter())
                        .rfind(|(r, body, _)| *body <= at && at < r.end);
                    if owner.map(|(r, ..)| r) != Some(range) {
                        continue;
                    }
                    if excluded(o, at) {
                        return None;
                    }
                    if !own
                        && match d.java_access {
                            JavaAccess::Private => true,
                            JavaAccess::Package => !same_package,
                            JavaAccess::PublicOrProtected => false,
                        }
                    {
                        continue 'walk;
                    }
                    found.push((o, d));
                }
                // A type's own member types hide those it inherits.
                if !found.is_empty() && own {
                    break;
                }
                for s in supertypes(o, range) {
                    self.depends_on(Grammar::Java, s);
                    let TypeRef::Found(t, d) = self.java_type(o, range.start, s) else {
                        return None;
                    };
                    let at = t.symbols.names[d.pos as usize].byte;
                    if excluded(t, at) {
                        return None;
                    }
                    let parent = innermost(t, at)?;
                    if seen.insert((t.path.as_str(), parent.start)) {
                        if seen.len() > 64 {
                            return None;
                        }
                        let same = same_package && t.symbols.package == f.symbols.package;
                        pending.push((t, parent, same));
                    }
                }
            }
            if !found.is_empty() {
                return Some(found);
            }
        }
        None
    }

    /// The types that a supertype `s` of a type in `f`, which no single type
    /// answers, can be: each Java type of its simple name. None would mean one
    /// of them cannot be searched, so that the import cannot be taken as
    /// outside; a Kotlin, Groovy or Scala supertype is not searched (#503).
    fn java_unfound<'a>(&'a self, f: &'a File, s: &str) -> Option<Vec<Hit<'a>>> {
        let name = s.rsplit('.').next().unwrap_or(s);
        // An unread file that spells it may declare it.
        if self.unsure(f.symbols.grammar, name) {
            return None;
        }
        Some(
            (self.candidates(f, name))
                .filter(|(_, d)| d.kind == Kind::Type)
                .collect(),
        )
    }
}

fn excluded(f: &File, at: u32) -> bool {
    f.symbols.java_excluded.iter().any(|r| r.contains(&at))
}

/// Whether `d` is a member that the type declared at `range` of `file` declares
/// itself. A member type's own declaration is not the one around it.
fn member_of(file: &File, d: &Definition, range: &std::ops::Range<u32>) -> bool {
    let at = file.symbols.names[d.pos as usize].byte;
    let around = (file.symbols.containers.iter())
        .rfind(|(r, t)| r.contains(&at) && (d.kind != Kind::Type || **t != *d_name(file, d)));
    !d.local && d.owner.is_some() && around.map(|(r, _)| r) == Some(range)
}

/// Queues the declaration of each of `types` to be searched once, up to 64.
fn enqueue<'a>(
    pending: &mut Vec<(&'a File, &'a std::ops::Range<u32>)>,
    seen: &mut HashSet<(&'a str, u32)>,
    types: Vec<Hit<'a>>,
) {
    for (t, d) in types {
        let at = t.symbols.names[d.pos as usize].byte;
        if let Some(range) = innermost(t, at)
            && seen.len() < 64
            && seen.insert((t.path.as_str(), range.start))
        {
            pending.push((t, range));
        }
    }
}

/// The supertypes that the type declared at `range` of `file` names.
fn supertypes<'a>(file: &'a File, range: &std::ops::Range<u32>) -> impl Iterator<Item = &'a Name> {
    (file.symbols.java_derived.iter())
        .find(|(r, ..)| r == range)
        .into_iter()
        .flat_map(|(.., s)| s)
}

/// The declaration of the innermost type around byte `at` of `file`.
fn innermost(file: &File, at: u32) -> Option<&std::ops::Range<u32>> {
    (file.symbols.containers.iter())
        .map(|(r, _)| r)
        .rfind(|r| r.contains(&at))
}
