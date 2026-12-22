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
    // A module on the way uses its CommonJS exports in a way not followed.
    pub(super) commonjs_cut: bool,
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
        self.commonjs_cut |= other.commonjs_cut;
    }
}

/// Everything one module exports, built once per index and kept.
#[derive(Default)]
pub(crate) struct ExportMap {
    names: HashMap<Box<str>, Exported>,
    // Names may be missing: the module's exports were cut short when read,
    // or the map met a limit.
    cut: bool,
    commonjs_cut: bool,
    // The map met a module still being built: itself, in a cycle, or the
    // depth limit. It is kept only for lookups that start at this module.
    cyclic: bool,
}

impl ExportMap {
    /// What the module exports as `name`. Nothing is certain about a map
    /// that was cut short, so it answers nothing for any name.
    pub(super) fn get(&self, name: &str) -> Exported {
        if self.cut {
            return Exported {
                uncertain: true,
                ..Default::default()
            };
        }
        let mut x = self.names.get(name).cloned().unwrap_or_default();
        x.commonjs_cut |= self.commonjs_cut;
        x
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
    fn js_modules(&self, f: &File, module: &str, commonjs: bool) -> Vec<usize> {
        let Some(target) = relative(directory(&f.path), module) else {
            return Vec::new();
        };
        if commonjs {
            // Node tries files first. JSON, native code and a package manifest
            // can all preempt index.js, but we don't read their exports or main.
            let mut path = target;
            if !matches!(module.rsplit('/').next(), Some("" | "." | "..")) {
                let stem = path.len();
                for ext in ["", ".js", ".json", ".node"] {
                    path.truncate(stem);
                    path.push_str(ext);
                    if self.require_blockers.contains(&path) {
                        return vec![];
                    }
                    if let Some(&id) = self.paths.get(&path) {
                        return vec![id];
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
                return vec![];
            }
            path.push_str("index.js");
            return self.paths.get(&path).copied().into_iter().collect();
        }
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
    pub(super) fn js_imported(&self, f: &File, i: &Import, name: &str) -> Exported {
        let mut found = Exported::default();
        if i.module.starts_with('.') {
            for id in self.js_modules(f, &i.module, i.commonjs) {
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
    pub(super) fn export_map(
        &self,
        m: usize,
        building: &mut Vec<usize>,
    ) -> (Arc<ExportMap>, usize) {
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
                cut: true,
                cyclic: true,
                ..Default::default()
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
                // A key of an object that `module.exports` is set to.
                (None, "") if let Some(at) = e.declaration => {
                    let declared = f.named(&e.name).find(|d| byte(d) == at);
                    found.decls.extend(declared.map(|d| (id, d.pos)));
                }
                (None, "") => found.modules.push(id),
                (None, local) => {
                    let imports = || symbols.imports.iter().filter(|i| *i.alias == *local);
                    // `const { a } = require("./a")` binds what it requires.
                    let required = |d: &&Definition| {
                        imports()
                            .any(|i| i.commonjs && [i.byte, i.imported.start].contains(&byte(d)))
                    };
                    // A declaration of the module, not an object's member.
                    let declared = f.named(local).filter(top).filter(|d| !d.js_member);
                    found
                        .decls
                        .extend(declared.filter(|d| !required(d)).map(|d| (id, d.pos)));
                    // `import { a } from "./a"; export { a };`
                    if found.decls.is_empty() {
                        for i in imports() {
                            let name = if i.name.is_empty() {
                                "module.exports"
                            } else {
                                &i.name
                            };
                            self.js_follow(
                                f,
                                &i.module,
                                (name, i.commonjs),
                                building,
                                &mut low,
                                &mut found,
                            );
                        }
                    }
                }
                (Some(module), local) => {
                    self.js_follow(f, module, (local, false), building, &mut low, &mut found)
                }
            }
            names.entry(e.name.clone()).or_default().merge(&found);
        }
        // `export *` adds what the module does not export itself, and never
        // a default.
        let mut cut = symbols.js_exports_cut;
        // A `module` or `exports` the file declares is not Node's.
        let node =
            |n| (f.named(n).filter(top)).any(|d| matches!(d.kind, Kind::Variable | Kind::Function));
        let mut commonjs_cut = symbols.commonjs_cut || node("module") || node("exports");
        let mut star = HashMap::<Box<str>, Exported>::new();
        let mut uncertain = false;
        for e in symbols.js_exports.iter().filter(|e| &*e.name == "*") {
            let Some(module) = e.module.as_deref().filter(|m| m.starts_with('.')) else {
                uncertain = true;
                continue;
            };
            let targets = self.js_modules(f, module, e.commonjs);
            uncertain |= targets.is_empty();
            for t in targets {
                let (child, l) = self.export_map(t, building);
                low = low.min(l);
                cut |= child.cut;
                commonjs_cut |= child.commonjs_cut;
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
            commonjs_cut,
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
        (name, commonjs): (&str, bool),
        building: &mut Vec<usize>,
        low: &mut usize,
        out: &mut Exported,
    ) {
        let targets = if module.starts_with('.') {
            self.js_modules(f, module, commonjs)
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

    /// What a relative `require` binds: the export it names, or the whole
    /// `module.exports`. None where the module's exports are unsure.
    pub(super) fn required<'a>(&'a self, f: &File, i: &Import) -> Option<Answer<'a>> {
        let name = if i.name.is_empty() {
            "module.exports"
        } else {
            &i.name
        };
        let exported = self.js_imported(f, i, name);
        if i.local || exported.uncertain || exported.commonjs_cut {
            return None;
        }
        let hits = (exported.decls.iter())
            .filter_map(|&d| self.js_declaration(d))
            .collect::<Vec<_>>();
        match (&hits[..], &exported.modules[..]) {
            ([], [module]) if self.incomplete => Some(Answer::Matches {
                badge: Badge::BestMatches,
                targets: vec![self.files[*module as usize].start()],
                truncated: false,
            }),
            ([], [module]) => Some(Answer::Jump {
                badge: Badge::Resolved,
                target: self.files[*module as usize].start(),
            }),
            ([_, ..], []) => Some(answer(
                hits,
                if self.incomplete {
                    Badge::BestMatches
                } else {
                    Badge::Resolved
                },
            )),
            _ => None,
        }
    }

    /// The declaration an export names, by its file and name position.
    pub(super) fn js_declaration(&self, (file, pos): (u32, u32)) -> Option<Hit<'_>> {
        let f = &self.files[file as usize];
        let name = &f.symbols.names.get(pos as usize)?.name;
        Some((f, f.named(name).find(|d| d.pos == pos)?))
    }
}
