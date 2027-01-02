//! The index supplies clean blobs. Ask Git for cached stat data only:
//! even a read-only diff-files may invoke a clean driver for a racy file.
use super::*;
use rustix::fs::{AtFlags, FileType, Stat, openat, readlinkat, statat};
use std::{
    collections::HashSet,
    io::{self, BufRead},
    os::unix::fs::MetadataExt,
};
mod verify;
use verify::{Cache, Content};

const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

struct Candidate {
    path: String,
    index: Option<Entry>,
    // The size on disk that Git recorded with the index entry.
    size: Option<u32>,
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
// The flag marks what `git add -N` left: an empty blob for a file, and no stat.
fn cached_stat(input: &mut &[u8]) -> Result<([u32; 9], bool)> {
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
    let (_, flags) = text.rsplit_once("flags: ").context("missing index flags")?;
    let flags = u32::from_str_radix(flags.trim(), 16)?;
    Ok((fields, flags & 0x2000_0000 != 0))
}

fn clean(stat: &Stat, cached: [u32; 9], mode: u32, index_time: (i64, i64)) -> bool {
    let [cs, cn, ms, mn, _, ino, uid, gid, size] = cached;
    verify::predates_index(stat, index_time)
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
    Ok(stat_file(&dir, name)?.map(|stat| (dir, name, stat)))
}

/// Looks at one file after another, and opens a folder once for all files in it. The
/// result is that of `locate` at some time since the first look into that folder.
struct Places<'a> {
    root: &'a fs::File,
    open: Vec<(&'a str, fs::File)>,
}

impl<'a> Places<'a> {
    fn stat(&mut self, path: &'a str) -> io::Result<Option<Stat>> {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let parts = || folder.split('/').filter(|part| !part.is_empty());
        let same = parts().zip(&self.open).take_while(|(a, (b, _))| a == b);
        let same = same.count();
        self.open.truncate(same);
        for part in parts().skip(same) {
            let dir = self.open.last().map_or(self.root, |(_, dir)| dir);
            match openat(dir, part, FLAGS | OFlags::DIRECTORY, Mode::empty()) {
                Ok(fd) => self.open.push((part, fd.into())),
                Err(
                    rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP,
                ) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
        let dir = self.open.last().map_or(self.root, |(_, dir)| dir);
        stat_file(dir, name)
    }
}

fn stat_file(dir: &fs::File, name: &str) -> io::Result<Option<Stat>> {
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if disk_mode(&stat).is_some() => Ok(Some(stat)),
        Ok(_) | Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Attributes {
    // Only a program that is never run here knows what Git would store.
    raw: bool,
    text: bool,
    auto: bool,
    #[serde(default)]
    lfs: bool,
    #[serde(default)]
    ident: bool,
}

// Each attempt starts with a fresh lookup. Charge the budget and
// publish content only once all passes agree on the same bytes.
struct FileRead<'a> {
    candidate: &'a Candidate,
    attr: Attributes,
    kind: Kind,
    limit: usize,
    stat: Stat,
    verify_large: bool,
}

impl FileRead<'_> {
    fn attributes(&self) -> Attributes {
        if disk_mode(&self.stat) == Some(0o120000) {
            Attributes::default()
        } else if self.attr.ident && self.stat.st_size > (2 * MAX_FILE) as i64 {
            // Too large to rewrite in memory.
            Attributes {
                raw: true,
                ..Default::default()
            }
        } else {
            self.attr
        }
    }

    fn content(
        &self,
        op: &mut Operation<'_>,
        parent: &fs::File,
        name: &str,
        freeze: bool,
        available: impl Fn(&str) -> bool,
    ) -> Result<(Entry, Option<Vec<u8>>)> {
        let mut entry = Entry {
            mode: disk_mode(&self.stat).unwrap(),
            size: self.stat.st_size as u64,
            id: String::new(),
        };
        // CRLF conversion can at most halve the raw length.
        if freeze && entry.size > (2 * MAX_FILE) as u64
            || !self.verify_large && entry.size > self.limit as u64
        {
            return Ok((entry, None));
        }
        let mut file = Content::open(parent, name, &self.stat, freeze, op)?;
        file.normalize(op, &self.stat, self.attributes())?;
        (entry.id, entry.size) = file.verify(
            op,
            self.kind,
            self.attributes(),
            self.candidate.index.as_ref(),
        )?;
        let bytes = if entry.size <= self.limit as u64
            && !available(&entry.id)
            && !op.blobs.contains_key(&entry.id)
        {
            Some(file.bytes(op, &entry, self.kind)?)
        } else {
            None
        };
        // Above the single-copy limit the index itself can attest to
        // the streamed bytes, even if metadata changed during the read.
        if self.stat.st_size <= (2 * MAX_FILE) as i64
            || self
                .candidate
                .index
                .as_ref()
                .is_none_or(|e| e.id != entry.id)
        {
            file.unchanged(&self.stat)?;
        }
        Ok((entry, bytes))
    }
}

// With -t Git emits "? path\0" records before the index. Consume
// whole records so a path can never be mistaken for a stage or stat.
fn untracked(input: &mut impl BufRead, limit: usize, room: usize) -> Result<(Vec<u8>, usize)> {
    let mut bytes = Vec::new();
    let mut eligible = 0;
    let mut omitted = 0;
    let mut extra = 0;
    while input.fill_buf()?.first() == Some(&b'?') {
        let mut tag = [0; 2];
        input.read_exact(&mut tag)?;
        ensure!(tag == *b"? ", "invalid untracked record");
        if eligible >= limit && omitted >= 32 {
            ensure!(input.skip_until(0)? > 0, "incomplete untracked listing");
            extra += 1;
            continue;
        }
        let start = bytes.len();
        let n = input.by_ref().take(4098).read_until(0, &mut bytes)?;
        ensure!(n > 0, "incomplete untracked listing");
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
        ensure!(bytes.len() <= room, "git output limit exceeded");
    }
    Ok((bytes, extra))
}

fn tracked(input: impl io::Read, limit: usize, budgets: &Budgets) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut raw)?;
    if raw.len() > limit && raw.iter().filter(|b| **b == 0).count() > budgets.files {
        return Err(budgets.too_many_files());
    }
    ensure!(raw.len() <= limit, "git output limit exceeded");
    Ok(raw)
}

