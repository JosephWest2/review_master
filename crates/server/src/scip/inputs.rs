//! The saved snapshot covers tracked and visible untracked files. A Rust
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

pub(crate) struct Inputs {
    saved: Snapshot,
    pub(super) transfer: Arc<Transfer>,
    stamps: rvw_git::IndexStamps,
    ignored: Hashes,
}

impl Inputs {
    pub(crate) fn capture(root: &Path, saved: Snapshot, transfer: Arc<Transfer>) -> Result<Self> {
        let mut ignored = Hashes::new();
        let mut dirs = vec![root.to_owned()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                let kind = entry.file_type()?;
                if kind.is_dir() && !entry.file_name().eq_ignore_ascii_case(".git") {
                    dirs.push(path);
                } else if kind.is_file()
                    && let Some(name) = path.strip_prefix(root)?.to_str()
                    && !saved.files().contains_key(name)
                    && (name.ends_with(".rs") || manifest(name))
                {
                    ignored.insert(name.to_owned(), digest(root, name)?);
                }
            }
        }
        let stamps = Reader::index_stamps(root, &saved).context(CHANGED)?;
        Ok(Self {
            saved,
            stamps,
            transfer,
            ignored,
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
        conn.execute("CREATE TABLE inputs (hashes TEXT)", [])?;
        conn.execute(
            "INSERT INTO inputs VALUES (?)",
            [serde_json::to_string(&extra)?],
        )?;
        Ok(())
    }
}

impl Database {
    pub(crate) fn current(&self, scope: &str) -> bool {
        self.extra
            .iter()
            .flatten()
            .all(|(name, expected)| digest(Path::new(scope), name).as_ref().ok() == Some(expected))
    }

    pub(crate) fn reusable(&self, scope: &str) -> bool {
        self.extra.is_some() && self.current(scope)
    }
}
