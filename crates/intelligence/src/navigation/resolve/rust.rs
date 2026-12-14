//! A Rust method link needs a chain of concrete declarations. Never pick the
//! first spelling match, even if the snapshot only has one.
use super::*;

fn source_root(path: &str) -> &str {
    if let Some((prefix, _)) = path.rsplit_once("/src/") {
        &path[..prefix.len() + 4]
    } else if path.starts_with("src/") {
        "src"
    } else {
        ""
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

    // A path attribute, inline module or re-export can point away from the
    // conventional file. If the parent is present, check its mod declaration.
    fn rust_child_module(&self, name: &str) -> bool {
        unique(self.rust_named(name).filter(|d| {
            !d.local && d.owner.is_none() && matches!(d.kind, Kind::Module | Kind::Type)
        }))
        .is_some_and(|d| d.rust == RustDecl::Module)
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
    // A method through a renamed import or a type alias can compete with
    // a direct impl. An alias can itself stand for another alias, including
    // one declared in a different file. Never use it to justify a jump.
    fn rust_owner_alias(&self, file: &File, method: &Definition, name: &Name) -> bool {
        let Some(owner) = method.owner.as_deref() else {
            return true;
        };
        let spelling = if method.rust == RustDecl::RenamedMethod {
            let Some(original) = method.hint.as_deref() else {
                return true;
            };
            original
        } else {
            owner.strip_prefix("r#").unwrap_or(owner)
        };
        spelling == name.as_ref()
            || file.rust_named(spelling).any(|a| a.rust == RustDecl::Alias)
            || self
                .candidates(file, spelling)
                .enumerate()
                .any(|(i, (other, d))| {
                    i >= LIMIT
                        || d.rust == RustDecl::Alias
                            && source_root(&other.path) == source_root(&file.path)
                })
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
            "lib.rs" | "main.rs" | "mod.rs" => directory(&from.path),
            _ => from.path.strip_suffix(".rs")?,
        };
        let mut parent = Some(from);
        match *parts.peek()? {
            "crate" => {
                parts.next();
                if root.is_empty() && from.path.contains('/') {
                    return None;
                }
                if base != root || !matches!(file_name, "lib.rs" | "main.rs") {
                    parent = self.module_file(root, root);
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
                parent = self.module_file(base, root);
            }
            _ => {} // A local path must begin with a declared mod below.
        }
        if parent.is_none() && (base != root || self.rust_file(&child(root, "lib.rs")).is_some()) {
            return None; // Ambiguous parents, including both a library and a binary root.
        }
        let mut path = base.to_owned();
        for part in parts {
            if part.is_empty()
                || !part.chars().all(|c| c == '_' || c.is_alphanumeric())
                || parent.is_some_and(|file| !file.rust_child_module(part))
            {
                return None;
            }
            path = child(&path, part);
            parent = Some(self.module_file(&path, root)?);
        }
        parent
    }

    fn rust_type<'a>(&'a self, from: &'a File, binding: &'a Definition) -> Option<Hit<'a>> {
        // Untagged hints feed the list ranking only.
        if matches!(
            binding.rust,
            RustDecl::Other | RustDecl::RenamedMethod | RustDecl::Alias
        ) {
            return None;
        }
        let path = binding.hint.as_deref()?;
        let (module, name) = path
            .rsplit_once("::")
            .map_or((None, path), |(m, n)| (Some(m), n));
        if module.is_none() || binding.rust.imported() {
            let pos = from.symbols.names[binding.pos as usize].byte;
            if from.rust_named(name).any(|d| {
                matches!(d.kind, Kind::Type | Kind::Module)
                    && d.scope.contains(&pos)
                    && (d.local || module.is_some() || d.owner.is_some())
            }) {
                return None;
            }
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

    pub(super) fn rust_method<'a>(&'a self, f: &'a File, n: &'a Occurrence) -> Option<Answer<'a>> {
        let receiver = n.receiver.as_deref()?;
        let calls = &f.symbols.rust_calls;
        let call = &calls[calls.binary_search_by_key(&n.byte, |c| c.byte).ok()?];
        let root = source_root(&f.path);
        if f.symbols.uncertain_bindings
            || self.incomplete
                && self
                    .missing_rust_roots
                    .as_ref()
                    .is_none_or(|set| set.contains(root))
        {
            return None;
        }
        let (owner, ty) = self.rust_receiver(f, n, receiver, call.function)?;
        let name = &owner.symbols.names[ty.pos as usize].name;
        if n.name.starts_with("r#")
            || self
                .candidates(f, &format!("r#{}", n.name))
                .enumerate()
                .any(|(i, (file, d))| {
                    i >= LIMIT
                        || d.kind == Kind::Method
                            && source_root(&file.path) == root
                            && (d.owner.as_ref() == Some(name)
                                || self.rust_owner_alias(file, d, name))
                })
        {
            return None;
        }
        let mut hit = None;
        for (i, (file, d)) in self.candidates(f, &n.name).enumerate() {
            if i >= LIMIT {
                return None;
            }
            if d.kind != Kind::Method || source_root(&file.path) != root {
                continue;
            }
            if d.owner.as_ref() != Some(name) {
                if self.rust_owner_alias(file, d, name) {
                    return None;
                }
                continue;
            }
            // Compare the full identity first. The same short owner name may
            // occur in many modules, and an impl can live outside its owner's
            // file. An unresolved competing impl is not evidence of uniqueness.
            let (declared, _) = self.rust_type(file, d)?;
            if !std::ptr::eq(declared, owner) {
                continue;
            }
            if !matches!(d.rust, RustDecl::Method(n) | RustDecl::ImportedMethod(n) if n == call.arguments)
                || file.symbols.uncertain_bindings
                || hit.is_some()
            {
                return None;
            }
            hit = Some((file, d));
        }
        let (file, method) = hit?;
        Some(Answer::Jump {
            target: file.location(method),
            badge: if std::ptr::eq(file, f) {
                Badge::Scoped
            } else {
                Badge::Resolved
            },
        })
    }
}