#[test]
fn a_listing_past_the_buffer_says_that_there_are_too_many_files() {
    let budgets = Budgets {
        files: 20_000,
        ..Default::default()
    };
    let message = |record: &str| {
        let input = record.repeat((8 << 20) / record.len() + 2);
        let error = tracked(input.as_bytes(), 8 << 20, &budgets).unwrap_err();
        error.to_string()
    };
    assert!(message(&format!("{}\0", "a".repeat(200))).contains("more than 20,000 files"));
    assert!(message(&format!("{}\0", "a".repeat(2000))).contains("output limit"));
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

/// Splits Git's list between its records, into parts of about this size. Git ends a path
/// with a NUL and writes five lines after it.
fn records(mut raw: &[u8], size: usize) -> Vec<&[u8]> {
    let mut parts = vec![];
    while raw.len() > size {
        let end = raw[size..].iter().position(|b| *b == 0).and_then(|nul| {
            let lines = raw[size + nul..].iter().enumerate();
            let ends = lines.filter(|(_, b)| **b == b'\n');
            Some(size + nul + ends.map(|(i, _)| i).nth(4)? + 1)
        });
        let Some(end) = end else { break };
        let (part, rest) = raw.split_at(end);
        parts.push(part);
        raw = rest;
    }
    parts.push(raw);
    parts
}

/// A part of the index, in its order.
#[derive(Default)]
struct Indexed {
    files: Vec<(String, Entry)>,
    candidates: Vec<Candidate>,
    omitted: Snapshot,
    first: String,
    last: String,
}

impl Indexed {
    fn read<'b>(
        mut input: &'b [u8],
        dir: &'b fs::File,
        [index_time, before]: [(i64, i64); 2],
        only: Option<&BTreeSet<String>>,
        deadline: Instant,
        budgets: &Budgets,
    ) -> Result<Self> {
        let mut found = Self::default();
        let mut places = Places {
            root: dir,
            open: vec![],
        };
        let wanted = |path: &str| only.is_none_or(|paths| paths.contains(path));
        let mut last = "";
        while !input.is_empty() {
            ensure!(Instant::now() < deadline, "repository operation timed out");
            let n = input
                .iter()
                .position(|b| *b == 0)
                .context("missing index path")?;
            let record = &input[..n];
            input = &input[n + 1..];
            let (cached, placeholder) = cached_stat(&mut input)?;
            let tab = record
                .iter()
                .position(|b| *b == b'\t')
                .context("invalid index record")?;
            let Some(path) = safe_name(&mut found.omitted, &record[tab + 1..]) else {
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
            // Git keeps its index in this order.
            ensure!(last < path, "duplicate index entry");
            if last.is_empty() {
                found.first = path.into();
            }
            last = path;
            if found.files.len() + found.candidates.len() >= budgets.files {
                return Err(budgets.too_many_files());
            }
            let entry = Entry {
                id: id.into(),
                mode,
                size: 0,
            };
            if !skip && mode != 0o160000 {
                let Some(stat) = places
                    .stat(path)
                    .with_context(|| format!("Cannot read {}", diagnostic(path)))?
                else {
                    continue;
                };
                if placeholder
                    || !verify::older(&stat, before)
                    || !clean(&stat, cached, mode, index_time)
                {
                    found.candidates.push(Candidate {
                        path: path.into(),
                        index: Some(entry),
                        size: (placeholder || cached[2] != 0).then_some(cached[8]),
                        extra: false,
                    });
                    continue;
                }
            }
            found.files.push((path.into(), entry));
        }
        found.last = last.into();
        Ok(found)
    }
}

impl Snapshot {
    /// Takes the files of another version in place of its own.
    fn keeps(&mut self, first: &Self, files: &mut BTreeMap<String, Entry>) {
        for (path, entry) in &first.files {
            if files.get(path) == Some(entry) {
                continue;
            }
            // One can have become a folder, or a folder a file.
            files.retain(|p, _| {
                let inside =
                    |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
                !inside(p, path) && !inside(path, p)
            });
            files.insert(path.clone(), entry.clone());
            if first.stored.contains(&entry.id) {
                self.stored.insert(entry.id.clone());
            }
            for (all, some) in [
                (&mut self.raw_filters, &first.raw_filters),
                (&mut self.uncertain, &first.uncertain),
                (&mut self.changing, &first.changing),
            ] {
                all.remove(path);
                all.extend(some.get(path).cloned());
            }
            self.fingerprints.remove(path);
            if let Some(id) = first.fingerprints.get(path) {
                self.fingerprints.insert(path.clone(), id.clone());
            }
            if first.untracked.contains(path) && !self.untracked.contains(path) {
                self.untracked.push(path.clone());
            }
        }
    }
}

/// The blobs of the checkout.
#[derive(Default)]
struct Protected<'a> {
    files: Option<&'a Files>,
    ids: std::cell::OnceCell<HashSet<&'a str>>,
}

