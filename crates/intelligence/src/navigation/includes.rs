//! A literal include! contributes items to its caller's lexical scope.
//! Keep these conflicts on one side. They never supply navigation targets.
use super::*;
use std::ops::Range;

/// An inline module in foo.rs may select a file below foo/ or next
/// to foo.rs, depending on how the enclosing module was selected.
#[derive(Debug, PartialEq)]
pub enum RustModulePath {
    Literal { nested: bool, path: Box<str> },
    // Try both name.rs and name/mod.rs. Only identifiers, never path
    // literals, are normalized to NFC when building these names.
    Conventional { nested: bool, path: Box<str> },
    Unknown,
    Truncated,
}

impl RustScope {
    pub(super) fn shadow(&mut self, name: &str) {
        self.glob |= name == "*";
        self.slice_shadowed |= name == "str";
        self.owned_shadowed |= name == "String";
        if let Some(i) = RUST_LIBRARIES.iter().position(|&root| name == root) {
            self.roots[i] = Some(RustOverride::AllEditions);
        }
    }

    pub(super) fn trait_import(&mut self, root: Option<usize>) {
        match root {
            Some(i) => self.imports[i] = true,
            None => self.extension = true,
        }
    }

    fn merge(&mut self, other: Self) -> bool {
        let before = *self;
        self.modules |= other.modules;
        self.no_std |= other.no_std;
        self.prelude_overridden |= other.prelude_overridden;
        self.glob |= other.glob;
        self.slice_shadowed |= other.slice_shadowed;
        self.owned_shadowed |= other.owned_shadowed;
        self.extension |= other.extension;
        for i in 0..RUST_LIBRARIES.len() {
            self.roots[i] = self.roots[i].max(other.roots[i]);
            self.imports[i] |= other.imports[i];
            self.extension |= self.imports[i] && self.roots[i].is_some();
        }
        *self != before
    }
}

impl File {
    pub(super) fn rust_at(&self, byte: u32) -> RustScope {
        let i = self
            .rust_blocks
            .partition_point(|(start, _)| *start <= byte);
        if i == 0 {
            self.rust
        } else {
            self.rust_blocks[i - 1].1
        }
    }
}

impl Symbols {
    pub fn has_rust_sources(&self) -> bool {
        self.rust_methods
            .as_ref()
            .is_some_and(|m| !m.includes.is_empty() || !m.module_paths.is_empty())
    }

    pub fn rust_module_paths(&self) -> impl Iterator<Item = &RustModulePath> {
        self.rust_methods.iter().flat_map(|m| &m.module_paths)
    }

    fn rust_type_bindings(&self) -> impl Iterator<Item = (&Range<u32>, &'static str)> {
        [
            ("str", "str"),
            ("r#str", "str"),
            ("String", "String"),
            ("r#String", "String"),
        ]
        .into_iter()
        .flat_map(|(name, ty)| {
            self.definitions
                .get(name)
                .into_iter()
                .flatten()
                .map(move |d| (&d.scope, ty))
        })
    }

    /// Upper bound on the number of scopes and edges for a new spelling
    /// of this file. Several links can select the same saved blob.
    pub fn rust_include_cost(&self) -> usize {
        1 + self.rust_type_bindings().count()
            + self.rust_methods.as_ref().map_or(0, |m| {
                m.includes.len()
                    + m.type_imports.len()
                    + m.trait_imports.len()
                    + self.rust_inline.len()
                    + m.module_paths.len()
            })
    }
}

#[derive(Default)]
struct Scope {
    facts: RustScope,
    module: bool,
    file_root: Option<usize>,
    callers: Vec<usize>,
    children: Vec<usize>,
}

struct Source<'a> {
    path: &'a str,
    root: usize,
    blocks: HashMap<Range<u32>, usize>,
    uncertain_owner: bool,
    // Both mod and include! inherit the selecting crate's context.
    selected: Vec<&'a str>,
    inherited: RustScope,
}

/// Transient graph of saved source paths and the blocks containing literal
/// includes. Keys are snapshot paths, never blob ids or live filenames.
#[derive(Default)]
pub struct RustIncludes<'a> {
    sources: HashMap<&'a str, Source<'a>>,
    scopes: Vec<Scope>,
    unseen: HashMap<&'a str, Option<&'a str>>,
    packages: HashSet<&'a str>,
}

impl<'a> RustIncludes<'a> {
    /// A block retains two transitions in the final side index.
    pub fn estimated_bytes(&self) -> usize {
        self.sources.values().map(|s| s.blocks.len()).sum::<usize>()
            * 2
            * size_of::<(u32, RustScope)>()
    }

