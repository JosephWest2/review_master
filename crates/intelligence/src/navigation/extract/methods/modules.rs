//! A blob can occur in different directories and on either side of a
//! comparison. Keep the import slot in the blob and look up the module
//! in the caller's index. Neither step needs a search by method spelling.
use super::*;

#[derive(Default)]
pub(super) struct Modules<'s> {
    pub(super) is_module: bool,
    pub(super) specifiers: HashMap<&'s str, Option<Specifier<'s>>>,
    exported: HashSet<u32>,
    written: HashSet<Option<&'s str>>,
}

pub(super) struct Specifier<'s> {
    // A default or namespace import can write an export but cannot
    // establish a named class declaration.
    name: Option<&'s str>,
    module: Option<&'s str>,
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
    // A namespace exposes all exports, including a constructor reached
    // under another name. Only a literal source can rule out an overlap.
    pub(super) fn namespace(&mut self, site: &Site<'_, '_, 's>) {
        if let Some(args) = site.node.child_by_field_name("arguments")
            && let Some(arg) = args
                .named_children(&mut args.walk())
                .find(|n| !n.is_extra())
                .map(javascript_ungroup)
            && matches!(arg.kind(), "string" | "template_string")
        {
            self.written
                .insert(javascript_literal_key(arg).map(|n| &site.source[n.byte_range()]));
        }
    }

    pub(super) fn import(&mut self, site: &Site<'_, '_, 's>) {
        let module = |statement: Node<'_>| {
            let key = javascript_literal_key(statement.child_by_field_name("source")?)?;
            Some(&site.source[key.byte_range()])
        };
        let (statement, name, alias) = match (site.node.kind(), site.ancestors) {
            ("import_specifier", [_, statement, _, _]) => {
                let name = field_text(site.node, "name", site.source);
                (
                    statement,
                    name,
                    field_text(site.node, "alias", site.source).or(name),
                )
            }
            ("namespace_import", [_, statement, _]) => {
                self.written.insert(module(statement.node));
                return;
            }
            ("import_require_clause", _) => {
                self.written.insert(module(site.node));
                return;
            }
            ("import_clause", [_, statement]) => {
                let alias = site
                    .node
                    .named_children(&mut site.node.walk())
                    .find(|c| c.kind() == "identifier")
                    .map(|n| &site.source[n.byte_range()]);
                (statement, None, alias)
            }
            _ => return,
        };
        let Some(alias) = alias else { return };
        self.specifiers
            .entry(alias)
            .and_modify(|s| *s = None)
            .or_insert(Some(Specifier {
                name,
                module: module(statement.node),
                statement: byte(statement.node),
                type_only: has(statement.node, "type") || has(site.node, "type"),
            }));
    }

    pub(super) fn write(&mut self, name: &str) {
        if let Some(Some(spec)) = self.specifiers.get(name) {
            self.written.insert(spec.module);
        }
    }

    pub(super) fn export(&mut self, site: &Site<'_, '_, '_>, id: u32) {
        if let [_, statement] = site.ancestors
            && statement.node.kind() == "export_statement"
            && !has(statement.node, "default")
        {
            self.exported.insert(id);
        }
    }

    // Keep the source of a write even when its own import is ineligible
    // for a jump. Another export name may denote the same constructor.
    pub(super) fn written_imports(&self) -> Option<Box<[Box<str>]>> {
        if self.written.len() > 1024 {
            return None;
        }
        let mut modules = Vec::new();
        for &module in &self.written {
            let module = module?;
            // Absolute URLs need a checkout location, and different Unicode
            // normalizations can share a file on some volumes.
            if !plain_module(module)
                || module.starts_with('/')
                || module.starts_with("file:")
                || module.starts_with('.') && !module.is_ascii()
            {
                return None;
            }
            if module.starts_with('.') {
                modules.push(module.into());
            }
        }
        Some(modules.into())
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
                && spec.name == Some(i.name.as_str())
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
            .filter_map(|(_, spec)| Some(spec.as_ref()?.name?.trim_matches(['\'', '"'])))
            .collect();
        imports.retain(|_, (slot, _)| {
            let i = &symbols.imports[*slot as usize];
            !missing.contains(i.name.as_str())
                && (i.module.starts_with("./") || i.module.starts_with("../"))
                && !matches!(i.module.rsplit('/').next(), Some("" | "." | ".."))
                && plain_module(&i.module)
        });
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

// URL decoding, whitespace stripping and loader-specific suffixes can
// all change the file denoted by a literal module specifier.
fn plain_module(module: &str) -> bool {
    !module.contains(['\\', '%', '?', '#'])
        && !module.chars().any(char::is_control)
        && module.trim() == module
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
    // Compare imports only once the caller has a directory. A write can
    // come through a spelling that cannot itself establish a jump, e.g.
    // a dotted stem, a directory entry point or a default export.
    pub(in crate::navigation) fn record_js_aliases(
        &mut self,
        id: usize,
        path: &str,
        symbols: &Symbols,
    ) {
        let Some(facts) = &symbols.js_methods else {
            return;
        };
        if facts.written_imports.is_empty() && symbols.imports.len() < 2 {
            return;
        }
        let dir = resolve::directory(path);
        let mut written = HashSet::new();
        for module in &facts.written_imports {
            let Some(base) = resolve::relative(dir, module) else {
                continue;
            };
            // Case-only variants can share a file on case-insensitive
            // volumes. Use the folded path only for rejecting a jump.
            let base = base.to_lowercase();
            let (stem, alternatives) = source_alternatives(&base);
            if stem != base {
                for suffix in alternatives {
                    written.insert(format!("{stem}{suffix}"));
                }
            }
            let entry = if base.is_empty() {
                "index".to_owned()
            } else {
                format!("{base}/index")
            };
            for suffix in SUFFIXES {
                written.insert(format!("{base}{suffix}"));
                written.insert(format!("{entry}{suffix}"));
            }
            written.insert(base);
        }
        if !written.is_empty() && written.contains(&path.to_lowercase()) {
            self.js_self_writes.insert(id);
        }
        let mut seen = HashMap::new();
        for (slot, i) in symbols.imports.iter().enumerate() {
            if !(i.module.starts_with("./") || i.module.starts_with("../")) {
                continue;
            }
            let Some(path) = resolve::relative(dir, &i.module) else {
                continue;
            };
            let slot = slot as u16;
            let mut record = |file: String| {
                if !written.is_empty() && written.contains(&file.to_lowercase()) {
                    self.js_aliased_imports.insert((id, slot));
                }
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
        if !self.js_self_writes.is_empty() && self.js_self_writes.contains(&self.paths[&file.path])
        {
            return None;
        }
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