impl Protected<'_> {
    fn contains(&self, id: &str) -> bool {
        let files = || self.files.into_iter().flatten();
        let blobs = || files().filter(|(_, e)| e.mode != 0o160000);
        let ids = || blobs().map(|(_, e)| e.id.as_str()).collect();
        self.ids.get_or_init(ids).contains(id)
    }
}

impl Operation<'_> {
    fn attributes(&mut self, candidates: &[Candidate]) -> Result<Vec<Attributes>> {
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let config = self.git(&["config", "-z", "--list"], &[], MAX_OUTPUT)?;
        let config = String::from_utf8_lossy(&config);
        let settings = || config.split('\0').filter_map(|s| s.split_once('\n'));
        let auto = settings()
            .rfind(|(key, _)| *key == "core.autocrlf")
            .is_some_and(|(_, value)| {
                matches!(
                    value.to_ascii_lowercase().as_str(),
                    "true" | "input" | "yes" | "1" | "on"
                )
            });
        // An extension is a program that changes what the pointer names.
        let extended = settings().any(|(key, _)| key.starts_with("lfs.extension."));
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
            "working-tree-encoding",
            "ident",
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
            let filter = value(b"filter")?;
            let encoding = value(b"working-tree-encoding")?;
            let lfs = filter == b"lfs" && !extended;
            let raw = !lfs && !matches!(filter, b"unspecified" | b"unset")
                || !matches!(encoding, b"unspecified" | b"unset" | b"set")
                    && !encoding.eq_ignore_ascii_case(b"utf-8");
            let ident = value(b"ident")? == b"set";
            let text = value(b"text")?;
            let eol = value(b"eol")?;
            let use_auto = text == b"auto"
                || (text == b"unspecified" && auto && !matches!(eol, b"crlf" | b"lf"));
            result.push(Attributes {
                raw,
                lfs: lfs && !raw,
                ident: ident && !raw && !lfs,
                auto: use_auto,
                text: use_auto
                    || text == b"set"
                    || (text != b"unset" && matches!(eol, b"crlf" | b"lf")),
            });
        }
        Ok(result)
    }

    pub(crate) fn worktree(&mut self) -> Result<Snapshot> {
        self.capture(None, self.reader.budgets.bytes)
    }

    pub(crate) fn standalone(&mut self, paths: &BTreeSet<String>) -> Result<Snapshot> {
        if paths.is_empty() {
            return Ok(Snapshot::default());
        }
        let root = &self.reader.root;
        if repository_at(root)? == Some(Repository::Bare) {
            let (id, _) = self.resolve("HEAD")?;
            return self.commit_paths(&id, Some(paths));
        }
        self.capture(Some(paths), self.reader.budgets.bytes)
    }

    /// These files as they are, saved like all of a working tree.
    pub(crate) fn some(&mut self, paths: &BTreeSet<String>) -> Result<Snapshot> {
        let shot = self.standalone(paths)?;
        self.preserve(shot)
    }

    pub(crate) fn preserve(&mut self, mut shot: Snapshot) -> Result<Snapshot> {
        for (id, bytes) in &self.blobs {
            self.reader.store.put(id, bytes)?;
            shot.stored.insert(id.clone());
        }
        let files = shot.files.iter().map(|(p, e)| (p.clone(), e.clone()));
        let mut files = files.collect();
        let mut room = self.reader.budgets.bytes;
        self.preserve_index(&mut shot, &mut files, &Protected::default(), &mut room)?;
        shot.files = Files::new(files, &[]);
        Ok(shot)
    }

    /// A look at each file takes much longer than its line, so several threads share them.
    fn index_files(
        &self,
        raw: &[u8],
        dir: &fs::File,
        times: [(i64, i64); 2],
        only: Option<&BTreeSet<String>>,
        shot: &mut Snapshot,
    ) -> Result<(BTreeMap<String, Entry>, Vec<Candidate>)> {
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        let (deadline, budgets) = (self.deadline, &self.reader.budgets);
        let read = |part| Indexed::read(part, dir, times, only, deadline, budgets);
        let read = &read;
        let parts: Vec<Result<Indexed>> = std::thread::scope(|scope| {
            let mut parts = records(raw, raw.len().div_ceil(workers).max(1 << 20));
            // This thread reads the last one, often all of it.
            let last = parts.pop().unwrap_or_default();
            let others: Vec<_> = parts
                .into_iter()
                .map(|part| scope.spawn(move || read(part)))
                .collect();
            let last = read(last);
            let others = others.into_iter().map(|run| {
                run.join()
                    .unwrap_or_else(|_| bail!("cannot read the index"))
            });
            others.chain([last]).collect()
        });
        let (mut files, mut candidates) = (Vec::new(), Vec::new());
        let mut end = String::new();
        for part in parts {
            let part = part?;
            // Git keeps its index in this order.
            ensure!(
                end < part.first || part.first.is_empty(),
                "duplicate index entry"
            );
            if !part.last.is_empty() {
                end = part.last;
            }
            shot.omitted_count += part.omitted.omitted_count;
            shot.omitted.extend(part.omitted.omitted);
            shot.omitted.truncate(32);
            files.extend(part.files);
            candidates.extend(part.candidates);
        }
        if files.len() + candidates.len() > budgets.files {
            return Err(budgets.too_many_files());
        }
        Ok((files.into_iter().collect(), candidates))
    }

    fn listings(
        &mut self,
        dir: &fs::File,
        plain: bool,
        only: Option<&BTreeSet<String>>,
        before: (i64, i64),
    ) -> Result<(Snapshot, BTreeMap<String, Entry>, Vec<Candidate>)> {
        let root = &self.reader.root;
        let wanted = |path: &str| only.is_none_or(|paths| paths.contains(path));
        // An empty index applies ignore rules to a plain directory without
        // creating .git there. The user excludes file is the only global input.
        let mut cmd = self.command()?;
        let temp;
        let mut index = None;
        if plain {
            temp = tempfile::tempdir()?;
            for name in ["objects", "refs"] {
                fs::create_dir(temp.path().join(name))?;
            }
            fs::write(temp.path().join("HEAD"), b"ref: refs/heads/main\n")?;
            cmd.env("GIT_DIR", temp.path());
        } else {
            index = Some(PathBuf::from(self.text(&[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "index",
            ])?));
        }
        // One Git process reads one index for both sets of paths. If
        // replaced, only its stat shortcut becomes unsafe.
        cmd.env("GIT_WORK_TREE", root)
            .arg("-c")
            .arg(self.excludes()?)
            .args([
                "--literal-pathspecs",
                "ls-files",
                "--stage",
                "-t",
                "--debug",
                "--others",
                "--exclude-standard",
                "-z",
            ]);
        if let Some(paths) = only
            && paths.iter().map(|p| p.len() + 16).sum::<usize>() < 64 * 1024
        {
            cmd.arg("--").args(paths);
        }
        let limit = if !plain && only.is_none() {
            self.reader.budgets.untracked
        } else {
            usize::MAX
        };
        let stamp = index.as_deref().map(index_stamp).transpose()?.flatten();
        if let Some(index) = &index {
            // The index has about 100 bytes for a file.
            let size = fs::metadata(index).map_or(0, |file| file.len());
            self.allow(size as usize / 100);
        }
        let budgets = self.reader.budgets.clone();
        let (raw, others, extra) = self.listing(|op, _| {
            op.run_with(cmd, &[], move |out, room| {
                let mut input = io::BufReader::new(out);
                let (others, extra) = untracked(&mut input, limit, room)?;
                let raw = tracked(input, room, &budgets)?;
                Ok((raw.len() + others.len(), (raw, others, extra)))
            })
        })?;
        let time = match (index, stamp) {
            (Some(path), Some(stamp)) if index_stamp(&path)? == Some(stamp) => (stamp.2, stamp.3),
            _ => (0, 0),
        };
        let mut shot = Snapshot {
            omitted_count: extra,
            ..Default::default()
        };
        let (files, mut candidates) =
            self.index_files(&raw, dir, [time, before], only, &mut shot)?;
        drop(raw);
        let mut extras = 0;
        for bytes in others.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            self.check()?;
            let Some(path) = safe_name(&mut shot, bytes) else {
                continue;
            };
            if !wanted(path) {
                continue;
            }
            if !plain && only.is_none() && extras >= self.reader.budgets.untracked {
                shot.omit(path);
                continue;
            }
            if files.len() + candidates.len() >= self.reader.budgets.files {
                return Err(self.reader.budgets.too_many_files());
            }
            extras += 1;
            candidates.push(Candidate {
                path: path.into(),
                index: None,
                size: None,
                extra: !plain,
            });
        }
        Ok((shot, files, candidates))
    }

    // Only a blob reachable from the captured checkout is protected by
    // the head pin. Copy sparse and clean staged blobs in bounded batches.
    fn preserve_index(
        &mut self,
        shot: &mut Snapshot,
        files: &mut BTreeMap<String, Entry>,
        protected: &Protected<'_>,
        remaining: &mut usize,
    ) -> Result<()> {
        let mut ids = Vec::new();
        let mut size = 0;
        let mut head = protected.files.map(Files::walk);
        for (path, e) in files {
            let kept = head.as_mut().and_then(|head| head.get(path));
            if e.mode == 0o160000
                || kept.is_some_and(|kept| kept.id == e.id)
                || protected.contains(&e.id)
                || shot.stored.contains(&e.id)
            {
                continue;
            }
            if e.size > (*remaining).min(self.reader.budgets.file_bytes) as u64 {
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

    fn capture(&mut self, only: Option<&BTreeSet<String>>, remaining: usize) -> Result<Snapshot> {
        self.capture_at(only, remaining, Cache::begin())
    }

    fn capture_at(
        &mut self,
        only: Option<&BTreeSet<String>>,
        remaining: usize,
        before: (i64, i64),
    ) -> Result<Snapshot> {
        let mut cache = Cache::default();
        let result = self.collect_files(only, remaining, before, &mut cache);
        // A timeout discards the snapshot, but completed verifications
        // remain useful. Preserve the original error if saving also fails.
        let saved = cache.save(self.reader.store.as_ref(), &self.reader.root);
        let shot = result?;
        saved?;
        self.check()?;
        Ok(shot)
    }

    fn collect_files(
        &mut self,
        only: Option<&BTreeSet<String>>,
        mut remaining: usize,
        before: (i64, i64),
        cache: &mut Cache,
    ) -> Result<Snapshot> {
        let root = &self.reader.root;
        let found = repository_at(root)?;
        ensure!(
            found != Some(Repository::Bare),
            "bare repository has no working tree"
        );
        let plain = found.is_none();
        if !plain {
            reject_link(&root.join(".git"))?;
        }
        let dir = fs::File::open(root)?;
        let mut kind = Kind::Sha1;
        if !plain && self.text(&["rev-parse", "--show-object-format"])? == "sha256" {
            kind = Kind::Sha256;
        }
        let mut id = String::new();
        if !plain && only.is_none() {
            // --revs-only returns no revision for an unborn branch.
            id = self.text(&["rev-parse", "--revs-only", "HEAD"])?;
        }
        // Git lists both at the same time.
        let mut other = self.reader.operation();
        other.deadline = self.deadline;
        let (listed, head) = std::thread::scope(|scope| {
            let commit = (!id.is_empty()).then(|| {
                scope.spawn(|| {
                    check_id(&id)?;
                    other.commit(&id)
                })
            });
            let listed = self.listings(&dir, plain, only, before);
            let head = commit.map(|commit| {
                commit
                    .join()
                    .unwrap_or_else(|_| bail!("cannot read the commit"))
            });
            (listed, head)
        });
        let head = head.transpose()?;
        let (mut shot, mut files, candidates) = listed?;
        let head = head.as_ref();
        self.sizes(&mut files, head)?;
        shot.checkout = head.and_then(|head| head.commit.clone());
        let protected = Protected {
            files: head.map(|head| &head.files),
            ..Default::default()
        };
        let mut removed_from_index = BTreeSet::new();
        for c in candidates.iter().filter(|c| c.extra) {
            if head.is_some_and(|head| head.files.contains_key(&c.path)) {
                removed_from_index.insert(c.path.as_str());
            }
        }
        if !plain && only.is_none() {
            self.preserve_index(&mut shot, &mut files, &protected, &mut remaining)?;
        }
        // Like Git, take the executable bit from the index where the disk's
        // means nothing. A clean checkout is then the tree of its commit.
        let bits = plain
            || candidates.is_empty()
            || self.text(&[
                "config",
                "--type=bool",
                "--default=true",
                "--get",
                "core.fileMode",
            ])? == "true";
        let store = &self.reader.store;
        if only.is_none() && candidates.iter().any(|c| c.index.is_some()) {
            *cache = Cache::open(store.as_ref(), root);
        }
        let mut uncertain = BTreeMap::new();
        for batch in candidates.chunks(4096) {
            let attrs = if plain {
                Vec::new()
            } else {
                self.attributes(batch)?
            };
            'files: for (i, c) in batch.iter().enumerate() {
                let path = &c.path;
                let limit = remaining.min(if c.extra {
                    self.reader.budgets.extra_bytes
                } else {
                    self.reader.budgets.file_bytes
                });
                let mut attempt = 0;
                let (read, mut entry, bytes, verified) = loop {
                    self.check()?;
                    let Some((parent, name, stat)) = locate(&dir, path)
                        .with_context(|| format!("Cannot read {}", diagnostic(path)))?
                    else {
                        continue 'files;
                    };
                    let freeze = attempt == 2;
                    let read = FileRead {
                        candidate: c,
                        attr: attrs.get(i).copied().unwrap_or_default(),
                        kind,
                        limit,
                        stat,
                        verify_large: c.index.is_some()
                            || removed_from_index.contains(path.as_str()),
                    };
                    if !freeze
                        && verify::older(&stat, before)
                        && let Some(hit) = cache
                            .get(c, &stat, &read.attributes())
                            .filter(|e| protected.contains(&e.id) || store.contains(&e.id))
                    {
                        break (read, hit, None, false);
                    }
                    match read.content(self, &parent, name, freeze, |id| {
                        protected.contains(id) || shot.stored.contains(id)
                    }) {
                        Err(e) if verify::changed(&e) => {
                            if freeze {
                                continue 'files;
                            }
                            cache.discard(path);
                            attempt += 1;
                        }
                        Err(e) if e.is::<rustix::io::Errno>() => {
                            return Err(e).context(format!("Cannot read {}", diagnostic(path)));
                        }
                        Err(e) => return Err(e),
                        Ok((entry, bytes)) => {
                            if freeze {
                                shot.changing.insert(path.clone());
                            }
                            break (read, entry, bytes, !freeze);
                        }
                    }
                };
                entry.mode = match disk_mode(&read.stat).unwrap() {
                    0o120000 => 0o120000,
                    disk if bits => disk,
                    _ => {
                        let index = c.index.as_ref().map(|e| e.mode);
                        index.filter(|m| *m != 0o120000).unwrap_or(0o100644)
                    }
                };
                let attr = read.attributes();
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
                        if let Some(bytes) = bytes {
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
                if only.is_none() && verified && !entry.unavailable() {
                    cache.insert(before, c, &read.stat, attr, &entry);
                }
                if attr.raw && c.index.as_ref().is_none_or(|e| e.id != entry.id) {
                    shot.raw_filters.insert(path.clone());
                    // Every edit that changes the size is certain. For another
                    // one, keep what Git has and say that it may be out of date.
                    if let Some(index) = &c.index
                        && c.size.is_none_or(|n| n == read.stat.st_size as u32)
                    {
                        shot.fingerprints.remove(path);
                        shot.uncertain.insert(path.clone());
                        let mode = entry.mode;
                        let index = Entry {
                            mode,
                            ..index.clone()
                        };
                        uncertain.insert(path.clone(), index);
                        continue;
                    }
                }
                if c.extra {
                    shot.untracked.push(path.clone());
                }
                files.insert(path.clone(), entry);
            }
        }
        self.sizes(&mut uncertain, None)?;
        if only.is_none() {
            self.preserve_index(&mut shot, &mut uncertain, &protected, &mut remaining)?;
        }
        files.extend(uncertain);
        if let Some(first) = self.first.as_ref().filter(|_| only.is_none()) {
            shot.keeps(first, &mut files);
        }
        // The version before this one also has the parts with files that changed since the
        // commit.
        let before = kept::newest(only.is_none());
        let like: Vec<_> = head.into_iter().chain(&before).map(|s| &s.files).collect();
        shot.files = Files::new(files, &like);
        if only.is_none() {
            shot.tree = self.tree_id(&shot.files, head, kind)?;
        }
        self.check()?;
        Ok(shot)
    }
}

/// Compared only across a build, in the starting snapshot's path order.
pub struct IndexStamps(Vec<Option<verify::Stamp>>);

impl IndexStamps {
    /// A file that was touched between two calls with this snapshot.
    pub fn difference<'a>(&self, other: &Self, saved: &'a Snapshot) -> Option<&'a str> {
        let mut pairs = saved.files().keys().zip(self.0.iter().zip(&other.0));
        pairs
            .find(|(_, (a, b))| a != b)
            .map(|(name, _)| name.as_str())
    }
}

