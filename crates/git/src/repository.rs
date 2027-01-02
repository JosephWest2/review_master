use super::*;
use anyhow::{anyhow, bail};
use gix_hash::Kind;
use rustix::fs::{Mode, OFlags};
use std::io::ErrorKind;

mod worktree;
pub use worktree::IndexStamps;

pub(super) fn path_ok(path: &str) -> Result<()> {
    ensure!(
        !path.is_empty()
            && path.len() <= 4096
            && !path.contains('\0')
            && path
                .split('/')
                .all(|s| !matches!(s, "" | "." | "..") && !s.eq_ignore_ascii_case(".git")),
        "unsafe repository path"
    );
    Ok(())
}
pub(super) fn hash_kind(id: &str) -> Kind {
    if id.len() == 40 {
        Kind::Sha1
    } else {
        Kind::Sha256
    }
}

fn lines(ids: &[String]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for id in ids {
        check_id(id)?;
        bytes.extend_from_slice(id.as_bytes());
        bytes.push(b'\n');
    }
    Ok(bytes)
}
fn header(line: &str, id: &str, kind: &str) -> Result<usize> {
    let mut fields = line.split(' ');
    ensure!(fields.next() == Some(id), "unexpected object id");
    let actual = fields.next().context("missing object type")?;
    if actual == "missing" {
        return Err(
            std::io::Error::new(ErrorKind::NotFound, format!("missing local {kind} {id}")).into(),
        );
    }
    ensure!(
        actual == kind,
        "expected {kind} {id}, found {}",
        diagnostic(actual)
    );
    Ok(fields.next().context("missing object size")?.parse()?)
}

#[derive(Debug)]
pub struct ShallowRepository;

impl std::fmt::Display for ShallowRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("shallow repository: the merge base could be in history that is not here. Run git fetch --deepen=100, or --unshallow for all of it, and try again, or use direct")
    }
}

impl std::error::Error for ShallowRepository {}

