//! A stat match is useful only when a same-tick edit cannot hide behind it.
use super::*;
use std::io::{Cursor, Seek};
use std::time::{SystemTime, UNIX_EPOCH};

type Time = (i64, i64);
fn timestamp(time: SystemTime) -> Time {
    let d = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_secs() as _, d.subsec_nanos() as _)
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Stamp {
    device: u64,
    inode: u64,
    modified: Time,
    changed: Time,
    size: i64,
    mode: u32,
}
impl From<&Stat> for Stamp {
    fn from(s: &Stat) -> Self {
        Self {
            device: s.st_dev as _,
            inode: s.st_ino as _,
            modified: (s.st_mtime as _, s.st_mtime_nsec as _),
            changed: (s.st_ctime as _, s.st_ctime_nsec as _),
            mode: s.st_mode as _,
            size: s.st_size,
        }
    }
}
pub(super) fn older(stat: &Stat, time: Time) -> bool {
    let stamp = Stamp::from(stat);
    let cutoff = (time.0.saturating_sub(2), time.1);
    stamp.modified < cutoff && stamp.changed < cutoff
}

pub(super) fn predates_index(stat: &Stat, time: Time) -> bool {
    let stamp = Stamp::from(stat);
    // A whole-second worktree stamp can cover a later, finer index tick.
    [stamp.modified, stamp.changed]
        .into_iter()
        .all(|t| t < time && (t.1 != 0 || t.0.saturating_add(2) < time.0))
}

#[derive(Serialize, Deserialize)]
struct Verified {
    stamp: Stamp,
    index: String,
    attr: Attributes,
    entry: Entry,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Cache {
    verified_before: Time,
    entries: BTreeMap<String, Verified>,
    #[serde(skip)]
    changed: bool,
}
impl Cache {
    pub fn open(store: &dyn SnapshotStore, root: &Path) -> Self {
        store
            .verification(root)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, store: &dyn SnapshotStore, root: &Path) -> Result<()> {
        if self.changed {
            store.cache_verification(root, &serde_json::to_vec(self)?)?;
        }
        Ok(())
    }
    pub fn begin() -> Time {
        timestamp(SystemTime::now())
    }
    pub fn get(&self, c: &Candidate, stat: &Stat, attr: &Attributes) -> Option<Entry> {
        let v = self.entries.get(&c.path)?;
        (older(stat, self.verified_before)
            && v.stamp == Stamp::from(stat)
            && v.index == c.index.as_ref()?.id
            && v.attr == *attr)
            .then(|| v.entry.clone())
    }
    pub fn discard(&mut self, path: &str) {
        self.changed |= self.entries.remove(path).is_some();
    }

    pub fn insert(
        &mut self,
        before: Time,
        c: &Candidate,
        stat: &Stat,
        attr: Attributes,
        entry: &Entry,
    ) {
        if let Some(index) = &c.index
            && older(stat, before)
        {
            if self.entries.len() >= MAX_VERIFIED && !self.entries.contains_key(&c.path) {
                self.entries.pop_first();
            }
            self.changed = true;
            self.verified_before = before;
            self.entries.insert(
                c.path.clone(),
                Verified {
                    stamp: Stamp::from(stat),
                    index: index.id.clone(),
                    attr,
                    entry: entry.clone(),
                },
            );
        }
    }
}

#[derive(Debug)]
struct Changed;
impl std::fmt::Display for Changed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("working file changed during capture")
    }
}
impl std::error::Error for Changed {}

// Replacing a leaf can also race openat or readlinkat. Never retry
// permission errors, storage failures or an expired deadline.
pub(super) fn changed(e: &anyhow::Error) -> bool {
    use rustix::io::Errno;
    e.is::<Changed>()
        || matches!(
            e.downcast_ref::<Errno>().copied(),
            Some(Errno::NOENT | Errno::LOOP | Errno::INVAL)
        )
}

enum Source {
    Memory(Cursor<Vec<u8>>),
    File(fs::File),
}

