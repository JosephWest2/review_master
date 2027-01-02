//! Immutable code snapshots. A comparison is optional and never requires a review.
mod code;
mod command;
mod diff;
mod files;
mod kept;
mod repository;
mod settings;
pub use command::{exhausted, limit_children, unreadable};
pub use repository::{
    IndexStamps, Refusal, Repository, ShallowRepository, refusal, repository_at, repository_name,
};
pub use settings::{Budgets, Configuration, Policy, ProjectFiles, ProjectRevision};

pub use code::Code;
pub use diff::{Change, Comparison, FileRows, Notice, Row, SplitRow, Status};
pub use files::{Child, Files};
pub use kept::forget;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_OUTPUT: usize = 32 << 20;
// The paths of files that Git's index does not vouch for, with a stamp and two ids each.
const MAX_VERIFICATION: usize = 256 << 20;
/// Of those files.
const MAX_VERIFIED: usize = 500_000;

const MAX_BYTES: usize = 128 << 20;
const MAX_FILE: usize = 16 << 20;

/// Each takes about 200 bytes of memory while a snapshot is in use.
const MAX_FILES: usize = 1_000_000;
/// Items and ranges in one reading list.
const MAX_ITEMS: usize = 100_000;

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
    #[serde(default, deserialize_with = "files::whole", skip_serializing)]
    files: Files,
    /// The parts of these files in the store, in a saved snapshot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<String>,
    /// The folders of a commit and their trees.
    #[serde(skip)]
    folders: Arc<BTreeMap<String, String>>,
    /// The name of its manifest, once it is saved.
    #[serde(skip)]
    manifest: Option<String>,
    untracked: Vec<String>,
    omitted: Vec<String>,
    omitted_count: usize,
    // Keep provenance out of Entry equality: a Git blob and a stored copy
    // with the same mode and id describe the same file.
    stored: BTreeSet<String>,
    raw_filters: BTreeSet<String>,
    // Filtered files that hold what Git's index has, because an edit that
    // kept their size would not be known.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    uncertain: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    changing: BTreeSet<String>,
    /// It has only some of the files, which come first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    partial: bool,
}