impl Operation<'_> {
    fn shallow(&mut self) -> Result<bool> {
        Ok(self.text(&["rev-parse", "--is-shallow-repository"])? != "false")
    }

    /// The peeled commit id and, for branch or tag shorthand, the full ref.
    pub(super) fn resolve(&mut self, name: &str) -> Result<(String, Option<String>)> {
        ensure!(
            !name.is_empty()
                && name.len() <= 1024
                && !name.starts_with('-')
                && !name.contains("..")
                && !name.contains([':', '\\', '{', '}', '\0', '\n', ' ']),
            "invalid revision name"
        );
        let reference = self.shorthand_ref(name);
        let source = reference.as_deref().unwrap_or(name);
        let id = self.text(&[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{source}^{{commit}}"),
        ]);
        let id = match id {
            Err(_) if self.shallow()? => Err(anyhow!(ShallowRepository).context(format!(
                "missing local commit {}. This repository is shallow, so it can be a branch or an older commit that was not fetched. git fetch --deepen=100 gets older commits of the branches that are here",
                diagnostic(name)
            ))),
            id => id.with_context(|| format!("missing local commit {}", diagnostic(name))),
        }?;
        check_id(&id)?;
        Ok((id, reference))
    }

    // Resolve shorthand before reading the commit so a later tag cannot
    // change the meaning of a saved branch name. Keep expressions literal.
    fn shorthand_ref(&mut self, name: &str) -> Option<String> {
        if matches!(name, "HEAD" | "@") || name.contains(['^', '~']) || name.starts_with("refs/") {
            return None;
        }
        // With ambiguity warnings off Git prints its preferred ref even
        // when both a branch and a tag exist. A full object id takes
        // precedence over either, including for annotated tag objects.
        let resolved = self
            .text(&[
                "-c",
                "core.warnAmbiguousRefs=false",
                "rev-parse",
                "--show-object-format",
                "--symbolic-full-name",
                "--verify",
                "--end-of-options",
                name,
            ])
            .ok()?;
        let (format, reference) = resolved.split_once('\n')?;
        if matches!((format, name.len()), ("sha1", 40) | ("sha256", 64)) && check_id(name).is_ok() {
            return None;
        }
        let short = reference
            .strip_prefix("refs/heads/")
            .or_else(|| reference.strip_prefix("refs/tags/"))
            .or_else(|| reference.strip_prefix("refs/remotes/"))?;
        (short == name || reference.strip_prefix("refs/") == Some(name))
            .then(|| reference.to_owned())
    }

    pub(super) fn merge_base(&mut self, base: &str, head: &str) -> Result<String> {
        check_id(base)?;
        check_id(head)?;
        // A fetch can bring more history at any moment. What is certain before
        // Git names the base stays so.
        let shallow = self.shallow()?;
        let uncertain = shallow && self.cut_off(base, head)?;
        let bases = self.text(&["merge-base", "--all", base, head]);
        // One of the two is their base whatever is missing before it.
        let own = bases.as_ref().is_ok_and(|b| b == base || b == head);
        ensure!(own || !uncertain, ShallowRepository);
        let bases = bases.context("no common ancestor or missing history; try direct")?;
        if bases.lines().count() > 1 {
            // One can come before the other in what was not fetched.
            ensure!(!shallow, ShallowRepository);
            bail!("multiple merge bases; use direct");
        }
        check_id(&bases)?;
        Ok(bases)
    }

    /// Whether parents that were not fetched could lead to another base. They
    /// cannot if they only come before the bases that Git finds.
    fn cut_off(&mut self, base: &str, head: &str) -> Result<bool> {
        let only_one = format!("{base}...{head}");
        let roots = self.git(&["rev-list", "--max-parents=0", &only_one], &[], 1 << 20)?;
        let roots: Vec<_> = String::from_utf8(roots)?
            .lines()
            .map(str::to_owned)
            .collect();
        let commits = self.batch(&roots, "commit", 16 << 20)?;
        Ok(commits.iter().any(|commit| {
            let mut header = commit.split(|b| *b == b'\n').take_while(|l| !l.is_empty());
            header.any(|line| line.starts_with(b"parent "))
        }))
    }

    // Only raw objects, never --filters, --textconv or revision:path.
    pub(super) fn batch(
        &mut self,
        ids: &[String],
        kind: &str,
        limit: usize,
    ) -> Result<Vec<Vec<u8>>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let raw = self.git(&["cat-file", "--batch"], &lines(ids)?, limit)?;
        let mut rest = raw.as_slice();
        let mut result = Vec::new();
        for id in ids {
            self.check()?;
            let n = rest
                .iter()
                .position(|b| *b == b'\n')
                .context("missing object header")?;
            let size = header(std::str::from_utf8(&rest[..n])?, id, kind)?;
            rest = &rest[n + 1..];
            ensure!(
                size <= MAX_FILE && rest.get(size) == Some(&b'\n'),
                "invalid or oversized {kind} {id}"
            );
            let bytes = &rest[..size];
            let object_kind = match kind {
                "tree" => gix_object::Kind::Tree,
                "commit" => gix_object::Kind::Commit,
                _ => gix_object::Kind::Blob,
            };
            let actual = gix_object::compute_hash(hash_kind(id), object_kind, bytes)
                .map_err(|e| anyhow!("{}", diagnostic(&e.to_string())))?;
            ensure!(
                actual
                    == gix_hash::ObjectId::from_hex(id.as_bytes())
                        .map_err(|e| anyhow!("{}", diagnostic(&e.to_string())))?,
                "corrupt {kind} {id}"
            );
            result.push(bytes.to_vec());
            rest = &rest[size + 1..];
        }
        Ok(result)
    }

    pub(super) fn commit(&mut self, id: &str) -> Result<Snapshot> {
        let key = format!("commit {id}");
        if let Some(shot) = kept::snapshot(&key).filter(|s| self.fits(s)) {
            // It is still in this repository.
            self.batch(&[id.to_owned()], "commit", MAX_FILE + 128)?;
            return Ok(shot);
        }
        let shot = self.commit_paths(id, None)?;
        kept::keep(&key, &shot);
        Ok(shot)
    }
    fn fits(&self, shot: &Snapshot) -> bool {
        shot.files.len() + shot.folders.len() <= self.reader.budgets.files + 1
    }

    pub(super) fn commit_paths(
        &mut self,
        id: &str,
        only: Option<&BTreeSet<String>>,
    ) -> Result<Snapshot> {
        let commit = self.batch(&[id.to_owned()], "commit", MAX_FILE + 128)?;
        let tree = gix_object::CommitRefIter::from_bytes(&commit[0], hash_kind(id))
            .tree_id()
            .map_err(|e| anyhow!("{}", diagnostic(&e.to_string())))?
            .to_string();
        let mut pending = vec![(String::new(), tree.clone())];
        let mut shot = Snapshot {
            commit: Some(id.to_owned()),
            tree: tree.clone(),
            ..Default::default()
        };
        let mut files = BTreeMap::new();
        let mut folders = BTreeMap::from([(String::new(), tree)]);
        while !pending.is_empty() {
            self.check()?;
            self.allow(pending.len());
            let ids: Vec<_> = pending.iter().map(|(_, id)| id.clone()).collect();
            let trees = self.listing(|op, limit| op.batch(&ids, "tree", limit))?;
            for ((prefix, _), data) in std::mem::take(&mut pending).into_iter().zip(trees) {
                for entry in gix_object::TreeRefIter::from_bytes(&data, hash_kind(id)) {
                    let entry = entry.map_err(|e| anyhow!("{}", diagnostic(&e.to_string())))?;
                    let name = String::from_utf8_lossy(entry.filename);
                    let path = format!("{prefix}{name}");
                    if matches!(name, std::borrow::Cow::Owned(_))
                        || name.contains('/')
                        || path_ok(&path).is_err()
                    {
                        shot.omit(&path);
                        continue;
                    }
                    ensure!(
                        !files.contains_key(&path) && !folders.contains_key(&path),
                        "duplicate tree entry"
                    );
                    // The first folder is the root.
                    if files.len() + folders.len() > self.reader.budgets.files {
                        return Err(self.reader.budgets.too_many_files());
                    }
                    let oid = entry.oid.to_string();
                    if entry.mode.is_tree() {
                        folders.insert(path.clone(), oid.clone());
                        let directory = format!("{path}/");
                        if only.is_none_or(|paths| {
                            paths
                                .range(directory.clone()..)
                                .next()
                                .is_some_and(|p| p.starts_with(&directory))
                        }) {
                            pending.push((directory, oid));
                        }
                    } else if only.is_none_or(|paths| paths.contains(&path)) {
                        files.insert(
                            path,
                            Entry {
                                id: oid,
                                size: 0,
                                mode: entry.mode.kind() as u32,
                            },
                        );
                    }
                }
            }
        }
        self.allow(files.len());
        // Another version often has most of these files.
        let like = kept::newest(only.is_none());
        self.sizes(&mut files, like.as_ref())?;
        shot.files = Files::new(files, &like.iter().map(|s| &s.files).collect::<Vec<_>>());
        shot.folders = Arc::new(folders);
        Ok(shot)
    }

    // Query metadata only, including for unchanged index entries whose
    // checkout size can differ from the canonical blob size.
    fn sizes(
        &mut self,
        files: &mut BTreeMap<String, Entry>,
        like: Option<&Snapshot>,
    ) -> Result<()> {
        let mut asked = Vec::new();
        let mut like = like.map(|like| like.files.walk());
        for (path, entry) in files.iter_mut().filter(|(_, e)| e.mode != 0o160000) {
            match like.as_mut().and_then(|like| like.get(path)) {
                Some(known) if known.id == entry.id => entry.size = known.size,
                _ => asked.push(entry),
            }
        }
        if !asked.is_empty() {
            let ids: Vec<_> = asked.iter().map(|e| e.id.clone()).collect();
            let ids = lines(&ids)?;
            let sizes = self.listing(|op, limit| {
                op.git(&["cat-file", "--batch-check", "--buffer"], &ids, limit)
            })?;
            let sizes = String::from_utf8(sizes)?;
            let mut sizes = sizes.lines();
            for entry in asked {
                entry.size =
                    header(sizes.next().context("missing blob")?, &entry.id, "blob")? as u64;
            }
        }
        self.check()?;
        Ok(())
    }

    /// The time for one operation is meant for a repository of a usual size. A disk that has
    /// not read these files lately can need this much more.
    fn allow(&mut self, files: usize) {
        self.deadline += Duration::from_micros(50 * files as u64);
    }

    /// Names, ids and sizes of files have a limit that goes with the number of files, and
    /// leave the one for the content of files alone.
    fn listing<T>(&mut self, read: impl FnOnce(&mut Self, usize) -> Result<T>) -> Result<T> {
        let limit = self.reader.budgets.listing();
        let (bytes, room) = (self.bytes, self.room);
        (self.bytes, self.room) = (0, limit);
        let result = read(self, limit);
        (self.bytes, self.room) = (bytes, room);
        result
    }

    pub(super) fn load<'b>(
        &mut self,
        shot: &Snapshot,
        entries: impl IntoIterator<Item = &'b Entry>,
    ) -> Result<()> {
        let mut pending = BTreeSet::new();
        let mut total = 0;
        for entry in entries {
            self.check()?;
            if entry.unavailable()
                || entry.size > self.reader.budgets.diff_bytes as u64
                || entry.mode == 0o160000
                || self.blobs.contains_key(&entry.id)
            {
                continue;
            }
            if shot.stored.contains(&entry.id) {
                let data = self
                    .reader
                    .store
                    .get(&entry.id, self.reader.budgets.diff_bytes)?;
                self.charge(data.len())?;
                ensure!(
                    hash(&data, hash_kind(&entry.id))? == entry.id,
                    "corrupt stored blob"
                );
                self.blobs.insert(entry.id.clone(), data.into());
            } else if pending.insert(entry.id.clone()) {
                total += entry.size as usize + 100;
                ensure!(total <= self.room - self.bytes, "blob read budget exceeded");
            }
        }
        let ids: Vec<_> = pending.into_iter().collect();
        let objects = self.batch(&ids, "blob", total)?;
        for (id, data) in ids.into_iter().zip(objects) {
            self.blobs.insert(id, data.into());
        }
        self.check()
    }

    // Encode each directory bottom-up, including Git's special ordering
    // for tree names. This describes the capture. A later commit may use
    // different filters, attributes or a different selection of files.
    // A folder without a change has the tree that it has in the commit.
    fn tree_id(&self, files: &Files, head: Option<&Snapshot>, kind: Kind) -> Result<String> {
        use gix_object::{Tree, WriteTo, tree};
        let oid = |id: &str| {
            gix_hash::ObjectId::from_hex(id.as_bytes())
                .map_err(|e| anyhow!("{}", diagnostic(&e.to_string())))
        };
        // Its trees also name what is not in its files.
        let head = head.filter(|head| head.omitted_count == 0);
        let nothing = Files::default();
        let before = head.map_or(&nothing, |head| &head.files);
        let mut changed = BTreeSet::from([""]);
        for (mut path, ..) in files.differences(before) {
            while let Some((folder, _)) = path.rsplit_once('/')
                && changed.insert(folder)
            {
                path = folder;
            }
        }
        let mut trees = BTreeMap::<&str, gix_hash::ObjectId>::new();
        let folders = head.map_or(0, |head| head.folders.len() - 1);
        let mut count = files.len() + folders;
        // The folders in one come after it.
        for &folder in changed.iter().rev() {
            self.check()?;
            let mut tree = Tree::empty();
            for child in files.children(folder) {
                let name = child.path.rsplit('/').next().unwrap_or(child.path);
                let (id, mode) = match child.file {
                    Some(entry) if entry.unavailable() => return Ok(String::new()),
                    Some(entry) => (
                        oid(&entry.id)?,
                        entry
                            .mode
                            .try_into()
                            .map_err(|_| anyhow!("invalid file mode"))?,
                    ),
                    None => {
                        let known = || head?.folders.get(child.path);
                        let id = match trees.get(child.path) {
                            Some(id) => *id,
                            None => oid(known().context("missing tree")?)?,
                        };
                        (id, tree::EntryKind::Tree.into())
                    }
                };
                tree.entries.push(tree::Entry {
                    filename: name.into(),
                    oid: id,
                    mode,
                });
            }
            if !folder.is_empty() {
                let before = head.is_some_and(|head| head.folders.contains_key(folder));
                count -= usize::from(before);
                if tree.entries.is_empty() {
                    continue;
                }
                count += 1;
            }
            tree.entries.sort_unstable();
            ensure!(tree.size() <= MAX_FILE as u64, "tree object too large");
            let mut data = Vec::new();
            tree.write_to(&mut data)?;
            let id = gix_object::compute_hash(kind, gix_object::Kind::Tree, &data)
                .map_err(|e| anyhow!("{}", diagnostic(&e.to_string())))?;
            trees.insert(folder, id);
        }
        // Counted as the trees of a commit list them.
        if count > self.reader.budgets.files {
            return Err(self.reader.budgets.too_many_files());
        }
        Ok(trees[""].to_string())
    }
}

