//! Match literal Rust source paths against saved names only.
use super::*;
use rvw_intelligence::navigation::{RustIncludes, RustModulePath};

#[derive(Default)]
pub(super) struct Sources<'a> {
    pub(super) has_rust: bool,
    pub(super) links: Vec<&'a str>,
    pub(super) callers: Vec<&'a str>,
}

// For a file symlink rustc resolves the next include relative to the
// spelling at the call site. The saved blob can be in another directory.
// Directory links, including a link before "..", change that directory.
fn source<'a>(
    snapshot: &'a Snapshot,
    links: &HashMap<&str, String>,
    path: &mut String,
    literal: &str,
    budget: &mut usize,
) -> Option<(&'a str, &'a str)> {
    if literal.starts_with('/') || literal.len() > 4096 {
        return None;
    }
    *budget = budget.saturating_sub(path.len() + literal.len());
    if *budget == 0 {
        return None;
    }
    let mut remaining: Vec<_> = literal.split('/').rev().collect();
    let mut name = None;
    let mut hops = 0;
    while let Some(part) = remaining.pop() {
        match part {
            "" | "." => continue,
            ".." if path.is_empty() => return None,
            ".." => path.truncate(path.rfind('/').unwrap_or(0)),
            component => {
                let base = path.len();
                if base > 0 {
                    path.push('/');
                }
                path.push_str(component);
                if path.len() > 4096 {
                    return None;
                }
                let Some((saved, entry)) = snapshot.files().get_key_value(path.as_str()) else {
                    continue;
                };
                if remaining.is_empty() {
                    name.get_or_insert(saved.as_str());
                }
                if entry.mode == 0o120000 {
                    let target = links.get(saved.as_str())?;
                    hops += 1;
                    *budget = budget.saturating_sub(target.len());
                    if *budget == 0 || hops > 40 || target.starts_with('/') {
                        return None;
                    }
                    path.truncate(base);
                    remaining.extend(target.split('/').rev());
                } else if matches!(entry.mode, 0o100644 | 0o100755) && remaining.is_empty() {
                    return Some((name?, saved));
                } else {
                    return None;
                }
            }
        }
    }
    None
}

fn missing_owner<'a>(
    snapshot: &'a Snapshot,
    cargo: &CargoManifests<'a>,
    dir: &'a str,
    path: &str,
) -> &'a str {
    // A missing bridge can be in a different package. Retain
    // the last saved location, including any directory links.
    let parent = directory(path);
    if let Some(owner) = cargo.enclosing_package(parent) {
        return owner;
    }
    // Without a manifest keep the uncertainty beside the
    // absent file. An empty directory has no saved siblings.
    if parent.is_empty() {
        return "";
    }
    let prefix = format!("{parent}/");
    snapshot
        .files()
        .range(prefix.clone()..)
        .next()
        .filter(|(p, _)| p.starts_with(&prefix))
        .map_or_else(|| cargo.package(dir), |(p, _)| &p[..parent.len()])
}

