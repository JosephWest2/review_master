//! The saved snapshot covers tracked and visible untracked files. An
//! export can also describe ignored sources that affect answers elsewhere.
use super::*;
use crate::indexing::{Seen, Transfer};
use anyhow::Context;
use rvw_git::diagnostic;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    os::unix::fs::MetadataExt,
    time::{Duration, SystemTime},
};

pub(crate) const CHANGED: &str = "Files changed while the index was building.";
type Hashes = HashMap<String, String>;

fn changed(name: &str, how: &str) -> anyhow::Error {
    anyhow::anyhow!("{CHANGED} {} {how}. Build again.", diagnostic(name))
}

/// Fails with the name of a file that only one side has, or that differs.
pub(super) fn same<'a, V: PartialEq + 'a>(
    before: impl IntoIterator<Item = (&'a String, &'a V)>,
    after: impl IntoIterator<Item = (&'a String, &'a V)>,
) -> Result<()> {
    let mut before: BTreeMap<_, _> = before.into_iter().collect();
    for (name, value) in after {
        match before.remove(name) {
            None => return Err(changed(name, "was added")),
            Some(old) if old != value => return Err(changed(name, "changed")),
            _ => {}
        }
    }
    match before.pop_first() {
        Some((name, _)) => Err(changed(name, "was removed")),
        None => Ok(()),
    }
}

fn digest(root: &Path, name: &str) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    let n = std::io::copy(
        &mut Reader::index_input(root, name)?.take((128 << 20) + 1),
        &mut hash,
    )?;
    ensure!(n <= 128 << 20, "Index input too large");
    Ok(hash.finalize().to_string())
}