impl Operation<'_> {
    // Ref names are generated here, never taken from a target or revision
    // expression. Do not dereference symbolic refs or write through symlinks.
    fn ref_root(&mut self) -> Result<PathBuf> {
        let root = &self.reader.root;
        let common = self
            .path(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?
            .canonicalize()?;
        // Git may read a .git file differently from us, or it may have changed
        // since this reader opened. Never write to a place that was not checked.
        let checked = match &self.reader.link {
            Some(Link::Own(dir) | Link::Worktree(dir)) => common == *dir,
            None => common == *root || common == root.join(".git"),
        };
        ensure!(checked, "unexpected git directory");
        for name in ["packed-refs", "reftable", "logs", "logs/refs", "refs"] {
            reject_link(&common.join(name))?;
        }
        Ok(common)
    }

    pub(super) fn check_pins(
        &mut self,
        refs: &mut Vec<(&str, String)>,
    ) -> rvw_core::Result<Vec<String>> {
        let ids: Vec<_> = refs.iter().map(|(_, id)| id.clone()).collect();
        let input = lines(&ids).map_err(|e| rvw_core::Error::Permanent(e.to_string()))?;
        let response = self
            .git(&["cat-file", "--batch-check"], &input, 4096)
            .map_err(|e| rvw_core::Error::Invalid(diagnostic(&format!("{e:#}"))))?;
        let response = String::from_utf8_lossy(&response);
        let mut missing = Vec::new();
        if response.lines().count() != ids.len() {
            return Err(rvw_core::Error::Invalid("incomplete pin check".into()));
        }
        for (id, line) in ids.into_iter().zip(response.lines()) {
            if line == format!("{id} missing") {
                missing.push(id);
            } else {
                header(line, &id, "commit").map_err(|e| rvw_core::Error::Invalid(e.to_string()))?;
            }
        }
        refs.retain(|(_, id)| !missing.contains(id));
        Ok(missing)
    }

    pub(super) fn update_refs(
        &mut self,
        review: i64,
        revision: Option<(u32, Vec<(&str, String)>)>,
    ) -> Result<()> {
        if revision.as_ref().is_some_and(|(_, ids)| ids.is_empty()) {
            return Ok(());
        }
        if revision.is_none() && repository_at(&self.reader.root)?.is_none() {
            return Ok(());
        }
        let common = self.ref_root()?;
        let namespace = format!("refs/review-master/{review}/");
        for root in [&common, &common.join("logs")] {
            reject_link(&root.join("refs/review-master"))?;
            reject_link(&root.join(&namespace[..namespace.len() - 1]))?;
        }
        let mut input = String::new();
        if let Some((n, ids)) = revision {
            for (role, id) in ids {
                check_id(&id)?;
                let name = format!("{namespace}{n}-{role}");
                reject_link(&common.join(&name))?;
                reject_link(&common.join("logs").join(&name))?;
                input.push_str(&format!("update {name} {id}\n"));
            }
        } else {
            let existing = String::from_utf8(self.git(
                &["for-each-ref", "--format=%(refname)", &namespace],
                &[],
                MAX_OUTPUT,
            )?)?;
            for (i, name) in existing.lines().enumerate() {
                self.check()?;
                ensure!(i < MAX_ITEMS, "pin count limit exceeded");
                let Some((n, role)) = name
                    .strip_prefix(&namespace)
                    .and_then(|s| s.split_once('-'))
                else {
                    continue;
                };
                if n.parse::<u32>().is_ok() && matches!(role, "head" | "base" | "requested") {
                    reject_link(&common.join(name))?;
                    reject_link(&common.join("logs").join(name))?;
                    input.push_str(&format!("delete {name}\n"));
                }
            }
        }
        if !input.is_empty() {
            self.git(
                &["update-ref", "--no-deref", "--stdin"],
                input.as_bytes(),
                4096,
            )?;
        }
        Ok(())
    }
}