    fn source(&mut self, path: &'a str) -> &mut Source<'a> {
        self.sources.entry(path).or_insert_with(|| {
            self.scopes.push(Scope::default());
            Source {
                path,
                root: self.scopes.len() - 1,
                blocks: HashMap::new(),
                uncertain_owner: false,
                selected: Vec::new(),
                inherited: RustScope::default(),
            }
        })
    }

    fn block(&mut self, name: &str, range: &Range<u32>) -> usize {
        let source = self.sources.get_mut(name).unwrap();
        if range.end == u32::MAX {
            return source.root;
        }
        *source.blocks.entry(range.clone()).or_insert_with(|| {
            self.scopes.push(Scope {
                file_root: Some(source.root),
                ..Default::default()
            });
            self.scopes.len() - 1
        })
    }

    /// The loader resolves saved names relative to the caller, including
    /// when the same source was selected under more than one name.
    pub fn record(
        &mut self,
        name: &'a str,
        saved: &'a str,
        symbols: &Symbols,
        mut resolve: impl FnMut(&str) -> Option<&'a str>,
    ) {
        let source = self.source(name);
        source.path = saved;
        let root = source.root;
        self.scopes[root].facts.merge(symbols.rust_exports);
        for (range, ty) in symbols.rust_type_bindings() {
            let id = self.block(name, range);
            self.scopes[id].facts.shadow(ty);
        }
        let Some(methods) = &symbols.rust_methods else {
            return;
        };
        for range in &symbols.rust_inline {
            let id = self.block(name, range);
            self.scopes[id].module = true;
        }
        for (range, ty) in &methods.type_imports {
            let id = self.block(name, range);
            self.scopes[id].facts.shadow(ty);
        }
        for import in &methods.trait_imports {
            let id = self.block(name, &import.scope);
            self.scopes[id].facts.trait_import(import.library_root);
        }
        for (range, literal) in &methods.includes {
            let caller = self.block(name, range);
            if let Some(target) = resolve(literal) {
                let child = self.source(target).root;
                self.scopes[child].callers.push(caller);
                self.scopes[caller].children.push(child);
            } else {
                // An unread include could introduce any type or trait.
                self.scopes[caller].facts.prelude_overridden = true;
            }
        }
    }

    /// A skipped source may be the only record of a caller in another
    /// package. No package boundary can rule out that caller on this side.
    pub fn uncertain_side() -> Self {
        let mut includes = Self::default();
        includes.unseen_package("", None);
        includes
    }

    /// An unseen root or provider can change the prelude or include files
    /// in its package without leaving individual sites we can check.
    /// In a known caller we can restrict a missing include to its block.
    pub fn unseen_package(&mut self, package: &'a str, caller: Option<&'a str>) {
        self.unseen.insert(package, caller);
    }

    /// An independent nested package has its own sources and prelude.
    pub fn package_boundaries(&mut self, packages: impl Iterator<Item = &'a str>) {
        if !self.unseen.is_empty() {
            self.packages.extend(packages);
        }
    }

    /// An additional crate can select just this source across a package
    /// boundary. Its prelude is ambient, not an item supplied by the file.
    pub fn uncertain_owner(&mut self, name: &'a str) {
        self.source(name).uncertain_owner = true;
    }

    /// A selected module or inclusion inherits the crate's prelude and
    /// library names. Only an inclusion also shares lexical bindings.
    pub fn selects(&mut self, from: &'a str, to: &'a str) {
        self.source(to);
        self.source(from).selected.push(to);
    }

    fn uncertain(&self, path: &str) -> bool {
        if self.unseen.is_empty() {
            return false;
        }
        // Only a package starts a new scope. A missing include in a
        // subdirectory can't clear uncertainty inherited from its parent.
        let mut uncertain = false;
        for dir in rust_ancestors(path) {
            if self.packages.contains(dir) {
                uncertain = false;
            }
            uncertain |= self
                .unseen
                .get(dir)
                .is_some_and(|&caller| caller != Some(path));
        }
        uncertain
    }

    fn propagate(&mut self, upward: bool) {
        let edges: fn(&Scope) -> &[usize] = if upward {
            |s| &s.callers
        } else {
            |s| &s.children
        };
        let mut pending: Vec<_> = (0..self.scopes.len()).collect();
        while let Some(id) = pending.pop() {
            let facts = self.scopes[id].facts;
            // An included declaration inside a block still adds a module
            // to this crate. Its lexical imports stay inside the block.
            if upward
                && facts.modules
                && let Some(root) = self.scopes[id].file_root
                && !self.scopes[root].facts.modules
            {
                self.scopes[root].facts.modules = true;
                pending.push(root);
            }
            for i in 0..edges(&self.scopes[id]).len() {
                let to = edges(&self.scopes[id])[i];
                // A nested module has its own imports. It still sees the
                // enclosing crate's prelude and possible root overrides.
                let facts = if !upward && self.scopes[to].module {
                    RustScope {
                        prelude_overridden: facts.prelude_overridden,
                        roots: facts.roots,
                        ..Default::default()
                    }
                } else {
                    facts
                };
                // Each flag changes at most once per scope, even on cycles.
                if self.scopes[to].facts.merge(facts) {
                    pending.push(to);
                }
            }
        }
    }

    pub(super) fn share_items(&mut self, index: &mut Index) {
        // First share only the items a file introduces. A conflict inherited
        // from one caller must not flow back out to an independent caller.
        self.propagate(true);
        // A root alias and the mod declaration it affects can themselves
        // be in different fragments. Apply edition rules after joining them.
        for (&path, source) in &self.sources {
            let facts = self.scopes[source.root].facts;
            index.rust_root(path, facts);
            if let Some(&id) = index.paths.get(source.path) {
                index.files[id].rust.modules |= facts.modules;
            }
        }
        if !self.unseen.is_empty() {
            for file in &mut index.files {
                if file.symbols.grammar == Grammar::Rust && self.uncertain(&file.path) {
                    file.rust.prelude_overridden = true;
                }
            }
        }
    }

    pub(super) fn finish(mut self, index: &mut Index) {
        let mut events = Vec::new();
        let mut pending = Vec::new();
        for (&path, source) in &self.sources {
            let mut ambient = RustScope::default();
            let file = index
                .paths
                .get(source.path)
                .copied()
                .filter(|&id| index.files[id].symbols.grammar == Grammar::Rust);
            ambient.prelude_overridden = source.uncertain_owner
                || self.uncertain(path)
                || file.is_some_and(|id| index.files[id].rust.prelude_overridden);
            for (i, root) in RUST_LIBRARIES.into_iter().enumerate() {
                if index.rust_library_overridden(path, root)
                    || index
                        .definitions
                        .get(&Grammar::Rust)
                        .is_some_and(|defs| defs.contains_key(root))
                {
                    ambient.roots[i] = Some(RustOverride::AllEditions);
                }
            }
            if ambient != RustScope::default() {
                pending.push((path, ambient));
            }
            // The nearest enclosing include scope supplies the remaining
            // bindings. Closing a block restores the enclosing scope.
            let mut blocks: Vec<_> = source.blocks.iter().collect();
            blocks.sort_unstable_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
            let mut stack = vec![(u32::MAX, source.root)];
            for (range, &id) in blocks {
                while stack.last().unwrap().0 <= range.start {
                    stack.pop();
                }
                let parent = stack.last().unwrap().1;
                self.scopes[parent].children.push(id);
                stack.push((range.end, id));
                if let Some(file) = file {
                    events.push((file, range.start, id));
                    events.push((file, range.end, parent));
                }
            }
        }
        // Carry only the prelude and edition-checked library overrides.
        // Keep them separate from lexical facts even when a file is both
        // included and declared as a module, or selected on a cycle.
        while let Some((path, ambient)) = pending.pop() {
            let source = self.sources.get_mut(path).unwrap();
            if source.inherited.merge(ambient) {
                self.scopes[source.root].facts.merge(ambient);
                pending.extend(source.selected.iter().map(|&to| (to, ambient)));
            }
        }
        self.propagate(false);
        let mut touched = HashSet::new();
        for (file, start, scope) in events {
            touched.insert(file);
            index.files[file]
                .rust_blocks
                .push((start, self.scopes[scope].facts));
        }
        for source in self.sources.into_values() {
            let Some(&id) = index.paths.get(source.path) else {
                continue;
            };
            let file = &mut index.files[id];
            if file.symbols.grammar != Grammar::Rust {
                continue;
            }
            file.rust.merge(self.scopes[source.root].facts);
        }
        for id in touched {
            let file = &mut index.files[id];
            file.rust_blocks.sort_unstable_by_key(|(at, _)| *at);
            file.rust_blocks.dedup_by(|(a, outer), (b, inner)| {
                if a != b {
                    return false;
                }
                inner.merge(*outer);
                true
            });
        }
    }
}
