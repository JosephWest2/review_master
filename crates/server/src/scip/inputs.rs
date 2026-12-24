//! The saved snapshot covers tracked and visible untracked files. An
//! export can also describe ignored sources that affect answers elsewhere.
use super::*;
use crate::indexing::{Seen, Transfer, incomplete};
use anyhow::Context;
use rvw_git::diagnostic;
use std::{collections::BTreeMap, io::Read};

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
}

pub(crate) struct Inputs {
    saved: Snapshot,
    pub(super) transfer: Arc<Transfer>,
    stamps: rvw_git::IndexStamps,
    ignored: Hashes,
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

impl Inputs {
    pub(crate) fn capture(
        root: &Path,
        saved: Snapshot,
        transfer: Arc<Transfer>,
        language: &'static str,
    ) -> Result<Self> {
        let ignored = ignored_files(root, &saved, language)?;
        let stamps = Reader::index_stamps(root, &saved)?;
        Ok(Self {
            saved,
            stamps,
            transfer,
            ignored,
            built: Built {
                language: language.to_owned(),
                project: ".".into(),
                ..Default::default()
            },
        })
    }

    /// Every input, with its Git mode if it is saved.
    pub(crate) fn files(&self) -> impl Iterator<Item = (&String, Option<u32>)> {
        let saved = self.saved.files().iter().map(|(p, e)| (p, Some(e.mode)));
        saved.chain(self.ignored.keys().map(|p| (p, None)))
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
        for name in docs.iter().chain(
            self.saved
                .files()
                .keys()
                .chain(self.ignored.keys())
                .filter(|p| manifest(p)),
        ) {
            let known =
                |n: &str| self.saved.files().contains_key(n) || self.ignored.contains_key(n);
            let mut above = Path::new(name).ancestors().filter_map(Path::to_str);
            if self.built.language == "java" && !above.any(known) {
                // Generated in the private copy from the inputs checked here.
                // The import left it out.
                continue;
            }
            let target;
            let name = if known(name) {
                name
            } else {
                target = self.target(root, reader, &mut links, name)?;
                &target
            };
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
        for name in self
            .saved
            .files()
            .keys()
            .chain(self.ignored.keys())
            .filter(|p| p.ends_with("Cargo.toml"))
        {
            let lock = format!("{}Cargo.lock", name.trim_end_matches("Cargo.toml"));
            if !snapshot.files().contains_key(&lock) && root.join(&lock).is_file() {
                extra.entry(lock.clone()).or_insert(digest(root, &lock)?);
            }
        }
        let stamps = Reader::index_stamps(root, &self.saved)?;
        if let Some(name) = stamps.difference(&self.stamps, &self.saved) {
            return Err(changed(
                name,
                "was touched or replaced, so the indexer may have read other contents",
            ));
        }
        let mut built = self.built.clone();
        if built.language == "java" {
            built
                .warnings
                .extend(incomplete(&self.saved, &built.project, docs));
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
            .find(|(name, expected)| digest(root, name).as_ref().ok() != Some(*expected))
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
