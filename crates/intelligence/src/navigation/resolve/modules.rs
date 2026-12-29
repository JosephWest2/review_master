//! Resolve imports only against files in this index. Paths never reach the filesystem.
use super::reexports::{Export, python_import_at};
use super::*;
use std::borrow::Cow;

use gomod::Found;

fn join(dir: &str, rest: &str) -> String {
    match (dir, rest) {
        (d, "") => d.to_owned(),
        ("", r) => r.to_owned(),
        (d, r) => format!("{d}/{r}"),
    }
}

/// What a name taken from the module of a Python import can be, by the file,
/// the address of the import and the name. Files with the same content share
/// their imports.
pub(crate) type PythonNamed<'a> = HashMap<(&'a str, usize, &'a str), (Vec<Hit<'a>>, bool)>;

/// By a Go file's path and a name, the imports that bind the name or that an
/// unread file may change, each with both.
pub(crate) type GoBound<'a> = HashMap<(&'a str, &'a str), Vec<(&'a Import, bool, bool)>>;

impl Index {
    /// Where the go command finds the package an import of the file at
    /// `from` names. Imports are resolved once at the end of the build; a
    /// lookup during the build resolves on the spot.
    pub(super) fn go_import(&self, from: &str, module: &str) -> Cow<'_, Found> {
        let dir = directory(from);
        match self.go_found.get(dir).and_then(|m| m.get(module)) {
            Some((found, unread)) => {
                self.note(*unread);
                Cow::Borrowed(found)
            }
            None => Cow::Owned(self.go_find(dir, module)),
        }
    }

    /// The directory of the snapshot the go command builds the import from.
    pub(super) fn go_path(&self, from: &str, module: &str) -> Option<Cow<'_, str>> {
        match self.go_import(from, module) {
            Cow::Borrowed(Found::Dir(d)) => Some(Cow::Borrowed(d)),
            Cow::Owned(Found::Dir(d)) => Some(Cow::Owned(d)),
            _ => None,
        }
    }

    /// The file's module is the nearest `go.mod` above `dir`. A `go.work` that
    /// uses it builds every module it uses from its own directory. A package
    /// belongs to the longest module path that prefixes it: one built here
    /// (unless the directory has a `go.mod` of its own), a replaced one or a
    /// required one. Without a `go.mod` that names a module, imports under the
    /// root module's path, or naming a directory, are in the snapshot. A copy
    /// under `vendor/` that the go command builds comes before all of these.
    pub(in crate::navigation) fn go_find(&self, dir: &str, module: &str) -> Found {
        // A vendored file is built for what its `vendor/` is beside. Manifests
        // that came with the copies say nothing.
        let home = std::iter::successors(Some(dir), |d| (!d.is_empty()).then(|| directory(d)))
            .filter(|d| d.rsplit('/').next() == Some("vendor"))
            .map(directory)
            .filter(|d| {
                self.file_at(&join(d, "vendor/modules.txt"));
                self.go_vendors.contains_key(*d)
            })
            .last();
        let dir = home.unwrap_or(dir);
        let main = self.go_above(dir, "go.mod", &self.go_mods);
        let above = main.map_or(dir, |(d, _)| d);
        let work = (self.go_above(above, "go.work", &self.go_works)).filter(|(d, w)| {
            // A workspace need not use the directory it is in.
            home == Some(d) || main.is_some_and(|(m, _)| w.uses.iter().any(|u| u == m))
        });
        if let Some((beside, manifest)) =
            work.or_else(|| main.and_then(|(d, m)| Some((d, m.as_ref()?))))
        {
            let copy = join(beside, &format!("vendor/{module}"));
            if manifest.vendors && self.go_directories.contains_key(&copy) {
                self.file_at(&join(beside, "vendor/modules.txt"));
                let vendor = self.go_vendors.get(beside);
                if vendor
                    .is_some_and(|v| v.workspace == work.is_some() && v.packages.contains(module))
                {
                    return Found::Dir(copy);
                }
            }
        }
        let Some((main, Some(m))) = main else {
            self.file_at("go.mod");
            let path = match &self.go_module {
                Some(root) if root == module => Some(""),
                Some(root) => module.strip_prefix(root).and_then(|p| p.strip_prefix('/')),
                None => self.go_directories.contains_key(module).then_some(module),
            };
            return path.map_or(Found::Outside, |p| Found::Dir(p.to_owned()));
        };
        // Beside the `go.work` or `go.mod` that applies. With one, Go builds
        // the copy there of a replaced module, and never the directory.
        let vendor = join(work.map_or(main, |(d, _)| d), "vendor/");
        let work = work.map(|(_, w)| w);
        let alone = [main.to_owned()];
        let used = work.map_or(&alone[..], |w| &w.uses);
        for u in used {
            self.file_at(&join(u, "go.mod"));
        }
        let mods = || {
            used.iter()
                .filter_map(|u| Some((u, self.go_mods.get(u)?.as_ref()?)))
        };
        // A directory with no Go files here cannot be built from here.
        let from = |dir: Option<String>| {
            dir.filter(|dir| self.go_directories.contains_key(dir))
                .map_or(Found::Outside, Found::Dir)
        };
        let mut dirs = vec![];
        let mut prefix = module;
        while !prefix.is_empty() {
            let rest = module[prefix.len()..].trim_start_matches('/');
            let built: Vec<_> = mods().filter(|(_, o)| o.path == prefix).collect();
            // A replacement in the `go.work` itself is not followed.
            if let Some(to) = work.and_then(|w| w.replaces.get(prefix))
                && !built.iter().any(|(u, _)| Some(*u) == to.as_ref())
            {
                dirs.extend(to.as_ref().map(|to| join(to, rest)));
                break;
            }
            if let [(u, _)] = built[..] {
                let dir = join(u, rest);
                let owner = self.go_above(&dir, "go.mod", &self.go_mods);
                if owner.is_some_and(|(o, _)| o == u) {
                    return match u == main {
                        true => Found::Dir(dir),
                        false => from(Some(dir)),
                    };
                }
            }
            if !built.is_empty() {
                break;
            }
            let required = m.requires.get(prefix);
            match m.replaces.get(prefix) {
                Some(to) => {
                    let dir = to.as_ref().map(|to| join(to, rest));
                    // Another used module can raise the version, and a line
                    // for the lower one then no longer applies.
                    if mods()
                        .all(|(_, o)| o.requires.get(prefix).is_none_or(|v| Some(v) == required))
                        && !(dir.is_some() && self.go_below(&vendor))
                    {
                        return from(dir);
                    }
                    dirs.extend(dir);
                    break;
                }
                None if required.is_some() => break,
                None => prefix = &prefix[..prefix.rfind('/').unwrap_or(0)],
            }
        }
        // From the module cache, unless modules here declare the path. An
        // unread `go.mod` could be one.
        self.note(self.unread_paths.iter().any(|p| p.ends_with("go.mod")));
        dirs.extend(self.go_mods.iter().filter_map(|(d, m)| {
            let rest = module.strip_prefix(&m.as_ref()?.path)?;
            let rest = rest.strip_prefix('/').or(rest.is_empty().then_some(""))?;
            Some(join(d, rest))
        }));
        dirs.retain(|dir| self.go_directories.contains_key(dir));
        dirs.sort();
        dirs.dedup();
        if dirs.is_empty() {
            return Found::Outside;
        }
        dirs.insert(0, vendor + module);
        Found::Copies(dirs)
    }

    /// The nearest directory at or above `dir` with the manifest `name`, and
    /// what it says. An unread one on the way marks the answer.
    fn go_above<'a, T>(
        &self,
        dir: &str,
        name: &str,
        manifests: &'a HashMap<String, T>,
    ) -> Option<(&'a str, &'a T)> {
        std::iter::successors(Some(dir), |d| (!d.is_empty()).then(|| directory(d)))
            .find_map(|d| {
                if !self.unread_paths.is_empty() {
                    self.file_at(&join(d, name));
                }
                manifests.get_key_value(d)
            })
            .map(|(k, m)| (k.as_str(), m))
    }

    /// Whether the import binds `name` in `f`. A Go import with no name binds
    /// the name in the `package` clause of its directory, or of its copy under
    /// `vendor/`. A directory outside the snapshot keeps the last segment of
    /// its path, and also takes the name the go command assumes for a major
    /// version suffix or a gopkg.in path, unless another import of the file
    /// or a declaration of the package already has that name.
    /// `renamed` is `self.go_renamed.get(name)`, and `spelled` whether an unread
    /// Go file spells the name. The caller looks both up once for all the
    /// imports of a file. The directory is looked up only where it
    /// can change the answer.
    pub(super) fn binds(
        &self,
        f: &File,
        i: &Import,
        name: &str,
        renamed: Option<&Vec<String>>,
        spelled: bool,
    ) -> bool {
        if !i.implicit {
            return i.alias == name;
        }
        // An implicit binding comes from the package declaration, which
        // can be absent from both the name and directory indexes.
        if self.unread.contains_key(&Grammar::Go)
            && (i.alias == name
                || renamed.is_some()
                || spelled
                || go_assumed(&i.module) == Some(name))
        {
            self.go_unread(&i.module, self.go_path(&f.path, &i.module).as_deref());
        }
        if i.alias == name {
            // Two imports cannot bind one name: an explicit alias decides.
            if (f.symbols.imports.iter()).any(|o| !o.implicit && o.alias == name) {
                return false;
            }
            if !self.go_moved.contains(name) && self.go_module.as_deref() != Some(&i.module) {
                return true;
            }
        // Only an assumed name ends a path with a digit.
        } else if !i.module.ends_with(|c: char| c.is_ascii_digit())
            && !renamed.is_some_and(|keys| {
                let dir = self.go_package_dir(&f.path, &i.module);
                keys.iter().any(|k| **k == *dir)
            })
        {
            return false;
        }
        match self.go_package(&f.path, &i.module) {
            Some(Some(declared)) => declared == name,
            // No single package in the directory, as on `main`.
            Some(None) => i.alias == name,
            None => {
                i.alias == name
                    || go_assumed(&i.module) == Some(name)
                        // An unread file of the package can declare it.
                        && !self.unsure_in_package(directory(&f.path), name)
                        && !f.symbols.imports.iter().any(|o| {
                            !std::ptr::eq(o, i)
                                && (o.alias == name
                                    || o.implicit
                                        && self.go_package(&f.path, &o.module) == Some(Some(name)))
                        })
                        && !self
                            .candidates(f, name)
                            .any(|(o, d)| d.owner.is_none() && package(f, o))
            }
        }
    }

    /// The directory whose `package` clause names an import: the one it is
    /// built from, or its copy under the root `vendor/`.
    fn go_package_dir(&self, from: &str, module: &str) -> Cow<'_, str> {
        (self.go_path(from, module)).unwrap_or_else(|| format!("vendor/{module}").into())
    }

    /// The package an imported Go directory in the snapshot declares, if it
    /// declares one. `package main` names no importable package, so it counts
    /// only alone.
    fn go_package(&self, from: &str, module: &str) -> Option<Option<&str>> {
        let names = self.go_packages.get(&*self.go_package_dir(from, module))?;
        let mut names = names.iter().filter(|p| *p != "main" || names.len() == 1);
        Some(
            names
                .next()
                .filter(|_| names.next().is_none())
                .map(String::as_str),
        )
    }

    pub(super) fn imported<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: Option<&'a str>,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<Answer<'a>> {
        // A JSX attribute or a destructuring key names a property, never
        // an imported binding of the same spelling.
        if receiver.is_none()
            && n.role == Role::Member
            && family(f.symbols.grammar) == Grammar::Typescript
        {
            return None;
        }
        let name = receiver.unwrap_or(&n.name);
        if f.symbols.grammar == Grammar::Go {
            let bound = self.go_bound(f, name, expand).into_iter();
            let bound = bound.filter(|(i, ..)| i.visible_at(n));
            if receiver.is_some() {
                let imports = bound.filter_map(|(i, binds, unread)| {
                    self.note(unread);
                    binds.then_some((f, i))
                });
                return self.resolve_imports(f, n, receiver, imports, Vec::new(), expand);
            }
            let bound = bound.collect::<Vec<_>>();
            let packages = bound.iter().filter(|(_, binds, _)| *binds);
            let packages = packages.map(|&(i, ..)| i).collect::<Vec<_>>();
            // No two imports of a file bind one name. Only the one that does
            // can be in doubt, and not where it spells the name.
            let doubt = |&(i, binds, unread): &(&Import, bool, bool)| match packages.len() {
                1 => binds && unread && i.alias != name,
                _ => unread,
            };
            self.note(bound.iter().any(doubt));
            return self.go_package_name(f, &packages);
        }
        let imports = f.symbols.imports.iter().map(|i| (f, i));
        let imports = imports.filter(|(_, i)| {
            !i.commonjs
                && (!i.function || n.role == Role::Call)
                && (i.global || i.visible_at(n))
                && (i.alias == "*" || self.binds(f, i, name, None, false))
        });
        self.resolve_imports(f, n, receiver, imports, Vec::new(), expand)
    }

    /// The entry of `GoBound` for `name` in `f`, settled once in a response:
    /// large files use few names many times, and have many imports.
    fn go_bound<'a>(
        &'a self,
        f: &'a File,
        name: &'a str,
        expand: &mut Expansion<'a, '_>,
    ) -> Vec<(&'a Import, bool, bool)> {
        let settle = || {
            let renamed = self.go_renamed.get(name);
            let spelled = self.spelled_unread(Grammar::Go, name);
            let imports = f.symbols.imports.iter().map(|i| {
                let (binds, unread) =
                    unread::noting(|| i.alias == "*" || self.binds(f, i, name, renamed, spelled));
                (i, binds, unread)
            });
            imports.filter(|&(_, b, u)| b || u).collect::<Vec<_>>()
        };
        match expand.kept() {
            Some(kept) => {
                let bound = kept.go_bound.entry((&f.path, name));
                bound.or_insert_with(settle).clone()
            }
            None => settle(),
        }
    }

    /// The declarations of `name` in the files that the module of `i` can be.
    fn python_named<'a>(
        &'a self,
        f: &'a File,
        i: &'a Import,
        name: &'a str,
        expand: &mut Expansion<'a, '_>,
    ) -> Vec<Hit<'a>> {
        let find = || {
            unread::noting(|| {
                (self.candidates(f, name))
                    .filter(|(other, d)| module_matches(self, f, other, d, i, false))
                    .collect()
            })
        };
        let (hits, unread) = match expand.kept() {
            Some(kept) => (kept
                .python_named
                .entry((&f.path, std::ptr::from_ref(i).addr(), name)))
            .or_insert_with(find)
            .clone(),
            None => find(),
        };
        self.note(unread);
        hits
    }

    /// A Go package is a directory, so its name leads to the line in the same
    /// file that imports it.
    fn go_package_name<'a>(&self, f: &'a File, imports: &[&'a Import]) -> Option<Answer<'a>> {
        let line = |i: &&'a Import| Location {
            span: Span {
                line: i.line,
                columns: [1, 0],
            },
            signature: Some(&i.statement),
            ..f.start()
        };
        match imports {
            [] => None,
            [i] => {
                // Doubt about where it is does not change the line. A package
                // whose files were all skipped still has its directory.
                let (outside, unread) =
                    unread::noting(|| *self.go_import(&f.path, &i.module) == Found::Outside);
                Some(Answer::Jump {
                    badge: match outside && !unread && !self.incomplete {
                        true => Badge::External,
                        false => Badge::Resolved,
                    },
                    target: line(i),
                })
            }
            several => Some(Answer::Matches {
                badge: Badge::BestMatches,
                targets: several.iter().map(line).collect(),
                truncated: false,
            }),
        }
    }

    /// The module file that a Python `from pkg import sub` names, when the
    /// package neither declares nor rebinds a `sub` and `pkg/sub/__init__.py`
    /// or `pkg/sub.py` is in the snapshot. As in Python, the package wins.
    pub(super) fn python_submodule(&self, f: &File, i: &Import) -> Option<&File> {
        if f.symbols.grammar != Grammar::Python || matches!(&*i.name, "" | "*") {
            return None;
        }
        if self
            .candidates(f, &i.name)
            .any(|(other, d)| module_matches(self, f, other, d, i, true))
        {
            return None;
        }
        let dir = directory(&f.path);
        // An import in the package, or a star import, can rebind the name.
        // `from . import sub` in the package binds the same submodule.
        let rebinds = python_stems(dir, &i.module).into_iter().any(|stem| {
            self.file_at(&format!("{stem}/__init__.py"))
                .is_some_and(|id| {
                    let package = &self.files[id];
                    package.symbols.uncertain_bindings
                        || !package.symbols.python_stars.is_empty()
                        || python_import_rebinds(package, &stem, &i.name)
                })
        });
        if rebinds {
            return None;
        }
        let module = if i.module.ends_with('.') {
            format!("{}{}", i.module, i.name)
        } else {
            format!("{}.{}", i.module, i.name)
        };
        python_stems(dir, &module)
            .into_iter()
            .find_map(|stem| {
                (self.file_at(&format!("{stem}/__init__.py")))
                    .or_else(|| self.file_at(&format!("{stem}.py")))
            })
            .map(|id| &self.files[id])
    }

    /// Whether Python import `i` can answer for `n`, a name in the module
    /// path of import `path`: it binds the module the path names up to `n`,
    /// or `n` ends the path and `i` imports a member of that module, such as
    /// `from socket import socket`, that is not itself a submodule.
    pub(super) fn binds_path_module(
        &self,
        f: &File,
        n: &Occurrence,
        path: &Import,
        i: &Import,
    ) -> bool {
        let end = (n.byte - path.path.start) as usize + n.name.len();
        let Some(prefix) = path.module.get(..end).filter(|p| p.ends_with(&*n.name)) else {
            return false;
        };
        let dir = directory(&f.path);
        let named = python_stems(dir, prefix);
        let same = |module: &str| python_stems(dir, module).iter().any(|s| named.contains(s));
        match &*i.name {
            "*" if i.alias == i.module => same(i.module.split('.').next().unwrap_or_default()),
            "*" => same(&i.module),
            name if same(&format!(
                "{}{}{name}",
                i.module,
                if i.module.ends_with('.') { "" } else { "." }
            )) =>
            {
                true
            }
            _ => {
                end == path.module.len()
                    && (std::ptr::eq(i, path) || i.name == n.name.as_ref() && same(&i.module))
                    && self.python_submodule(f, i).is_none()
            }
        }
    }

    /// The name `from M import N` takes is what that statement imports.
    /// When it finds neither a declaration nor a submodule, the answer is
    /// nothing if `M` is in the snapshot or the import is renamed (an
    /// outside answer there would be about the alias). Otherwise it stays
    /// outside, and the name answers as an unrenamed import always has.
    pub(super) fn python_imported<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        i: &'a Import,
    ) -> Option<Answer<'a>> {
        let own = self.resolve_imports(
            f,
            n,
            None,
            std::iter::once((f, i)),
            Vec::new(),
            &mut Expansion::Names,
        );
        let here = || {
            let stems = python_stems(directory(&f.path), &i.module);
            stems.iter().any(|s| {
                ["py", "pyi"].iter().any(|e| {
                    self.file_at(&format!("{s}.{e}")).is_some()
                        || self.file_at(&format!("{s}/__init__.{e}")).is_some()
                })
            })
        };
        match own {
            Some(Answer::Outside { .. }) if i.name != i.alias || here() => None,
            own => own,
        }
    }

    pub(super) fn resolve_imports<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: Option<&str>,
        imports: impl Iterator<Item = (&'a File, &'a Import)>,
        mut hits: Vec<Hit<'a>>,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        let name = &*n.name;
        let mut outside = None;
        // A competing local binding remains ambiguous even if the import
        // names a module for which there is no declaration to list.
        let mut unresolved = !hits.is_empty();
        // A Rust type parameter hides every import of its name.
        if g == Grammar::Rust
            && receiver.is_none()
            && (f.named(name)).any(|d| d.type_parameter && d.scope.contains(&n.byte))
        {
            return None;
        }
        let class = f.class_lookup(n, receiver.unwrap_or(name));
        let mut modules = Vec::new();
        let mut reexported = false;
        let on_path = g == Grammar::Python
            && python_import_at(f, n).is_some_and(|i| i.path.contains(&n.byte));
        let mut statics = false;
        let mut crossed = false;
        let (mut globs, mut named) = (false, false);
        // What a name in a macro's tokens or a pattern is, is unknown, and
        // an attribute's name is a macro that can be a function.
        let vague = (f.symbols.rust_vague).binary_search(&n.byte).is_ok();
        let attribute = (f.symbols.rust_attributes).binary_search(&n.byte).is_ok();
        let mut unsure = matches!(g, Grammar::C | Grammar::Cpp) && self.unsure(g, name);
        // Other crates are reached only through an import that binds the
        // name here: not another `use` statement's, nor a path segment inside
        // a `use`, nor one in an inline module the name is outside, nor where
        // an unread nested group can bind it.
        let uses = &f.symbols.rust_uses;
        let statement = uses
            .get(uses.partition_point(|u| u.0.end <= n.byte))
            .filter(|u| u.0.contains(&n.byte));
        let unread =
            (f.symbols.rust_unread.iter()).any(|(s, w)| s.contains(&n.byte) && &**w == name);
        // An imported macro is named only by `name!` or in a `use` (only Rust
        // macros are found here), and a Rust type is never a module: `&str`
        // with a module `str` imported is the primitive.
        let takes = |d: &Definition| {
            let bare = n.role != Role::Macro && statement.is_none();
            (accepts_use(g, n, d.kind) || go_value_as_type(g, n, d.kind))
                && !(bare && d.kind == Kind::Macro)
                && !(g == Grammar::Rust && n.role == Role::Type && d.kind == Kind::Module)
        };
        for (origin, i) in imports {
            let uses = &origin.symbols.rust_uses;
            let own = uses.binary_search_by_key(&i.byte, |u| u.0.start).ok();
            let crates = !unread
                && statement.is_none_or(|u| u.0.start == i.byte && i.imported.contains(&n.byte))
                && own.is_none_or(|k| uses[k].1.contains(&n.byte));
            unresolved |= class.conditional(i.class, i.byte, n);
            let go = (g == Grammar::Go).then(|| self.go_import(&origin.path, &i.module));
            unsure |= match go.as_deref() {
                Some(Found::Dir(dir)) => self.unsure_in_package(dir, name),
                Some(Found::Copies(dirs)) => {
                    (dirs.iter()).any(|dir| self.unsure_in_package(dir, name))
                }
                // No file of the repository is in that package.
                Some(Found::Outside) => false,
                // An include is read only at its own path, noted below.
                _ if matches!(g, Grammar::C | Grammar::Cpp) => false,
                _ => self.unsure_import(g, name, i),
            };
            let wild = i.alias == "*";
            if receiver.is_some() && (wild || (!i.name.is_empty() && i.name != "*")) {
                // `from pkg import sub` then `sub.run()`: a member of the module.
                if !wild && let Some(module) = self.python_submodule(origin, i) {
                    let mut found = module
                        .named(name)
                        .filter(|d| !d.local && d.owner.is_none() && accepts_use(g, n, d.kind))
                        .map(|d| (module, d))
                        .collect::<Vec<_>>();
                    // The module may re-export the member.
                    if !found.is_empty() {
                        modules.extend(self.python_collision(module, name));
                    } else if let Export::Found(more, certain, files) =
                        self.python_namespace(module, name)
                    {
                        modules.extend(files);
                        found = more;
                        found.retain(|(_, d)| accepts_use(g, n, d.kind));
                        unresolved |= !certain;
                    }
                    reexported |= found.is_empty();
                    // Two statements can import the same module.
                    for (module, d) in found {
                        if !hits.iter().any(|&(_, h)| std::ptr::eq(h, d)) {
                            hits.push((module, d));
                        }
                    }
                }
                continue;
            }
            // A copy here may not be what the go command downloads.
            unresolved |= matches!(go.as_deref(), Some(Found::Copies(_)));
            if go.as_deref() == Some(&Found::Outside) && !unsure {
                outside = Some(Answer::Outside {
                    path: Some(&origin.path),
                    line: Some(i.line),
                    statement: &i.statement,
                    reference: None,
                });
                continue;
            }
            let wanted = if matches!(&*i.name, "*" | "static" | "default" | "") {
                name
            } else {
                &i.name
            };
            if wild && g == Grammar::Rust {
                globs = true;
                continue;
            }
            named |= g == Grammar::Rust;
            // A module binding names the module itself, never a declaration
            // that happens to share the local alias.
            if receiver.is_none() && i.name == "*" && !wild {
                continue;
            }
            if matches!(g, Grammar::C | Grammar::Cpp) {
                if let Some(path) = relative(directory(&f.path), &i.module)
                    && let Some(id) = self.file_at(&path)
                    && compatible(f, &self.files[id])
                {
                    let other = &self.files[id];
                    for d in other.named(wanted).filter(|d| {
                        !d.local
                            && (d.owner.is_none() || c_enum_constant(other, d))
                            && accepts_use(g, n, d.kind)
                    }) {
                        if hits.len() > LIMIT {
                            return Some(answer(hits, Badge::BestMatches));
                        }
                        hits.push((other, d));
                    }
                }
                continue;
            }
            let (mut found, mut unfollowed) = (false, false);
            if family(g) == Grammar::Typescript {
                // A default import takes the module's `default`, under any
                // local name.
                let wanted = if receiver.is_none() && i.name == "default" {
                    "default"
                } else {
                    wanted
                };
                if let Some(answer) = self.required(origin, i, wanted) {
                    return Some(answer);
                }
                // Another package's import says nothing about `pkg.T`.
                let ambient = (self.js_ambient.get(i.module.as_str()))
                    .filter(|_| n.kind != OccurrenceKind::Unbound);
                // An unread file can declare the package too.
                unsure |= !i.module.starts_with('.') && self.spells_all(g, &i.module);
                let exported = if let Some(module) = ambient {
                    module.get(wanted)
                } else {
                    self.js_imported(origin, &i.module, wanted)
                };
                unresolved |= exported.uncertain;
                unsure |= self.note(exported.unread);
                for hit in exported
                    .decls
                    .iter()
                    .filter_map(|&d| self.js_declaration(d))
                {
                    if accepts_use(g, n, hit.1.kind)
                        && !hits.iter().any(|&(file, def)| {
                            std::ptr::eq(file, hit.0) && std::ptr::eq(def, hit.1)
                        })
                    {
                        found = true;
                        hits.push(hit);
                    }
                }
                for &module in &exported.modules {
                    let module = &self.files[module as usize];
                    found = true;
                    if !modules.iter().any(|&m: &&File| std::ptr::eq(m, module)) {
                        modules.push(module);
                    }
                }
                if hits.len() > LIMIT {
                    return Some(answer(hits, Badge::BestMatches));
                }
            }
            let dirs = match go.as_deref() {
                Some(Found::Dir(dir)) => std::slice::from_ref(dir),
                Some(Found::Copies(dirs)) => dirs,
                _ => &[],
            };
            let go_hits = go.is_some().then(|| self.go_declared(dirs, wanted));
            let python = (g == Grammar::Python).then(|| self.python_named(f, i, wanted, expand));
            let others = (go.is_none() && python.is_none()).then(|| {
                self.candidates(f, wanted)
                    .filter(|_| family(g) != Grammar::Typescript)
            });
            let others = others.into_iter().flatten();
            let settled = go_hits.into_iter().flatten();
            for (other, d) in settled.chain(python.into_iter().flatten()).chain(others) {
                if !takes(d) {
                    continue;
                }
                let here = match g {
                    Grammar::Go => d.owner.is_none(),
                    Grammar::Python => true,
                    _ => module_matches(self, f, other, d, i, crates),
                };
                if !here {
                    continue;
                }
                if g == Grammar::Python {
                    modules.extend(self.python_collision(other, wanted));
                }
                found = true;
                statics |= g == Grammar::Java && i.name == "static";
                if g == Grammar::Rust
                    && crates
                    && let Some(lib) =
                        self.rust_crate(&f.path, i.module.split("::").next().unwrap_or_default())
                {
                    // Where the module cannot be followed, its own `use` of
                    // the name, to an item in another namespace, keeps the
                    // list. A macro's is the crate root's.
                    let module = match d.kind {
                        Kind::Macro => self.file_at(lib).map(|id| &self.files[id]),
                        _ => Some(other),
                    };
                    unfollowed |=
                        n.role == Role::Read && module.is_some_and(|m| rust_binds(m, wanted));
                    crossed = true;
                }
                if !hits
                    .iter()
                    .any(|&(file, def)| std::ptr::eq(file, other) && std::ptr::eq(def, d))
                {
                    hits.push((other, d));
                }
                if hits.len() > LIMIT {
                    return Some(answer(hits, Badge::BestMatches));
                }
            }
            // The module the path names also binds names through its own
            // `use` declarations and globs, which can be followed, or not.
            let module = (g == Grammar::Rust && crates && !vague)
                .then(|| self.rust_export(origin, i, wanted, expand))
                .flatten();
            // A name that may not be a path at all is not followed.
            reexported |= unfollowed && module.is_none();
            if let Some((module, export)) = module {
                // Where the module binds the name through a `use`, following
                // it settles the answer, or keeps the list when it cannot. An
                // attribute names a macro.
                let binds = |j: &Import| {
                    Self::rust_outside(module, j.byte) && (j.alias == wanted || j.alias == "*")
                };
                let spaces = rust_modules::spaces(f, n, statement.is_some());
                // Code that compiles has the macro an attribute names.
                let macros = !attribute || export.hits.iter().any(|(_, d)| d.kind == Kind::Macro);
                reexported |=
                    module.symbols.imports.iter().any(binds) && !(export.settles(spaces) && macros);
                let fits = |d: &Definition| takes(d) && rust_modules::space(d) & spaces != 0;
                for (other, d) in export.hits.into_iter().filter(|(_, d)| fits(d)) {
                    found = true;
                    if !hits.iter().any(|&(_, h)| std::ptr::eq(h, d)) {
                        hits.push((other, d));
                    }
                }
            }
            if !found && !wild {
                // `from pkg import Model` where `pkg/__init__.py` imports it.
                if g == Grammar::Python
                    && !on_path
                    // `import a.b as s` takes b from a's namespace. The
                    // physical subpackage alone cannot answer for s.
                    && !(receiver.is_some() && i.module.rsplit_once('.').is_some_and(|(parent, child)| {
                        self.python_modules(directory(&origin.path), parent).iter().any(|m| {
                            python_import_rebinds(m, directory(&m.path), child)
                        })
                    }))
                    && let Export::Found(more, certain, files) =
                        self.python_export(origin, &i.module, wanted)
                {
                    let mut more = more.into_iter().filter(|(_, d)| accepts_use(g, n, d.kind));
                    if let Some(first) = more.next() {
                        modules.extend(files);
                        unresolved |= !certain;
                        for hit in std::iter::once(first).chain(more) {
                            if !hits.iter().any(|&(_, h)| std::ptr::eq(h, hit.1)) {
                                hits.push(hit);
                            }
                        }
                        if hits.len() > LIMIT {
                            return Some(answer(hits, Badge::BestMatches));
                        }
                        continue;
                    }
                }
                if receiver.is_none()
                    && let Some(module) = self.python_submodule(origin, i)
                {
                    if !modules.iter().any(|&m: &&File| std::ptr::eq(m, module)) {
                        modules.push(module);
                    }
                    continue;
                }
                unresolved = true;
                let external = match family(g) {
                    Grammar::Typescript => {
                        !i.module.starts_with(['.', '/', '~', '#'])
                            && !i.module.starts_with("@/")
                            && !i.module.is_empty()
                    }
                    Grammar::Python => !i.module.starts_with('.'),
                    Grammar::Rust => {
                        matches!(i.module.split("::").next(), Some("std" | "core" | "alloc"))
                    }
                    // A function the repository's own namespace declares can
                    // sit behind a `function_exists` guard, which is not read.
                    Grammar::Php => {
                        !(i.function
                            && !i.module.is_empty()
                            && self.php_namespaces.contains(&i.module))
                    }
                    Grammar::Java => !self.java_known(&i.module) && !self.java_binds_first(f, n),
                    _ => false,
                };
                if external
                    && !unsure
                    && (g == Grammar::Java
                        || !self.declared(f, n, wanted)
                        || family(g) == Grammar::Typescript && i.name.is_empty()
                        || i.module.starts_with("node:")
                        || i.name != i.alias && !wild)
                {
                    outside = Some(Answer::Outside {
                        path: Some(&origin.path),
                        line: Some(i.line),
                        statement: &i.statement,
                        reference: self.statistics(origin, n, i),
                    });
                }
            }
        }
        // A member around the use, or an inherited one, hides a static import.
        if statics {
            for hit in self.java_hidden(f, n, true).into_iter().flatten() {
                if !hits.iter().any(|&(_, d)| std::ptr::eq(d, hit.1)) {
                    hits.push(hit);
                    unresolved = true;
                }
            }
        }
        // A `use` of another crate's macro can also bring in an item of that
        // name that a `pub use` re-exports, which is not followed.
        reexported |=
            crossed && statement.is_some() && hits.iter().all(|(_, d)| d.kind == Kind::Macro);
        // Without an import of the name, the file's globs can supply it,
        // but not to a name in a `use`, one a nested group that is not read
        // may import, or a macro, which a `macro_rules!` may name first.
        let spaces = rust_modules::spaces(f, n, false);
        if globs
            && !vague
            && !attribute
            && !named
            && statement.is_none()
            && !unread
            && n.role != Role::Macro
            && receiver.is_none()
            && let Some(export) = self.rust_globs(f, n, name, expand)
            && export.settles(spaces)
        {
            let found = export
                .hits
                .into_iter()
                .filter(|(_, d)| takes(d) && rust_modules::space(d) & spaces != 0)
                .collect::<Vec<_>>();
            if !found.is_empty() {
                let one = found.len() == 1 && !unsure;
                return Some(answer(
                    found,
                    if one {
                        Badge::Resolved
                    } else {
                        Badge::BestMatches
                    },
                ));
            }
        }
        if !modules.is_empty() {
            if let [module] = modules[..]
                && hits.is_empty()
                && !unresolved
                && !unsure
            {
                return Some(Answer::Jump {
                    badge: Badge::Resolved,
                    target: module.start(),
                });
            }
            return Some(with_modules(hits, modules));
        }
        if hits.is_empty() {
            outside
        } else if reexported {
            // The declarations found through other imports may not be the
            // member a module re-exports, so they are not the whole answer.
            None
        } else {
            Some(answer(
                hits,
                if unresolved || unsure {
                    Badge::BestMatches
                } else {
                    Badge::Resolved
                },
            ))
        }
    }
}

