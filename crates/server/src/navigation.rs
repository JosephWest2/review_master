//! Batch loader for a review side or a standalone snapshot. Never materialize a checkout.
use rvw_git::{Reader, Snapshot};
use rvw_intelligence::{
    Grammar,
    navigation::{Index, Symbols},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock, Weak},
    time::{Duration, Instant},
};

// A shared header chooses its grammar from the blob. The same bytes
// under .c or .cpp must still use the language fixed by that suffix.
type Cache = HashMap<(String, Option<Grammar>), Weak<Symbols>>;

#[derive(Default)]
pub struct Blobs {
    parsed: Cache,
}

// Estimated retained bytes per side, including the reverse index.
const MAX_COST: usize = 1024 << 20;

/// Large index allocations raise glibc's automatic trim threshold for every
/// worker. Even malloc_trim can leave tens of MiB free at the ends of their
/// heaps after eviction. Trim those tails from 1 MiB, keeping smaller chunks
/// available between batches.
///
/// # Safety
/// Call once at daemon startup, before starting any other threads.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub unsafe fn limit_idle_memory() {
    // SAFETY: the caller guarantees single-threaded initialization.
    unsafe {
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20);
    }
}

#[derive(Debug, Default)]
pub struct Stats {
    pub skipped: usize,
    pub limited: bool,
    pub estimated_bytes: usize,
}
type Parsed = Option<Arc<Symbols>>;
fn parse(path: &str, bytes: Option<&[u8]>, cached: &Cache, id: &str) -> Result<Parsed, ()> {
    // A path or a readable first line can identify source even when the
    // reader omitted the blob or the rest of it isn't usable text.
    let first_line = bytes
        .and_then(|b| b.split(|&c| c == b'\n').next())
        .and_then(|line| std::str::from_utf8(line).ok())
        .unwrap_or("");
    let Some(grammar) = Grammar::detect(path, first_line).filter(|g| g.navigable()) else {
        return Ok(None);
    };
    let bytes = bytes.filter(|b| !b.contains(&0)).ok_or(())?;
    let src = std::str::from_utf8(bytes).map_err(|_| ())?;

    let language = cache_language(path, grammar);
    if let Some(symbols) = cached.get(&(id.into(), language)).and_then(Weak::upgrade) {
        return Ok(Some(symbols));
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    match language {
        Some(grammar) => grammar.symbols(src, deadline),
        None => Grammar::header_symbols(src, deadline),
    }
    .map(|s| Some(Arc::new(s)))
    .map_err(|_| ())
}

fn cache_language(path: &str, grammar: Grammar) -> Option<Grammar> {
    (!path.ends_with(".h")).then_some(grammar)
}

fn cargo_file(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    match parts.next() {
        Some("Cargo.toml") => true,
        Some("config" | "config.toml") => parts.next() == Some(".cargo"),
        _ => false,
    }
}

// Either a symlink or a submodule can stand for a whole directory.
// The parent snapshot records the entry, never the directory's contents.
fn linked_directory(mode: u32) -> bool {
    matches!(mode, 0o120000 | 0o160000)
}

// A directory link can hide an auto-discovered crate root outside the
// snapshot. Cargo looks for *.rs and */main.rs in its target directories,
// and for lib.rs and main.rs directly in src.
fn linked_cargo_target(snapshot: &Snapshot, path: &str) -> bool {
    let targets = |dir: &str| matches!(dir, "src/bin" | "examples" | "tests" | "benches");
    std::iter::once(0)
        .chain(path.match_indices('/').map(|(i, _)| i + 1))
        .any(|i| {
            let (prefix, dir) = path.split_at(i);
            (dir == "src" || targets(dir) || dir.rsplit_once('/').is_some_and(|(p, _)| targets(p)))
                && snapshot
                    .files()
                    .contains_key(&format!("{prefix}Cargo.toml"))
        })
}

fn cargo_targets(manifest: &toml::Table) -> impl Iterator<Item = &toml::Value> {
    manifest.get("lib").into_iter().chain(
        ["bin", "test", "example", "bench"]
            .into_iter()
            .filter_map(|key| manifest.get(key)?.as_array())
            .flatten(),
    )
}

fn dependency_tables(manifest: &toml::Table) -> impl Iterator<Item = &toml::Table> {
    let targets = manifest
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::values)
        .filter_map(toml::Value::as_table);
    std::iter::once(manifest).chain(targets).flat_map(|scope| {
        [
            "dependencies",
            "dev-dependencies",
            "build-dependencies",
            "dev_dependencies",
            "build_dependencies",
        ]
        .into_iter()
        .filter_map(|key| scope.get(key)?.as_table())
    })
}

fn cargo_ancestors(dir: &str) -> impl Iterator<Item = &str> {
    std::iter::once("")
        .chain(dir.match_indices('/').map(|(i, _)| &dir[..i]))
        .chain([dir])
}

// Enclosing packages can share source. Only drop 2015 import evidence
// when every possible package uses the newer path rules.
fn modern_rust_paths(editions: &HashMap<&str, bool>, dir: &str) -> bool {
    let mut known = false;
    for ancestor in cargo_ancestors(dir) {
        if let Some(&modern) = editions.get(ancestor) {
            if !modern {
                return false;
            }
            known = true;
        }
    }
    known
}

// A package's own binaries and a sibling depending on that package can
// both see its library by the target name, independent of dependency keys.
fn cargo_library_name<'a>(
    library: Option<&'a toml::Value>,
    package: Option<&'a toml::Value>,
) -> Option<&'a str> {
    if let Some(name) = library.and_then(|lib| lib.get("name")) {
        return name.as_str();
    }
    let package = package?;
    // An ignored src/lib.rs can still supply the default library target.
    if library.is_none() && package.get("autolib").and_then(toml::Value::as_bool) == Some(false) {
        return None;
    }
    package.get("name")?.as_str()
}

// Resolve paths relative to the declaring manifest, using only saved names.
// A link followed by ".." need not lead back to its saved parent.
fn cargo_path(snapshot: &Snapshot, dir: &str, relative: &str) -> Option<String> {
    if relative.starts_with('/') {
        return None;
    }
    let mut path = dir.to_owned();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if path.is_empty()
                    || snapshot
                        .files()
                        .get(&path)
                        .is_some_and(|e| linked_directory(e.mode))
                {
                    return None;
                }
                path.truncate(path.rfind('/').unwrap_or(0));
            }
            name => {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(name);
            }
        }
    }
    Some(path)
}

// Every saved Cargo.toml is checked separately by the batch loader, including
// linked, oversized and malformed files. A path through a directory link or
// gitlink has no child entry in this snapshot. Never load a second copy.
fn saved_manifest<'a>(snapshot: &'a Snapshot, dir: &str) -> Option<&'a str> {
    let path = if dir.is_empty() {
        "Cargo.toml".into()
    } else {
        format!("{dir}/Cargo.toml")
    };
    let (name, _) = snapshot.files().get_key_value(&path)?;
    Some(&name[..dir.len()])
}

fn local_path(value: &toml::Value) -> Option<&str> {
    value.get("path")?.as_str()
}

fn cargo_paths<'a>(table: &'a toml::Table, key: &str) -> impl Iterator<Item = &'a str> {
    table
        .get(key)
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
}

#[derive(Hash, PartialEq, Eq)]
enum WorkspaceField {
    Package(String),
    Dependency(String),
    Lints,
}

#[derive(Default)]
struct Workspace<'a> {
    members: Vec<&'a str>,
    excluded: HashSet<String>,
    // Only a dependency can also name a local package.
    fields: HashMap<WorkspaceField, Option<&'a str>>,
}

#[derive(Default)]
struct CargoPackage<'a> {
    workspace: Option<&'a str>,
    inherited: Vec<WorkspaceField>,
    paths: Vec<&'a str>,
}

#[derive(Default)]
struct CargoManifests<'a> {
    editions: HashMap<&'a str, bool>,
    workspaces: HashMap<&'a str, Workspace<'a>>,
    packages: HashMap<&'a str, CargoPackage<'a>>,
    glob_budget: usize,
    unseen: bool,
}

