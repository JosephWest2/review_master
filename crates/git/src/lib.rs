//! Immutable code snapshots. A comparison is optional and never requires a review.
mod code;
mod command;
mod diff;
mod repository;

pub use code::{Code, SymbolResolver};
pub use diff::{Change, Comparison, FileRows, Notice, Row, SplitRow, Status};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_OUTPUT: usize = 32 << 20;
const MAX_BYTES: usize = 128 << 20;
const MAX_FILE: usize = 16 << 20;
const MAX_DIFF: usize = 2 << 20;
const MAX_FILES: usize = 100_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    /// Empty when the working file exceeded a capture limit. Never a Git id in that case.
    pub id: String,
    pub mode: u32,
    pub size: u64,
}

impl Entry {
    pub fn unavailable(&self) -> bool {
        self.id.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Snapshot {
    commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checkout: Option<String>,
    // Verified hashes of oversized working files, for comparison only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fingerprints: BTreeMap<String, String>,
    tree: String,
    files: BTreeMap<String, Entry>,
    untracked: Vec<String>,
    omitted: Vec<String>,
    omitted_count: usize,
    // Keep provenance out of Entry equality: a Git blob and a stored copy
    // with the same mode and id describe the same file.
    stored: BTreeSet<String>,
    raw_filters: BTreeSet<String>,
}

impl Snapshot {
    pub fn commit(&self) -> Option<&str> {
        self.commit.as_deref()
    }
    pub fn checkout(&self) -> Option<&str> {
        self.checkout.as_deref()
    }
    fn content_id<'a>(&'a self, path: &str, entry: &'a Entry) -> Option<&'a str> {
        if entry.unavailable() {
            self.fingerprints.get(path).map(String::as_str)
        } else {
            Some(&entry.id)
        }
    }
    pub fn tree(&self) -> &str {
        &self.tree
    }
    pub fn files(&self) -> &BTreeMap<String, Entry> {
        &self.files
    }
    pub fn untracked(&self) -> &[String] {
        &self.untracked
    }
    fn omit(&mut self, path: &str) {
        self.omitted_count += 1;
        if self.omitted.len() < 32 {
            self.omitted.push(path.chars().take(4096).collect());
        }
    }
    pub fn omitted_count(&self) -> usize {
        self.omitted_count
    }
    pub fn omitted(&self) -> &[String] {
        &self.omitted
    }
}

/// Immutable, daemon-owned blobs and snapshot manifests. Implementations must
/// bound their I/O. A discarded preparation may leave unreferenced objects.
pub trait SnapshotStore: Send + Sync {
    fn put(&self, id: &str, bytes: &[u8]) -> Result<()>;
    fn get(&self, id: &str, limit: usize) -> Result<Vec<u8>>;
    /// Fast path for an object previously saved by this store.
    fn contains(&self, _id: &str) -> bool {
        false
    }
    /// Optional, replaceable verification cache. Never used as a source of blobs.
    fn verification(&self, _key: &str) -> Option<(std::time::SystemTime, Vec<u8>)> {
        None
    }
    fn cache_verification(&self, _key: &str, _bytes: &[u8]) -> Result<()> {
        Ok(())
    }
}

pub struct DirectoryStore(PathBuf);

impl DirectoryStore {
    pub fn new(directory: impl AsRef<Path>) -> Result<Self> {
        fs::create_dir_all(&directory)?;
        Ok(Self(directory.as_ref().canonicalize()?))
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        check_id(id)?;
        Ok(self.0.join(id))
    }
}
impl SnapshotStore for DirectoryStore {
    fn contains(&self, id: &str) -> bool {
        self.path(id).is_ok_and(|path| path.is_file())
    }
    fn verification(&self, key: &str) -> Option<(std::time::SystemTime, Vec<u8>)> {
        check_id(key).ok()?;
        let mut data = Vec::new();
        let file = fs::File::open(self.0.join(format!("verified-{key}"))).ok()?;
        let modified = file.metadata().ok()?.modified().ok()?;
        file.take(MAX_OUTPUT as u64 + 1)
            .read_to_end(&mut data)
            .ok()?;
        (data.len() <= MAX_OUTPUT).then_some((modified, data))
    }
    fn cache_verification(&self, key: &str, bytes: &[u8]) -> Result<()> {
        check_id(key)?;
        if bytes.len() <= MAX_OUTPUT {
            let mut tmp = tempfile::NamedTempFile::new_in(&self.0)?;
            tmp.write_all(bytes)?;
            tmp.persist(self.0.join(format!("verified-{key}")))?;
        }
        Ok(())
    }
    fn put(&self, id: &str, bytes: &[u8]) -> Result<()> {
        ensure!(bytes.len() <= MAX_OUTPUT, "snapshot object too large");
        let path = self.path(id)?;
        if path.try_exists()? {
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&self.0)?;
        tmp.write_all(bytes)?;
        if let Err(e) = tmp.persist_noclobber(path)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        Ok(())
    }
    fn get(&self, id: &str, limit: usize) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        fs::File::open(self.path(id)?)?
            .take(limit.min(MAX_OUTPUT) as u64 + 1)
            .read_to_end(&mut data)?;
        ensure!(
            data.len() <= limit.min(MAX_OUTPUT),
            "snapshot object too large"
        );
        Ok(data)
    }
}

fn diagnostic(message: &str) -> String {
    message
        .chars()
        .take(4096)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid object id"
    );
    Ok(())
}

