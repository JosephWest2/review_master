//! A Rust method link needs a chain of concrete declarations. Never pick the
//! first spelling match, even if the snapshot only has one.
use super::*;
use unicode_normalization::{UnicodeNormalization, is_nfc};

// Classify each spelling once per file-link iterator. A declaration is
// identified by its path and position, even for a shared parse. Multiple
// methods for that owner make the entry ambiguous for every caller.
struct Candidates<'a> {
    owners: HashMap<(&'a str, u32), Option<Hit<'a>>>,
    foreign: Vec<Hit<'a>>,
    imports: [ImportCheck; 2],
}
type Receiver<'a> = (Hit<'a>, RustSelfKind);

#[derive(Default)]
pub(in crate::navigation) struct MethodCache<'a> {
    names: HashMap<&'a str, Option<Candidates<'a>>>,
    standalone: Option<bool>,
    connected: HashMap<&'a str, bool>,
    macros: MacroScopes,
    // Only imports that could supply a trait need per-method checks.
    possible_traits: Option<Vec<TraitImport<'a>>>,
    // The last annotation, keyed by the actual declaration in this file.
    binding: Option<(u32, Hit<'a>)>,
    // The caller (and therefore field visibility) is fixed for the batch.
    fields: HashMap<(&'a str, u32, &'a str), Option<Receiver<'a>>>,
}

// Blocks are recorded on entry, including invocations after the call.
// Links visit one file in byte order, so only the furthest end of any
// potentially item-producing block seen so far can affect the next call.
#[derive(Default)]
struct MacroScopes {
    next: usize,
    until: u32,
    imports: Option<bool>,
}

impl MacroScopes {
    fn opaque(&mut self, index: &Index, f: &File, byte: u32) -> bool {
        if *self
            .imports
            .get_or_insert_with(|| f.symbols.rust_file_macro || index.rust_macro_imports(f))
        {
            return true;
        }
        for m in &f.symbols.rust_block_macros[self.next..] {
            if m.scope.start > byte {
                break;
            }
            self.next += 1;
            if m.scope.end > self.until.max(byte)
                && m.name.as_ref().is_none_or(|name| {
                    index.noncanonical_rust_names.contains(&**name)
                        || !f.rust_non_item_macro(name, m.byte)
                })
            {
                self.until = m.scope.end;
            }
        }
        byte < self.until
    }
}

struct TraitImport<'a> {
    import: &'a Import,
    // None means we cannot rule out a competing method.
    source: Option<&'a str>,
}

#[derive(Default)]
struct ImportCheck {
    until: u32,
    clear: bool,
}

impl<'a> Candidates<'a> {
    // An inherent method wins at the *same* receiver type. With a value
    // Rust tries T, &T and &mut T in order. With a reference there can
    // also be candidates before dereferencing it.
    fn first(
        &mut self,
        index: &'a Index,
        f: &'a File,
        n: &Occurrence,
        call: &RustCall,
        receivers: (RustSelfKind, RustSelfKind),
        possible_traits: &mut Option<Vec<TraitImport<'a>>>,
    ) -> bool {
        use RustSelfKind::*;
        let (actual, expected) = receivers;
        if actual == expected {
            return true;
        }
        if f.symbols.rust_file_macro
            || call.opaque_import
            || call.statement_macro && expected != Shared
        {
            return false;
        }
        // Links visit one file in byte order. Reuse the import decision for
        // this spelling only until a block use enters or leaves scope. For a
        // value calling &self, only consuming traits can precede the method.
        let shared = (actual, expected) == (Value, Shared);
        let check = &mut self.imports[usize::from(shared)];
        if n.byte < check.until {
            return check.clear;
        }
        // Module paths are relative to the file and independent of the
        // call. Resolve each once, even across distinct method names and
        // block uses. Keep the original scopes on all remaining imports.
        let imports = possible_traits.get_or_insert_with(|| {
            f.symbols
                .imports
                .iter()
                .filter_map(|i| index.rust_trait_import(f, i))
                .collect()
        });
        check.until = u32::MAX;
        check.clear = !prelude_method(&n.name, shared)
            && imports.iter().all(|entry| {
                let i = entry.import;
                if n.byte < i.scope.start {
                    check.until = check.until.min(i.scope.start);
                    return true;
                }
                if !i.visible_at(n) {
                    return true;
                }
                check.until = check.until.min(i.scope.end);
                shared && entry.borrows(&self.foreign)
            });
        check.clear
    }
}

