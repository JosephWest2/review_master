//! The files of a snapshot, by path. They are kept in parts of about a thousand, cut at
//! places that depend only on the paths. An edit makes one new part, and all versions
//! share the others: in memory, on disk and when they are compared.
use super::*;
use std::{
    collections::{HashMap, HashSet},
    iter,
    ops::Index,
    slice,
    sync::{Mutex, OnceLock, Weak},
};

type File = (String, Entry);

#[derive(Debug)]
struct Part {
    files: Vec<File>,
    /// Its name in the store, once it is there.
    id: OnceLock<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Files {
    parts: Vec<Arc<Part>>,
    len: usize,
}

type Flat<'a> = iter::FlatMap<
    slice::Iter<'a, Arc<Part>>,
    slice::Iter<'a, File>,
    fn(&'a Arc<Part>) -> slice::Iter<'a, File>,
>;
#[derive(Clone)]
pub struct Iter<'a>(Flat<'a>);

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a String, &'a Entry);
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(path, entry)| (path, entry))
    }
}
impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(path, entry)| (path, entry))
    }
}

/// Finds paths that are asked for in their order.
pub(crate) struct Walk<'a>(iter::Peekable<Iter<'a>>);

impl<'a> Walk<'a> {
    pub fn get(&mut self, path: &str) -> Option<&'a Entry> {
        while self.0.next_if(|(p, _)| p.as_str() < path).is_some() {}
        self.0.next_if(|(p, _)| *p == path).map(|(_, entry)| entry)
    }
}

/// What is directly in a folder.
pub struct Child<'a> {
    /// From the root, without a slash at the end.
    pub path: &'a str,
    /// None is a folder.
    pub file: Option<&'a Entry>,
}

