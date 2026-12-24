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

const CHANGED: &str = "Files changed while the index was building.";
type Hashes = HashMap<String, String>;

fn changed(name: &str, how: &str) -> anyhow::Error {
    anyhow::anyhow!("{CHANGED} {} {how}. Build again.", diagnostic(name))
}

/// Fails with the name of a file that only one side has, or that differs.
fn same<'a, V: PartialEq + 'a>(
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

/// The indexer read the checkout, not a saved copy, so nothing there may move.
pub(super) fn same_checkout(before: &Snapshot, after: &Snapshot) -> Result<()> {
    if before.tree() != after.tree() {
        same(before.files(), after.files())?;
    }
    ensure!(
        before.tree() == after.tree() && before.checkout() == after.checkout(),
        "Another commit was checked out while the index was building. Build again."
    );
    Ok(())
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

#[derive(Default, serde::Serialize, serde::Deserialize)]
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
    /// It has a record of the Rust code that build scripts wrote.
    #[serde(default)]
    pub generated: bool,
}

pub(crate) struct Inputs {
    saved: Snapshot,
    pub(super) transfer: Arc<Transfer>,
    stamps: rvw_git::IndexStamps,
    ignored: Hashes,
    /// Checkouts with Cargo manifests inside this one, such as worktrees that
    /// agents keep here and dependencies. A build can read any of them.
    checkouts: BTreeSet<String>,
    pub built: Built,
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
        _ => name.ends_with(".rs") || manifest(name),
    }
}

fn ignored_files(root: &Path, saved: &Snapshot, language: &str) -> Result<Hashes> {
    let mut ignored = Hashes::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        let listing = || format!("Cannot list index inputs in {dir:?}");
        for entry in fs::read_dir(&dir).with_context(listing)? {
            let entry = entry.with_context(listing)?;
            let path = entry.path();
            let context = || format!("Cannot read index input {path:?}");
            let kind = entry.file_type().with_context(context)?;
            if kind.is_dir() && !entry.file_name().eq_ignore_ascii_case(".git") {
                dirs.push(path);
            } else if kind.is_file()
                && let Some(name) = path.strip_prefix(root)?.to_str()
                && !saved.files().contains_key(name)
                && relevant(language, name)
            {
                ignored.insert(name.to_owned(), digest(root, name).with_context(context)?);
            }
        }
    }
    Ok(ignored)
}

fn nested_checkouts(root: &Path, ignored: &Hashes) -> BTreeSet<String> {
    let manifests = ignored.keys().filter(|name| manifest(name));
    let directories: BTreeSet<_> = manifests.flat_map(|name| above(name)).collect();
    let nested = |dir: &&str| {
        // A build script can fetch one into its output.
        !dir.is_empty()
            && output(&format!("{dir}/")).is_none()
            && root.join(dir).join(".git").exists()
    };
    let nested = directories.into_iter().filter(nested);
    nested.map(str::to_owned).collect()
}

/// The directories around a file, down to "" for the repository.
fn above(name: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(
        name.rsplit_once('/').map(|(dir, _)| dir).or(Some("")),
        |dir| (!dir.is_empty()).then(|| dir.rsplit_once('/').map_or("", |(dir, _)| dir)),
    )
}

