//! A blob can occur in different directories and on either side of a
//! comparison. Keep the import slot in the blob and look up the module
//! in the caller's index. Neither step needs a search by method spelling.
use super::*;

#[derive(Default)]
pub(super) struct Modules<'s> {
    pub(super) is_module: bool,
    pub(super) specifiers: HashMap<&'s str, Option<Specifier<'s>>>,
    pub(super) prototype_writes: Vec<usize>,
    exported: HashSet<u32>,
}

pub(super) struct Specifier<'s> {
    name: &'s str,
    statement: u32,
    type_only: bool,
}

pub(super) struct Export {
    owner: u32,
    method: u32,
    slot: u32,
    interface: bool,
}

impl Export {
    fn key<'a>(&self, symbols: &'a Symbols) -> (&'a str, &'a str) {
        (
            &symbols.names[self.owner as usize].name,
            &symbols.names[self.method as usize].name,
        )
    }
}

impl<'s> Modules<'s> {
    pub(super) fn import(&mut self, site: &Site<'_, '_, 's>) {
        let [_, statement, _, _] = site.ancestors else {
            return;
        };
        let Some(name) = field_text(site.node, "name", site.source) else {
            return;
        };
        let alias = field_text(site.node, "alias", site.source).unwrap_or(name);
        self.specifiers
            .entry(alias)
            .and_modify(|s| *s = None)
            .or_insert(Some(Specifier {
                name,
                statement: byte(statement.node),
                type_only: has(statement.node, "type") || has(site.node, "type"),
            }));
    }

    pub(super) fn export(&mut self, site: &Site<'_, '_, '_>, id: u32) {
        if let [_, statement] = site.ancestors
            && statement.node.kind() == "export_statement"
            && !has(statement.node, "default")
        {
            self.exported.insert(id);
        }
    }

    pub(super) fn imports<'a>(&self, symbols: &'a Symbols) -> HashMap<&'a str, (u16, bool)> {
        let mut imports = HashMap::new();
        let mut seen = HashSet::new();
        for (slot, i) in symbols.imports.iter().enumerate() {
            if !seen.insert(&i.alias) {
                imports.remove(i.alias.as_str());
                continue;
            }
            if !i.commonjs
                && let Some(Some(spec)) = self.specifiers.get(i.alias.as_str())
                && i.byte == spec.statement
                && i.name == spec.name
            {
                imports.insert(i.alias.as_str(), (slot as u16, spec.type_only));
            }
        }
        // Comments and unusual spacing can hide a named specifier from
        // the text-based import list. Its alias could still write the class.
        let missing: HashSet<_> = self
            .specifiers
            .iter()
            .filter(|(alias, _)| !imports.contains_key(*alias))
            .filter_map(|(_, spec)| Some(spec.as_ref()?.name.trim_matches(['\'', '"'])))
            .collect();
        imports.retain(|_, (slot, _)| {
            let i = &symbols.imports[*slot as usize];
            !missing.contains(i.name.as_str())
                && (i.module.starts_with("./") || i.module.starts_with("../"))
                && !matches!(i.module.rsplit('/').next(), Some("" | "." | ".."))
                && !i.module.contains(['\\', '?', '#'])
        });
        for &pos in &self.prototype_writes {
            imports.remove(symbols.names[pos].name.as_ref());
        }
        imports
    }

    pub(super) fn exports(
        &self,
        symbols: &Symbols,
        members: &HashMap<(u32, &str), Option<u32>>,
        interfaces: &HashSet<u32>,
        unsupported: &HashSet<&str>,
        valid: impl Fn(u32, &Name) -> bool,
    ) -> Box<[Export]> {
        if self.exported.is_empty() {
            return Box::default();
        }
        let mut exports = Vec::new();
        for (&(id, name), &slot) in members {
            let Some(slot) = slot else { continue };
            if !self.exported.contains(&id) {
                continue;
            }
            let Ok(pos) = symbols.names.binary_search_by_key(&id, |n| n.byte) else {
                continue;
            };
            let n = &symbols.names[pos];
            if unsupported.contains(n.name.as_ref())
                || symbols
                    .js_binding(n, false)
                    .is_none_or(|d| d.pos != pos as u32 || !d.exported)
            {
                continue;
            }
            let method = symbols.definitions[name][slot as usize].pos;
            if valid(id, &symbols.names[method as usize].name) {
                exports.push(Export {
                    owner: pos as u32,
                    method,
                    slot,
                    interface: interfaces.contains(&id),
                });
            }
        }
        exports.sort_unstable_by(|a, b| a.key(symbols).cmp(&b.key(symbols)));
        exports.into()
    }
}

