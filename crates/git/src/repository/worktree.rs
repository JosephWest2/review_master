//! The index supplies clean blobs. Ask Git for cached stat data only:
//! even a read-only diff-files may invoke a clean driver for a racy file.
use super::*;
use rustix::fs::{AtFlags, FileType, Stat, openat, readlinkat, statat};
use std::{
    io::{self, BufRead},
    os::unix::fs::MetadataExt,
};
mod verify;
use verify::{Cache, Content};

const UNTRACKED: usize = 1000;
const EXTRA_BYTES: usize = 1 << 20;
const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

struct Candidate {
    path: String,
    index: Option<Entry>,
    extra: bool,
}

fn safe_name<'a>(shot: &mut Snapshot, bytes: &'a [u8]) -> Option<&'a str> {
    if let Ok(name) = std::str::from_utf8(bytes)
        && path_ok(name).is_ok()
    {
        Some(name)
    } else {
        shot.omit(&String::from_utf8_lossy(bytes));
        None
    }
}

// --debug appends five stat lines *after* the NUL-terminated name. Keep
// this parser separate from path parsing and fail closed on format changes.
fn cached_stat(input: &mut &[u8]) -> Result<[u32; 9]> {
    let end = input
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .nth(4)
        .context("missing index stat")?
        .0
        + 1;
    let (stat, rest) = input.split_at(end);
    *input = rest;
    let text = std::str::from_utf8(stat)?;
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let mut fields = [0; 9];
    for field in &mut fields {
        *field = numbers.next().context("invalid index stat")?.parse()?;
    }
    Ok(fields)
}

fn clean(stat: &Stat, cached: [u32; 9], mode: u32, index_time: (i64, i64)) -> bool {
    let [cs, cn, ms, mn, _, ino, uid, gid, size] = cached;
    verify::older(stat, index_time)
        && cs == stat.st_ctime as u32
        && cn == stat.st_ctime_nsec as u32
        && ms == stat.st_mtime as u32
        && mn == stat.st_mtime_nsec as u32
        && ino == stat.st_ino as u32
        && uid == stat.st_uid
        && gid == stat.st_gid
        && i64::from(size) == stat.st_size
        && disk_mode(stat) == Some(mode)
}

fn disk_mode(stat: &Stat) -> Option<u32> {
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Symlink => Some(0o120000),
        FileType::RegularFile if stat.st_mode & 0o100 != 0 => Some(0o100755),
        FileType::RegularFile => Some(0o100644),
        _ => None,
    }
}

