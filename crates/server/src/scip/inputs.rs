//! The saved snapshot covers tracked and visible untracked files. An
//! export can also describe ignored sources that affect answers elsewhere.
use super::*;
use crate::indexing::{Seen, Transfer};
use anyhow::Context;
use std::io::Read;

const CHANGED: &str = "Files changed while the index was building. Build again.";
type Hashes = HashMap<String, String>;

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
        let stamps = Reader::index_stamps(root, &saved).context(CHANGED)?;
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
        ensure!(
            self.saved.checkout() == snapshot.checkout()
                && self
                    .saved
                    .files()
                    .iter()
                    .filter(|(p, _)| manifest(p) || p.ends_with(".rs"))
                    .all(|(p, e)| snapshot.files().get(p) == Some(e)),
            CHANGED
        );
        Ok(())
    }

    pub(super) fn verify(
        &self,
        root: &Path,
        snapshot: &Snapshot,
        docs: &[String],
        conn: &Connection,
    ) -> Result<()> {
        if let Some(reason) = self.built.resolution.changed(&mut Seen::new()) {
            anyhow::bail!("{CHANGED} {reason}");
        }
        if self.built.language != "rust" {
            ensure!(
                self.saved.tree() == snapshot.tree()
                    && ignored_files(root, snapshot, &self.built.language).context(CHANGED)?
                        == self.ignored,
                CHANGED
            );
        }
        let mut extra = Hashes::new();
        for name in docs.iter().chain(
            self.saved
                .files()
                .keys()
                .chain(self.ignored.keys())
                .filter(|p| manifest(p)),
        ) {
            if let Some(entry) = self.saved.files().get(name) {
                ensure!(
                    !entry.unavailable() && snapshot.files().get(name) == Some(entry),
                    CHANGED
                );
            } else if self.built.language == "java" && !self.ignored.contains_key(name) {
                // Generated in the private copy from the inputs checked here.
                // The import left it out.
                continue;
            } else {
                let before = self.ignored.get(name).context(CHANGED)?;
                ensure!(digest(root, name).as_ref().ok() == Some(before), CHANGED);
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
        ensure!(
            Reader::index_stamps(root, &self.saved).context(CHANGED)? == self.stamps,
            CHANGED
        );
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
