//! Resolve imports only against files in this index. Paths never reach the filesystem.
use super::*;
impl Index {
    fn go_path<'a>(&self, module: &'a str) -> Option<&'a str> {
        if let Some(root) = &self.go_module {
            if module == root {
                return Some("");
            }
            return module.strip_prefix(root)?.strip_prefix('/');
        }
        self.go_directories.contains(module).then_some(module)
    }

    pub(super) fn imported<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: Option<&str>,
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        let imports =
            f.symbols
                .imports
                .iter()
                .map(|i| (f, i))
                .chain(self.globals.iter().filter_map(|&(id, j)| {
                    let other = &self.files[id];
                    (other.path != f.path && g == Grammar::CSharp)
                        .then(|| (other, &other.symbols.imports[j]))
                }));
        let imports = imports.filter(|(_, i)| {
            (i.global || i.visible_at(n))
                && (i.alias == "*" || i.alias == receiver.unwrap_or(&n.name))
        });
        self.resolve_imports(f, n, receiver, imports, Vec::new())
    }

    pub(super) fn resolve_imports<'a>(
        &'a self,
        f: &'a File,
        n: &'a Occurrence,
        receiver: Option<&str>,
        imports: impl Iterator<Item = (&'a File, &'a Import)>,
        mut hits: Vec<Hit<'a>>,
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        let name = &*n.name;
        let mut outside = None;
        // A competing local binding remains ambiguous even if the import
        // names a module for which there is no declaration to list.
        let mut unresolved = !hits.is_empty();
        for (origin, i) in imports {
            unresolved |= i.conditional_at(n);
            let wild = i.alias == "*";
            // A C# alias is a simple name. A generic use can still
            // match a type from a namespace import of the same spelling.
            if g == Grammar::CSharp && !wild && f.symbols.csharp.arity(n.byte) != 0 {
                continue;
            }
            if receiver.is_some() && (wild || (!i.name.is_empty() && i.name != "*")) {
                continue;
            }
            if g == Grammar::Go && self.go_path(&i.module).is_none() && !self.incomplete {
                outside = Some(Answer::Outside {
                    path: Some(&origin.path),
                    line: Some(i.line),
                    statement: &i.statement,
                });
                continue;
            }
            let wanted = if matches!(&*i.name, "*" | "static" | "default" | "") {
                name
            } else {
                &i.name
            };
            if wild && g == Grammar::Rust {
                continue;
            }
            // A module binding names the module itself, never a declaration
            // that happens to share the local alias.
            if receiver.is_none() && i.name == "*" && !wild {
                continue;
            }
            if matches!(g, Grammar::C | Grammar::Cpp) {
                if let Some(path) = relative(directory(&f.path), &i.module)
                    && let Some(&id) = self.paths.get(&path)
                    && compatible(f, &self.files[id])
                {
                    let other = &self.files[id];
                    for d in other
                        .named(wanted)
                        .filter(|d| !d.local && d.owner.is_none() && accepts(n.role, d.kind))
                    {
                        if hits.len() > LIMIT {
                            return Some(answer(hits, Badge::BestMatches));
                        }
                        hits.push((other, d));
                    }
                }
                continue;
            }
            let type_arity = if g == Grammar::CSharp && wild {
                f.symbols.csharp.arity(n.byte)
            } else {
                i.csharp_arity
            };
            let mut found = false;
            for (other, d) in self.candidates(f, wanted) {
                if !accepts(n.role, d.kind) {
                    continue;
                }
                if g == Grammar::CSharp && !other.cs_accepts(d, type_arity) {
                    continue;
                }
                if g == Grammar::Go {
                    if d.owner.is_some() || self.go_path(&i.module) != Some(directory(&other.path))
                    {
                        continue;
                    }
                } else if !module_matches(f, other, d, i) {
                    continue;
                }
                found = true;
                if !hits
                    .iter()
                    .any(|&(file, def)| std::ptr::eq(file, other) && std::ptr::eq(def, d))
                {
                    hits.push((other, d));
                }
                if hits.len() > LIMIT {
                    return Some(answer(hits, Badge::BestMatches));
                }
            }
            if !found && !wild {
                unresolved = true;
                let external = match family(g) {
                    Grammar::Typescript => {
                        !i.module.starts_with(['.', '/', '~', '#'])
                            && !i.module.starts_with("@/")
                            && !i.module.is_empty()
                    }
                    Grammar::Python => !i.module.starts_with('.'),
                    Grammar::Rust => {
                        matches!(i.module.split("::").next(), Some("std" | "core" | "alloc"))
                    }
                    Grammar::Java | Grammar::Php | Grammar::CSharp => true,
                    _ => false,
                };
                if external
                    && !self.incomplete
                    && (!self
                        .definitions
                        .get(&family(g))
                        .is_some_and(|map| map.contains_key(wanted))
                        || family(g) == Grammar::Typescript && i.name.is_empty()
                        || i.module.starts_with("node:")
                        || i.name != i.alias && !wild)
                {
                    outside = Some(Answer::Outside {
                        path: Some(&origin.path),
                        line: Some(i.line),
                        statement: &i.statement,
                    });
                }
            }
        }
        if hits.is_empty() {
            outside
        } else {
            Some(answer(
                hits,
                if unresolved || self.incomplete {
                    Badge::BestMatches
                } else {
                    Badge::Resolved
                },
            ))
        }
    }
}