fn manifest(name: &str) -> bool {
    matches!(
        name.rsplit('/').next(),
        Some("Cargo.toml" | "Cargo.lock" | "rust-project.json")
    )
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Built {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub seconds: u64,
    pub language: String,
    /// The directory it was built in. Empty in indexes from before there
    /// was a choice, which means the root.
    #[serde(default)]
    pub project: String,
    pub version: String,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub resolution: crate::indexing::Resolution,
    /// Nobody asked for it by name, and a project around it covers it.
    #[serde(default)]
    pub automatic: bool,
    /// The checkout whose settings held then, and the caller's variables in
    /// that a later build can have. Empty in indexes from before they were kept.
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub given: Vec<(String, String)>,
    /// The caller's variables that change the index, but can hold a password.
    #[serde(default)]
    pub named: Vec<String>,
    /// What an index of this build holds. Zero in those from before a count.
    #[serde(default)]
    pub format: u32,
}

/// Count up when a build finds more or other answers in the same code. A
/// build request then builds again. Until that an older index still answers.
fn format(language: &str) -> u32 {
    match language {
        "go" | "python" => 4,
        _ => 3,
    }
}

pub(crate) struct Inputs {
    saved: Snapshot,
    pub(super) transfer: Arc<Transfer>,
    stamps: rvw_git::IndexStamps,
    ignored: Hashes,
    /// Other worktrees among those, where an agent can work meanwhile.
    pub worktrees: BTreeSet<String>,
    pub built: Built,
}

/// These decide how Cargo builds the code, and with it what names mean.
fn cargo_setting(name: &str) -> bool {
    let settings = [
        ".cargo/config.toml",
        ".cargo/config",
        "rust-toolchain.toml",
        "rust-toolchain",
    ];
    settings.iter().any(|s| Path::new(name).ends_with(s))
}

fn relevant(language: &str, name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or_default();
    match language {
        "typescript" => matches!(
            ext,
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "json" | "svelte"
        ),
        "python" => matches!(
            ext,
            "py" | "pyi" | "toml" | "cfg" | "json" | "typed" | "pth"
        ),
        "go" => matches!(
            ext,
            "go" | "mod" | "sum" | "work" | "c" | "h" | "s" | "syso"
        ),
        // The project's own build writes to these, and an index build does
        // not read them. A package below src can have any of the names.
        "java" => {
            let output = |d| matches!(d, "target" | "build" | "out" | "bin" | ".gradle");
            let mut above = name.split('/').take_while(|d| *d != "src");
            // Maven's own options and the wrapper scripts, whatever the extension.
            let own = |d| matches!(d, ".mvn" | "mvnw" | "gradlew");
            let ext = if name.split('/').any(own) { "xml" } else { ext };
            matches!(
                ext,
                "java"
                    | "kt"
                    | "kts"
                    | "groovy"
                    | "gradle"
                    | "xml"
                    | "properties"
                    | "toml"
                    | "lockfile"
                    | "jar"
                    | "aar"
                    | "proto"
                    | "avsc"
                    | "g4"
                    | "xsd"
                    | "wsdl"
            ) && !above.any(|d| output(d) || d == "node_modules")
        }
        // obj and bin are what a build writes, and an index build does not read them.
        "csharp" => {
            let output = |d| matches!(d, "obj" | "bin" | "node_modules");
            let known = matches!(
                ext,
                "cs" | "csproj"
                    | "sln"
                    | "slnx"
                    | "props"
                    | "targets"
                    | "tasks"
                    | "rsp"
                    | "ruleset"
                    | "editorconfig"
                    | "globalconfig"
                    | "json"
                    | "config"
                    | "xml"
                    | "resx"
                    | "razor"
                    | "cshtml"
                    | "xaml"
                    | "proto"
                    | "snk"
                    | "dll"
            );
            (known || name.ends_with(".Config")) && !name.split('/').any(output)
        }
        _ => name.ends_with(".rs") || manifest(name),
    }
}

/// Whether this is a worktree of a repository. A submodule has such a link too,
/// but a Git directory of its own.
fn worktree(directory: &Path) -> bool {
    let link = fs::read_to_string(directory.join(".git")).unwrap_or_default();
    let git = link.strip_prefix("gitdir:").map(str::trim);
    git.is_some_and(|git| directory.join(git).join("commondir").is_file())
}

/// Asks for each worktree in the repository whether its files count.
fn ignored_files(
    root: &Path,
    saved: &Snapshot,
    language: &str,
    mut counts: impl FnMut(&str) -> bool,
) -> Result<Hashes> {
    let mut ignored = Hashes::new();
    let mut dirs = vec![(root.to_owned(), false)];
    while let Some((dir, other)) = dirs.pop() {
        let listing = || format!("Cannot list index inputs in {dir:?}");
        let entries = match fs::read_dir(&dir) {
            // An agent can remove it at any time.
            Err(_) if other => continue,
            entries => entries.with_context(listing)?,
        };
        for entry in entries {
            let entry = entry.with_context(listing)?;
            let path = entry.path();
            let context = || format!("Cannot read index input {path:?}");
            let kind = entry.file_type().with_context(context)?;
            if kind.is_dir() && !entry.file_name().eq_ignore_ascii_case(".git") {
                let name = path.strip_prefix(root)?.to_str();
                let found = worktree(&path);
                if !found || name.is_some_and(&mut counts) {
                    dirs.push((path, other || found));
                }
            } else if kind.is_file()
                && let Some(name) = path.strip_prefix(root)?.to_str()
                && !saved.files().contains_key(name)
                && relevant(language, name)
            {
                let hash = match digest(root, name) {
                    Err(_) if other => String::new(),
                    hash => hash.with_context(context)?,
                };
                ignored.insert(name.to_owned(), hash);
            }
        }
    }
    Ok(ignored)
}

/// The directories around a file, down to "" for the repository.
fn above(name: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(
        name.rsplit_once('/').map(|(dir, _)| dir).or(Some("")),
        |dir| (!dir.is_empty()).then(|| dir.rsplit_once('/').map_or("", |(dir, _)| dir)),
    )
}

/// The directory a build script wrote this to for Cargo.
fn output(name: &str) -> Option<&str> {
    let builds = name.find("/build/")? + "/build".len();
    let out = name[builds..].find("/out/")? + "/out".len();
    Some(&name[..builds + out])
}

fn generated(name: &str) -> bool {
    name.ends_with(".rs") && output(name).is_some()
}

/// cargo clean removes generated sources without changing any.
fn cleaned(root: &Path, name: &str) -> bool {
    generated(name) && root.join(name).symlink_metadata().is_err()
}

/// Generated code that is not what rust-analyzer loaded. It loads the code
/// once it has run the build scripts, and those can write it first.
fn rewritten<'a>(
    root: &Path,
    before: &Hashes,
    now: &'a Hashes,
    loaded: SystemTime,
) -> Option<&'a str> {
    // Cargo's directory for one run of a script, such as build/fruit-0f1e.
    // A script can make the output directory in it again.
    let run = |name: &'a str| output(name)?.strip_suffix("/out");
    let package = |name: &'a str| {
        let (_, directory) = run(name)?.rsplit_once('/')?;
        Some(directory.rsplit_once('-').map_or(directory, |(p, _)| p))
    };
    let new = |name: &'a str| {
        let directory = run(name).map(|run| fs::metadata(root.join(run)));
        directory.is_some_and(|d| d.and_then(|d| d.created()).is_ok_and(|t| t > loaded))
    };
    let later = |name: &str| {
        fs::metadata(root.join(name)).is_ok_and(|file| {
            // A copy can bring an old modification time along.
            let changed = Duration::new(file.ctime().max(0) as u64, file.ctime_nsec() as u32);
            SystemTime::UNIX_EPOCH + changed > loaded
        })
    };
    let names = || now.keys().map(String::as_str);
    let written: Vec<_> = names()
        .filter(|name| before.get(*name) != now.get(*name) && later(name))
        .collect();
    // Another build, such as one for release, has a new directory beside the
    // one rust-analyzer used. Without that one, this can be its replacement.
    let mut kept = None;
    written.into_iter().find(|name| {
        before.contains_key(*name)
            || !new(name)
            || !kept
                .get_or_insert_with(|| -> std::collections::HashSet<_> {
                    names().filter(|name| !new(name)).map(package).collect()
                })
                .contains(&package(name))
    })
}