impl TraitImport<'_> {
    fn borrows(&self, foreign: &[Hit<'_>]) -> bool {
        let Some(source) = self.source else {
            return false;
        };
        let Some((other, d)) = unique(
            foreign
                .iter()
                .copied()
                .filter(|(_, d)| d.owner.as_deref() == Some(&self.import.name)),
        ) else {
            return false;
        };
        matches!(
            d.rust,
            RustDecl::TraitMethod(RustSelfKind::Shared | RustSelfKind::Mutable)
        ) && !other.symbols.uncertain_bindings
            && other.path == source
    }
}

// The standard prelude is in scope even in a file with no use declarations.
// Consuming methods precede both borrows. A shared method such as Clone::clone
// cannot steal a call to an inherent clone(&self) on an owned value.
fn prelude_method(name: &str, shared: bool) -> bool {
    const CONSUMING: &str =
        "into try_into into_iter into_future clamp max min count last step_by chain zip
        intersperse intersperse_with map collect collect_into for_each filter filter_map enumerate
        peekable skip_while take_while map_while skip take scan flat_map flatten map_windows fuse
        inspect partition partition_in_place is_partitioned fold reduce max_by_key max_by min_by_key
        min_by rev unzip copied cloned cycle array_chunks sum product cmp cmp_by partial_cmp
        partial_cmp_by eq eq_by ne lt le gt ge is_sorted is_sorted_by is_sorted_by_key rfold";
    const BORROWED: &str =
        "clone clone_from to_owned to_string as_ref as_mut size_hint len is_empty
        next next_back next_chunk advance_by advance_back_by nth nth_back by_ref try_collect
        try_fold try_rfold try_reduce try_for_each all any find rfind try_find find_map position
        rposition extend extend_one extend_reserve";
    CONSUMING.split_ascii_whitespace().any(|s| name == s)
        || !shared && BORROWED.split_ascii_whitespace().any(|s| name == s)
}

fn source_root(path: &str) -> &str {
    // A child named `src` is still in the enclosing tree.
    if path.starts_with("src/") {
        "src"
    } else if let Some((prefix, _)) = path.split_once("/src/") {
        &path[..prefix.len() + 4]
    } else {
        ""
    }
}

// A repository-level lib.rs or main.rs can include any of its descendants,
// even a module called src. A nested source tree cannot rule out an overlap.
fn affected(roots: &HashSet<String>, root: &str) -> bool {
    if root.is_empty() {
        !roots.is_empty()
    } else {
        roots.contains(root)
            || root
                .match_indices('/')
                .any(|(end, _)| roots.contains(&root[..end]))
    }
}

fn child(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.into()
    } else {
        format!("{dir}/{name}")
    }
}

fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let item = items.next()?;
    items.next().is_none().then_some(item)
}

impl File {
    fn rust_module_path(&self, root: &str) -> Option<&str> {
        let dir = directory(&self.path);
        match self.path.rsplit('/').next()? {
            "lib.rs" | "main.rs" if dir == root => Some(dir),
            "mod.rs" => Some(dir),
            _ => self.path.strip_suffix(".rs"),
        }
    }

    // Private items also belong to descendants of the defining module.
    // Only use the directory relationship after verifying both mod chains.
    fn rust_visible(&self, visibility: Visibility, caller: &File, root: &str) -> bool {
        if visibility == Visibility::Exported || std::ptr::eq(self, caller) {
            return true;
        }
        let (Some(mut scope), Some(caller)) =
            (self.rust_module_path(root), caller.rust_module_path(root))
        else {
            return false;
        };
        if visibility == Visibility::Parent && scope != root {
            scope = directory(scope);
        }
        scope == root
            || caller == scope
            || caller
                .strip_prefix(scope)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    // The ordinary index preserves spelling. A raw identifier binds the same
    // name, so it can hide a declaration even though it supplies no jump.
    fn rust_named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Definition> + use<'a> {
        self.named(name).chain(self.named(&format!("r#{name}")))
    }