pub(super) struct Content {
    source: Source,
    size: u64,
    convert: bool,
}
impl Content {
    pub fn open(
        parent: &fs::File,
        name: &str,
        stat: &Stat,
        freeze: bool,
        op: &Operation<'_>,
    ) -> Result<Self> {
        let (source, size) = if disk_mode(stat) == Some(0o120000) {
            let link = readlinkat(parent, name, Vec::new())?.into_bytes();
            let len = link.len() as u64;
            (Source::Memory(Cursor::new(link)), len)
        } else {
            let file: fs::File = openat(parent, name, FLAGS, Mode::empty())?.into();
            ensure!(file.metadata()?.is_file(), Changed);
            if freeze {
                // Bound the read at the observed length, even for an
                // endless append. All conversion passes use this copy.
                let mut input = file.take(stat.st_size as u64);
                let mut data = Vec::new();
                let mut buf = [0; 64 * 1024];
                loop {
                    op.check()?;
                    let n = input.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&buf[..n]);
                }
                let len = data.len() as u64;
                (Source::Memory(Cursor::new(data)), len)
            } else {
                ensure!(
                    stat.st_size > (2 * MAX_FILE) as i64
                        || Stamp::from(&rustix::fs::fstat(&file)?) == Stamp::from(stat),
                    Changed
                );
                (Source::File(file), stat.st_size as u64)
            }
        };
        Ok(Self {
            source,
            size,
            convert: false,
        })
    }

    pub fn unchanged(&self, stat: &Stat) -> Result<()> {
        if let Source::File(file) = &self.source {
            ensure!(
                Stamp::from(&rustix::fs::fstat(file)?) == Stamp::from(stat),
                Changed
            );
        }
        Ok(())
    }

    // Undo what Git does on checkout, where that needs no other program.
    pub fn normalize(
        &mut self,
        op: &mut Operation<'_>,
        stat: &Stat,
        attr: Attributes,
    ) -> Result<()> {
        let mut bytes = Vec::new();
        if attr.lfs {
            let mut sha = gix_hash::hasher(Kind::Sha256);
            self.stream(op, |chunk| {
                sha.update(chunk);
                let room = MAX_POINTER.saturating_sub(bytes.len());
                bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
            })?;
            // Git LFS stores an empty file and a pointer as they are.
            if self.size != 0 && (self.size >= MAX_POINTER as u64 || !pointer(&bytes)) {
                let (id, size) = (finish(sha)?, self.size);
                bytes = format!(
                    "version https://git-lfs.github.com/spec/v1\noid sha256:{id}\nsize {size}\n"
                )
                .into_bytes();
            }
        } else if attr.ident {
            self.stream(op, |chunk| bytes.extend_from_slice(chunk))?;
            bytes = collapse_ident(&bytes);
        } else {
            return Ok(());
        }
        self.unchanged(stat)?;
        self.size = bytes.len() as u64;
        self.source = Source::Memory(Cursor::new(bytes));
        Ok(())
    }

    // Hash raw bytes first. A Git blob header includes the canonical length,
    // so only files needing CRLF conversion need a second verification pass.
    pub fn verify(
        &mut self,
        op: &mut Operation<'_>,
        kind: Kind,
        attr: Attributes,
        index: Option<&Entry>,
    ) -> Result<(String, u64)> {
        let mut crlf = 0;
        let mut binary = false;
        let mut cr = false;
        let mut hasher = hasher_for_size(kind, self.size);
        self.stream(op, |chunk| {
            hasher.update(chunk);
            if attr.text && !attr.raw {
                for &b in chunk {
                    if cr {
                        if b == b'\n' {
                            crlf += 1;
                        } else {
                            binary = true;
                        }
                    }
                    binary |= b == 0;
                    cr = b == b'\r';
                }
            }
        })?;
        let id = finish(hasher)?;
        if crlf == 0 || attr.auto && (binary || cr || index.is_some_and(|e| e.id == id)) {
            return Ok((id, self.size));
        }
        self.convert = true;
        let len = self.size - crlf;
        let mut canonical = hasher_for_size(kind, len);
        let mut actual = 0;
        self.stream(op, |chunk| {
            actual += chunk.len() as u64;
            canonical.update(chunk);
        })?;
        ensure!(actual == len, Changed);
        Ok((finish(canonical)?, len))
    }

    pub fn bytes(&mut self, op: &mut Operation<'_>, entry: &Entry, kind: Kind) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(entry.size as usize);
        self.stream(op, |chunk| bytes.extend_from_slice(chunk))?;
        ensure!(hash(&bytes, kind)? == entry.id, Changed);
        Ok(bytes)
    }

    fn stream(&mut self, op: &mut Operation<'_>, mut consume: impl FnMut(&[u8])) -> Result<()> {
        let input: &mut dyn Read = match &mut self.source {
            Source::Memory(bytes) => {
                bytes.rewind()?;
                bytes
            }
            Source::File(file) => {
                file.rewind()?;
                file
            }
        };
        let mut buf = [0u8; 64 * 1024];
        let mut carry = 0;
        let mut remaining = self.size;
        loop {
            ensure!(
                Instant::now() < op.deadline,
                "timed out while hashing working file"
            );
            let n = input.read(&mut buf[carry..])?;
            if n == 0 {
                break;
            }
            remaining = remaining.checked_sub(n as u64).ok_or(Changed)?;
            #[cfg(test)]
            {
                op.file_bytes += n;
                if let Some(mut hook) = op.on_read.take() {
                    hook(op);
                    op.on_read = Some(hook);
                }
            }
            if !self.convert {
                consume(&buf[..n]);
                continue;
            }
            let end = carry + n;
            carry = usize::from(buf[end - 1] == b'\r');
            let mut out = 0;
            for i in 0..end - carry {
                if buf[i] != b'\r' || buf[i + 1] != b'\n' {
                    buf[out] = buf[i];
                    out += 1;
                }
            }
            consume(&buf[..out]);
            buf[0] = b'\r';
        }
        if carry != 0 {
            consume(b"\r");
        }
        ensure!(remaining == 0, Changed);
        Ok(())
    }
}

