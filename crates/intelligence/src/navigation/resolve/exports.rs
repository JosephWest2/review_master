//! What JavaScript and TypeScript modules export, through export lists and
//! re-exports, resolved once per module.
use super::modules::relative;
use super::*;

/// What a JavaScript or TypeScript module exports under one name: the
/// declarations as (file, name position), the modules that are the answer
/// themselves (an anonymous default, `export * as ns`), and whether a part
/// of the answer may be missing.
#[derive(Clone, Default)]
pub(crate) struct Exported {
    pub(super) decls: Vec<(u32, u32)>,
    pub(super) modules: Vec<u32>,
    pub(super) uncertain: bool,
    // An unread file may change the answer, so it is marked.
    pub(super) unread: bool,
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
        self.unread |= other.unread;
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
    // An `export *` names a module an unread file may be, or that may
    // itself gather names from one: any name may be missing.
    unread: bool,
}

impl ExportMap {
    pub(in crate::navigation) fn add_ambient(&mut self, name: &str, file: usize, pos: u32) {
        self.names
            .entry(name.into())
            .or_default()
            .decls
            .push((file as u32, pos));
    }

    /// What the module exports as `name`. Nothing is certain about a map
    /// that was cut short, so it answers nothing for any name.
    pub(super) fn get(&self, name: &str) -> Exported {
        if self.cut {
            return Exported {
                uncertain: true,
                unread: self.unread,
                ..Default::default()
            };
        }
        let mut x = self.names.get(name).cloned().unwrap_or_default();
        x.unread |= self.unread;
        x
    }
}