/// rust-analyzer reads these for its answers and leaves them out of its export.
fn generated_sources(root: &Path, saved: &Snapshot) -> Hashes {
    let mut found = Hashes::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        // Another cargo can remove its work directories during this.
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let Some(name) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                continue;
            };
            if kind.is_dir() {
                // A checkout inside this one builds for itself. A build script
                // can still fetch one.
                if output(&format!("{name}/")).is_some() || !path.join(".git").exists() {
                    dirs.push(path);
                }
            } else if kind.is_file()
                && generated(name)
                && !saved.files().contains_key(name)
                && let Ok(hash) = digest(root, name)
            {
                found.insert(name.to_owned(), hash);
            }
        }
    }
    found
}

/// Saved links to a single file that nothing else here compares, such as one
/// outside the repository. The link itself stays the same when that changes.
fn unsaved_targets(
    root: &Path,
    saved: &Snapshot,
    ignored: &Hashes,
    language: &str,
) -> Vec<PathBuf> {
    let base = root.canonicalize().unwrap_or_default();
    let compared = |file: &Path| {
        let name = file.strip_prefix(&base).ok().and_then(Path::to_str);
        name.is_some_and(|n| saved.files().contains_key(n) || ignored.contains_key(n))
    };
    let links = saved.files().iter();
    links
        .filter(|(name, entry)| entry.mode == 0o120000 && relevant(language, name))
        .map(|(name, _)| root.join(name))
        .filter(|link| {
            let target = link.canonicalize();
            target.is_ok_and(|file| file.is_file() && !compared(&file))
        })
        .collect()
}

