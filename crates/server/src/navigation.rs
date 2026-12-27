//! Batch loader for a review side or a standalone snapshot. Never materialize a checkout.
mod rust_sources;
pub(crate) use rust_sources::{link_texts, through_links};
use rvw_git::{Budgets, Reader, Snapshot};
use rvw_intelligence::{
    Grammar, Limit,
    navigation::{GoManifest, Index, Symbols, UnreadFile, jvm_packages},
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{
        Arc, RwLock, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

// A shared header chooses its grammar from the blob. The same bytes
// under .c or .cpp must still use the language fixed by that suffix.
type Cache = HashMap<(String, Option<Grammar>), Weak<Symbols>>;

pub struct Blobs {
    parsed: Cache,
    // How long one file may take to parse. None means no limit.
    parse_time: Option<Duration>,
    // The blobs that ran out of that time and did not fit since.
    slow: HashMap<String, Slow>,
    // These were in an index once and have no limit any more. Otherwise a busy
    // machine could take their names away again, or make a file come and go
    // without end. This outlives the index, so no id is an allocation of its
    // own: one small block among those of an index keeps its page in memory.
    fitted: HashSet<blake3::Hash>,
    // The blobs that no parse reads, with the reason.
    refused: HashMap<(String, Option<Grammar>), &'static str>,
    /// Estimated retained bytes per side, including the reverse index.
    max_cost: usize,
    /// The estimated bytes of all parsed files that are held, each once.
    pub shared: Arc<AtomicUsize>,
    /// Where `build` counts what its index takes apart from those.
    pub own: Arc<AtomicUsize>,
}

impl Default for Blobs {
    fn default() -> Self {
        Self {
            parsed: Cache::default(),
            parse_time: Some(Duration::from_millis(500)),
            slow: HashMap::new(),
            fitted: HashSet::new(),
            refused: HashMap::new(),
            max_cost: 2560 << 20,
            shared: Arc::default(),
            own: Arc::default(),
        }
    }
}

/// A blob that ran out of time.
#[derive(Clone)]
struct Slow {
    times: usize,
    due: Instant,
}

/// Files from this size on can need longer than the limit on a busy machine.
const LARGE: usize = 32 << 10;

/// How long to wait before a blob is read again, by how often it ran out of
/// time. Busy spells of any length end, so there is always another try. A blob
/// that always needs longer costs less and less.
const AGAIN: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
    Duration::from_secs(240),
];

/// A source file by its path and blob.
pub type Source = (String, String);

/// How many files may run out of time in one `retry`. The next one goes on, so
/// that the files read so far do not wait for all of them.
const SLOW_FILES: usize = 8;
const TIME_LIMIT: &str = "parse time limit";
const SIZE_LIMIT: &str = "index size limit";

/// The part of the size limit that code beyond it leaves to the stylesheets,
/// if they need it: 16 MiB of 2.5 GiB.
const STYLE_SHARE: usize = 160;

/// The most bytes of files too large to index read for the names they spell.
const SCAN_BYTES: usize = 64 << 20;

/// Let glibc give the memory of a dropped index back. A `free` next to the top
/// of an arena shrinks it, but `malloc_trim` does so for the main arena only.
/// Small blocks that wait in fastbins are first merged by `malloc_trim`, and
/// the tens of MiB they set free then stay at the top of the parse workers'
/// arenas. Without fastbins the last `free` of an index merges them. The fixed
/// threshold keeps up to 1 MiB in each arena between batches; glibc would raise
/// it after large index allocations.
///
/// # Safety
/// Call once at daemon startup, before starting any other threads.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub unsafe fn limit_idle_memory() {
    // SAFETY: the caller guarantees single-threaded initialization.
    unsafe {
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20);
        libc::mallopt(libc::M_MXFAST, 0);
    }
}

#[derive(Debug, Default)]
pub struct Stats {
    pub skipped: usize,
    /// Each skipped source file and the limit that skipped it.
    pub skipped_paths: Vec<(String, &'static str)>,
    /// The files skipped by the parse time limit. Which ones depends on the
    /// machine, unlike everything else in an index of one snapshot.
    pub again: Vec<Source>,
    pub limited: bool,
    pub estimated_bytes: usize,
}
type Parsed = Option<Arc<Symbols>>;
fn deadline(parse_time: Option<Duration>) -> Instant {
    // A day stands for no limit and stays far from Instant's range.
    Instant::now() + parse_time.unwrap_or(Duration::from_secs(86_400))
}

/// A path or a readable first line can identify source even when the
/// reader omitted the blob or the rest of it isn't usable text.
fn navigable(path: &str, bytes: Option<&[u8]>) -> Option<Grammar> {
    let first_line = bytes
        .and_then(|b| b.split(|&c| c == b'\n').next())
        .and_then(|line| std::str::from_utf8(line).ok())
        .unwrap_or("");
    Grammar::indexed(path, first_line)
}

fn parse(
    path: &str,
    bytes: Option<&[u8]>,
    cached: &Cache,
    id: &str,
    parse_time: Option<Duration>,
) -> Result<Parsed, &'static str> {
    let Some(grammar) = navigable(path, bytes) else {
        return Ok(None);
    };
    let bytes = bytes.filter(|b| !b.contains(&0)).ok_or("not text")?;
    // Bytes that are not UTF-8 are read as replacement characters, as the
    // viewer shows them.
    let src = String::from_utf8_lossy(bytes);

    let language = cache_language(path, grammar);
    if let Some(symbols) = cached.get(&(id.into(), language)).and_then(Weak::upgrade) {
        return Ok(Some(symbols));
    }
    let deadline = deadline(parse_time);
    match language {
        Some(grammar) => grammar.symbols(&src, deadline),
        None => Grammar::header_symbols(&src, deadline),
    }
    .map(|mut symbols| {
        symbols.replaced = matches!(src, Cow::Owned(_));
        Some(Arc::new(symbols))
    })
    .map_err(|limit| match limit {
        Limit::Size => "file or line too long",
        Limit::Timeout => TIME_LIMIT,
        Limit::Captures => "capture limit",
    })
}

