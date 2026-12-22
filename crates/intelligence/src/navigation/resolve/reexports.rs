//! What a Python module binds a name to through its own imports: a package's
//! `from .models import Model`, and `from .helpers import *`, which takes the
//! module's `__all__` or else its public names. Where the code does not say
//! which declaration is meant, the answer is a list or today's answer, never
//! a jump.
use super::modules::python_stems;
use super::*;
use python::All;
use std::collections::HashSet;
use std::sync::Arc;

// Re-export chains in real packages are a few steps long.
const DEPTH: usize = 12;

pub(super) enum Export<'a> {
    /// The declarations the name can be, and whether the module surely binds
    /// it to them.
    Found(Vec<Hit<'a>>, bool),
    /// The module does not bind the name.
    Absent,
    /// Nothing can be said: a module outside the snapshot or not parsed, a
    /// cycle, a submodule, or an `__all__` that is not read.
    Unknown,
}

impl<'a> Export<'a> {
    fn uncertain(self) -> Self {
        match self {
            Export::Found(hits, _) => Export::Found(hits, false),
            other => other,
        }
    }

    /// Either of two sources can supply the name.
    fn or(self, other: Self) -> Self {
        use Export::*;
        match (self, other) {
            (Found(mut a, x), Found(b, y)) => {
                for hit in b {
                    if !a.iter().any(|h| std::ptr::eq(h.1, hit.1)) {
                        a.push(hit);
                    }
                }
                let one = a.len() == 1;
                Found(a, x && y && one)
            }
            (Found(a, x), Absent) | (Absent, Found(a, x)) => Found(a, x),
            (Found(a, _), Unknown) | (Unknown, Found(a, _)) => Found(a, false),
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

/// Whether `n` stands in the module path of an import statement of any form.
/// There it names a module, never what a re-export or a star import binds
/// under the same spelling.
pub(super) fn python_on_path(f: &File, n: &Occurrence) -> bool {
    (f.symbols.imports.iter())
        .chain(&f.symbols.python_stars)
        .any(|i| i.path.contains(&n.byte))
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

/// Answers kept for the index as it is, by file id: what a module binds a
/// name to, and the files a module name denotes from a directory.
#[derive(Default)]
pub(in crate::navigation) struct PythonExports {
    namespaces: HashMap<usize, HashMap<Box<str>, Kept>>,
    modules: HashMap<Box<str>, HashMap<Box<str>, Vec<usize>>>,
    loaded: HashMap<(usize, u32), Option<Arc<HashSet<usize>>>>,
}

#[derive(Clone)]
enum Kept {
    // Files and declaration positions.
    Found(Vec<(usize, u32)>, bool),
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
        let ids = kept.unwrap_or_else(|| {
            let mut ids = Vec::new();
            for stem in python_stems(dir, module) {
                for end in ["/__init__.py", "/__init__.pyi", ".py", ".pyi"] {
                    if let Some(&id) = self.paths.get(&format!("{stem}{end}"))
                        && self.files[id].symbols.grammar == Grammar::Python
                    {
                        ids.push(id);
                    }
                }
            }
            (self.kept().modules.entry(dir.into()).or_default()).insert(module.into(), ids.clone());
            ids
        });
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

    /// What the module file `m` binds `name` to, for a use in the file at
    /// `from`.
    pub(super) fn python_namespace<'a>(
        &'a self,
        from: &str,
        m: &'a File,
        name: &'a str,
    ) -> Export<'a> {
        if !self.submodule_settled(from, m, name) {
            return Export::Unknown;
        }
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
        if files.is_empty() || !files.iter().all(|m| self.submodule_settled(from, m, name)) {
            return Export::Unknown;
        }
        files
            .into_iter()
            .map(|m| self.namespace(m, name, seen))
            .reduce(Export::or)
            .unwrap_or(Export::Unknown)
    }

    /// Whether `from P import name`, run by the file at `from` where `m` is
    /// P's `__init__`, surely takes what `m` binds `name` to although P has a
    /// submodule `name`. Loading that submodule sets P's attribute, whoever
    /// loads it and when, so this holds only where P binds the name just by
    /// `from .name import name`, which loads the submodule and binds over it
    /// in one statement, does not take the submodule by name, and does not
    /// load `from` before that line.
    fn submodule_settled(&self, from: &str, m: &File, name: &str) -> bool {
        let Some(package) =
            (m.path.strip_suffix("/__init__.py")).or_else(|| m.path.strip_suffix("/__init__.pyi"))
        else {
            return true;
        };
        let sub = format!("{package}/{name}");
        if !["/__init__.py", "/__init__.pyi", ".py", ".pyi"]
            .iter()
            .any(|end| self.paths.contains_key(&format!("{sub}{end}")))
        {
            return true;
        }
        let module = |i: &&Import| i.scope.start == 0 && !i.local && i.class.is_none();
        let mut imports = (m.symbols.imports.iter())
            .filter(module)
            .filter(|i| python::binding(&i.alias) == name)
            .peekable();
        let takes = |i: &Import| {
            i.name == name
                && python_stems(package, &i.module)
                    .iter()
                    .any(|s| s == package)
        };
        let Some(line) = imports.peek().map(|i| i.byte) else {
            return false;
        };
        imports.all(|i| i.name == name && python_stems(package, &i.module).contains(&sub))
            && !m.symbols.imports.iter().any(takes)
            && self.paths.get(from).is_none_or(|id| {
                (self.python_loaded(m, package, line)).is_some_and(|loaded| !loaded.contains(id))
            })
    }

    /// The files P's `__init__` `m` can load up to the statement at
    /// `before`, itself or through the modules it loads: they can run while
    /// P is importing. Every import written at module level, in a class body
    /// or in a function called at module level counts as run. `None`: any
    /// file can, because the walk reaches a module it cannot read, or one
    /// that imports by computed name at module level.
    fn python_loaded(&self, m: &File, package: &str, before: u32) -> Option<Arc<HashSet<usize>>> {
        let id = *self.paths.get(&m.path)?;
        if let Some(kept) = self.kept().loaded.get(&(id, before)) {
            return kept.clone();
        }
        // P and the packages around it are running already.
        let running = |g: &File| {
            (g.path.strip_suffix("/__init__.py"))
                .or_else(|| g.path.strip_suffix("/__init__.pyi"))
                .is_some_and(|d| package == d || package.starts_with(&format!("{d}/")))
        };
        // An absolute import the index cannot resolve may be of P's own package.
        let own = |module: &str| (package.split('/')).any(|c| module.split('.').next() == Some(c));
        let mut loaded = HashSet::new();
        let mut all = false;
        let (mut todo, mut walked) = (vec![m], Vec::new());
        // Functions called at module level in a walked module, by name.
        let mut called = HashSet::new();
        loop {
            let known = called.len();
            while let Some(f) = todo.pop()
                && !all
            {
                walked.push(f);
                let here = |byte: u32| !std::ptr::eq(f, m) || byte <= before;
                called.extend(
                    (f.symbols.names.iter())
                        .filter(|o| o.role == Role::Call && o.body_start == 0 && here(o.byte))
                        .map(|o| &*o.name),
                );
                // Whether the function whose body starts at `start` runs.
                let mut functions = (f.symbols.definitions.values().flatten())
                    .filter(|d| matches!(d.kind, Kind::Function | Kind::Method))
                    .map(|d| &f.symbols.names[d.pos as usize])
                    .collect::<Vec<_>>();
                functions.sort_by_key(|o| o.byte);
                let runs = |start: u32| {
                    let k = functions.partition_point(|o| o.byte < start);
                    k > 0 && called.contains(&*functions[k - 1].name)
                };
                let computed = |o: &&Occurrence| match &*o.name {
                    "__import__" => true,
                    "import_module" => (f.symbols.imports.iter()).any(|i| i.module == "importlib"),
                    _ => false,
                };
                all |= f.symbols.uncertain_bindings
                    || (f.symbols.names.iter())
                        .filter(computed)
                        .any(|o| o.role == Role::Call && o.body_start == 0 && here(o.byte));
                let dir = directory(&f.path);
                for i in (f.symbols.imports.iter().chain(&f.symbols.python_stars))
                    .filter(|i| here(i.byte) && (!i.local || runs(i.scope.start)))
                {
                    all |= !i.module.starts_with('.')
                        && own(&i.module)
                        && self.python_modules(dir, &i.module).is_empty();
                    // `import a.b` runs `a` and `a.b`, and `from a import b` can load `a.b`.
                    let dot = if i.module.ends_with('.') { "" } else { "." };
                    let member = format!("{}{dot}{}", i.module, i.name);
                    let prefixes = (i.module.match_indices('.'))
                        .filter(|&(k, _)| k > 0)
                        .map(|(k, _)| &i.module[..k]);
                    let names = prefixes
                        .chain([&*i.module])
                        .chain((!matches!(&*i.name, "*" | "")).then_some(&*member));
                    for g in names.flat_map(|module| self.python_modules(dir, module)) {
                        if !running(g)
                            && let Some(&id) = self.paths.get(&g.path)
                            && loaded.insert(id)
                        {
                            todo.push(g);
                        }
                    }
                }
            }
            // A function called later can be one a module walked earlier holds.
            if all || called.len() == known {
                break;
            }
            todo = std::mem::take(&mut walked);
        }
        let loaded = (!all).then(|| Arc::new(loaded));
        (self.kept().loaded).insert((id, before), loaded.clone());
        loaded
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
        if let Some(kept) = kept {
            return match kept {
                Kept::Found(hits, certain) => Export::Found(
                    (hits.into_iter())
                        .filter_map(|(id, pos)| {
                            let f = &self.files[id];
                            let name = &f.symbols.names[pos as usize].name;
                            Some((f, f.named(name).find(|d| d.pos == pos)?))
                        })
                        .collect(),
                    certain,
                ),
                Kept::Absent => Export::Absent,
                Kept::Unknown => Export::Unknown,
            };
        }
        let cuts = seen.cuts;
        seen.stack.push(key);
        let result = self.bindings(m, name, seen);
        seen.stack.pop();
        if let Some(id) = id
            && seen.cuts == cuts
        {
            let kept = match &result {
                Export::Found(hits, certain) => Kept::Found(
                    (hits.iter())
                        .filter_map(|(f, d)| Some((*self.paths.get(&f.path)?, d.pos)))
                        .collect(),
                    *certain,
                ),
                Export::Absent => Kept::Absent,
                Export::Unknown => Kept::Unknown,
            };
            (self.kept().namespaces.entry(id).or_default()).insert(name.into(), kept);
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
        let declared = m
            .named(name)
            .filter(|d| module(&d.scope, d.local, d.class) && d.owner.is_none())
            .map(|d| (m, d))
            .collect::<Vec<_>>();
        let mut first = (declared.iter())
            .map(|(_, d)| m.symbols.names[d.pos as usize].byte)
            .min();
        let mut bindings = declared.len();
        let mut result = if declared.is_empty() {
            Export::Absent
        } else {
            Export::Found(declared, true)
        };
        let dir = directory(&m.path);
        for i in (m.symbols.imports.iter())
            .filter(|i| module(&i.scope, i.local, i.class) && python::binding(&i.alias) == name)
        {
            bindings += 1;
            first = Some(first.map_or(i.byte, |b| b.min(i.byte)));
            // `import a.b` binds the module `a`.
            let found = if i.name == "*" || i.alias != name {
                Export::Unknown
            } else {
                match self.exports(&m.path, &i.module, &i.name, seen) {
                    // A submodule, or an import that fails.
                    Export::Absent => Export::Unknown,
                    found if i.conditional => found.uncertain(),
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
                let found = self.star(dir, star, name, seen);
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
                Member::Yes | Member::Public => self.namespace(m, name, seen),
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
                Export::Found(hits, certain) => {
                    let hits = (hits.into_iter())
                        .filter(|(_, d)| accepts_use(g, n, d.kind))
                        .collect::<Vec<_>>();
                    if hits.is_empty() {
                        Export::Unknown
                    } else {
                        Export::Found(hits, certain)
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
            Export::Absent => None,
            // The star import ran after every declaration and replaced it.
            Export::Found(mut hits, true) => {
                hits.truncate(LIMIT + 1);
                Some(answer(hits, badge(true)))
            }
            Export::Found(hits, false) => {
                let mut all = scoped.to_vec();
                all.extend(hits);
                Some(answer(all, Badge::BestMatches))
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