impl Inputs {
    pub(crate) fn capture(
        root: &Path,
        saved: Snapshot,
        transfer: Arc<Transfer>,
        language: &'static str,
    ) -> Result<Self> {
        let mut worktrees = BTreeSet::new();
        let ignored = ignored_files(root, &saved, language, |name| {
            worktrees.insert(name.to_owned());
            true
        })?;
        let stamps = Reader::index_stamps(root, &saved)?;
        let mut resolution = crate::indexing::Resolution::default();
        resolution.cargo.asked = ignored
            .keys()
            .any(|name| name.ends_with("/Cargo.toml") || name.ends_with(".rs") && !generated(name));
        for link in unsaved_targets(root, &saved, &ignored, language) {
            resolution.record(link)?;
        }
        Ok(Self {
            saved,
            stamps,
            transfer,
            ignored,
            worktrees,
            built: Built {
                language: language.to_owned(),
                project: ".".into(),
                format: format(language),
                resolution,
                ..Default::default()
            },
        })
    }

    /// Every input, with its Git mode if it is saved. Without other worktrees.
    pub(crate) fn files(&self) -> impl Iterator<Item = (&String, Option<u32>)> {
        let saved = self.saved.files().iter().map(|(p, e)| (p, Some(e.mode)));
        let own = |p: &&String| !above(p).any(|dir| self.worktrees.contains(dir));
        saved.chain(self.ignored.keys().filter(own).map(|p| (p, None)))
    }

    pub(super) fn check_saved(&self, snapshot: &Snapshot) -> Result<()> {
        let source = |p: &String| manifest(p) || p.ends_with(".rs") || cargo_setting(p);
        let mut sources = self.saved.files().iter();
        let differs = sources.find(|(p, e)| source(p) && snapshot.files().get(*p) != Some(*e));
        if let Some((name, _)) = differs {
            return Err(changed(name, "changed"));
        }
        // Cargo and build scripts write some during a build.
        let new = |p: &&String| {
            source(p) && !p.ends_with("Cargo.lock") && !generated(p) && !self.known(p)
        };
        match snapshot.files().keys().find(new) {
            Some(name) => Err(changed(name, "was added")),
            None => Ok(()),
        }
    }

