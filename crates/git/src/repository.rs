use super::*;
use anyhow::{anyhow, bail};
use gix_hash::Kind;
use rustix::fs::{Mode, OFlags, openat, readlinkat};
use std::{collections::BTreeSet, io::ErrorKind, os::unix::fs::PermissionsExt};

pub(super) fn path_ok(path: &str) -> Result<()> {
    ensure!(
        !path.is_empty()
            && path.len() <= 4096
            && !path.contains(['\0', '\\'])
            && path
                .split('/')
                .all(|s| !matches!(s, "" | "." | "..") && !s.eq_ignore_ascii_case(".git")),
        "unsafe repository path"
    );
    Ok(())
}
fn hash_kind(id: &str) -> Kind {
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
    ensure!(
        fields.next() == Some(id) && fields.next() == Some(kind),
        "missing local {kind} {id}"
    );
    Ok(fields.next().context("missing object size")?.parse()?)
}

impl Operation<'_> {
    pub(super) fn resolve(&mut self, name: &str) -> Result<String> {
        ensure!(
            !name.is_empty()
                && name.len() <= 1024
                && !name.starts_with('-')
                && !name.contains("..")
                && !name.contains([':', '\\', '{', '}', '\0', '\n', ' ']),
            "invalid revision name"
        );
        ensure!(
            self.text(&["rev-parse", "--is-shallow-repository"])? == "false",
            "shallow repository: local history is incomplete"
        );
        let id = self
            .text(&[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{name}^{{commit}}"),
            ])
            .with_context(|| format!("missing local commit {name}"))?;
        check_id(&id)?;
        Ok(id)
    }

    pub(super) fn merge_base(&mut self, base: &str, head: &str) -> Result<String> {
        check_id(base)?;
        check_id(head)?;
        let bases = self
            .text(&["merge-base", "--all", base, head])
            .context("no common ancestor or missing history; try direct")?;
        ensure!(
            bases.lines().count() == 1,
            "multiple merge bases; use direct"
        );
        check_id(&bases)?;
        Ok(bases)
    }

    // Only raw objects, never --filters, --textconv or revision:path.
    fn batch(&mut self, ids: &[String], kind: &str, limit: usize) -> Result<Vec<Vec<u8>>> {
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
                .map_err(|e| anyhow!("{e}"))?;
            ensure!(
                actual
                    == gix_hash::ObjectId::from_hex(id.as_bytes()).map_err(|e| anyhow!("{e}"))?,
                "corrupt {kind} {id}"
            );
            result.push(bytes.to_vec());
            rest = &rest[size + 1..];
        }
        Ok(result)
    }

    pub(super) fn commit(&mut self, id: &str) -> Result<Snapshot> {
        let commit = self.batch(&[id.to_owned()], "commit", MAX_FILE + 128)?;
        let tree = gix_object::CommitRefIter::from_bytes(&commit[0], hash_kind(id))
            .tree_id()
            .map_err(|e| anyhow!("{e}"))?
            .to_string();
        let mut pending = vec![(String::new(), tree.clone())];
        let mut files = BTreeMap::new();
        let mut seen = BTreeSet::new();
        while !pending.is_empty() {
            self.check()?;
            let ids: Vec<_> = pending.iter().map(|(_, id)| id.clone()).collect();
            let trees = self.batch(&ids, "tree", MAX_OUTPUT)?;
            for ((prefix, _), data) in std::mem::take(&mut pending).into_iter().zip(trees) {
                for entry in gix_object::TreeRefIter::from_bytes(&data, hash_kind(id)) {
                    let entry = entry.map_err(|e| anyhow!("{e}"))?;
                    let name = std::str::from_utf8(entry.filename)?;
                    ensure!(!name.contains('/'), "unsafe tree component");
                    let path = format!("{prefix}{name}");
                    path_ok(&path)?;
                    self.charge(path.len())?;
                    ensure!(seen.insert(path.clone()), "duplicate tree entry");
                    ensure!(seen.len() <= MAX_FILES, "tree entry limit exceeded");
                    let oid = entry.oid.to_string();
                    if entry.mode.is_tree() {
                        pending.push((format!("{path}/"), oid));
                    } else {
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
        // Check availability and sizes, without materialising any file contents.
        let ids: Vec<_> = files
            .values()
            .filter(|e| e.mode != 0o160000)
            .map(|e| e.id.clone())
            .collect();
        if !ids.is_empty() {
            let sizes = String::from_utf8(self.git(
                &["cat-file", "--batch-check"],
                &lines(&ids)?,
                MAX_OUTPUT,
            )?)?;
            let mut sizes = sizes.lines();
            for entry in files.values_mut().filter(|e| e.mode != 0o160000) {
                entry.size =
                    header(sizes.next().context("missing blob")?, &entry.id, "blob")? as u64;
            }
        }
        self.check()?;
        Ok(Snapshot {
            commit: Some(id.to_string()),
            tree,
            files,
            untracked: vec![],
            omitted: vec![],
        })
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
            if entry.size > MAX_DIFF as u64
                || entry.mode == 0o160000
                || self.blobs.contains_key(&entry.id)
            {
                continue;
            }
            if shot.commit.is_none() {
                let data = self.reader.store.get(&entry.id, MAX_DIFF)?;
                self.charge(data.len())?;
                ensure!(
                    hash(&data, hash_kind(&entry.id))? == entry.id,
                    "corrupt stored blob"
                );
                self.blobs.insert(entry.id.clone(), data.into());
            } else if pending.insert(entry.id.clone()) {
                total += entry.size as usize + 100;
                ensure!(total <= MAX_BYTES - self.bytes, "blob read budget exceeded");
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
    // for tree names. This gives gate checks the exact tree identity of
    // a future commit without invoking write-tree or writing any objects.
    fn tree_id(&self, files: &BTreeMap<String, Entry>, kind: Kind) -> Result<String> {
        use gix_object::{Tree, WriteTo, tree};
        let mut dirs = BTreeMap::from([("", Tree::empty())]);
        for (path, entry) in files {
            self.check()?;
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            dirs.entry(dir)
                .or_insert_with(Tree::empty)
                .entries
                .push(tree::Entry {
                    filename: name.into(),
                    oid: gix_hash::ObjectId::from_hex(entry.id.as_bytes())
                        .map_err(|e| anyhow!("{e}"))?,
                    mode: entry
                        .mode
                        .try_into()
                        .map_err(|_| anyhow!("invalid file mode"))?,
                });
        }
        let mut count = files.len();
        while let Some((path, mut tree)) = dirs.pop_last() {
            self.check()?;
            tree.entries.sort_unstable();
            ensure!(tree.size() <= MAX_FILE as u64, "tree object too large");
            let mut data = Vec::new();
            tree.write_to(&mut data)?;
            let oid = gix_object::compute_hash(kind, gix_object::Kind::Tree, &data)
                .map_err(|e| anyhow!("{e}"))?;
            if path.is_empty() {
                return Ok(oid.to_string());
            }
            count += 1;
            ensure!(count <= MAX_FILES, "tree entry limit exceeded");
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
            dirs.entry(dir)
                .or_insert_with(Tree::empty)
                .entries
                .push(tree::Entry {
                    filename: name.into(),
                    oid,
                    mode: tree::EntryKind::Tree.into(),
                });
        }
        bail!("missing root tree")
    }

    pub(super) fn worktree(&mut self) -> Result<Snapshot> {
        let root = &self.reader.root;
        let plain = !root.join(".git").try_exists()?;
        reject_link(&root.join(".git"))?;
        let mut files = BTreeMap::new();
        let mut tracked = BTreeSet::new();
        let mut untracked = Vec::new();
        let mut omitted = Vec::new();
        let mut candidates = Vec::new();
        let mut kind = Kind::Sha1;
        if !plain {
            if self.text(&["rev-parse", "--show-object-format"])? == "sha256" {
                kind = Kind::Sha256;
            }
            let mut cmd = self.command();
            cmd.env("GIT_WORK_TREE", root)
                .args(["ls-files", "--stage", "-z"]);
            let index = String::from_utf8(self.run(cmd, &[], MAX_OUTPUT)?)?;
            for record in index.split_terminator('\0') {
                self.check()?;
                let (meta, path) = record.split_once('\t').context("invalid index record")?;
                path_ok(path)?;
                let mut fields = meta.split(' ');
                let mode = fields.next().unwrap_or_default();
                let id = fields.next().context("missing index id")?;
                ensure!(fields.next() == Some("0"), "unmerged index entry {path}");
                check_id(id)?;
                ensure!(
                    tracked.insert(path.to_owned()) && tracked.len() <= MAX_FILES,
                    "duplicate or excessive index entries"
                );
                if mode == "160000" {
                    files.insert(
                        path.into(),
                        Entry {
                            mode: 0o160000,
                            id: id.into(),
                            size: 0,
                        },
                    );
                } else {
                    candidates.push((path.to_owned(), false));
                }
            }
        } else {
            ensure!(
                !(root.join("HEAD").is_file() && root.join("objects").is_dir()),
                "bare repository has no working tree"
            );
        }
        // Supply a temporary, empty index for a plain directory. Git applies
        // nested ignore rules without creating a .git or touching the source.
        let mut cmd = self.command();
        let temp;
        if plain {
            temp = tempfile::tempdir()?;
            for name in ["objects", "refs"] {
                fs::create_dir(temp.path().join(name))?;
            }
            fs::write(temp.path().join("HEAD"), b"ref: refs/heads/main\n")?;
            cmd.env("GIT_DIR", temp.path());
        }
        cmd.env("GIT_WORK_TREE", root)
            .args(["ls-files", "--others", "--exclude-standard", "-z"]);
        let others = String::from_utf8(self.run(cmd, &[], MAX_OUTPUT)?)?;
        for path in others.split_terminator('\0') {
            self.check()?;
            path_ok(path)?;
            ensure!(
                files.len() + candidates.len() < MAX_FILES,
                "file count limit exceeded"
            );
            candidates.push((path.into(), !plain));
        }
        let dir = fs::File::open(root)?;
        for (path, extra) in candidates {
            self.check()?;
            if extra && (untracked.len() >= 1000 || self.bytes >= MAX_BYTES) {
                omitted.push(path);
                continue;
            }
            let limit = if extra { 1 << 20 } else { MAX_FILE };
            let (mode, bytes) = match disk_file(&dir, &path, limit) {
                Ok(Some(pair)) => pair,
                Ok(None) if extra => {
                    omitted.push(path);
                    continue;
                }
                Ok(None) => bail!("file exceeds snapshot size limit: {path}"),
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(e).with_context(|| format!("cannot safely open {path}")),
            };
            if extra && bytes.len() > MAX_BYTES - self.bytes {
                omitted.push(path);
                continue;
            }
            self.charge(bytes.len())?;
            let id = hash(&bytes, kind)?;
            self.reader.store.put(&id, &bytes)?;
            if extra {
                untracked.push(path.clone());
            }
            files.insert(
                path,
                Entry {
                    mode,
                    id,
                    size: bytes.len() as u64,
                },
            );
        }
        let tree = self.tree_id(&files, kind)?;
        self.check()?;
        Ok(Snapshot {
            commit: None,
            tree,
            files,
            untracked,
            omitted,
        })
    }
}

// Resolve one component at a time relative to already-open directories.
// A symlink contributes its link text, never bytes from its destination.
fn disk_file(root: &fs::File, path: &str, limit: usize) -> std::io::Result<Option<(u32, Vec<u8>)>> {
    let mut dir = root.try_clone()?;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut parts = path.split('/').peekable();
    while let Some(name) = parts.next() {
        if parts.peek().is_some() {
            dir = openat(&dir, name, flags | OFlags::DIRECTORY, Mode::empty())?.into();
            continue;
        }
        let file: fs::File = match openat(&dir, name, flags, Mode::empty()) {
            Ok(fd) => fd.into(),
            Err(rustix::io::Errno::LOOP) => {
                let bytes = readlinkat(&dir, name, Vec::new())?.into_bytes();
                return Ok(Some((0o120000, bytes)));
            }
            Err(e) => return Err(e.into()),
        };
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(std::io::Error::other("expected a regular file"));
        }
        if metadata.len() > limit as u64 {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        let mode = if metadata.permissions().mode() & 0o100 != 0 {
            0o100755
        } else {
            0o100644
        };
        return Ok((bytes.len() <= limit).then_some((mode, bytes)));
    }
    Err(std::io::Error::other("empty path"))
}

impl Operation<'_> {
    // Ref names are generated here, never taken from a target or revision
    // expression. Do not dereference symbolic refs or write through symlinks.
    fn ref_root(&mut self) -> Result<PathBuf> {
        let root = &self.reader.root;
        let common = PathBuf::from(self.text(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ])?)
        .canonicalize()?;
        if common != *root && common != root.join(".git") {
            // A linked worktree must be registered by the common directory too.
            let git_dir =
                PathBuf::from(self.text(&["rev-parse", "--absolute-git-dir"])?).canonicalize()?;
            ensure!(
                git_dir.parent() == Some(common.join("worktrees").as_path()),
                "unexpected git directory"
            );
            let back = metadata_text(&git_dir.join("gitdir"))?;
            ensure!(
                Path::new(back.trim_end()).canonicalize()? == root.join(".git"),
                "unregistered worktree"
            );
        }
        for name in ["packed-refs", "reftable", "logs", "logs/refs", "refs"] {
            reject_link(&common.join(name))?;
        }
        Ok(common)
    }

    pub(super) fn update_refs(
        &mut self,
        review: i64,
        revision: Option<(u32, Vec<(&str, String)>)>,
    ) -> Result<()> {
        if revision.as_ref().is_some_and(|(_, ids)| ids.is_empty()) {
            return Ok(());
        }
        if revision.is_none()
            && !self.reader.root.join(".git").exists()
            && !self.reader.root.join("objects").exists()
        {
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
                ensure!(i < MAX_FILES, "pin count limit exceeded");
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
    Ok(text)
}

// Never let an arbitrary .git file turn an opened directory into a view
// of another repository. A linked worktree has a reciprocal registration.
pub(super) fn validate_root(root: &Path) -> Result<()> {
    let dot = root.join(".git");
    match fs::symlink_metadata(&dot) {
        Ok(meta) if meta.is_dir() => {
            reject_link(&dot.join("objects"))?;
            ensure!(
                !dot.join("commondir").try_exists()?,
                "unexpected common directory"
            );
        }
        Ok(meta) if meta.is_file() => {
            let text = metadata_text(&dot)?;
            let location = text
                .trim_end()
                .strip_prefix("gitdir: ")
                .context("invalid git directory")?;
            let git_dir = root.join(location).canonicalize()?;
            let back = metadata_text(&git_dir.join("gitdir"))?;
            ensure!(
                Path::new(back.trim_end()).canonicalize()? == dot,
                "unregistered worktree"
            );
            let common = metadata_text(&git_dir.join("commondir"))?;
            let common = git_dir.join(common.trim_end()).canonicalize()?;
            ensure!(
                git_dir.parent() == Some(common.join("worktrees").as_path()),
                "unexpected worktree registration"
            );
            reject_link(&common.join("objects"))?;
        }
        Ok(_) => bail!("unsafe .git entry"),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