// Never follow a replaced parent. A directory, or a non-directory in the
// middle, means the old leaf was deleted. ls-files --others lists its replacement.
fn locate<'a>(root: &fs::File, path: &'a str) -> io::Result<Option<(fs::File, &'a str, Stat)>> {
    let mut dir = root.try_clone()?;
    let mut parts = path.split('/');
    let name = parts.next_back().unwrap();
    for part in parts {
        match openat(&dir, part, FLAGS | OFlags::DIRECTORY, Mode::empty()) {
            Ok(fd) => dir = fd.into(),
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP) => {
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
    }
    match statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if disk_mode(&stat).is_some() => Ok(Some((dir, name, stat))),
        Ok(_) | Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Attributes {
    raw: bool,
    text: bool,
    auto: bool,
}

// Keep only the eligible prefix and a bounded sample. Count the remaining
// NULs in the pipe, without allocating or buffering the rest of the listing.
fn untracked(mut input: impl BufRead, limit: usize) -> Result<(usize, (Vec<u8>, usize))> {
    let mut bytes = Vec::new();
    let mut eligible = 0;
    let mut omitted = 0;
    let mut extra = 0;
    while eligible < limit || omitted < 32 {
        let start = bytes.len();
        let n = input.by_ref().take(4098).read_until(0, &mut bytes)?;
        if n == 0 {
            break;
        }
        if bytes.last() != Some(&0) {
            ensure!(n == 4098, "incomplete untracked listing");
            input.skip_until(0)?;
            bytes.push(0);
        }
        if eligible < limit
            && std::str::from_utf8(&bytes[start..bytes.len() - 1]).is_ok_and(|p| path_ok(p).is_ok())
        {
            eligible += 1;
        } else if omitted < 32 {
            omitted += 1;
        } else {
            bytes.truncate(start);
            extra += 1;
        }
    }
    loop {
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        extra += buf.iter().filter(|b| **b == 0).count();
        let n = buf.len();
        input.consume(n);
    }
    Ok((bytes.len(), (bytes, extra)))
}

type IndexStamp = (u64, u64, i64, i64, i64, i64);
fn index_stamp(path: &Path) -> Result<Option<IndexStamp>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            ensure!(m.is_file(), "invalid index file");
            Ok(Some((
                m.dev(),
                m.ino(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            )))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl Operation<'_> {
    fn attributes(&mut self, candidates: &[Candidate]) -> Result<Vec<Attributes>> {
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let autocrlf = self.text(&["config", "--default", "false", "--get", "core.autocrlf"])?;
        let auto = matches!(
            autocrlf.to_ascii_lowercase().as_str(),
            "true" | "input" | "yes" | "1" | "on"
        );
        let mut paths = Vec::new();
        for c in candidates {
            paths.extend_from_slice(c.path.as_bytes());
            paths.push(0);
        }
        let mut cmd = self.command()?;
        cmd.env("GIT_WORK_TREE", &self.reader.root).args([
            "check-attr",
            "-z",
            "--stdin",
            "filter",
            "text",
            "eol",
        ]);
        let raw = self.run(cmd, &paths, MAX_OUTPUT)?;
        let mut fields = raw.split(|b| *b == 0);
        let mut result = Vec::new();
        for c in candidates {
            let mut value = |attr: &[u8]| -> Result<&[u8]> {
                ensure!(
                    fields.next() == Some(c.path.as_bytes()) && fields.next() == Some(attr),
                    "invalid attribute response"
                );
                fields.next().context("missing attribute")
            };
            let raw = !matches!(value(b"filter")?, b"unspecified" | b"unset");
            let text = value(b"text")?;
            let eol = value(b"eol")?;
            let use_auto = text == b"auto"
                || (text == b"unspecified" && auto && !matches!(eol, b"crlf" | b"lf"));
            result.push(Attributes {
                raw,
                auto: use_auto,
                text: use_auto
                    || text == b"set"
                    || (text != b"unset" && matches!(eol, b"crlf" | b"lf")),
            });
        }
        Ok(result)
    }

    pub(crate) fn worktree(&mut self) -> Result<Snapshot> {
        self.capture(None, MAX_BYTES)
    }

    pub(crate) fn standalone(&mut self, paths: &BTreeSet<String>) -> Result<Snapshot> {
        if paths.is_empty() {
            return Ok(Snapshot::default());
        }
        let root = &self.reader.root;
        if !root.join(".git").try_exists()?
            && root.join("HEAD").is_file()
            && root.join("objects").is_dir()
        {
            let id = self.resolve("HEAD")?;
            return self.commit_paths(&id, Some(paths));
        }
        self.capture(Some(paths), MAX_BYTES)
    }

    // Limit Git's scan too for ordinary lists. Very long lists still use
    // exact matching below without risking the OS argument size limit.
    fn list_files(
        &mut self,
        mut cmd: std::process::Command,
        only: Option<&BTreeSet<String>>,
    ) -> Result<Vec<u8>> {
        if let Some(paths) = only
            && paths.iter().map(|p| p.len() + 16).sum::<usize>() < 64 * 1024
        {
            cmd.arg("--").args(paths);
        }
        self.run(cmd, &[], MAX_OUTPUT)
    }

    fn index_files(
        &mut self,
        dir: &fs::File,
        index_time: (i64, i64),
        only: Option<&BTreeSet<String>>,
        shot: &mut Snapshot,
        candidates: &mut Vec<Candidate>,
    ) -> Result<()> {
        let root = &self.reader.root;
        let wanted = |path: &str| only.is_none_or(|paths| paths.contains(path));
        let mut cmd = self.command()?;
        cmd.env("GIT_WORK_TREE", root).args([
            "--literal-pathspecs",
            "ls-files",
            "--stage",
            "-t",
            "--debug",
            "-z",
        ]);
        let raw = self.list_files(cmd, only)?;
        let mut input = raw.as_slice();
        let mut seen = BTreeSet::new();
        while !input.is_empty() {
            self.check()?;
            let n = input
                .iter()
                .position(|b| *b == 0)
                .context("missing index path")?;
            let record = &input[..n];
            input = &input[n + 1..];
            let cached = cached_stat(&mut input)?;
            let tab = record
                .iter()
                .position(|b| *b == b'\t')
                .context("invalid index record")?;
            let Some(path) = safe_name(shot, &record[tab + 1..]) else {
                continue;
            };
            if !wanted(path) {
                continue;
            }
            let meta = std::str::from_utf8(&record[..tab])?;
            let mut fields = meta.split(' ');
            let skip = fields.next() == Some("S");
            let mode = u32::from_str_radix(fields.next().context("missing mode")?, 8)?;
            let id = fields.next().context("missing index id")?;
            ensure!(
                fields.next() == Some("0"),
                "unmerged index entry {}",
                diagnostic(path)
            );
            check_id(id)?;
            ensure!(
                seen.insert(path) && seen.len() <= MAX_FILES,
                "duplicate or excessive index entries"
            );
            let entry = Entry {
                id: id.into(),
                mode,
                size: 0,
            };
            if !skip && mode != 0o160000 {
                let Some((_, _, stat)) = locate(dir, path)? else {
                    continue;
                };
                if !clean(&stat, cached, mode, index_time) {
                    candidates.push(Candidate {
                        path: path.into(),
                        index: Some(entry),
                        extra: false,
                    });
                    continue;
                }
            }
            shot.files.insert(path.into(), entry);
        }
        Ok(())
    }

    fn other_files(
        &mut self,
        plain: bool,
        only: Option<&BTreeSet<String>>,
        shot: &mut Snapshot,
        candidates: &mut Vec<Candidate>,
    ) -> Result<()> {
        let root = &self.reader.root;
        let wanted = |path: &str| only.is_none_or(|paths| paths.contains(path));
        // An empty index applies ignore rules to a plain directory without
        // creating .git there. The user excludes file is the only global input.
        let mut cmd = self.command()?;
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
            .arg("-c")
            .arg(self.excludes()?)
            .args([
                "--literal-pathspecs",
                "ls-files",
                "--others",
                "--exclude-standard",
                "-z",
            ]);
        let others = if !plain && only.is_none() {
            let (bytes, extra) = self.run_with(cmd, &[], |out, _| {
                untracked(io::BufReader::new(out), UNTRACKED)
            })?;
            shot.omitted_count += extra;
            bytes
        } else {
            self.list_files(cmd, only)?
        };
        let mut extras = 0;
        for bytes in others.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            self.check()?;
            let Some(path) = safe_name(shot, bytes) else {
                continue;
            };
            if !wanted(path) {
                continue;
            }
            if !plain && only.is_none() && extras >= UNTRACKED {
                shot.omit(path);
                continue;
            }
            ensure!(
                shot.files.len() + candidates.len() < MAX_FILES,
                "file count limit exceeded"
            );
            extras += 1;
            candidates.push(Candidate {
                path: path.into(),
                index: None,
                extra: !plain,
            });
        }

        Ok(())
    }

    fn listings(
        &mut self,
        dir: &fs::File,
        plain: bool,
        only: Option<&BTreeSet<String>>,
    ) -> Result<(Snapshot, Vec<Candidate>)> {
        let path = if plain {
            None
        } else {
            Some(PathBuf::from(self.text(&[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "index",
            ])?))
        };
        // A concurrent add or reset replaces the index. Discard both
        // listings together, including any omission count, and try again.
        for _ in 0..3 {
            let mut shot = Snapshot::default();
            let mut candidates = Vec::new();
            let stamp = path.as_deref().map(index_stamp).transpose()?.flatten();
            if !plain {
                let time = stamp.map_or((0, 0), |(_, _, s, n, _, _)| (s, n));
                self.index_files(dir, time, only, &mut shot, &mut candidates)?;
            }
            self.other_files(plain, only, &mut shot, &mut candidates)?;
            if let Some(path) = &path
                && index_stamp(path)? != stamp
            {
                continue;
            }
            self.sizes(&mut shot.files)?;
            return Ok((shot, candidates));
        }
        bail!("index changed repeatedly during capture")
    }

    // Only a blob reachable from the captured checkout is protected by
    // the head pin. Copy sparse and clean staged blobs in bounded batches.
    fn preserve_index(
        &mut self,
        shot: &mut Snapshot,
        protected: &BTreeSet<String>,
        remaining: &mut usize,
    ) -> Result<()> {
        let mut ids = Vec::new();
        let mut size = 0;
        for (path, e) in &mut shot.files {
            if e.mode == 0o160000 || protected.contains(&e.id) || shot.stored.contains(&e.id) {
                continue;
            }
            if e.size > (*remaining).min(MAX_FILE) as u64 {
                shot.fingerprints
                    .insert(path.clone(), std::mem::take(&mut e.id));
                continue;
            }
            *remaining -= e.size as usize;
            shot.stored.insert(e.id.clone());
            if self.reader.store.contains(&e.id) {
                continue;
            }
            if size + e.size as usize + 100 > MAX_OUTPUT {
                self.copy_blobs(&ids, size)?;
                ids.clear();
                size = 0;
            }
            size += e.size as usize + 100;
            ids.push(e.id.clone());
        }
        self.copy_blobs(&ids, size)
    }
    fn copy_blobs(&mut self, ids: &[String], size: usize) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        // The payload is already charged to the working snapshot. Only
        // charge the batch headers to Git's separate metadata budget.
        let mut copy = self.reader.operation();
        copy.deadline = self.deadline;
        let blobs = copy.batch(ids, "blob", size)?;
        self.charge(copy.bytes - blobs.iter().map(Vec::len).sum::<usize>())?;
        for (id, data) in ids.iter().zip(blobs) {
            self.check()?;
            self.reader.store.put(id, &data)?;
        }
        Ok(())
    }

    fn capture(
        &mut self,
        only: Option<&BTreeSet<String>>,
        mut remaining: usize,
    ) -> Result<Snapshot> {
        let root = &self.reader.root;
        let plain = !root.join(".git").try_exists()?;
        reject_link(&root.join(".git"))?;
        let dir = fs::File::open(root)?;
        let mut kind = Kind::Sha1;
        if plain {
            ensure!(
                !(root.join("HEAD").is_file() && root.join("objects").is_dir()),
                "bare repository has no working tree"
            );
        } else if self.text(&["rev-parse", "--show-object-format"])? == "sha256" {
            kind = Kind::Sha256;
        }
        let (mut shot, candidates) = self.listings(&dir, plain, only)?;
        let mut protected = BTreeSet::new();
        let mut removed_from_index = BTreeSet::new();
        if !plain && only.is_none() {
            // --revs-only returns no revision for an unborn branch.
            let id = self.text(&["rev-parse", "--revs-only", "HEAD"])?;
            if !id.is_empty() {
                check_id(&id)?;
                let head = self.commit(&id)?;
                for c in &candidates {
                    if c.extra && head.files.contains_key(&c.path) {
                        removed_from_index.insert(c.path.as_str());
                    }
                }
                protected.extend(
                    head.files
                        .into_values()
                        .filter(|e| e.mode != 0o160000)
                        .map(|e| e.id),
                );
                shot.checkout = Some(id);
            }
            self.preserve_index(&mut shot, &protected, &mut remaining)?;
        }
        let key = hash(root.as_os_str().as_encoded_bytes(), Kind::Sha256)?;
        let store = &self.reader.store;
        let mut cache = if only.is_none() && candidates.iter().any(|c| c.index.is_some()) {
            Cache::open(store.as_ref(), &key)
        } else {
            Cache::default()
        };
        let before = Cache::begin();
        for batch in candidates.chunks(4096) {
            let attrs = if plain {
                Vec::new()
            } else {
                self.attributes(batch)?
            };
            for (i, c) in batch.iter().enumerate() {
                self.check()?;
                let path = &c.path;
                let Some((parent, name, stat)) = locate(&dir, path)? else {
                    continue;
                };
                let mode = disk_mode(&stat).unwrap();
                let attr = if mode == 0o120000 {
                    Attributes::default()
                } else {
                    attrs.get(i).copied().unwrap_or_default()
                };
                let limit = remaining.min(if c.extra { EXTRA_BYTES } else { MAX_FILE });
                let mut entry = Entry {
                    mode,
                    id: String::new(),
                    size: stat.st_size as u64,
                };
                let mut content = None;
                if let Some(hit) = cache
                    .get(c, &stat, &attr)
                    .filter(|e| protected.contains(&e.id) || store.contains(&e.id))
                {
                    entry = hit;
                } else if c.index.is_some()
                    || removed_from_index.contains(path.as_str())
                    || entry.size <= limit as u64
                {
                    let mut file = Content::open(&parent, name, &stat)?;
                    (entry.id, entry.size) = file.verify(self, kind, attr, c.index.as_ref())?;
                    content = Some(file);
                }
                if !entry.unavailable()
                    && !protected.contains(&entry.id)
                    && !shot.stored.contains(&entry.id)
                    && !self.blobs.contains_key(&entry.id)
                {
                    if entry.size > limit as u64 {
                        shot.fingerprints
                            .insert(path.clone(), std::mem::take(&mut entry.id));
                    } else {
                        remaining -= entry.size as usize;
                        if let Some(file) = &mut content {
                            let bytes = file.bytes(self, &entry, kind)?;
                            if only.is_some() {
                                self.blobs.insert(entry.id.clone(), bytes.into());
                            } else {
                                store.put(&entry.id, &bytes)?;
                            }
                        }
                        if only.is_none() {
                            shot.stored.insert(entry.id.clone());
                        }
                    }
                }
                if only.is_none() && content.is_some() && !entry.unavailable() {
                    cache.insert(before, c, &stat, attr, &entry);
                }
                if attr.raw && c.index.as_ref().is_none_or(|e| e.id != entry.id) {
                    shot.raw_filters.insert(path.clone());
                }
                if c.extra {
                    shot.untracked.push(path.clone());
                }
                shot.files.insert(path.clone(), entry);
            }
        }
        if only.is_none() {
            shot.tree = self.tree_id(&shot.files, kind)?;
            cache.save(store.as_ref(), &key)?;
        }
        self.check()?;
        Ok(shot)
    }
}

#[cfg(test)]
mod tests;