impl<'a> CargoManifests<'a> {
    // Check simple member patterns such as crates/* against direct children
    // in the saved tree. More complex globs or exhausting the shared scan
    // budget leave the possible packages unknown.
    fn collect_member(
        &mut self,
        snapshot: &'a Snapshot,
        dir: &str,
        member: &str,
        members: &mut Vec<&'a str>,
    ) -> Option<()> {
        let path = cargo_path(snapshot, dir, member)?;
        if !member.contains(['*', '?', '[']) {
            members.push(saved_manifest(snapshot, &path)?);
            return Some(());
        }
        let (prefix, suffix) = path.rsplit_once('*')?;
        if member.contains(['?', '[']) || member.matches('*').count() != 1 || suffix.contains('/') {
            return None;
        }
        let start = members.len();
        for (name, entry) in snapshot.files().range(prefix.to_owned()..) {
            let Some(rest) = name.strip_prefix(prefix) else {
                break;
            };
            self.glob_budget = self.glob_budget.checked_sub(1)?;
            let child = match rest.split_once('/') {
                Some((child, _)) => child,
                None if linked_directory(entry.mode) => rest,
                None => continue,
            };
            if child.ends_with(suffix) {
                let package = &name[..prefix.len() + child.len()];
                if members.len() == start || members.last() != Some(&package) {
                    members.push(saved_manifest(snapshot, package)?);
                }
            }
        }
        (members.len() > start).then_some(())
    }

    fn record_packages(
        &mut self,
        snapshot: &'a Snapshot,
        dir: &'a str,
        manifest: &toml::Table,
        config: bool,
    ) -> Option<()> {
        use WorkspaceField::*;
        let saved =
            |relative: &str| saved_manifest(snapshot, &cargo_path(snapshot, dir, relative)?);
        let patches = manifest
            .get("patch")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flat_map(toml::Table::values)
            .filter_map(toml::Value::as_table);
        for path in patches
            .chain(manifest.get("replace").and_then(toml::Value::as_table))
            .flat_map(toml::Table::values)
            .filter_map(local_path)
        {
            saved(path)?;
        }
        if config {
            for path in cargo_paths(manifest, "paths") {
                saved(path)?;
            }
            return Some(());
        }
        if let Some(workspace) = manifest.get("workspace").and_then(toml::Value::as_table) {
            let mut root = Workspace::default();
            for path in cargo_paths(workspace, "members") {
                self.collect_member(snapshot, dir, path, &mut root.members)?;
            }
            // Default members must be visible but cannot establish membership.
            for path in cargo_paths(workspace, "default-members") {
                self.collect_member(snapshot, dir, path, &mut Vec::new())?;
            }
            root.excluded = cargo_paths(workspace, "exclude")
                .filter_map(|path| cargo_path(snapshot, dir, path))
                .collect();
            if let Some(fields) = workspace.get("package").and_then(toml::Value::as_table) {
                root.fields
                    .extend(fields.keys().map(|k| (Package(k.clone()), None)));
            }
            if let Some(deps) = workspace
                .get("dependencies")
                .and_then(toml::Value::as_table)
            {
                for (key, dep) in deps {
                    let path = match local_path(dep) {
                        Some(path) => Some(saved(path)?),
                        None => None,
                    };
                    root.fields.insert(Dependency(key.clone()), path);
                }
            }
            if workspace.get("lints").is_some_and(toml::Value::is_table) {
                root.fields.insert(Lints, None);
            }
            self.workspaces.insert(dir, root);
        }
        let inherited =
            |v: &toml::Value| v.get("workspace").and_then(toml::Value::as_bool) == Some(true);
        let mut member = CargoPackage::default();
        if let Some(package) = manifest
            .get("package")
            .or_else(|| manifest.get("project"))
            .and_then(toml::Value::as_table)
        {
            if let Some(root) = package.get("workspace").and_then(toml::Value::as_str) {
                member.workspace = Some(saved(root)?);
            }
            for (key, value) in package {
                if key != "metadata" && inherited(value) {
                    member.inherited.push(Package(key.clone()));
                }
            }
        }
        if manifest.get("lints").is_some_and(inherited) {
            member.inherited.push(Lints);
        }
        for (key, dep) in dependency_tables(manifest).flatten() {
            if inherited(dep) {
                member.inherited.push(Dependency(key.clone()));
            }
            if let Some(path) = local_path(dep) {
                member.paths.push(saved(path)?);
            }
        }
        self.packages.insert(dir, member);
        Some(())
    }

    fn has_unseen_package(&self) -> bool {
        if self.unseen {
            return true;
        }
        // A member can sort before the root. Start with each workspace's
        // listed packages, then include their local path dependencies.
        let mut seen = HashSet::new();
        for (&root, workspace) in &self.workspaces {
            let mut pending = vec![root];
            pending.extend(&workspace.members);
            while let Some(dir) = pending.pop() {
                let Some(package) = self.packages.get(dir) else {
                    continue;
                };
                let owner = package.workspace.or_else(|| {
                    cargo_ancestors(dir)
                        .filter(|d| self.workspaces.contains_key(d))
                        .last()
                });
                if owner != Some(root)
                    || cargo_ancestors(dir).any(|d| workspace.excluded.contains(d))
                    || !seen.insert(dir)
                {
                    continue;
                }
                pending.extend(&package.paths);
                for field in &package.inherited {
                    let Some(path) = workspace.fields.get(field) else {
                        return true;
                    };
                    pending.extend(*path);
                }
            }
        }
        self.packages
            .iter()
            .any(|(dir, p)| !p.inherited.is_empty() && !seen.contains(dir))
    }

    fn record(
        &mut self,
        index: &RwLock<Index>,
        snapshot: &'a Snapshot,
        path: &'a str,
        bytes: Option<&[u8]>,
    ) {
        if self.unseen {
            return;
        }
        let Some(manifest) = bytes
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|text| text.parse::<toml::Table>().ok())
        else {
            self.unseen = true;
            return;
        };
        let config = !path.ends_with("Cargo.toml");
        let mut dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        if config {
            // Cargo resolves .cargo/config[.toml] paths from the parent of .cargo.
            dir = dir.rsplit_once('/').map_or("", |(dir, _)| dir);
        }
        if self
            .record_packages(snapshot, dir, &manifest, config)
            .is_none()
        {
            self.unseen = true;
            return;
        }
        if config {
            return;
        }
        let package = manifest.get("package").or_else(|| manifest.get("project"));
        let mut external = false;
        for target in package
            .and_then(|p| p.get("build"))
            .into_iter()
            .chain(cargo_targets(&manifest).filter_map(|t| t.get("path")))
            .filter_map(toml::Value::as_str)
        {
            if Grammar::detect(target, "") != Some(Grammar::Rust)
                || !cargo_path(snapshot, dir, target)
                    .is_some_and(|p| snapshot.files().contains_key(&p))
            {
                // The root can hide an alias, but the manifest still tells
                // us whether Cargo can replace the implicit prelude.
                index.write().unwrap().mark_unseen_rust_root();
                external = true;
                break;
            }
            external |= target.split('/').any(|part| part == "..");
        }

        if let Some(package) = package {
            let modern = |v: &toml::Value| matches!(v.as_str(), Some("2018" | "2021" | "2024"));
            let modern = package.get("edition").is_some_and(modern)
                && cargo_targets(&manifest).all(|t| t.get("edition").is_none_or(modern));
            self.editions
                .entry(if external && !modern { "" } else { dir })
                .and_modify(|known| *known &= modern)
                .or_insert(modern);
        }

        let library_name = cargo_library_name(manifest.get("lib"), package);
        let mut index = index.write().unwrap();
        if let Some(library) = library_name {
            index.add_rust_dependencies("", |name| name == library);
        }
        let path = if external { "" } else { path };
        index.add_rust_dependencies(path, |name| {
            dependency_tables(&manifest).any(|t| t.contains_key(name))
        });
    }
}

