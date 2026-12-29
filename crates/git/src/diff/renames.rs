//! Pairs deleted files with new ones in Git's order: exact copies, then files whose name is
//! there once on either side, then the best of the rest.
use super::*;
use std::{
    cmp::Reverse,
    hash::{DefaultHasher, Hasher},
};

type File<'a> = (&'a str, &'a Entry);
type Pair<'a> = (&'a str, &'a str);

/// Read of all files together, for about half a second.
const READ: u64 = 64 << 20;
/// Held at a time.
const BATCH: u64 = 8 << 20;

// The last answers, as positions in the lists of missing files. Each file that a person
// opens needs them again, and so does each look at a working tree.
type Known = (gix_hash::ObjectId, Arc<Vec<(u32, u32)>>, bool);
static KNOWN: Mutex<VecDeque<Known>> = Mutex::new(VecDeque::new());

/// The old and new path of each rename, and whether there may be more.
pub(super) fn find<'a>(
    op: &Operation<'_>,
    old: &'a Snapshot,
    new: &'a Snapshot,
) -> Result<(Vec<Pair<'a>>, bool)> {
    let (from, to) = (missing(old, new), missing(new, old));
    if from.is_empty() || to.is_empty() {
        return Ok((vec![], false));
    }
    let budgets = &op.reader.budgets;
    let mut key = gix_hash::hasher(gix_hash::Kind::Sha256);
    for n in [
        from.len(),
        budgets.similarity,
        budgets.rename_pairs,
        budgets.diff_bytes,
    ] {
        key.update(&n.to_le_bytes());
    }
    for (path, entry) in from.iter().chain(&to) {
        // A path has no NUL.
        key.update(format!("{path}\0{} {} {}\0", entry.id, entry.size, entry.mode).as_bytes());
    }
    let key = key.try_finalize()?;
    let known = {
        let mut known = KNOWN.lock().unwrap();
        let at = known.iter().position(|k| k.0 == key);
        at.and_then(|i| known.remove(i))
            .inspect(|k| known.push_back(k.clone()))
    };
    if let Some((_, pairs, more)) = known {
        let paths = |&(a, b): &(u32, u32)| (from[a as usize].0, to[b as usize].0);
        return Ok((pairs.iter().map(paths).collect(), more));
    }
    // The comparison goes on without the rest when a file cannot be read, as in a partial
    // clone, or when half of the time is gone. That is kept too, so that all requests agree.
    let mut part = op.reader.operation();
    part.deadline = Instant::now() + op.deadline.saturating_duration_since(Instant::now()) / 2;
    let mut found = vec![];
    let more = match search(&part, (old, new), from.clone(), to.clone(), &mut found) {
        Ok(more) => more,
        Err(e) if exhausted(&e) => return Err(e),
        Err(_) => true,
    };
    let at = |files: &[File<'_>], path| files.partition_point(|f| f.0 < path) as u32;
    let pairs = found.iter().map(|&(a, b)| (at(&from, a), at(&to, b)));
    let mut known = KNOWN.lock().unwrap();
    known.push_back((key, Arc::new(pairs.collect()), more));
    if known.len() > 16 {
        known.pop_front();
    }
    Ok((found, more))
}

/// Adds to what is found, and says whether there may be more.
fn search<'a>(
    op: &Operation<'_>,
    (old, new): (&'a Snapshot, &'a Snapshot),
    mut from: Vec<File<'a>>,
    mut to: Vec<File<'a>>,
    found: &mut Vec<Pair<'a>>,
) -> Result<bool> {
    let budgets = &op.reader.budgets;
    // Of equal copies, first those that keep their name, in the order of their paths.
    exact(&mut from, &mut to, found, name);
    exact(&mut from, &mut to, found, |_| "");
    for files in [&mut from, &mut to] {
        files.retain(|(_, e)| {
            e.mode != 0o160000
                && !e.unavailable()
                && (1..=budgets.diff_bytes as u64).contains(&e.size)
        });
    }
    let similar = |a: &Entry, b: &Entry| {
        a.size.min(b.size) * 100 >= a.size.max(b.size) * budgets.similarity as u64
    };
    let read = |shot, files: &[File<'a>]| {
        let mut read = op.reader.operation();
        read.deadline = op.deadline;
        read.load(shot, files.iter().map(|f| f.1))?;
        anyhow::Ok(read)
    };

    let mut room = READ;
    let mut limited = false;
    let names = once(&to);
    let mut same = vec![];
    for (name, a) in once(&from) {
        if let Some(&b) = names.get(name)
            && similar(a.1, b.1)
        {
            let size = a.1.size + b.1.size;
            limited |= size > room;
            if size <= room {
                room -= size;
                same.push((a, b));
            }
        }
    }
    let mut paired = BTreeSet::new();
    for batch in batches(&same, |(a, b)| a.1.size + b.1.size) {
        let (a, b): (Vec<_>, Vec<_>) = batch.iter().copied().unzip();
        let (a, b) = (read(old, &a)?, read(new, &b)?);
        for (from, to) in batch {
            op.check()?;
            let other: HashMap<_, _> = spans(&b, to.1).into_iter().collect();
            let common = (spans(&a, from.1).into_iter())
                .map(|(span, n)| n.min(*other.get(&span).unwrap_or(&0)))
                .sum();
            // More than for the rest, because nobody looks for a better one.
            if score(common, from.1, to.1) * 2 >= 100 + budgets.similarity {
                found.push((from.0, to.0));
                paired.extend([from.0, to.0]);
            }
        }
    }
    from.retain(|f| !paired.contains(f.0));
    to.retain(|f| !paired.contains(f.0));

    // By size, so that those which can be a pair are neighbours.
    from.sort_by_key(|f| f.1.size);
    to.sort_by_key(|f| f.1.size);
    let near = |file: &File<'_>, others: &[File<'_>]| {
        let end = |yes: bool| {
            others.partition_point(|o| {
                let smaller = o.1.size < file.1.size;
                if similar(o.1, file.1) { yes } else { smaller }
            })
        };
        end(false)..end(true)
    };
    from.retain(|f| !near(f, &to).is_empty());
    to.retain(|f| !near(f, &from).is_empty());
    let pairs: usize = to.iter().map(|f| near(f, &from).len()).sum();
    let bytes: u64 = from.iter().chain(&to).map(|f| f.1.size).sum();
    if pairs > budgets.rename_pairs || bytes > room {
        return Ok(true);
    }
    // Which file has a span, so that a new file meets only those with something in common.
    let mut index = vec![];
    let mut n = 0..;
    for batch in batches(&from, |f| f.1.size) {
        let read = read(old, batch)?;
        for ((_, entry), i) in batch.iter().zip(&mut n) {
            op.check()?;
            index.extend(spans(&read, entry).into_iter().map(|(s, n)| (s, i, n)));
        }
    }
    index.sort_unstable();
    let mut scores = vec![];
    for batch in batches(&to, |f| f.1.size) {
        let read = read(new, batch)?;
        for file in batch {
            op.check()?;
            let mut common = vec![0; from.len()];
            for (span, n) in spans(&read, file.1) {
                let start = index.partition_point(|x| x.0 < span);
                for &(_, i, m) in index[start..].iter().take_while(|x| x.0 == span) {
                    common[i] += n.min(m);
                }
            }
            for i in near(file, &from) {
                let score = score(common[i], from[i].1, file.1);
                if score >= budgets.similarity {
                    let renamed = name(from[i].0) != name(file.0);
                    scores.push((Reverse(score), renamed, from[i].0, file.0));
                }
            }
        }
    }
    scores.sort_unstable();
    for (.., a, b) in scores {
        if !paired.contains(a) && !paired.contains(b) {
            paired.extend([a, b]);
            found.push((a, b));
        }
    }
    Ok(limited)
}

