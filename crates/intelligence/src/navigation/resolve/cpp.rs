//! A C++ namespace member reached through its namespace.
use super::*;

impl Index {
    /// The only declaration of a name, when it is a member of a named
    /// namespace and the use reaches that namespace: from inside it, through
    /// `n::` or after `using namespace n;`, or a forward declaration in it.
    /// Anything that could send the use
    /// elsewhere keeps the list: a second declaration, a call that
    /// argument-dependent lookup could resolve in another namespace, a
    /// `using` declaration of the name, a longer qualifier, or a file the
    /// parser cannot read cleanly.
    pub(super) fn cpp_namespace_member<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        let cpp = &f.symbols.cpp;
        let inner = cpp.inner.get(&n.byte).map(|r| &**r);
        let receiver = inner.or(n.receiver.as_deref());
        if g != Grammar::Cpp
            || f.symbols.parse_error
            || self.unsure(g, &n.name)
            || n.kind != OccurrenceKind::Reference
            || inner.is_none() && n.qualified != receiver.is_some_and(|r| !r.is_empty())
            || cpp.nested.contains(&n.byte)
        {
            return None;
        }
        let usings = cpp.usings.iter().filter(|(r, ..)| r.contains(&n.byte));
        let forward = cpp.forward.get(&n.byte);
        if receiver.is_none()
            && forward.is_none()
            && (cpp.calls.contains(&n.byte)
                || usings
                    .clone()
                    .any(|(_, s, directive)| !directive && *s == n.name)
                || f.cpp_owners(n).next().is_none() && !usings.clone().any(|u| u.2))
        {
            return None;
        }
        let mut hits = self
            .candidates(f, &n.name)
            .filter(|(_, d)| accepts_use(g, n, d.kind));
        let (other, d) = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        let owner = d.owner.as_deref()?;
        let site = &other.symbols.names[d.pos as usize];
        // A class name has one declaration in a namespace. Any other name
        // can have a second one in an item the parser misread.
        let misread = (other.symbols.cpp.misread).contains(&(owner.into(), n.name.clone()));
        if misread && d.kind != Kind::Type {
            return None;
        }
        // A declaration in another branch of an `#if` around the use is
        // never compiled with it.
        let branch = |at: u32| cpp.branches.iter().filter(move |(r, ..)| r.contains(&at));
        if std::ptr::eq(f, other)
            && branch(n.byte).any(|(_, c, b)| branch(site.byte).any(|(_, d, e)| c == d && b != e))
        {
            return None;
        }
        // Another file's declaration is visible only through an include.
        if !std::ptr::eq(f, other) {
            let (included, unread) = self.included(f);
            if !included.contains(&self.paths[&other.path]) {
                self.note(*unread);
                return None;
            }
        }
        // The standard library is not read, so what a project adds to `std`
        // is never all of it.
        if owner == "std"
            || (other.symbols.containers.iter())
                .any(|(r, s)| &**s == owner && r.contains(&site.byte))
        {
            return None;
        }
        let reached = match (receiver, forward) {
            (Some(r), _) => owner.rsplit("::").next() == Some(r),
            // `struct S;` declares `S` in the namespace around it, and
            // `friend class S;` looks for it only there.
            (None, Some(namespace)) => *namespace && f.cpp_owners(n).next() == Some(owner),
            (None, None) => {
                // An out-of-line body looks in its class first. A class not
                // read as one, as `class EXPORT Name {`, has unknown members.
                let unread = |o: &str| {
                    let class = o.rsplit("::").next().unwrap_or(o);
                    !cpp.namespaces.iter().any(|(_, s, _)| &**s == o)
                        && !self.candidates(f, class).any(|(_, d)| d.kind == Kind::Type)
                };
                f.cpp_owners(n).find(|o| *o == owner || unread(o)) == Some(owner)
                    || usings
                        .clone()
                        .any(|(_, s, directive)| *directive && &**s == owner)
            }
        };
        let badge = if std::ptr::eq(f, other) {
            Badge::Scoped
        } else {
            Badge::Resolved
        };
        reached.then(|| answer(vec![(other, d)], badge))
    }

    /// The files `f` includes, directly or through other files, as far as
    /// each path resolves: from the including file's directory, then from
    /// each directory above it, as an include root would.
    fn included<'a>(&'a self, f: &'a File) -> &'a (HashSet<usize>, bool) {
        f.included.get_or_init(|| {
            let mut unread = false;
            let mut seen = HashSet::new();
            let mut stack = vec![f];
            while let Some(file) = stack.pop() {
                let quoted = file.symbols.imports.iter().map(|i| i.module.as_str());
                for path in quoted.chain(file.symbols.cpp.angled.iter().map(|p| &**p)) {
                    let dir = directory(&file.path);
                    let mut dirs =
                        std::iter::successors(Some(dir), |d| (!d.is_empty()).then(|| directory(d)));
                    // A skipped header still wins the directory search and
                    // still competes with suffix matches from include roots.
                    let found = dirs.find_map(|d| {
                        let candidate = modules::relative(d, path)?;
                        if self.unread_paths.contains(candidate.as_str()) {
                            unread = true;
                            Some(None)
                        } else {
                            self.paths.get(&candidate).map(Some)
                        }
                    });
                    if let Some(&id) =
                        found.unwrap_or_else(|| self.only_file_ending(path, &mut unread))
                        && compatible(f, &self.files[id])
                        && seen.insert(id)
                    {
                        stack.push(&self.files[id]);
                    }
                }
            }
            (seen, unread)
        })
    }

    /// The one file whose path ends with `path`, as from an include root
    /// such as `include/`.
    fn only_file_ending(&self, path: &str, unread: &mut bool) -> Option<&usize> {
        let by_name = self.by_file_name.get_or_init(|| {
            let mut by_name = HashMap::<_, Vec<_>>::new();
            for (path, &id) in &self.paths {
                let name = path.rsplit('/').next().unwrap_or(path);
                by_name.entry(name.to_owned()).or_default().push(id);
            }
            by_name
        });
        let suffix = format!("/{path}");
        if self.unread_paths.iter().any(|p| p.ends_with(&suffix)) {
            *unread = true;
            return None;
        }
        let mut hits = (by_name.get(path.rsplit('/').next()?)?.iter())
            .filter(|&&id| self.files[id].path.ends_with(&suffix));
        hits.next().filter(|_| hits.next().is_none())
    }
}