    // File-level declarations are always candidates. With a binding site,
    // also search nested scopes that could contain it. Skip disjoint ranges
    // even when thousands of modules reuse the same type name.
    fn rust_types_named<'a>(
        &'a self,
        name: &str,
        at: Option<u32>,
    ) -> impl Iterator<Item = &'a Definition> + use<'a> {
        let types = |key: &str| {
            self.symbols
                .rust_types
                .get_key_value(key)
                .into_iter()
                .flat_map(move |(name, entries)| {
                    let defs = &self.symbols.definitions[name];
                    let split = entries.partition_point(|e| e.until == 0);
                    let (global, nested) = entries.split_at(split);
                    let possible = match at {
                        None => &[][..],
                        Some(pos) => {
                            let end = nested
                                .partition_point(|e| defs[e.index as usize].scope.start <= pos);
                            let start = nested[..end].partition_point(|e| e.until <= pos);
                            &nested[start..end]
                        }
                    };
                    global
                        .iter()
                        .chain(possible)
                        .map(move |e| &defs[e.index as usize])
                })
        };
        types(name).chain(types(&format!("r#{name}")))
    }

    fn rust_shadowed(&self, name: &str, at: u32) -> bool {
        self.rust_types_named(name, Some(at))
            .any(|d| (d.local || d.owner.is_some()) && d.scope.contains(&at))
    }

    // Both containers and each spelling's definitions are in source order.
    // A nominal type is top-level. Search only its body, even when thousands
    // of other types declare the same field. Check nested scopes and raw
    // spellings before accepting a unique declaration.
    fn rust_field(&self, ty: &Definition, field: &str) -> Option<&Definition> {
        let at = self.symbols.names[ty.pos as usize].byte;
        let containers = &self.symbols.containers;
        let end = containers.partition_point(|(r, _)| r.start <= at);
        let (body, _) = containers[..end].last()?;
        if !body.contains(&at) {
            return None;
        }
        let fields = |name: &str| {
            let defs = self
                .symbols
                .definitions
                .get(name)
                .map_or(&[][..], Vec::as_slice);
            let start = defs.partition_point(|d| d.pos <= ty.pos);
            defs[start..]
                .iter()
                .take_while(|d| self.symbols.names[d.pos as usize].byte < body.end)
                .filter(move |d| d.kind == Kind::Field && d.scope.contains(&at))
        };
        unique(fields(field).chain(fields(&format!("r#{field}"))))
    }

    // A rule or alias generated in an enclosing module need not have a
    // definition under this spelling. Require a direct rule in scope at the invocation.
    fn rust_non_item_macro(&self, name: &str, at: u32) -> bool {
        unique(self.rust_named(name).filter(|d| d.kind == Kind::Macro)).is_some_and(|d| {
            d.rust == RustDecl::NonItemMacro
                && d.scope.contains(&at)
                && self.symbols.names[d.pos as usize].byte < at
        })
    }

    // A let takes effect after its initializer. A later binding without an
    // annotation still hides the earlier one, including in a nested pattern.
    fn rust_binding(&self, name: &str, n: &Occurrence, function: u32) -> Option<&Definition> {
        let mut best = None;
        let mut key = None;
        for d in self
            .scope_candidates(name, n.byte)
            .chain(self.scope_candidates(&format!("r#{name}"), n.byte))
            .filter(|d| d.local && d.visible_at(n) && d.scope.start >= function)
        {
            let rank = (d.scope.len(), Reverse(d.hidden.end));
            if key.is_none_or(|k| rank < k) {
                key = Some(rank);
                best = Some(d);
            } else if key == Some(rank) {
                best = None;
            }
        }
        best.filter(|d| d.rust.receiver().is_some())
    }

    // An inline module's children have the module's byte range as their
    // scope. It contains the module name, but ends before the scope of
    // the module's siblings, which also contains that name.
    fn rust_child(&self, name: &str, inline: Option<&Definition>) -> Option<&Definition> {
        let at = inline.map(|d| self.symbols.names[d.pos as usize].byte);
        unique(self.rust_types_named(name, at).filter(|d| {
            d.owner.is_none()
                && inline.map_or(!d.local, |parent| {
                    d.local
                        && d.scope.end < parent.scope.end
                        && d.scope
                            .contains(&self.symbols.names[parent.pos as usize].byte)
                })
        }))
    }

    fn rust_nominal(&self, name: &str) -> Option<&Definition> {
        if self.symbols.uncertain_bindings {
            return None;
        }
        unique(
            self.rust_types_named(name, None)
                .filter(|d| !d.local && d.owner.is_none()),
        )
        .filter(|d| d.rust == RustDecl::Nominal)
    }
}