const IMPLICIT: &[&str] = &[".js", ".jsx", ".ts", ".tsx"];
const SUFFIXES: &[&str] = &[
    ".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs", ".mts", ".cts", ".d.ts", ".d.mts", ".d.cts",
];

// A JavaScript specifier can also name a TypeScript source at build time.
// An explicit import still needs the exact file for a jump.
fn source_alternatives(path: &str) -> (&str, &'static [&'static str]) {
    match path.rsplit_once('.') {
        Some((stem, "js" | "jsx")) => (stem, &[".ts", ".tsx", ".d.ts"]),
        Some((stem, "mjs")) => (stem, &[".mts", ".d.mts"]),
        Some((stem, "cjs")) => (stem, &[".cts", ".d.cts"]),
        Some((_, ext)) if !ext.contains('/') => (path, &[]),
        _ => (path, IMPLICIT),
    }
}

impl Index {
    // A write through either alias can replace the method. Compare possible
    // file and export identities once the caller has a directory, before
    // excluding any aliases that already have writes of their own.
    pub(in crate::navigation) fn record_js_aliases(
        &mut self,
        id: usize,
        path: &str,
        symbols: &Symbols,
    ) {
        if symbols.js_methods.is_none() || symbols.imports.len() < 2 {
            return;
        }
        let dir = resolve::directory(path);
        let mut seen = HashMap::new();
        for (slot, i) in symbols.imports.iter().enumerate() {
            if !(i.module.starts_with("./") || i.module.starts_with("../")) {
                continue;
            }
            let Some(path) = resolve::relative(dir, &i.module) else {
                continue;
            };
            let slot = slot as u16;
            let mut record = |file| {
                if let Some(previous) = seen.insert((file, &i.name), slot) {
                    self.js_aliased_imports.insert((id, previous));
                    self.js_aliased_imports.insert((id, slot));
                }
            };
            let (stem, alternatives) = source_alternatives(&path);
            for suffix in alternatives {
                record(format!("{stem}{suffix}"));
            }
            record(path);
        }
    }

    pub(in crate::navigation) fn js_method<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
    ) -> Option<(&'a File, &'a Definition, Badge)> {
        let facts = f.symbols.js_methods.as_deref()?;
        let ix = facts
            .calls
            .binary_search_by_key(&n.byte, |(at, _)| *at)
            .ok()?;
        let (file, slot, badge) = match facts.calls[ix].1 {
            Target::Local(slot) => (f, slot, Badge::Scoped),
            Target::Import { slot, constructor } => {
                if self.incomplete
                    || !self.js_aliased_imports.is_empty()
                        && self
                            .js_aliased_imports
                            .contains(&(self.paths[&f.path], slot))
                {
                    return None;
                }
                let i = &f.symbols.imports[slot as usize];
                let path = resolve::relative(resolve::directory(&f.path), &i.module)?;
                let file = self.js_module(&path)?;
                let exports = &file.symbols.js_methods.as_deref()?.exports;
                let key = (i.name.as_str(), n.name.as_ref());
                let ix = exports
                    .binary_search_by(|e| e.key(&file.symbols).cmp(&key))
                    .ok()?;
                let export = &exports[ix];
                if constructor && export.interface {
                    return None;
                }
                (file, export.slot, Badge::Resolved)
            }
        };
        Some((
            file,
            &file.symbols.definitions[&n.name][slot as usize],
            badge,
        ))
    }

    // Accept a file, never a package or a directory entry point. Reject
    // competing source and declaration files instead of choosing a loader.
    fn js_module(&self, path: &str) -> Option<&File> {
        let (stem, alternatives) = source_alternatives(path);
        let explicit = path.rsplit('/').next()?.contains('.');
        let mut id = self.paths.get(path);
        if explicit && id.is_none() {
            return None;
        }
        let suffixes = if !explicit || path.ends_with(".js") {
            SUFFIXES
        } else {
            alternatives
        };
        let mut candidate = String::with_capacity(stem.len() + 12);
        candidate.push_str(stem);
        for &suffix in suffixes {
            candidate.truncate(stem.len());
            candidate.push_str(suffix);
            if candidate != path
                && let Some(file) = self.paths.get(&candidate)
                && (!IMPLICIT.contains(&suffix) || id.replace(file).is_some())
            {
                return None;
            }
            if !explicit {
                candidate.truncate(stem.len());
                candidate.push_str("/index");
                candidate.push_str(suffix);
                if self.paths.contains_key(&candidate) {
                    return None;
                }
            }
        }
        let file = &self.files[*id?];
        (resolve::family(file.symbols.grammar) == Grammar::Typescript
            && ![".d.ts", ".d.mts", ".d.cts"]
                .iter()
                .any(|s| file.path.ends_with(s)))
        .then_some(file)
    }
}
