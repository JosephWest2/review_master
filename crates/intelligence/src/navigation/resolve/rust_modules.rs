//! What a Rust module supplies for a name: its own items, the names its `use`
//! declarations bind, followed to their declarations, and its globs. Only
//! modules in their own files are followed. A glob supplies a name only where
//! nothing in the module binds it in that namespace, and only one glob can.
use super::modules::crate_root;
use super::*;

// Re-export chains in real crates are a few steps long. Globs fan out, so a
// lookup also reads at most VISITS modules. Past either limit, or around a
// cycle, a module is unknown, and so is everything that depends on it.
const HOPS: u8 = 6;
const VISITS: u16 = 64;

/// Namespaces, as bits: a module or type, a value, a macro.
pub(super) const TYPES: u8 = 1;
pub(super) const VALUES: u8 = 2;
pub(super) const MACROS: u8 = 4;
pub(super) const ALL: u8 = TYPES | VALUES | MACROS;

/// A tuple or unit struct is also a value.
pub(super) fn space(d: &Definition) -> u8 {
    match d.kind {
        Kind::Type if d.signature.contains("struct ") && !d.signature.contains('{') => {
            TYPES | VALUES
        }
        Kind::Module | Kind::Type => TYPES,
        Kind::Macro => MACROS,
        _ => VALUES,
    }
}

/// The namespaces a name can denote here. A name in a `use` can be in any.
pub(super) fn spaces(f: &File, n: &Occurrence, statement: bool) -> u8 {
    match n.role {
        _ if f.symbols.rust_paths.binary_search(&n.byte).is_ok() => TYPES,
        Role::Read if statement => ALL,
        Role::Read | Role::Call => VALUES,
        Role::Type => TYPES,
        Role::Macro => MACROS,
        _ => ALL,
    }
}

/// The declarations a module supplies for one name. In namespaces in `sure`
/// they are the whole answer. In those in `absent` nothing visible supplies
/// the name, which proves it absent only outside `open`: the namespaces a
/// macro or attribute in it can add items in. In any other namespace a `use`
/// that is not followed may supply it. In `named` a `use` of the name
/// supplies an item that was not found.
pub(super) struct Export<'a> {
    pub(super) hits: Vec<Hit<'a>>,
    pub(super) sure: u8,
    pub(super) absent: u8,
    pub(super) open: u8,
    named: u8,
}