/// With more files than this, listing them takes longer than anybody should wait for the
/// first one.
const MANY: usize = 60_000;

impl Reader {
    /// Whether listing all files takes long.
    pub fn lists_slowly(&self) -> bool {
        let count = || -> Result<usize> {
            let git = self.root.join(".git");
            let index = if git.is_dir() {
                git.join("index")
            } else {
                let args = ["rev-parse", "--path-format=absolute", "--git-path", "index"];
                self.operation().path(&args)?
            };
            // It begins with a name, a version and the number of its entries.
            let mut header = [0; 12];
            fs::File::open(index)?.read_exact(&mut header)?;
            Ok(u32::from_be_bytes(header[8..].try_into()?) as usize)
        };
        count().is_ok_and(|count| count > MANY && count <= self.budgets.files)
    }

    /// What this path can open with: the file, or some files of the folder. Of the root it
    /// is those directly in it.
    pub fn first_files(&self, path: &str) -> Option<BTreeSet<String>> {
        let mut op = self.operation();
        if !path.is_empty() && !self.root.join(path).is_dir() {
            return Some(BTreeSet::from([path.into()]));
        }
        let folder = format!("{path}/");
        let mut args = vec!["--literal-pathspecs", "ls-files", "-z"];
        if !path.is_empty() {
            args.extend(["--", &folder]);
        }
        let names = op.listing(|op, limit| op.git(&args, &[], limit)).ok()?;
        let names = names.split(|b| *b == 0).filter(|name| !name.is_empty());
        let names = names.filter(|name| !path.is_empty() || !name.contains(&b'/'));
        let names = names.filter_map(|name| std::str::from_utf8(name).ok());
        Some(names.take(100).map(str::to_owned).collect())
    }