/// Every text in a manifest that could name another package. The members
/// that a workspace excludes are the one list of paths that Cargo leaves out.
fn texts(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::String(text) => found.push(text.clone()),
        Value::Array(all) => all.iter().for_each(|v| texts(v, found)),
        Value::Object(table) => {
            let all = table.iter().filter(|(key, _)| *key != "exclude");
            all.for_each(|(_, v)| texts(v, found));
        }
        _ => {}
    }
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
            if kind.is_dir() && !entry.file_name().eq_ignore_ascii_case(".git") {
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
        let ignored = ignored_files(root, &saved, language)?;
        let checkouts = if language == "rust" {
            nested_checkouts(root, &ignored)
        } else {
            BTreeSet::new()
        };
        let stamps = Reader::index_stamps(root, &saved)?;
        let mut resolution = crate::indexing::Resolution::default();
        for link in unsaved_targets(root, &saved, &ignored, language) {
            resolution.record(link)?;
        }
        Ok(Self {
            saved,
            stamps,
            transfer,
            ignored,
            checkouts,
            built: Built {
                language: language.to_owned(),
                project: ".".into(),
                generated: true,
                resolution,
                ..Default::default()
            },
        })
    }

    pub(super) fn check_saved(&self, snapshot: &Snapshot) -> Result<()> {
        let mut sources = self.saved.files().iter();
        let differs = sources.find(|(p, e)| {
            (manifest(p) || p.ends_with(".rs")) && snapshot.files().get(*p) != Some(*e)
        });
        if let Some((name, _)) = differs {
            return Err(changed(name, "changed"));
        }
        ensure!(
            self.saved.checkout() == snapshot.checkout(),
            "Another commit was checked out while the index was building. Build again."
        );
        Ok(())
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

    /// The directories of the manifests behind these sources: the ones around
    /// them and, from there, every package that a manifest names by path. An
    /// export leaves out packages outside the project it was made for.
    fn packages(&self, root: &Path, sources: &[String]) -> BTreeSet<String> {
        let base = root.canonicalize().unwrap_or_default();
        let mut found = BTreeSet::new();
        let mut names = sources.to_vec();
        while let Some(name) = names.pop() {
            for dir in above(&name) {
                if !found.insert(dir.to_owned()) {
                    break;
                }
                let mut named = vec![];
                for file in ["Cargo.toml", ".cargo/config.toml", "rust-project.json"] {
                    let text = fs::read_to_string(root.join(dir).join(file)).unwrap_or_default();
                    let value = if file.ends_with(".toml") {
                        toml::from_str(&text).ok()
                    } else {
                        serde_json::from_str(&text).ok()
                    };
                    texts(&value.unwrap_or_default(), &mut named);
                }
                for text in named {
                    let path = root.join(dir).join(text);
                    // Its links lead elsewhere. Without them it can be named
                    // even if it is gone by now.
                    let real = path.canonicalize().ok();
                    let real = real.as_deref().and_then(|p| p.strip_prefix(&base).ok());
                    let mut plain = PathBuf::new();
                    for part in path.components() {
                        match part {
                            std::path::Component::ParentDir => drop(plain.pop()),
                            part => plain.push(part),
                        }
                    }
                    let plain = plain.strip_prefix(root).ok();
                    let paths = [real, plain].into_iter().flatten().filter_map(Path::to_str);
                    // It can be a package's directory or a file in one.
                    names.extend(paths.map(|p| format!("{p}/")));
                }
            }
        }
        found.retain(|dir| self.package(dir));
        found
    }

    /// Whether this directory had a manifest when the build began.
    fn package(&self, dir: &str) -> bool {
        ["Cargo.toml", "rust-project.json"]
            .iter()
            .any(|file| match dir {
                "" => self.known(file),
                dir => self.known(&format!("{dir}/{file}")),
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
        if self.built.language != "rust" {
            same_checkout(&self.saved, snapshot)?;
            let ignored = ignored_files(root, snapshot, &self.built.language)?;
            same(&self.ignored, &ignored)?;
        }
        let mut extra = Hashes::new();
        let mut links = None;
        let mut sources = vec![];
        for name in docs {
            sources.push(if self.known(name) {
                name.clone()
            } else {
                self.target(root, reader, &mut links, name)?
            });
        }
        let packages = if self.built.language == "rust" {
            self.packages(root, &sources)
        } else {
            BTreeSet::new()
        };
        // A checkout that the build read nothing from, such as a worktree
        // that an agent works in.
        let mut apart = self.checkouts.clone();
        apart.retain(|checkout| !packages.iter().any(|p| inside(p, checkout)));
        let apart = |name: &str| !apart.is_empty() && above(name).any(|dir| apart.contains(dir));
        // The export has no documents for these, but their code decides what
        // names elsewhere mean.
        let mut unlisted = packages;
        unlisted.retain(|dir| !dir.is_empty() && !sources.iter().any(|name| inside(name, dir)));
        let of_unlisted = |name: &str| {
            let package = || above(name).find(|dir| self.package(dir));
            name.ends_with(".rs")
                && !generated(name)
                && !unlisted.is_empty()
                && package().is_some_and(|dir| unlisted.contains(dir))
        };
        let manifests = || {
            let all = self.saved.files().keys().chain(self.ignored.keys());
            all.filter(|name| manifest(name) && !apart(name))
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
            let nested = |name: &str| above(name).any(|dir| self.checkouts.contains(dir));
            let before = self.ignored.iter();
            let before = before.filter(|(name, _)| cleaned(root, name) && !nested(name));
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
                serde_json::to_string(&self.built)?,
                if self.built.language == "rust" {
                    None
                } else {
                    Some(serde_json::to_string(&self.ignored)?)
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
        if self.extra.is_none() || self.changed(scope, &mut Seen::new()).is_some() {
            return false;
        }
        let Some(language) = self
            .built
            .as_ref()
            .map(|b| b.language.as_str())
            .filter(|l| *l != "rust")
        else {
            return self.built.as_ref().is_none_or(|b| b.generated);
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
        matches!((serde_json::from_str::<Hashes>(&saved),ignored_files(Path::new(scope),snapshot,language)),(Ok(a),Ok(b)) if a==b)
    }
}

// Only discover repository names here. The current snapshot chooses the index.
pub(crate) fn repositories(directory: &Path) -> std::collections::BTreeSet<String> {
    fs::read_dir(directory.join("scip"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .flat_map(|p| match p.extension() {
            Some(e) if e == "projects" => project_files(&p),
            _ => vec![p],
        })
        .filter(|p| p.extension().is_some_and(|s| s == "sqlite"))
        .filter_map(|path| {
            let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
            conn.query_row("SELECT repo FROM publication", [], |r| r.get(0))
                .or_else(|_| conn.query_row("SELECT repo FROM inputs", [], |r| r.get(0)))
                .ok()
        })
        .collect()
}