fn spaces_of(hits: &[Hit<'_>]) -> u8 {
    hits.iter().fold(0, |s, (_, d)| s | space(d))
}

impl<'a> Export<'a> {
    pub(super) const UNKNOWN: Self = Export {
        hits: Vec::new(),
        sure: 0,
        absent: 0,
        open: ALL,
        named: 0,
    };

    /// Whether these declarations answer a name in the namespaces `wanted`.
    /// A name in any namespace has each item of that name, so the items
    /// found answer it unless a `use` names another.
    pub(super) fn settles(&self, wanted: u8) -> bool {
        let found = spaces_of(&self.hits);
        match wanted {
            ALL => found != 0 && found & !self.sure == 0 && self.named & !found == 0,
            _ => wanted & !(self.sure | self.absent & !self.open) == 0,
        }
    }

    /// Whether nothing can supply the name in the namespaces `wanted`.
    pub(super) fn lacks(&self, wanted: u8) -> bool {
        wanted & (self.open | !self.absent) == 0
    }

    /// Adds what a module's globs supply to what it binds by name. A name
    /// bound in a namespace shadows every glob there, and a name that two
    /// globs can supply is not settled.
    fn globs(mut self, globs: Vec<Export<'a>>) -> Self {
        let bound = spaces_of(&self.hits) | !self.absent & !self.sure & ALL;
        let (mut once, mut unsure, mut maybe, mut unseen) = (0, 0, 0, 0);
        for glob in globs {
            let all = spaces_of(&glob.hits);
            let found = all & !bound;
            unsure |= found & !glob.sure;
            once |= found;
            maybe |= ALL & !glob.absent & !all;
            unseen |= glob.open & !all;
            self.open |= glob.open;
            self.named |= glob.named & !bound;
            for hit in glob.hits.into_iter().filter(|(_, d)| space(d) & found != 0) {
                if !self.hits.iter().any(|(_, h)| std::ptr::eq(*h, hit.1)) {
                    self.hits.push(hit);
                }
            }
        }
        let free = ALL & !bound;
        self.sure |= free & once & !unsure & !maybe & !unseen;
        self.absent &= !once & !maybe;
        self
    }
}

impl Index {
    /// The file of the module `path` names from file `from`, for a path such
    /// as `crate::a::b`, `super::a`, `self::a`, `dep::a` or a child `a::b`.
    /// None where it is not a module in its own conventional file.
    pub(super) fn rust_module<'a>(&'a self, from: &'a File, path: &str) -> Option<&'a File> {
        let file = |p: &str| self.paths.get(p).map(|&id| &self.files[id]);
        let mut parts = path.trim_start_matches("::").split("::").peekable();
        let mut at = match *parts.peek()? {
            "crate" => {
                parts.next();
                let (root, main, _) = crate_root(self, directory(&from.path));
                let (lib, bin) = (format!("{root}/lib.rs"), format!("{root}/main.rs"));
                match (file(&lib), file(&bin)) {
                    (_, Some(b)) if main => Some(b),
                    (Some(l), None) => Some(l),
                    (None, Some(b)) => Some(b),
                    (Some(l), Some(b)) => [l, b].into_iter().find(|f| f.path == from.path),
                    (None, None) => None,
                }?
            }
            "self" => {
                parts.next();
                from
            }
            "super" => from,
            first => match self.rust_child(from, first) {
                Some(child) => {
                    parts.next();
                    child
                }
                None => {
                    parts.next();
                    file(self.rust_crate(&from.path, first)?)?
                }
            },
        };
        for part in parts {
            at = match part {
                "super" => self.rust_parent(at)?,
                _ => self.rust_child(at, part)?,
            };
        }
        Some(at)
    }

    /// The directory a module's children are in.
    fn rust_children(file: &File) -> &str {
        match file.path.rsplit('/').next() {
            Some("lib.rs" | "main.rs" | "mod.rs") => directory(&file.path),
            _ => file.path.trim_end_matches(".rs"),
        }
    }

    /// Whether a module's file declares `mod name;`, with no `#[path]`, or
    /// can in a macro, as in `cfg_fs! { pub mod fs; }`.
    fn rust_declares(&self, module: &File, name: &str) -> bool {
        let s = &module.symbols;
        !s.rust_module_paths
            && (module.named(name).any(|d| {
                d.kind == Kind::Module
                    && d.signature.trim_end().ends_with(';')
                    && self.rust_top(module, d)
            }) || (s.rust_open.iter())
                .any(|&(b, open)| open & 8 != 0 && Self::rust_outside(module, b)))
    }

    /// The file of `mod name;` in a module's file.
    fn rust_child<'a>(&'a self, module: &File, name: &str) -> Option<&'a File> {
        if !self.rust_declares(module, name) {
            return None;
        }
        let dir = Self::rust_children(module);
        let [a, b] = [format!("{dir}/{name}.rs"), format!("{dir}/{name}/mod.rs")];
        match (self.paths.get(&a), self.paths.get(&b)) {
            (Some(&id), None) | (None, Some(&id)) => Some(&self.files[id]),
            _ => None,
        }
    }

    fn rust_parent<'a>(&'a self, module: &'a File) -> Option<&'a File> {
        let dir = directory(Self::rust_children(module));
        let (root, ..) = crate_root(self, dir);
        let candidates = if root == dir {
            [format!("{dir}/lib.rs"), format!("{dir}/main.rs")]
        } else {
            [format!("{dir}.rs"), format!("{dir}/mod.rs")]
        };
        // The parent declares this module, unless a `#[path]` elsewhere does.
        let stem = match module.path.rsplit('/').next() {
            Some("mod.rs") => directory(&module.path).rsplit('/').next(),
            name => name.and_then(|n| n.strip_suffix(".rs")),
        }?;
        let mut found = (candidates.iter().filter_map(|p| self.paths.get(p)))
            .map(|&id| &self.files[id])
            .filter(|p| self.rust_declares(p, stem));
        match (found.next(), found.next()) {
            (Some(parent), None) => Some(parent),
            _ => None,
        }
    }

    /// Whether a declaration is an item of its file's own module, outside
    /// any inline module.
    fn rust_top(&self, file: &File, d: &Definition) -> bool {
        !d.local
            && !d.type_parameter
            && d.owner.is_none()
            && Self::rust_outside(file, file.symbols.names[d.pos as usize].byte)
    }

    pub(super) fn rust_outside(file: &File, byte: u32) -> bool {
        !file.symbols.rust_inline.iter().any(|r| r.contains(&byte))
    }

    /// The least visibility an item of `module` needs to be named from `from`.
    fn rust_reach(&self, from: &File, module: &File) -> Reach {
        let inside = |m: &File| {
            from.path == m.path
                || from
                    .path
                    .starts_with(&format!("{}/", Self::rust_children(m)))
        };
        if self.rust_package(&from.path) != self.rust_package(&module.path) {
            Reach::Public
        } else if inside(module) {
            Reach::Module
        } else {
            Reach::Crate
        }
    }

    /// What `module` supplies for `name`, as seen from `from`.
    pub(super) fn rust_export<'a>(
        &'a self,
        module: &'a File,
        name: &str,
        from: &File,
    ) -> Export<'a> {
        self.rust_supply(module, name, from, Reach::Module, HOPS, &mut { VISITS })
    }

    /// An item re-exported by a `use` is only as visible as both, so `need`
    /// carries what the first lookup required down the chain.
    fn rust_supply<'a>(
        &'a self,
        m: &'a File,
        name: &str,
        from: &File,
        need: Reach,
        hops: u8,
        visits: &mut u16,
    ) -> Export<'a> {
        let s = &m.symbols;
        let reach = self.rust_reach(from, m).max(need);
        if hops == 0 || *visits == 0 || s.grammar != Grammar::Rust {
            return Export::UNKNOWN;
        }
        *visits -= 1;
        let top = |j: &&Import| j.reach >= reach && !j.local && Self::rust_outside(m, j.byte);
        let mut own = Export {
            hits: Vec::new(),
            sure: 0,
            absent: ALL,
            open: 0,
            named: 0,
        };
        for d in m.named(name) {
            if d.kind != Kind::Macro && d.reach >= reach && self.rust_top(m, d) {
                own.hits.push((m, d));
            }
        }
        // A `#[macro_export]` macro is an item of its crate's root.
        if matches!(m.path.rsplit('/').next(), Some("lib.rs" | "main.rs"))
            && crate_root(self, directory(&m.path)).0 == directory(&m.path)
        {
            let package = self.rust_package(&m.path);
            own.hits.extend((self.candidates(m, name)).filter(|(o, d)| {
                d.kind == Kind::Macro && d.exported && self.rust_package(&o.path) == package
            }));
        }
        // Hits a followed `use` found without settling them stay unsure.
        let mut unsure = 0;
        for j in s.imports.iter().filter(top).filter(|j| j.alias == name) {
            // `use name;` can re-export this module's `macro_rules!`.
            let local = |d: &&Definition| d.kind == Kind::Macro && self.rust_top(m, d);
            let macros = m.named(&j.name).filter(local).map(|d| (m, d));
            let found = match j.module.is_empty().then(|| macros.collect::<Vec<_>>()) {
                Some(hits) if !hits.is_empty() => Export {
                    hits,
                    sure: MACROS,
                    absent: 0,
                    open: 0,
                    named: 0,
                },
                _ => (self.rust_module(m, &j.module)).map_or(Export::UNKNOWN, |t| {
                    self.rust_supply(t, &j.name, m, reach, hops - 1, visits)
                }),
            };
            own.absent &= found.absent;
            own.open |= found.open;
            own.named |= found.named;
            if found.hits.is_empty() {
                own.named |= found.open | ALL & !found.absent;
            }
            unsure |= spaces_of(&found.hits) & !found.sure;
            own.hits.extend(found.hits);
        }
        own.sure = spaces_of(&own.hits) & !unsure;
        own.absent &= !own.sure;
        // A nested group at module level, which is not read, may bind it.
        let unread = s.rust_unread.iter().filter(|(r, _)| r.start == 0);
        if unread.into_iter().any(|(_, w)| &**w == name || &**w == "*") {
            own.absent = 0;
        }
        own.open |= if s.uncertain_bindings { ALL } else { 0 };
        for &(b, open) in &s.rust_open {
            if Self::rust_outside(m, b) {
                own.open |= open & ALL;
            }
        }
        let globs = s.imports.iter().filter(top).filter(|j| j.alias == "*");
        let globs = globs.map(|j| {
            (self.rust_module(m, &j.module)).map_or(Export::UNKNOWN, |t| {
                self.rust_supply(t, name, m, reach, hops - 1, visits)
            })
        });
        own.globs(globs.collect::<Vec<_>>())
    }

    /// What the globs of `f` supply for `name` at `n`, or None where a glob
    /// visible there is inside an inline module.
    pub(super) fn rust_globs<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        name: &str,
    ) -> Option<Export<'a>> {
        let (mut globs, mut visits) = (Vec::new(), VISITS);
        for j in f
            .symbols
            .imports
            .iter()
            .filter(|j| j.alias == "*" && j.visible_at(n))
        {
            if !Self::rust_outside(f, j.byte) {
                return None;
            }
            globs.push(
                (self.rust_module(f, &j.module)).map_or(Export::UNKNOWN, |t| {
                    self.rust_supply(t, name, f, Reach::Module, HOPS, &mut visits)
                }),
            );
        }
        let none = Export {
            hits: Vec::new(),
            sure: 0,
            absent: ALL,
            open: 0,
            named: 0,
        };
        Some(none.globs(globs))
    }
}
