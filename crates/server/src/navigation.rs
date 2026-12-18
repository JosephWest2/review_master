//! Batch loader for a review side or a standalone snapshot. Never materialize a checkout.
mod rust_sources;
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

const NAMED_TARGETS: [(&str, &str); 4] = [
    ("bin", "src/bin"),
    ("example", "examples"),
    ("test", "tests"),
    ("bench", "benches"),
];

fn automatic_target(relative: &str, directory: bool) -> bool {
    let targets = |dir: &str| NAMED_TARGETS.iter().any(|&(_, folder)| folder == dir);
    let within = |dir: &str| dir.rsplit_once('/').is_some_and(|(p, _)| targets(p));
    if directory {
        relative == "src" || targets(relative) || within(relative)
    } else {
        matches!(relative, "src/lib.rs" | "src/main.rs" | "build.rs")
            || relative.rsplit_once('/').is_some_and(|(dir, file)| {
                targets(dir) && file.ends_with(".rs") || within(dir) && file == "main.rs"
            })
    }
}

// An automatic target can belong to more than one package, e.g.
// examples/src/main.rs. A link can also stand for a whole target directory.
fn target_owners<'a>(
    snapshot: &'a Snapshot,
    path: &'a str,
    directory: bool,
) -> impl Iterator<Item = &'a str> {
    std::iter::once(0)
        .chain(path.rmatch_indices('/').take(4).map(|(i, _)| i + 1))
        .filter_map(move |i| {
            let (prefix, relative) = path.split_at(i);
            automatic_target(relative, directory)
                .then(|| saved_manifest(snapshot, prefix.trim_end_matches('/')))?
        })
}

fn linked_cargo_target(snapshot: &Snapshot, path: &str) -> bool {
    target_owners(snapshot, path, true).next().is_some()
}

fn cargo_targets(
    manifest: &toml::Table,
) -> impl Iterator<Item = (Option<&'static str>, &toml::Value)> {
    let lib = manifest.get("lib").map(|lib| (None, lib));
    lib.into_iter()
        .chain(NAMED_TARGETS.into_iter().flat_map(|(kind, folder)| {
            manifest
                .get(kind)
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .map(move |t| (Some(folder), t))
        }))
}

fn modern_edition(value: &toml::Value) -> bool {
    matches!(value.as_str(), Some("2018" | "2021" | "2024"))
}

// A target can override the package edition even on a conventional path.
// Without choosing a target we need every override to agree on path rules.
fn modern_targets(manifest: &toml::Table) -> bool {
    cargo_targets(manifest).all(|(_, t)| t.get("edition").is_none_or(modern_edition))
}

// A declared target is required even when automatic discovery is off.
// Its conventional paths are alternatives, not separate missing callers.
fn target_paths(
    folder: Option<&str>,
    target: &toml::Value,
    package: Option<&toml::Value>,
) -> Option<Vec<String>> {
    if let Some(path) = local_path(target) {
        return Some(vec![path.into()]);
    }
    let Some(folder) = folder else {
        return Some(vec!["src/lib.rs".into()]);
    };
    Some(named_paths(folder, target.get("name")?.as_str()?, package))
}

fn named_paths(folder: &str, name: &str, package: Option<&toml::Value>) -> Vec<String> {
    let package_bin =
        folder == "src/bin" && package.and_then(|p| p.get("name")?.as_str()) == Some(name);
    // In 2015 a hidden src/main.rs can take precedence over a
    // visible same-named bin. The package edition controls discovery.
    if package_bin
        && !package
            .and_then(|p| p.get("edition"))
            .is_some_and(modern_edition)
    {
        return vec!["src/main.rs".into()];
    }
    let mut paths = vec![
        format!("{folder}/{name}.rs"),
        format!("{folder}/{name}/main.rs"),
    ];
    if package_bin {
        paths.push("src/main.rs".into());
    }
    paths
}

// A default-run name also identifies a required binary when Cargo
// discovers it automatically. An explicit bin owns its path, so it
// cannot account for a different implicit program with the same file name.
fn default_run_paths(
    snapshot: &Snapshot,
    dir: &str,
    manifest: &toml::Table,
    package: Option<&toml::Value>,
) -> Option<Vec<String>> {
    let name = package?.get("default-run")?.as_str()?;
    let mut paths = named_paths("src/bin", name, package);
    for bin in manifest
        .get("bin")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
    {
        if bin.get("name").and_then(toml::Value::as_str) == Some(name) {
            // The declared target already supplies its own alternatives.
            return None;
        }
        if let Some(used) = local_path(bin).and_then(|path| cargo_path(snapshot, dir, path)) {
            paths.retain(|path| cargo_path(snapshot, dir, path).as_ref() != Some(&used));
        }
    }
    Some(paths)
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

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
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
    named: HashSet<&'a str>,
    expanded: Vec<&'a str>,
    excluded: HashSet<String>,
    // Only a dependency can also name a local package.
    fields: HashMap<WorkspaceField, Option<&'a str>>,
}

impl<'a> Workspace<'a> {
    fn members(&self) -> impl Iterator<Item = &'a str> {
        self.named
            .iter()
            .chain(&self.expanded)
            .copied()
            .filter(|dir| !self.excludes(dir))
    }

    // A literal member takes precedence over an excluded directory.
    // Pattern matches and implicit path dependencies still honor it.
    fn excludes(&self, dir: &str) -> bool {
        !self.named.contains(dir) && cargo_ancestors(dir).any(|d| self.excluded.contains(d))
    }
}

#[derive(Default)]
struct CargoPackage<'a> {
    workspace: Option<&'a str>,
    inherited: Vec<WorkspaceField>,
    paths: Vec<&'a str>,
    // Unlike a direct path dependency, a patch doesn't establish membership.
    patches: Vec<&'a str>,
    nonlocal: bool,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct CargoConfig<'a> {
    owner: &'a str,
    path: &'a str,
    base: Option<&'a str>,
}

#[derive(Default)]
struct CargoManifests<'a> {
    editions: HashMap<&'a str, bool>,
    workspaces: HashMap<&'a str, Workspace<'a>>,
    packages: HashMap<&'a str, CargoPackage<'a>>,
    targets: Vec<(&'a str, Vec<String>)>,
    target_bytes: usize,
    configs: Vec<CargoConfig<'a>>,
    queued: HashSet<CargoConfig<'a>>,
    overrides: HashMap<&'a str, Vec<&'a str>>,
    // An unchecked settings file may select a local provider anywhere.
    unread_configs: HashSet<&'a str>,
    // `paths` and unknown settings can replace even a path dependency.
    redirects: HashSet<&'a str>,
    replacements: HashSet<&'a str>,
    glob_budget: usize,
    unseen: bool,
}

impl<'a> CargoManifests<'a> {
    // A source can be selected directly, through a chain of replace-with
    // entries, or in a different included file. A saved directory listing
    // can't prove which package versions (or ignored files) Cargo found.
    fn config(
        &mut self,
        snapshot: &'a Snapshot,
        CargoConfig { owner, path, base }: CargoConfig<'a>,
        table: &toml::Table,
    ) -> Option<()> {
        if let Some(sources) = table.get("source") {
            for (name, source) in sources.as_table()? {
                if source.get("replace-with").is_some()
                    || name == "crates-io"
                        && (source.get("directory").is_some()
                            || source.get("local-registry").is_some())
                {
                    self.replacements.insert(owner);
                    break;
                }
            }
        }
        if let Some(includes) = table.get("include") {
            // Unlike overrides, includes are relative to the file itself.
            let dir = directory(path);
            for include in includes.as_array()? {
                let relative = include.as_str().or_else(|| local_path(include))?;
                let Some((key, _)) = cargo_path(snapshot, dir, relative)
                    .and_then(|file| snapshot.files().get_key_value(&file))
                    .filter(|(_, entry)| {
                        matches!(entry.mode, 0o100644 | 0o100755)
                            && !entry.unavailable()
                            && entry.size <= 1 << 20
                    })
                else {
                    // Even an optional include can be absent. Later siblings
                    // may still identify packages built with these settings.
                    self.unread_configs.insert(owner);
                    continue;
                };
                // Override paths are based one directory above the config
                // file, before normalizing "..". Its saved name can lose
                // that directory, even for another include beside it.
                let base = match relative
                    .rsplit('/')
                    .filter(|p| !matches!(*p, "" | "."))
                    .nth(1)
                {
                    None => base,
                    Some("..") => None,
                    Some(_) => Some(directory(directory(key))),
                };
                let config = CargoConfig {
                    owner,
                    path: key,
                    base,
                };
                if !self.queued.contains(&config) {
                    if self.queued.len() >= 128 {
                        return None;
                    }
                    self.queued.insert(config);
                    self.configs.push(config);
                }
            }
        }
        Some(())
    }

