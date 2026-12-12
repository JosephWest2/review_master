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
struct Stamp {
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
    stamp.modified < time && stamp.changed < time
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
    before: Time,
    entries: BTreeMap<String, Verified>,
    #[serde(skip)]
    changed: bool,
}
impl Cache {
    pub fn open(store: &dyn SnapshotStore, key: &str) -> Self {
        let Some((written, bytes)) = store.verification(key) else {
            return Self::default();
        };
        let mut cache: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        // The filesystem clock can tick more slowly than SystemTime.
        // Reject ambiguous entries even when a later capture saves the cache.
        let cutoff = cache.before.min(timestamp(written));
        cache
            .entries
            .retain(|_, v| v.stamp.modified < cutoff && v.stamp.changed < cutoff);
        cache
    }
    pub fn save(&self, store: &dyn SnapshotStore, key: &str) -> Result<()> {
        if self.changed {
            store.cache_verification(key, &serde_json::to_vec(self)?)?;
        }
        Ok(())
    }
    pub fn begin() -> Time {
        timestamp(SystemTime::now())
    }
    pub fn get(&self, c: &Candidate, stat: &Stat, attr: &Attributes) -> Option<Entry> {
        let v = self.entries.get(&c.path)?;
        (older(stat, self.before)
            && v.stamp == Stamp::from(stat)
            && v.index == c.index.as_ref()?.id
            && v.attr == *attr)
            .then(|| v.entry.clone())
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
            if self.entries.len() >= MAX_FILES && !self.entries.contains_key(&c.path) {
                self.entries.pop_first();
            }
            self.changed = true;
            self.before = before;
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

enum Source {
    Link(Cursor<Vec<u8>>),
    File(fs::File),
}

pub(super) struct Content {
    source: Source,
    size: u64,
    convert: bool,
}
impl Content {
    pub fn open(parent: &fs::File, name: &str, stat: &Stat) -> Result<Self> {
        let (source, size) = if disk_mode(stat) == Some(0o120000) {
            let link = readlinkat(parent, name, Vec::new())?.into_bytes();
            let len = link.len() as u64;
            (Source::Link(Cursor::new(link)), len)
        } else {
            let file: fs::File = openat(parent, name, FLAGS, Mode::empty())?.into();
            ensure!(
                file.metadata()?.is_file()
                    && Stamp::from(&rustix::fs::fstat(&file)?) == Stamp::from(stat),
                "working file changed during capture"
            );
            (Source::File(file), stat.st_size as u64)
        };
        Ok(Self {
            source,
            size,
            convert: false,
        })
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
        ensure!(actual == len, "working file changed during capture");
        Ok((finish(canonical)?, len))
    }

    pub fn bytes(&mut self, op: &mut Operation<'_>, entry: &Entry, kind: Kind) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(entry.size as usize);
        self.stream(op, |chunk| bytes.extend_from_slice(chunk))?;
        ensure!(
            hash(&bytes, kind)? == entry.id,
            "working file changed during capture"
        );
        Ok(bytes)
    }

    fn stream(&mut self, op: &mut Operation<'_>, mut consume: impl FnMut(&[u8])) -> Result<()> {
        let input: &mut dyn Read = match &mut self.source {
            Source::Link(link) => {
                link.rewind()?;
                link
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
            #[cfg(test)]
            {
                op.file_bytes += n;
            }
            remaining = remaining
                .checked_sub(n as u64)
                .context("working file grew during capture")?;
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
        ensure!(remaining == 0, "working file shrank during capture");
        Ok(())
    }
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