    /// The recorded file behind a name the indexer reached through a link.
    /// Only saved links are followed, by their saved text, so the answer is
    /// inside the repository and every step to it is compared as well.
    fn target<'a>(
        &'a self,
        root: &Path,
        reader: &Reader,
        links: &mut Option<HashMap<&'a str, String>>,
        name: &str,
    ) -> Result<String> {
        if links.is_none() {
            *links = Some(crate::navigation::link_texts(reader, &self.saved)?);
        }
        let links = links.as_ref().unwrap();
        let target = crate::navigation::through_links(&self.saved, links, name);
        let target = target.as_deref().unwrap_or(name);
        if self.saved.files().contains_key(target) || self.ignored.contains_key(target) {
            return Ok(target.to_owned());
        }
        if relevant(&self.built.language, target) && Reader::index_input(root, target).is_ok() {
            return Err(changed(target, "was added"));
        }
        anyhow::bail!(
            "Cannot check that {} stayed the same while the index was building. It is \
             neither a saved file nor an ignored source, and no saved link leads from it to \
             one. Leave it out in the project's configuration and build again.",
            diagnostic(name)
        );
    }

    fn known(&self, name: &str) -> bool {
        self.saved.files().contains_key(name) || self.ignored.contains_key(name)
    }

    /// The closest directory around a file with a manifest when the build began.
    fn closest<'a>(&self, name: &'a str) -> Option<&'a str> {
        above(name).find(|dir| match *dir {
            "" => self.known("Cargo.toml"),
            dir => self.known(&format!("{dir}/Cargo.toml")),
        })
    }

    pub(super) fn verify(
        &self,
        root: &Path,
        reader: &Reader,
        snapshot: &Snapshot,
        docs: &[String],
        conn: &Connection,
    ) -> Result<()> {
        if let Some(reason) = self.built.resolution.changed(&mut Seen::new()) {
            anyhow::bail!("{CHANGED} {} Build again.", diagnostic(&reason));
        }
        // Another worktree matters if the indexer read something there. One around
        // it then counts as well.
        let mut built = self.built.clone();
        let read = &mut built.resolution.worktrees;
        for name in read.clone() {
            let around = above(&name).filter(|dir| self.worktrees.contains(*dir));
            read.extend(around.map(str::to_owned));
        }
        let read = &built.resolution.worktrees;
        let mut ignored = self.ignored.clone();
        if self.built.language != "rust" {
            same(self.saved.files(), snapshot.files())?;
            ignored.retain(|name, _| {
                above(name).all(|dir| !self.worktrees.contains(dir) || read.contains(dir))
            });
            let counts = |name: &str| read.contains(name);
            let now = ignored_files(root, snapshot, &self.built.language, counts)?;
            same(&ignored, &now)?;
        }
        let mut extra = Hashes::new();
        let mut links = None;
        let mut sources = vec![];
        for name in docs {
            if crate::indexing::recipe(&self.built.language).is_some_and(|r| r.copy)
                && !self.known(name)
                && !above(name).any(|dir| self.known(dir))
            {
                // Generated in the private copy from the inputs checked here.
                // The import left it out.
                continue;
            }
            sources.push(if self.known(name) {
                name.clone()
            } else {
                self.target(root, reader, &mut links, name)?
            });
        }
        // Leave out a package only when Cargo is known not to read it, such as
        // those in a worktree that an agent works in. A manifest can matter
        // to the ones below it.
        let cargo = &self.built.resolution.cargo;
        let base = root.canonicalize().unwrap_or_default();
        let here = |directories: &BTreeSet<PathBuf>| -> BTreeSet<String> {
            let here = directories
                .iter()
                .filter_map(|d| d.strip_prefix(&base).ok());
            here.filter_map(|d| d.to_str().map(str::to_owned)).collect()
        };
        let [mut packages, workspaces] = [&cargo.directories, &cargo.workspaces].map(here);
        let mut unread = BTreeSet::new();
        if cargo.complete {
            let manifests = self.ignored.keys().filter(|name| manifest(name));
            unread.extend(manifests.filter_map(|name| self.closest(name)));
            // Cargo looks for a workspace in the root too.
            let read = |dir: &str| packages.union(&workspaces).any(|read| inside(read, dir));
            unread.retain(|dir| !dir.is_empty() && !read(dir));
        }
        let unread = |name: &str| self.closest(name).is_some_and(|dir| unread.contains(dir));
        // The export has no documents for some packages, but their code
        // decides what names elsewhere mean.
        for directory in sources.iter().filter_map(|name| self.closest(name)) {
            packages.remove(directory);
        }
        let of_unlisted = |name: &str| {
            name.ends_with(".rs")
                && !generated(name)
                && self.closest(name).is_some_and(|dir| packages.contains(dir))
        };
        let manifests = || {
            let all = self.saved.files().keys().chain(self.ignored.keys());
            all.filter(|name| manifest(name) && !unread(name))
        };
        let unlisted = self.ignored.keys().filter(|name| of_unlisted(name));
        for name in sources.iter().chain(manifests()).chain(unlisted) {
            if let Some(entry) = self.saved.files().get(name) {
                if snapshot.files().get(name) != Some(entry) {
                    return Err(changed(name, "changed"));
                }
            } else {
                let before = &self.ignored[name];
                if digest(root, name).as_ref().ok() != Some(before) {
                    return Err(changed(name, "changed"));
                }
                extra.insert(name.clone(), before.clone());
            }
        }
        // Cargo may create the first lock file, even in an ignored location.
        for name in manifests().filter(|p| p.ends_with("Cargo.toml")) {
            let lock = format!("{}Cargo.lock", name.trim_end_matches("Cargo.toml"));
            if !snapshot.files().contains_key(&lock) && root.join(&lock).is_file() {
                extra.entry(lock.clone()).or_insert(digest(root, &lock)?);
            }
        }
        if self.built.language == "rust" {
            // Build scripts can have written these after the capture. The
            // code itself must not change once it is loaded.
            let now = generated_sources(root, snapshot);
            if let Some(loaded) = self.built.resolution.loaded
                && let Some(name) = rewritten(root, &self.ignored, &now, loaded)
            {
                return Err(changed(name, "changed"));
            }
            // What cargo clean removed meanwhile was read all the same.
            let before = self.ignored.iter();
            let before = before.filter(|(name, _)| cleaned(root, name));
            extra.extend(before.map(|(name, hash)| (name.clone(), hash.clone())));
            extra.extend(now);
        }
        let stamps = Reader::index_stamps(root, &self.saved)?;
        if let Some(name) = stamps.difference(&self.stamps, &self.saved) {
            return Err(changed(
                name,
                "was touched or replaced, so the indexer may have read other contents",
            ));
        }
        conn.execute(
            "CREATE TABLE inputs (hashes TEXT, build TEXT, dependencies TEXT, repo TEXT, tree TEXT)",
            [],
        )?;
        conn.execute(
            "INSERT INTO inputs VALUES (?,?,?,?,?)",
            params![
                serde_json::to_string(&extra)?,
                serde_json::to_string(&built)?,
                if self.built.language == "rust" {
                    None
                } else {
                    Some(serde_json::to_string(&ignored)?)
                },
                root.to_str(),
                snapshot.tree()
            ],
        )?;
        Ok(())
    }
}