/// Whether a part ends before this path.
fn cut(path: &str) -> bool {
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    // The last characters, often a number, have not reached all bits yet.
    let mixed = (hash ^ (hash >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    (mixed >> 32).is_multiple_of(1024)
}
const LARGEST: usize = 8192;

/// The parts that a snapshot holds, by their names in the store.
static PARTS: Mutex<Option<HashMap<String, Weak<Part>>>> = Mutex::new(None);

impl Files {
    /// Takes the parts that are the same from another version.
    pub(crate) fn new(files: BTreeMap<String, Entry>, like: &[&Self]) -> Self {
        let len = files.len();
        let (mut parts, mut part) = (vec![], vec![]);
        let mut end = |files: Vec<File>| {
            if files.is_empty() {
                return;
            }
            let same = |like: &&Self| like.part(&files[0].0).filter(|p| p.files == files).cloned();
            let known = like.iter().find_map(same);
            parts.push(known.unwrap_or_else(|| {
                let id = OnceLock::new();
                Arc::new(Part { files, id })
            }));
        };
        for (path, entry) in files {
            if cut(&path) || part.len() == LARGEST {
                end(std::mem::take(&mut part));
            }
            part.push((path, entry));
        }
        end(part);
        Self { parts, len }
    }
    fn part(&self, path: &str) -> Option<&Arc<Part>> {
        let after = self
            .parts
            .partition_point(|p| p.files[0].0.as_str() <= path);
        self.parts.get(after.checked_sub(1)?)
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get_key_value(&self, path: &str) -> Option<(&String, &Entry)> {
        let files = &self.part(path)?.files;
        let at = files.binary_search_by(|f| f.0.as_str().cmp(path)).ok()?;
        Some((&files[at].0, &files[at].1))
    }
    pub fn get(&self, path: &str) -> Option<&Entry> {
        self.get_key_value(path).map(|(_, entry)| entry)
    }
    pub fn contains_key(&self, path: &str) -> bool {
        self.get(path).is_some()
    }
    pub fn iter(&self) -> Iter<'_> {
        fn files(part: &Arc<Part>) -> slice::Iter<'_, File> {
            part.files.iter()
        }
        Iter(self.parts.iter().flat_map(files))
    }
    pub(crate) fn walk(&self) -> Walk<'_> {
        Walk(self.iter().peekable())
    }
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &String> {
        self.iter().map(|(path, _)| path)
    }
    pub fn values(&self) -> impl Iterator<Item = &Entry> {
        self.iter().map(|(_, entry)| entry)
    }
    /// This path and those after it.
    pub fn from(&self, path: &str) -> impl Iterator<Item = (&String, &Entry)> {
        let after = self
            .parts
            .partition_point(|p| p.files[0].0.as_str() <= path);
        let first = after.saturating_sub(1);
        self.parts[first..]
            .iter()
            .enumerate()
            .flat_map(move |(i, part)| {
                let skip = match i {
                    0 => part.files.partition_point(|f| f.0.as_str() < path),
                    _ => 0,
                };
                part.files[skip..].iter().map(|(path, entry)| (path, entry))
            })
    }
    /// How many paths there are from this one on, before the other.
    pub fn count(&self, from: &str, to: &str) -> usize {
        let before = |path: &str| {
            let after = self.parts.partition_point(|p| p.files[0].0.as_str() < path);
            let Some((last, all)) = self.parts[..after].split_last() else {
                return 0;
            };
            all.iter().map(|p| p.files.len()).sum::<usize>()
                + last.files.partition_point(|f| f.0.as_str() < path)
        };
        before(to).saturating_sub(before(from))
    }
    /// It goes from one to the next without reading the folders in between.
    pub fn children<'a>(&'a self, folder: &str) -> impl Iterator<Item = Child<'a>> {
        let inside = match folder {
            "" => String::new(),
            folder => format!("{folder}/"),
        };
        let mut next = inside.clone();
        iter::from_fn(move || {
            let (path, entry) = self.from(&next).next()?;
            let rest = path.strip_prefix(&inside)?;
            Some(if let Some(end) = rest.find('/') {
                let path = &path[..inside.len() + end];
                // The character after a slash.
                next = format!("{path}0");
                Child { path, file: None }
            } else {
                next = format!("{path}\0");
                Child {
                    path,
                    file: Some(entry),
                }
            })
        })
    }
    /// The paths whose entry is not the same in both, or is on one side only, and those
    /// whose content is not known.
    pub fn differences<'a>(
        &'a self,
        other: &'a Self,
    ) -> Vec<(&'a str, Option<&'a Entry>, Option<&'a Entry>)> {
        let ids = |files: &Self| files.parts.iter().map(Arc::as_ptr).collect::<HashSet<_>>();
        let (mine, theirs) = (ids(self), ids(other));
        let rest = |files: &'a Self, others: HashSet<*const Part>| {
            let parts = files.parts.iter();
            let unknown = |p: &Part| p.files.iter().any(|(_, e)| e.unavailable());
            parts
                .filter(move |p| !others.contains(&Arc::as_ptr(p)) || unknown(p))
                .flat_map(|p| &p.files)
                .peekable()
        };
        let (mut a, mut b) = (rest(self, theirs), rest(other, mine));
        let mut found = vec![];
        loop {
            let order = match (a.peek(), b.peek()) {
                (Some(a), Some(b)) => a.0.cmp(&b.0),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => return found,
            };
            let one = if order.is_le() { a.next() } else { None };
            let two = if order.is_ge() { b.next() } else { None };
            let entry = |file: Option<&'a File>| file.map(|f| &f.1);
            let (x, y) = (entry(one), entry(two));
            if x != y || x.is_some_and(Entry::unavailable) {
                let path = one.or(two).map_or("", |f| &f.0);
                found.push((path, x, y));
            }
        }
    }

    /// Writes the parts that the store does not have, and names all of them.
    pub(crate) fn save(&self, store: &dyn SnapshotStore) -> Result<Vec<String>> {
        let mut ids = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            if let Some(id) = part.id.get().filter(|id| store.has(id)) {
                ids.push(id.clone());
                continue;
            }
            let bytes = serde_json::to_vec(&part.files)?;
            let id = hash(&bytes, gix_hash::Kind::Sha256)?;
            store.put(&id, &bytes)?;
            let mut known = PARTS.lock().unwrap();
            let known = known.get_or_insert_default();
            known.retain(|_, part| part.strong_count() > 0);
            known.insert(part.id.get_or_init(|| id).clone(), Arc::downgrade(part));
            ids.push(part.id.get().cloned().unwrap_or_default());
        }
        Ok(ids)
    }
    /// Reads the parts that no other snapshot in memory has.
    pub(crate) fn read(
        ids: &[String],
        get: impl Fn(&str) -> Result<Vec<u8>> + Sync,
    ) -> Result<Self> {
        let known = |id: &String| PARTS.lock().unwrap().as_ref()?.get(id)?.upgrade();
        let one = |id: &String| -> Result<Arc<Part>> {
            if let Some(part) = known(id) {
                return Ok(part);
            }
            let files: Vec<File> = serde_json::from_slice(&get(id)?)?;
            ensure!(!files.is_empty(), "empty part of a snapshot");
            let part = Arc::new(Part {
                files,
                id: id.clone().into(),
            });
            let mut known = PARTS.lock().unwrap();
            known
                .get_or_insert_default()
                .insert(id.clone(), Arc::downgrade(&part));
            Ok(part)
        };
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        let size = ids.len().div_ceil(workers).max(16);
        let read = |ids: &[String]| ids.iter().map(one).collect::<Result<Vec<_>>>();
        let read = &read;
        let parts = std::thread::scope(|scope| {
            let mut runs: Vec<_> = ids.chunks(size).collect();
            // This thread reads the last ones, often all of them.
            let last = runs.pop().unwrap_or_default();
            let others: Vec<_> = runs
                .into_iter()
                .map(|ids| scope.spawn(move || read(ids)))
                .collect();
            let last = read(last);
            let mut parts = vec![];
            for run in others {
                parts.extend(run.join().map_err(|_| anyhow::anyhow!("cannot read"))??);
            }
            parts.extend(last?);
            anyhow::Ok(parts)
        })?;
        let ordered = parts
            .windows(2)
            .all(|p| p[0].files.last().map(|f| &f.0) < p[1].files.first().map(|f| &f.0));
        ensure!(ordered, "parts of a snapshot out of order");
        let len = parts.iter().map(|p| p.files.len()).sum();
        Ok(Self { parts, len })
    }
}

impl PartialEq for Files {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self.parts.len() == other.parts.len()
            && (self.parts.iter().zip(&other.parts))
                .all(|(a, b)| Arc::ptr_eq(a, b) || a.files == b.files)
    }
}

impl<'a> IntoIterator for &'a Files {
    type Item = (&'a String, &'a Entry);
    type IntoIter = Iter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl Index<&str> for Files {
    type Output = Entry;
    fn index(&self, path: &str) -> &Entry {
        self.get(path).expect("a file of this snapshot")
    }
}

/// Snapshots from before there were parts hold all files.
pub(crate) fn whole<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Files, D::Error> {
    BTreeMap::deserialize(d).map(|files| Files::new(files, &[]))
}
