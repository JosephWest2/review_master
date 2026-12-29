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

/// What one response has looked up so far. Files and imports are told apart
/// by address: the index does not move while the response borrows it. Files
/// with the same text share their imports, so an import's address is only
/// used with its file's.
#[derive(Default)]
pub(crate) struct RustExports<'a> {
    /// The module that an import of a file names.
    modules: Modules<'a>,
    /// What some imports of a file supply for a name.
    exports: HashMap<(usize, Vec<usize>, &'a str), Known<Supplied<'a>>>,
}

/// With whether an unread file may change it.
type Known<T> = (Option<T>, bool);
type Modules<'a> = HashMap<(usize, usize), Known<Module<'a>>>;
type Supplied<'a> = (&'a File, Export<'a>);

fn address<T>(t: &T) -> usize {
    std::ptr::from_ref(t).addr()
}

/// A module in its own file, as a path names it.
#[derive(Clone, Copy)]
struct Module<'a> {
    file: &'a File,
    /// The path starts with a crate's name, which only another crate uses: an
    /// integration test or a binary too, in the same package.
    other: bool,
    /// The file is the root of its crate.
    root: bool,
}

/// One lookup on its way through the modules.
struct Walk<'a, 'b> {
    /// The file where it started.
    from: &'b File,
    visits: u16,
    modules: &'b mut Modules<'a>,
}

impl<'a, 'b> Walk<'a, 'b> {
    fn new(from: &'b File, modules: &'b mut Modules<'a>) -> Self {
        Walk {
            from,
            visits: VISITS,
            modules,
        }
    }
}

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
/// that is not followed may supply it.
#[derive(Clone)]
pub(crate) struct Export<'a> {
    pub(super) hits: Vec<Hit<'a>>,
    pub(super) sure: u8,
    pub(super) absent: u8,
    pub(super) open: u8,
}

