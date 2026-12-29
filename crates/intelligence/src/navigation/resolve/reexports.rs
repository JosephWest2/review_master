//! What a Python module binds a name to through its own imports: a package's
//! `from .models import Model`, and `from .helpers import *`, which takes the
//! module's `__all__` or else its public names. Where the code does not say
//! which declaration is meant, the answer is a list or today's answer, never
//! a jump.
use super::modules::python_stems;
use super::*;
use python::All;

// Re-export chains in real packages are a few steps long.
const DEPTH: usize = 12;

pub(super) enum Export<'a> {
    /// Declarations, whether the binding is certain, and competing submodules.
    Found(Vec<Hit<'a>>, bool, Vec<&'a File>),
    /// A partial set of bindings could hide the right answer. Defer the
    /// entire lookup to the ordinary resolver, even through other stars.
    Fallback,
    /// The module does not bind the name.
    Absent,
    /// Nothing can be said: a module outside the snapshot or not parsed, a
    /// cycle, or an `__all__` that is not read.
    Unknown,
}

impl<'a> Export<'a> {
    fn uncertain(self) -> Self {
        match self {
            Export::Found(hits, _, files) => Export::Found(hits, false, files),
            other => other,
        }
    }

    /// Either of two sources can supply the name.
    fn or(self, other: Self) -> Self {
        use Export::*;
        match (self, other) {
            (Fallback, _) | (_, Fallback) => Fallback,
            (Found(mut a, x, mut files), Found(b, y, other)) => {
                for hit in b {
                    if !a.iter().any(|h| std::ptr::eq(h.1, hit.1)) {
                        a.push(hit);
                    }
                }
                let one = a.len() == 1;
                files.extend(other);
                Found(a, x && y && one, files)
            }
            (Found(a, x, files), Absent) | (Absent, Found(a, x, files)) => Found(a, x, files),
            (Found(a, _, files), Unknown) | (Unknown, Found(a, _, files)) => Found(a, false, files),
            (Absent, Absent) => Absent,
            _ => Unknown,
        }
    }
}

/// Whether a star import's module lists the name.
enum Member {
    Yes,
    No,
    Unknown,
    /// No `__all__`: the public names.
    Public,
}

/// Captures and the names within each statement are in source order.
/// A multi-name import repeats its path and has increasing member ends.
/// Avoid scanning all the imports for every name in a package initializer.
pub(super) fn python_import_at<'a>(f: &'a File, n: &Occurrence) -> Option<&'a Import> {
    [&f.symbols.imports, &f.symbols.python_stars]
        .into_iter()
        .find_map(|imports| {
            let k = imports.partition_point(|i| i.path.end.max(i.imported.end) <= n.byte);
            imports
                .get(k)
                .filter(|i| i.path.contains(&n.byte) || i.imported.contains(&n.byte))
        })
}

/// Whether the star import has run where `n` is, or will have before a
/// function body runs. The module path on its own line is not a use of it.
fn star_visible(s: &Import, n: &Occurrence) -> bool {
    s.scope.contains(&n.byte) && !s.path.contains(&n.byte) && (s.byte <= n.byte || n.body_start > 0)
}

/// The modules a lookup is inside, and how often it stopped at a cycle or
/// the depth limit, after which its answer depends on the path taken.
#[derive(Default)]
struct Seen<'a> {
    stack: Vec<(*const File, &'a str)>,
    cuts: usize,
}

type Modules = (Vec<usize>, bool);

/// Answers kept for the index as it is, by file id: what a module binds a
/// name to, and the files a module name denotes from a directory.
#[derive(Default)]
pub(in crate::navigation) struct PythonExports {
    // Each with whether an unread file may change it.
    namespaces: HashMap<usize, HashMap<Box<str>, (Kept, bool)>>,
    modules: HashMap<Box<str>, HashMap<Box<str>, Modules>>,
}

#[derive(Clone)]
enum Kept {
    // Files and declaration positions.
    Found(Vec<(usize, u32)>, bool, Vec<usize>),
    Fallback,
    Absent,
    Unknown,
}

