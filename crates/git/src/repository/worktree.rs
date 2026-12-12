//! The index supplies clean blobs. Ask Git for cached stat data only:
//! even a read-only diff-files may invoke a clean driver for a racy file.
use super::*;
use rustix::fs::{AtFlags, FileType, Stat, openat, readlinkat, statat};
use std::io;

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

fn clean(stat: &Stat, cached: [u32; 9], mode: u32) -> bool {
    let [cs, cn, ms, mn, _, ino, uid, gid, size] = cached;
    cs == stat.st_ctime as u32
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

#[derive(Default)]
struct Attributes {
    raw: bool,
    text: bool,
    auto: bool,
}

impl Attributes {
    fn normalize(&self, bytes: &mut Vec<u8>) {
        if self.raw || !self.text || !bytes.contains(&b'\r') {
            return;
        }
        if self.auto
            && (bytes.contains(&0)
                || bytes
                    .split_inclusive(|b| *b == b'\n')
                    .any(|line| line.strip_suffix(b"\r\n").unwrap_or(line).contains(&b'\r')))
        {
            return;
        }
        let mut out = 0;
        for i in 0..bytes.len() {
            if bytes[i] != b'\r' || bytes.get(i + 1) != Some(&b'\n') {
                bytes[out] = bytes[i];
                out += 1;
            }
        }
        bytes.truncate(out);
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
            ensure!(fields.next() == Some("0"), "unmerged index entry {path}");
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
                if !clean(&stat, cached, mode) {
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
        let others = self.list_files(cmd, only)?;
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

    fn capture(
        &mut self,
        only: Option<&BTreeSet<String>>,
        mut remaining: usize,
    ) -> Result<Snapshot> {
        let root = &self.reader.root;
        let plain = !root.join(".git").try_exists()?;
        reject_link(&root.join(".git"))?;
        let mut shot = Snapshot::default();
        let mut candidates = Vec::new();
        let dir = fs::File::open(root)?;
        let mut kind = Kind::Sha1;
        if plain {
            ensure!(
                !(root.join("HEAD").is_file() && root.join("objects").is_dir()),
                "bare repository has no working tree"
            );
        } else {
            if self.text(&["rev-parse", "--show-object-format"])? == "sha256" {
                kind = Kind::Sha256;
            }
            self.index_files(&dir, only, &mut shot, &mut candidates)?;
            self.sizes(&mut shot.files)?;
        }
        self.other_files(plain, only, &mut shot, &mut candidates)?;
        let attrs = if plain {
            Vec::new()
        } else {
            self.attributes(&candidates)?
        };
        for (i, c) in candidates.into_iter().enumerate() {
            self.check()?;
            let path = c.path;
            let Some((parent, name, stat)) = locate(&dir, &path)? else {
                continue;
            };
            let mode = disk_mode(&stat).unwrap();
            let limit = remaining.min(if c.extra { EXTRA_BYTES } else { MAX_FILE });
            let mut entry = Entry {
                mode,
                id: String::new(),
                size: stat.st_size as u64,
            };
            if entry.size <= limit as u64 {
                let mut bytes = if mode == 0o120000 {
                    readlinkat(&parent, name, Vec::new())?.into_bytes()
                } else {
                    let file: fs::File = openat(&parent, name, FLAGS, Mode::empty())?.into();
                    ensure!(file.metadata()?.is_file(), "expected regular file");
                    let mut bytes = Vec::new();
                    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
                    bytes
                };
                remaining = remaining.saturating_sub(bytes.len());
                if bytes.len() <= limit {
                    if mode != 0o120000
                        && let Some(attr) = attrs.get(i)
                    {
                        if attr.raw {
                            shot.raw_filters.insert(path.clone());
                        }
                        // Auto conversion also preserves an existing CRLF blob.
                        let already_indexed = attr.auto
                            && bytes.contains(&b'\r')
                            && c.index.as_ref().map(|e| e.id.as_str())
                                == Some(&hash(&bytes, kind)?);
                        if !already_indexed {
                            attr.normalize(&mut bytes);
                        }
                    }
                    entry.size = bytes.len() as u64;
                    entry.id = hash(&bytes, kind)?;
                    if only.is_some() {
                        self.blobs.insert(entry.id.clone(), bytes.into());
                    } else if c.index.is_none_or(|e| e.id != entry.id)
                        && shot.stored.insert(entry.id.clone())
                    {
                        self.reader.store.put(&entry.id, &bytes)?;
                    }
                }
            }
            if c.extra {
                shot.untracked.push(path.clone());
            }
            shot.files.insert(path, entry);
        }
        if only.is_none() {
            shot.tree = self.tree_id(&shot.files, kind)?;
        }
        self.check()?;
        Ok(shot)
    }
}

#[test]
fn content_exceeding_the_remaining_budget_stays_present_without_a_blob() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("plain");
    let cache = tmp.path().join("cache");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("a"), "1234").unwrap();
    fs::write(root.join("b"), "5678").unwrap();
    let reader = Reader::new(&root, Arc::new(DirectoryStore::new(&cache).unwrap())).unwrap();
    // Use the same limit check without hashing 128 MiB in a debug build.
    let shot = reader.operation().capture(None, 7).unwrap();
    assert_eq!(shot.files.len(), 2);
    assert!(!shot.files["a"].unavailable());
    assert!(shot.files["b"].unavailable());
    assert_eq!(shot.files["b"].size, 4);
    assert_eq!(
        reader
            .compare(&shot, None)
            .unwrap()
            .rows("b")
            .unwrap()
            .notices,
        [Notice::Large]
    );
    assert_eq!(fs::read_dir(cache).unwrap().count(), 1);
    assert!(shot.tree().is_empty());
}