fn spaces_of(hits: &[Hit<'_>]) -> u8 {
    hits.iter().fold(0, |s, (_, d)| s | space(d))
}

impl<'a> Export<'a> {
    const UNKNOWN: Self = Export {
        hits: Vec::new(),
        sure: 0,
        absent: 0,
        open: ALL,
    };

    /// Whether these declarations answer a name in the namespaces `wanted`.
    /// A name in a `use` imports each item of that name, so any item known
    /// to be there answers it.
    pub(super) fn settles(&self, wanted: u8) -> bool {
        let found = spaces_of(&self.hits);
        match wanted {
            ALL => found != 0 && found & !self.sure == 0,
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
            for hit in glob.hits.into_iter().filter(|(_, d)| space(d) & found != 0) {
                if !self.hits.iter().any(|(_, h)| std::ptr::eq(*h, hit.1)) {
                    self.hits.push(hit);
                }
            }
        }
        let free = ALL & !bound;
        self.sure |= free & once & !unsure & !maybe & !unseen;
        self.absent &= !once;
        self
    }
}

impl Index {
    /// The file of the module `path` names from file `from`, for a path such
    /// as `crate::a::b`, `super::a`, `self::a`, `dep::a` or a child `a::b`.
    /// None where it is not a module in its own conventional file.
    fn rust_module<'a>(&'a self, from: &'a File, path: &str) -> Option<Module<'a>> {
        let mut other = false;
        let file = |p: &str| self.file_at(p).map(|id| &self.files[id]);
        let mut parts = path.trim_start_matches("::").split("::").peekable();
        let mut at = match *parts.peek()? {
            "crate" => {
                parts.next();
                let (root, ..) = crate_root(self, directory(&from.path));
                let (lib, bin) = (format!("{root}/lib.rs"), format!("{root}/main.rs"));
                match (file(&lib), file(&bin)) {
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
                    other = true;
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
        let dir = directory(&at.path);
        Some(Module {
            file: at,
            other,
            root: crate_root(self, dir).0 == dir,
        })
    }

    /// The directory a module's children are in.
    fn rust_children(file: &File) -> &str {
        match file.path.rsplit('/').next() {
            Some("lib.rs" | "main.rs" | "mod.rs") => directory(&file.path),
            _ => file.path.trim_end_matches(".rs"),
        }
    }

    /// Whether a module's file declares `mod name;`, and not also inline for
    /// another platform, with no `#[path]`, or can in a macro, as in
    /// `cfg_fs! { pub mod fs; }`.
    fn rust_declares(&self, module: &File, name: &str) -> bool {
        let s = &module.symbols;
        !s.rust_module_paths
            && match module
                .named(name)
                .filter(|d| d.kind == Kind::Module && Self::rust_top(d))
                .map(|d| d.signature.trim_end().ends_with(';'))
                .reduce(|a, b| a && b)
            {
                Some(files) => files,
                None => s.rust_open & 8 != 0,
            }
    }

    /// The file of `mod name;` in a module's file.
    fn rust_child<'a>(&'a self, module: &File, name: &str) -> Option<&'a File> {
        if !self.rust_declares(module, name) {
            return None;
        }
        let dir = Self::rust_children(module);
        let [a, b] = [format!("{dir}/{name}.rs"), format!("{dir}/{name}/mod.rs")];
        match (self.file_at(&a), self.file_at(&b)) {
            (Some(id), None) | (None, Some(id)) => Some(&self.files[id]),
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
        let mut found = (candidates.iter().filter_map(|p| self.file_at(p)))
            .map(|id| &self.files[id])
            .filter(|p| self.rust_declares(p, stem));
        match (found.next(), found.next()) {
            (Some(parent), None) => Some(parent),
            _ => None,
        }
    }

    /// Whether a declaration is an item of a module, not a local, a
    /// parameter or a member.
    fn rust_top(d: &Definition) -> bool {
        !d.local && !d.type_parameter && d.owner.is_none()
    }

    pub(super) fn rust_outside(file: &File, byte: u32) -> bool {
        !file.symbols.rust_inline.iter().any(|r| r.contains(&byte))
    }

    /// The least visibility an item of `module` needs to be named from `from`,
    /// in the same crate.
    fn rust_reach(from: &File, module: &File) -> Reach {
        let children = Self::rust_children(module);
        let under = |dir: &str| {
            let rest = from.path.strip_prefix(dir);
            dir.is_empty() || rest.is_some_and(|r| r.starts_with('/') || r == ".rs")
        };
        if from.path == module.path || under(children) {
            Reach::Module
        } else if under(directory(children)) {
            Reach::Parent
        } else {
            Reach::Crate
        }
    }

    /// The module that the import `i` of `from` names, once in a response.
    fn rust_target<'a>(
        &'a self,
        from: &'a File,
        i: &'a Import,
        modules: &mut Modules<'a>,
    ) -> Option<Module<'a>> {
        let (module, unread) = *modules
            .entry((address(from), address(i)))
            .or_insert_with(|| unread::noting(|| self.rust_module(from, &i.module)));
        self.note(unread);
        module
    }

    /// The module that the import `i` of `from` names, and what it supplies
    /// for `name`. None where the module is not followed.
    pub(super) fn rust_export<'a>(
        &'a self,
        from: &'a File,
        i: &'a Import,
        name: &'a str,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<Supplied<'a>> {
        self.rust_kept(from, &[i], name, expand, |modules| {
            let m = self.rust_target(from, i, modules)?;
            let walk = &mut Walk::new(from, modules);
            Some((m.file, self.rust_supply(m, name, from, HOPS, walk)))
        })
    }

    /// Gives what `supply` finds for `name` through `imports` of `f`, once in
    /// a response. It must depend on nothing else: not on the position or the
    /// namespace of a use.
    fn rust_kept<'a>(
        &'a self,
        f: &'a File,
        imports: &[&'a Import],
        name: &'a str,
        expand: &mut Expansion<'a, '_>,
        supply: impl FnOnce(&mut Modules<'a>) -> Option<Supplied<'a>>,
    ) -> Option<Supplied<'a>> {
        let mut own = Kept::default();
        let RustExports { modules, exports } = match expand.kept() {
            Some(kept) => &mut kept.rust_exports,
            None => &mut own.rust_exports,
        };
        let imports = imports.iter().map(|&i| address(i)).collect();
        let (found, unread) = exports
            .entry((address(f), imports, name))
            .or_insert_with(|| unread::noting(|| supply(modules)));
        self.note(*unread);
        found.clone()
    }

    /// `by` is the module that re-exports from this one, or the file where the
    /// lookup started. An item has to be visible to both: a child's private
    /// `use` is not part of what its parent's glob supplies.
    fn rust_supply<'a>(
        &'a self,
        module: Module<'a>,
        name: &str,
        by: &File,
        hops: u8,
        walk: &mut Walk<'a, '_>,
    ) -> Export<'a> {
        let m = module.file;
        let s = &m.symbols;
        if hops == 0 || walk.visits == 0 {
            return Export::UNKNOWN;
        }
        walk.visits -= 1;
        let reach = match module.other {
            true => Reach::Public,
            false => Self::rust_reach(walk.from, m).max(Self::rust_reach(by, m)),
        };
        let top = |j: &&Import| j.reach >= reach && !j.local && Self::rust_outside(m, j.byte);
        let mut own = Export {
            hits: Vec::new(),
            sure: 0,
            absent: ALL,
            open: 0,
        };
        for d in m.named(name) {
            if d.reach >= reach && Self::rust_top(d) {
                own.hits.push((m, d));
            }
        }
        // A `#[macro_export]` macro is an item of its crate's root.
        if module.root {
            let package = self.rust_package(&m.path);
            own.hits.extend((self.candidates(m, name)).filter(|(o, d)| {
                d.kind == Kind::Macro && d.exported && self.rust_package(&o.path) == package
            }));
        }
        // Hits a followed `use` found without settling them stay unsure.
        let mut unsure = 0;
        for j in s.imports.iter().filter(top).filter(|j| j.alias == name) {
            // `use name;` can re-export this module's `macro_rules!`.
            let local = |d: &&Definition| d.kind == Kind::Macro && Self::rust_top(d);
            let macros = m.named(&j.name).filter(local).map(|d| (m, d));
            let found = match j.module.is_empty().then(|| macros.collect::<Vec<_>>()) {
                Some(hits) if !hits.is_empty() => Export {
                    hits,
                    sure: MACROS,
                    absent: 0,
                    open: 0,
                },
                _ => self.rust_step(module, j, &j.name, hops, walk),
            };
            own.absent &= found.absent;
            own.open |= found.open;
            unsure |= spaces_of(&found.hits) & !found.sure;
            own.hits.extend(found.hits);
        }
        own.sure = spaces_of(&own.hits) & !unsure;
        // A nested group at module level, which is not read, may bind it.
        let unread = s.rust_unread.iter().filter(|(r, _)| r.start == 0);
        if unread.into_iter().any(|(_, w)| &**w == name) {
            own.absent = 0;
        }
        own.open |= s.rust_open & ALL | if s.uncertain_bindings { ALL } else { 0 };
        let globs = s.imports.iter().filter(top).filter(|j| j.alias == "*");
        let globs = globs.map(|j| self.rust_step(module, j, name, hops, walk));
        own.globs(globs.collect::<Vec<_>>())
    }

    /// What the import `j` of a module supplies for `name`, one step further.
    fn rust_step<'a>(
        &'a self,
        module: Module<'a>,
        j: &'a Import,
        name: &str,
        hops: u8,
        walk: &mut Walk<'a, '_>,
    ) -> Export<'a> {
        let Some(t) = self.rust_target(module.file, j, walk.modules) else {
            return Export::UNKNOWN;
        };
        let other = module.other || t.other;
        self.rust_supply(Module { other, ..t }, name, module.file, hops - 1, walk)
    }

    /// What the globs of `f` supply for `name` at `n`, or None where a glob
    /// visible there is inside an inline module.
    pub(super) fn rust_globs<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        name: &'a str,
        expand: &mut Expansion<'a, '_>,
    ) -> Option<Export<'a>> {
        let globs = (f.symbols.imports.iter())
            .filter(|j| j.alias == "*" && j.visible_at(n))
            .collect::<Vec<_>>();
        if !globs.iter().all(|j| Self::rust_outside(f, j.byte)) {
            return None;
        }
        let supply = |modules: &mut Modules<'a>| {
            let walk = &mut Walk::new(f, modules);
            let globs = globs.iter().map(|j| {
                (self.rust_target(f, j, walk.modules)).map_or(Export::UNKNOWN, |t| {
                    self.rust_supply(t, name, f, HOPS, walk)
                })
            });
            let none = Export {
                hits: Vec::new(),
                sure: 0,
                absent: ALL,
                open: 0,
            };
            Some((f, none.globs(globs.collect())))
        };
        self.rust_kept(f, &globs, name, expand, supply)
            .map(|(_, export)| export)
    }
}
