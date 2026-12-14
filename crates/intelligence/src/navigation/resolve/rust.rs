//! A Rust method link needs a chain of concrete declarations. Never pick the
//! first spelling match, even if the snapshot only has one.
use super::*;
use unicode_normalization::{UnicodeNormalization, is_nfc};

// Classify each spelling once per file-link iterator. A declaration is
// identified by its path and position, even for a shared parse. Multiple
// methods for that owner make the entry ambiguous for every caller.
pub(in crate::navigation) struct Candidates<'a> {
    owners: HashMap<(&'a str, u32), Option<Hit<'a>>>,
    foreign: Vec<Hit<'a>>,
    standalone: bool,
}
pub(super) type MethodCache<'a> = HashMap<&'a str, Option<Candidates<'a>>>;

impl Candidates<'_> {
    // An inherent method wins at the *same* receiver type. With a value
    // Rust tries T, &T and &mut T in order. With a reference there can
    // also be candidates before dereferencing it.
    fn first(
        &self,
        index: &Index,
        f: &File,
        n: &Occurrence,
        call: &RustCall,
        actual: RustReceiver,
        expected: RustReceiver,
    ) -> bool {
        use RustReceiver::*;
        // A generated constant, static or import can hide even a parameter
        // before the invocation. The self keyword cannot be rebound.
        if call.statement_macro
            && f.symbols.rust_block_macros.iter().any(|m| {
                m.scope.contains(&n.byte)
                    && m.name
                        .as_ref()
                        .is_none_or(|name| index.rust_item_macros.contains(name))
            })
        {
            return actual == expected
                && n.receiver
                    .as_deref()
                    .is_some_and(|r| r.starts_with("self."));
        }
        if actual == expected {
            return true;
        }
        if f.symbols.rust_file_macro
            || call.opaque_import
            || call.statement_macro && expected != Shared
            || prelude_method(&n.name, actual, expected)
        {
            return false;
        }
        let borrowed = (actual, expected) == (Value, Shared);
        let later =
            |d: &Definition| borrowed && matches!(d.rust, RustDecl::TraitMethod(Shared | Mutable));
        f.symbols
            .imports
            .iter()
            .filter(|i| i.visible_at(n))
            .all(|i| {
                // A local declaration was checked in the candidate walk.
                // A re-export can still put an unseen trait in scope.
                if let Some(module) = index.rust_module(f, &i.module) {
                    return module.rust_child(&i.name, None).is_some();
                }
                if matches!(
                    i.module.split("::").next(),
                    Some("crate" | "self" | "super")
                ) {
                    return self.foreign.iter().all(|(_, d)| later(d));
                }
                // A dependency might be absent, skipped or re-exported. Only
                // a directly visible trait whose receiver cannot come first
                // rules out that competition.
                let Some((other, d)) = unique(
                    self.foreign
                        .iter()
                        .copied()
                        .filter(|(_, d)| d.owner.as_deref() == Some(&i.name)),
                ) else {
                    return false;
                };
                later(d)
                    && !other.symbols.uncertain_bindings
                    && other
                        .path
                        .strip_suffix("/src/lib.rs")
                        .and_then(|dir| dir.rsplit('/').next())
                        == Some(&i.module)
            })
    }
}