fn relative(dir: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts = dir.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

fn module_matches(f: &File, other: &File, d: &Definition, i: &Import) -> bool {
    use Grammar::*;
    let m = &*i.module;
    let path = &*other.path;
    let dir = directory(&f.path);
    let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    if d.owner.is_some() && i.name != "static" {
        return false;
    }
    match family(f.symbols.grammar) {
        C | Php if i.alias == "*" => relative(dir, m).as_deref() == Some(path),
        Java | CSharp | Php => {
            let namespace = if f.symbols.grammar == CSharp {
                &other.cs_scope(d).namespace
            } else {
                &other.symbols.package
            };
            if i.name == "static" {
                m.rsplit_once('.')
                    .is_some_and(|(ns, t)| namespace == ns && d.owner.as_deref() == Some(t))
            } else {
                namespace == m
            }
        }

        Typescript if m.starts_with('.') && d.exported && i.name != "default" => {
            let Some(target) = relative(dir, m) else {
                return false;
            };
            path == target
                || stem == target
                || stem.strip_suffix("/index") == Some(&target)
                || target.strip_suffix(".js") == Some(stem)
        }
        Python => {
            let dots = m.len() - m.trim_start_matches('.').len();
            let module = m[dots..].replace('.', "/");
            let stem = stem.strip_suffix("/__init__").unwrap_or(stem);
            if dots > 0 {
                relative(dir, &format!("{}{module}", "../".repeat(dots - 1))).as_deref()
                    == Some(stem)
            } else {
                stem == module || stem == format!("src/{module}")
            }
        }
        Rust => {
            let mut root = dir.to_owned();
            let mut parts = m.split("::").peekable();
            match parts.peek() {
                Some(&"crate") => {
                    root = dir
                        .rsplit_once("/src/")
                        .map(|(p, _)| format!("{p}/src"))
                        .unwrap_or_else(|| {
                            if dir.starts_with("src/") {
                                "src".into()
                            } else {
                                dir.into()
                            }
                        });
                    parts.next();
                }
                Some(&"self" | &"super") => {
                    if !matches!(
                        f.path.rsplit('/').next(),
                        Some("lib.rs" | "main.rs" | "mod.rs")
                    ) {
                        root = f.path.trim_end_matches(".rs").to_owned();
                    }
                    if parts.peek() == Some(&"self") {
                        parts.next();
                    }
                    while parts.peek() == Some(&"super") {
                        if root.is_empty() {
                            return false;
                        }
                        root = directory(&root).into();
                        parts.next();
                    }
                }
                _ => return false,
            }
            let module = parts.collect::<Vec<_>>().join("/");
            let Some(base) = relative(&root, &module) else {
                return false;
            };
            stem == base
                || directory(path) == base
                    && (path.rsplit('/').next() == Some("mod.rs")
                        || module.is_empty() && path.rsplit('/').next() == Some("lib.rs"))
        }
        _ => false,
    }
}
