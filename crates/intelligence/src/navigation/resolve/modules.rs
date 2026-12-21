//! Resolve imports only against files in this index. Paths never reach the filesystem.
use super::*;
impl Index {
    pub(super) fn go_path<'a>(&self, module: &'a str) -> Option<&'a str> {
        if let Some(root) = &self.go_module {
            if module == root {
                return Some("");
            }
            return module.strip_prefix(root)?.strip_prefix('/');
        }
        self.go_directories.contains(module).then_some(module)
    }

    pub(super) fn imported<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: Option<&str>,
    ) -> Option<Answer<'a>> {
        // A JSX attribute or a destructuring key names a property, never
        // an imported binding of the same spelling.
        if receiver.is_none()
            && n.role == Role::Member
            && family(f.symbols.grammar) == Grammar::Typescript
        {
            return None;
        }
        let imports = f.symbols.imports.iter().map(|i| (f, i));
        let imports = imports.filter(|(_, i)| {
            !i.commonjs
                && (!i.function || n.role == Role::Call)
                && (i.global || i.visible_at(n))
                && (i.alias == "*" || i.alias == receiver.unwrap_or(&n.name))
        });
        self.resolve_imports(f, n, receiver, imports, Vec::new())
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
            .any(|(other, d)| module_matches(self, f, other, d, i))
        {
            return None;
        }
        let dir = directory(&f.path);
        // An import in the package, or a star import, can rebind the name.
        // `from . import sub` in the package binds the same submodule.
        let rebinds = python_stems(dir, &i.module).into_iter().any(|stem| {
            self.paths
                .get(&format!("{stem}/__init__.py"))
                .is_some_and(|&id| {
                    let package = &self.files[id];
                    package.symbols.uncertain_bindings
                        || package.symbols.imports.iter().any(|p| {
                            python::binding(&p.alias) == i.name
                                && !(p.name == i.name
                                    && p.alias == i.name
                                    && python_stems(directory(&package.path), &p.module)
                                        .contains(&stem))
                        })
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
                (self.paths.get(&format!("{stem}/__init__.py")))
                    .or_else(|| self.paths.get(&format!("{stem}.py")))
            })
            .map(|&id| &self.files[id])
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
        let own = self.resolve_imports(f, n, None, std::iter::once((f, i)), Vec::new());
        let here = || {
            let stems = python_stems(directory(&f.path), &i.module);
            stems.iter().any(|s| {
                ["py", "pyi"].iter().any(|e| {
                    self.paths.contains_key(&format!("{s}.{e}"))
                        || self.paths.contains_key(&format!("{s}/__init__.{e}"))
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
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        let name = &*n.name;
        let mut outside = None;
        // A competing local binding remains ambiguous even if the import
        // names a module for which there is no declaration to list.
        let mut unresolved = !hits.is_empty();
        let class = f.class_lookup(n, receiver.unwrap_or(name));
        let mut modules = Vec::new();
        let mut reexported = false;
        for (origin, i) in imports {
            unresolved |= class.conditional(i.class, i.byte, n);
            let wild = i.alias == "*";
            if receiver.is_some() && (wild || (!i.name.is_empty() && i.name != "*")) {
                // `from pkg import sub` then `sub.run()`: a member of the module.
                if !wild && let Some(module) = self.python_submodule(origin, i) {
                    let found = module
                        .named(name)
                        .filter(|d| !d.local && d.owner.is_none() && accepts_use(g, n, d.kind))
                        .collect::<Vec<_>>();
                    // The module may re-export the member (#322).
                    reexported |= found.is_empty();
                    // Two statements can import the same module.
                    for d in found {
                        if !hits.iter().any(|&(_, h)| std::ptr::eq(h, d)) {
                            hits.push((module, d));
                        }
                    }
                }
                continue;
            }
            if g == Grammar::Go && self.go_path(&i.module).is_none() && !self.incomplete {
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
                continue;
            }
            // A module binding names the module itself, never a declaration
            // that happens to share the local alias.
            if receiver.is_none() && i.name == "*" && !wild {
                continue;
            }
            if matches!(g, Grammar::C | Grammar::Cpp) {
                if let Some(path) = relative(directory(&f.path), &i.module)
                    && let Some(&id) = self.paths.get(&path)
                    && compatible(f, &self.files[id])
                {
                    let other = &self.files[id];
                    for d in other
                        .named(wanted)
                        .filter(|d| !d.local && d.owner.is_none() && accepts_use(g, n, d.kind))
                    {
                        if hits.len() > LIMIT {
                            return Some(answer(hits, Badge::BestMatches));
                        }
                        hits.push((other, d));
                    }
                }
                continue;
            }
            let mut found = false;
            if family(g) == Grammar::Typescript {
                // A default import takes the module's `default`, under any
                // local name.
                let wanted = if receiver.is_none() && i.name == "default" {
                    "default"
                } else {
                    wanted
                };
                let exported = self.js_imported(origin, &i.module, wanted);
                unresolved |= exported.uncertain;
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
            for (other, d) in self
                .candidates(f, wanted)
                .filter(|_| family(g) != Grammar::Typescript)
            {
                if !accepts_use(g, n, d.kind) {
                    continue;
                }
                if g == Grammar::Go {
                    if d.owner.is_some() || self.go_path(&i.module) != Some(directory(&other.path))
                    {
                        continue;
                    }
                } else if !module_matches(self, f, other, d, i) {
                    continue;
                }
                found = true;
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
            if !found && !wild {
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
                    Grammar::Java => true,
                    _ => false,
                };
                if external
                    && !self.incomplete
                    && (!self
                        .definitions
                        .get(&family(g))
                        .is_some_and(|map| map.contains_key(wanted))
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
        if !modules.is_empty() {
            if let [module] = modules[..]
                && hits.is_empty()
                && !unresolved
                && !self.incomplete
            {
                return Some(Answer::Jump {
                    badge: Badge::Resolved,
                    target: module.start(),
                });
            }
            let targets = hits
                .into_iter()
                .take(LIMIT)
                .map(|(f, d)| f.location(d))
                .chain(modules.into_iter().map(File::start))
                .collect();
            return Some(Answer::Matches {
                badge: Badge::BestMatches,
                targets,
                truncated: false,
            });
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
                if unresolved || self.incomplete {
                    Badge::BestMatches
                } else {
                    Badge::Resolved
                },
            ))
        }
    }
}

/// What a JavaScript or TypeScript module exports under one name: the
/// declarations as (file, name position), the modules that are the answer
/// themselves (an anonymous default, `export * as ns`), and whether a part
/// of the answer may be missing.
#[derive(Clone, Default)]
pub(crate) struct Exported {
    pub(super) decls: Vec<(u32, u32)>,
    modules: Vec<u32>,
    uncertain: bool,
    // Gathered through `export *` rather than named by the module.
    star: bool,
}

impl Exported {
    fn merge(&mut self, other: &Exported) {
        for d in &other.decls {
            if !self.decls.contains(d) {
                self.decls.push(*d);
            }
        }
        for m in &other.modules {
            if !self.modules.contains(m) {
                self.modules.push(*m);
            }
        }
        self.uncertain |= other.uncertain;
    }
}

/// Everything one module exports, built once per index and kept.
#[derive(Default)]
pub(crate) struct ExportMap {
    names: HashMap<Box<str>, Exported>,
    // Names may be missing: the module's exports were cut short when read,
    // or the map met a limit.
    cut: bool,
    // The map met a module still being built: itself, in a cycle, or the
    // depth limit. It is kept only for lookups that start at this module.
    cyclic: bool,
}

impl ExportMap {
    /// What the module exports as `name`. Nothing is certain about a map
    /// that was cut short, so it answers nothing for any name.
    fn get(&self, name: &str) -> Exported {
        if self.cut {
            return Exported {
                uncertain: true,
                ..Default::default()
            };
        }
        self.names.get(name).cloned().unwrap_or_default()
    }
}

// The extensions a module path can leave out, in the files the index reads.
const JS_EXTENSIONS: [&str; 8] = ["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
// A chain of modules longer than this gives a list.
const JS_DEPTH: usize = 32;
// Names an `export *` may collect into one map before it gives lists.
const JS_STAR_NAMES: usize = 20_000;

impl Index {
    /// The files that relative module path `module` names from `f`: the path
    /// itself, with an extension, or its `index` file. `./x.js` also names
    /// `x.ts`, which compiles to it.
    fn js_modules(&self, f: &File, module: &str) -> Vec<usize> {
        let Some(target) = relative(directory(&f.path), module) else {
            return Vec::new();
        };
        let mut files = Vec::new();
        let mut path = String::with_capacity(target.len() + 12);
        let mut add = |path: &str| {
            if let Some(&id) = self.paths.get(path)
                && !files.contains(&id)
            {
                files.push(id);
            }
        };
        add(&target);
        for stem in [Some(&*target), target.strip_suffix(".js")]
            .into_iter()
            .flatten()
        {
            for e in JS_EXTENSIONS {
                path.clear();
                path.extend([stem, ".", e]);
                add(&path);
            }
        }
        for e in JS_EXTENSIONS {
            path.clear();
            path.extend([&*target, "/index.", e]);
            add(&path);
        }
        files
    }

    /// What the modules `module` names from `f` export as `name`.
    pub(super) fn js_imported(&self, f: &File, module: &str, name: &str) -> Exported {
        let mut found = Exported::default();
        if module.starts_with('.') {
            for id in self.js_modules(f, module) {
                found.merge(&self.export_map(id, &mut Vec::new()).0.get(name));
            }
        }
        found
    }

    /// The exports of file `m`, from the cache or built now. `building` holds
    /// the maps being built around this one. A map that met one of them (a
    /// cycle) or the depth limit is incomplete, so it is not kept; the
    /// position of the earliest such map is returned with it. A map at the
    /// start of a cycle is kept only for lookups that start there, so that
    /// no answer depends on which module was looked up first.
    fn export_map(&self, m: usize, building: &mut Vec<usize>) -> (Arc<ExportMap>, usize) {
        if let Some(map) = self.js_exports.lock().unwrap().get(&m)
            && (building.is_empty() || !map.cyclic)
        {
            return (map.clone(), usize::MAX);
        }
        if let Some(at) = building.iter().position(|&b| b == m) {
            return (Arc::default(), at);
        }
        if building.len() >= JS_DEPTH {
            let cut = ExportMap {
                names: HashMap::new(),
                cut: true,
                cyclic: true,
            };
            return (Arc::new(cut), 0);
        }
        let k = building.len();
        building.push(m);
        let mut low = usize::MAX;
        let f = &self.files[m];
        let symbols = &f.symbols;
        let id = m as u32;
        let top = |d: &&Definition| !d.local && d.owner.is_none();
        let byte = |d: &Definition| symbols.names[d.pos as usize].byte;
        let mut names = HashMap::<Box<str>, Exported>::new();
        // `export function`, and `exports.name =` in CommonJS, but not
        // `export default function name`.
        let defaults = (symbols.js_exports.iter())
            .filter_map(|e| e.declaration)
            .collect::<Vec<_>>();
        for (name, defs) in &symbols.definitions {
            for d in defs.iter().filter(top) {
                if d.exported && !defaults.contains(&byte(d)) {
                    let entry = names.entry((**name).into()).or_default();
                    entry.decls.push((id, d.pos));
                }
            }
        }
        for e in symbols.js_exports.iter().filter(|e| &*e.name != "*") {
            let mut found = Exported::default();
            match (&e.module, &*e.local) {
                (None, "") => found.modules.push(id),
                (None, local) => {
                    // A declaration of the module, not an object's member.
                    let declared = f.named(local).filter(top).filter(|d| !d.js_member);
                    found.decls.extend(declared.map(|d| (id, d.pos)));
                    // `import { a } from "./a"; export { a };`
                    if found.decls.is_empty() {
                        for i in symbols.imports.iter().filter(|i| *i.alias == *local) {
                            self.js_follow(f, &i.module, &i.name, building, &mut low, &mut found);
                        }
                    }
                }
                (Some(module), local) => {
                    self.js_follow(f, module, local, building, &mut low, &mut found)
                }
            }
            names.entry(e.name.clone()).or_default().merge(&found);
        }
        // `export *` adds what the module does not export itself, and never
        // a default.
        let mut cut = symbols.js_exports_cut;
        let mut star = HashMap::<Box<str>, Exported>::new();
        let mut uncertain = false;
        for e in symbols.js_exports.iter().filter(|e| &*e.name == "*") {
            let Some(module) = e.module.as_deref().filter(|m| m.starts_with('.')) else {
                uncertain = true;
                continue;
            };
            let targets = self.js_modules(f, module);
            uncertain |= targets.is_empty();
            for t in targets {
                let (child, l) = self.export_map(t, building);
                low = low.min(l);
                cut |= child.cut;
                for (name, x) in &child.names {
                    if &**name != "default" && !names.contains_key(name) {
                        star.entry(name.clone()).or_default().merge(x);
                    }
                }
                if star.len() > JS_STAR_NAMES {
                    cut = true;
                    break;
                }
            }
        }
        for (name, mut x) in star {
            x.uncertain |= uncertain;
            x.star = true;
            names.insert(name, x);
        }
        building.pop();
        let map = Arc::new(ExportMap {
            names,
            cut,
            cyclic: low <= k,
        });
        if low < k {
            return (map, low);
        }
        self.js_exports.lock().unwrap().insert(m, map.clone());
        (map, usize::MAX)
    }

    /// Add what `module`, as `f` names it, exports as `name`, or the module
    /// itself when `name` is `*`.
    fn js_follow(
        &self,
        f: &File,
        module: &str,
        name: &str,
        building: &mut Vec<usize>,
        low: &mut usize,
        out: &mut Exported,
    ) {
        let targets = if module.starts_with('.') {
            self.js_modules(f, module)
        } else {
            Vec::new()
        };
        out.uncertain |= targets.is_empty();
        for t in targets {
            if name == "*" {
                out.merge(&Exported {
                    modules: vec![t as u32],
                    ..Default::default()
                });
            } else {
                let (map, l) = self.export_map(t, building);
                *low = (*low).min(l);
                // A map built around a module still being built may lack
                // what that module supplies; only its named entries hold.
                let mut x = map.get(name);
                x.uncertain |= l != usize::MAX && map.names.get(name).is_none_or(|e| e.star);
                out.merge(&x);
            }
        }
    }

    /// The declaration an export names, by its file and name position.
    pub(super) fn js_declaration(&self, (file, pos): (u32, u32)) -> Option<Hit<'_>> {
        let f = &self.files[file as usize];
        let name = &f.symbols.names.get(pos as usize)?.name;
        Some((f, f.named(name).find(|d| d.pos == pos)?))
    }
}

fn relative(dir: &str, path: &str) -> Option<String> {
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

fn module_matches(index: &Index, f: &File, other: &File, d: &Definition, i: &Import) -> bool {
    use Grammar::*;
    let m = &*i.module;
    let path = &*other.path;
    let dir = directory(&f.path);
    let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    if d.owner.is_some() && i.name != "static" {
        return false;
    }
    match family(f.symbols.grammar) {
        C | Php if i.alias == "*" => relative(dir, m).as_deref() == Some(path),
        Java | Php => {
            let namespace = &other.symbols.package;
            if i.name == "static" {
                m.rsplit_once('.')
                    .is_some_and(|(ns, t)| namespace == ns && d.owner.as_deref() == Some(t))
            } else {
                namespace == m
            }
        }

        Python => {
            let stem = stem.strip_suffix("/__init__").unwrap_or(stem);
            python_stems(dir, m).iter().any(|s| s == stem)
        }
        Rust => {
            let mut root = dir.to_owned();
            let (mut main, mut other) = (false, None);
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
                _ => return false,
            }
            let module = parts.collect::<Vec<_>>().join("/");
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
fn crate_root(index: &Index, dir: &str) -> (String, bool, Option<String>) {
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
        Some(name)
            if index
                .paths
                .contains_key(&format!("{shared}/{name}/main.rs")) =>
        {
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
fn python_stems(dir: &str, m: &str) -> Vec<String> {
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