impl<'a> Sources<'a> {
    fn link_texts(
        &self,
        reader: &Reader,
        snapshot: &Snapshot,
    ) -> anyhow::Result<HashMap<&'a str, String>> {
        let mut budget = reader.budgets().bytes.min(1 << 20);
        let links: Vec<_> = self
            .links
            .iter()
            .copied()
            .filter(|&p| {
                let e = &snapshot.files()[p];
                if e.mode != 0o120000
                    || e.unavailable()
                    || e.size > 4096
                    || e.size as usize + 100 > budget
                {
                    return false;
                }
                budget -= e.size as usize + 100;
                true
            })
            .collect();
        let texts = reader.link_texts(snapshot, &links)?;
        Ok(links
            .iter()
            .copied()
            .zip(texts)
            .filter_map(|(path, bytes)| Some((path, std::str::from_utf8(&bytes?).ok()?.to_owned())))
            .collect())
    }

    pub(super) fn collect(
        self,
        reader: &Reader,
        snapshot: &'a Snapshot,
        index: &RwLock<Index>,
        cargo: &CargoManifests<'a>,
        cancel: impl Fn() -> bool,
    ) -> anyhow::Result<RustIncludes<'a>> {
        let mut includes = RustIncludes::default();
        if !self.has_rust {
            return Ok(includes);
        }
        let mut unseen = cargo.redirected();
        let targets_by_link = self.link_texts(reader, snapshot)?;
        let mut pending: Vec<_> = self.callers.into_iter().map(|p| (p, p)).collect();
        let linked_rust: Vec<_> = self
            .links
            .iter()
            .copied()
            .filter(|p| Grammar::detect(p, "") == Some(Grammar::Rust))
            .collect();
        let mut path_bytes = 16 << 20;
        let mut resolve = |dir: &'a str, literal: &str| {
            let mut path = dir.to_owned();
            source(
                snapshot,
                &targets_by_link,
                &mut path,
                literal,
                &mut path_bytes,
            )
            .ok_or_else(|| missing_owner(snapshot, cargo, dir, &path))
        };

        // An unseen directory can hide the caller itself. Only consider
        // Cargo's target locations and names of actual module declarations.
        let mut hidden = HashSet::new();
        for path in self.links {
            let name = path.rsplit('/').next().unwrap();
            let target = linked_cargo_target(snapshot, path);
            if !target && name.contains('.') || resolve("", path).is_ok() {
                continue;
            }
            let dir = directory(path);
            let owner = cargo.package(dir);
            // An unrelated saved file in the directory tells us nothing
            // about the root. Look for the source at the link's spelling.
            let mut visible = |file: &str| resolve(dir, &format!("{name}/{file}")).is_ok();
            if target && !visible("main.rs") && !(name == "src" && visible("lib.rs")) {
                unseen.insert(owner);
            } else if !name.contains('.') && !visible("mod.rs") {
                hidden.insert((owner, name));
            }
        }
        if !hidden.is_empty() {
            for (path, name) in index.read().unwrap().rust_modules() {
                let (path, _) = snapshot.files().get_key_value(path).unwrap();
                let owner = cargo.package(directory(path));
                if hidden.contains(&(owner, name)) {
                    unseen.insert(owner);
                }
            }
        }
        // A target or a path attribute can select a module outside the
        // package. Only the prelude crosses that boundary, never imports.
        let mut modules = HashMap::<_, Vec<_>>::new();
        let mut connect = |owner: &'a str, path: &'a str| {
            let other = cargo.package(directory(path));
            if owner != other {
                modules.entry(owner).or_default().push(other);
            }
        };
        for (owner, dir, literal) in linked_rust
            .into_iter()
            .map(|p| (cargo.package(directory(p)), "", p))
            .chain(
                cargo
                    .targets
                    .iter()
                    .map(|(dir, p)| (*dir, *dir, p.as_str())),
            )
        {
            match resolve(dir, literal) {
                Ok(target) => {
                    connect(owner, target.1);
                    pending.push(target);
                }
                Err(other) => unseen.extend([owner, other]),
            }
        }

        // Extra files are evidence only. Never add a Rust parse of a
        // custom target to the cache for the grammar selected by its name.
        let mut extra = 4 << 20;
        let mut count = 0;
        let mut work = 1 << 17;
        let mut visited = HashSet::new();
        let mut missing = Vec::new();
        let mut linked_sites = HashSet::new();
        while let Some((name, path)) = pending.pop() {
            if cancel() {
                break;
            }
            if !visited.insert(name) {
                continue;
            }
            let dir = directory(name);
            let owner = cargo.package(dir);
            let mut record = |symbols: &Symbols| {
                let cost = symbols.rust_include_cost();
                if cost > work {
                    work = 0;
                    pending.clear();
                    return;
                }
                work -= cost;
                let mut site = 0;
                let mut check = |absent| {
                    let key = (path, site);
                    site += 1;
                    match (name == path, absent) {
                        (true, Some(other)) => missing.push((owner, key, other)),
                        (false, None) => {
                            linked_sites.insert(key);
                        }
                        (false, Some(other)) => unseen.extend([owner, other]),
                        (true, None) => {}
                    }
                };
                for module in symbols.rust_module_paths() {
                    let RustModulePath::Literal { nested, path: p } = module else {
                        check(Some(owner));
                        continue;
                    };
                    let stem = name.rsplit('/').next().and_then(|f| f.strip_suffix(".rs"));
                    let local = resolve(dir, p);
                    let child = stem
                        .filter(|_| *nested)
                        .map_or(Err(owner), |s| resolve(dir, &format!("{s}/{p}")));
                    // A file in the other location may be unrelated. Check
                    // the usual location even if both spellings are saved.
                    let root = cargo.roots.contains(name)
                        || matches!(stem, None | Some("main" | "lib" | "mod" | "build"))
                        || matches!(
                            dir.rsplit('/').next(),
                            Some("bin" | "tests" | "benches" | "examples")
                        );
                    check(if *nested && !root {
                        child.err()
                    } else {
                        local.err()
                    });
                    for target in local.into_iter().chain(child) {
                        connect(owner, target.1);
                        pending.push(target);
                    }
                }
                includes.record(name, path, symbols, |literal| {
                    let target = resolve(dir, literal);
                    // A missing fragment can itself be the caller of
                    // another saved file, regardless of its suffix.
                    check(target.err());
                    let target = target.ok()?;
                    pending.push(target);
                    Some(target.0)
                });
            };
            if let Some(symbols) = index.read().unwrap().symbols(path)
                && symbols.grammar() == Grammar::Rust
            {
                record(symbols);
                continue;
            }
            let size = snapshot.files()[path].size;
            if count < 128 && size <= 1 << 20 && size <= extra {
                extra -= size;
                count += 1;
                if let Some(bytes) = reader.contents(snapshot, &[path])?.pop().flatten()
                    && let Ok(text) = std::str::from_utf8(&bytes)
                    && !text.contains('\0')
                    && let Ok(symbols) =
                        Grammar::Rust.symbols(text, Instant::now() + Duration::from_millis(500))
                {
                    record(&symbols);
                    continue;
                }
            }
            includes.unread(name);
            unseen.insert(owner);
        }
        if path_bytes == 0 || work == 0 {
            includes.unseen_package("", None);
            return Ok(includes);
        }
        // A linked crate root need not compile at its storage location.
        // Check each literal against its saved spelling at the link.
        let mut callers = HashMap::new();
        for (owner, key, other) in missing {
            if linked_sites.contains(&key) {
                continue;
            }
            if other != owner {
                unseen.insert(other);
            }
            if callers
                .insert(owner, key.0)
                .is_some_and(|other| other != key.0)
            {
                unseen.insert(owner);
            }
        }
        for (owner, caller) in callers {
            includes.unseen_package(owner, Some(caller));
            unseen.extend(modules.get(owner).into_iter().flatten());
        }
        let mut pending = Vec::from_iter(unseen.iter().copied());
        while let Some(dir) = pending.pop() {
            includes.unseen_package(dir, None);
            for &child in modules.get(dir).into_iter().flatten() {
                if unseen.insert(child) {
                    pending.push(child);
                }
            }
        }
        includes.package_boundaries(cargo.packages.keys().copied());
        Ok(includes)
    }
}