// The standard prelude is in scope even in a file with no use declarations.
// Consuming methods precede both borrows. A shared method such as Clone::clone
// cannot steal a call to an inherent clone(&self) on an owned value.
fn prelude_method(name: &str, actual: RustReceiver, expected: RustReceiver) -> bool {
    use RustReceiver::*;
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
        || (actual, expected) != (Value, Shared)
            && BORROWED.split_ascii_whitespace().any(|s| name == s)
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
    // The ordinary index preserves spelling. A raw identifier binds the same
    // name, so it can hide a declaration even though it supplies no jump.
    fn rust_named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Definition> + use<'a> {
        self.named(name).chain(self.named(&format!("r#{name}")))
    }

    // A let takes effect after its initializer. A later binding without an
    // annotation still hides the earlier one, including in a nested pattern.
    fn rust_binding(&self, name: &str, n: &Occurrence, function: u32) -> Option<&Definition> {
        let mut best = None;
        let mut key = None;
        for d in self
            .rust_named(name)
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
        unique(self.rust_named(name).filter(|d| {
            d.owner.is_none()
                && matches!(d.kind, Kind::Module | Kind::Type)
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
        unique(self.rust_named(name).filter(|d| {
            matches!(d.kind, Kind::Type | Kind::Module) && !d.local && d.owner.is_none()
        }))
        .filter(|d| d.rust == RustDecl::Nominal)
    }
}

impl Index {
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
        let mut dir = directory(path);
        // Within an inline module foo.rs owns foo/, just like foo/mod.rs.
        if target.inline
            && !matches!(
                path.rsplit('/').next(),
                Some("mod.rs" | "lib.rs" | "main.rs")
            )
        {
            dir = path.strip_suffix(".rs").unwrap_or(dir);
        }
        let Some(literal) = &target.literal else {
            self.unknown_rust_path = true;
            return;
        };
        if let Some(target) = modules::relative(dir, literal) {
            // The attribute can name a directory containing further modules.
            self.redirected_rust_roots
                .insert(source_root(&child(&target, "")).to_owned());
        }
    }

    /// Supply all skipped sources after a full pass with no omitted paths.
    /// Files identified only by their first line could also have been Rust.
    pub fn finish_rust_sources(&mut self, skipped: &[&str]) {
        let mut missing = HashSet::new();
        for path in skipped {
            if Grammar::detect(path, "").is_none_or(|g| g == Grammar::Rust) {
                missing.insert(source_root(path).to_owned());
                if missing.len() > LIMIT {
                    return;
                }
            }
        }
        self.missing_rust_roots = Some(missing);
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
    fn rust_module<'a>(&'a self, from: &'a File, module: &str) -> Option<&'a File> {
        let root = source_root(&from.path);
        // Each src/bin entry can be a different crate.
        if from.path.strip_prefix(root)?.starts_with("/bin/") {
            return None;
        }
        let file_name = from.path.rsplit('/').next()?;
        let mut parts = module.split("::").peekable();
        let mut base = match file_name {
            "lib.rs" | "main.rs" if directory(&from.path) == root => root,
            "mod.rs" => directory(&from.path),
            _ => from.path.strip_suffix(".rs")?,
        };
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

    fn rust_type<'a>(&'a self, from: &'a File, binding: &'a Definition) -> Option<Hit<'a>> {
        // Untagged hints feed the list ranking only.
        if matches!(binding.rust, RustDecl::Other | RustDecl::TraitMethod(_)) {
            return None;
        }
        let path = binding.hint.as_deref()?;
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
        let shadowed = |key, imported| {
            from.rust_named(key).any(|d| {
                matches!(d.kind, Kind::Type | Kind::Module)
                    && d.scope.contains(&pos)
                    && (d.local || imported || d.owner.is_some())
            })
        };
        if shadowed(first, false) || binding.rust.imported() && shadowed(name, true) {
            return None;
        }
        let file = if let Some(m) = module {
            self.rust_module(from, m)?
        } else {
            from
        };
        Some((file, file.rust_nominal(name)?))
    }

    fn rust_receiver<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
        receiver: &str,
        function: u32,
    ) -> Option<(Hit<'a>, RustReceiver)> {
        let (local, field) = receiver
            .split_once('.')
            .map_or((receiver, None), |(a, b)| (a.trim(), Some(b.trim())));
        if self.noncanonical_rust_names.contains(local)
            || field.is_some_and(|name| self.noncanonical_rust_names.contains(name))
        {
            return None;
        }
        let binding = f.rust_binding(local, n, function)?;
        let mut mode = binding.rust.receiver()?;
        let (mut owner, mut ty) = self.rust_type(f, binding)?;
        if let Some(field) = field {
            let at = owner.symbols.names[ty.pos as usize].byte;
            let property = unique(
                owner
                    .rust_named(field)
                    .filter(|d| d.kind == Kind::Field && d.scope.contains(&at)),
            )?;
            mode = property.rust.receiver()?;
            (owner, ty) = self.rust_type(owner, property)?;
        }
        Some(((owner, ty), mode))
    }

    pub(super) fn rust_method<'a>(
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
            || affected(&self.redirected_rust_roots, root)
            || self.incomplete
                && self
                    .missing_rust_roots
                    .as_ref()
                    .is_none_or(|set| affected(set, root))
        {
            return None;
        }
        let ((owner, ty), actual) = self.rust_receiver(f, n, receiver, call.function)?;
        let find = || self.rust_candidates(f, root, &n.name);
        let uncached;
        let candidates = if let Some(cache) = methods {
            cache.entry(&n.name).or_insert_with(find).as_ref()?
        } else {
            uncached = find()?;
            &uncached
        };
        if candidates.standalone && !std::ptr::eq(f, owner) {
            return None;
        }
        let (file, method) = candidates
            .owners
            .get(&(owner.path.as_str(), ty.pos))
            .copied()??;
        let (expected, arity) = method.rust.method()?;
        if arity != call.arguments || !candidates.first(self, f, n, call, actual, expected) {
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
    ) -> Option<Candidates<'a>> {
        // Without a unique crate root, require all three declarations in
        // the same file. Two crate roots can include the same source.
        let standalone = self.module_file(root, root).is_none();
        if self.noncanonical_rust_names.contains(name)
            || name.starts_with("r#")
            || !standalone && !self.rust_connected(f, root)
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
            standalone,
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
                .or_insert_with(|| {
                    (std::ptr::eq(file, f) || self.rust_connected(file, root)).then_some((file, d))
                });
        }
        Some(candidates)
    }
}