fn reject_link(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => ensure!(!meta.is_symlink(), "unexpected symlink in git metadata"),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// The path in a file that leads elsewhere. Like Git, trim only line ends, so
/// that we check the directory Git uses.
fn metadata_text(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file() && meta.len() <= 4096, "invalid git metadata");
    let mut text = String::new();
    let file: fs::File = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?
    .into();
    file.take(4097).read_to_string(&mut text)?;
    ensure!(text.len() <= 4096, "git metadata too large");
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

fn validate_common(common: &Path) -> Result<()> {
    reject_link(&common.join("objects"))?;
    reject_shared(common)
}

fn reject_shared(common: &Path) -> Result<()> {
    ensure!(
        !common.join("commondir").try_exists()?,
        "unexpected common directory"
    );
    Ok(())
}

/// Something about a repository that a person can put right, in their words.
#[derive(Debug)]
pub struct Refusal(pub(super) String);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

/// The part of an error to show a person, if any of it is meant for them.
pub fn refusal(error: &anyhow::Error) -> Option<&Refusal> {
    error.downcast_ref().or_else(|| {
        error
            .downcast_ref::<std::io::Error>()?
            .get_ref()?
            .downcast_ref()
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Repository {
    Checkout,
    Bare,
}

/// What this directory itself holds. An empty `.git` directory or file, which
/// some sandboxes leave behind, is passed over. A directory with `HEAD` or
/// `objects`, a file with content and a link count even when damaged or
/// leading nowhere, because work belonged to them. Git would pass over the
/// directory or link and answer for the repository above.
pub fn repository_at(root: &Path) -> std::io::Result<Option<Repository>> {
    let dot = root.join(".git");
    let found = match present(&dot)? {
        Some(meta) if meta.is_file() => meta.len() > 0,
        Some(_) => entry(&dot.join("HEAD"))? || entry(&dot.join("objects"))?,
        None => entry(&dot)?,
    };
    Ok(if found {
        Some(Repository::Checkout)
    } else if is_git_directory(root)? {
        Some(Repository::Bare)
    } else {
        None
    })
}

/// Whether the name exists, even as a link to a place that is gone.
pub(super) fn entry(path: &Path) -> std::io::Result<bool> {
    Ok(lookup(path, fs::symlink_metadata(path))?.is_some())
}

fn present(path: &Path) -> std::io::Result<Option<fs::Metadata>> {
    lookup(path, fs::metadata(path))
}

/// Only a missing file is absent. One that cannot be read is an error.
fn lookup(
    path: &Path,
    meta: std::io::Result<fs::Metadata>,
) -> std::io::Result<Option<fs::Metadata>> {
    match meta {
        Ok(meta) => Ok(Some(meta)),
        Err(e)
            if matches!(
                e.raw_os_error().map(rustix::io::Errno::from_raw_os_error),
                Some(
                    rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP
                )
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(unreadable(path, e)),
    }
}

fn unreadable(path: &Path, error: std::io::Error) -> std::io::Error {
    if error.kind() != ErrorKind::PermissionDenied {
        return error;
    }
    let message = format!("Cannot read {}. Check its permissions.", path.display());
    std::io::Error::new(error.kind(), Refusal(message))
}

/// The test Git uses while it looks upward.
fn is_git_directory(dir: &Path) -> std::io::Result<bool> {
    // Git takes both from the directory that a commondir file names.
    let shared = entry(&dir.join("commondir"))?;
    for name in ["objects", "refs"] {
        if !shared && !present(&dir.join(name))?.is_some_and(|m| m.is_dir()) {
            return Ok(false);
        }
    }
    let head = dir.join("HEAD");
    if let Ok(target) = fs::read_link(&head) {
        return Ok(target.starts_with("refs"));
    }
    if !present(&head)?.is_some_and(|m| m.is_file()) {
        return Ok(false);
    }
    let mut text = Vec::new();
    fs::File::open(&head)
        .and_then(|file| file.take(256).read_to_end(&mut text))
        .map_err(|e| unreadable(&head, e))?;
    Ok(match text.strip_prefix(b"ref:") {
        Some(name) => name.trim_ascii_start().starts_with(b"refs/"),
        None => text.len() >= 40 && text[..40].iter().all(u8::is_ascii_hexdigit),
    })
}

/// What a person calls the repository of this directory. A linked worktree has the
/// name of its main checkout, or of the bare repository. That takes a few small
/// reads and no Git. What does not lead back here has the name of its own folder.
pub fn repository_name(root: &Path) -> String {
    let linked = || {
        let dot = root.join(".git");
        let git_dir = root.join(metadata_text(&dot).ok()?.strip_prefix("gitdir: ")?);
        let back = git_dir.join(metadata_text(&git_dir.join("gitdir")).ok()?);
        if back.canonicalize().ok()? != dot.canonicalize().ok()? {
            return None;
        }
        let common = git_dir.join(metadata_text(&git_dir.join("commondir")).ok()?);
        let common = common.canonicalize().ok()?;
        // ".git", or a hidden folder with the bare repository beside its worktrees.
        let hidden = common.file_name()?.to_string_lossy().starts_with('.');
        Some(match common.parent() {
            Some(parent) if hidden => parent.to_owned(),
            _ => common,
        })
    };
    let linked = linked();
    let directory = linked.as_deref().unwrap_or(root);
    let name = directory.file_name().unwrap_or_default().to_string_lossy();
    match &linked {
        Some(_) => name.strip_suffix(".git").unwrap_or(&name).to_owned(),
        None => name.into_owned(),
    }
}

/// How a checkout's `.git` file leads to its Git directory.
#[derive(Clone, Debug)]
pub(super) enum Link {
    /// A linked worktree, by the common directory that registers it.
    Worktree(PathBuf),
    /// A submodule's own Git directory, which names the checkout.
    Own(PathBuf),
}

impl Operation<'_> {
    // Never let an arbitrary .git file turn an opened directory into a view
    // of another repository. The Git directory has to lead back here.
    pub(super) fn link(&mut self) -> Result<Option<Link>> {
        let root = &self.reader.root;
        let dot = match repository_at(root)? {
            None => return Ok(None),
            Some(Repository::Bare) => root.clone(),
            Some(Repository::Checkout) => root.join(".git"),
        };
        let meta = fs::symlink_metadata(&dot)?;
        ensure!(
            !meta.is_symlink(),
            Refusal(format!(
                "{} is a symbolic link, which Review Master does not follow. Replace the link with the Git directory it points to.",
                dot.display()
            ))
        );
        if meta.is_dir() {
            ensure!(
                is_git_directory(&dot)?,
                Refusal(format!(
                    "{} is damaged: Git does not accept its HEAD, objects or refs. Repair it, or move it away to open the directory without it.",
                    dot.display()
                ))
            );
            // The registration of a linked worktree also looks like a repository.
            ensure!(
                dot != *root || !entry(&dot.join("commondir"))? || !entry(&dot.join("gitdir"))?,
                Refusal("Choose a working directory outside Git metadata".into())
            );
            // A bare repository leads nowhere else, so its objects may be on
            // another drive.
            if dot == *root {
                reject_shared(&dot)
            } else {
                validate_common(&dot)
            }
            .with_context(|| {
                Refusal(format!(
                    "{} takes its objects or refs from another directory, which Review Master does not follow.",
                    dot.display()
                ))
            })?;
            return Ok(None);
        }
        let explain = |e: anyhow::Error, reason: &str| {
            let text = format!("{e:#}");
            if command::stopped(&e).is_some() {
                return e;
            }
            let dot = dot.display();
            let message = if text.contains("Permission denied") {
                format!("Cannot read {dot} or the repository it leads to. Check their permissions.")
            } else if let Some(reason) = command::said(&e) {
                format!("Git cannot read the repository {dot} leads to: {reason}")
            } else {
                format!("{dot} {reason}")
            };
            e.context(Refusal(message))
        };
        let git_dir = metadata_text(&dot)
            .and_then(|text| {
                let path = text
                    .strip_prefix("gitdir: ")
                    .context("invalid git directory")?;
                Ok(root.join(path).canonicalize()?)
            })
            .map_err(|e| {
                explain(
                    e,
                    "does not lead to a repository. Repair it with Git, or remove it to open the directory without one.",
                )
            })?;
        self.registered(&git_dir).map(Some).map_err(|e| {
            explain(
                e,
                "leads to a repository that does not lead back here. If you moved a worktree, run git worktree repair in it. If this is the repository's only checkout, set core.worktree to it.",
            )
        })
    }

    fn registered(&mut self, git_dir: &Path) -> Result<Link> {
        let root = &self.reader.root;
        if !git_dir.join("commondir").try_exists()? {
            validate_common(git_dir)?;
            let checkout = self.setting(git_dir, "core.worktree")?;
            if git_dir.join(checkout).canonicalize().ok().as_ref() != Some(root) {
                ensure!(
                    self.setting(git_dir, "core.bare")? != Path::new("true"),
                    Refusal(format!(
                        "{} leads to a bare repository, which has no working tree. Use a checkout of it.",
                        root.join(".git").display()
                    ))
                );
                bail!("unexpected working tree");
            }
            return Ok(Link::Own(git_dir.into()));
        }
        let back = metadata_text(&git_dir.join("gitdir"))?;
        ensure!(
            git_dir.join(back).canonicalize()? == root.join(".git"),
            "unregistered worktree"
        );
        let common = metadata_text(&git_dir.join("commondir"))?;
        let common = git_dir.join(common).canonicalize()?;
        ensure!(
            git_dir.parent() == Some(common.join("worktrees").as_path()),
            "unexpected worktree registration"
        );
        validate_common(&common)?;
        Ok(Link::Worktree(common))
    }

    fn setting(&mut self, git_dir: &Path, key: &str) -> Result<PathBuf> {
        self.path(&[
            "--git-dir",
            git_dir
                .to_str()
                .context("Expected a UTF-8 repository path")?,
            "config",
            "--default",
            "",
            "--get",
            key,
        ])
    }

    /// One path from Git, which may itself end in a space.
    fn path(&mut self, args: &[&str]) -> Result<PathBuf> {
        let text = String::from_utf8(self.git(args, &[], 4096 + 1)?)?;
        Ok(text.strip_suffix('\n').unwrap_or(&text).into())
    }
}

#[test]
fn wrong_object_type_is_distinct_from_a_missing_object() {
    let msg = header("abc blob 12", "abc", "tree")
        .unwrap_err()
        .to_string();
    assert!(msg.contains("blob") && msg.contains("tree") && !msg.contains("missing"));
}

#[test]
fn refs_are_never_written_after_the_git_file_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let store = Arc::new(DirectoryStore::new(root.join("cache")).unwrap());
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.current_dir(&root).env_clear().args(args);
        git.env("PATH", std::env::var_os("PATH").unwrap());
        assert!(git.status().unwrap().success(), "{args:?}");
    };
    git(&["init", "-q", "victim"]);
    git(&["init", "-q", "--separate-git-dir", "own", "tree"]);
    let tree = root.join("tree");
    git(&[
        "-C",
        "tree",
        "config",
        "core.worktree",
        tree.to_str().unwrap(),
    ]);
    let reader = Reader::new(&tree, store).unwrap();
    assert_eq!(reader.operation().ref_root().unwrap(), root.join("own"));
    fs::write(tree.join(".git"), "gitdir: ../victim/.git\n").unwrap();
    assert!(reader.operation().ref_root().is_err());
}