impl Snapshot {
    pub fn commit(&self) -> Option<&str> {
        self.commit.as_deref()
    }
    pub fn checkout(&self) -> Option<&str> {
        self.checkout.as_deref()
    }
    /// These files alone, to compare without the others.
    fn keep(&mut self, paths: &BTreeSet<String>) {
        let kept = paths.iter().filter_map(|p| self.files.get_key_value(p));
        self.files = Files::new(kept.map(|(p, e)| (p.clone(), e.clone())).collect(), &[]);
        self.manifest = None;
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
    pub fn files(&self) -> &Files {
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
    /// Filtered files whose content on disk may differ from what is here.
    pub fn uncertain(&self) -> &BTreeSet<String> {
        &self.uncertain
    }
    /// The end of a refusal that would otherwise claim to know these files.
    fn doubt(&self) -> String {
        if self.uncertain.is_empty() {
            return String::new();
        }
        let names: Vec<_> = self.uncertain.iter().take(8).map(String::as_str).collect();
        let more = match self.uncertain.len() - names.len() {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        format!(
            ". But these files may have changed. Only their Git filter or encoding could tell, and it is not run here. Stage them with git add, and ask again a few seconds later: {}{more}",
            names.join(", ")
        )
    }
    pub fn omitted_count(&self) -> usize {
        self.omitted_count
    }
    pub fn omitted(&self) -> &[String] {
        &self.omitted
    }
    /// Whether files of this repository are missing here. Another repository or
    /// a worktree in one of its directories has code of its own, and Git names
    /// it with a slash at the end.
    pub fn incomplete(&self) -> bool {
        let others = self.omitted.iter().filter(|p| p.ends_with('/')).count();
        self.omitted_count > others
    }
}

/// Immutable, daemon-owned blobs and snapshot manifests. Implementations must
/// bound their I/O. A discarded preparation may leave unreferenced objects.
pub trait SnapshotStore: Send + Sync {
    fn put(&self, id: &str, bytes: &[u8]) -> Result<()>;
    fn get(&self, id: &str, limit: usize) -> Result<Vec<u8>>;
    /// The first bytes of an object, which cannot be checked against its id.
    fn start(&self, id: &str, length: usize) -> Result<Vec<u8>>;
    /// Fast path for an object previously saved by this store.
    fn contains(&self, _id: &str) -> bool {
        false
    }
    /// Whether an object that this process has saved or read is still there.
    fn has(&self, id: &str) -> bool {
        self.contains(id)
    }
    /// Optional, replaceable verification cache. Never used as a source of blobs.
    fn verification(&self, _root: &Path) -> Option<Vec<u8>> {
        None
    }
    fn cache_verification(&self, _root: &Path, _bytes: &[u8]) -> Result<()> {
        Ok(())
    }
}

pub struct DirectoryStore(PathBuf, Option<Arc<dyn Configuration>>);

impl DirectoryStore {
    pub fn new(directory: impl AsRef<Path>) -> Result<Self> {
        fs::create_dir_all(&directory)?;
        Ok(Self(directory.as_ref().canonicalize()?, None))
    }
    pub fn with_configuration(mut self, config: Arc<dyn Configuration>) -> Self {
        self.1 = Some(config);
        self
    }
    fn replace(&self, path: &Path, chunks: &[&[u8]]) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(&self.0)?;
        for chunk in chunks {
            tmp.write_all(chunk)?;
        }
        tmp.persist(path)?;
        Ok(())
    }
    fn cache_path(&self, root: &Path) -> Result<PathBuf> {
        let key = hash(root.as_os_str().as_bytes(), gix_hash::Kind::Sha256)?;
        Ok(self.0.join(format!("verified-{key}")))
    }
    fn expired(&self, entry: &fs::DirEntry, ttl: Duration) -> Result<bool> {
        let name = entry.file_name();
        let Some(key) = name.to_str().and_then(|s| s.strip_prefix("verified-")) else {
            return Ok(false);
        };
        check_id(key)?;
        if !entry.file_type()?.is_file() {
            return Ok(false);
        }
        if entry
            .metadata()?
            .modified()?
            .elapsed()
            .is_ok_and(|age| age > ttl)
        {
            return Ok(true);
        }
        // Only read the bounded root prefix, never other trees' metadata.
        let mut prefix = Vec::new();
        BufReader::new(fs::File::open(entry.path())?.take(4097)).read_until(0, &mut prefix)?;
        if prefix.pop() != Some(0) {
            return Ok(false);
        }
        let root = Path::new(std::ffi::OsStr::from_bytes(&prefix));
        Ok(root.is_absolute() && self.cache_path(root)? == entry.path() && !root.try_exists()?)
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        check_id(id)?;
        Ok(self.0.join(id))
    }
}
impl SnapshotStore for DirectoryStore {
    fn contains(&self, id: &str) -> bool {
        self.get(id, MAX_OUTPUT).is_ok()
    }
    fn has(&self, id: &str) -> bool {
        self.path(id).is_ok_and(|path| path.exists())
    }
    fn verification(&self, root: &Path) -> Option<Vec<u8>> {
        let mut file = fs::File::open(self.cache_path(root).ok()?).ok()?;
        let modified = file.metadata().ok()?.modified().ok()?;
        if modified
            .elapsed()
            .is_ok_and(|age| age > Duration::from_secs(86400))
        {
            let _ = file.set_modified(std::time::SystemTime::now());
        }
        let mut prefix = vec![0; root.as_os_str().len() + 1];
        file.read_exact(&mut prefix).ok()?;
        if prefix.pop() != Some(0) || prefix != root.as_os_str().as_bytes() {
            return None;
        }
        let mut data = Vec::new();
        file.take(MAX_VERIFICATION as u64 + 1)
            .read_to_end(&mut data)
            .ok()?;
        (data.len() <= MAX_VERIFICATION).then_some(data)
    }
    fn cache_verification(&self, root: &Path, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() <= MAX_VERIFICATION,
            "verification cache too large"
        );
        let path = self.cache_path(root)?;
        // Sweep when a new checkout first creates a cache.
        if !path.exists() {
            let budgets = self.1.as_ref().map(|c| c.budgets()).unwrap_or_default();
            let ttl = Duration::from_secs(budgets.cache_days as u64 * 86400);
            for entry in fs::read_dir(&self.0)?.flatten() {
                if self.expired(&entry, ttl).unwrap_or(false) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        self.replace(&path, &[root.as_os_str().as_bytes(), &[0], bytes])
    }
    fn put(&self, id: &str, bytes: &[u8]) -> Result<()> {
        ensure!(bytes.len() <= MAX_OUTPUT, "snapshot object too large");
        let path = self.path(id)?;
        if self.contains(id) {
            return Ok(());
        }
        self.replace(&path, &[bytes])
    }
    fn start(&self, id: &str, length: usize) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        fs::File::open(self.path(id)?)?
            .take(length as u64)
            .read_to_end(&mut data)?;
        Ok(data)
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
        // A failed hash leaves us with no usable copy. History can
        // tolerate that just as it tolerates a pruned object.
        if hash(&data, repository::hash_kind(id))? != id {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
        }
        Ok(data)
    }
}

/// Repository text for a message, on one line and without format controls.
pub fn diagnostic(message: &str) -> String {
    message
        .chars()
        .take(4096)
        .map(|c| {
            // Unicode format controls (Cf) include bidirectional overrides and isolates.
            if c.is_control()
                || matches!(c, '\u{2028}' | '\u{2029}' | '\u{ad}' |
                '\u{600}'..='\u{605}' |
                '\u{61c}' |
                '\u{6dd}' |
                '\u{70f}' |
                '\u{890}'..='\u{891}' |
                '\u{8e2}' |
                '\u{180e}' |
                '\u{200b}'..='\u{200f}' |
                '\u{202a}'..='\u{202e}' |
                '\u{2060}'..='\u{2064}' |
                '\u{2066}'..='\u{206f}' |
                '\u{feff}' |
                '\u{fff9}'..='\u{fffb}' |
                '\u{110bd}' |
                '\u{110cd}' |
                '\u{13430}'..='\u{1343f}' |
                '\u{1bca0}'..='\u{1bca3}' |
                '\u{1d173}'..='\u{1d17a}' |
                '\u{e0001}' |
                '\u{e0020}'..='\u{e007f}')
            {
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
    link: Option<repository::Link>,
    store: Arc<dyn SnapshotStore>,
    budgets: Budgets,
    timeout: Duration,
}

impl Reader {
    pub fn new(root: impl AsRef<Path>, store: Arc<dyn SnapshotStore>) -> Result<Self> {
        let root = root
            .as_ref()
            .canonicalize()
            .context("cannot open snapshot root")?;
        ensure!(root.is_dir(), "expected a directory");
        let mut reader = Self {
            root,
            link: None,
            store,
            timeout: Duration::from_millis(Budgets::default().timeout_ms as u64),
            budgets: Budgets::default(),
        };
        let link = reader.operation().link()?;
        reader.link = link;
        Ok(reader)
    }
    /// Verify the candidate with the same restricted Git used for snapshots.
    /// What Git says against it reaches the person as a [`Refusal`].
    pub fn is_worktree_root(&self) -> Result<bool> {
        self.operation()
            .text(&["rev-parse", "--is-inside-work-tree", "--show-prefix"])
            .map(|answer| answer == "true")
            .map_err(|e| self.explain(e))
    }
    fn explain(&self, error: anyhow::Error) -> anyhow::Error {
        let Some(reason) = command::said(&error) else {
            return error;
        };
        let root = self.root.display();
        let message = format!("Git cannot read the repository at {root}: {reason}");
        error.context(Refusal(message))
    }
    /// Whether a directory of this checkout is in a submodule without a
    /// repository of its own yet. Git counts such a place as the outer checkout.
    /// So it is, for an embedded repository that .gitmodules does not list.
    /// A submodule listed under a misspelled path is a [`Refusal`].
    pub fn in_empty_submodule(&self, directory: &Path) -> Result<bool> {
        let relative = directory.strip_prefix(&self.root)?.to_owned();
        let Some(top) = relative.components().next() else {
            return Ok(false);
        };
        let mut op = self.operation();
        let mut cmd = op.command()?;
        cmd.args(["--literal-pathspecs", "ls-files", "--stage", "-z", "--"])
            .args([top.as_os_str(), ".gitmodules".as_ref()]);
        // The list can be long, so keep only the answer. Read all of it, or
        // Git fails on the closed pipe.
        let (link, unmerged, listed) = op
            .run_with(cmd, &[], move |out, _| {
                let (mut link, mut unmerged, mut listed) = (None, false, false);
                for record in std::io::BufReader::new(out).split(0) {
                    let record = record?;
                    // Mode, id and stage come before the tab.
                    let Some(tab) = record.iter().position(|b| *b == b'\t') else {
                        continue;
                    };
                    let (head, path) = (&record[..tab], &record[tab + 1..]);
                    let modules = path == b".gitmodules";
                    listed |= modules;
                    if head.starts_with(b"160000 ")
                        && relative.starts_with(std::ffi::OsStr::from_bytes(path))
                    {
                        link = Some(path.to_vec());
                    } else if !modules {
                        continue;
                    }
                    unmerged |= !head.ends_with(b" 0");
                }
                Ok((0, (link, unmerged, listed)))
            })
            .map_err(|e| self.explain(e))?;
        let Some(link) = link else {
            return Ok(false);
        };
        // A conflict may have dropped the submodule from .gitmodules.
        if unmerged {
            return Ok(true);
        }
        // Git compares the text, so it cannot fill "sub/" or "SUB" for "sub".
        // On a disk that tells case apart, "SUB" may be another directory.
        let place = |path: &[u8]| {
            let path = self.root.join(std::ffi::OsStr::from_bytes(path));
            path.canonicalize().ok()
        };
        let misspelled = |listed: &[u8]| {
            let parts = listed
                .split(|b| *b == b'/')
                .filter(|part| !matches!(*part, b"" | b"."));
            parts
                .collect::<Vec<_>>()
                .join(&b'/')
                .eq_ignore_ascii_case(&link)
                && place(listed).is_none_or(|p| Some(p) == place(&link))
        };
        // Git reads the first of these that exists. Any of them will do here,
        // because the others may already lack a submodule that is still there.
        let head = "HEAD:.gitmodules";
        for (exists, option, source, origin) in [
            (
                repository::entry(&self.root.join(".gitmodules"))?,
                "--file",
                ".gitmodules",
                "the working tree",
            ),
            (listed, "--blob", ":.gitmodules", "the index"),
            (true, "--blob", head, "HEAD"),
        ] {
            if !exists {
                continue;
            }
            // A committed file could include any other, which Git ignores here.
            let args = ["config", "--no-includes", option, source, "--list", "-z"];
            match op.git(&args, &[], MAX_FILE) {
                Ok(modules) => {
                    let listed: Vec<_> = modules
                        .split(|b| *b == 0)
                        .filter(|s| s.starts_with(b"submodule."))
                        .filter_map(|s| {
                            let end = s.iter().position(|b| *b == b'\n')?;
                            s[..end].ends_with(b".path").then_some(&s[end + 1..])
                        })
                        .collect();
                    if listed.contains(&&link[..]) {
                        return Ok(true);
                    }
                    if let Some(listed) = listed.into_iter().find(|path| misspelled(path)) {
                        let text = |path| diagnostic(&String::from_utf8_lossy(path));
                        let (listed, link) = (text(listed), text(&link));
                        bail!(Refusal(format!(
                            "{} is in a submodule that Git cannot fill, because .gitmodules in {origin} lists its path as \"{listed}\". Correct it to \"{link}\" there and run git submodule update --init, or choose a directory of {}.",
                            directory.display(),
                            self.root.display()
                        )));
                    }
                }
                Err(e) if source == head && command::said(&e) == Some(command::NO_BLOB) => {}
                // Damaged. It may well list this one.
                Err(_) => return Ok(true),
            }
        }
        Ok(false)
    }
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = self.timeout.min(timeout);
        self
    }
    pub fn budgets(&self) -> &Budgets {
        &self.budgets
    }
    pub fn saved(&self, revision: &rvw_core::Revision) -> Result<(Snapshot, Option<Snapshot>)> {
        self.operation().snapshots(revision)
    }
    pub fn snapshot(&self, at: &str) -> Result<Snapshot> {
        let mut op = self.operation();
        if at == "WORKTREE" {
            op.worktree()
        } else {
            let (id, _) = op.resolve(at)?;
            op.commit(&id)
        }
    }
    /// The commits this checkout was at, with their trees, as far as its reflog goes.
    pub fn visited(&self) -> Result<BTreeSet<(String, String)>> {
        let args = "rev-list --walk-reflogs --no-commit-header --format=%H%n%T HEAD";
        let args: Vec<_> = args.split(' ').collect();
        let text = String::from_utf8(self.operation().git(&args, &[], MAX_OUTPUT)?)?;
        let ids: Vec<_> = text.lines().map(str::to_owned).collect();
        let pairs = ids.chunks_exact(2);
        Ok(pairs.map(|p| (p[0].clone(), p[1].clone())).collect())
    }
    /// Batched immutable content for snapshot consumers. Only regular files in
    /// this manifest qualify, under the same object checks and limits as rows.
    pub fn contents(&self, snapshot: &Snapshot, paths: &[&str]) -> Result<Vec<Option<Arc<[u8]>>>> {
        self.saved_contents(snapshot, paths, |mode| matches!(mode, 0o100644 | 0o100755))
    }
    /// Give a copy of the working tree at `to` a repository of its own with
    /// this history. It reads the objects here and cannot write to them.
    pub fn clone_history(&self, to: &Path) -> Result<()> {
        let mut op = self.operation();
        let mut clone = op.command()?;
        clone
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args(["clone", "--quiet", "--shared", "--no-checkout"])
            .args(["--template=", "--", "."])
            .arg(to);
        op.run(clone, &[], 4096)?;
        let mut index = op.command()?;
        index.arg("-C").arg(to).args(["read-tree", "HEAD"]);
        op.run(index, &[], 4096).map(drop)
    }
    /// Link text from the saved blob only. The target is never opened.
    pub fn link_texts(
        &self,
        snapshot: &Snapshot,
        paths: &[&str],
    ) -> Result<Vec<Option<Arc<[u8]>>>> {
        self.saved_contents(snapshot, paths, |mode| mode == 0o120000)
    }
    fn saved_contents(
        &self,
        snapshot: &Snapshot,
        paths: &[&str],
        accept: impl Fn(u32) -> bool,
    ) -> Result<Vec<Option<Arc<[u8]>>>> {
        let mut op = self.operation();
        let entry = |path: &&str| snapshot.files.get(path).filter(|e| accept(e.mode));
        op.load(snapshot, paths.iter().filter_map(entry))?;
        Ok(paths
            .iter()
            .map(|path| entry(path).and_then(|e| op.blobs.get(&e.id).cloned()))
            .collect())
    }
    /// Where the lines from `first` to `last` of a file begin in another snapshot, if
    /// those very lines are there.
    pub fn kept_lines(
        &self,
        old: &Snapshot,
        new: &Snapshot,
        path: &str,
        lines: [usize; 2],
    ) -> Result<Option<usize>> {
        let read = |snapshot| anyhow::Ok(self.contents(snapshot, &[path])?.pop().flatten());
        let (Some(old), Some(new)) = (read(old)?, read(new)?) else {
            return Ok(None);
        };
        Ok(diff::kept(&old, &new, lines, self.budgets.diff_lines))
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
            room: self.budgets.bytes,
            #[cfg(test)]
            file_bytes: 0,
            #[cfg(test)]
            on_read: None,
            blobs: BTreeMap::new(),
            first: None,
        }
    }
}

#[cfg(test)]
type ReadHook<'a> = Box<dyn FnMut(&mut Operation<'a>) + Send>;

struct Operation<'a> {
    reader: &'a Reader,
    deadline: Instant,
    bytes: usize,
    /// How many of them there may be.
    room: usize,
    #[cfg(test)]
    file_bytes: usize,
    #[cfg(test)]
    on_read: Option<ReadHook<'a>>,
    blobs: BTreeMap<String, Arc<[u8]>>,
    /// What a working tree has in some files, whatever is on disk by now.
    first: Option<Snapshot>,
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
        ensure!(self.bytes <= self.room, "repository byte limit exceeded");
        Ok(())
    }
}