// The extensions a module path can leave out, in the files the index reads.
const JS_EXTENSIONS: [&str; 8] = ["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
// A chain of modules longer than this gives a list.
pub(super) const JS_DEPTH: usize = 32;
// Names an `export *` may collect into one map before it gives lists.
const JS_STAR_NAMES: usize = 20_000;

impl Import {
    pub(super) fn required_name(&self) -> &str {
        if self.name.is_empty() {
            "module.exports"
        } else {
            &self.name
        }
    }
}

impl Index {
    fn require_path(&self, f: &File, module: &str) -> Option<usize> {
        if !matches!(module, "." | "..") && !module.starts_with("./") && !module.starts_with("../")
        {
            return None;
        }
        let mut path = relative(directory(&f.path), module)?;
        // Node tries files first. JSON, native code and a package manifest
        // can all preempt index.js, but we don't read their exports or main.
        if !matches!(module.rsplit('/').next(), Some("" | "." | "..")) {
            let stem = path.len();
            for ext in ["", ".js", ".json", ".node"] {
                path.truncate(stem);
                path.push_str(ext);
                if self.require_blockers.contains(&path) {
                    return None;
                }
                if let Some(id) = self.file_at(&path) {
                    return Some(id);
                }
            }
            path.truncate(stem);
        }
        if !path.is_empty() {
            path.push('/');
        }
        if self
            .require_blockers
            .contains(&format!("{path}package.json"))
        {
            return None;
        }
        path.push_str("index.js");
        self.file_at(&path)
    }

    fn forwarded_module(&self, mut id: usize) -> Option<usize> {
        for _ in 0..JS_DEPTH {
            let f = &self.files[id];
            if f.symbols.unsafe_loader {
                return None;
            }
            let Some(CommonJs::Forward(module)) = f.symbols.commonjs.get("*") else {
                return Some(id);
            };
            id = self.require_path(f, module)?;
        }
        None
    }

    // Follow one key, never expand a forwarding module into a copy of its
    // dependency's exports. A cycle or a long chain leaves ordinary lookup intact.
    pub(super) fn commonjs_target<'a>(
        &'a self,
        id: usize,
        name: &str,
        depth: usize,
    ) -> Option<Location<'a>> {
        if depth == 0 {
            return None;
        }
        let id = if self.files[id].symbols.commonjs.contains_key("*") {
            let mut cache = self.forwarded.lock().unwrap();
            let (target, unread) =
                *(cache.entry(id)).or_insert_with(|| unread::noting(|| self.forwarded_module(id)));
            self.note(unread);
            target?
        } else {
            id
        };
        let f = &self.files[id];
        let s = &f.symbols;
        if s.unsafe_loader {
            return None;
        }
        let entry = s.commonjs.get(name)?;
        let byte = |d: &Definition| s.names[d.pos as usize].byte;
        let target = match entry {
            CommonJs::Property(at) => f
                .named(name)
                .find(|d| byte(d) == *at)
                .map(|d| f.location(d)),
            CommonJs::Anonymous => Some(f.start()),
            CommonJs::Forward(_) => None,
            CommonJs::Local(local) => {
                let top = |d: &&Definition| !d.local && !d.js_member;
                // A namespace merged with a class or function only adds to it.
                let merged = (f.named(local).filter(top)).any(|d| d.kind != Kind::Module);
                let mut declared =
                    (f.named(local).filter(top)).filter(|d| !merged || d.kind != Kind::Module);
                let d = declared.next()?;
                if declared.next().is_some() {
                    return None;
                }
                if let Some(i) = s.imports.iter().find(|i| i.byte == byte(d)) {
                    self.commonjs_target(
                        self.require_path(f, &i.module)?,
                        i.required_name(),
                        depth - 1,
                    )
                } else {
                    Some(f.location(d))
                }
            }
        }?;
        // A forwarding key can lead to the one write that defines it.
        // Compare with the final declaration, not the intermediate binding.
        self.unsure(s.grammar, name);
        if let Some(write) = self.member_writes.get(name) {
            let (file, at) = (*write)?;
            if self.files[file].path != target.path
                || self
                    .at(target.path, target.span.line, target.span.columns[0])?
                    .1
                    .byte
                    != at
            {
                return None;
            }
        }
        Some(target)
    }

    pub(super) fn required<'a>(&'a self, f: &File, i: &Import, name: &str) -> Option<Answer<'a>> {
        if i.local || f.symbols.unsafe_loader {
            return None;
        }
        let id = if i.commonjs {
            self.require_path(f, &i.module)?
        } else {
            if !i.module.starts_with('.') {
                return None;
            }
            let (targets, unread) = self.js_modules(f, &i.module);
            self.note(unread);
            let [id] = targets[..] else {
                return None;
            };
            id
        };
        let target = self.commonjs_target(id, name, JS_DEPTH)?;
        Some(if self.incomplete {
            Answer::Matches {
                badge: Badge::BestMatches,
                targets: vec![target],
                truncated: false,
            }
        } else {
            Answer::Jump {
                badge: Badge::Resolved,
                target,
            }
        })
    }

    /// The files that relative module path `module` names from `f`: the path
    /// itself, with an extension, or its `index` file. `./x.js` also names
    /// `x.ts`, which compiles to it.
    fn js_modules(&self, f: &File, module: &str) -> (Vec<usize>, bool) {
        let Some(target) = relative(directory(&f.path), module) else {
            return (Vec::new(), false);
        };
        let mut files = Vec::new();
        let mut path = String::with_capacity(target.len() + 12);
        // Keep the mark with the cached export, using exactly the paths
        // we try, including extension substitutions and directory indexes.
        let mut unread = false;
        let mut add = |path: &str| {
            unread |= self.unread_paths.contains(path);
            if let Some(&id) = self.paths.get(path)
                && self.files[id].symbols.grammar != Grammar::Css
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
        (files, unread)
    }

    /// What the modules `module` names from `f` export as `name`.
    pub(super) fn js_imported(&self, f: &File, module: &str, name: &str) -> Exported {
        let mut found = Exported::default();
        if module.starts_with('.') {
            let (targets, skipped) = self.js_modules(f, module);
            for id in targets {
                found.merge(&self.export_map(id, &mut Vec::new()).0.get(name));
            }
            found.unread |= skipped;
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
                unread: false,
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
        let mut unread = false;
        for e in symbols.js_exports.iter().filter(|e| &*e.name == "*") {
            let Some(module) = e.module.as_deref().filter(|m| m.starts_with('.')) else {
                uncertain = true;
                continue;
            };
            let (targets, skipped) = self.js_modules(f, module);
            uncertain |= targets.is_empty();
            unread |= skipped;
            for t in targets {
                let (child, l) = self.export_map(t, building);
                low = low.min(l);
                cut |= child.cut;
                unread |= child.unread;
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
            unread,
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
        let (targets, skipped) = if module.starts_with('.') {
            self.js_modules(f, module)
        } else {
            (Vec::new(), false)
        };
        out.uncertain |= targets.is_empty();
        out.unread |= skipped;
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
