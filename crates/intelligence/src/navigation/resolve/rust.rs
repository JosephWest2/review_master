//! A Rust method link needs a chain of concrete declarations. Never pick the
//! first spelling match, even if the snapshot only has one.
use super::*;

// Entries live for just one file-link iterator. Resolve each lexical binding
// first, then share both hits and misses by concrete declaration, name and arity.
pub(super) type MethodCache<'a> = HashMap<(&'a str, u32, &'a str, u8), Option<Hit<'a>>>;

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
        best.filter(|d| d.rust.typed())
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
    // A #[path] can pull in an impl from anywhere, including a skipped file
    // outside src. File ancestry cannot establish uniqueness in that tree.
    pub(in crate::navigation) fn record_rust_redirect(&mut self, path: &str) {
        self.redirected_rust_roots
            .insert(source_root(path).to_owned());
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
        if binding.rust == RustDecl::Other {
            return None;
        }
        let path = binding.hint.as_deref()?;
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
    ) -> Option<Hit<'a>> {
        let (local, field) = receiver
            .split_once('.')
            .map_or((receiver, None), |(a, b)| (a.trim(), Some(b.trim())));
        let binding = f.rust_binding(local, n, function)?;
        let (mut owner, mut ty) = self.rust_type(f, binding)?;
        if let Some(field) = field {
            let at = owner.symbols.names[ty.pos as usize].byte;
            let property = unique(
                owner
                    .rust_named(field)
                    .filter(|d| d.kind == Kind::Field && d.scope.contains(&at)),
            )?;
            if !property.rust.typed() {
                return None;
            }
            (owner, ty) = self.rust_type(owner, property)?;
        }
        Some((owner, ty))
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
            || affected(&self.redirected_rust_roots, root)
            || self.incomplete
                && self
                    .missing_rust_roots
                    .as_ref()
                    .is_none_or(|set| affected(set, root))
        {
            return None;
        }
        let (owner, ty) = self.rust_receiver(f, n, receiver, call.function)?;
        let find = || self.rust_candidate(f, root, (owner, ty), &n.name, call.arguments);
        let (file, method) = if let Some(cache) = methods {
            let key = (owner.path.as_str(), ty.pos, n.name.as_ref(), call.arguments);
            *cache.entry(key).or_insert_with(find)
        } else {
            find()
        }?;
        Some(Answer::Jump {
            target: file.location(method),
            badge: if std::ptr::eq(file, f) {
                Badge::Scoped
            } else {
                Badge::Resolved
            },
        })
    }

    fn rust_candidate<'a>(
        &'a self,
        f: &'a File,
        root: &str,
        (owner, ty): Hit<'a>,
        name: &'a str,
        arguments: u8,
    ) -> Option<Hit<'a>> {
        // Without a unique crate root, require all three declarations in
        // the same file. Two crate roots can include the same source.
        let standalone = || std::ptr::eq(f, owner) && self.module_file(root, root).is_none();
        if name.starts_with("r#")
            || !self.rust_connected(f, root) && !standalone()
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
        let mut hit = None;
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
                continue;
            }
            // Discard a competitor only when it belongs to a *different*
            // concrete declaration. Trait defaults, blanket impls and
            // unresolved re-exports have no such proof.
            if file.symbols.uncertain_bindings {
                return None;
            }
            let (declared, other) = self.rust_type(file, d)?;
            if !std::ptr::eq(declared, owner) || other.pos != ty.pos {
                continue;
            }
            if !matches!(d.rust, RustDecl::Method(n) | RustDecl::ImportedMethod(n) if n == arguments)
                || hit.is_some()
                || !std::ptr::eq(file, f) && !self.rust_connected(file, root)
            {
                return None;
            }
            hit = Some((file, d));
        }
        hit
    }
}
