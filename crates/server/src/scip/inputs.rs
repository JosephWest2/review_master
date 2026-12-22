//! The saved snapshot covers tracked and visible untracked files. An
//! export can also describe ignored sources that affect answers elsewhere.
use super::*;
use crate::indexing::Transfer;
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
    pub language: String,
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
                ..Default::default()
            },
        })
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
        db: &Path,
    ) -> Result<()> {
        if let Some(reason) = self.built.resolution.changed() {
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
        let conn = Connection::open(db)?;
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
    pub(crate) fn current(&self, scope: &str) -> bool {
        self.changed(scope).is_none()
    }

    pub(crate) fn changed(&self, scope: &str) -> Option<String> {
        if let Some(built) = &self.built {
            if built.language != "rust" && built.resolution.environment.is_empty() {
                return Some("Index out of date. Rebuild to check dependencies.".into());
            }
            if let Some(reason) = built.resolution.changed() {
                return Some(reason);
            }
        }
        let root = Path::new(scope);
        self.extra
            .as_ref()?
            .iter()
            .find(|(name, expected)| digest(root, name).as_ref().ok() != Some(*expected))
            .map(|(name, _)| format!("Index out of date. {name} changed. Rebuild."))
    }

    pub(crate) fn reusable(&self, scope: &str, snapshot: &Snapshot) -> bool {
        if self.extra.is_none() || !self.current(scope) {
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

// Only repositories built before selections were recorded need the mtime fallback.
// Never substitute another tree if the selected attachment has disappeared.
pub(crate) fn summaries(directory: &Path) -> Vec<(String, String, Built)> {
    let mut files: Vec<_> = fs::read_dir(directory.join("scip"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|s| s == "sqlite"))
        .collect();
    files.sort_by_cached_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    files
        .into_iter()
        .filter_map(|path| {
            let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
            let (repo, tree, build): (String, _, _) = conn
                .query_row("SELECT repo, tree, build FROM inputs", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
                })
                .ok()?;
            let latest = selection(directory, &repo);
            if latest.try_exists().ok()?
                && fs::read(latest).ok()? != path.file_name()?.as_encoded_bytes()
            {
                return None;
            }
            Some((repo, tree, serde_json::from_str(&build).ok()?))
        })
        .collect()
}