    fn check_configs(
        &mut self,
        reader: &Reader,
        snapshot: &'a Snapshot,
        cancel: impl Fn() -> bool,
    ) -> anyhow::Result<()> {
        let mut budget = 4 << 20;
        while let Some(next) = self.configs.pop() {
            let CargoConfig { owner, path, base } = next;
            if cancel() {
                break;
            }
            let size = snapshot.files()[path].size;
            if size > budget {
                self.unread_configs.insert(owner);
                continue;
            }
            budget -= size;
            let bytes = reader.contents(snapshot, &[path])?.pop().flatten();
            let Some(config) = bytes
                .as_deref()
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|text| text.parse::<toml::Table>().ok())
            else {
                self.unread_configs.insert(owner);
                continue;
            };
            // An unknown setting must not hide another provider in the
            // same file or any of the remaining includes.
            if self.config(snapshot, next, &config).is_none() {
                self.unread_configs.insert(owner);
            }
            if !["paths", "patch", "replace"]
                .iter()
                .any(|k| config.contains_key(*k))
            {
                continue;
            }
            let Some(base) = base else {
                self.unread_configs.insert(owner);
                continue;
            };
            if self
                .record_packages(snapshot, base, &config, Some(owner))
                .is_none()
            {
                self.redirects.insert(owner);
            }
        }
        Ok(())
    }

    fn enclosing_package(&self, dir: &str) -> Option<&'a str> {
        cargo_ancestors(dir)
            .filter_map(|d| self.packages.get_key_value(d).map(|(owner, _)| *owner))
            .last()
    }

    fn package(&self, dir: &'a str) -> &'a str {
        self.enclosing_package(dir).unwrap_or(dir)
    }

    // A configuration also applies while building local dependencies of
    // its consumer, including dependencies outside the package directory.
    fn redirected(&self) -> HashSet<&'a str> {
        let mut result = HashSet::new();
        for (owners, paths, mut unchecked) in [
            (&self.redirects, true, false),
            (&self.replacements, false, false),
            (&self.unread_configs, true, true),
        ] {
            if owners.is_empty() {
                continue;
            }
            let roots: HashSet<_> = owners.iter().map(|dir| self.package(dir)).collect();
            // Overrides are relative to the declaring file but applied to
            // the build using the outer configuration. Expand each set once,
            // even if several workspace members can select the same patch.
            let mut overrides = HashMap::<_, Vec<_>>::new();
            for (&dir, locals) in &self.overrides {
                overrides
                    .entry(self.package(dir))
                    .or_default()
                    .extend(locals.iter().copied());
            }
            // A descendant's manifest can't account for an ignored parent
            // package. The saved settings can be the only trace of that build.
            result.extend(
                roots
                    .iter()
                    .copied()
                    .filter(|dir| !self.packages.contains_key(dir)),
            );
            // Each package inheriting these settings can start the build,
            // even when its workspace is outside the settings directory.
            let inherits = |dir: &str| cargo_ancestors(dir).any(|d| roots.contains(d));
            let mut pending = Vec::from_iter(roots.iter().copied());
            pending.extend(self.packages.keys().copied().filter(|dir| inherits(dir)));
            let mut seen = HashSet::new();
            while let Some(dir) = pending.pop() {
                if !seen.insert(dir) {
                    continue;
                }
                // Only a build with dependencies can select a provider.
                // If its settings hid the provider list, check all possible
                // providers' dependencies once, including inherited ones.
                if unchecked
                    && self.packages.get(dir).is_none_or(|p| {
                        p.nonlocal
                            || !p.paths.is_empty()
                            || p.inherited
                                .iter()
                                .any(|f| matches!(f, WorkspaceField::Dependency(_)))
                    })
                {
                    unchecked = false;
                    pending.extend(self.packages.keys().copied());
                }
                for scope in cargo_ancestors(dir) {
                    if let Some(locals) = overrides.remove(scope) {
                        pending.extend(locals);
                    }
                }
                if let Some(workspace) = self.workspaces.get(dir) {
                    pending.extend(workspace.members());
                }
                if let Some(package) = self.packages.get(dir) {
                    if package.nonlocal || paths && !package.paths.is_empty() {
                        result.insert(dir);
                    }
                    pending.extend(&package.patches);
                    pending.extend(&package.paths);
                    if let Some(root) = self.workspace_root(dir, package)
                        && let Some(workspace) = self.workspaces.get(root)
                    {
                        // From a member Cargo can select a sibling with -p.
                        if inherits(dir) && !workspace.excludes(dir) {
                            pending.push(root);
                        }
                        for field in &package.inherited {
                            if let WorkspaceField::Dependency(_) = field {
                                let path = workspace.fields.get(field).copied().flatten();
                                if paths || path.is_none() {
                                    result.insert(dir);
                                }
                                pending.extend(path);
                            }
                        }
                    }
                }
            }
        }
        result
    }

    fn workspace_root(&self, dir: &'a str, package: &CargoPackage<'a>) -> Option<&'a str> {
        package.workspace.or_else(|| {
            cargo_ancestors(dir)
                .filter(|d| self.workspaces.contains_key(d))
                .last()
        })
    }

    // Check simple member patterns such as crates/* against direct children
    // in the saved tree. More complex globs or exhausting the shared scan
    // budget leave the possible packages unknown.
    fn collect_member(
        &mut self,
        snapshot: &'a Snapshot,
        dir: &str,
        member: &str,
        workspace: &mut Workspace<'a>,
    ) -> Option<()> {
        let path = cargo_path(snapshot, dir, member)?;
        if !member.contains(['*', '?', '[']) {
            workspace.named.insert(saved_manifest(snapshot, &path)?);
            return Some(());
        }
        let (prefix, suffix) = path.rsplit_once('*')?;
        if member.contains(['?', '[']) || member.matches('*').count() != 1 || suffix.contains('/') {
            return None;
        }
        let members = &mut workspace.expanded;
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
        config: Option<&'a str>,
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
        let mut member = CargoPackage::default();
        let mut complete = true;
        for path in patches
            .chain(manifest.get("replace").and_then(toml::Value::as_table))
            .flat_map(toml::Table::values)
            .filter_map(local_path)
            .chain(
                config
                    .into_iter()
                    .flat_map(|_| cargo_paths(manifest, "paths")),
            )
        {
            match saved(path) {
                Some(path) => member.patches.push(path),
                None => complete = false,
            }
        }
        if let Some(owner) = config {
            if !member.patches.is_empty() {
                self.overrides
                    .entry(owner)
                    .or_default()
                    .extend(member.patches);
            }
            return complete.then_some(());
        }
        complete.then_some(())?;
        if let Some(workspace) = manifest.get("workspace").and_then(toml::Value::as_table) {
            let mut root = Workspace::default();
            for path in cargo_paths(workspace, "members") {
                self.collect_member(snapshot, dir, path, &mut root)?;
            }
            // Default members must be visible but cannot establish membership.
            for path in cargo_paths(workspace, "default-members") {
                self.collect_member(snapshot, dir, path, &mut Workspace::default())?;
            }
            root.excluded = cargo_paths(workspace, "exclude")
                // Exclusions match directory prefixes. Collapsing ".." for
                // a saved lookup can invent a match for a sibling workspace.
                .filter(|path| !path.split('/').any(|part| part == ".."))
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
            } else if !inherited(dep) {
                member.nonlocal = true;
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
            pending.extend(workspace.members());
            while let Some(dir) = pending.pop() {
                let Some(package) = self.packages.get(dir) else {
                    continue;
                };
                if self.workspace_root(dir, package) != Some(root)
                    || workspace.excludes(dir)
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
        manifest: Option<&toml::Table>,
    ) {
        let Some(manifest) = manifest else {
            self.unseen = true;
            return;
        };
        let config = !path.ends_with("Cargo.toml");
        let mut dir = directory(path);
        if config {
            // Cargo resolves .cargo/config[.toml] paths from the parent of .cargo.
            dir = directory(dir);
        }
        // Losing prelude evidence must not hide source edges from later
        // custom targets, including targets in this very manifest.
        if !self.unseen
            && self
                .record_packages(snapshot, dir, manifest, config.then_some(dir))
                .is_none()
        {
            self.unseen = true;
        }
        if config {
            if self.unseen {
                return;
            }
            let initial = CargoConfig {
                owner: dir,
                path,
                base: Some(dir),
            };
            if self.config(snapshot, initial, manifest).is_none() {
                self.unread_configs.insert(dir);
            }
            return;
        }
        let package = manifest.get("package").or_else(|| manifest.get("project"));
        let mut external = false;
        let build = package.and_then(|p| p.get("build")).and_then(|v| match v {
            toml::Value::Boolean(true) => Some("build.rs"),
            _ => v.as_str(),
        });
        let declared = cargo_targets(manifest)
            .filter_map(|(folder, target)| target_paths(folder, target, package));
        for paths in build
            .into_iter()
            .map(|p| vec![p.to_owned()])
            .chain(declared)
            .chain(default_run_paths(snapshot, dir, manifest, package))
        {
            // Bound the alternatives retained until all manifests and link
            // text are available, before resolving them on the same budget.
            self.target_bytes += size_of::<(&str, Vec<String>)>();
            for path in &paths {
                self.target_bytes += dir.len() + path.len() + size_of::<String>();
            }
            if self.target_bytes > rust_sources::PATH_BYTES {
                index.write().unwrap().rust_source_gap(None);
                self.unseen = true;
                return;
            }
            let regular = paths
                .iter()
                .filter(|p| {
                    Grammar::detect(p, "") == Some(Grammar::Rust)
                        && cargo_path(snapshot, dir, p)
                            .and_then(|p| snapshot.files().get(&p))
                            .is_some_and(|e| {
                                !e.unavailable() && matches!(e.mode, 0o100644 | 0o100755)
                            })
                })
                .count();
            let custom = regular != 1;
            if custom {
                // The root can hide an alias, but the manifest still tells
                // us whether Cargo can replace the implicit prelude.
                index.write().unwrap().mark_unseen_rust_root();
            }
            if custom || paths.iter().any(|p| p.split('/').any(|part| part == "..")) {
                external = true;
            }
            // Even a regular target below this manifest can also belong
            // to a nearer package. Resolve it after seeing both manifests.
            self.targets.push((dir, paths));
        }

        if self.unseen {
            return;
        }
        if let Some(package) = package {
            let modern =
                package.get("edition").is_some_and(modern_edition) && modern_targets(manifest);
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
            dependency_tables(manifest).any(|t| t.contains_key(name))
        });
    }
}