impl Blobs {
    /// Only one builder owns this weak cache. Publish one batch at a time,
    /// outside all Git and parsing work. Readers may inspect partial results.
    pub fn build(
        &mut self,
        reader: &Reader,
        snapshot: &Snapshot,
        changed: &HashSet<&str>,
        index: &RwLock<Index>,
        cancel: impl Fn() -> bool + Sync,
    ) -> anyhow::Result<Stats> {
        self.parsed.retain(|_, s| s.strong_count() > 0);
        index.write().unwrap().incomplete = true;
        if snapshot
            .files()
            .get("go.mod")
            .is_some_and(|e| e.size <= 1 << 20)
            && let Some(bytes) = reader.contents(snapshot, &["go.mod"])?.pop().flatten()
            && let Ok(text) = std::str::from_utf8(&bytes)
            && let Some(module) = text.lines().find_map(|line| {
                line.trim()
                    .strip_prefix("module ")?
                    .split_whitespace()
                    .next()
            })
        {
            index
                .write()
                .unwrap()
                .set_go_module(module.trim_matches('"'));
        }
        let mut stats = Stats::default();
        let mut cargo = CargoManifests {
            // Allow a full scan for members and default-members combined
            // without multiplying snapshot size by the number of patterns.
            glob_budget: 2 * snapshot.files().len(),
            ..Default::default()
        };
        let mut linked_paths = false;
        let mut entries = snapshot.files().iter().peekable();
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        while entries.peek().is_some() {
            if cancel() {
                stats.limited = true;
                return Ok(stats);
            }
            let mut bytes = 0;
            let mut batch = vec![];
            let limit = reader.budgets().bytes.min(4 << 20);
            while let Some(&(path, e)) = entries.peek() {
                let regular = matches!(e.mode, 0o100644 | 0o100755);
                if !regular || e.unavailable() || e.size > 1 << 20 {
                    let linked = linked_directory(e.mode);
                    let name = path.rsplit('/').next().unwrap();
                    // A module directory is named by a Rust identifier.
                    linked_paths |= linked && !name.contains('.');
                    if cargo_file(path) || linked && name == ".cargo" {
                        cargo.record(index, snapshot, path, None);
                    } else if !regular && Grammar::detect(path, "") == Some(Grammar::Rust)
                        || linked && linked_cargo_target(snapshot, path)
                    {
                        // A linked crate root or consumer breaks the association
                        // between the module path and its source directory.
                        linked_paths = true;
                        index.write().unwrap().mark_unseen_rust_root();
                    }
                    // Count source files skipped before parsing too. A missing
                    // overload can make the remaining candidate look unique.
                    if regular && Grammar::detect(path, "").is_some_and(Grammar::navigable) {
                        stats.skipped += 1;
                    }
                    entries.next();
                    continue;
                }
                if !batch.is_empty()
                    && (batch.len() >= 1024 || bytes + e.size as usize + 100 > limit)
                {
                    break;
                }
                entries.next();
                bytes += e.size as usize + 100;
                batch.push((path.as_str(), e.id.as_str()));
            }
            if batch.is_empty() {
                break;
            }
            let paths = batch.iter().map(|(path, _)| *path).collect::<Vec<_>>();
            let data = reader.contents(snapshot, &paths)?;
            for (path, bytes) in paths.iter().zip(&data) {
                if cargo_file(path) {
                    cargo.record(index, snapshot, path, bytes.as_deref());
                }
            }
            let cache = &self.parsed;
            let process = |i: usize| {
                let (path, id) = batch[i];
                if cancel() {
                    return Ok(None);
                }
                parse(path, data[i].as_deref(), cache, id)
            };
            let next = std::sync::atomic::AtomicUsize::new(0);
            let work = || {
                let mut results = vec![];
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= batch.len() {
                        return results;
                    }
                    results.push((i, process(i)));
                }
            };
            let mut parsed = std::thread::scope(|s| {
                let handles = (1..workers.min(batch.len()))
                    .filter_map(|_| std::thread::Builder::new().spawn_scoped(s, work).ok())
                    .collect::<Vec<_>>();
                let mut results = work();
                for h in handles {
                    results.extend(h.join().unwrap())
                }
                results
            });
            parsed.sort_unstable_by_key(|x| x.0);
            for (i, result) in parsed {
                let (path, id) = batch[i];
                let symbols = match result {
                    Ok(Some(s)) => s,
                    Ok(None) => continue,
                    Err(()) => {
                        stats.skipped += 1;
                        continue;
                    }
                };
                stats.estimated_bytes +=
                    symbols.estimated_bytes() + symbols.len() * 24 + path.len() * 2;
                if stats.estimated_bytes > MAX_COST {
                    stats.limited = true;
                    return Ok(stats);
                }
                self.parsed.insert(
                    (id.into(), cache_language(path, symbols.grammar())),
                    Arc::downgrade(&symbols),
                );
                index
                    .write()
                    .unwrap()
                    .insert(path.into(), symbols, changed.contains(path));
            }
        }
        let unseen_package = cargo.has_unseen_package();
        let mut index = index.write().unwrap();
        if unseen_package {
            // An unread package can supply a sibling's library or select a
            // binary anywhere in the snapshot, even if a consumer renames it.
            index.add_rust_dependencies("", |_| true);
        }
        index.finish_rust_imports(linked_paths, |dir| modern_rust_paths(&cargo.editions, dir));
        index.incomplete = snapshot.omitted_count() > 0 || stats.skipped != 0;
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_git::{Budgets, DirectoryStore};
    use rvw_intelligence::navigation::{Answer, Badge};
    use std::fs;

    fn rust_index(root: &std::path::Path, blobs: &mut Blobs) -> Index {
        let objects = tempfile::tempdir().unwrap();
        let reader =
            Reader::new(root, Arc::new(DirectoryStore::new(objects.path()).unwrap())).unwrap();
        let shot = reader.snapshot("WORKTREE").unwrap();
        rust_snapshot(&reader, &shot, blobs)
    }

    fn rust_snapshot(reader: &Reader, shot: &Snapshot, blobs: &mut Blobs) -> Index {
        let index = RwLock::new(Index::default());
        blobs
            .build(reader, shot, &HashSet::new(), &index, || false)
            .unwrap();
        let index = index.into_inner().unwrap();
        assert!(!index.incomplete);
        index
    }

    // Keep the consumer and both indexes alive, just as for a comparison
    // where only a manifest changed. Check the link batch and direct lookup.
    fn rust_method_sides(files: &[(&str, &str)], manifest: &str, sides: &[(&str, bool)]) {
        let code = "use core::fmt::Write;\npub fn width(description: String) -> usize {\n    description.chars().count()\n}";
        rust_receiver_sides(code, files, manifest, sides);
    }

    fn rust_receiver_sides(
        code: &str,
        files: &[(&str, &str)],
        changed: &str,
        sides: &[(&str, bool)],
    ) {
        let root = tempfile::tempdir().unwrap();
        let write = |path: &str, contents: &str| {
            let file = root.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
        };
        let path = "src/receipt.rs";
        let line = code.lines().position(|s| s.contains(".chars()")).unwrap() as u32 + 1;
        write(path, code);
        for &(file, source) in files {
            write(file, source);
        }
        let mut blobs = Blobs::default();
        let mut indexes = vec![];
        for &(contents, expected) in sides {
            write(changed, contents);
            indexes.push((rust_index(root.path(), &mut blobs), expected));
        }
        for (side, (index, expected)) in indexes.iter().enumerate() {
            assert!(std::ptr::eq(
                index.symbols(path).unwrap(),
                indexes[0].0.symbols(path).unwrap()
            ));
            for (col, key) in [(17, "rust.str::chars"), (25, "rust.Iterator::count")] {
                let link = index
                    .links(path)
                    .find(|l| l.span.line == line && l.span.columns[0] == col)
                    .unwrap();
                for answer in [link.answer, index.lookup(path, line, col)] {
                    let card = match answer {
                        Answer::Outside { reference, .. } => reference,
                        _ => None,
                    };
                    assert_eq!(
                        card,
                        expected.then_some(key),
                        "{changed} side {side} {key}: {code}"
                    );
                }
            }
        }
    }