    /// A checkout and return can restore every byte that the indexer read.
    /// Use the same no-follow lookup as the snapshot, including for symlinks.
    pub fn index_stamps(root: &Path, saved: &Snapshot) -> Result<IndexStamps> {
        let dir = fs::File::open(root)?;
        let mut stamps = Vec::with_capacity(saved.files().len());
        for path in saved.files().keys() {
            path_ok(path)?;
            // Sparse checkout entries and submodules need no file on disk.
            let found =
                locate(&dir, path).with_context(|| format!("Cannot read {}", diagnostic(path)))?;
            stamps.push(found.map(|(_, _, stat)| verify::Stamp::from(&stat)));
        }
        Ok(IndexStamps(stamps))
    }

    /// Open a local index input, including ignored sources. Never follow a
    /// symlink or block on a pipe, even if a parent is replaced during lookup.
    pub fn index_input(root: &Path, path: &str) -> Result<fs::File> {
        path_ok(path)?;
        let dir = fs::File::open(root)?;
        let (parent, name, _) = locate(&dir, path)?.context("Missing index input")?;
        let file = fs::File::from(openat(&parent, name, FLAGS, Mode::empty())?);
        ensure!(file.metadata()?.is_file(), "Expected a regular index input");
        Ok(file)
    }
}

#[cfg(test)]
mod tests;