/// The language the path fixes. None for a `.h` file, which is C or C++ by
/// its content.
pub(crate) fn cache_language(path: &str, grammar: Grammar) -> Option<Grammar> {
    (!path.ends_with(".h")).then_some(grammar)
}

/// A Kotlin, Groovy or Scala source, which can declare a class that Java
/// code imports.
fn jvm_source(path: &str) -> bool {
    let extension = path.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(extension, "kt" | "kts" | "groovy" | "gvy" | "scala" | "sc")
}

fn go_manifest(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    match parts.next() {
        Some("go.mod" | "go.work") => true,
        Some("modules.txt") => parts.next() == Some("vendor"),
        _ => false,
    }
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
        let mut dir = directory(path);
        if config {
            // Cargo resolves .cargo/config[.toml] paths from the parent of .cargo.
            dir = directory(dir);
        }
        if self
            .record_packages(snapshot, dir, &manifest, config.then_some(dir))
            .is_none()
        {
            self.unseen = true;
            return;
        }
        if config {
            let initial = CargoConfig {
                owner: dir,
                path,
                base: Some(dir),
            };
            if self.config(snapshot, initial, &manifest).is_none() {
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
        let declared = cargo_targets(&manifest)
            .filter_map(|(folder, target)| target_paths(folder, target, package));
        for paths in build
            .into_iter()
            .map(|p| vec![p.to_owned()])
            .chain(declared)
            .chain(default_run_paths(snapshot, dir, &manifest, package))
        {
            // Bound the alternatives retained until all manifests and link
            // text are available, before resolving them on the same budget.
            self.target_bytes += size_of::<(&str, Vec<String>)>();
            for path in &paths {
                self.target_bytes += dir.len() + path.len() + size_of::<String>();
            }
            if self.target_bytes > rust_sources::PATH_BYTES {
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

        if let Some(package) = package {
            let modern = package.get("edition").is_some_and(modern_edition)
                && cargo_targets(&manifest)
                    .all(|(_, t)| t.get("edition").is_none_or(modern_edition));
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
    /// Parses with no time limit, so that the result does not depend on how
    /// busy the machine is. For tests and developer tools, not for readers.
    pub fn without_time_limit() -> Self {
        Self {
            parse_time: None,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn set_limits(&mut self, time: Option<Duration>, cost: usize) {
        self.parse_time = time;
        self.max_cost = cost;
    }

    /// How large all indexes may be together before those that nobody looks at
    /// go. It fits two releases of Kubernetes and a review of Elasticsearch.
    pub fn max_total(&self) -> usize {
        self.max_cost.saturating_mul(2)
    }

    /// Notes that a blob ran out of time, or could not be used otherwise.
    pub fn put_off(&mut self, id: &str, now: Instant) {
        let times = self.slow.get(id).map_or(0, |slow| slow.times);
        let due = now + AGAIN[times.min(AGAIN.len() - 1)];
        let times = times + 1;
        self.slow.insert(id.into(), Slow { times, due });
    }

    /// When a blob that was left out may be read again. None is at once.
    pub fn due(&self, id: &str) -> Option<Instant> {
        self.slow.get(id).map(|slow| slow.due)
    }

    /// Drops the notes of blobs that no open comparison tried for long.
    pub fn forget(&mut self, now: Instant) {
        self.slow
            .retain(|_, slow| slow.due + AGAIN[AGAIN.len() - 1] > now);
    }

    /// Drops the note of a blob, because an index in use has it.
    pub fn done(&mut self, id: &str) {
        if self.slow.remove(id).is_some() {
            self.fits_always(id);
        }
    }

    fn fits_always(&mut self, id: &str) {
        // A tree that changes for days adds a few bytes for each version.
        if self.fitted.len() >= 10_000 {
            self.fitted.clear();
        }
        self.fitted.insert(blake3::hash(id.as_bytes()));
    }

    /// Drops all that an index is built from. Which files fitted stays known,
    /// because their pages can still be open.
    pub fn clear(&mut self) {
        self.parsed = Cache::default();
        self.slow.clear();
        self.refused.clear();
    }

    /// Reads those of `files` once more that are due, one at a time, and gives
    /// the ones that fit. They are in the cache for the next `build` while the
    /// caller holds them. Their notes stay, so that the waits go on growing if
    /// that index cannot be used.
    pub fn retry(
        &mut self,
        reader: &Reader,
        snapshot: &Snapshot,
        files: &[Source],
        clock: impl Fn() -> Instant,
        cancel: impl Fn() -> bool,
    ) -> Vec<(Source, Arc<Symbols>)> {
        let mut read = vec![];
        let mut late = 0;
        for (path, id) in files {
            if late == SLOW_FILES || cancel() {
                break;
            }
            if self.due(id).is_some_and(|due| due > clock()) {
                continue;
            }
            let time = self
                .parse_time
                .filter(|_| !self.fitted.contains(&blake3::hash(id.as_bytes())));
            let bytes = reader.contents(snapshot, &[path]).ok();
            let bytes = bytes.and_then(|mut bytes| bytes.pop().flatten());
            if let Ok(Some(symbols)) = parse(path, bytes.as_deref(), &self.parsed, id, time) {
                self.fits(path, id, &symbols);
                read.push(((path.clone(), id.clone()), symbols));
            } else {
                self.put_off(id, clock());
                late += 1;
            }
        }
        read
    }

    fn fits(&mut self, path: &str, id: &str, symbols: &Arc<Symbols>) {
        symbols.count_in(&self.shared);
        self.parsed.insert(
            (id.into(), cache_language(path, symbols.grammar())),
            Arc::downgrade(symbols),
        );
    }

    /// What an index holds of this very blob, if it needs nothing else of it.
    fn known(&self, path: &str, id: &str) -> Option<Arc<Symbols>> {
        let key = (id.into(), cache_language(path, navigable(path, None)?));
        let symbols = self.parsed.get(&key).and_then(Weak::upgrade);
        symbols.filter(|s| !s.replaced)
    }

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
        self.build_with(&HashSet::new(), reader, snapshot, changed, index, cancel)
    }

    /// Like `build`, after `retry`. It leaves the files in `late` out without
    /// trying them again, and all notes as they are, because the caller may
    /// still turn the index down.
    pub(crate) fn rebuild(
        &mut self,
        late: &HashSet<&str>,
        reader: &Reader,
        snapshot: &Snapshot,
        changed: &HashSet<&str>,
        index: &RwLock<Index>,
        cancel: impl Fn() -> bool + Sync,
    ) -> anyhow::Result<Stats> {
        let slow = self.slow.clone();
        let stats = self.build_with(late, reader, snapshot, changed, index, cancel);
        self.slow = slow;
        stats
    }

    fn build_with(
        &mut self,
        late: &HashSet<&str>,
        reader: &Reader,
        snapshot: &Snapshot,
        changed: &HashSet<&str>,
        index: &RwLock<Index>,
        cancel: impl Fn() -> bool + Sync,
    ) -> anyhow::Result<Stats> {
        self.parsed.retain(|_, s| s.strong_count() > 0);
        {
            let mut index = index.write().unwrap();
            index.incomplete = true;
            for (path, entry) in snapshot.files() {
                if !matches!(entry.mode, 0o100644 | 0o100755)
                    || !Grammar::detect(path, "").is_some_and(Grammar::navigable)
                    || path.ends_with(".node")
                {
                    index.add_require_blocker(path);
                }
            }
        }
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
        let (counted, mut own) = (self.own.clone(), 0);
        let mut insert = |path: &str, symbols: Arc<Symbols>| {
            own += symbols.len() * 24 + path.len() * 2;
            counted.fetch_max(own, Ordering::Relaxed);
            let mut index = index.write().unwrap();
            index.insert(path.into(), symbols, changed.contains(path));
        };
        let mut cargo = CargoManifests {
            // Allow a full scan for members and default-members combined
            // without multiplying snapshot size by the number of patterns.
            glob_budget: 2 * snapshot.files().len(),
            ..Default::default()
        };
        let mut linked_paths = false;
        let mut sources = rust_sources::Sources::default();
        // Stylesheets come last and take only the room that is left. They
        // must not cost another language its answers. The last files of code
        // are held back until it is known whether all of it fits. If not, the
        // stylesheets take the place of as many of them as they need.
        let style = |path: &str| navigable(path, None) == Some(Grammar::Css);
        let mut styles = 0;
        let mut held: Vec<(&str, Arc<Symbols>, usize)> = vec![];
        let mut full = false;
        let kept = self.max_cost / STYLE_SHARE;
        let files = || snapshot.files().iter();
        let mut entries = files()
            .filter(|(path, _)| !style(path))
            .chain(files().filter(|(path, _)| style(path)))
            .peekable();
        let mut large = vec![];
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        while entries.peek().is_some() {
            if cancel() {
                stats.limited = true;
                return Ok(stats);
            }
            while full && entries.next_if(|(path, _)| !style(path)).is_some() {}
            let mut bytes = 0;
            let mut batch = vec![];
            let limit = reader.budgets().bytes.min(4 << 20);
            while let Some(&(path, e)) = entries.peek() {
                let regular = matches!(e.mode, 0o100644 | 0o100755);
                if !regular || e.unavailable() || e.size > 1 << 20 {
                    let linked = linked_directory(e.mode);
                    if linked {
                        sources.links.push(path);
                    }
                    let name = path.rsplit('/').next().unwrap();
                    // A module directory is named by a Rust identifier.
                    linked_paths |= linked && !name.contains('.');
                    // Without the manifest there is no reliable mapping
                    // from import names to the packages on this side.
                    if regular && cargo_file(path) {
                        let file = UnreadFile::skipped(path, Grammar::Rust, None, &cancel);
                        index.write().unwrap().add_unread(file);
                    }
                    // It declares no names, so it marks only the imports that
                    // depend on it. The go command follows a link here.
                    if go_manifest(path) {
                        let file = UnreadFile::skipped(path, Grammar::Go, Some(b""), &cancel);
                        index.write().unwrap().add_unread(file);
                    }
                    let reason = if e.unavailable() {
                        "unavailable"
                    } else {
                        "over 1 MiB"
                    };
                    if regular && jvm_source(path) {
                        large.push((path.as_str(), None, reason));
                    }
                    if cargo_file(path) || linked && name == ".cargo" {
                        cargo.record(index, snapshot, path, None);
                        if name == "Cargo.toml" {
                            // An unread manifest still marks its package.
                            index.write().unwrap().add_rust_package(path, None);
                        }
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
                    if regular && let Some(grammar) = navigable(path, None) {
                        large.push((path.as_str(), Some(grammar), reason));
                        stats.skipped += 1;
                        stats.skipped_paths.push((path.clone(), reason));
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
            // A tree that changes again and again has a few new files each time.
            let reuse = |path, id| {
                (!late.contains(path))
                    .then(|| self.known(path, id))
                    .flatten()
            };
            let known = batch.iter().map(|(path, id)| reuse(path, id));
            let known = known.collect::<Vec<_>>();
            let new = batch
                .iter()
                .zip(&known)
                .filter(|(_, known)| known.is_none());
            let paths = new.map(|((path, _), _)| *path).collect::<Vec<_>>();
            let mut read = reader.contents(snapshot, &paths)?.into_iter();
            let data = known.iter().map(|known| match known {
                Some(_) => None,
                None => read.next().flatten(),
            });
            let data = data.collect::<Vec<_>>();
            for ((path, _), bytes) in batch.iter().zip(&data) {
                if cargo_file(path) {
                    cargo.record(index, snapshot, path, bytes.as_deref());
                }
                if path.rsplit('/').next() == Some("Cargo.toml") {
                    index
                        .write()
                        .unwrap()
                        .add_rust_package(path, bytes.as_deref());
                }
                if go_manifest(path) {
                    if let Some(text) = bytes {
                        let manifest = GoManifest::parse(path, &String::from_utf8_lossy(text));
                        index.write().unwrap().add_go_manifest(manifest);
                    } else {
                        let file = UnreadFile::skipped(path, Grammar::Go, Some(b""), &cancel);
                        index.write().unwrap().add_unread(file);
                    }
                }
                if jvm_source(path) {
                    let text = bytes.as_deref().map(String::from_utf8_lossy);
                    let packages = text.and_then(|text| jvm_packages(path, &text));
                    index.write().unwrap().add_jvm_packages(packages);
                }
            }
            let cache = &self.parsed;
            let (fitted, parse_time, refused) = (&self.fitted, self.parse_time, &self.refused);
            let process = |i: usize| {
                let (path, id) = batch[i];
                if cancel() {
                    return Ok(None);
                }
                if late.contains(path) {
                    return Err(TIME_LIMIT);
                }
                if known[i].is_some() {
                    return Ok(known[i].clone());
                }
                if let Some(grammar) = navigable(path, data[i].as_deref())
                    && let Some(reason) = refused.get(&(id.into(), cache_language(path, grammar)))
                {
                    return Err(*reason);
                }
                let time = parse_time.filter(|_| !fitted.contains(&blake3::hash(id.as_bytes())));
                parse(path, data[i].as_deref(), cache, id, time)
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
                let handles = (1..workers.min(paths.len()))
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
                if full && !style(path) {
                    continue;
                }
                let cost = result.as_ref().ok().and_then(Option::as_ref);
                let cost = cost.map_or(0, |s| s.estimated_bytes() + s.len() * 24 + path.len() * 2);
                let mut over = stats.estimated_bytes + styles + cost > self.max_cost;
                while over && full && styles + cost <= kept {
                    let Some((.., freed)) = held.pop() else { break };
                    stats.estimated_bytes -= freed;
                    over = stats.estimated_bytes + styles + cost > self.max_cost;
                }
                let symbols = match result {
                    Ok(Some(_)) if over && style(path) => Err(SIZE_LIMIT),
                    Ok(Some(_)) if over => {
                        full = true;
                        continue;
                    }
                    result => result,
                };
                let symbols = match symbols {
                    Ok(Some(s)) => s,
                    Ok(None) => continue,
                    Err(reason) => {
                        let bytes = data[i].as_deref();
                        if let Some(grammar) = navigable(path, bytes) {
                            let file = UnreadFile::skipped(path, grammar, bytes, &cancel);
                            index.write().unwrap().leave_out(file, reason);
                            if bytes.is_some() && ![TIME_LIMIT, SIZE_LIMIT].contains(&reason) {
                                if self.refused.len() >= 10_000 {
                                    self.refused.clear();
                                }
                                let key = (id.into(), cache_language(path, grammar));
                                self.refused.insert(key, reason);
                            }
                        }
                        if reason == TIME_LIMIT {
                            stats.again.push((path.to_owned(), id.to_owned()));
                        }
                        stats.skipped += 1;
                        stats.skipped_paths.push((path.to_owned(), reason));
                        continue;
                    }
                };
                if let Some(bytes) = data[i].as_deref()
                    && symbols.replaced
                {
                    let file = UnreadFile::replaced(path, &symbols, bytes, &cancel);
                    index.write().unwrap().add_unread(file);
                }
                self.fits(path, id, &symbols);
                self.done(id);
                if data[i].as_ref().is_some_and(|bytes| bytes.len() >= LARGE) {
                    self.fits_always(id);
                }
                if symbols.grammar() == Grammar::Rust {
                    sources.has_rust = true;
                    sources
                        .automatic
                        .extend(target_owners(snapshot, path, false).map(|dir| (dir, path)));
                }
                if symbols.has_rust_sources() {
                    sources.callers.push(path);
                }
                if style(path) {
                    styles += cost;
                } else {
                    stats.estimated_bytes += cost;
                    if stats.estimated_bytes > self.max_cost - kept {
                        held.push((path, symbols, cost));
                        continue;
                    }
                }
                insert(path, symbols);
            }
        }
        for (path, symbols, _) in held {
            insert(path, symbols);
        }
        if full {
            stats.limited = true;
            // The partial index still answers, so resolve its imports once.
            let mut index = index.write().unwrap();
            index.finish_go_modules();
            let sources = snapshot.files().iter().filter(|(path, e)| {
                matches!(e.mode, 0o100644 | 0o100755) && navigable(path, None).is_some()
            });
            index.stop(sources.map(|(path, _)| path.as_str()), SIZE_LIMIT);
            stats.estimated_bytes += styles;
            return Ok(stats);
        }
        // Names in files too large to index, up to a total. Past it a file
        // stands for any name in its language.
        let mut budget = SCAN_BYTES;
        let scan = reader.clone().with_budgets(Budgets {
            diff_bytes: SCAN_BYTES,
            ..reader.budgets().clone()
        });
        for (path, grammar, reason) in large {
            let entry = &snapshot.files()[path];
            let size = entry.size as usize;
            let bytes = (!entry.unavailable() && size <= budget && !cancel())
                .then(|| scan.contents(snapshot, &[path]).ok()?.pop().flatten())
                .flatten();
            budget -= bytes.as_ref().map_or(0, |b| b.len());
            if let Some(grammar) = grammar {
                let file = UnreadFile::skipped(path, grammar, bytes.as_deref(), &cancel);
                index.write().unwrap().leave_out(file, reason);
            } else {
                // Only the packages of a Kotlin, Groovy or Scala file count.
                let text = bytes.as_deref().map(String::from_utf8_lossy);
                let packages = text.and_then(|text| jvm_packages(path, &text));
                index.write().unwrap().add_jvm_packages(packages);
            }
        }
        // A skipped source may be the only caller of an included file.
        // It has no parsed edges to put it on the normal work list.
        sources.callers.extend(
            stats
                .skipped_paths
                .iter()
                .map(|(path, _)| path.as_str())
                .filter(|path| Grammar::detect(path, "") == Some(Grammar::Rust)),
        );
        cargo.check_configs(reader, snapshot, &cancel)?;
        let includes =
            sources.collect(reader, snapshot, index, &cargo, &cancel, self.parse_time)?;
        stats.estimated_bytes += includes.estimated_bytes();
        if cancel() || stats.estimated_bytes > self.max_cost {
            stats.limited = true;
            let mut index = index.write().unwrap();
            index.finish_go_modules();
            index.stopped = stats.estimated_bytes > self.max_cost;
            return Ok(stats);
        }
        stats.estimated_bytes += styles;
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
        index.finish_go_modules();
        // File skips are recorded separately for definitions and use lists.
        index.incomplete = snapshot.omitted_count() > 0;
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_git::DirectoryStore;
    use rvw_intelligence::navigation::{Answer, Badge};
    use std::fs;

    // No parse time limit: a busy machine must not change the answers.
    fn blobs() -> Blobs {
        Blobs::without_time_limit()
    }

    fn limited(dir: &std::path::Path, cost: usize) -> (Index, Stats) {
        let objects = tempfile::tempdir().unwrap();
        let store = Arc::new(DirectoryStore::new(objects.path()).unwrap());
        let reader = Reader::new(dir, store).unwrap();
        let shot = reader.snapshot("WORKTREE").unwrap();
        let index = RwLock::new(Index::default());
        let mut blobs = blobs();
        blobs.set_limits(None, cost);
        let stats = blobs.build(&reader, &shot, &HashSet::new(), &index, || false);
        let index = index.into_inner().unwrap();
        // Only what is in the index counts, and files with the same bytes once.
        let own = index
            .parsed()
            .map(|(path, s)| s.len() * 24 + path.len() * 2);
        assert_eq!(blobs.own.load(Ordering::Relaxed), own.sum::<usize>());
        let files: HashMap<_, _> = index.parsed().map(|(_, s)| (Arc::as_ptr(s), s)).collect();
        let shared = files.values().map(|s| s.estimated_bytes()).sum::<usize>();
        assert_eq!(blobs.shared.load(Ordering::Relaxed), shared);
        (index, stats.unwrap())
    }

    #[test]
    fn code_over_the_size_limit_makes_room_for_stylesheets_up_to_a_limit() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        for n in 1000..1800 {
            put(&format!("{n}.ts"), "export const a = 1;\n");
        }
        let read = |index: &Index| {
            let paths: Vec<_> = index.parsed().map(|(path, _)| path.to_owned()).collect();
            let (code, styles): (Vec<_>, Vec<_>) =
                paths.into_iter().partition(|path| path.ends_with(".ts"));
            // Code is left out from the end.
            for (n, path) in code.iter().enumerate() {
                assert_eq!(*path, format!("{}.ts", 1000 + n));
            }
            (code.len(), styles)
        };
        let (index, before) = limited(dir.path(), 1 << 20);
        let (most, _) = read(&index);
        assert!(before.limited, "{most}");
        // With no room to spare.
        let limit = before.estimated_bytes;
        let each = limit / most;
        // One that needs more than the kept part takes none of it.
        put(
            "a-large.css",
            &format!("a {{ {} }}\n", "--a: 1; ".repeat(60)),
        );
        assert_eq!(read(&limited(dir.path(), limit).0), (most, vec![]));
        // Each of these fits into it, but not all of them do.
        for name in ["a.css", "b.css", "c.css"] {
            put(name, &format!("a {{ {} }}\n", "--a: 1; ".repeat(6)));
        }
        let (index, stats) = limited(dir.path(), limit);
        let (now, styles) = read(&index);
        assert_eq!(styles, ["a.css", "b.css"]);
        assert!(now < most && (most - now) * each <= limit / STYLE_SHARE + each);
        assert!(stats.estimated_bytes <= limit);
        assert!(stats.limited && index.stopped && index.incomplete);
        for path in ["a-large.css", "c.css", "1799.ts"] {
            assert_eq!(index.left_out(path), Some(SIZE_LIMIT));
        }
        // Without stylesheets the code keeps all of it.
        for name in ["a-large.css", "a.css", "b.css", "c.css"] {
            fs::remove_file(dir.path().join(name)).unwrap();
        }
        assert_eq!(read(&limited(dir.path(), limit).0), (most, vec![]));
    }

    #[test]
    fn stylesheets_take_only_the_room_that_code_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        // The size of what `include!` finds is counted after the stylesheets.
        put("lib.rs", "mod a { include!(\"part.rs\"); }\nfn f() {}\n");
        put("part.rs", "pub fn g() {}\n");
        put("lib.ts", "export function work() {}\n");
        put("use.ts", "import { work } from './lib';\nwork();\n");
        let build = |cost| limited(dir.path(), cost);
        let answers = |index: &Index| {
            let links =
                ["lib.rs", "lib.ts", "use.ts"].map(|path| index.links(path).collect::<Vec<_>>());
            format!("{} {links:?}", index.incomplete)
        };
        let (code, before) = build(usize::MAX);
        put("a.css", &format!("a {{ {} }}\n", "--a: 1; ".repeat(9)));
        put("m.vue", "<style>a { color: var(--a); }</style>\n");
        let (all, stats) = build(usize::MAX);
        for (cost, left_out) in [
            (before.estimated_bytes, true),
            (stats.estimated_bytes - 1, false),
        ] {
            let (index, stats) = build(cost);
            assert_eq!(answers(&index), answers(&code));
            assert_eq!(index.left_out("a.css"), left_out.then_some(SIZE_LIMIT));
            assert_eq!(stats.skipped > 0, left_out);
            assert!(!index.stopped && !stats.limited);
        }
        assert!(matches!(all.lookup("m.vue", 1, 24), Answer::Matches { .. }));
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

    #[test]
    fn commonjs_respects_files_before_indexes_and_unread_candidates() {
        for (candidate, value, expected) in [
            ("unused", "", "x/index.js"),
            ("x.js", "module.exports = {a() {}}", "x.js"),
            ("x/package.json", r#"{"main":"other.js"}"#, "app.js"),
            ("x.json", "{}", "app.js"),
            ("x.node", "module.exports = {a() {}}", "app.js"),
            ("x.js", "link", "app.js"),
            ("x.js", &" ".repeat(1_200_000), "list"),
        ] {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("x")).unwrap();
            for (path, source) in [
                (
                    "app.js",
                    "const {a} = require('./x');\na()\nconst m = require('./x');\nm.a()\nconst {a: b} = require('./via');\nb()",
                ),
                ("x/index.js", "module.exports = {a() {}}"),
                ("x/other.js", "module.exports = {a() {}}"),
                ("via.js", "module.exports = require('./x')"),
                (candidate, value),
            ] {
                if source == "link" {
                    std::os::unix::fs::symlink("x/other.js", root.path().join(path)).unwrap();
                } else {
                    fs::write(root.path().join(path), source).unwrap();
                }
            }
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs()
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            for (line, col) in [(2, 1), (4, 3), (6, 1)] {
                let result = index.lookup("app.js", line, col);
                let ok = match &result {
                    Answer::Matches {
                        badge: Badge::BestMatches,
                        ..
                    } => expected == "list" || expected == "app.js" && line == 4,
                    Answer::Jump { target, .. } => target.path == expected,
                    Answer::None => expected == "app.js" && line == 4,
                    _ => false,
                };
                assert!(ok, "{candidate} line {line}: {result:?}");
            }
        }
    }

    // Reading a skipped file takes longer the larger it is. A person's request
    // reads the index meanwhile, so the index must not be locked for that.
    #[test]
    fn the_index_answers_while_the_text_of_a_skipped_file_is_read() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let polls = |source: &[u8]| {
            let root = tempfile::tempdir().unwrap();
            fs::write(root.path().join("big.ts"), source).unwrap();
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            let polls = AtomicUsize::new(0);
            let cancel = || {
                polls.fetch_add(1, Ordering::Relaxed);
                assert!(index.try_read().is_ok(), "locked while reading a file");
                false
            };
            blobs()
                .build(&reader, &shot, &HashSet::new(), &index, cancel)
                .unwrap();
            polls.into_inner()
        };
        for (case, unit, [less, more]) in [
            ("over 1 MiB", b" ".as_slice(), [1_100_000, 2_200_000]),
            ("line too long", b" ", [100_000, 1_000_000]),
            ("replaced bytes", b"// \xe9\n", [10, 20_000]),
        ] {
            // The build asks more often only if it asks while it reads.
            assert!(
                polls(&unit.repeat(less)) < polls(&unit.repeat(more)),
                "{case}"
            );
        }
    }

    #[test]
    fn the_index_of_the_next_version_reads_only_new_files_and_answers_alike() {
        let root = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &[u8]| fs::write(root.path().join(name), text).unwrap();
        put("lib.ts", b"export function work() {}\n");
        put("use.ts", b"import { work } from './lib';\nwork();\n");
        put("bytes.ts", b"function size() {}\nf(`${\xe9}`);\nsize();\n");
        put("refused.ts", b"let a;\0");
        put("a.css", b"a { --a: 1; }\n");
        let objects = tempfile::tempdir().unwrap();
        let store = Arc::new(DirectoryStore::new(objects.path()).unwrap());
        let reader = Reader::new(root.path(), store).unwrap();
        let build = |blobs: &mut Blobs| {
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            index.into_inner().unwrap()
        };
        let mut blobs = blobs();
        // With room for the code alone.
        let (_, stats) = limited(root.path(), usize::MAX);
        blobs.set_limits(None, stats.estimated_bytes - 1);
        let first = build(&mut blobs);
        assert_eq!(first.left_out("a.css"), Some(SIZE_LIMIT));
        blobs.set_limits(None, usize::MAX);
        let shot = reader.snapshot("WORKTREE").unwrap();
        for name in ["lib.ts", "bytes.ts", "refused.ts"] {
            let known = shot.files()[name].id.as_str();
            assert_eq!(blobs.known(name, known).is_some(), name == "lib.ts");
        }
        put("use.ts", b"\nimport { work } from './lib';\nwork();\n");
        let next = build(&mut blobs);
        let symbols = |index: &Index| {
            let (_, symbols) = index.parsed().find(|(path, _)| *path == "lib.ts").unwrap();
            Arc::as_ptr(symbols)
        };
        assert_eq!(symbols(&next), symbols(&first));
        for index in [next, build(&mut Blobs::without_time_limit())] {
            let answer = index.lookup("use.ts", 3, 1);
            assert!(matches!(answer, Answer::Jump { target, .. } if target.path == "lib.ts"));
            assert_eq!(index.left_out("refused.ts"), Some("not text"));
            assert_eq!(index.left_out("a.css"), None);
            assert!(index.unsure_at("bytes.ts", 3, 1));
        }
    }

    // A large Kotlin file is read for its packages like any other, and says
    // nothing about the names Java files declare.
    #[test]
    fn a_large_kotlin_file_affects_only_imports_from_its_packages() {
        let java = "package app;\nimport greet.Greeter;\nclass Uses { Greeter g; Uses u; }\n";
        let namesake = "package other;\npublic class Greeter {}\n";
        let pad = "/".repeat((1 << 20) + 1);
        for (kotlin, outside) in [
            ("////".to_owned(), true),
            (pad.clone(), true),
            (format!("package greet\nclass Uses\n{pad}"), false),
        ] {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir_all(root.path().join("app")).unwrap();
            fs::write(root.path().join("app/Uses.java"), java).unwrap();
            fs::write(root.path().join("Greeter.java"), namesake).unwrap();
            fs::write(root.path().join("Big.kt"), &kotlin).unwrap();
            // A link is not a source the index skips.
            std::os::unix::fs::symlink("Big.kt", root.path().join("Link.kt")).unwrap();
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs()
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            let answer = index.lookup("app/Uses.java", 3, 14);
            let size = kotlin.len();
            assert_eq!(matches!(answer, Answer::Outside { .. }), outside, "{size}");
            assert!(!index.unsure_at("app/Uses.java", 3, 14), "{size}");
            assert!(matches!(
                index.lookup("app/Uses.java", 3, 25),
                Answer::Jump { .. }
            ));
            assert!(!index.unsure_at("app/Uses.java", 3, 25), "{size}");
        }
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let index = rust_index(root.path(), &mut blobs());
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let index = rust_index(root.path(), &mut blobs());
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
        let index = rust_snapshot(&reader, &shot, &mut blobs());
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        let mut blobs = blobs();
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
        // More.cs spells this member but not its type, so only a file whose
        // text was not read could change the answer.
        let color = "enum Color { Print } class Use { Color C() => Color.Print; }";
        fs::write(root.path().join("Color.cs"), color).unwrap();
        let print = color.rfind("Print").unwrap() as u32 + 1;
        let mut more = b"namespace N; partial class Widget { void Print(int x) {} }".to_vec();
        let mut blobs = blobs();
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
            // The skipped file marks the names it spells, not the side. One
            // the reader omits could spell any name.
            assert!(!index.incomplete);
            let run = call.find("Run").unwrap() as u32 + 1;
            assert_eq!(index.unsure_at("Run.cs", 1, run), size > capture_limit);
            let jumps = matches!(index.lookup("Color.cs", 1, print), Answer::Jump { .. });
            assert_eq!(jumps, size <= capture_limit);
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

    #[test]
    fn uses_through_a_skipped_default_chain_are_marked() {
        let files = [
            (
                "main.ts",
                "import M from \"./menu\";\nM();\nimport D from \"./d1\";\nD();\n\
                 import L from \"./lib\";\nL();\n",
            ),
            ("menu.ts", "export { default } from \"./impl\";\n"),
            ("impl.ts", "export default function Shown() {}\n"),
            ("d1.ts", "export { default } from \"./d2\";\n"),
            ("d2.ts", "import Dee from \"./d3\";\nexport default Dee;\n"),
            ("d3.ts", "export default function Dee() {}\n"),
            ("lib/index.ts", "export default function Lib() {}\n"),
        ];
        // Where used on each declaration, and from each use.
        let points = [
            ("impl.ts", 1, 25),
            ("d3.ts", 1, 25),
            ("lib/index.ts", 1, 25),
            ("main.ts", 2, 1),
            ("main.ts", 4, 1),
        ];
        let mut blobs = blobs();
        let mut full = Vec::new();
        for skip in ["", "main.ts", "menu.ts", "d1.ts", "d2.ts"] {
            let root = tempfile::tempdir().unwrap();
            let objects = tempfile::tempdir().unwrap();
            for (path, text) in files {
                let long = if path == skip {
                    "x".repeat(16 << 10)
                } else {
                    String::new()
                };
                fs::create_dir_all(root.path().join("lib")).unwrap();
                fs::write(root.path().join(path), format!("{text}// {long}\n")).unwrap();
            }
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            let stats = blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            assert_eq!(stats.skipped, usize::from(!skip.is_empty()));
            let index = index.into_inner().unwrap();
            for (k, &(path, line, column)) in points.iter().enumerate() {
                if path == skip {
                    continue;
                }
                let uses = format!("{:?}", index.references(path, line, column, 0));
                let marked = index.unsure_references(path);
                if skip.is_empty() {
                    assert!(uses.contains("main.ts"), "{path}: {uses}");
                    assert!(!marked, "{path}");
                    full.push(uses);
                } else if uses != full[k] {
                    assert!(marked, "{skip} skipped: {path}:{line}:{column} {uses}");
                }
            }
        }
    }

    #[test]
    fn a_skipped_file_in_a_reexport_chain_marks_the_answers_through_it() {
        let long = format!("\n// {}\n", "x".repeat(16 << 10));
        let main = "import { Card } from \"./barrel\";\nimport Menu from \"./menu\";\n\
                    import { Plain } from \"./plain\";\nimport { A } from \"./b\";\n\
                    import { B } from \"./a\";\nimport { Final } from \"./star.js\";\n\
                    Card(); Menu(); Plain(); A(); B(); Final();\n";
        let files = [
            ("main.ts", main),
            ("barrel.ts", "export { Inner as Card } from \"./middle\";\n"),
            ("middle.ts", "export { Last as Inner } from \"./target\";\n"),
            ("target.ts", "export function Last() {}\n"),
            ("star.ts", "export * from \"./final\";\n"),
            ("final.ts", "export function Final() {}\n"),
            ("menu.ts", "export { default } from \"./impl\";\n"),
            ("impl.ts", "export default function Shown() {}\n"),
            ("plain.ts", "export function Plain() {}\n"),
            // A re-export cycle that gathers from a skipped module.
            ("a.ts", "export * from \"./b\";\nexport function A() {}\n"),
            (
                "b.ts",
                "export * from \"./a\";\nexport * from \"./c\";\nexport function B() {}\n",
            ),
            ("c.ts", "export function C() {}\n"),
        ];
        let calls = ["Card", "Menu", "Plain", "A", "B", "Final"].map(|name| {
            let line = main.lines().last().unwrap();
            let at = line.find(&format!("{name}(")).unwrap();
            (name, at as u32 + 1)
        });
        let mut blobs = blobs();
        let skips = [
            "barrel.ts",
            "middle.ts",
            "target.ts",
            "star.ts",
            "impl.ts",
            "c.ts",
            "",
        ];
        for skip in skips {
            let root = tempfile::tempdir().unwrap();
            let objects = tempfile::tempdir().unwrap();
            for (path, text) in files {
                let text = text.to_owned() + if path == skip { &long } else { "" };
                fs::write(root.path().join(path), text).unwrap();
            }
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let build = |blobs: &mut Blobs| {
                let index = RwLock::new(Index::default());
                blobs
                    .build(&reader, &shot, &HashSet::new(), &index, || false)
                    .unwrap();
                index.into_inner().unwrap()
            };
            let read = |index: &Index, order: Vec<(&'static str, u32)>| {
                let mut seen = order
                    .into_iter()
                    .map(|(name, col)| {
                        let answer = format!("{:?}", index.lookup("main.ts", 7, col));
                        (name, answer, index.unsure_at("main.ts", 7, col))
                    })
                    .collect::<Vec<_>>();
                seen.sort();
                seen
            };
            // Marks and answers do not depend on which module is read first,
            // in a fresh index or in one that has answered before.
            let forward = read(&build(&mut blobs), calls.to_vec());
            let backward = build(&mut blobs);
            assert_eq!(
                read(&backward, calls.iter().rev().copied().collect()),
                forward
            );
            assert_eq!(read(&backward, calls.to_vec()), forward);
            let marked = forward
                .iter()
                .filter(|(_, _, unsure)| *unsure)
                .map(|(name, ..)| *name)
                .collect::<Vec<_>>();
            let expected: &[&str] = match skip {
                "barrel.ts" | "middle.ts" | "target.ts" => &["Card"],
                "star.ts" => &["Final"],
                "impl.ts" => &["Menu"],
                "c.ts" => &["A", "B"],
                _ => &[],
            };
            assert_eq!(marked, expected, "{skip} skipped");
        }
    }

    #[test]
    fn a_csharp_answer_read_between_batches_follows_the_later_batch() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let app = "using N;\nnamespace App { class C { T t; } }\n";
        fs::write(root.path().join("App.cs"), app).unwrap();
        fs::write(root.path().join("T.cs"), "namespace N { class T {} }\n").unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let shot = reader.snapshot("WORKTREE").unwrap();
        // One file per batch, so the reader sees App.cs before T.cs is indexed.
        let reader = reader.with_budgets(Budgets {
            bytes: app.len() + 100,
            ..Default::default()
        });
        let column = app.find("T t").unwrap() - app.find('\n').unwrap();
        let index = RwLock::new(Index::default());
        let early = std::sync::Mutex::new(vec![]);
        blobs()
            .build(&reader, &shot, &HashSet::new(), &index, || {
                if let Ok(index) = index.try_read() {
                    let answer = index.lookup("App.cs", 2, column as u32);
                    early
                        .lock()
                        .unwrap()
                        .push(matches!(answer, Answer::Jump { .. }));
                }
                false
            })
            .unwrap();
        // The early read found nothing, and must not stand once T.cs is in.
        let early = early.into_inner().unwrap();
        assert!(early.contains(&false), "{early:?}");
        let index = index.into_inner().unwrap();
        let answer = index.lookup("App.cs", 2, column as u32);
        assert!(
            matches!(&answer, Answer::Jump { target, .. } if target.path == "T.cs"),
            "{answer:?}"
        );
    }

    fn go_tree() -> (tempfile::TempDir, tempfile::TempDir, Reader) {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        for (path, text) in [
            ("go.mod", "module ex.org/c\n"),
            ("lib/lib.go", "package lib\n\nfunc Find() {}\n"),
            ("e2e/lib/lib.go", "package lib\n\nfunc Find() {}\n"),
            (
                "e2e/app/app.go",
                "package app\n\nimport \"ex.org/c/lib\"\n\nfunc run() { lib.Find(); lib.Find() }\n",
            ),
        ] {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        (root, objects, reader)
    }

    #[test]
    fn a_go_mod_on_one_side_of_a_comparison_moves_only_that_side() {
        let (root, _objects, reader) = go_tree();
        let nested = "module ex.org/c/e2e\nreplace ex.org/c/lib => ./lib\n";
        let mut blobs = blobs();
        let mut sides = vec![];
        for go_mod in [Some(nested), None, Some(nested)] {
            match go_mod {
                Some(text) => fs::write(root.path().join("e2e/go.mod"), text).unwrap(),
                None => fs::remove_file(root.path().join("e2e/go.mod")).unwrap(),
            }
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            (blobs.build(&reader, &shot, &HashSet::new(), &index, || false)).unwrap();
            sides.push(index.into_inner().unwrap());
        }
        let target = |index: &Index| match index.lookup("e2e/app/app.go", 5, 18) {
            Answer::Jump { target, .. } => target.path.to_owned(),
            other => panic!("{other:?}"),
        };
        let targets = sides.iter().map(target).collect::<Vec<_>>();
        assert_eq!(targets, ["e2e/lib/lib.go", "lib/lib.go", "e2e/lib/lib.go"]);
    }

    // The go command follows a link to a manifest, which is not read here.
    #[test]
    fn a_linked_go_manifest_keeps_imports_from_being_sure() {
        for (link, text) in [
            (
                "e2e/go.mod",
                "module ex.org/c/e2e\nreplace ex.org/c/lib => ./lib\n",
            ),
            ("go.work", "go 1.22\n\nuse ./e2e\n"),
        ] {
            let (root, _objects, reader) = go_tree();
            let nested = "module ex.org/c/e2e\nreplace ex.org/c/lib => ./lib\n";
            fs::write(root.path().join("e2e/go.mod"), nested).unwrap();
            let _ = fs::remove_file(root.path().join(link));
            fs::write(root.path().join("linked.txt"), text).unwrap();
            std::os::unix::fs::symlink(root.path().join("linked.txt"), root.path().join(link))
                .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            (blobs().build(&reader, &shot, &HashSet::new(), &index, || false)).unwrap();
            let index = index.into_inner().unwrap();
            let answer = index.lookup("e2e/app/app.go", 5, 18);
            assert!(
                matches!(answer, Answer::Matches { .. }),
                "{link}: {answer:?}"
            );
            assert!(index.unsure_at("e2e/app/app.go", 5, 18), "{link}");
        }
    }
}