impl Index {
    /// Record only the parts of a saved Cargo manifest that affect how we
    /// read source paths. A custom target can attach an otherwise ordinary
    /// module to a different root. Do not try to choose the active target.
    /// Return the estimated retained bytes for the side's index budget.
    pub fn rust_package<'a>(
        &mut self,
        manifest: &str,
        edition: Option<&str>,
        library: Option<&'a str>,
        library_name: Option<&str>,
        custom_targets: impl Iterator<Item = &'a str>,
        dependencies: impl Iterator<Item = (&'a str, &'a str, bool)>,
    ) -> usize {
        let dir = directory(manifest);
        let root = child(dir, "src");
        let mut bytes = 0;
        if let Some(name) = library_name.filter(|name| name.len() <= 512) {
            let source = child(&root, "lib.rs");
            bytes += source.len() + name.len() + size_of::<(String, String)>();
            self.rust_libraries.insert(source, name.replace('-', "_"));
        }
        if let Some("2018" | "2021" | "2024") = edition {
            let paths: HashMap<_, _> = dependencies
                .take(1024)
                .filter(|(name, path, _)| name.len() <= 512 && path.len() <= 512)
                .filter_map(|(name, path, renamed)| {
                    let package = modules::relative(dir, path)?;
                    let source = child(&package, "src/lib.rs");
                    Some((name.replace('-', "_"), RustDependency { source, renamed }))
                })
                .collect();
            bytes += root.len() + size_of::<String>() + size_of_val(&paths);
            bytes += paths.capacity() * size_of::<(String, RustDependency)>();
            bytes += paths
                .iter()
                .map(|(k, v)| k.len() + v.source.len())
                .sum::<usize>();
            self.rust_packages.insert(root.clone(), paths);
        }
        // A custom library displaces src/lib.rs. An extra target in a
        // separate directory (e.g. examples/) leaves that root alone.
        if library.is_some() {
            bytes += root.len() + size_of::<String>();
            self.redirected_rust_roots.insert(root);
        }
        for target in library.into_iter().chain(custom_targets) {
            let Some(path) = modules::relative(dir, target) else {
                self.unknown_rust_path = true;
                break;
            };
            bytes += path.len() + size_of::<String>();
            self.redirect_rust_path(directory(&path));
        }
        bytes
    }

    /// A build script, binary, example, integration test or benchmark may own modules under
    /// a nested src/, even across another Cargo.toml. Only its possible
    /// child directories compete with a conventional library there.
    pub fn rust_auto_target(&mut self, path: &str) -> usize {
        if let Some(&id) = self.paths.get(path) {
            self.files[id].rust_target = true;
        }
        let dir = directory(path);
        let Some(file) = self.rust_file(path).filter(|f| !f.symbols.rust_file_macro) else {
            // At the repository root there is no directory prefix to match.
            if dir.is_empty() {
                self.unknown_rust_path = true;
                return 0;
            }
            self.redirected_rust_roots.insert(dir.to_owned());
            return dir.len() + size_of::<String>();
        };
        let symbols = Arc::clone(&file.symbols);
        let mut bytes = 0;
        for name in &symbols.rust_root_modules {
            let root = child(dir, name);
            bytes += root.len() + size_of::<String>();
            self.redirected_rust_roots.insert(root);
        }
        bytes
    }

    /// A skipped source can name an arbitrary path, or select a module
    /// through a conventional file or directory link.
    pub fn rust_source_gap(&mut self, bytes: Option<&[u8]>) {
        let Some(bytes) = bytes else {
            self.unknown_rust_path = true;
            return;
        };
        for word in bytes.split(|c| !c.is_ascii_alphanumeric() && *c != b'_') {
            match word {
                b"path" | b"include" => {
                    self.unknown_rust_path = true;
                    return;
                }
                b"mod" => self.hidden_rust_module = true,
                _ => {}
            }
        }
    }

    /// A declaration hidden in skipped input or macro tokens can consume
    /// a saved module link even when no parsed item names it.
    pub fn has_hidden_rust_module(&self) -> bool {
        self.hidden_rust_module
    }

    // Keep the source spelling and spans in the ordinary name index. For
    // method proofs, neither spelling is reliable if Rust folds one onto
    // another (including onto ASCII, as with the Kelvin sign).
    pub(in crate::navigation) fn record_rust_spelling(&mut self, name: &str) {
        let name = name.strip_prefix("r#").unwrap_or(name);
        if !is_nfc(name) {
            self.noncanonical_rust_names.insert(name.to_owned());
            self.noncanonical_rust_names.insert(name.nfc().collect());
        }
    }

    // A #[path] makes both trees uncertain. The declaring crate may
    // include unseen impls, and a shared file's crate or super can now
    // denote two different modules. Resolve per path, never per blob.
    pub(in crate::navigation) fn record_rust_redirect(&mut self, path: &str, target: &RustPath) {
        self.redirected_rust_roots
            .insert(source_root(path).to_owned());
        let Some(literal) = &target.literal else {
            self.unknown_rust_path = true;
            return;
        };
        let mut record = |dir: &str| {
            let Some(resolved) = modules::relative(dir, literal) else {
                self.unknown_rust_path = true;
                return;
            };
            // An inline module names its child directory. A redirected
            // file can declare children beside itself, just like mod.rs.
            self.redirect_rust_path(if target.directory {
                &resolved
            } else {
                directory(&resolved)
            });
        };
        // Inside an inline module, foo.rs normally owns foo/. As a crate
        // root (including build.rs) or a redirected helper, the same file
        // owns its containing directory. Either context may apply.
        record(directory(path));
        if target.inline
            && !path.ends_with("/mod.rs")
            && path != "mod.rs"
            && let Some(stem) = path.strip_suffix(".rs")
        {
            record(stem);
        }
    }

    /// A redirected directory or the parent of a linked file can belong
    /// to more than one crate. Keep lists throughout the affected tree.
    pub fn redirect_rust_path(&mut self, target: &str) {
        // A redirected directory can itself contain one or more src trees.
        if target.is_empty() {
            self.unknown_rust_path = true;
            return;
        }
        let path = child(target, "");
        let root = source_root(&path);
        self.redirected_rust_roots.insert(if root.is_empty() {
            target.to_owned()
        } else {
            root.to_owned()
        });
    }

    /// Supply all skipped sources after a full pass with no omitted paths.
    /// Files identified only by their first line could also have been Rust.
    pub fn finish_rust_sources(&mut self, skipped: &[&str]) {
        let mut missing = HashSet::new();
        for path in skipped {
            if matches!(*path, "lib.rs" | "main.rs") {
                // A missing repository root could own any nested tree.
                return;
            }
            if Grammar::detect(path, "").is_none_or(|g| g == Grammar::Rust) {
                missing.insert(source_root(path).to_owned());
                if missing.len() > LIMIT {
                    return;
                }
            }
        }
        self.missing_rust_roots = Some(missing);
    }

    // A repository crate is itself conventional, so its modules only
    // compete with a different root below one of its child directories.
    fn rust_overlap(&self, root: &str) -> bool {
        let child = root.split('/').next().unwrap_or_default();
        affected(&self.redirected_rust_roots, root)
            || !child.is_empty()
                && ["lib.rs", "main.rs"].iter().any(|path| {
                    self.rust_file(path).is_some_and(|f| {
                        f.symbols.rust_file_macro || f.symbols.rust_root_modules.contains(child)
                    })
                })
    }

    fn rust_file(&self, path: &str) -> Option<&File> {
        self.files
            .get(*self.paths.get(path)?)
            .filter(|f| f.symbols.grammar == Grammar::Rust)
    }

    fn module_file(&self, base: &str, root: &str) -> Option<&File> {
        let paths = if base == root {
            [child(root, "lib.rs"), child(root, "main.rs")]
        } else {
            [format!("{base}.rs"), child(base, "mod.rs")]
        };
        unique(paths.iter().filter_map(|path| self.rust_file(path)))
    }

    // Walk incoming edges as well as paths written in the source. Neither a
    // matching directory nor the presence of an impl makes a file a module.
    fn rust_connected(&self, file: &File, root: &str) -> bool {
        let Some(mut parent) = self.module_file(root, root) else {
            return false;
        };
        if std::ptr::eq(parent, file) {
            return true;
        }
        let Some(relative) = file.path.strip_prefix(root) else {
            return false;
        };
        let relative = relative.trim_start_matches('/');
        let Some(path) = relative
            .strip_suffix("/mod.rs")
            .or_else(|| relative.strip_suffix(".rs"))
        else {
            return false;
        };
        let mut base = root.to_owned();
        let mut inline = None;
        for name in path.split('/') {
            let Some(module) = parent.rust_child(name, inline) else {
                return false;
            };
            base = child(&base, name);
            match module.rust {
                RustDecl::InlineModule => inline = Some(module),
                RustDecl::Module => {
                    let Some(next) = self.module_file(&base, root) else {
                        return false;
                    };
                    parent = next;
                    inline = None;
                }
                _ => return false,
            }
        }
        inline.is_none() && std::ptr::eq(parent, file)
    }

    // Resolve relative to this *path*, never just the blob. A shared parse may
    // appear in a different crate, directory or comparison side.
    fn rust_module<'a>(&'a self, from: &'a File, module: &str, imported: bool) -> Option<&'a File> {
        let root = source_root(&from.path);
        // Each src/bin entry can be a different crate.
        if from.path.strip_prefix(root)?.starts_with("/bin/") {
            return None;
        }
        let file_name = from.path.rsplit('/').next()?;
        let mut parts = module.split("::").peekable();
        let mut base = from.rust_module_path(root)?;
        let mut parent = from;
        match *parts.peek()? {
            "crate" => {
                parts.next();
                if root.is_empty() && from.path.contains('/') {
                    return None;
                }
                if base != root || !matches!(file_name, "lib.rs" | "main.rs") {
                    parent = self.module_file(root, root)?;
                }
                base = root;
            }
            "self" => {
                parts.next();
            }
            "super" => {
                while parts.next_if_eq(&"super").is_some() {
                    if base == root || base.is_empty() {
                        return None;
                    }
                    base = directory(base);
                }
                parent = self.module_file(base, root)?;
                if !self.rust_connected(parent, root) {
                    return None;
                }
            }
            // In Rust 2015 a bare use starts at the crate root. Without a
            // known newer edition a child cannot establish a relative use.
            _ if imported && base != root && !self.rust_packages.contains_key(root) => {
                return None;
            }
            _ => {} // A local path must begin with a declared mod below.
        }
        let mut path = base.to_owned();
        for part in parts {
            if part.is_empty()
                || !part.chars().all(|c| c == '_' || c.is_alphanumeric())
                || parent.rust_child(part, None)?.rust != RustDecl::Module
            {
                return None;
            }
            path = child(&path, part);
            parent = self.module_file(&path, root)?;
        }
        Some(parent)
    }

    // A macro_use import at the crate root also supplies unqualified
    // names in child modules. The rule can be renamed or entirely absent.
    fn rust_macro_imports(&self, f: &File) -> bool {
        f.symbols.rust_macro_use
            || ["lib.rs", "main.rs"].iter().any(|name| {
                self.rust_file(&child(source_root(&f.path), name))
                    .is_some_and(|root| root.symbols.rust_macro_use)
            })
    }

    // Keep only imports that could introduce a trait. Even a known
    // module can re-export a trait from outside the snapshot.
    fn rust_trait_import<'a>(&'a self, f: &File, import: &'a Import) -> Option<TraitImport<'a>> {
        // Block items are visible throughout their scope, including before
        // their declaration. Only a bare first segment can be redirected.
        let first = import.module.split("::").next()?;
        let source = if import.local
            && (self.noncanonical_rust_names.contains(first) || f.rust_shadowed(first, import.byte))
        {
            None
        } else if let Some(module) = self.rust_module(f, &import.module, true) {
            if module.rust_child(&import.name, None).is_some_and(|d| {
                matches!(
                    d.rust,
                    RustDecl::Nominal | RustDecl::Module | RustDecl::InlineModule
                )
            }) {
                return None;
            }
            None
        } else {
            self.rust_dependency(f, import)
        };
        Some(TraitImport { import, source })
    }

    fn rust_dependency(&self, f: &File, i: &Import) -> Option<&str> {
        let dependency = self
            .rust_packages
            .get(source_root(&f.path))?
            .get(&i.module)?;
        let source = &dependency.source;
        // Without an explicit rename Cargo exposes the library target
        // name, which can differ from the package key in [dependencies].
        let name = self.rust_libraries.get(source)?;
        if !dependency.renamed && *name != i.module
            || matches!(i.module.as_str(), "crate" | "self" | "super")
            || f.rust_types_named(&i.module, Some(i.byte))
                .any(|d| d.scope.contains(&i.byte))
            || self.rust_overlap(source_root(source))
        {
            return None;
        }
        Some(source)
    }

    fn rust_type<'a>(&'a self, from: &'a File, binding: &'a Definition) -> Option<Hit<'a>> {
        // Untagged hints feed the list ranking only.
        if matches!(binding.rust, RustDecl::Other | RustDecl::TraitMethod(_)) {
            return None;
        }
        let path = from
            .symbols
            .rust_declared
            .get(&binding.pos)
            .or(binding.hint.as_ref())?
            .as_ref();
        if binding.rust.receiver().is_some()
            && path
                .split("::")
                .any(|n| self.noncanonical_rust_names.contains(n))
        {
            return None;
        }
        let (module, name) = path
            .rsplit_once("::")
            .map_or((None, path), |(m, n)| (Some(m), n));
        // model::A may refer to an inner module or a type parameter's
        // associated type. Check the binding site, not the later call.
        let pos = from.symbols.names[binding.pos as usize].byte;
        let first = path.split("::").next()?;
        if from.rust_shadowed(first, pos)
            || binding.rust.imported()
                && from
                    .rust_types_named(name, Some(pos))
                    .any(|d| d.scope.contains(&pos))
        {
            return None;
        }
        let file = if let Some(m) = module {
            self.rust_module(from, m, binding.rust.imported())?
        } else {
            from
        };
        Some((file, file.rust_nominal(name)?))
    }

    fn rust_receiver<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        receiver: &'a str,
        function: u32,
        cache: &mut MethodCache<'a>,
    ) -> Option<Receiver<'a>> {
        let (local, field) = receiver
            .split_once('.')
            .map_or((receiver, None), |(a, b)| (a.trim(), Some(b.trim())));
        if self.noncanonical_rust_names.contains(local)
            || field.is_some_and(|name| self.noncanonical_rust_names.contains(name))
        {
            return None;
        }
        let binding = f.rust_binding(local, n, function)?;
        let (owner, ty) = match cache.binding {
            Some((pos, hit)) if pos == binding.pos => hit,
            _ => {
                let hit = self.rust_type(f, binding)?;
                cache.binding = Some((binding.pos, hit));
                hit
            }
        };
        let Some(field) = field else {
            return Some(((owner, ty), binding.rust.receiver()?));
        };
        *cache
            .fields
            .entry((&owner.path, ty.pos, field))
            .or_insert_with(|| {
                let property = owner.rust_field(ty, field)?;
                // Rust can dereference past an inaccessible field to a
                // different field of the same name.
                if !owner.rust_visible(property.visibility, f, source_root(&f.path)) {
                    return None;
                }
                Some((self.rust_type(owner, property)?, property.rust.receiver()?))
            })
    }

    pub(super) fn declared_rust_method<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        methods: Option<&mut MethodCache<'a>>,
    ) -> Option<Answer<'a>> {
        let receiver = n.receiver.as_deref()?;
        let calls = &f.symbols.rust_calls;
        let call = &calls[calls.binary_search_by_key(&n.byte, |c| c.byte).ok()?];
        let root = source_root(&f.path);
        if f.symbols.uncertain_bindings
            || self.unknown_rust_path
            || self.rust_overlap(root)
            || self.incomplete
                && self
                    .missing_rust_roots
                    .as_ref()
                    .is_none_or(|set| affected(set, root))
        {
            return None;
        }
        let mut uncached = MethodCache::default();
        let cache = methods.unwrap_or(&mut uncached);
        let ((owner, ty), actual) = self.rust_receiver(f, n, receiver, call.function, cache)?;
        // A file-link iterator has a single caller and root. Distinct
        // method spellings share the same incoming module edges.
        let standalone = *cache
            .standalone
            .get_or_insert_with(|| self.module_file(root, root).is_none());
        if standalone && !std::ptr::eq(f, owner) {
            return None;
        }
        let find = || self.rust_candidates(f, root, &n.name, standalone, &mut cache.connected);
        let candidates = cache.names.entry(&n.name).or_insert_with(find).as_mut()?;
        let (file, method) = candidates
            .owners
            .get(&(owner.path.as_str(), ty.pos))
            .copied()??;
        // A binary and the library can both include this module. Even a
        // locally declared type can have an impl only in the library.
        if !std::ptr::eq(file, f)
            && (f.rust_target || affected(&self.redirected_rust_roots, f.rust_module_path(root)?))
        {
            return None;
        }
        let (expected, arity) = method.rust.method()?;
        // A generated constant, static or import can hide even a parameter
        // before the invocation. The self keyword cannot be rebound.
        if call.statement_macro
            && cache.macros.opaque(self, f, n.byte)
            && !(actual == expected && receiver.starts_with("self."))
        {
            return None;
        }
        if arity != call.arguments
            || !file.rust_visible(method.visibility, f, root)
            || !candidates.first(
                self,
                f,
                n,
                call,
                (actual, expected),
                &mut cache.possible_traits,
            )
        {
            return None;
        }
        Some(Answer::Jump {
            target: file.location(method),
            badge: if std::ptr::eq(file, f) {
                Badge::Scoped
            } else {
                Badge::Resolved
            },
        })
    }

    fn rust_candidates<'a>(
        &'a self,
        f: &'a File,
        root: &str,
        name: &'a str,
        standalone: bool,
        connected: &mut HashMap<&'a str, bool>,
    ) -> Option<Candidates<'a>> {
        // Without a unique crate root, require all three declarations in
        // the same file. Two crate roots can include the same source.
        let mut attached = |file: &'a File| {
            *connected
                .entry(&file.path)
                .or_insert_with(|| self.rust_connected(file, root))
        };
        if self.noncanonical_rust_names.contains(name)
            || name.starts_with("r#")
            || !standalone && !attached(f)
            || self
                .candidates(f, &format!("r#{name}"))
                .enumerate()
                .any(|(i, (file, d))| {
                    i >= LIMIT
                        || d.kind == Kind::Method
                            && (root.is_empty() || source_root(&file.path) == root)
                })
        {
            return None;
        }
        let mut candidates = Candidates {
            owners: HashMap::new(),
            foreign: vec![],
            imports: Default::default(),
        };
        for (i, (file, d)) in self.candidates(f, name).enumerate() {
            if i >= LIMIT {
                return None;
            }
            if d.kind != Kind::Method {
                continue;
            }
            if source_root(&file.path) != root {
                if root.is_empty() {
                    return None;
                }
                if d.rust.method().is_none() {
                    candidates.foreign.push((file, d));
                }
                continue;
            }
            // Discard a competitor only when it belongs to a *different*
            // concrete declaration. Trait defaults, blanket impls and
            // unresolved re-exports have no such proof.
            if file.symbols.uncertain_bindings {
                return None;
            }
            let (owner, ty) = self.rust_type(file, d)?;
            candidates
                .owners
                .entry((&owner.path, ty.pos))
                .and_modify(|hit| *hit = None)
                .or_insert_with(|| (std::ptr::eq(file, f) || attached(file)).then_some((file, d)));
        }
        Some(candidates)
    }
}