#[test]
fn diagnostics_replace_format_controls() {
    assert_eq!(
        diagnostic("a\u{202e}b\u{2069}c\u{200b}d\u{feff}e\u{e0001}"),
        "a b c d e "
    );
}

#[test]
fn verification_allows_large_trees_and_expires_idle_caches() {
    let dir = tempfile::tempdir().unwrap();
    let store = DirectoryStore::new(dir.path()).unwrap();
    let root = dir.path().join("root");
    fs::create_dir(&root).unwrap();
    let data = vec![1; MAX_OUTPUT + 1];
    store.cache_verification(&root, &data).unwrap();
    assert!(store.verification(&root).is_some());
    let gone = dir.path().join("gone");
    fs::create_dir(&gone).unwrap();
    store.cache_verification(&gone, b"cache").unwrap();
    fs::remove_dir(&gone).unwrap();
    let path = store.cache_path(&root).unwrap();
    fs::File::open(&path)
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    store.cache_verification(dir.path(), b"new").unwrap();
    assert!(!path.exists());
    assert!(!store.cache_path(&gone).unwrap().exists());
    assert_eq!(store.verification(dir.path()).unwrap(), b"new");
}

impl Reader {
    /// For what reads many files, such as a search or an index. Its limit for one is that
    /// of a file with colours and names, or images and archives would cost it seconds.
    pub fn of_many(&self) -> Self {
        let mut reader = self.clone();
        reader.budgets.diff_bytes = reader.budgets.diff_bytes.min(2 << 20);
        reader
    }
    /// The first bytes of a file of any size. The rest is not read.
    pub fn start(&self, snapshot: &Snapshot, path: &str, length: usize) -> Result<Vec<u8>> {
        let id = &snapshot.files.get(path).context("no such file")?.id;
        check_id(id)?;
        if snapshot.stored.contains(id) {
            return self.store.start(id, length);
        }
        let mut op = self.operation();
        let mut cmd = op.command()?;
        cmd.args(["cat-file", "blob", id]);
        let (tx, rx) = std::sync::mpsc::channel();
        let run = op.run_with(cmd, &[], move |out, _| {
            let mut data = Vec::new();
            out.take(length as u64).read_to_end(&mut data)?;
            let _ = tx.send(data);
            Ok((0, ()))
        });
        // Git fails on the closed pipe when there is more.
        let data = rx.try_recv().unwrap_or_default();
        if data.len() < length {
            run?;
        }
        Ok(data)
    }
    /// Read a bounded batch from a saved manifest. The caller can release all
    /// blobs before requesting the next batch, even on very large trees.
    pub fn text_batch<'a>(
        &self,
        snapshot: &Snapshot,
        paths: &[&'a str],
    ) -> Result<BTreeMap<&'a str, Arc<[u8]>>> {
        let mut op = self.operation();
        let files: Vec<_> = paths
            .iter()
            .filter_map(|path| {
                let entry = snapshot.files.get(path)?;
                matches!(entry.mode, 0o100644 | 0o100755).then_some((*path, entry))
            })
            .collect();
        op.load(snapshot, files.iter().map(|(_, entry)| *entry))?;
        Ok(files
            .into_iter()
            .filter_map(|(path, e)| Some((path, op.blobs.get(&e.id)?.clone())))
            .collect())
    }
}