impl Database {
    pub(crate) fn report(&self) -> Option<Value> {
        let reader = self.reader.lock().ok()?;
        let text: String = reader
            .conn
            .query_row("SELECT report FROM publication", [], |r| r.get(0))
            .ok()?;
        serde_json::from_str(&text).ok()
    }

    pub(crate) fn changed(&self, scope: &str, seen: &mut Seen) -> Option<String> {
        if let Some(built) = &self.built {
            if built.language != "rust" && built.resolution.environment.is_empty() {
                return Some(
                    "Index out of date. It has no record of the dependencies it was built with."
                        .into(),
                );
            }
            if self.outdated {
                return Some(
                    "Index out of date. It has no record of nested TypeScript projects.".into(),
                );
            }
            if let Some(reason) = built.resolution.changed(seen) {
                return Some(reason);
            }
        }
        let root = Path::new(scope);
        self.extra
            .as_ref()?
            .iter()
            .find(|(name, expected)| {
                digest(root, name).as_ref().ok() != Some(*expected) && !cleaned(root, name)
            })
            .map(|(name, _)| format!("Index out of date. {name} changed."))
    }

    pub(crate) fn reusable(&self, scope: &str, snapshot: &Snapshot) -> bool {
        let current = self
            .built
            .as_ref()
            .is_some_and(|b| b.format == format(&b.language));
        if !current || self.extra.is_none() || self.changed(scope, &mut Seen::new()).is_some() {
            return false;
        }
        // An equal tree says nothing about a source that may have changed.
        let sources = self.paths.iter().map(|(name, ..)| name);
        if sources
            .into_iter()
            .any(|name| snapshot.uncertain().contains(name))
        {
            return false;
        }
        let Some(built) = self.built.as_ref().filter(|b| b.language != "rust") else {
            return true;
        };
        // Recheck the complete dependency tree on a build request. Reading
        // it on every hover would cost more than the navigation itself.
        let Ok(reader) = self.reader.lock() else {
            return false;
        };
        let Ok(saved) = reader
            .conn
            .query_row("SELECT dependencies FROM inputs", [], |row| {
                row.get::<_, String>(0)
            })
        else {
            return false;
        };
        let counts = |name: &str| built.resolution.worktrees.contains(name);
        let now = ignored_files(Path::new(scope), snapshot, &built.language, counts);
        serde_json::from_str::<Hashes>(&saved).is_ok_and(|saved| now.is_ok_and(|now| now == saved))
    }
}