// Git LFS looks for a pointer only in a file smaller than this.
const MAX_POINTER: usize = 1024;

fn pointer(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut lines = text
        .strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .filter(|l| !l.starts_with("ext-"));
    matches!(
        lines.next(),
        Some(
            "version https://git-lfs.github.com/spec/v1"
                | "version https://hawser.github.com/spec/v1"
                | "version http://git-media.io/v/2"
        )
    ) && lines
        .next()
        .and_then(|l| l.strip_prefix("oid sha256:"))
        .is_some_and(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        && lines
            .next()
            .and_then(|l| l.strip_prefix("size "))
            .is_some_and(|n| n.parse::<u64>().is_ok())
        && lines.next().is_none()
}

// `$Id: anything on one line$` becomes `$Id$`.
fn collapse_ident(mut rest: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rest.len());
    while let Some(at) = rest.windows(4).position(|w| w == b"$Id:") {
        let (before, tail) = rest.split_at(at + 3);
        out.extend_from_slice(before);
        rest = match tail.iter().position(|b| matches!(b, b'$' | b'\n')) {
            Some(end) if tail[end] == b'$' => {
                out.push(b'$');
                &tail[end + 1..]
            }
            _ => tail,
        };
    }
    out.extend_from_slice(rest);
    out
}

fn hasher_for_size(kind: Kind, size: u64) -> gix_hash::Hasher {
    let mut hash = gix_hash::hasher(kind);
    hash.update(&gix_object::encode::loose_header(
        gix_object::Kind::Blob,
        size,
    ));
    hash
}
fn finish(hash: gix_hash::Hasher) -> Result<String> {
    Ok(hash.try_finalize().map_err(|e| anyhow!("{e}"))?.to_string())
}