fn cargo_manifest(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

// A target path or the edition can invalidate a conventional module walk.
// Read only saved files, using the same size limit as the source parser.
fn rust_package(
    index: &RwLock<Index>,
    snapshot: &Snapshot,
    path: &str,
    manifest: Option<&toml::Table>,
    targets: &mut Vec<String>,
    target_dirs: &mut HashSet<String>,
) -> usize {
    let Some(manifest) = manifest else {
        index.write().unwrap().rust_source_gap(None);
        return 0;
    };
    let Some(package) = manifest.get("package").or_else(|| manifest.get("project")) else {
        return 0;
    };
    let text = |key: &str| package.get(key)?.as_str();
    let disabled = |key: &str| package.get(key).and_then(toml::Value::as_bool) == Some(false);
    let sibling = |name: &str| format!("{}{name}", path.strip_suffix("Cargo.toml").unwrap());
    let build = text("build").filter(|p| *p != "build.rs");
    if build.is_none() && !disabled("build") {
        let script = sibling("build.rs");
        if snapshot.files().contains_key(&script) {
            targets.push(script);
        }
    }
    // A pathless target also uses the conventional layout when automatic
    // discovery is disabled. Explicit paths are handled below.
    for (kind, dir) in [
        ("example", "examples"),
        ("test", "tests"),
        ("bench", "benches"),
    ] {
        if !disabled(&format!("auto{dir}"))
            || manifest
                .get(kind)
                .and_then(toml::Value::as_array)
                .is_some_and(|targets| targets.iter().any(|t| t.get("path").is_none()))
        {
            target_dirs.insert(sibling(dir));
        }
    }
    if !disabled("autobins") {
        target_dirs.insert(sibling("src/bin"));
    } else {
        // An explicit bin without a path still selects its namesake.
        for bin in manifest
            .get("bin")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            if bin.get("path").is_none()
                && let Some(name) = bin.get("name").and_then(toml::Value::as_str)
            {
                for path in [
                    format!("src/bin/{name}.rs"),
                    format!("src/bin/{name}/main.rs"),
                ] {
                    let path = sibling(&path);
                    if snapshot.files().contains_key(&path) {
                        targets.push(path);
                    }
                }
            }
        }
    }
    let lib = manifest.get("lib");
    let implicit_disabled = lib.is_none() && disabled("autolib");
    let library = if implicit_disabled && snapshot.files().contains_key(&sibling("src/lib.rs")) {
        // An unused src/lib.rs must not establish a crate root.
        Some("src/lib.rs")
    } else {
        lib.and_then(|l| l.get("path")?.as_str())
            .filter(|p| *p != "src/lib.rs")
    };
    let library_name = lib
        .and_then(|l| l.get("name")?.as_str())
        .or_else(|| text("name"));
    let mut others = Vec::new();
    for target in ["bin", "example", "test", "bench"]
        .into_iter()
        .filter_map(|kind| manifest.get(kind)?.as_array())
        .flatten()
        .filter_map(|target| target.get("path")?.as_str())
        .filter(|p| *p != "src/main.rs")
    {
        // Keep explicit targets under src/bin local to their modules.
        // Noncanonical paths still take the general custom-target path.
        if target.starts_with("src/bin/") {
            let path = sibling(target);
            if snapshot.files().contains_key(&path) {
                targets.push(path);
                continue;
            }
        }
        others.push(target);
    }
    let dependencies = manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
        // An optional package may be inactive while another dependency
        // supplies a library under exactly this name.
        .filter(|(_, dep)| dep.get("optional").and_then(toml::Value::as_bool) != Some(true))
        .filter_map(|(name, dep)| {
            Some((
                name.as_str(),
                dep.get("path")?.as_str()?,
                dep.get("package").is_some(),
            ))
        });
    index.write().unwrap().rust_package(
        path,
        text("edition").filter(|_| modern_targets(manifest)),
        library,
        library_name,
        build.into_iter().chain(others),
        dependencies,
    )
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
        let mut skipped_sources = Vec::new();
        let mut targets = Vec::new();
        let mut target_dirs = HashSet::new();
        let mut cargo = CargoManifests {
            // Allow a full scan for members and default-members combined
            // without multiplying snapshot size by the number of patterns.
            glob_budget: 2 * snapshot.files().len(),
            ..Default::default()
        };
        let mut linked_paths = false;
        let mut sources = rust_sources::Sources::default();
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
                    if cargo_manifest(path)
                        || regular && Grammar::detect(path, "") == Some(Grammar::Rust)
                    {
                        index.write().unwrap().rust_source_gap(None);
                    }
                    let linked = linked_directory(e.mode);
                    if linked {
                        sources.links.push(path);
                    }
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
                        skipped_sources.push(path.as_str());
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
                    let manifest = bytes
                        .as_deref()
                        .and_then(|bytes| std::str::from_utf8(bytes).ok())
                        .and_then(|text| text.parse::<toml::Table>().ok());
                    cargo.record(index, snapshot, path, manifest.as_ref());
                    if cargo_manifest(path) {
                        stats.estimated_bytes += rust_package(
                            index,
                            snapshot,
                            path,
                            manifest.as_ref(),
                            &mut targets,
                            &mut target_dirs,
                        );
                    }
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
                        if Grammar::detect(path, "") == Some(Grammar::Rust) {
                            index.write().unwrap().rust_source_gap(data[i].as_deref());
                        }
                        stats.skipped += 1;
                        skipped_sources.push(path);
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
                if symbols.grammar() == Grammar::Rust {
                    sources.has_rust = true;
                    sources
                        .automatic
                        .extend(target_owners(snapshot, path, false).map(|dir| (dir, path)));
                }
                if symbols.has_rust_sources() {
                    sources.callers.push(path);
                }
                index
                    .write()
                    .unwrap()
                    .insert(path.into(), symbols, changed.contains(path));
            }
        }
        cargo.check_configs(reader, snapshot, &cancel)?;
        let includes = sources.collect(reader, snapshot, index, &cargo, &cancel)?;
        stats.estimated_bytes +=
            includes.estimated_bytes() + index.read().unwrap().rust_redirect_bytes();
        if cancel() || stats.estimated_bytes > MAX_COST {
            stats.limited = true;
            return Ok(stats);
        }
        let unseen_package = cargo.has_unseen_package();
        let mut index = index.write().unwrap();
        if unseen_package {
            // An unread package can supply a sibling's library or select a
            // binary anywhere in the snapshot, even if a consumer renames it.
            index.add_rust_dependencies("", |_| true);
        }
        index.finish_rust_imports(
            linked_paths,
            |dir| modern_rust_paths(&cargo.editions, dir),
            includes,
        );
        for target in targets {
            stats.estimated_bytes += index.rust_auto_target(&target);
        }
        // Check both examples/name.rs and examples/name/main.rs (likewise
        // tests, benches and src/bin). Scan once, even for nested Cargo packages.
        if !target_dirs.is_empty() {
            for path in snapshot.files().keys() {
                let Some((dir, file)) = path.rsplit_once('/') else {
                    continue;
                };
                if file.ends_with(".rs") && target_dirs.contains(dir)
                    || file == "main.rs"
                        && dir
                            .rsplit_once('/')
                            .is_some_and(|(parent, _)| target_dirs.contains(parent))
                {
                    stats.estimated_bytes += index.rust_auto_target(path);
                }
            }
        }
        index.incomplete = snapshot.omitted_count() > 0 || stats.skipped != 0;
        if index.incomplete && snapshot.omitted_count() == 0 {
            index.finish_rust_sources(&skipped_sources);
        }
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_git::{Budgets, DirectoryStore};
    use rvw_intelligence::navigation::{Answer, Badge};
    use std::fs;

    fn rust_answer(files: &[(&str, &str)], path: &str, expected: Option<&str>) -> Vec<String> {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        for (file, src) in files {
            let name = root.path().join(file);
            fs::create_dir_all(name.parent().unwrap()).unwrap();
            fs::write(name, src).unwrap();
        }
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let index = RwLock::new(Index::default());
        let stats = Blobs::default()
            .build(
                &reader,
                &reader.snapshot("WORKTREE").unwrap(),
                &HashSet::new(),
                &index,
                || false,
            )
            .unwrap();
        assert!(!stats.limited);
        assert_eq!(
            stats.skipped,
            files.iter().filter(|(_, src)| src.contains('\0')).count()
        );
        let index = index.into_inner().unwrap();
        let call = files.iter().find(|(p, _)| *p == path).unwrap().1;
        check_rust_answer(&index, path, call, expected)
    }

    fn check_rust_answer(
        index: &Index,
        path: &str,
        call: &str,
        expected: Option<&str>,
    ) -> Vec<String> {
        let column = call.find(".respond").unwrap() as u32 + 2;
        let link = index
            .links(path)
            .find(|l| l.span.columns[0] == column)
            .unwrap();
        let lookup = index.lookup(path, 1, column);
        if let Some(expected) = expected {
            for answer in [link.answer, lookup] {
                assert!(
                    matches!(answer, Answer::Jump { ref target, .. } if target.path == expected),
                    "{answer:?}"
                );
            }
            vec![expected.to_owned()]
        } else {
            assert!(matches!(link.answer, Answer::NameOnly), "{:?}", link.answer);
            let Answer::Matches {
                badge: Badge::BestMatches,
                targets,
                ..
            } = lookup
            else {
                panic!("{lookup:?}");
            };
            targets.into_iter().map(|t| t.path.to_owned()).collect()
        }
    }

    #[test]
    fn cargo_targets_can_change_which_crate_owns_a_module() {
        let caller = "src/caller.rs";
        for (target, expected) in [
            ("[lib]\npath='src/root.rs'", None),
            ("[[bin]]\nname='second'\npath='src/root.rs'", None),
            ("build='src/root.rs'", None),
            (
                "[[example]]\nname='tool'\npath='examples/tool.rs'",
                Some("src/lib.rs"),
            ),
        ] {
            let manifest =
                format!("[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{target}");
            rust_answer(
                &[
                    ("Cargo.toml", &manifest),
                    (
                        "src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (
                        "src/root.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                    ),
                    ("examples/tool.rs", "fn main() {}"),
                    (caller, "fn call(x: &crate::A) { x.respond(); }"),
                ],
                caller,
                expected,
            );
        }
    }

    const BINARY_MODULE: &str = "pub struct A; pub struct B; \
        impl B { pub fn respond(&self) -> bool { true } } \
        impl std::ops::Deref for A { type Target = B; fn deref(&self) -> &B { &B } } \
        pub fn check(x: &A) { let _ = x.respond(); } pub fn main() { check(&A); }";

    #[test]
    fn binary_module_can_have_a_library_only_impl() {
        for (caller, owner) in [
            ("src/bin/tool.rs", "bin::tool"),
            ("src/bin/tool/main.rs", "bin::tool::main"),
        ] {
            let lib =
                format!("pub mod bin; impl {owner}::A {{ pub fn respond(&self) -> u8 {{ 1 }} }}");
            for (settings, shared) in [
                ("".to_owned(), true),
                ("autobins=false".to_owned(), false),
                ("autobins=false\n[[bin]]\nname='tool'".to_owned(), true),
                (
                    format!("autobins=false\n[[bin]]\nname='other'\npath='{caller}'"),
                    true,
                ),
            ] {
                let manifest =
                    format!("[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{settings}");
                let mut files = vec![
                    ("Cargo.toml", manifest.as_str()),
                    ("src/lib.rs", lib.as_str()),
                    ("src/bin.rs", "pub mod tool;"),
                    (caller, BINARY_MODULE),
                ];
                if caller.ends_with("/main.rs") {
                    files.push(("src/bin/tool/mod.rs", "pub mod main;"));
                }
                for extra in [None, Some(("other/src/skip.rs", "\0"))] {
                    files.extend(extra);
                    let paths = rust_answer(&files, caller, (!shared).then_some("src/lib.rs"));
                    if shared {
                        assert_eq!(paths, ["src/lib.rs", caller]);
                    }
                }
            }
        }
    }

    #[test]
    fn a_binary_can_also_share_a_child_module_with_the_library() {
        let caller = "src/bin/tool/shared.rs";
        for (module, direct) in [
            ("pub mod shared; fn main() {}", false),
            ("fn main() {}", true),
        ] {
            let mut files = vec![
                (
                    "Cargo.toml",
                    "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                ),
                (
                    "src/lib.rs",
                    "pub mod bin; impl bin::tool::shared::A { pub fn respond(&self) -> u8 { 1 } }",
                ),
                ("src/bin.rs", "pub mod tool;"),
                ("src/bin/tool/mod.rs", "pub mod shared;"),
                ("src/bin/tool/main.rs", module),
                (caller, BINARY_MODULE),
            ];
            let paths = rust_answer(&files, caller, direct.then_some("src/lib.rs"));
            if !direct {
                assert_eq!(paths, ["src/lib.rs", caller]);
            }
            let local = BINARY_MODULE
                .replace("x: &A", "x: &B")
                .replace("check(&A)", "check(&B)");
            files.last_mut().unwrap().1 = &local;
            rust_answer(&files, caller, Some(caller));
        }
    }

    #[test]
    fn cargo_auto_targets_can_own_a_nested_src_tree() {
        for (kind, table) in [
            ("examples", "example"),
            ("tests", "test"),
            ("benches", "bench"),
        ] {
            let dir = format!("pkg/{kind}/demo/src");
            let caller = format!("{dir}/caller.rs");
            let lib = format!("{dir}/lib.rs");
            let inner = format!("pkg/{kind}/demo/Cargo.toml");
            let module_file = format!("{dir}/mod.rs");
            let other = format!("{dir}/lib/caller.rs");
            for (target, module, settings, direct) in [
                (
                    "demo/main.rs",
                    "mod src { pub mod caller; pub mod lib; }",
                    "",
                    false,
                ),
                ("demo/main.rs", "mod r#src;", "", false),
                (
                    "run.rs",
                    "mod demo { pub mod src { pub mod caller; } }",
                    "",
                    false,
                ),
                ("demo/main.rs", "mod other;", "", true),
                ("demo/main.rs", "mod src;", "off", true),
                ("demo/main.rs", "mod src;", "named", false),
            ] {
                let target = format!("pkg/{kind}/{target}");
                let mut manifest =
                    "[package]\nname='pkg'\nversion='0.1.0'\nedition='2024'".to_owned();
                if !settings.is_empty() {
                    manifest.push_str(&format!("\nauto{kind}=false"));
                }
                if settings == "named" {
                    manifest.push_str(&format!("\n[[{table}]]\nname='demo'"));
                }
                let source = format!(
                    "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {module} fn main() {{}}"
                );
                let mut files = vec![
                    ("pkg/Cargo.toml", manifest.as_str()),
                    ("pkg/src/lib.rs", ""),
                    (&target, &source),
                    (
                        &lib,
                        "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (&module_file, "pub mod caller;"),
                    (&other, "pub fn unrelated() {}"),
                    (&caller, "pub fn check(x: &crate::A) { x.respond(); }"),
                ];
                for extra in [
                    None,
                    Some((
                        inner.as_str(),
                        "[package]\nname='inner'\nversion='0.1.0'\nedition='2024'",
                    )),
                    Some(("other/src/skip.rs", "\0")),
                ] {
                    files.extend(extra);
                    let paths = rust_answer(&files, &caller, direct.then_some(&lib));
                    if !direct {
                        assert_eq!(paths, [lib.as_str(), target.as_str()]);
                    }
                }
            }
        }
    }

    #[test]
    fn repository_roots_can_own_nested_sources() {
        for root in ["lib.rs", "main.rs"] {
            for (module, direct) in [
                (
                    "pub mod demo { pub mod src { pub mod caller; pub mod lib; } }",
                    false,
                ),
                ("pub mod r#demo;", false),
                ("pub mod other;", true),
            ] {
                let src = format!(
                    "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {module} fn main() {{}}"
                );
                let lib = "demo/src/lib.rs";
                let caller = "demo/src/caller.rs";
                let paths = rust_answer(
                    &[
                        (root, &src),
                        ("demo.rs", "pub mod src { pub mod caller; pub mod lib; }"),
                        ("other.rs", ""),
                        (
                            lib,
                            "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                        ),
                        ("demo/src/lib/caller.rs", ""),
                        (caller, "pub fn check(x: crate::A) { x.respond(); }"),
                    ],
                    caller,
                    direct.then_some(lib),
                );
                if !direct {
                    assert_eq!(paths, [lib, root]);
                }
            }
        }
    }

    #[test]
    fn target_module_directories_use_normalized_identifiers() {
        for (name, dir) in [("cafe\u{301}", "café"), ("r#K", "K")] {
            let caller = format!("{dir}/src/caller.rs");
            let lib = format!("{dir}/src/lib.rs");
            let other = format!("{dir}/src/lib/caller.rs");
            let src = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} pub mod {name} {{ pub mod src {{ pub mod caller; pub mod lib; }} }} fn main() {{}}"
            );
            for root in ["build.rs", "lib.rs", "main.rs"] {
                let paths = rust_answer(
                    &[
                        (
                            "Cargo.toml",
                            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                        ),
                        ("src/lib.rs", ""),
                        (root, &src),
                        (
                            &lib,
                            "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                        ),
                        (&other, ""),
                        (&caller, "pub fn check(x: crate::A) { x.respond(); }"),
                    ],
                    &caller,
                    None,
                );
                assert_eq!(paths, [lib.as_str(), root]);
            }
        }
    }

    #[test]
    fn build_scripts_can_own_a_nested_src_tree() {
        let caller = "demo/src/caller.rs";
        let lib = "demo/src/lib.rs";
        let package = "[package]\nname='app'\nversion='0.1.0'\nedition='2024'";
        for (settings, module, direct) in [
            (
                "",
                "mod demo { pub mod src { pub mod caller; pub mod lib; } }",
                false,
            ),
            ("", "mod demo;", false),
            ("build=true", "mod r#demo;", false),
            ("build='build.rs'", "mod demo;", false),
            ("build=false", "mod demo;", true),
            ("", "mod other;", true),
            ("", "mod other { pub mod demo {} }", true),
            (
                "",
                "macro_rules! load { () => { mod demo; } } load!();",
                false,
            ),
        ] {
            let manifest = format!("{package}\n{settings}");
            let build = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {module} fn main() {{}}"
            );
            for helper in ["demo.rs", "demo/mod.rs"] {
                let mut files = vec![
                    ("Cargo.toml", manifest.as_str()),
                    ("src/lib.rs", ""),
                    ("build.rs", &build),
                    (helper, "pub mod src { pub mod caller; pub mod lib; }"),
                    ("other.rs", ""),
                    (
                        lib,
                        "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    ("demo/src/lib/caller.rs", ""),
                    (caller, "pub fn check(x: crate::A) { x.respond(); }"),
                ];
                for extra in [
                    None,
                    Some(("demo/Cargo.toml", package)),
                    Some(("other/src/skip.rs", "\0")),
                ] {
                    files.extend(extra);
                    let paths = rust_answer(&files, caller, direct.then_some(lib));
                    if !direct {
                        assert_eq!(paths, [lib, "build.rs"]);
                    }
                }
            }
        }
    }

    #[test]
    fn build_script_modules_can_share_or_displace_a_library_caller() {
        let caller = "src/caller.rs";
        for (settings, script, direct) in [
            ("", "mod src { pub mod caller; }", false),
            ("build='build.rs'", "mod src;", false),
            ("build=true", "mod r#src;", false),
            ("autolib=false", "mod src;", false),
            ("autolib=false", "", false),
            ("autolib=false\n[lib]", "", true),
            ("build=false", "mod src;", true),
            ("", "mod helpers;", true),
        ] {
            let manifest =
                format!("[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{settings}");
            let build = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {script} fn main() {{}}"
            );
            rust_answer(
                &[
                    ("Cargo.toml", &manifest),
                    ("build.rs", &build),
                    ("helpers.rs", ""),
                    ("src/bin/app.rs", "fn main() {}"),
                    (
                        "src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    ("src/mod.rs", "pub mod caller;"),
                    (caller, "fn check(x: &crate::A) { x.respond(); }"),
                ],
                caller,
                direct.then_some("src/lib.rs"),
            );
        }
    }

    #[test]
    fn redirected_helpers_can_have_children_next_to_their_own_file() {
        let caller = "src/caller.rs";
        for (script, helper, direct) in [
            (
                r#"#[path = "setup.rs"] mod setup;"#,
                "mod src { pub mod caller; }",
                false,
            ),
            (
                r#"#[cfg_attr(all(), path = "./setup.rs")] mod other;"#,
                "mod src;",
                false,
            ),
            (
                r#"mod aux { #[path = "../setup.rs"] mod setup; }"#,
                "mod src;",
                false,
            ),
            (r#"include!("setup.rs");"#, "mod src;", false),
            ("mod setup;", "mod src { pub mod caller; }", true),
        ] {
            let build = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {script} fn main() {{}}"
            );
            rust_answer(
                &[
                    (
                        "Cargo.toml",
                        "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                    ),
                    ("build.rs", &build),
                    ("setup.rs", helper),
                    ("setup/src/caller.rs", ""),
                    ("aux/placeholder.rs", ""),
                    (
                        "src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    ("src/mod.rs", "pub mod caller;"),
                    (caller, "fn check(x: &crate::A) { x.respond(); }"),
                ],
                caller,
                direct.then_some("src/lib.rs"),
            );
        }
    }

    #[test]
    fn a_dependency_key_alone_cannot_identify_the_imported_library() {
        let caller = "app/src/lib.rs";
        for (key, first_name, second_name, direct) in [
            ("support={path='../support'}", "different", "support", false),
            (
                "support={path='../support',optional=true}",
                "support",
                "support",
                false,
            ),
            ("support={path='../support'}", "support", "different", true),
            (
                "support={path='../support',package='support'}",
                "renamed",
                "different",
                true,
            ),
        ] {
            let manifest = |package: &str, name: &str| {
                format!(
                    "[package]\nname='{package}'\nversion='0.1.0'\nedition='2024'\n[lib]\nname='{name}'"
                )
            };
            let first = manifest("support", first_name);
            let second = manifest("other", second_name);
            let app = format!(
                "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{key}\nother={{path='../other'}}"
            );
            for gap in ["", "// \0\n"] {
                let consuming = format!(
                    "{gap}pub trait U: Sized {{ fn respond(self) -> bool {{ true }} }} pub use U as T;"
                );
                rust_answer(
                    &[
                        ("app/Cargo.toml", &app),
                        (
                            caller,
                            "use support::T; struct A; impl A { fn respond(&self) {} } impl T for A {} fn f(x: A) { x.respond(); }",
                        ),
                        ("support/Cargo.toml", &first),
                        ("support/src/lib.rs", "pub trait T { fn respond(&self) {} }"),
                        ("other/Cargo.toml", &second),
                        ("other/src/lib.rs", &consuming),
                    ],
                    caller,
                    direct.then_some(caller),
                );
            }
        }
    }

    #[test]
    fn rust_target_editions_can_change_a_child_import() {
        for (target, root) in [
            ("[lib]", "src/lib.rs"),
            ("[[bin]]\nname='app'", "src/main.rs"),
        ] {
            for edition in ["2015", "2021"] {
                let manifest = format!(
                    "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{target}\nedition='{edition}'"
                );
                for gap in ["", "\0"] {
                    let paths = rust_answer(
                        &[
                            ("Cargo.toml", &manifest),
                            (root, "mod model; mod child; fn main() {}"),
                            (
                                "src/model.rs",
                                "pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                            ),
                            (
                                "src/child/model.rs",
                                "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                            ),
                            (
                                "src/child.rs",
                                "mod model; use model::A; fn call(x: &A) { x.respond(); }",
                            ),
                            ("other/src/gap.rs", gap),
                        ],
                        "src/child.rs",
                        (edition != "2015").then_some("src/child/model.rs"),
                    );
                    if edition == "2015" {
                        assert_eq!(paths, ["src/model.rs", "src/child/model.rs"]);
                    }
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_method_owners_survive_unread_cargo_metadata() {
        let caller = "app/src/caller.rs";
        let app = "app/src/lib.rs";
        let support = "support/src/answer.rs";
        let call = "pub fn call(x: &crate::A) { x.respond(); }";
        let include = r#"include!("../../app/src/caller.rs");"#;
        for (link, target, redirect) in [
            ("other/.cargo/config.toml", "other.toml", include),
            ("other/.cargo/config", "other.toml", include),
            ("support/Cargo.toml", "../settings/support.toml", include),
            ("other/.cargo/config.toml", "", include),
            ("other/.cargo/config.toml", "other.toml", ""),
        ] {
            for gap in ["", "\0"] {
                let root = tempfile::tempdir().unwrap();
                let objects = tempfile::tempdir().unwrap();
                let manifest = if link == "support/Cargo.toml" {
                    "settings/support.toml"
                } else {
                    "support/Cargo.toml"
                };
                for (file, src) in [
                    (
                        "app/Cargo.toml",
                        "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                    ),
                    (
                        manifest,
                        "[package]\nname='support'\nversion='0.1.0'\nedition='2024'\n[lib]\npath='src/entry.in'",
                    ),
                    (
                        app,
                        "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (caller, call),
                    (
                        "support/src/entry.in",
                        &format!("mod answer; pub use answer::A; {redirect}"),
                    ),
                    (
                        support,
                        "pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                    ),
                    ("other/.cargo/other.toml", "[build]\njobs=2"),
                    ("other/src/gap.rs", gap),
                ] {
                    let path = root.path().join(file);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, src).unwrap();
                }
                let path = root.path().join(link);
                if target.is_empty() {
                    fs::write(&path, "[").unwrap();
                } else {
                    std::os::unix::fs::symlink(target, &path).unwrap();
                }
                let reader = Reader::new(
                    root.path(),
                    Arc::new(DirectoryStore::new(objects.path()).unwrap()),
                )
                .unwrap();
                let shot = reader.snapshot("WORKTREE").unwrap();
                fs::remove_file(path).unwrap();
                let index = RwLock::new(Index::default());
                let stats = Blobs::default()
                    .build(&reader, &shot, &HashSet::new(), &index, || false)
                    .unwrap();
                assert!(!stats.limited);
                assert_eq!(stats.skipped, usize::from(!gap.is_empty()));
                let expected = redirect.is_empty().then_some(app);
                let paths = check_rust_answer(&index.into_inner().unwrap(), caller, call, expected);
                if expected.is_none() {
                    assert_eq!(paths, [app, support]);
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_method_owners_follow_saved_links_on_each_side() {
        let caller = "app/src/caller.rs";
        let app = "app/src/lib.rs";
        let support = "support/src/lib.rs";
        for (declaration, links) in [
            (
                r#"include!("bridge.in");"#,
                vec![("bridge.in", "../../app/src/caller.rs")],
            ),
            (
                "mod caller;",
                vec![("caller.rs", "../../app/src/caller.rs")],
            ),
            (
                r#"#[path="shared/caller.rs"] mod other;"#,
                vec![("shared", "../../app/src")],
            ),
            (
                r#"include!("nested.in");"#,
                vec![("shared", "hop"), ("hop", "../../app/src")],
            ),
            (
                r#"include!("shared/src/caller.rs");"#,
                vec![("shared", "../../app")],
            ),
            (
                r#"include!("bridge.in");"#,
                vec![("bridge.in", "../../vendor/deep/src/entry.rs")],
            ),
            ("mod shared;", vec![("shared", "../../app")]),
            (
                r#"include!("bridge.in");"#,
                vec![("bridge.in", "bridge.in")],
            ),
            (
                "macro_rules! attach { () => { pub mod caller; } } attach!();",
                vec![("caller.rs", "../../app/src/caller.rs")],
            ),
            (
                "macro_rules! attach { ($i:item) => { $i } } attach!(pub mod caller;);",
                vec![("caller.rs", "../../app/src/caller.rs")],
            ),
            (
                "macro_rules! attach { ($($m:ident),*) => { $(pub mod $m;)* } } attach!(caller);",
                vec![("caller.rs", "hop"), ("hop", "../../app/src/caller.rs")],
            ),
            (
                "pub mod hidden;",
                vec![("hidden/caller.rs", "../../../app/src/caller.rs")],
            ),
            (
                "macro_rules! attach { () => { pub mod shared; } } attach!();",
                vec![("shared", "../../app")],
            ),
            // Like rust-analyzer's linked licenses, a file without a Rust
            // suffix cannot be selected by a conventional mod declaration.
            ("", vec![("license", "../../LICENSE")]),
            ("", vec![("unused", "../../app/src")]),
            ("", vec![("unused.rs", "../../app/src/caller.rs")]),
        ] {
            for gap in ["", "\0"] {
                let root = tempfile::tempdir().unwrap();
                let objects = tempfile::tempdir().unwrap();
                let call = "pub fn call(x: &crate::A) { x.respond(); }";
                for (file, src) in [
                    (
                        "app/Cargo.toml",
                        "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                    ),
                    (
                        "support/Cargo.toml",
                        "[package]\nname='support'\nversion='0.1.0'\nedition='2024'",
                    ),
                    (
                        app,
                        "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (caller, call),
                    (
                        support,
                        &format!(
                            "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {declaration}"
                        ),
                    ),
                    (
                        "vendor/deep/src/entry.rs",
                        r#"include!("../../app/src/caller.rs");"#,
                    ),
                    ("support/src/nested.in", r#"include!("shared/caller.rs");"#),
                    ("other/src/gap.rs", gap),
                ] {
                    let path = root.path().join(file);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, src).unwrap();
                }
                if links[0].0 == "license" {
                    fs::write(root.path().join("LICENSE"), "terms").unwrap();
                    fs::write(
                        root.path().join("other/src/rule.rs"),
                        "macro_rules! attach { () => { mod caller; } }",
                    )
                    .unwrap();
                }
                let hidden = declaration == "pub mod hidden;";
                if hidden {
                    fs::create_dir(root.path().join("support/src/hidden")).unwrap();
                    fs::write(
                        root.path().join("support/src/hidden.rs"),
                        "pub const SEP: &str = \"\0\"; pub mod caller;",
                    )
                    .unwrap();
                }
                if declaration.contains("mod shared;") {
                    fs::write(root.path().join("app/mod.rs"), "pub mod src;").unwrap();
                    fs::write(root.path().join("app/src/mod.rs"), "pub mod caller;").unwrap();
                }
                let dir = root.path().join("support/src");
                for &(name, target) in &links {
                    std::os::unix::fs::symlink(target, dir.join(name)).unwrap();
                }
                let reader = Reader::new(
                    root.path(),
                    Arc::new(DirectoryStore::new(objects.path()).unwrap()),
                )
                .unwrap();
                let shot = reader.snapshot("WORKTREE").unwrap();
                for &(name, _) in &links {
                    fs::remove_file(dir.join(name)).unwrap();
                }
                let index = RwLock::new(Index::default());
                let stats = Blobs::default()
                    .build(&reader, &shot, &HashSet::new(), &index, || false)
                    .unwrap();
                assert!(!stats.limited);
                assert_eq!(
                    stats.skipped,
                    usize::from(!gap.is_empty()) + usize::from(hidden)
                );
                let index = index.into_inner().unwrap();
                let expected = declaration.is_empty().then_some(app);
                let paths = check_rust_answer(&index, caller, call, expected);
                if expected.is_none() {
                    assert_eq!(paths, [app, support]);
                }
            }
        }
    }

    #[test]
    fn rust_method_owners_include_saved_fragments_of_any_suffix() {
        let include = r#"include!("../../app/src/caller.rs");"#;
        let long = format!("{include} //{}", ".".repeat(16384));
        for (suffix, body, shared) in [
            ("in", include, true),
            (
                "txt",
                r#"::std::include!(r"../../app/src/caller.rs");"#,
                true,
            ),
            ("rs", include, true),
            ("in", &long, true),
            ("in", "fn unrelated() {}", false),
        ] {
            for gap in ["", "\0"] {
                let paths = rust_answer(
                    &[
                        (
                            "app/src/lib.rs",
                            "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                        ),
                        (
                            "app/src/caller.rs",
                            "pub fn call(x: &crate::A) { x.respond(); }",
                        ),
                        (
                            "support/src/lib.rs",
                            "pub struct A; impl A { pub fn respond(&self) -> bool { true } } include!(\"bridge.in\");",
                        ),
                        (
                            "support/src/bridge.in",
                            &format!("include!(\"next.{suffix}\");"),
                        ),
                        (&format!("support/src/next.{suffix}"), body),
                        ("other/src/gap.rs", gap),
                    ],
                    "app/src/caller.rs",
                    (!shared).then_some("app/src/lib.rs"),
                );
                if shared {
                    assert_eq!(paths, ["app/src/lib.rs", "support/src/lib.rs"]);
                }
            }
        }
    }

    #[test]
    fn a_bare_use_in_a_child_needs_evidence_of_its_edition() {
        let caller = "src/child.rs";
        for edition in ["2015", "2018", "2021", "2024"] {
            let manifest = format!("[package]\nname='app'\nversion='0.1.0'\nedition='{edition}'");
            rust_answer(
                &[
                    ("Cargo.toml", &manifest),
                    ("src/lib.rs", "mod model; mod child;"),
                    (
                        "src/model.rs",
                        "pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                    ),
                    (
                        "src/child/model.rs",
                        "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (
                        caller,
                        "mod model; use model::A; fn call(x: &A) { x.respond(); }",
                    ),
                ],
                caller,
                (edition != "2015").then_some("src/child/model.rs"),
            );
        }
    }

    #[test]
    fn an_unrelated_directory_cannot_rule_out_an_imported_trait() {
        let caller = "app/src/child.rs";
        for (edition, dependency, expected) in [
            ("2024", "support={path='../support'}", Some(caller)),
            (
                "2024",
                "support={path='../earlier',package='earlier'}",
                None,
            ),
            ("2024", "support='1'", None),
            ("2015", "earlier={path='../earlier'}", None),
        ] {
            let manifest = format!(
                "[package]\nname='app'\nversion='0.1.0'\nedition='{edition}'\n[dependencies]\n{dependency}"
            );
            let root = if edition == "2015" {
                "extern crate earlier; mod support { pub use earlier::T; } mod child;"
            } else {
                "mod child;"
            };
            rust_answer(
                &[
                    ("app/Cargo.toml", &manifest),
                    ("app/src/lib.rs", root),
                    (
                        caller,
                        "use support::T; struct A; impl A { fn respond(&self) {} } impl T for A {} fn f(x: A) { x.respond(); }",
                    ),
                    (
                        "support/Cargo.toml",
                        "[package]\nname='support'\nversion='0.1.0'",
                    ),
                    ("support/src/lib.rs", "pub trait T { fn respond(&self) {} }"),
                    (
                        "earlier/src/lib.rs",
                        "// skipped \0\npub trait T: Sized { fn respond(self) {} }",
                    ),
                ],
                caller,
                expected,
            );
        }
    }

    #[test]
    fn a_skipped_source_can_still_attach_a_file_from_another_crate() {
        let caller = "app/src/caller.rs";
        for redirect in [
            "",
            "#[path = \"../../app/src/caller.rs\"] mod caller;",
            "include!(\"../../app/src/caller.rs\");",
        ] {
            let other = format!(
                "// skipped \0\npub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {redirect}"
            );
            rust_answer(
                &[
                    (
                        "app/src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (caller, "fn call(x: &crate::A) { x.respond(); }"),
                    ("support/src/lib.rs", &other),
                ],
                caller,
                redirect.is_empty().then_some("app/src/lib.rs"),
            );
        }
    }

    #[test]
    fn skipped_nested_and_redirected_modules_can_hide_rust_methods() {
        for (declaration, path) in [
            ("mod src;", "src/src/mod.rs"),
            (
                "#[path = \"../shared/extra.rs\"] mod extra;",
                "shared/extra.rs",
            ),
        ] {
            let root = tempfile::tempdir().unwrap();
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let other = root.path().join(path);
            fs::create_dir_all(other.parent().unwrap()).unwrap();
            fs::create_dir_all(root.path().join("src")).unwrap();
            let call = "fn check(mut x: A) { let _: bool = x.respond(); }";
            let source = format!(
                "pub struct A; impl A {{ fn respond(&mut self) -> u8 {{ 1 }} }}
                use ext::T; {declaration}\n{call}"
            );
            fs::write(root.path().join("src/lib.rs"), source).unwrap();
            fs::write(
                other,
                b"// comment \0\nimpl crate::T for crate::A { fn respond(&self) -> bool { true } }",
            )
            .unwrap();
            let index = RwLock::new(Index::default());
            let stats = Blobs::default()
                .build(
                    &reader,
                    &reader.snapshot("WORKTREE").unwrap(),
                    &HashSet::new(),
                    &index,
                    || false,
                )
                .unwrap();
            let index = index.into_inner().unwrap();
            assert_eq!(stats.skipped, 1);
            assert!(index.incomplete);
            let column = call.find("respond").unwrap() as u32 + 1;
            let link = index
                .links("src/lib.rs")
                .find(|l| l.span.line == 3 && l.span.columns[0] == column)
                .unwrap();
            assert!(matches!(link.answer, Answer::NameOnly));
            assert!(matches!(index.lookup("src/lib.rs", 3, column),
                Answer::Matches { badge: Badge::BestMatches, targets, .. } if targets.len() == 1));
        }
    }

    #[test]
    fn rust_method_links_need_complete_evidence_in_the_receivers_source_tree() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let src = root.path().join("service/src");
        fs::create_dir_all(&src).unwrap();
        let call = "mod state; use crate::state::State; fn send(s: &State) { s.respond(); }";
        let column = call.find("respond").unwrap() as u32 + 1;
        fs::write(src.join("lib.rs"), call).unwrap();
        fs::write(
            src.join("state.rs"),
            "pub struct State; impl State { pub fn respond(&self) {} }",
        )
        .unwrap();
        let mut blobs = Blobs::default();
        let build = |blobs: &mut Blobs| {
            let snapshot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            let stats = blobs
                .build(&reader, &snapshot, &HashSet::new(), &index, || false)
                .unwrap();
            assert!(!stats.limited);
            (index.into_inner().unwrap(), stats.skipped)
        };
        let path = "service/src/lib.rs";
        let (complete, skipped) = build(&mut blobs);
        assert_eq!(skipped, 0);
        assert!(!complete.incomplete);
        fs::write(root.path().join("fixture.rs"), b"\0").unwrap();
        let (partial, skipped) = build(&mut blobs);
        assert_eq!(skipped, 1);
        assert!(partial.incomplete);
        for index in [&complete, &partial] {
            let link = index
                .links(path)
                .find(|l| l.span.columns[0] == column)
                .unwrap();
            for answer in [link.answer, index.lookup(path, 1, column)] {
                assert!(
                    matches!(answer, Answer::Jump {badge: Badge::Resolved,target}
                    if target.path=="service/src/state.rs" && target.container == Some("State"))
                );
            }
        }
        fs::write(src.join("more.RUST"), b"\0").unwrap();
        let (missing, skipped) = build(&mut blobs);
        assert_eq!(skipped, 2);
        assert!(matches!(
            missing.lookup(path, 1, column),
            Answer::Matches {
                badge: Badge::BestMatches,
                ..
            }
        ));
        assert!(matches!(
            missing
                .links(path)
                .find(|l| l.span.columns[0] == column)
                .unwrap()
                .answer,
            Answer::NameOnly
        ));
    }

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
        let commented = r#"mod support; include!(
            // Columns: {description} | {price}
            "../src/receipt.rs"
        );"#;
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
                (commented, true),
                (&format!("use support::Ticket as str; {commented}"), false),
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

    const RECEIPT: &str =
        "fn receipt_width(description: &str) -> usize {\n    description.chars().count()\n}";

    #[test]
    fn rust_string_methods_need_the_default_run_binary_even_without_a_bin_table() {
        let package = "[package]\nname='shop'\nedition='2024'";
        let ordinary = format!("{package}\ndefault-run='shop'");
        let archive = format!("{package}\ndefault-run='archive'");
        let named = format!("{archive}\n[[bin]]\nname='archive'");
        let main = ("src/main.rs", r#"include!("receipt.rs");"#);
        let custom = ("src/custom.rs", "fn main() {}");
        // An ignored default program can include the same receipt with its own str.
        rust_receiver_sides(
            RECEIPT,
            &[],
            "Cargo.toml",
            &[(package, true), (&ordinary, false), (package, true)],
        );
        rust_receiver_sides(
            RECEIPT,
            &[main, custom, ("examples/archive.rs", "fn main() {}")],
            "Cargo.toml",
            &[
                (&ordinary, true),
                (&archive, false),
                (&named, false),
                (&format!("{named}\npath='src/custom.rs'"), true),
                (&archive, false),
                (&ordinary, true),
            ],
        );
        for path in ["src/bin/archive.rs", "src/bin/archive/main.rs"] {
            rust_receiver_sides(
                RECEIPT,
                &[main, (path, "fn main() {}")],
                "Cargo.toml",
                &[(&archive, true), (&named, true)],
            );
        }
    }

    #[test]
    fn rust_string_methods_exclude_paths_assigned_to_a_different_binary() {
        let manifest = |name, path: &str| {
            format!(
                "[package]\nname='shop'\nedition='2024'\ndefault-run='{name}'\n[[bin]]\nname='other'\npath='{path}'"
            )
        };
        for (name, used, alternative) in [
            ("shop", "src/main.rs", "src/bin/shop.rs"),
            ("archive", "src/bin/archive.rs", "src/bin/archive/main.rs"),
        ] {
            let default = manifest(name, &format!("./{used}"));
            let other = manifest("other", used);
            rust_receiver_sides(
                RECEIPT,
                &[(used, "fn main() {}")],
                "Cargo.toml",
                &[(&other, true), (&default, false), (&other, true)],
            );
            rust_receiver_sides(
                RECEIPT,
                &[(used, "fn main() {}"), (alternative, "fn main() {}")],
                "Cargo.toml",
                &[(&default, true)],
            );
        }
    }

    #[test]
    fn rust_string_methods_require_each_declared_target_even_without_a_path() {
        let package = "[package]\nname='shop'\nedition='2024'";
        let main = ("src/main.rs", r#"include!("receipt.rs");"#);
        for (kind, dir, discovery) in [
            ("bin", "src/bin", "autobins"),
            ("example", "examples", "autoexamples"),
            ("test", "tests", "autotests"),
            ("bench", "benches", "autobenches"),
        ] {
            // An ignored archive target can include the very same receipt
            // under a local `use support::Ticket as str;` in either layout.
            let declared = format!("{package}\n{discovery}=false\n[[{kind}]]\nname='archive'");
            let missing = format!("{declared}\n[[{kind}]]\nname='absent'");
            for root in [
                format!("{dir}/archive.rs"),
                format!("{dir}/archive/main.rs"),
            ] {
                rust_receiver_sides(
                    RECEIPT,
                    &[main, (&root, "fn main() {}")],
                    "Cargo.toml",
                    &[
                        (&declared, true),
                        (&missing, false),
                        (&format!("{missing}\npath='src/main.rs'"), true),
                        (&declared, true),
                    ],
                );
            }
        }
        let bin = format!("{package}\nautobins=false\n[[bin]]");
        rust_receiver_sides(
            RECEIPT,
            &[main, ("examples/archive.rs", "fn main() {}")],
            "Cargo.toml",
            &[
                (&format!("{bin}\nname='shop'"), true),
                (&format!("{bin}\nname='archive'"), false),
                (
                    &format!("{package}\nautolib=false\n[lib]\nname='paper'"),
                    false,
                ),
                (&format!("{package}\n[lib]"), false),
                (&format!("{package}\nbuild=true"), false),
                (&format!("{package}\nbuild=false"), true),
                (package, true),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[main, ("src/lib.rs", ""), ("build.rs", "fn main() {}")],
            "Cargo.toml",
            &[(&format!("{package}\nbuild=true\n[lib]\nname='paper'"), true)],
        );
    }

    #[test]
    fn rust_string_methods_check_the_legacy_package_binary_fallback() {
        // In 2015 an ignored src/main.rs wins even if a same-named
        // src/bin target is saved. Newer editions reject that ambiguity.
        let package = |edition, name| {
            format!(
                "[package]\nname='shop'\nedition='{edition}'\nautobins=false\n[[bin]]\nname='{name}'"
            )
        };
        for path in ["src/bin/shop.rs", "src/bin/shop/main.rs"] {
            rust_receiver_sides(
                RECEIPT,
                &[(path, "fn main() {}")],
                "Cargo.toml",
                &[
                    (&package("2024", "shop"), true),
                    (&package("2015", "shop"), false),
                    (&format!("{}\npath='{path}'", package("2015", "shop")), true),
                ],
            );
        }
        // With two matches even a differently named binary can fall
        // back to a hidden src/main.rs or src/bin/main.rs in 2015.
        let archive = package("2015", "archive");
        rust_receiver_sides(
            RECEIPT,
            &[
                ("src/bin/archive.rs", "fn main() {}"),
                ("src/bin/archive/main.rs", "fn main() {}"),
            ],
            "Cargo.toml",
            &[
                (&archive, false),
                (&format!("{archive}\npath='src/bin/archive.rs'"), true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_keep_items_after_a_spaced_inner_attribute() {
        let plain = r#"include!("receipt.rs");"#;
        let alias = "use support::Ticket as str;";
        rust_receiver_sides(
            RECEIPT,
            &[("Cargo.toml", "[package]\nname='shop'\nedition='2024'")],
            "src/main.rs",
            &[
                (&format!("#! [allow(dead_code)]\n{plain}"), true),
                (&format!("#! [allow(dead_code)] {alias}\n{plain}"), false),
                (
                    &format!("#!/* [ /* | */ */[allow(dead_code)] {plain}\n{alias}"),
                    false,
                ),
                (
                    &format!("#!/usr/bin/env rust-script [allow(dead_code)] {alias}\n{plain}"),
                    true,
                ),
            ],
        );
    }

    #[test]
    fn rust_string_methods_carry_root_aliases_through_included_declarations() {
        let package = "[package]\nname='shop'\nedition='2024'";
        let include = r#"include!("../../src/list.in");"#;
        let files = [("app/Cargo.toml", package), ("src/list.in", "mod receipt;")];
        let nested = format!("mod nested {{ {include} }}");
        for root in [include, nested.as_str()] {
            rust_method_sides(
                &files,
                "app/src/main.rs",
                &[
                    (root, true),
                    (&format!("extern crate self as core; {root}"), false),
                    // Neither a lexical import nor a 2015-only alias enters the child.
                    (
                        &format!("use shop::Measure; use shop as core; {root}"),
                        true,
                    ),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_carry_a_prelude_through_included_declarations() {
        let package = "[package]\nname='shop'\nedition='2024'\n[dependencies]";
        for declaration in ["mod receipt;", r#"#[path="receipt.rs"] mod receipt;"#] {
            rust_receiver_sides(
                RECEIPT,
                &[
                    ("app/src/main.rs", r#"include!("../../src/list.in");"#),
                    ("src/list.in", declaration),
                ],
                "app/Cargo.toml",
                &[
                    (&format!("{package}\nhelper='1'"), true),
                    (&format!("{package}\nstd='1'"), false),
                    (&format!("{package}\ncore='1'"), true),
                ],
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_keep_all_automatic_targets_of_a_linked_directory() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir_all(dir.join("alt/tools/receipt")).unwrap();
        std::os::unix::fs::symlink("tools", dir.join("alt/bin")).unwrap();
        fs::create_dir(dir.join(".cargo")).unwrap();
        let package = "[package]\nname='shop'\n[dependencies]\nhelper='1'";
        let nested = "[package]\nname='paper'\n[lib]\npath='receipt.rs'\n[[bin]]\nname='tool'\npath='tools/receipt/main.rs'";
        let config = "[source.crates-io]\nreplace-with='vendor'";
        let direct = "alt/receipt.rs";
        let child = "alt/tools/receipt/main.rs";
        for (path, text) in [
            ("Cargo.toml", package),
            (".cargo/config", config),
            ("alt/Cargo.toml", nested),
            ("alt/main.rs", "fn main() {}"),
            (direct, RECEIPT),
            (child, RECEIPT),
        ] {
            fs::write(dir.join(path), text).unwrap();
        }
        let mut blobs = Blobs::default();
        // Both files are in the nested package. Only one is also an outer target.
        for (link, shared, independent) in [("examples", direct, child), ("src", child, direct)] {
            std::os::unix::fs::symlink("alt", dir.join(link)).unwrap();
            let index = rust_index(dir, &mut blobs);
            assert!(rust_cards(&index, shared).is_empty(), "{link}");
            let cards = rust_cards(&index, independent);
            assert!(cards.contains(&"rust.str::chars"));
            assert!(cards.contains(&"rust.Iterator::count"));
            assert!(matches!(
                index.lookup(shared, 2, 5),
                Answer::Jump {
                    badge: Badge::Scoped,
                    ..
                }
            ));
            fs::remove_file(dir.join(link)).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_hidden_callers_beside_a_visible_linked_target() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("src")).unwrap();
        fs::create_dir(dir.join("alt")).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nname='shop'").unwrap();
        fs::write(dir.join("receipt.rs"), RECEIPT).unwrap();
        fs::write(dir.join("alt/main.rs"), "fn main() {}").unwrap();
        std::os::unix::fs::symlink("../alt", dir.join("src/bin")).unwrap();
        let mut blobs = Blobs::default();
        for (target, show) in [("fn main() {}", true), ("mod hidden; fn main() {}", false)] {
            fs::write(dir.join("alt/more.rs"), target).unwrap();
            let cards = rust_cards(&rust_index(dir, &mut blobs), "receipt.rs");
            assert_eq!(cards.contains(&"rust.str::chars"), show);
            assert_eq!(cards.contains(&"rust.Iterator::count"), show);
        }
    }

    #[test]
    fn rust_string_methods_follow_an_inherited_redirect_to_a_workspace_patch() {
        let app = "[package]\nname='run'\nworkspace='../../ws'\n[dependencies]\nbook='1'";
        let patch = "[workspace]\nmembers=['../apps/run']\n[patch.crates-io]\nbook.path='../src'";
        let book = "[package]\nname='book'\n[lib]\npath='receipt.rs'\n[dependencies]\nhelper='1'";
        rust_receiver_sides(
            RECEIPT,
            &[
                ("apps/run/Cargo.toml", app),
                ("ws/Cargo.toml", patch),
                ("src/Cargo.toml", book),
            ],
            "apps/.cargo/config.toml",
            &[
                ("# ordinary", true),
                ("[source.crates-io]\nreplace-with='vendor'", false),
                ("# ordinary", true),
            ],
        );
        let excluded = patch.replace("members=", "exclude=['../apps']\nmembers=");
        rust_receiver_sides(
            RECEIPT,
            &[
                ("apps/run/Cargo.toml", app),
                (
                    "apps/run/.cargo/config.toml",
                    "[source.crates-io]\nreplace-with='vendor'",
                ),
                ("src/Cargo.toml", book),
            ],
            "ws/Cargo.toml",
            &[
                (&excluded, false),
                (&excluded.replace("../apps/run", "../apps/*"), false),
            ],
        );
    }

    #[test]
    fn rust_string_methods_distinguish_named_members_from_excluded_glob_matches() {
        let app = "[package]\nname='run'\n[dependencies]\nbook='1'";
        let book = "[package]\nname='book'\n[lib]\npath='receipt.rs'\n[dependencies]\nhelper='1'";
        let config = "[source.crates-io]\nreplace-with='vendor'";
        let workspace = |members: &str| {
            format!(
                "[workspace]\nmembers=[{members}]\nexclude=['apps']\n[patch.crates-io]\nbook.path='src'"
            )
        };
        rust_receiver_sides(
            RECEIPT,
            &[
                ("apps/run/Cargo.toml", app),
                ("apps/run/.cargo/config.toml", config),
                ("src/Cargo.toml", book),
            ],
            "Cargo.toml",
            &[
                (&workspace("'apps/*'"), true),
                (&workspace("'apps/run'"), false),
                (&workspace("'apps/*', 'apps/./run'"), false),
                (&workspace(""), true),
                // No patch. The member's config can't reach the excluded
                // sibling just because a second pattern matches it.
                (
                    "[workspace]\nmembers=['apps/run','s*']\nexclude=['apps','src']",
                    true,
                ),
            ],
        );
    }

    #[test]
    fn rust_string_methods_keep_escaped_include_and_module_edges() {
        let call = r#"include!("rece\u{0_0_6__9_}pt.rs");"#;
        let alias = "use support::Ticket as str;";
        rust_receiver_sides(
            RECEIPT,
            &[],
            "src/main.rs",
            &[
                (call, true),
                (&format!("{alias} {call}"), false),
                (&format!("mod other {{ {alias} }} {call}"), true),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[("src/main.rs", r#"#[path="sourc\u{6_5}.entry"] mod paper;"#)],
            "src/source.entry",
            &[(call, true), (&format!("{alias} {call}"), false)],
        );
    }

    #[test]
    fn rust_string_methods_use_inner_module_directories_even_with_a_decoy() {
        let caller = r#"use support::Ticket as str; include!("../receipt.rs");"#;
        let sub = r#"#[path="source.entry"] pub mod sub;"#;
        for attr in [
            r#"#![path="chosen"]"#,
            r#"#![cfg_attr(all(),path="chosen")]"#,
            r#"#![cfg_attr(all(),cfg_attr(all(), r#path="chos\u{6_5}n"))]"#,
        ] {
            rust_receiver_sides(
                RECEIPT,
                &[
                    ("src/chosen/source.entry", caller),
                    ("src/plain/source.entry", "// unrelated"),
                ],
                "src/main.rs",
                &[
                    (&format!("mod plain {{ {sub} }}"), true),
                    (&format!("mod plain {{ {attr} {sub} }}"), false),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_check_all_packages_selecting_a_saved_source() {
        let package = "[package]\nname='outer'\nedition='2024'";
        let manifest = |target: &str| {
            format!("{package}\n[[bin]]\nname='outer'\npath='{target}'\n[dependencies]\nhelper='1'")
        };
        let files = [
            (
                "src/Cargo.toml",
                "[package]\nname='inner'\n[[bin]]\nname='inner'\npath='receipt.rs'",
            ),
            (
                ".cargo/config.toml",
                "[source.crates-io]\nreplace-with='vendor'",
            ),
            ("src/other.rs", "fn main() {}"),
        ];
        rust_receiver_sides(
            RECEIPT,
            &files,
            "Cargo.toml",
            &[
                (&manifest("src/other.rs"), true),
                (&manifest("src/./receipt.rs"), false),
                (&manifest("src/other.rs"), true),
            ],
        );
        let mut files = files.to_vec();
        let root = manifest("main.rs");
        files.extend([
            ("Cargo.toml", root.as_str()),
            ("src/mod.rs", "pub mod receipt;"),
        ]);
        rust_receiver_sides(
            RECEIPT,
            &files,
            "main.rs",
            &[
                ("mod src { pub mod other; }", true),
                ("mod src;", false),
                ("mod src { pub mod receipt; }", false),
                ("fn main() {}", true),
            ],
        );
        // Cargo also discovers src/main.rs even when the source directory
        // itself has a manifest for a different target.
        rust_receiver_sides(
            RECEIPT,
            &files,
            "src/main.rs",
            &[("mod other;", true), ("mod receipt;", false)],
        );
    }

    #[test]
    fn rust_string_methods_check_both_directories_of_a_shared_root_and_module() {
        for declaration in [r#"#[path="part.rs"] mod part;"#, "mod part;"] {
            let shared = format!("pub mod outer {{ {declaration} }}");
            rust_receiver_sides(
                RECEIPT,
                &[
                    (
                        "Cargo.toml",
                        "[package]\nname='app'\n[lib]\npath='src/shared.rs'",
                    ),
                    ("src/shared.rs", &shared),
                    (
                        "src/outer/part.rs",
                        "// visible when shared.rs is a crate root",
                    ),
                ],
                "src/main.rs",
                &[
                    ("fn main() {}", true),
                    // The same declaration also names shared/outer/part.rs.
                    ("mod shared;", false),
                    (r#"#[path="shared.rs"] mod shared;"#, true),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_do_not_discard_an_unseen_parent_consumer() {
        let other = ("other/Cargo.toml", "[package]\nname='other'");
        let local = format!(r#"{RECEIPT} #[cfg(test)] mod tests {{ include!("missing.in"); }}"#);
        for (code, files) in [(RECEIPT, &[other][..]), (&local, &[]), (&local, &[other])] {
            rust_receiver_sides(
                code,
                files,
                ".cargo/config.toml",
                &[
                    ("# plain", true),
                    ("[source.crates-io]\nreplace-with='vendor'", false),
                ],
            );
        }
    }

    #[test]
    fn rust_string_methods_limit_a_missing_include_exception_to_its_caller() {
        // A missing fragment can include a second copy of a selected
        // module in its own scope, even across a package boundary.
        rust_receiver_sides(
            RECEIPT,
            &[
                ("Cargo.toml", "[package]\nname='app'"),
                ("src/Cargo.toml", "[package]\nname='inner'"),
                ("src/mod.rs", "pub mod receipt;"),
            ],
            "main.rs",
            &[
                (r#"include!("missing.in");"#, true),
                (r#"mod src; include!("missing.in");"#, false),
                (
                    r#"#[path="src/receipt.rs"] mod receipt; include!("missing.in");"#,
                    false,
                ),
                (
                    r#"mod src { pub mod receipt; } mod other { include!("missing.in"); }"#,
                    false,
                ),
                ("mod src;", true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_allow_for_an_unparsed_include_to_cross_packages() {
        let bridge = r#"include!("../../src/receipt.rs");"#;
        let hidden = format!("use crate::support::Ticket as str; {bridge}");
        let line = format!("//{}", ".".repeat(16382));
        rust_receiver_sides(
            RECEIPT,
            &[
                ("app/Cargo.toml", "[package]\nname='app'"),
                ("app/src/main.rs", r#"include!("bridge.in");"#),
                (
                    "src/Cargo.toml",
                    "[package]\nname='paper'\n[lib]\npath='receipt.rs'",
                ),
            ],
            "app/src/bridge.in",
            &[
                (&format!("{bridge}\n{line}"), true),
                (&format!("{hidden}\n{line}"), false),
                (&format!("{hidden}\n{line}."), false),
                (&format!("{bridge}\n{line}."), false),
                (bridge, true),
            ],
        );
    }

    #[test]
    fn rust_string_methods_keep_navigation_when_an_extra_source_exceeds_the_budget() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("app")).unwrap();
        fs::write(dir.join("app/Cargo.toml"), "[package]\nname='shop'").unwrap();
        fs::write(dir.join("receipt.rs"), RECEIPT).unwrap();
        let mut blobs = Blobs::default();
        let plain = r#"include!("../receipt.rs");"#;
        // Stay under the line limit while exercising the per-file and
        // aggregate byte limits. The bridge itself also uses one slot.
        let mib = format!("//{}\n", ".".repeat(4093)).repeat(256);
        for (n, body, complete) in [
            (127, "// generated", true),
            (128, "// generated", false),
            (1, mib.as_str(), true),
            (1, &format!("{mib}\n"), false),
            (4, &mib[..mib.len() - 1024], true),
            (4, mib.as_str(), false),
        ] {
            let mut main = String::from("include!(\"bridge.in\");\n");
            for i in 0..n {
                fs::write(dir.join(format!("app/{i}.in")), body).unwrap();
                main.push_str(&format!("include!(\"{i}.in\");\n"));
            }
            fs::write(dir.join("app/main.rs"), &main).unwrap();
            for alias in ["", "use support::Ticket as str;"] {
                fs::write(dir.join("app/bridge.in"), format!("{alias}{plain}")).unwrap();
                let index = rust_index(dir, &mut blobs);
                let cards = rust_cards(&index, "receipt.rs");
                let show = complete && alias.is_empty();
                assert_eq!(cards.contains(&"rust.str::chars"), show);
                assert_eq!(cards.contains(&"rust.Iterator::count"), show);
                assert!(matches!(
                    index.lookup("receipt.rs", 2, 5),
                    Answer::Jump {
                        badge: Badge::Scoped,
                        ..
                    }
                ));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_the_link_text_budget_across_packages() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("app")).unwrap();
        fs::write(dir.join("app/Cargo.toml"), "[package]\nname='shop'").unwrap();
        fs::write(dir.join("receipt.rs"), RECEIPT).unwrap();
        fs::write(dir.join("app/main.rs"), r#"include!("bridge.in");"#).unwrap();
        let target = "./".repeat(64) + "saved.in";
        symlink("note", dir.join("a.txt")).unwrap();
        symlink(&target, dir.join("app/bridge.in")).unwrap();
        symlink("note", dir.join("z.txt")).unwrap();
        symlink("x".repeat(target.len() + 1), dir.join("unused.txt")).unwrap();
        // Three readable links and the fixed 100 bytes per entry. An unrelated
        // link above the capture limit doesn't use this budget.
        let note = 100 + "note".len();
        let full = 2 * note + 100 + target.len();
        let objects = tempfile::tempdir().unwrap();
        let reader =
            Reader::new(dir, Arc::new(DirectoryStore::new(objects.path()).unwrap())).unwrap();
        let mut blobs = Blobs::default();
        for alias in ["", "use support::Ticket as str;"] {
            fs::write(
                dir.join("app/saved.in"),
                format!(r#"{alias}include!("../receipt.rs");"#),
            )
            .unwrap();
            for (file_bytes, bytes) in [
                (target.len(), full),
                (target.len(), full - 1),
                (target.len(), full - note - 1),
                (target.len() - 1, full),
            ] {
                let shot = reader
                    .clone()
                    .with_budgets(Budgets {
                        file_bytes,
                        ..Default::default()
                    })
                    .snapshot("WORKTREE")
                    .unwrap();
                assert!(shot.files()["unused.txt"].unavailable());
                assert_eq!(
                    shot.files()["app/bridge.in"].unavailable(),
                    file_bytes < target.len()
                );
                let reader = reader.clone().with_budgets(Budgets {
                    bytes,
                    ..Default::default()
                });
                let index = rust_snapshot(&reader, &shot, &mut blobs);
                let cards = rust_cards(&index, "receipt.rs");
                let show = bytes == full && file_bytes == target.len() && alias.is_empty();
                assert_eq!(cards.contains(&"rust.str::chars"), show);
                assert_eq!(cards.contains(&"rust.Iterator::count"), show);
            }
        }
    }

    #[test]
    fn rust_string_methods_bound_conditional_directories_without_losing_navigation() {
        let root = tempfile::tempdir().unwrap();
        let option = format!("#[cfg_attr(test, path=\"{}\")]\n", "d".repeat(960));
        let nested = format!("{}mod part {{\n", option.repeat(9)).repeat(4);
        let code = format!("{RECEIPT}\n{nested}mod child;\n{}", "}".repeat(4));
        fs::write(root.path().join("main.rs"), code).unwrap();
        let index = rust_index(root.path(), &mut Blobs::default());
        assert!(rust_cards(&index, "main.rs").is_empty());
        assert!(matches!(
            index.lookup("main.rs", 2, 5),
            Answer::Jump {
                badge: Badge::Scoped,
                ..
            }
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_a_target_even_when_its_alias_is_readable() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nname='shop'").unwrap();
        fs::write(dir.join("receipt.rs"), RECEIPT).unwrap();
        fs::write(dir.join("src/main.rs"), r#"include!("bridge.in");"#).unwrap();
        fs::write(dir.join("bridge.in"), "// visible at the link").unwrap();
        std::os::unix::fs::symlink("src/main.rs", dir.join("alias.rs")).unwrap();
        let mut blobs = Blobs::default();
        assert!(rust_cards(&rust_index(dir, &mut blobs), "receipt.rs").is_empty());
        fs::write(dir.join("src/bridge.in"), "// visible at the target").unwrap();
        assert!(
            rust_cards(&rust_index(dir, &mut blobs), "receipt.rs").contains(&"rust.str::chars")
        );
    }

    #[test]
    fn rust_string_methods_allow_for_a_patch_in_unread_settings() {
        let config = "include=['../extra.toml']\n[source.crates-io]\nreplace-with='vendor'";
        let consumer = ("app/Cargo.toml", "[dependencies]\nbook='1'");
        let dependency = (
            "src/Cargo.toml",
            "[package]\nname='book'\n[dependencies]\nhelper='1'",
        );
        let patch = "[patch.crates-io]\nbook.path='../../src'";
        rust_receiver_sides(
            RECEIPT,
            &[consumer, dependency, ("app/.cargo/config", config)],
            "app/extra.toml",
            &[
                ("[build]\njobs=2", true),
                (patch, false),
                (&format!("{patch}\n#{}", "x".repeat(1 << 20)), false),
                ("[build]\njobs=2", true),
            ],
        );
        let many = (0..129)
            .map(|i| format!("'{i}.toml'"))
            .collect::<Vec<_>>()
            .join(",");
        let mut files = vec![
            consumer,
            dependency,
            (
                "app/.cargo/128.toml",
                "[patch.crates-io]\nbook.path='../src'",
            ),
        ];
        let names = (0..128)
            .map(|i| format!("app/.cargo/{i}.toml"))
            .collect::<Vec<_>>();
        files.extend(names.iter().map(|k| (k.as_str(), "")));
        rust_receiver_sides(
            RECEIPT,
            &files,
            "app/.cargo/config",
            &[
                ("include=['0.toml']", true),
                (&format!("include=[{many}]"), false),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[consumer, ("src/Cargo.toml", "[package]\nname='other'")],
            "app/.cargo/config",
            &[("include=['missing.toml']", true)],
        );
        rust_receiver_sides(
            RECEIPT,
            &[("app/Cargo.toml", "[package]\nname='app'"), dependency],
            "app/.cargo/config",
            &[("include=['missing.toml']", true)],
        );
    }

    #[test]
    fn rust_string_methods_follow_patched_packages_from_the_config_consumer() {
        let package = "[package]\nname='app'\n[dependencies]\nbook='1'";
        let patch = "[patch.crates-io]\nbook.path='../src'";
        let replace = "[source.crates-io]\nreplace-with='vendor'";
        let files = [
            (
                "src/Cargo.toml",
                "[package]\nname='book'\n[dependencies]\nhelper='1'",
            ),
            ("app/.cargo/config.toml", replace),
        ];
        rust_receiver_sides(
            RECEIPT,
            &files,
            "app/Cargo.toml",
            &[
                (package, true),
                (&format!("{package}\n{patch}"), false),
                (
                    &format!("{package}\n[replace]\n'book:1.0.0'.path='../src'"),
                    false,
                ),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[
                files[0],
                ("app/Cargo.toml", package),
                ("settings/sub/paths.toml", "paths=['../src']"),
                ("settings/sub/patch.toml", patch),
                (
                    "app/.cargo/other.toml",
                    "[patch.crates-io]\nhelper.path='../../missing'",
                ),
            ],
            "app/.cargo/config.toml",
            &[
                (replace, true),
                (&format!("{patch}\n{replace}"), false),
                (&format!("paths=['../src']\n{replace}"), false),
                (
                    &format!("include=['../../settings/sub/paths.toml']\n{replace}"),
                    false,
                ),
                (
                    "include=['../../settings/sub/patch.toml','other.toml']",
                    false,
                ),
                (
                    "include=[{path='absent.toml',optional=true},'../../settings/sub/patch.toml','other.toml']",
                    false,
                ),
                (patch, true),
            ],
        );
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_check_hidden_modules_of_auxiliary_callers() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("src/receipt.rs"), RECEIPT).unwrap();
        fs::write(dir.join("src/other.rs"), "// ordinary").unwrap();
        std::os::unix::fs::symlink("../../opaque", dir.join("src/K")).unwrap();
        let mut blobs = Blobs::default();
        for (target, main) in [
            ("src/start.entry", ""),
            ("src/main.rs", r#"#[path="start.entry"] mod shop;"#),
            ("src/main.rs", r#"include!("start.entry");"#),
        ] {
            fs::write(
                dir.join("Cargo.toml"),
                format!("[package]\nname='app'\n[lib]\npath='{target}'"),
            )
            .unwrap();
            fs::write(dir.join("src/main.rs"), main).unwrap();
            for (entry, show) in [
                ("mod other;", true),
                ("mod K;", false),
                ("mod K;", false),
                ("mod ignored;", false),
            ] {
                fs::write(dir.join("src/start.entry"), entry).unwrap();
                let index = rust_index(dir, &mut blobs);
                assert!(index.symbols("src/start.entry").is_none());
                let cards = rust_cards(&index, "src/receipt.rs");
                assert_eq!(cards.contains(&"rust.str::chars"), show, "{target} {entry}");
                assert_eq!(cards.contains(&"rust.Iterator::count"), show);
            }
        }
    }

    #[test]
    fn rust_string_methods_share_an_included_binding_on_each_side() {
        let bind = r#"include!("bridge.in");"#;
        let call = r#"include!("receipt.rs");"#;
        let bridge = ("src/bridge.in", r#"include!("bindings.rs");"#);
        let saved = ("src/support.rs", "pub struct Ticket;");
        let alias = "use crate::{support::{Ticket as r#str}};";
        let sides = [
            ("mod tests { use super::*; }", true),
            (alias, false),
            ("type r#str = crate::support::Ticket;", false),
            ("use crate::support::*;", false),
            ("use std::fmt::Write;", true),
        ];
        for main in [format!("{bind} {call}"), format!("{call} {bind}")] {
            rust_receiver_sides(
                RECEIPT,
                &[saved, bridge, ("src/main.rs", &main)],
                "src/bindings.rs",
                &sides,
            );
        }
        rust_receiver_sides(
            &format!("{RECEIPT}\n{bind}"),
            &[saved, bridge],
            "src/bindings.rs",
            &sides,
        );
        rust_method_sides(
            &[bridge, ("src/main.rs", &format!("{call} {bind}"))],
            "src/bindings.rs",
            &[
                ("use std::fmt::Write;", true),
                ("use shop::{Tally as _};", false),
                ("extern crate helper as core;", false),
                ("// no import", true),
            ],
        );
        rust_method_sides(
            &[(
                "src/main.rs",
                r#"extern crate helper as core; include!("bindings.rs");"#,
            )],
            "src/bindings.rs",
            &[("// no module", true), ("mod receipt;", false)],
        );
        rust_receiver_sides(
            &format!(
                r#"{RECEIPT}
                mod tests {{ include!("unseen.rs"); }}"#
            ),
            &[],
            "Cargo.toml",
            &[("[package]\nname='shop'", true)],
        );
    }

    #[test]
    fn rust_string_methods_read_custom_callers_and_targets_as_evidence_only() {
        let package = "[package]\nname='shop'\nedition='2024'";
        let ordinary = r#"include!("receipt.rs");"#;
        let changed = format!("use support::Ticket as str; {ordinary}");
        for target in ["[lib]", "[[bin]]", "[[example]]", "[[test]]", "[[bench]]"] {
            rust_receiver_sides(
                RECEIPT,
                &[(
                    "Cargo.toml",
                    &format!("{package}\n{target}\nname='shop'\npath='src/main.entry'"),
                )],
                "src/main.entry",
                &[(ordinary, true), (&changed, false), (ordinary, true)],
            );
        }
        rust_receiver_sides(
            RECEIPT,
            &[
                ("Cargo.toml", &format!("{package}\nbuild='src/main.entry'")),
                (
                    "src/main.entry",
                    r#"include!("bindings.data"); include!("receipt.rs");"#,
                ),
            ],
            "src/bindings.data",
            &[
                ("// plain", true),
                ("use shop::Ticket as str;", false),
                ("\0", false),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[(
                "src/sales.rs",
                r#"mod sub { #[path="main.entry"] mod part; }"#,
            )],
            "src/sales/sub/main.entry",
            &[
                (r#"include!("../../receipt.rs");"#, true),
                (
                    r#"use shop::Ticket as str; include!("../../receipt.rs");"#,
                    false,
                ),
            ],
        );
        // Finding another file with the same name is not proof of the
        // directory used by this inline module.
        for (file, decoy) in [
            ("src/sales.rs", "src/sub/main.entry"),
            ("src/main.rs", "src/main/sub/main.entry"),
        ] {
            rust_receiver_sides(
                RECEIPT,
                &[(decoy, "// unrelated")],
                file,
                &[
                    ("mod sub {}", true),
                    (r#"mod sub { #[path="main.entry"] mod part; }"#, false),
                ],
            );
        }
        rust_receiver_sides(
            RECEIPT,
            &[("src/mapped/main.entry", "// other configuration")],
            "src/main.rs",
            &[
                (
                    r#"#[path="mapped"] mod sub { #[path="main.entry"] mod part; }"#,
                    true,
                ),
                (
                    r#"#[cfg_attr(any(), path="mapped")] mod sub { #[path="main.entry"] mod part; }"#,
                    false,
                ),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[],
            "Cargo.toml",
            &[
                (package, true),
                (&format!("{package}\n[lib]\npath='missing.entry'"), false),
            ],
        );
        // An unread bridge can itself include a saved source beside it.
        let other = ("src/Cargo.toml", "[package]\nname='other'");
        rust_receiver_sides(
            RECEIPT,
            &[other, ("shop/Cargo.toml", package)],
            "shop/main.rs",
            &[
                (r#"include!("missing.entry");"#, true),
                (r#"include!("../src/missing.entry");"#, false),
                (r#"#[path="../src/missing.entry"] mod bridge;"#, false),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[other],
            "shop/Cargo.toml",
            &[
                (&format!("{package}\n[lib]\npath='missing.entry'"), true),
                (
                    &format!("{package}\n[lib]\npath='../src/missing.entry'"),
                    false,
                ),
            ],
        );
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_require_the_caller_in_a_linked_directory() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("Cargo.toml"), "[package]\nname='shop'").unwrap();
        fs::write(dir.join("receipt.rs"), RECEIPT).unwrap();
        fs::create_dir(dir.join("saved")).unwrap();
        fs::write(dir.join("saved/other.rs"), "// unrelated").unwrap();
        let link = |name: &str| std::os::unix::fs::symlink("saved", dir.join(name)).unwrap();
        let mut blobs = Blobs::default();
        let mut check = |ordinary| {
            let keys = rust_cards(&rust_index(dir, &mut blobs), "receipt.rs");
            assert_eq!(keys.contains(&"rust.str::chars"), ordinary);
            assert_eq!(keys.contains(&"rust.Iterator::count"), ordinary);
        };
        link("part");
        check(true);
        fs::write(dir.join("main.rs"), "mod r#part;").unwrap();
        check(false);
        fs::write(dir.join("saved/mod.rs"), r#"include!("../receipt.rs");"#).unwrap();
        check(true);
        link("src");
        check(false);
        fs::write(dir.join("saved/main.rs"), r#"include!("../receipt.rs");"#).unwrap();
        check(true);
        fs::write(
            dir.join("saved/main.rs"),
            r#"use support::Ticket as str; include!("../receipt.rs");"#,
        )
        .unwrap();
        check(false);
    }

    #[cfg(unix)]
    #[test]
    fn rust_string_methods_use_saved_link_text_and_the_linked_callers_directory() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for folder in ["src", "shared/nested"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname='shop'\nedition='2024'",
        )
        .unwrap();
        let caller = r#"#[path="../support.rs"] mod support; include!("alias.in");"#;
        fs::write(dir.join("support.rs"), "pub struct Ticket;").unwrap();
        fs::write(dir.join("caller.rs"), caller).unwrap();
        let path = "shared/receipt.rs";
        fs::write(dir.join(path), RECEIPT).unwrap();
        fs::write(dir.join("shared/nested/marker"), "").unwrap();
        symlink("../caller.rs", dir.join("src/main.rs")).unwrap();
        symlink("folder/../receipt.rs", dir.join("src/alias.in")).unwrap();
        symlink("../shared/nested", dir.join("src/folder")).unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader =
            Reader::new(dir, Arc::new(DirectoryStore::new(objects.path()).unwrap())).unwrap();
        let plain = reader.snapshot("WORKTREE").unwrap();
        fs::write(
            dir.join("caller.rs"),
            format!("{caller} use support::Ticket as str;"),
        )
        .unwrap();
        let changed = reader.snapshot("WORKTREE").unwrap();
        fs::remove_file(dir.join("src/alias.in")).unwrap();
        symlink("loop", dir.join("src/alias.in")).unwrap();
        symlink("alias.in", dir.join("src/loop")).unwrap();
        let mut blobs = Blobs::default();
        let alias = rust_snapshot(&reader, &changed, &mut blobs);
        let standard = rust_snapshot(&reader, &plain, &mut blobs);
        assert_eq!(
            rust_cards(&standard, path),
            [
                "rust.str",
                "rust.usize",
                "rust.str::chars",
                "rust.Iterator::count"
            ]
        );
        assert!(
            !rust_cards(&alias, path)
                .iter()
                .any(|key| key.contains("::"))
        );
        assert!(alias.symbols("src/main.rs").is_none());
        assert!(reader.contents(&changed, &["src/main.rs"]).unwrap()[0].is_none());
        assert!(reader.link_texts(&changed, &[path]).unwrap()[0].is_none());
        assert!(std::ptr::eq(
            standard.symbols(path).unwrap(),
            alias.symbols(path).unwrap()
        ));
        // An unreadable alias could hide another inclusion in this package.
        let cycle = rust_index(dir, &mut blobs);
        assert!(rust_cards(&cycle, path).is_empty());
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
                ("#! [no_std]\nmod receipt;", false),
                ("#!/* note */[cfg_attr(all(), no_std)]\nmod receipt;", false),
                ("#! [allow(no_std)]\nmod receipt;", true),
                ("#!/usr/bin/env rust-script [no_std]\nmod receipt;", true),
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
                    // The renamed library no longer replaces a standard name,
                    // but an unseen src/lib.rs can still include this file.
                    (&format!("{manifest}\n[lib]\nname='helper'"), false),
                    (
                        &format!("{manifest}\n[lib]\nname='helper'\npath='src/receipt.rs'"),
                        true,
                    ),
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
    fn rust_string_methods_check_nested_saved_config_and_source_redirects() {
        let manifest = "[package]\nname='shop'\n[dependencies]\nhelper='1'";
        let include = "include=[{path='sub/start.toml'}]";
        let patch = "[patch.crates-io]\nhelper.path='../../external'";
        let replace =
            "[source.crates-io]\nreplace-with='saved'\n[source.saved]\ndirectory='vendor'";
        for name in [".cargo/config", ".cargo/config.toml"] {
            rust_receiver_sides(
                RECEIPT,
                &[
                    ("Cargo.toml", manifest),
                    (name, include),
                    (
                        ".cargo/sub/start.toml",
                        "include=[{path='./next.toml',optional=true}]",
                    ),
                    ("helper/Cargo.toml", "[package]\nname='helper'"),
                ],
                ".cargo/sub/next.toml",
                &[
                    ("[build]\njobs=2", true),
                    ("[patch.crates-io]\nhelper.path='../helper'", true),
                    (patch, false),
                    ("paths=['../../external']", false),
                    ("include=['missing.toml']", false),
                    (
                        "include=['start.toml']\n[source.crates-io]\nreplace-with='a'",
                        false,
                    ),
                    ("[source.crates-io]\nlocal-registry='local'", false),
                    (replace, false),
                    ("invalid toml", false),
                    ("# no overrides", true),
                ],
            );
            rust_method_sides(
                &[("Cargo.toml", manifest)],
                name,
                &[
                    ("# normal", true),
                    (replace, false),
                    ("[source.crates-io]\ndirectory='local'", false),
                    ("include=['../../outside.toml']", false),
                    ("[source.unused]\ndirectory='other'", true),
                ],
            );
        }
        // A decoy at the normalized grandparent says nothing about the
        // package selected through the original sub/../ spelling.
        rust_receiver_sides(
            RECEIPT,
            &[
                ("Cargo.toml", manifest),
                ("helper/Cargo.toml", "[package]\nname='helper'"),
                (
                    ".cargo/settings.toml",
                    "[patch.crates-io]\nhelper.path='helper'",
                ),
            ],
            ".cargo/config.toml",
            &[
                ("include=['settings.toml']", true),
                ("include=['sub/../settings.toml']", false),
            ],
        );
    }

    #[test]
    fn rust_string_methods_scope_replacements_to_consumers_and_their_local_dependencies() {
        let config =
            "[source.crates-io]\nreplace-with='vendor'\n[source.vendor]\ndirectory='../deps'";
        let dep = "[dependencies]\nhelper='1'";
        let indirect = "[dependencies]\nkit.path='../src'";
        rust_receiver_sides(
            RECEIPT,
            &[("Cargo.toml", dep), (".cargo/config", config)],
            "src/Cargo.toml",
            &[("[package]\nname='other'", true), (dep, false)],
        );
        rust_receiver_sides(
            RECEIPT,
            &[("other/Cargo.toml", dep)],
            "src/.cargo/config",
            &[("# no local manifest", true), (config, false)],
        );
        rust_receiver_sides(
            RECEIPT,
            &[
                ("src/Cargo.toml", dep),
                ("shop/Cargo.toml", "[package]\nname='shop'"),
                ("shop/.cargo/config", config),
            ],
            "Cargo.toml",
            &[
                ("[workspace]\nmembers=['shop','src']", false),
                ("[workspace]\nmembers=['src']\nexclude=['shop']", true),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[
                ("src/Cargo.toml", dep),
                ("shop/.cargo/config", config),
                ("bridge/Cargo.toml", indirect),
            ],
            "shop/Cargo.toml",
            &[
                (dep, true),
                (indirect, false),
                ("[dependencies]\nbridge.path='../bridge'", false),
                (
                    "[workspace]\n[workspace.dependencies]\nkit.path='../src'\n[dependencies]\nkit.workspace=true",
                    false,
                ),
                (dep, true),
            ],
        );
        rust_receiver_sides(
            RECEIPT,
            &[
                ("src/Cargo.toml", "[dependencies]\nkit.path='../kit'"),
                ("kit/Cargo.toml", "[package]\nname='kit'"),
                ("src/.cargo/extra.toml", "paths=['../../external']"),
            ],
            "src/.cargo/config",
            &[
                (config, true),
                ("include=['extra.toml']", false),
                (config, true),
            ],
        );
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
                    &root.replace(
                        "members=['nested/*']",
                        "exclude=['nested']\nmembers=['nested/app']",
                    ),
                    true,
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
            // The missing root can include plain.rs with a different
            // binding for str, even without a visible import in plain.rs.
            if package.is_empty() {
                assert!(rust_cards(&linked, "plain.rs").is_empty());
            } else {
                assert_eq!(
                    rust_cards(&linked, "plain.rs"),
                    ["rust.str", "rust.str::chars", "rust.Iterator::count"]
                );
            }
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
        // The independent package keeps the same controls for library
        // aliases. An unseen caller can also include either local file.
        fs::create_dir(dir.join("other")).unwrap();
        fs::write(dir.join("other/Cargo.toml"), "[package]\nname='other'").unwrap();
        for path in ["receipt.rs", "plain.rs"] {
            fs::copy(dir.join(path), dir.join("other").join(path)).unwrap();
        }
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
        let mut shots = vec![(save("vendor", &first), true, true, false)];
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
            shots.push((save("components", &first), false, false, false));
            shots.push((save("components", &other), false, false, false));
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
            shots.push((save(path, &first), false, true, true));
            shots.push((save(path, &other), false, true, true));
        }
        // An unseen src may contain lib.rs, or a crate root with #![no_std].
        for (manifest, plain) in [
            ("[package]\nname='std'", false),
            ("[package]\nname='std'\nautolib=false", true),
            ("[package]\nname='shop'\n[dependencies]\ncore='1'", false),
        ] {
            fs::write(dir.join("Cargo.toml"), manifest).unwrap();
            git(&["add", "Cargo.toml"]);
            shots.push((save("src", &first), false, plain, true));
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
            shots.push((save("src/bridge", &first), expected, true, true));
        }
        let keys = ["rust.str::chars", "rust.Iterator::count"];
        let mut blobs = Blobs::default();
        let mut previous: Option<Index> = None;
        for (shot, imported, plain, hidden_caller) in shots.iter().chain(shots.iter().rev()) {
            let index = rust_snapshot(&reader, shot, &mut blobs);
            if let Some(other) = &previous {
                assert!(std::ptr::eq(
                    index.symbols("receipt.rs").unwrap(),
                    other.symbols("receipt.rs").unwrap()
                ));
            }
            for (path, show) in [
                ("plain.rs", *plain && !hidden_caller),
                ("receipt.rs", *imported && !hidden_caller),
                ("other/plain.rs", *plain),
                ("other/receipt.rs", *imported),
            ] {
                assert_eq!(
                    rust_cards(&index, path),
                    if show { &keys[..] } else { &[] },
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
        fs::create_dir_all(shop.join("src")).unwrap();
        fs::write(shop.join("src/lib.rs"), "").unwrap();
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