fn python_import_rebinds(package: &File, stem: &str, name: &str) -> bool {
    package.symbols.imports.iter().any(|p| {
        python::binding(&p.alias) == name
            && !(p.name == name
                && p.alias == name
                && python_stems(directory(&package.path), &p.module)
                    .iter()
                    .any(|s| s == stem))
    })
}

pub(super) fn with_modules<'a>(hits: Vec<Hit<'a>>, files: Vec<&'a File>) -> Answer<'a> {
    let truncated = hits.len() > LIMIT;
    let mut targets: Vec<_> = hits
        .into_iter()
        .take(LIMIT)
        .map(|(f, d)| f.location(d))
        .collect();
    for file in files {
        if !targets
            .iter()
            .any(|t| t.kind.is_none() && t.path == file.path)
        {
            targets.push(file.start());
        }
    }
    Answer::Matches {
        badge: Badge::BestMatches,
        targets,
        truncated,
    }
}

/// Whether a Rust file binds `name` with a `use` outside any function or
/// inline module.
fn rust_binds(file: &File, name: &str) -> bool {
    let uses = &file.symbols.rust_uses;
    let top = |j: &Import| {
        let k = uses.binary_search_by_key(&j.byte, |u| u.0.start);
        !j.local && k.is_ok_and(|k| uses[k].1 == (0..u32::MAX))
    };
    file.symbols
        .imports
        .iter()
        .any(|j| j.alias == name && top(j))
}