fn missing<'a>(a: &'a Snapshot, b: &Snapshot) -> Vec<File<'a>> {
    (a.files.iter())
        .filter(|(path, _)| !b.files.contains_key(*path))
        .map(|(path, entry)| (path.as_str(), entry))
        .collect()
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn exact<'a>(
    from: &mut Vec<File<'a>>,
    to: &mut Vec<File<'a>>,
    found: &mut Vec<Pair<'a>>,
    key: impl Fn(&'a str) -> &'a str,
) {
    let mut copies = HashMap::<_, VecDeque<_>>::new();
    for (path, entry) in from.iter().filter(|f| !f.1.unavailable()) {
        copies
            .entry((&entry.id, key(path)))
            .or_default()
            .push_back(*path);
    }
    let mut paired = BTreeSet::new();
    to.retain(|(path, entry)| {
        let copy = copies.get_mut(&(&entry.id, key(path)));
        let Some(copy) = copy.and_then(VecDeque::pop_front) else {
            return true;
        };
        paired.insert(copy);
        found.push((copy, path));
        false
    });
    from.retain(|f| !paired.contains(f.0));
}

/// The files with a name that no other one has.
fn once<'a>(files: &[File<'a>]) -> BTreeMap<&'a str, File<'a>> {
    let mut names = BTreeMap::new();
    for file in files {
        (names.entry(name(file.0)))
            .and_modify(|f| *f = None)
            .or_insert(Some(*file));
    }
    names
        .into_iter()
        .filter_map(|(k, f)| Some((k, f?)))
        .collect()
}

/// Parts that are read and dropped one after another.
fn batches<T>(mut all: &[T], size: impl Fn(&T) -> u64) -> impl Iterator<Item = &[T]> {
    std::iter::from_fn(move || {
        let mut total = 0;
        let fits = all.iter().take_while(|x| {
            total += size(x);
            total <= BATCH
        });
        let n = fits.count().max(1).min(all.len());
        let (batch, rest) = all.split_at(n);
        all = rest;
        (n > 0).then_some(batch)
    })
}

/// How many bytes a file has in each different span, as Git counts them: up to LF, or 64
/// bytes.
fn spans(op: &Operation<'_>, entry: &Entry) -> Vec<(u64, u64)> {
    let mut spans = vec![];
    for line in op.blobs[&entry.id].split_inclusive(|b| *b == b'\n') {
        for span in line.chunks(64) {
            let mut hash = DefaultHasher::new();
            hash.write(span);
            spans.push((hash.finish(), span.len() as u64));
        }
    }
    spans.sort_unstable();
    spans.dedup_by(|b, a| {
        let same = a.0 == b.0;
        a.1 += if same { b.1 } else { 0 };
        same
    });
    spans
}

fn score(common: u64, a: &Entry, b: &Entry) -> usize {
    (common * 100 / a.size.max(b.size)) as usize
}