fn hash(bytes: &[u8], kind: gix_hash::Kind) -> Result<String> {
    Ok(
        gix_object::compute_hash(kind, gix_object::Kind::Blob, bytes)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .to_string(),
    )
}

/// One reader per repository root or plain directory. No checkout is needed.
#[derive(Clone)]
pub struct Reader {
    root: PathBuf,
    store: Arc<dyn SnapshotStore>,
    timeout: Duration,
}

impl Reader {
    pub fn new(root: impl AsRef<Path>, store: Arc<dyn SnapshotStore>) -> Result<Self> {
        let root = root
            .as_ref()
            .canonicalize()
            .context("cannot open snapshot root")?;
        ensure!(root.is_dir(), "expected a directory");
        repository::validate_root(&root)?;
        Ok(Self {
            root,
            store,
            timeout: Duration::from_secs(8),
        })
    }
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = self.timeout.min(timeout);
        self
    }
    pub fn snapshot(&self, at: &str) -> Result<Snapshot> {
        let mut op = self.operation();
        if at == "WORKTREE" {
            op.worktree()
        } else {
            let id = op.resolve(at)?;
            op.commit(&id)
        }
    }
    pub fn compare<'a>(
        &'a self,
        at: &'a Snapshot,
        base: Option<&'a Snapshot>,
    ) -> Result<Comparison<'a>> {
        Comparison::new(self.operation(), at, base)
    }
    fn operation(&self) -> Operation<'_> {
        Operation {
            reader: self,
            deadline: Instant::now() + self.timeout,
            bytes: 0,
            #[cfg(test)]
            file_bytes: 0,
            blobs: BTreeMap::new(),
        }
    }
}

struct Operation<'a> {
    reader: &'a Reader,
    deadline: Instant,
    bytes: usize,
    #[cfg(test)]
    file_bytes: usize,
    blobs: BTreeMap<String, Arc<[u8]>>,
}
impl Operation<'_> {
    fn check(&self) -> Result<()> {
        ensure!(
            Instant::now() < self.deadline,
            "repository operation timed out"
        );
        Ok(())
    }
    fn charge(&mut self, count: usize) -> Result<()> {
        self.check()?;
        self.bytes += count;
        ensure!(self.bytes <= MAX_BYTES, "repository byte limit exceeded");
        Ok(())
    }
}