pub(super) fn relative(dir: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts = dir.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

fn module_matches(
    index: &Index,
    f: &File,
    other: &File,
    d: &Definition,
    i: &Import,
    crates: bool,
) -> bool {
    use Grammar::*;
    let m = &*i.module;
    let path = &*other.path;
    let dir = directory(&f.path);
    let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    // A Java import names a nested type, or a static member, by the path of
    // the types around it.
    if f.symbols.grammar == Java {
        return java::imports(other, d, i);
    }
    if d.owner.is_some() {
        return false;
    }
    match family(f.symbols.grammar) {
        C | Php if i.alias == "*" => relative(dir, m).as_deref() == Some(path),
        Php => other.symbols.package == m,

        Python => {
            let stem = stem.strip_suffix("/__init__").unwrap_or(stem);
            python_stems(dir, m).iter().any(|s| s == stem)
        }
        Rust => {
            let mut root = dir.to_owned();
            let (mut main, mut other, mut library) = (false, None, None);
            let mut parts = m.split("::").peekable();
            match parts.peek() {
                Some(&"crate") => {
                    (root, main, other) = crate_root(index, dir);
                    parts.next();
                }
                Some(&"self" | &"super") => {
                    if !matches!(
                        f.path.rsplit('/').next(),
                        Some("lib.rs" | "main.rs" | "mod.rs")
                    ) {
                        root = f.path.trim_end_matches(".rs").to_owned();
                    }
                    if parts.peek() == Some(&"self") {
                        parts.next();
                    }
                    while parts.peek() == Some(&"super") {
                        if root.is_empty() {
                            return false;
                        }
                        root = directory(&root).into();
                        parts.next();
                    }
                }
                // Another crate: a dependency of this file's package, or its
                // own library.
                Some(&name) => {
                    let Some(lib) = index.rust_crate(&f.path, name).filter(|_| crates) else {
                        return false;
                    };
                    (root, library) = (directory(lib).into(), Some(lib));
                    parts.next();
                }
                None => return false,
            }
            let module = parts.collect::<Vec<_>>().join("/");
            if let Some(lib) =
                library.filter(|_| module.is_empty() || !d.exported || d.kind == Kind::Macro)
            {
                // A `#[macro_export]` macro is at its crate's root, from any file.
                let at_root = match d.kind {
                    Kind::Macro => {
                        module.is_empty() && index.rust_package(path) == index.rust_package(lib)
                    }
                    _ => lib == path,
                };
                return d.exported && at_root;
            }
            [Some(root), other].into_iter().flatten().any(|root| {
                let Some(base) = relative(&root, &module) else {
                    return false;
                };
                stem == base
                    || directory(path) == base
                        && (path.rsplit('/').next() == Some("mod.rs")
                            || module.is_empty() && path.rsplit('/').next() == Some("lib.rs"))
                    || main && module.is_empty() && path == format!("{root}/main.rs")
            })
        }
        _ => false,
    }
}

/// The directory `crate::` names from a file in `dir` by Cargo's default
/// layout, whether its `main.rs` is the root, and another it may name. Under
/// `src/bin/`, `examples/`, `tests/` and `benches/`, a directory with a
/// `main.rs` is one target; any other can be a module of the targets beside it.
pub(super) fn crate_root(index: &Index, dir: &str) -> (String, bool, Option<String>) {
    let parts = dir.split('/').collect::<Vec<_>>();
    let package = |i: usize| index.rust_packages.contains(&parts[..i].join("/"));
    let srcs = || (0..parts.len()).filter(|&i| parts[i] == "src");
    let src = srcs().rev().find(|&i| package(i)).or(srcs().next());
    let kind = match src {
        Some(s) if parts.get(s + 1) == Some(&"bin") => s + 1,
        Some(s) => return (parts[..=s].join("/"), false, None),
        None => match parts
            .iter()
            .rposition(|p| matches!(*p, "examples" | "tests" | "benches"))
        {
            Some(k) => k,
            None => return (dir.into(), false, None),
        },
    };
    let shared = parts[..=kind].join("/");
    match parts.get(kind + 1) {
        Some(name) if (index.file_at(&format!("{shared}/{name}/main.rs"))).is_some() => {
            (format!("{shared}/{name}"), true, None)
        }
        Some(_) => match (kind + 2..=parts.len()).rev().find(|&i| package(i)) {
            Some(i) => (parts[..i].join("/"), false, None),
            None => (shared, false, Some(dir.into())),
        },
        None => (shared, false, None),
    }
}

/// The path stems, without an extension, that a Python module name can
/// denote from a file in `dir`.
pub(super) fn python_stems(dir: &str, m: &str) -> Vec<String> {
    let dots = m.len() - m.trim_start_matches('.').len();
    let module = m[dots..].replace('.', "/");
    if dots > 0 {
        relative(dir, &format!("{}{module}", "../".repeat(dots - 1)))
            .into_iter()
            .collect()
    } else {
        vec![module.clone(), format!("src/{module}")]
    }
}

/// The package name the go command assumes for an import path it cannot
/// read: `x` for `.../x/vN` (N at least 2) and for `gopkg.in/.../x.vN`. A
/// name that is no identifier never matches a use.
fn go_assumed(module: &str) -> Option<&str> {
    let major = |v: &str| {
        v.strip_prefix('v')
            .is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n >= 2) && !n.starts_with('0'))
    };
    let (parent, last) = module.rsplit_once('/')?;
    let name = if major(last) {
        parent.rsplit('/').next()?
    } else if module.starts_with("gopkg.in/") {
        let (name, version) = last.rsplit_once('.')?;
        (version.strip_prefix('v')?.parse::<u32>().is_ok()).then_some(name)?
    } else {
        return None;
    };
    Some(name)
}