    #[test]
    fn rust_string_methods_check_implicit_preludes_on_each_side() {
        let receipt =
            "fn receipt_width(description: &str) -> usize {\n    description.chars().count()\n}";
        let package =
            "[package]\nname='shop'\nedition='2024'\n[[bin]]\nname='shop'\npath='src/receipt.rs'";
        // The library can supply a different type or a competing trait
        // without a use statement in the unchanged consumer.
        for (ty, export) in [("&str", "Text as str"), ("String", "Measure")] {
            let library =
                format!("pub mod prelude {{ pub mod rust_2024 {{ pub use foreign::{export}; }} }}");
            let code = receipt.replace("&str", ty);
            rust_receiver_sides(
                &code,
                &[("src/lib.rs", &library), ("lib.entry", &library)],
                "Cargo.toml",
                &[
                    (&format!("{package}\n[lib]\nname='helper'"), true),
                    (&format!("{package}\n[lib]\nname='std'"), false),
                    (
                        &format!("{package}\n[lib]\nname='std'\npath='lib.entry'"),
                        false,
                    ),
                    (
                        &format!("{package}\n[lib]\nname='std'\npath='../lib.rs'"),
                        false,
                    ),
                    (
                        &format!(
                            "{package}\n[dependencies]\nstd={{package='foreign',path='../helper'}}"
                        ),
                        false,
                    ),
                    (
                        &format!("{package}\n[dependencies]\ncore='1'\nalloc='1'"),
                        true,
                    ),
                ],
            );
        }
        rust_receiver_sides(
            &format!("#![no_std]\nextern crate std;\n{receipt}"),
            &[("src/lib.rs", "pub use foreign::*;")],
            "Cargo.toml",
            &[
                (package, true),
                (&format!("{package}\n[lib]\nname='core'"), false),
                (
                    &format!("{package}\n[dependencies]\ncore.workspace=true"),
                    false,
                ),
                (package, true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_use_the_scope_of_a_literal_include_on_each_side() {
        let receipt = "fn width(description: &str) -> usize {\n    description.chars().count()\n}";
        let plain = r#"mod support; include!("../src/receipt.rs");"#;
        let support = r#"pub struct Ticket; impl Ticket {
            pub fn r#chars(&self) -> Self { Ticket }
            pub fn r#count(self) -> usize { 93 }
        }"#;
        let files = [("bin/support.rs", support)];
        rust_receiver_sides(
            receipt,
            &files,
            "bin/main.rs",
            &[
                (plain, true),
                (&format!("use support::Ticket as str; {plain}"), false),
                (&format!("use support::{{Ticket as str}}; {plain}"), false),
                (&format!("type r#str = support::Ticket; {plain}"), false),
                (&format!("use support::*; {plain}"), false),
                (&format!("mod tests {{ use super::*; }} {plain}"), true),
                (&format!("fn other(str: &str) {{}} {plain}"), true),
                (
                    &format!("fn other() {{ type str = support::Ticket; }} {plain}"),
                    true,
                ),
                (&format!("{plain} fn unfinished("), false),
                (
                    &format!(
                        "use std::str::FromStr; fn other() {{ use support::Ticket as str; }} {plain}"
                    ),
                    true,
                ),
                (
                    r##"use support::Ticket as r#str; include!(r#"../src/./receipt.rs"#);"##,
                    false,
                ),
                (
                    r#"use support::Ticket as str; include!("../other/receipt.rs");"#,
                    true,
                ),
                (plain, true),
            ],
        );
        rust_receiver_sides(
            &receipt.replace("&str", "String"),
            &files,
            "bin/main.rs",
            &[
                (&format!("use std::fmt::Write; {plain}"), true),
                (&format!("use support::fmt::Write; {plain}"), false),
                (&format!("use support::Measure as _; {plain}"), false),
                (
                    &format!("mod other {{ use super::support::Measure; }} {plain}"),
                    true,
                ),
                (
                    &format!("fn other() {{ use support::Measure; }} {plain}"),
                    true,
                ),
                (plain, true),
            ],
        );
        let include = r#"include!("../src/receipt.rs");"#;
        rust_method_sides(
            &[],
            "bin/main.rs",
            &[
                (include, true),
                (&format!("extern crate helper as core; {include}"), false),
                (&format!("extern crate helper as alloc; {include}"), true),
            ],
        );
        rust_method_sides(
            &[("bin/main.rs", include)],
            "bin/Cargo.toml",
            &[
                ("[dependencies]\nalloc='1'", true),
                ("[dependencies]\ncore='1'", false),
                ("[dependencies]\nstd='1'", false),
            ],
        );
    }

    #[test]
    fn rust_string_methods_check_the_prelude_of_the_declaring_crate() {
        let code = "fn width(description: &str) -> usize {\n    description.chars().count()\n}";
        rust_receiver_sides(
            code,
            &[(
                "Cargo.toml",
                "[package]\nname='shop'\n[dependencies]\ncore='1'",
            )],
            "src/main.rs",
            &[
                ("extern crate foreign as std; mod receipt;", true),
                ("#![no_std] mod receipt;", false),
                (
                    "#![cfg_attr(feature = \"small\", no_std)] mod receipt;",
                    false,
                ),
                (
                    "#![cfg_attr(all(), cfg_attr(all(), /* c */ r#no_std))] mod receipt;",
                    false,
                ),
                ("#![no_std] fn main() {}", true),
                ("#![allow(no_std)] mod receipt;", true),
                ("#![cfg_attr(no_std, allow(dead_code))] mod receipt;", true),
                ("// #![no_std]\nmod receipt;", true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_keep_literal_types_and_local_navigation_with_a_custom_prelude() {
        let root = tempfile::tempdir().unwrap();
        let path = "receipt.rs";
        let code = "fn f(s: &str) { s.chars().count(); let t = \"ab\"; t.chars().count(); \"ab\".chars().count(); }";
        fs::write(root.path().join(path), code).unwrap();
        fs::write(root.path().join("Cargo.toml"), "[dependencies]\nstd='1'").unwrap();
        let index = rust_index(root.path(), &mut Blobs::default());
        // The prelude can supply str and count, but a literal still has
        // the real slice type and its inherent chars method.
        assert_eq!(
            rust_cards(&index, path),
            ["rust.str::chars", "rust.str::chars"]
        );
        let col = code.find("s.chars").unwrap() as u32 + 1;
        assert!(matches!(
            index.lookup(path, 1, col),
            Answer::Jump { badge: Badge::Scoped, target } if target.span.columns[0] == 6
        ));
    }

    #[test]
    fn rust_string_methods_check_the_package_library_name() {
        rust_method_sides(
            &[
                ("src/main.rs", "mod receipt;"),
                (
                    "src/lib.rs",
                    "pub mod fmt { pub use foreign::Extension as Write; }",
                ),
            ],
            "Cargo.toml",
            &[
                (
                    "[package]\nname='shop'\n[package.metadata.lib]\nname='core'",
                    true,
                ),
                ("[package]\nname='shop'\n[lib]\nname='core'", false),
                ("[package]\nname='core'", false),
                ("[project]\nname='core'", false),
                ("[package]\nname='core'\nautolib=false", true),
                ("[package]\nname='core'\n[lib]\nname='shop'", true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_allow_for_an_unsaved_implicit_library() {
        let receipt = "fn width(description: &str) -> usize {\n    description.chars().count()\n}";
        for (name, code) in [
            ("std", receipt.to_owned()),
            (
                "core",
                format!(
                    "use core::fmt::Write;\n{}",
                    receipt.replace("&str", "String")
                ),
            ),
        ] {
            let manifest = format!("[package]\nname='{name}'\nedition='2024'");
            rust_receiver_sides(
                &code,
                &[(".gitignore", "/src/lib.rs\n")],
                "Cargo.toml",
                &[
                    (&format!("{manifest}\nautolib=false"), true),
                    (&format!("{manifest}\nautolib=true"), false),
                    (&manifest, false),
                    (&format!("{manifest}\n[lib]\nname='helper'"), true),
                    (&format!("{manifest}\nautolib=false\n[lib]"), false),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_check_local_cargo_config_overrides() {
        let receipt = "fn width(description: &str) -> usize {\n    description.chars().count()\n}";
        for config in [".cargo/config", ".cargo/config.toml"] {
            rust_receiver_sides(
                receipt,
                &[
                    (
                        "Cargo.toml",
                        "[package]\nname='shop'\n[dependencies]\nhelper='1'",
                    ),
                    ("kit/Cargo.toml", "[package]\nname='helper'"),
                ],
                &format!("src/{config}"),
                &[
                    ("[build]\njobs=2", true),
                    ("[patch.crates-io]\nhelper.path='../kit'", true),
                    ("[patch.crates-io]\nhelper.path='kit'", false),
                    ("[patch.crates-io]\nhelper.path='../../kit'", false),
                    ("paths=['../kit']", true),
                    ("paths=['../kit', 'missing']", false),
                    ("[broken", false),
                    ("[build]\njobs=1", true),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_check_library_names_of_path_dependencies() {
        rust_method_sides(
            &[
                ("src/main.rs", "mod receipt;"),
                (
                    "Cargo.toml",
                    "[package]\nname='shop'\n[dependencies]\nhelper={path='helper'}",
                ),
                (
                    "helper/src/lib.rs",
                    "pub mod fmt { pub use foreign::Extension as Write; }",
                ),
            ],
            "helper/Cargo.toml",
            &[
                ("[package]\nname='helper'\n[lib]\nname='helper'", true),
                ("[package]\nname='helper'\n[lib]\nname='core'", false),
            ],
        );
    }

    #[test]
    fn rust_string_methods_check_the_edition_of_crate_root_imports() {
        let main = "extern crate foreign; use self::{foreign as core}; mod receipt;";
        rust_method_sides(
            &[("src/main.rs", main)],
            "Cargo.toml",
            &[
                ("[package]\nname='shop'\nedition='2018'", true),
                ("[package]\nname='shop'\nedition='2015'", false),
                ("[package]\nname='shop'", false),
                ("[package]\nname='shop'\nedition.workspace=true", false),
                (
                    "[package]\nname='shop'\nedition='2021'\n[[bin]]\nname='shop'\nedition='2015'",
                    false,
                ),
                ("[project]\nname='shop'\nedition='2021'", true),
            ],
        );
        // An older target can also compile a newer package's source.
        rust_method_sides(
            &[
                ("src/main.rs", main),
                ("Cargo.toml", "[package]\nname='shop'\nedition='2021'"),
            ],
            "other/Cargo.toml",
            &[
                ("[package]\nname='other'\nedition='2015'", true),
                (
                    "[package]\nname='other'\nedition='2015'\n[[bin]]\nname='other'\npath='../src/main.rs'",
                    false,
                ),
            ],
        );
        // A glob or another root in the same directory must not weaken
        // an extern alias when discarding evidence specific to 2015.
        rust_method_sides(
            &[
                (
                    "src/main.rs",
                    "extern crate foreign as core; use core::utilities::*; mod receipt;",
                ),
                ("src/other.rs", "use another::*; mod other;"),
            ],
            "Cargo.toml",
            &[("[package]\nname='shop'\nedition='2024'", false)],
        );
    }

    #[test]
    fn rust_string_methods_check_legacy_external_build_scripts() {
        rust_method_sides(
            &[("src/build.rs", "mod receipt;")],
            "shop/Cargo.toml",
            &[
                ("[project]\nname='shop'\nbuild='../src/build.rs'", true),
                (
                    "[project]\nname='shop'\nbuild='../src/build.rs'\n[build-dependencies]\ncore='1'",
                    false,
                ),
            ],
        );
    }

    #[test]
    fn rust_string_methods_do_not_assume_unread_manifests_have_local_targets() {
        let external = "[[bin]]\nname='shop'\npath='../src/main.rs'\n[dependencies]\ncore='1'\n#";
        let at_limit = format!("{external}{}", "x".repeat((1 << 20) - external.len()));
        rust_method_sides(
            &[("src/main.rs", "mod receipt;")],
            "shop/Cargo.toml",
            &[
                (&at_limit.replace("core", "text"), true),
                (&at_limit, false),
                (&format!("{at_limit} "), false),
                ("[broken", false),
            ],
        );
        let large = format!("[dependencies]\nstd='1'\n#{}", "x".repeat(1 << 20));
        rust_receiver_sides(
            "fn width(description: &str) -> usize {\n    description.chars().count()\n}",
            &[],
            "Cargo.toml",
            &[("[dependencies]\nhelper='1'", true), (&large, false)],
        );
    }

    #[test]
    fn rust_string_methods_check_the_prelude_of_an_external_target_or_sibling() {
        let code =
            "fn receipt_width(description: &str) -> usize {\n    description.chars().count()\n}";
        for (consumer, target) in [
            ("", "[[bin]]\nname='shop'\npath='../src/receipt.rs'\n"),
            ("[dependencies]\nhelper={path='app'}", ""),
        ] {
            let manifest =
                format!("[package]\nname='helper'\nedition='2024'\n{target}[lib]\nname='std'\n#");
            let limit = format!("{manifest}{}", ".".repeat((1 << 20) - manifest.len()));
            let ordinary = limit.replace("std", "kit");
            rust_receiver_sides(
                code,
                &[
                    ("Cargo.toml", consumer),
                    ("app/src/lib.rs", "pub mod prelude {}"),
                ],
                "app/Cargo.toml",
                &[
                    (&ordinary, true),
                    (&limit, false),
                    (&format!("{limit}."), false),
                    (&format!("{ordinary}."), false),
                    ("[broken", false),
                    (&ordinary, true),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_cannot_use_an_uncaptured_package_manifest() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let dir = root.path();
        let path = "receipt.rs";
        fs::write(dir.join(path), "fn f(s: &str) { s.chars().count(); }").unwrap();
        fs::create_dir(dir.join("shop")).unwrap();
        fs::write(
            dir.join("shop/Cargo.toml"),
            format!("[package]\nname='shop'\n#{}", ".".repeat(128)),
        )
        .unwrap();
        let reader = Reader::new(dir, Arc::new(DirectoryStore::new(objects.path()).unwrap()))
            .unwrap()
            .with_budgets(Budgets {
                file_bytes: 128,
                ..Default::default()
            });
        let shot = reader.snapshot("WORKTREE").unwrap();
        assert!(shot.files()["shop/Cargo.toml"].unavailable());
        let index = rust_snapshot(&reader, &shot, &mut Blobs::default());
        assert!(rust_cards(&index, path).is_empty());
    }

    #[test]
    fn rust_string_methods_need_the_manifests_of_local_packages() {
        let code =
            "fn receipt_width(description: &str) -> usize {\n    description.chars().count()\n}";
        let files = [
            ("pkgs/kit/Cargo.toml", "[package]\nname='helper'"),
            ("pkgs/kit/src/lib.rs", "pub mod prelude {}"),
            ("missing/src/lib.rs", "pub mod prelude {}"),
        ];
        // A dependency rename chooses the name in this package. The hidden
        // package can still build its own ../src/receipt.rs with [lib] name='std'.
        for relation in [
            "[dependencies]\nhelper={path='DIR'}",
            "[dependencies.other]\npackage='helper'\npath='DIR'",
            "[dev-dependencies]\nhelper.path='DIR'",
            "[build_dependencies]\nhelper.path='DIR'",
            "[target.'cfg(unix)'.build-dependencies.helper]\npath='DIR'",
            "[target.'cfg(unix)'.dev_dependencies]\nhelper.path='DIR'",
            "[workspace]\nmembers=['DIR']",
            "[workspace]\ndefault-members=['DIR']",
            "[package]\nworkspace='DIR'",
            "[workspace.dependencies]\nhelper.path='DIR'\n[dependencies]\nhelper.workspace=true",
            "[patch.crates-io]\nhelper={path='DIR'}",
            "[replace]\n'helper:1.0.0'={path='DIR'}",
        ] {
            let visible = relation.replace("DIR", "../pkgs/./kit/../kit");
            rust_receiver_sides(
                code,
                &files,
                "app/Cargo.toml",
                &[
                    (&visible, true),
                    (&relation.replace("DIR", "../missing"), false),
                    (&relation.replace("DIR", "../../pkgs/kit"), false),
                    (&relation.replace("DIR", "/pkgs/kit"), false),
                    (&visible, true),
                ],
            );
        }
        let repeated = format!("[workspace]\nmembers=[{}]", "'../pkgs/*',".repeat(16));
        rust_receiver_sides(
            code,
            &files,
            "app/Cargo.toml",
            &[
                ("[workspace]\nmembers=['../pkgs/*']", true),
                ("[workspace]\nmembers=['../pkgs/k*t']", true),
                ("[workspace]\nmembers=['../pkgs/*kit']", true),
                ("[workspace]\nexclude=['../missing']", true),
                ("[dependencies]\nhelper='1'", true),
                (
                    "[package.metadata.dependencies]\nhelper.path='../missing'",
                    true,
                ),
                ("[workspace.metadata]\nmembers=['../missing']", true),
                ("[workspace]\nmembers=['../missing/*']", false),
                ("[workspace]\nmembers=['../pkgs/k*absent']", false),
                ("[workspace]\nmembers=['../pkgs/*/../kit']", false),
                (&repeated, false),
            ],
        );
    }

    #[test]
    fn rust_string_methods_check_inherited_dependencies_after_finding_workspaces() {
        // Cargo can inherit a path dependency from a workspace above the
        // saved tree. A member may also sort before its workspace manifest.
        let member = "[package]\nname='shop'\n[dependencies]\nhelper.workspace=true";
        let root = "[workspace]\nmembers=['0shop']\n[workspace.dependencies]\nhelper='1'";
        rust_method_sides(
            &[
                ("0shop/Cargo.toml", member),
                ("other/Cargo.toml", "[workspace]"),
            ],
            "Cargo.toml",
            &[
                (root, true),
                (&root.replace("0shop", "0*"), true),
                (&root.replace("helper='1'", "helper.path='missing'"), false),
                (&root.replace("helper", "unrelated"), false),
                (&root.replace("0shop", "other"), false),
                ("[workspace.dependencies]\nhelper='1'", false),
                ("[package]\nname='other'", false),
                (root, true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_need_a_workspace_that_can_supply_all_inherited_values() {
        let member = "[package]\nname='shop'\nversion.workspace=true\n[lints]\nworkspace=true\n[target.'cfg(unix)'.build-dependencies]\nhelper.workspace=true";
        let root = "[workspace]\nmembers=['nested/*']\n[workspace.package]\nversion='1.0.0'\n[workspace.lints.rust]\nunused='warn'\n[workspace.dependencies]\nhelper='1'";
        rust_receiver_sides(
            "fn width(description: &str) -> usize {\n    description.chars().count()\n}",
            &[("nested/app/Cargo.toml", member)],
            "Cargo.toml",
            &[
                (root, true),
                ("[workspace]\nexclude=['nested']", false),
                (
                    &root.replace("members=", "exclude=['nested']\nmembers="),
                    false,
                ),
                (
                    &root.replace("members=", "exclude=['other']\nmembers="),
                    true,
                ),
                (&root.replace("version=", "edition="), false),
                (&root.replace("lints", "metadata"), false),
                (&root.replace("helper", "other"), false),
                (&root.replace("members=['nested/*']", ""), false),
                (root, true),
            ],
        );
        let package = "[package]\nname='shop'\nversion.workspace=true";
        rust_method_sides(
            &[
                ("Cargo.toml", root),
                ("nested/Cargo.toml", "[workspace]\nmembers=['app']"),
            ],
            "nested/app/Cargo.toml",
            &[
                (package, false),
                (&format!("{package}\nworkspace='../..'"), true),
                (&format!("{package}\nworkspace='..'"), false),
            ],
        );
    }

    #[test]
    fn rust_string_methods_keep_implicit_workspace_path_members() {
        let root = "[workspace]\nmembers=['app']\n[workspace.package]\nversion='1.0.0'\n[workspace.dependencies]\nkit.path='kit'";
        rust_method_sides(
            &[
                (
                    "app/Cargo.toml",
                    "[package]\nname='app'\n[dependencies]\nkit.workspace=true",
                ),
                (
                    "kit/Cargo.toml",
                    "[package]\nname='kit'\n[dependencies]\nextra.path='../extra'",
                ),
                (
                    "extra/Cargo.toml",
                    "[package]\nname='extra'\nversion.workspace=true",
                ),
            ],
            "Cargo.toml",
            &[
                (root, true),
                (&root.replace("kit.path='kit'", "kit='1'"), false),
                (
                    &root.replace("members=", "exclude=['kit']\nmembers="),
                    false,
                ),
            ],
        );
    }

    #[test]
    fn rust_string_methods_check_other_evidence_of_an_unseen_workspace() {
        // Even a workspace that supplies only the package version can build
        // this same file as a binary with its own replacement prelude.
        rust_receiver_sides(
            "fn width(description: &str) -> usize {\n    description.chars().count()\n}",
            &[],
            "Cargo.toml",
            &[
                ("[package.metadata]\nworkspace=true", true),
                ("[package]\nversion.workspace=true", false),
                ("[project]\nedition.workspace=true", false),
                ("[lints]\nworkspace=true", false),
                ("[workspace.metadata]\npath='missing'", true),
            ],
        );
        rust_method_sides(
            &[("app/Cargo.toml", "[package]\nversion.workspace=true")],
            "Cargo.toml",
            &[
                (
                    "[workspace]\nmembers=['app']\n[workspace.package]\nversion='1.0.0'",
                    true,
                ),
                ("[workspace.package]\nversion='1.0.0'", false),
                ("[package]\nname='other'", false),
            ],
        );
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_nested_local_paths_without_following_links() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir_all(dir.join("visible/kit")).unwrap();
        fs::write(dir.join("visible/Cargo.toml"), "[package]\nname='visible'").unwrap();
        fs::write(dir.join("visible/kit/Cargo.toml"), "[package]\nname='kit'").unwrap();
        std::os::unix::fs::symlink("visible", dir.join("release.tree")).unwrap();
        let path = "receipt.rs";
        fs::write(dir.join(path), "fn f(s: &str) { s.chars().count(); }").unwrap();
        let mut blobs = Blobs::default();
        for (manifest, show) in [
            ("[workspace]\nexclude=['release.tree']", true),
            ("[workspace]\nmembers=['visible/*']", true),
            ("[workspace]\nmembers=['release.tree/*']", false),
            ("[workspace]\nmembers=['*']", false),
            ("[dependencies]\nkit.path='release.tree/kit'", false),
            (
                "[dependencies]\nkit.path='release.tree/../visible/kit'",
                false,
            ),
            (
                "[target.'cfg(unix)'.dependencies]\nkit.path='release.tree/kit'",
                false,
            ),
            ("[patch.crates-io]\nkit.path='release.tree/kit'", false),
            ("[patch.crates-io]\nkit.path='visible/kit'", true),
        ] {
            fs::write(dir.join("Cargo.toml"), manifest).unwrap();
            let index = rust_index(dir, &mut blobs);
            let keys = ["rust.str", "rust.str::chars", "rust.Iterator::count"];
            assert_eq!(
                rust_cards(&index, path),
                if show { &keys[..] } else { &[] },
                "{manifest}"
            );
        }
    }

    #[test]
    fn rust_string_methods_check_explicit_targets_without_a_rust_suffix() {
        let files = [
            ("src/main.rs", "mod receipt;"),
            (
                "src/custom.entry",
                "extern crate foreign as core; mod receipt;",
            ),
        ];
        for target in ["[lib]", "[[bin]]", "[[example]]", "[[test]]", "[[bench]]"] {
            let manifest = format!("[package]\nname='shop'\nedition='2024'\n{target}\nname='shop'");
            let regular = format!("{manifest}\npath='src/main.rs'");
            let custom = format!("{manifest}\npath='src/custom.entry'");
            rust_method_sides(
                &files,
                "Cargo.toml",
                &[(&regular, true), (&custom, false), (&regular, true)],
            );
        }
        rust_method_sides(
            &files,
            "Cargo.toml",
            &[
                ("[package]\nname='shop'\nbuild=false", true),
                ("[package]\nname='shop'\nbuild='src/custom.entry'", false),
                ("[project]\nname='shop'\nbuild='src/custom.entry'", false),
                (
                    "[package]\nname='shop'\n[package.metadata]\npath='src/custom.entry'",
                    true,
                ),
            ],
        );
    }

    #[test]
    fn rust_string_methods_match_explicit_targets_to_saved_sources() {
        rust_method_sides(
            &[("src/main.rs", "mod receipt;")],
            "shop/Cargo.toml",
            &[
                ("[lib]\npath='../src/./main.rs'", true),
                ("[lib]\npath='../missing.rs'", false),
                ("[lib]\npath='../../src/main.rs'", false),
                ("[lib]\npath='/src/main.rs'", false),
            ],
        );
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_symlinked_crate_roots_and_consumers() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("src")).unwrap();
        fs::create_dir(dir.join("shared")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname='shop'\nedition='2024'",
        )
        .unwrap();
        let source = "fn f(s: String) { s.chars().count(); }";
        let consumer = format!("use core::fmt::Write; {source}");
        let main = "extern crate foreign as core; mod receipt;";
        fs::write(dir.join("shared/main.rs"), main).unwrap();
        fs::write(dir.join("src/main.rs"), "mod receipt;").unwrap();
        fs::write(dir.join("src/receipt.rs"), &consumer).unwrap();
        fs::write(dir.join("src/plain.rs"), source).unwrap();
        std::os::unix::fs::symlink("../notes", dir.join("src/notes.txt")).unwrap();
        let mut blobs = Blobs::default();
        let regular = rust_index(dir, &mut blobs);
        fs::remove_file(dir.join("src/main.rs")).unwrap();
        std::os::unix::fs::symlink("../shared/main.rs", dir.join("src/main.rs")).unwrap();
        let linked_root = rust_index(dir, &mut blobs);
        fs::remove_file(dir.join("src/main.rs")).unwrap();
        fs::write(dir.join("src/main.rs"), main).unwrap();
        fs::rename(dir.join("src/receipt.rs"), dir.join("shared/receipt.rs")).unwrap();
        std::os::unix::fs::symlink("../shared/receipt.rs", dir.join("src/receipt.rs")).unwrap();
        fs::remove_file(dir.join("shared/main.rs")).unwrap();
        let linked_consumer = rust_index(dir, &mut blobs);
        assert!(linked_root.symbols("src/main.rs").is_none());
        assert!(linked_consumer.symbols("src/receipt.rs").is_none());
        let keys = ["rust.str::chars", "rust.Iterator::count"];
        assert_eq!(rust_cards(&regular, "src/receipt.rs"), keys);
        assert!(rust_cards(&linked_root, "src/receipt.rs").is_empty());
        assert!(rust_cards(&linked_consumer, "shared/receipt.rs").is_empty());
        assert_eq!(rust_cards(&linked_root, "src/plain.rs"), keys);
        assert_eq!(rust_cards(&linked_consumer, "src/plain.rs"), keys);
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_linked_module_directories_on_each_side() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for folder in ["shop/src", "shared"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let source = "fn f(s: String) { s.chars().count(); }";
        let path = "shared/mod.rs";
        fs::write(dir.join(path), format!("use core::fmt::Write; {source}")).unwrap();
        fs::write(dir.join("shared/plain.rs"), source).unwrap();
        symlink("../../shared", dir.join("shop/src/receipt")).unwrap();
        let main = dir.join("shop/src/main.rs");
        let manifest = dir.join("shop/Cargo.toml");
        let package = "[package]\nname='shop'\nedition='2024'";
        fs::write(&manifest, package).unwrap();
        let mut blobs = Blobs::default();
        fs::write(&main, "mod receipt;").unwrap();
        let plain = rust_index(dir, &mut blobs);
        fs::write(&main, "extern crate foreign as core; mod receipt;").unwrap();
        let aliased = rust_index(dir, &mut blobs);
        fs::write(&main, "mod receipt;").unwrap();
        fs::write(&manifest, format!("{package}\n[dependencies]\ncore='1'")).unwrap();
        let renamed = rust_index(dir, &mut blobs);
        fs::write(&manifest, package).unwrap();
        let restored = rust_index(dir, &mut blobs);
        let keys = ["rust.str::chars", "rust.Iterator::count"];
        for index in [&restored, &plain] {
            assert_eq!(rust_cards(index, path), keys);
        }
        for index in [&renamed, &aliased] {
            assert!(rust_cards(index, path).is_empty());
            assert_eq!(rust_cards(index, "shared/plain.rs"), keys);
            assert!(index.symbols("shop/src/receipt/mod.rs").is_none());
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_directory_links_that_can_hide_cargo_roots() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let mut blobs = Blobs::default();
        let path = "receipt.rs";
        fs::write(
            dir.join(path),
            "use core::fmt::Write; fn f(s: String) { s.chars().count(); }",
        )
        .unwrap();
        fs::write(dir.join("plain.rs"), "fn f(s: &str) { s.chars().count(); }").unwrap();
        let keys = ["rust.str::chars", "rust.Iterator::count"];
        for (package, target) in [
            ("", "src"),
            ("shop", "src/bin"),
            ("shop", "src/bin/bill"),
            ("shop", "examples"),
            ("shop", "tests/receipts"),
            ("shop", "benches/size"),
        ] {
            let project = dir.join(package);
            let link = project.join(target);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            fs::write(
                project.join("Cargo.toml"),
                "[package]\nname='shop'\nedition='2024'",
            )
            .unwrap();
            assert_eq!(rust_cards(&rust_index(dir, &mut blobs), path), keys);
            // The target need not be in the saved tree. A crate root there
            // can import this same receipt file with a path attribute.
            std::os::unix::fs::symlink(root.path().join("unseen"), &link).unwrap();
            let linked = rust_index(dir, &mut blobs);
            fs::remove_file(link).unwrap();
            assert!(rust_cards(&linked, path).is_empty(), "{target}");
            assert_eq!(
                rust_cards(&linked, "plain.rs"),
                ["rust.str", "rust.str::chars", "rust.Iterator::count"]
            );
        }
        assert_eq!(rust_cards(&rust_index(dir, &mut blobs), path), keys);
    }

    #[test]
    fn rust_string_methods_check_gitlinks_in_saved_trees() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let git = |args: &[&str]| {
            let result = std::process::Command::new("git")
                .current_dir(dir)
                .env_clear()
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        git(&["init", "-q", "-b", "main"]);
        let package = "[package]\nname='shop'\nedition='2024'";
        fs::write(dir.join("Cargo.toml"), package).unwrap();
        let code = "fn f(s: String) { s.chars().count(); }";
        fs::write(dir.join("plain.rs"), code).unwrap();
        fs::write(
            dir.join("receipt.rs"),
            format!("use core::fmt::Write; {code}"),
        )
        .unwrap();
        git(&["add", "."]);
        let objects = tempfile::tempdir().unwrap();
        let reader =
            Reader::new(dir, Arc::new(DirectoryStore::new(objects.path()).unwrap())).unwrap();
        let save = |path: &str, id: &str| {
            // Record a real gitlink. Its commit isn't in the parent object database.
            git(&["update-index", "--add", "--cacheinfo", "160000", id, path]);
            git(&["commit", "-qm", "Save submodule"]);
            let shot = reader.snapshot("HEAD").unwrap();
            assert_eq!(shot.files()[path].mode, 0o160000);
            git(&["update-index", "--force-remove", path]);
            shot
        };

        let first = "1".repeat(40);
        let other = "2".repeat(40);
        let mut shots = vec![(save("vendor", &first), true, true)];
        // The gitlink can hide a manifest selecting receipt.rs directly,
        // or a dependency whose [lib] name differs from the saved key.
        for relation in [
            "[workspace]\nmembers=['components']",
            "[workspace]\nmembers=['comp*']",
            "[workspace]\nmembers=['components/kit']",
            "[dependencies]\nhelper={path='components'}",
            "[dependencies.other]\npackage='helper'\npath='components'",
            "[workspace.dependencies]\nhelper.path='components/kit'\n[dependencies]\nhelper.workspace=true",
        ] {
            fs::write(dir.join("Cargo.toml"), relation).unwrap();
            git(&["add", "Cargo.toml"]);
            shots.push((save("components", &first), false, false));
            shots.push((save("components", &other), false, false));
        }
        fs::write(dir.join("Cargo.toml"), package).unwrap();
        git(&["add", "Cargo.toml"]);
        for path in [
            "src",
            "src/bin",
            "src/bin/shop",
            "examples",
            "tests/shop",
            "benches",
        ] {
            shots.push((save(path, &first), false, true));
            shots.push((save(path, &other), false, true));
        }
        // An unseen src may contain lib.rs, or a crate root with #![no_std].
        for (manifest, plain) in [
            ("[package]\nname='std'", false),
            ("[package]\nname='std'\nautolib=false", true),
            ("[package]\nname='shop'\n[dependencies]\ncore='1'", false),
        ] {
            fs::write(dir.join("Cargo.toml"), manifest).unwrap();
            git(&["add", "Cargo.toml"]);
            shots.push((save("src", &first), false, plain));
        }
        // The module can point back out to receipt.rs with #[path].
        // Change only the visible alias, holding the gitlink fixed.
        fs::write(dir.join("Cargo.toml"), package).unwrap();
        git(&["add", "Cargo.toml"]);
        fs::create_dir(dir.join("src")).unwrap();
        for (alias, expected) in [
            ("", true),
            ("extern crate foreign as core;", false),
            ("extern crate foreign; use self::foreign as core;", false),
        ] {
            fs::write(dir.join("src/main.rs"), format!("{alias} mod bridge;")).unwrap();
            git(&["add", "src/main.rs"]);
            shots.push((save("src/bridge", &first), expected, true));
        }
        let keys = ["rust.str::chars", "rust.Iterator::count"];
        let mut blobs = Blobs::default();
        let mut previous: Option<Index> = None;
        for (shot, imported, plain) in shots.iter().chain(shots.iter().rev()) {
            let index = rust_snapshot(&reader, shot, &mut blobs);
            if let Some(other) = &previous {
                assert!(std::ptr::eq(
                    index.symbols("receipt.rs").unwrap(),
                    other.symbols("receipt.rs").unwrap()
                ));
            }
            for (path, show) in [("plain.rs", plain), ("receipt.rs", imported)] {
                assert_eq!(
                    rust_cards(&index, path),
                    if *show { &keys[..] } else { &[] },
                    "{path} {:?}",
                    shot.files()
                );
            }
            assert!(index.symbols("src/bridge/mod.rs").is_none());
            previous = Some(index);
        }
    }

    fn rust_cards(index: &Index, path: &str) -> Vec<&'static str> {
        let card = |answer| match answer {
            Answer::Outside { reference, .. } => reference,
            _ => None,
        };
        index
            .links(path)
            .filter_map(|link| {
                let reference = card(link.answer);
                assert_eq!(
                    reference,
                    card(index.lookup(path, link.span.line, link.span.columns[0]))
                );
                reference
            })
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_treat_a_linked_cargo_config_as_unread() {
        let root = tempfile::tempdir().unwrap();
        fs::write(
            root.path().join("receipt.rs"),
            "fn width(s: String) { s.chars().count(); }",
        )
        .unwrap();
        let mut blobs = Blobs::default();
        for name in [".other", ".cargo", ".cargo/config", ".cargo/config.toml"] {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink("../outside", &path).unwrap();
            let index = rust_index(root.path(), &mut blobs);
            let cards = rust_cards(&index, "receipt.rs");
            if name == ".other" {
                assert_eq!(cards, ["rust.str::chars", "rust.Iterator::count"]);
            } else {
                assert!(cards.is_empty(), "{name}");
            }
            fs::remove_file(path).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_treat_a_symlink_manifest_as_unread() {
        let root = tempfile::tempdir().unwrap();
        let shop = root.path().join("shop");
        fs::create_dir(&shop).unwrap();
        let package = "[package]\nname='shop'\n[[bin]]\nname='shop'\npath='../plain.rs'\n[lib]\n";
        fs::write(shop.join("Cargo.toml"), format!("{package}name='helper'")).unwrap();
        fs::write(shop.join("custom.toml"), format!("{package}name='std'")).unwrap();
        let code = "fn f(s: String) { s.chars().count(); }";
        fs::write(root.path().join("plain.rs"), code).unwrap();
        fs::write(shop.join("plain.rs"), code).unwrap();
        fs::write(
            root.path().join("consumer.rs"),
            format!("use core::fmt::Write; {code}"),
        )
        .unwrap();
        let mut blobs = Blobs::default();
        let regular = rust_index(root.path(), &mut blobs);
        assert_eq!(
            rust_cards(&regular, "plain.rs"),
            ["rust.str::chars", "rust.Iterator::count"]
        );
        // Changing just the link can give even the external binary a
        // replacement prelude. Never follow either link to find out.
        fs::rename(shop.join("Cargo.toml"), shop.join("ordinary.toml")).unwrap();
        for target in ["ordinary.toml", "custom.toml"] {
            std::os::unix::fs::symlink(target, shop.join("Cargo.toml")).unwrap();
            let index = rust_index(root.path(), &mut blobs);
            for path in ["consumer.rs", "shop/plain.rs", "plain.rs"] {
                assert!(rust_cards(&index, path).is_empty(), "{target}: {path}");
            }
            fs::remove_file(shop.join("Cargo.toml")).unwrap();
        }
    }

    #[test]
    fn rust_string_methods_check_dependency_names_for_the_current_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        fs::create_dir_all(root.path().join("shop/src")).unwrap();
        // Keep the local library visible when testing the scope of its rename.
        fs::create_dir_all(root.path().join("other/src")).unwrap();
        fs::write(
            root.path().join("other/Cargo.toml"),
            "[package]\nname='foreign'",
        )
        .unwrap();
        fs::write(root.path().join("other/src/lib.rs"), "pub mod fmt {}").unwrap();
        let path = "shop/src/receipt.rs";
        let code = "use core::fmt::Write;\nfn f(s: String) { s.chars().count(); }";
        fs::write(root.path().join(path), code).unwrap();
        fs::write(root.path().join("other.rs"), format!("{code}\n")).unwrap();
        let mut blobs = Blobs::default();
        let mut previous: Option<Index> = None;
        let renamed = "[dependencies]\ncore = { package = 'foreign', path = '../other' }";
        let custom = "#[path = \"../../other.rs\"] mod receipt;";
        for (deps, module, inside, outside) in [
            ("[dependencies]\nforeign = '1'", "", true, true),
            (renamed, "mod receipt;", false, true),
            (
                "[dependencies.std]\npackage = 'foreign'\nversion = '1'",
                "",
                false,
                true,
            ),
            (
                "[dependencies.alloc]\npackage = 'foreign'\nversion = '1'",
                "",
                true,
                true,
            ),
            (
                "[target.'cfg(unix)'.dev-dependencies.core]\npackage = 'foreign'\nversion = '1'",
                "",
                false,
                true,
            ),
            (
                "[workspace.dependencies]\ncore='1'\n[dependencies]\ncore.workspace = true",
                "",
                false,
                true,
            ),
            ("[package.metadata]\ncore = 'some text'", "", true, true),
            (renamed, custom, false, false),
            (
                "[dependencies]\ncore = '1'\n[[bin]]\npath = '../other.rs'",
                "",
                false,
                false,
            ),
            (
                "[dependencies]\ncore = '1'\n[lib]\npath = '../other.rs'",
                "",
                false,
                false,
            ),
            (
                "[dependencies]\ncore = '1'\n[lib]\npath = 'src/receipt.rs'",
                "",
                false,
                true,
            ),
            ("[dependencies]\nforeign = '1'", custom, true, true),
        ] {
            fs::write(root.path().join("shop/Cargo.toml"), deps).unwrap();
            fs::write(root.path().join("shop/src/main.rs"), module).unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            assert!(!index.incomplete);
            if let Some(other) = &previous {
                assert!(std::ptr::eq(
                    index.symbols(path).unwrap(),
                    other.symbols(path).unwrap()
                ));
            }
            for method in ["chars", "count"] {
                let column = code.lines().nth(1).unwrap().find(method).unwrap() as u32 + 1;
                for (file, expected) in [(path, inside), ("other.rs", outside)] {
                    assert_eq!(
                        matches!(
                            index.lookup(file, 2, column),
                            Answer::Outside {
                                reference: Some(_),
                                ..
                            }
                        ),
                        expected,
                        "{file} {deps} {module} {method}"
                    );
                }
            }
            previous = Some(index);
        }
    }

    #[test]
    fn an_unindexed_overload_cannot_turn_a_list_into_a_jump() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let call = "namespace N; partial class Widget { void Run(){ this.Print(3); } }";
        let column = call.find("Print").unwrap() as u32 + 1;
        fs::write(root.path().join("Run.cs"), call).unwrap();
        fs::write(
            root.path().join("Widget.cs"),
            "namespace N; partial class Widget { void Print(double x) {} }",
        )
        .unwrap();
        let mut more = b"namespace N; partial class Widget { void Print(int x) {} }".to_vec();
        let mut blobs = Blobs::default();
        for (size, capture_limit, skipped) in
            [(256, 512, 0), (256, 128, 1), ((1 << 20) + 1, 2 << 20, 1)]
        {
            more.resize(size, b'\n');
            fs::write(root.path().join("More.cs"), &more).unwrap();
            let reader = reader.clone().with_budgets(Budgets {
                file_bytes: capture_limit,
                ..Default::default()
            });
            let shot = reader.snapshot("WORKTREE").unwrap();
            assert_eq!(shot.files()["More.cs"].unavailable(), size > capture_limit);
            let index = RwLock::new(Index::default());
            let stats = blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            let answer = index.lookup("Run.cs", 1, column);
            let Answer::Matches { targets, .. } = &answer else {
                panic!("expected overload candidates for {size} bytes, got {answer:?}");
            };
            assert_eq!(targets.len(), 2 - skipped);
            assert_eq!(stats.skipped, skipped);
            assert_eq!(index.incomplete, skipped != 0);
            if skipped != 0 {
                assert!(matches!(
                    answer,
                    Answer::Matches {
                        badge: Badge::BestMatches,
                        ..
                    }
                ));
            }
        }
    }
}