impl Index {
    fn kept(&self) -> std::sync::MutexGuard<'_, PythonExports> {
        self.python_exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// The files a Python module name can denote from a file in `dir`.
    pub(super) fn python_modules(&self, dir: &str, module: &str) -> Vec<&File> {
        let kept = self
            .kept()
            .modules
            .get(dir)
            .and_then(|m| m.get(module))
            .cloned();
        let (ids, unread) = kept.unwrap_or_else(|| {
            let found = unread::noting(|| {
                let mut ids = Vec::new();
                for stem in python_stems(dir, module) {
                    for end in ["/__init__.py", "/__init__.pyi", ".py", ".pyi"] {
                        if let Some(id) = self.file_at(&format!("{stem}{end}"))
                            && self.files[id].symbols.grammar == Grammar::Python
                        {
                            ids.push(id);
                        }
                    }
                }
                ids
            });
            (self.kept().modules.entry(dir.into()).or_default())
                .insert(module.into(), found.clone());
            found
        });
        self.note(unread);
        ids.into_iter().map(|id| &self.files[id]).collect()
    }

    /// What the module `module`, named from `from`, binds `name` to.
    pub(super) fn python_export<'a>(
        &'a self,
        from: &File,
        module: &str,
        name: &'a str,
    ) -> Export<'a> {
        self.exports(&from.path, module, name, &mut Seen::default())
    }

    /// What the module file `m` binds `name` to.
    pub(super) fn python_namespace<'a>(&'a self, m: &'a File, name: &'a str) -> Export<'a> {
        self.namespace(m, name, &mut Seen::default())
    }

    /// What `module`, imported by the file at `from`, binds `name` to.
    fn exports<'a>(
        &'a self,
        from: &str,
        module: &str,
        name: &'a str,
        seen: &mut Seen<'a>,
    ) -> Export<'a> {
        let files = self.python_modules(directory(from), module);
        files
            .into_iter()
            .map(|m| self.namespace(m, name, seen))
            .reduce(Export::or)
            .unwrap_or(Export::Unknown)
    }

    /// Loading a submodule sets the package attribute, even when an
    /// unrelated importer loads it. Keep both targets on every route.
    pub(super) fn python_collision(&self, m: &File, name: &str) -> Option<&File> {
        let package = m
            .path
            .strip_suffix("/__init__.py")
            .or_else(|| m.path.strip_suffix("/__init__.pyi"))?;
        let stem = format!("{package}/{name}");
        ["/__init__.py", "/__init__.pyi", ".py", ".pyi"]
            .iter()
            .find_map(|suffix| self.file_at(&format!("{stem}{suffix}")))
            .map(|id| &self.files[id])
    }

    /// What `m` binds `name` to once it has run, kept for later lookups
    /// unless a cycle or the depth limit cut it short.
    fn namespace<'a>(&'a self, m: &'a File, name: &'a str, seen: &mut Seen<'a>) -> Export<'a> {
        let key = (m as *const File, name);
        if seen.stack.len() >= DEPTH || seen.stack.contains(&key) {
            seen.cuts += 1;
            return Export::Unknown;
        }
        let id = self.paths.get(&m.path).copied();
        let kept = id.and_then(|id| self.kept().namespaces.get(&id)?.get(name).cloned());
        if let Some((kept, unread)) = kept {
            self.note(unread);
            return match kept {
                Kept::Found(hits, certain, files) => Export::Found(
                    (hits.into_iter())
                        .filter_map(|(id, pos)| {
                            let f = &self.files[id];
                            let name = &f.symbols.names[pos as usize].name;
                            Some((f, f.named(name).find(|d| d.pos == pos)?))
                        })
                        .collect(),
                    certain,
                    files.into_iter().map(|id| &self.files[id]).collect(),
                ),
                Kept::Absent => Export::Absent,
                Kept::Fallback => Export::Fallback,
                Kept::Unknown => Export::Unknown,
            };
        }
        let cuts = seen.cuts;
        seen.stack.push(key);
        let (result, unread) = unread::noting(|| {
            let mut result = self.bindings(m, name, seen);
            if let Export::Found(_, certain, files) = &mut result
                && let Some(sub) = self.python_collision(m, name)
            {
                *certain = false;
                files.push(sub);
            }
            result
        });
        self.note(unread);
        seen.stack.pop();
        if let Some(id) = id
            && seen.cuts == cuts
        {
            let kept = match &result {
                Export::Found(hits, certain, files) => Kept::Found(
                    (hits.iter())
                        .filter_map(|(f, d)| Some((*self.paths.get(&f.path)?, d.pos)))
                        .collect(),
                    *certain,
                    files.iter().map(|f| self.paths[&f.path]).collect(),
                ),
                Export::Absent => Kept::Absent,
                Export::Fallback => Kept::Fallback,
                Export::Unknown => Kept::Unknown,
            };
            (self.kept().namespaces.entry(id).or_default()).insert(name.into(), (kept, unread));
        }
        result
    }

    /// What the module `m` binds `name` to once it has run: its own
    /// declarations, its imports, and star imports after them.
    fn bindings<'a>(&'a self, m: &'a File, name: &'a str, seen: &mut Seen<'a>) -> Export<'a> {
        if m.symbols.uncertain_bindings {
            return Export::Unknown;
        }
        let module = |scope: &std::ops::Range<u32>, local: bool, class: Option<ClassBinding>| {
            scope.start == 0 && !local && class.is_none()
        };
        if m.named("__getattr__")
            .any(|d| module(&d.scope, d.local, d.class))
        {
            return Export::Fallback;
        }
        let declared = m
            .named(name)
            .filter(|d| module(&d.scope, d.local, d.class) && d.owner.is_none())
            .map(|d| (m, d))
            .collect::<Vec<_>>();
        if declared.iter().any(|(_, d)| d.conditional) {
            return Export::Fallback;
        }
        let mut first = (declared.iter())
            .map(|(_, d)| m.symbols.names[d.pos as usize].byte)
            .min();
        let mut bindings = declared.len();
        let mut result = if declared.is_empty() {
            Export::Absent
        } else {
            Export::Found(declared, true, Vec::new())
        };
        for i in (m.symbols.imports.iter())
            .filter(|i| module(&i.scope, i.local, i.class) && python::binds(&i.alias, name))
        {
            // Rule A already keeps both alternatives when a branch binds
            // the same-named submodule. Ranking alone would drop that file.
            if i.conditional && self.python_collision(m, name).is_none() {
                return Export::Fallback;
            }
            bindings += 1;
            first = Some(first.map_or(i.byte, |b| b.min(i.byte)));
            // `import a.b` binds the module `a`.
            let found = if i.name == "*" || i.alias != name {
                Export::Unknown
            } else {
                match self.exports(&m.path, &i.module, &i.name, seen) {
                    // A submodule, or an import that fails.
                    Export::Absent => Export::Unknown,
                    found => found,
                }
            };
            result = result.or(found);
        }
        if bindings > 1 || m.symbols.python_deleted.iter().any(|d| &**d == name) {
            result = result.uncertain();
        }
        // A star import before the module's own binding is overridden by it.
        for star in &m.symbols.python_stars {
            if module(&star.scope, star.local, star.class) && first.is_none_or(|b| star.byte > b) {
                let found = self.star(directory(&m.path), star, name, seen);
                result = result.or(if bindings > 0 {
                    found.uncertain()
                } else {
                    found
                });
            }
        }
        result
    }

    /// What `from M import *` at `star` binds `name` to.
    fn star<'a>(
        &'a self,
        dir: &str,
        star: &Import,
        name: &'a str,
        seen: &mut Seen<'a>,
    ) -> Export<'a> {
        let files = self.python_modules(dir, &star.module);
        if files.is_empty() {
            return Export::Unknown;
        }
        let mut result = None;
        for m in files {
            let found = match self.member(m, name, 0) {
                Member::No => Export::Absent,
                Member::Public if name.starts_with('_') => Export::Absent,
                Member::Yes => match self.namespace(m, name, seen) {
                    Export::Absent => Export::Fallback,
                    found => found,
                },
                Member::Public => self.namespace(m, name, seen),
                Member::Unknown => self.namespace(m, name, seen).uncertain(),
            };
            let found = if star.conditional {
                found.uncertain()
            } else {
                found
            };
            result = Some(match result {
                None => found,
                Some(r) => Export::or(r, found),
            });
        }
        result.unwrap_or(Export::Unknown)
    }

    fn member(&self, m: &File, name: &str, depth: usize) -> Member {
        let Some(all) = &m.symbols.python_all else {
            return Member::Public;
        };
        let All::Listed { names, parts } = &**all else {
            return Member::Unknown;
        };
        if names.iter().any(|n| &**n == name) {
            return Member::Yes;
        }
        let dir = directory(&m.path);
        for part in parts {
            // `from M import __all__ as part`, once, at module level.
            let mut sources = m.symbols.imports.iter().filter(|i| i.alias == **part);
            let (Some(i), None) = (sources.next(), sources.next()) else {
                return Member::Unknown;
            };
            if i.name != "__all__" || i.conditional || i.scope.start != 0 || depth >= DEPTH {
                return Member::Unknown;
            }
            let files = self.python_modules(dir, &i.module);
            if files.is_empty() {
                return Member::Unknown;
            }
            for other in files {
                match self.member(other, name, depth + 1) {
                    Member::Yes => return Member::Yes,
                    Member::No => {}
                    Member::Unknown | Member::Public => return Member::Unknown,
                }
            }
        }
        Member::No
    }

    /// Whether a star import visible at `n` can supply its name: the module
    /// lists it, or nothing can be said.
    pub(super) fn python_star_may_supply<'a>(&'a self, f: &'a File, n: &'a Occurrence) -> bool {
        self.python_stars(f, n, &n.name)
            .any(|found| !matches!(found, Export::Absent))
    }

    /// What each star import that has run at `n` binds `name` to.
    fn python_stars<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        name: &'a str,
    ) -> impl Iterator<Item = Export<'a>> + use<'a> {
        f.symbols
            .python_stars
            .iter()
            .filter(move |s| star_visible(s, n))
            .map(move |s| self.star(directory(&f.path), s, name, &mut Seen::default()))
    }

    /// The answer for a name that a star import in its own file can supply.
    /// `scoped` holds the file's own visible declarations of it. A module
    /// declaration made after every star import wins where it has run.
    pub(super) fn python_star_answer<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        scoped: &[Hit<'a>],
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        if !(f.symbols.python_stars.iter()).any(|s| s.scope.contains(&n.byte)) {
            return None;
        }
        let at = |d: &Definition| f.symbols.names[d.pos as usize].byte;
        if scoped
            .iter()
            .any(|(_, d)| d.local || d.class.is_some() || d.scope.start != 0)
        {
            return None;
        }
        // The binding in effect is the last statement to run before the use,
        // or before a function body runs, the last in the module.
        let horizon = if n.body_start > 0 { u32::MAX } else { n.byte };
        let declared = scoped
            .iter()
            .map(|(_, d)| at(d))
            .filter(|&b| b < horizon)
            .max();
        let mut result = None;
        for (star, found) in (f.symbols.python_stars.iter())
            .filter(|s| star_visible(s, n))
            .zip(self.python_stars(f, n, &n.name))
        {
            // A later declaration replaced the star import's binding.
            if declared.is_some_and(|b| star.byte < b) {
                continue;
            }
            let found = match found {
                Export::Found(hits, certain, files) => {
                    let hits = (hits.into_iter())
                        .filter(|(_, d)| accepts_use(g, n, d.kind))
                        .collect::<Vec<_>>();
                    if hits.is_empty() {
                        Export::Unknown
                    } else {
                        Export::Found(hits, certain, files)
                    }
                }
                other => other,
            };
            result = Some(match result {
                None => found,
                Some(r) => Export::or(r, found),
            });
        }
        let badge = |certain: bool| {
            if certain && !self.incomplete {
                Badge::Resolved
            } else {
                Badge::BestMatches
            }
        };
        match result? {
            Export::Fallback | Export::Absent => None,
            // The star import ran after every declaration and replaced it.
            Export::Found(mut hits, true, _) => {
                hits.truncate(LIMIT + 1);
                Some(answer(hits, badge(true)))
            }
            Export::Found(hits, false, files) => {
                let mut all = scoped.to_vec();
                all.extend(hits);
                Some(modules::with_modules(all, files))
            }
            // A star import may replace the declaration, or supply a name
            // that only an outside module declares.
            Export::Unknown if !scoped.is_empty() => {
                Some(answer(scoped.to_vec(), Badge::BestMatches))
            }
            Export::Unknown => None,
        }
    }
}
