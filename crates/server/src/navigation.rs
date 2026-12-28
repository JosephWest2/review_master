//! Batch loader for a review side or a standalone snapshot. Never materialize a checkout.
mod links;
pub(crate) use links::{link_texts, through_links};
use rvw_git::{Budgets, Reader, Snapshot};
use rvw_intelligence::{
    Grammar, Limit,
    navigation::{GoManifest, Index, Symbols, UnreadFile, jvm_packages},
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{
        Arc, RwLock, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

// A shared header chooses its grammar from the blob. The same bytes
// under .c or .cpp must still use the language fixed by that suffix.
type Cache = HashMap<(String, Option<Grammar>), Weak<Symbols>>;

pub struct Blobs {
    parsed: Cache,
    // How long one file may take to parse. None means no limit.
    parse_time: Option<Duration>,
    // The blobs that ran out of that time and did not fit since.
    slow: HashMap<String, Slow>,
    // These were in an index once and have no limit any more. Otherwise a busy
    // machine could take their names away again, or make a file come and go
    // without end. This outlives the index, so no id is an allocation of its
    // own: one small block among those of an index keeps its page in memory.
    fitted: HashSet<blake3::Hash>,
    // The blobs that no parse reads, with the reason.
    refused: HashMap<(String, Option<Grammar>), &'static str>,
    /// Estimated retained bytes per side, including the reverse index.
    max_cost: usize,
    /// The estimated bytes of all parsed files that are held, each once.
    pub shared: Arc<AtomicUsize>,
    /// Where `build` counts what its index takes apart from those.
    pub own: Arc<AtomicUsize>,
}

impl Default for Blobs {
    fn default() -> Self {
        Self {
            parsed: Cache::default(),
            parse_time: Some(Duration::from_millis(500)),
            slow: HashMap::new(),
            fitted: HashSet::new(),
            refused: HashMap::new(),
            max_cost: 2560 << 20,
            shared: Arc::default(),
            own: Arc::default(),
        }
    }
}

/// A blob that ran out of time.
#[derive(Clone)]
struct Slow {
    times: usize,
    due: Instant,
}

/// Files from this size on can need longer than the limit on a busy machine.
const LARGE: usize = 32 << 10;

/// How long to wait before a blob is read again, by how often it ran out of
/// time. Busy spells of any length end, so there is always another try. A blob
/// that always needs longer costs less and less.
const AGAIN: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
    Duration::from_secs(240),
];

/// A source file by its path and blob.
pub type Source = (String, String);

/// How many files may run out of time in one `retry`. The next one goes on, so
/// that the files read so far do not wait for all of them.
const SLOW_FILES: usize = 8;
const TIME_LIMIT: &str = "parse time limit";
const SIZE_LIMIT: &str = "index size limit";

/// The part of the size limit that code beyond it leaves to the stylesheets,
/// if they need it: 16 MiB of 2.5 GiB.
const STYLE_SHARE: usize = 160;

/// The most bytes of files too large to index read for the names they spell.
const SCAN_BYTES: usize = 64 << 20;

/// Let glibc give the memory of a dropped index back. A `free` next to the top
/// of an arena shrinks it, but `malloc_trim` does so for the main arena only.
/// Small blocks that wait in fastbins are first merged by `malloc_trim`, and
/// the tens of MiB they set free then stay at the top of the parse workers'
/// arenas. Without fastbins the last `free` of an index merges them. The fixed
/// threshold keeps up to 1 MiB in each arena between batches; glibc would raise
/// it after large index allocations.
///
/// # Safety
/// Call once at daemon startup, before starting any other threads.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub unsafe fn limit_idle_memory() {
    // SAFETY: the caller guarantees single-threaded initialization.
    unsafe {
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20);
        libc::mallopt(libc::M_MXFAST, 0);
    }
}

#[derive(Debug, Default)]
pub struct Stats {
    pub skipped: usize,
    /// Each skipped source file and the limit that skipped it.
    pub skipped_paths: Vec<(String, &'static str)>,
    /// The files skipped by the parse time limit. Which ones depends on the
    /// machine, unlike everything else in an index of one snapshot.
    pub again: Vec<Source>,
    pub limited: bool,
    pub estimated_bytes: usize,
}
type Parsed = Option<Arc<Symbols>>;
fn deadline(parse_time: Option<Duration>) -> Instant {
    // A day stands for no limit and stays far from Instant's range.
    Instant::now() + parse_time.unwrap_or(Duration::from_secs(86_400))
}

/// A path or a readable first line can identify source even when the
/// reader omitted the blob or the rest of it isn't usable text.
fn navigable(path: &str, bytes: Option<&[u8]>) -> Option<Grammar> {
    let first_line = bytes
        .and_then(|b| b.split(|&c| c == b'\n').next())
        .and_then(|line| std::str::from_utf8(line).ok())
        .unwrap_or("");
    Grammar::indexed(path, first_line)
}

fn parse(
    path: &str,
    bytes: Option<&[u8]>,
    cached: &Cache,
    id: &str,
    parse_time: Option<Duration>,
) -> Result<Parsed, &'static str> {
    let Some(grammar) = navigable(path, bytes) else {
        return Ok(None);
    };
    let bytes = bytes.filter(|b| !b.contains(&0)).ok_or("not text")?;
    // Bytes that are not UTF-8 are read as replacement characters, as the
    // viewer shows them.
    let src = String::from_utf8_lossy(bytes);

    let language = cache_language(path, grammar);
    if let Some(symbols) = cached.get(&(id.into(), language)).and_then(Weak::upgrade) {
        return Ok(Some(symbols));
    }
    let deadline = deadline(parse_time);
    match language {
        Some(grammar) => grammar.symbols(&src, deadline),
        None => Grammar::header_symbols(&src, deadline),
    }
    .map(|mut symbols| {
        symbols.replaced = matches!(src, Cow::Owned(_));
        Some(Arc::new(symbols))
    })
    .map_err(|limit| match limit {
        Limit::Size => "file or line too long",
        Limit::Timeout => TIME_LIMIT,
        Limit::Captures => "capture limit",
    })
}

/// The language the path fixes. None for a `.h` file, which is C or C++ by
/// its content.
pub(crate) fn cache_language(path: &str, grammar: Grammar) -> Option<Grammar> {
    (!path.ends_with(".h")).then_some(grammar)
}

/// A Kotlin, Groovy or Scala source, which can declare a class that Java
/// code imports.
fn jvm_source(path: &str) -> bool {
    let extension = path.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(extension, "kt" | "kts" | "groovy" | "gvy" | "scala" | "sc")
}

fn go_manifest(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    match parts.next() {
        Some("go.mod" | "go.work") => true,
        Some("modules.txt") => parts.next() == Some("vendor"),
        _ => false,
    }
}

fn cargo_manifest(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

impl Blobs {
    /// Parses with no time limit, so that the result does not depend on how
    /// busy the machine is. For tests and developer tools, not for readers.
    pub fn without_time_limit() -> Self {
        Self {
            parse_time: None,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn set_limits(&mut self, time: Option<Duration>, cost: usize) {
        self.parse_time = time;
        self.max_cost = cost;
    }

    /// How large all indexes may be together before those that nobody looks at
    /// go. It fits two releases of Kubernetes and a review of Elasticsearch.
    pub fn max_total(&self) -> usize {
        self.max_cost.saturating_mul(2)
    }

    /// Notes that a blob ran out of time, or could not be used otherwise.
    pub fn put_off(&mut self, id: &str, now: Instant) {
        let times = self.slow.get(id).map_or(0, |slow| slow.times);
        let due = now + AGAIN[times.min(AGAIN.len() - 1)];
        let times = times + 1;
        self.slow.insert(id.into(), Slow { times, due });
    }

    /// When a blob that was left out may be read again. None is at once.
    pub fn due(&self, id: &str) -> Option<Instant> {
        self.slow.get(id).map(|slow| slow.due)
    }

    /// Drops the notes of blobs that no open comparison tried for long.
    pub fn forget(&mut self, now: Instant) {
        self.slow
            .retain(|_, slow| slow.due + AGAIN[AGAIN.len() - 1] > now);
    }

    /// Drops the note of a blob, because an index in use has it.
    pub fn done(&mut self, id: &str) {
        if self.slow.remove(id).is_some() {
            self.fits_always(id);
        }
    }

    fn fits_always(&mut self, id: &str) {
        // A tree that changes for days adds a few bytes for each version.
        if self.fitted.len() >= 10_000 {
            self.fitted.clear();
        }
        self.fitted.insert(blake3::hash(id.as_bytes()));
    }

    /// Drops all that an index is built from. Which files fitted stays known,
    /// because their pages can still be open.
    pub fn clear(&mut self) {
        self.parsed = Cache::default();
        self.slow.clear();
        self.refused.clear();
    }

    /// Reads those of `files` once more that are due, one at a time, and gives
    /// the ones that fit. They are in the cache for the next `build` while the
    /// caller holds them. Their notes stay, so that the waits go on growing if
    /// that index cannot be used.
    pub fn retry(
        &mut self,
        reader: &Reader,
        snapshot: &Snapshot,
        files: &[Source],
        clock: impl Fn() -> Instant,
        cancel: impl Fn() -> bool,
    ) -> Vec<(Source, Arc<Symbols>)> {
        let mut read = vec![];
        let mut late = 0;
        for (path, id) in files {
            if late == SLOW_FILES || cancel() {
                break;
            }
            if self.due(id).is_some_and(|due| due > clock()) {
                continue;
            }
            let time = self
                .parse_time
                .filter(|_| !self.fitted.contains(&blake3::hash(id.as_bytes())));
            let bytes = reader.contents(snapshot, &[path]).ok();
            let bytes = bytes.and_then(|mut bytes| bytes.pop().flatten());
            if let Ok(Some(symbols)) = parse(path, bytes.as_deref(), &self.parsed, id, time) {
                self.fits(path, id, &symbols);
                read.push(((path.clone(), id.clone()), symbols));
            } else {
                self.put_off(id, clock());
                late += 1;
            }
        }
        read
    }

    fn fits(&mut self, path: &str, id: &str, symbols: &Arc<Symbols>) {
        symbols.count_in(&self.shared);
        self.parsed.insert(
            (id.into(), cache_language(path, symbols.grammar())),
            Arc::downgrade(symbols),
        );
    }

    /// What an index holds of this very blob, if it needs nothing else of it.
    fn known(&self, path: &str, id: &str) -> Option<Arc<Symbols>> {
        let key = (id.into(), cache_language(path, navigable(path, None)?));
        let symbols = self.parsed.get(&key).and_then(Weak::upgrade);
        symbols.filter(|s| !s.replaced)
    }

    /// Only one builder owns this weak cache. Publish one batch at a time,
    /// outside all Git and parsing work. Readers may inspect partial results.
    pub fn build(
        &mut self,
        reader: &Reader,
        snapshot: &Snapshot,
        changed: &HashSet<&str>,
        index: &RwLock<Index>,
        cancel: impl Fn() -> bool + Sync,
    ) -> anyhow::Result<Stats> {
        self.build_with(&HashSet::new(), reader, snapshot, changed, index, cancel)
    }

    /// Like `build`, after `retry`. It leaves the files in `late` out without
    /// trying them again, and all notes as they are, because the caller may
    /// still turn the index down.
    pub(crate) fn rebuild(
        &mut self,
        late: &HashSet<&str>,
        reader: &Reader,
        snapshot: &Snapshot,
        changed: &HashSet<&str>,
        index: &RwLock<Index>,
        cancel: impl Fn() -> bool + Sync,
    ) -> anyhow::Result<Stats> {
        let slow = self.slow.clone();
        let stats = self.build_with(late, reader, snapshot, changed, index, cancel);
        self.slow = slow;
        stats
    }

    fn build_with(
        &mut self,
        late: &HashSet<&str>,
        reader: &Reader,
        snapshot: &Snapshot,
        changed: &HashSet<&str>,
        index: &RwLock<Index>,
        cancel: impl Fn() -> bool + Sync,
    ) -> anyhow::Result<Stats> {
        self.parsed.retain(|_, s| s.strong_count() > 0);
        {
            let mut index = index.write().unwrap();
            index.incomplete = true;
            for (path, entry) in snapshot.files() {
                if !matches!(entry.mode, 0o100644 | 0o100755)
                    || !Grammar::detect(path, "").is_some_and(Grammar::navigable)
                    || path.ends_with(".node")
                {
                    index.add_require_blocker(path);
                }
            }
        }
        if snapshot
            .files()
            .get("go.mod")
            .is_some_and(|e| e.size <= 1 << 20)
            && let Some(bytes) = reader.contents(snapshot, &["go.mod"])?.pop().flatten()
            && let Ok(text) = std::str::from_utf8(&bytes)
            && let Some(module) = text.lines().find_map(|line| {
                line.trim()
                    .strip_prefix("module ")?
                    .split_whitespace()
                    .next()
            })
        {
            index
                .write()
                .unwrap()
                .set_go_module(module.trim_matches('"'));
        }
        let mut stats = Stats::default();
        let (counted, mut own) = (self.own.clone(), 0);
        let mut insert = |path: &str, symbols: Arc<Symbols>| {
            own += symbols.len() * 24 + path.len() * 2;
            counted.fetch_max(own, Ordering::Relaxed);
            let mut index = index.write().unwrap();
            index.insert(path.into(), symbols, changed.contains(path));
        };
        // Stylesheets come last and take only the room that is left. They
        // must not cost another language its answers. The last files of code
        // are held back until it is known whether all of it fits. If not, the
        // stylesheets take the place of as many of them as they need.
        let style = |path: &str| navigable(path, None) == Some(Grammar::Css);
        let mut styles = 0;
        let mut held: Vec<(&str, Arc<Symbols>, usize)> = vec![];
        let mut full = false;
        let kept = self.max_cost / STYLE_SHARE;
        let files = || snapshot.files().iter();
        let mut entries = files()
            .filter(|(path, _)| !style(path))
            .chain(files().filter(|(path, _)| style(path)))
            .peekable();
        let mut large = vec![];
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        while entries.peek().is_some() {
            if cancel() {
                stats.limited = true;
                return Ok(stats);
            }
            while full && entries.next_if(|(path, _)| !style(path)).is_some() {}
            let mut bytes = 0;
            let mut batch = vec![];
            let limit = reader.budgets().bytes.min(4 << 20);
            while let Some(&(path, e)) = entries.peek() {
                let regular = matches!(e.mode, 0o100644 | 0o100755);
                if !regular || e.unavailable() || e.size > 1 << 20 {
                    // Without the manifest there is no reliable mapping
                    // from import names to the packages on this side.
                    if regular && cargo_manifest(path) {
                        let file = UnreadFile::skipped(path, Grammar::Rust, None, &cancel);
                        index.write().unwrap().add_unread(file);
                    }
                    // It declares no names, so it marks only the imports that
                    // depend on it. The go command follows a link here.
                    if go_manifest(path) {
                        let file = UnreadFile::skipped(path, Grammar::Go, Some(b""), &cancel);
                        index.write().unwrap().add_unread(file);
                    }
                    let reason = if e.unavailable() {
                        "unavailable"
                    } else {
                        "over 1 MiB"
                    };
                    if regular && jvm_source(path) {
                        large.push((path.as_str(), None, reason));
                    }
                    if cargo_manifest(path) {
                        // An unread manifest still marks its package.
                        index.write().unwrap().add_rust_package(path, None);
                    }
                    // Count source files skipped before parsing too. A missing
                    // overload can make the remaining candidate look unique.
                    if regular && let Some(grammar) = navigable(path, None) {
                        large.push((path.as_str(), Some(grammar), reason));
                        stats.skipped += 1;
                        stats.skipped_paths.push((path.clone(), reason));
                    }
                    entries.next();
                    continue;
                }
                if !batch.is_empty()
                    && (batch.len() >= 1024 || bytes + e.size as usize + 100 > limit)
                {
                    break;
                }
                entries.next();
                bytes += e.size as usize + 100;
                batch.push((path.as_str(), e.id.as_str()));
            }
            if batch.is_empty() {
                break;
            }
            // A tree that changes again and again has a few new files each time.
            let known = batch.iter().map(|(path, id)| self.known(path, id));
            let known = known.collect::<Vec<_>>();
            let new = batch
                .iter()
                .zip(&known)
                .filter(|(_, known)| known.is_none());
            let paths = new.map(|((path, _), _)| *path).collect::<Vec<_>>();
            let mut read = reader.contents(snapshot, &paths)?.into_iter();
            let data = known.iter().map(|known| match known {
                Some(_) => None,
                None => read.next().flatten(),
            });
            let data = data.collect::<Vec<_>>();
            for ((path, _), bytes) in batch.iter().zip(&data) {
                if cargo_manifest(path) {
                    index
                        .write()
                        .unwrap()
                        .add_rust_package(path, bytes.as_deref());
                }
                if go_manifest(path) {
                    if let Some(text) = bytes {
                        let manifest = GoManifest::parse(path, &String::from_utf8_lossy(text));
                        index.write().unwrap().add_go_manifest(manifest);
                    } else {
                        let file = UnreadFile::skipped(path, Grammar::Go, Some(b""), &cancel);
                        index.write().unwrap().add_unread(file);
                    }
                }
                if jvm_source(path) {
                    let text = bytes.as_deref().map(String::from_utf8_lossy);
                    let packages = text.and_then(|text| jvm_packages(path, &text));
                    index.write().unwrap().add_jvm_packages(packages);
                }
            }
            let cache = &self.parsed;
            let (fitted, parse_time, refused) = (&self.fitted, self.parse_time, &self.refused);
            let process = |i: usize| {
                let (path, id) = batch[i];
                if cancel() {
                    return Ok(None);
                }
                if known[i].is_some() {
                    return Ok(known[i].clone());
                }
                if late.contains(path) {
                    return Err(TIME_LIMIT);
                }
                if let Some(grammar) = navigable(path, data[i].as_deref())
                    && let Some(reason) = refused.get(&(id.into(), cache_language(path, grammar)))
                {
                    return Err(*reason);
                }
                let time = parse_time.filter(|_| !fitted.contains(&blake3::hash(id.as_bytes())));
                parse(path, data[i].as_deref(), cache, id, time)
            };
            let next = std::sync::atomic::AtomicUsize::new(0);
            let work = || {
                let mut results = vec![];
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= batch.len() {
                        return results;
                    }
                    results.push((i, process(i)));
                }
            };
            let mut parsed = std::thread::scope(|s| {
                let handles = (1..workers.min(paths.len()))
                    .filter_map(|_| std::thread::Builder::new().spawn_scoped(s, work).ok())
                    .collect::<Vec<_>>();
                let mut results = work();
                for h in handles {
                    results.extend(h.join().unwrap())
                }
                results
            });
            parsed.sort_unstable_by_key(|x| x.0);
            for (i, result) in parsed {
                let (path, id) = batch[i];
                if full && !style(path) {
                    continue;
                }
                let cost = result.as_ref().ok().and_then(Option::as_ref);
                let cost = cost.map_or(0, |s| s.estimated_bytes() + s.len() * 24 + path.len() * 2);
                let mut over = stats.estimated_bytes + styles + cost > self.max_cost;
                while over && full && styles + cost <= kept {
                    let Some((.., freed)) = held.pop() else { break };
                    stats.estimated_bytes -= freed;
                    over = stats.estimated_bytes + styles + cost > self.max_cost;
                }
                let symbols = match result {
                    Ok(Some(_)) if over && style(path) => Err(SIZE_LIMIT),
                    Ok(Some(_)) if over => {
                        full = true;
                        continue;
                    }
                    result => result,
                };
                let symbols = match symbols {
                    Ok(Some(s)) => s,
                    Ok(None) => continue,
                    Err(reason) => {
                        let bytes = data[i].as_deref();
                        if let Some(grammar) = navigable(path, bytes) {
                            let file = UnreadFile::skipped(path, grammar, bytes, &cancel);
                            index.write().unwrap().leave_out(file, reason);
                            if bytes.is_some() && ![TIME_LIMIT, SIZE_LIMIT].contains(&reason) {
                                if self.refused.len() >= 10_000 {
                                    self.refused.clear();
                                }
                                let key = (id.into(), cache_language(path, grammar));
                                self.refused.insert(key, reason);
                            }
                        }
                        if reason == TIME_LIMIT {
                            stats.again.push((path.to_owned(), id.to_owned()));
                        }
                        stats.skipped += 1;
                        stats.skipped_paths.push((path.to_owned(), reason));
                        continue;
                    }
                };
                if let Some(bytes) = data[i].as_deref()
                    && symbols.replaced
                {
                    let file = UnreadFile::replaced(path, &symbols, bytes, &cancel);
                    index.write().unwrap().add_unread(file);
                }
                self.fits(path, id, &symbols);
                self.done(id);
                if data[i].as_ref().is_some_and(|bytes| bytes.len() >= LARGE) {
                    self.fits_always(id);
                }
                if style(path) {
                    styles += cost;
                } else {
                    stats.estimated_bytes += cost;
                    if stats.estimated_bytes > self.max_cost - kept {
                        held.push((path, symbols, cost));
                        continue;
                    }
                }
                insert(path, symbols);
            }
        }
        for (path, symbols, _) in held {
            insert(path, symbols);
        }
        if full {
            stats.limited = true;
            // The partial index still answers, so resolve its imports once.
            let mut index = index.write().unwrap();
            index.finish_go_modules();
            let sources = snapshot.files().iter().filter(|(path, e)| {
                matches!(e.mode, 0o100644 | 0o100755) && navigable(path, None).is_some()
            });
            index.stop(sources.map(|(path, _)| path.as_str()), SIZE_LIMIT);
            stats.estimated_bytes += styles;
            return Ok(stats);
        }
        // Names in files too large to index, up to a total. Past it a file
        // stands for any name in its language.
        let mut budget = SCAN_BYTES;
        let scan = reader.clone().with_budgets(Budgets {
            diff_bytes: SCAN_BYTES,
            ..reader.budgets().clone()
        });
        for (path, grammar, reason) in large {
            let entry = &snapshot.files()[path];
            let size = entry.size as usize;
            let bytes = (!entry.unavailable() && size <= budget && !cancel())
                .then(|| scan.contents(snapshot, &[path]).ok()?.pop().flatten())
                .flatten();
            budget -= bytes.as_ref().map_or(0, |b| b.len());
            if let Some(grammar) = grammar {
                let file = UnreadFile::skipped(path, grammar, bytes.as_deref(), &cancel);
                index.write().unwrap().leave_out(file, reason);
            } else {
                // Only the packages of a Kotlin, Groovy or Scala file count.
                let text = bytes.as_deref().map(String::from_utf8_lossy);
                let packages = text.and_then(|text| jvm_packages(path, &text));
                index.write().unwrap().add_jvm_packages(packages);
            }
        }
        if cancel() {
            stats.limited = true;
            index.write().unwrap().finish_go_modules();
            return Ok(stats);
        }
        stats.estimated_bytes += styles;
        let mut index = index.write().unwrap();
        index.finish_rust_crates();
        index.finish_go_modules();
        // File skips are recorded separately for definitions and use lists.
        index.incomplete = snapshot.incomplete();
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_git::DirectoryStore;
    use rvw_intelligence::navigation::{Answer, Badge};
    use std::fs;

    // No parse time limit: a busy machine must not change the answers.
    fn blobs() -> Blobs {
        Blobs::without_time_limit()
    }

    fn limited(dir: &std::path::Path, cost: usize) -> (Index, Stats) {
        let objects = tempfile::tempdir().unwrap();
        let store = Arc::new(DirectoryStore::new(objects.path()).unwrap());
        let reader = Reader::new(dir, store).unwrap();
        let shot = reader.snapshot("WORKTREE").unwrap();
        let index = RwLock::new(Index::default());
        let mut blobs = blobs();
        blobs.set_limits(None, cost);
        let stats = blobs.build(&reader, &shot, &HashSet::new(), &index, || false);
        let index = index.into_inner().unwrap();
        // Only what is in the index counts, and files with the same bytes once.
        let own = index
            .parsed()
            .map(|(path, s)| s.len() * 24 + path.len() * 2);
        assert_eq!(blobs.own.load(Ordering::Relaxed), own.sum::<usize>());
        let files: HashMap<_, _> = index.parsed().map(|(_, s)| (Arc::as_ptr(s), s)).collect();
        let shared = files.values().map(|s| s.estimated_bytes()).sum::<usize>();
        assert_eq!(blobs.shared.load(Ordering::Relaxed), shared);
        (index, stats.unwrap())
    }

    #[test]
    fn code_over_the_size_limit_makes_room_for_stylesheets_up_to_a_limit() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        for n in 1000..1800 {
            put(&format!("{n}.ts"), "export const a = 1;\n");
        }
        let read = |index: &Index| {
            let paths: Vec<_> = index.parsed().map(|(path, _)| path.to_owned()).collect();
            let (code, styles): (Vec<_>, Vec<_>) =
                paths.into_iter().partition(|path| path.ends_with(".ts"));
            // Code is left out from the end.
            for (n, path) in code.iter().enumerate() {
                assert_eq!(*path, format!("{}.ts", 1000 + n));
            }
            (code.len(), styles)
        };
        let (index, before) = limited(dir.path(), 1 << 20);
        let (most, _) = read(&index);
        assert!(before.limited, "{most}");
        // With no room to spare.
        let limit = before.estimated_bytes;
        let each = limit / most;
        // One that needs more than the kept part takes none of it.
        put(
            "a-large.css",
            &format!("a {{ {} }}\n", "--a: 1; ".repeat(60)),
        );
        assert_eq!(read(&limited(dir.path(), limit).0), (most, vec![]));
        // Each of these fits into it, but not all of them do.
        for name in ["a.css", "b.css", "c.css"] {
            put(name, &format!("a {{ {} }}\n", "--a: 1; ".repeat(6)));
        }
        let (index, stats) = limited(dir.path(), limit);
        let (now, styles) = read(&index);
        assert_eq!(styles, ["a.css", "b.css"]);
        assert!(now < most && (most - now) * each <= limit / STYLE_SHARE + each);
        assert!(stats.estimated_bytes <= limit);
        assert!(stats.limited && index.stopped && index.incomplete);
        for path in ["a-large.css", "c.css", "1799.ts"] {
            assert_eq!(index.left_out(path), Some(SIZE_LIMIT));
        }
        // Without stylesheets the code keeps all of it.
        for name in ["a-large.css", "a.css", "b.css", "c.css"] {
            fs::remove_file(dir.path().join(name)).unwrap();
        }
        assert_eq!(read(&limited(dir.path(), limit).0), (most, vec![]));
    }

    #[test]
    fn stylesheets_take_only_the_room_that_code_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
        put("lib.ts", "export function work() {}\n");
        put("use.ts", "import { work } from './lib';\nwork();\n");
        let build = |cost| limited(dir.path(), cost);
        let answers = |index: &Index| {
            let links = ["lib.ts", "use.ts"].map(|path| index.links(path).collect::<Vec<_>>());
            format!("{} {links:?}", index.incomplete)
        };
        let (code, before) = build(usize::MAX);
        put("a.css", &format!("a {{ {} }}\n", "--a: 1; ".repeat(9)));
        put("m.vue", "<style>a { color: var(--a); }</style>\n");
        let (all, stats) = build(usize::MAX);
        for (cost, left_out) in [
            (before.estimated_bytes, true),
            (stats.estimated_bytes, false),
        ] {
            let (index, stats) = build(cost);
            assert_eq!(answers(&index), answers(&code));
            assert_eq!(index.left_out("a.css"), left_out.then_some(SIZE_LIMIT));
            assert_eq!(stats.skipped > 0, left_out);
            assert!(!index.stopped && !stats.limited);
        }
        assert!(matches!(all.lookup("m.vue", 1, 24), Answer::Matches { .. }));
    }

    #[test]
    fn commonjs_respects_files_before_indexes_and_unread_candidates() {
        for (candidate, value, expected) in [
            ("unused", "", "x/index.js"),
            ("x.js", "module.exports = {a() {}}", "x.js"),
            ("x/package.json", r#"{"main":"other.js"}"#, "app.js"),
            ("x.json", "{}", "app.js"),
            ("x.node", "module.exports = {a() {}}", "app.js"),
            ("x.js", "link", "app.js"),
            ("x.js", &" ".repeat(1_200_000), "list"),
        ] {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("x")).unwrap();
            for (path, source) in [
                (
                    "app.js",
                    "const {a} = require('./x');\na()\nconst m = require('./x');\nm.a()\nconst {a: b} = require('./via');\nb()",
                ),
                ("x/index.js", "module.exports = {a() {}}"),
                ("x/other.js", "module.exports = {a() {}}"),
                ("via.js", "module.exports = require('./x')"),
                (candidate, value),
            ] {
                if source == "link" {
                    std::os::unix::fs::symlink("x/other.js", root.path().join(path)).unwrap();
                } else {
                    fs::write(root.path().join(path), source).unwrap();
                }
            }
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs()
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            for (line, col) in [(2, 1), (4, 3), (6, 1)] {
                let result = index.lookup("app.js", line, col);
                let ok = match &result {
                    Answer::Matches {
                        badge: Badge::BestMatches,
                        ..
                    } => expected == "list" || expected == "app.js" && line == 4,
                    Answer::Jump { target, .. } => target.path == expected,
                    Answer::None => expected == "app.js" && line == 4,
                    _ => false,
                };
                assert!(ok, "{candidate} line {line}: {result:?}");
            }
        }
    }

    // Reading a skipped file takes longer the larger it is. A person's request
    // reads the index meanwhile, so the index must not be locked for that.
    #[test]
    fn the_index_answers_while_the_text_of_a_skipped_file_is_read() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let polls = |source: &[u8]| {
            let root = tempfile::tempdir().unwrap();
            fs::write(root.path().join("big.ts"), source).unwrap();
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            let polls = AtomicUsize::new(0);
            let cancel = || {
                polls.fetch_add(1, Ordering::Relaxed);
                assert!(index.try_read().is_ok(), "locked while reading a file");
                false
            };
            blobs()
                .build(&reader, &shot, &HashSet::new(), &index, cancel)
                .unwrap();
            polls.into_inner()
        };
        for (case, unit, [less, more]) in [
            ("over 1 MiB", b" ".as_slice(), [1_100_000, 2_200_000]),
            ("line too long", b" ", [100_000, 1_000_000]),
            ("replaced bytes", b"// \xe9\n", [10, 20_000]),
        ] {
            // The build asks more often only if it asks while it reads.
            assert!(
                polls(&unit.repeat(less)) < polls(&unit.repeat(more)),
                "{case}"
            );
        }
    }

    #[test]
    fn the_index_of_the_next_version_reads_only_new_files_and_answers_alike() {
        let root = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &[u8]| fs::write(root.path().join(name), text).unwrap();
        put("lib.ts", b"export function work() {}\n");
        put("use.ts", b"import { work } from './lib';\nwork();\n");
        put("bytes.ts", b"function size() {}\nf(`${\xe9}`);\nsize();\n");
        put("refused.ts", b"let a;\0");
        put("a.css", b"a { --a: 1; }\n");
        let objects = tempfile::tempdir().unwrap();
        let store = Arc::new(DirectoryStore::new(objects.path()).unwrap());
        let reader = Reader::new(root.path(), store).unwrap();
        let build = |blobs: &mut Blobs| {
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            index.into_inner().unwrap()
        };
        let mut blobs = blobs();
        // With room for the code alone.
        let (_, stats) = limited(root.path(), usize::MAX);
        blobs.set_limits(None, stats.estimated_bytes - 1);
        let first = build(&mut blobs);
        assert_eq!(first.left_out("a.css"), Some(SIZE_LIMIT));
        blobs.set_limits(None, usize::MAX);
        let shot = reader.snapshot("WORKTREE").unwrap();
        for name in ["lib.ts", "bytes.ts", "refused.ts"] {
            let known = shot.files()[name].id.as_str();
            assert_eq!(blobs.known(name, known).is_some(), name == "lib.ts");
        }
        put("use.ts", b"\nimport { work } from './lib';\nwork();\n");
        // It takes the reason from here, and does not read the file again.
        for reason in blobs.refused.values_mut() {
            assert_eq!(std::mem::replace(reason, "known"), "not text");
        }
        let next = build(&mut blobs);
        let symbols = |index: &Index| {
            let (_, symbols) = index.parsed().find(|(path, _)| *path == "lib.ts").unwrap();
            Arc::as_ptr(symbols)
        };
        assert_eq!(symbols(&next), symbols(&first));
        assert_eq!(next.left_out("refused.ts"), Some("known"));
        // One that ran out of time before is used too, once it is known.
        let shot = reader.snapshot("WORKTREE").unwrap();
        let index = RwLock::new(Index::default());
        let late = HashSet::from(["lib.ts"]);
        let built = blobs.rebuild(&late, &reader, &shot, &HashSet::new(), &index, || false);
        assert!(built.unwrap().again.is_empty());
        blobs.clear();
        for index in [build(&mut blobs), build(&mut Blobs::without_time_limit())] {
            let answer = index.lookup("use.ts", 3, 1);
            assert!(matches!(answer, Answer::Jump { target, .. } if target.path == "lib.ts"));
            assert_eq!(index.left_out("refused.ts"), Some("not text"));
            assert_eq!(index.left_out("a.css"), None);
            assert!(index.unsure_at("bytes.ts", 3, 1));
        }
    }

    // A large Kotlin file is read for its packages like any other, and says
    // nothing about the names Java files declare.
    #[test]
    fn a_large_kotlin_file_affects_only_imports_from_its_packages() {
        let java = "package app;\nimport greet.Greeter;\nclass Uses { Greeter g; Uses u; }\n";
        let namesake = "package other;\npublic class Greeter {}\n";
        let pad = "/".repeat((1 << 20) + 1);
        for (kotlin, outside) in [
            ("////".to_owned(), true),
            (pad.clone(), true),
            (format!("package greet\nclass Uses\n{pad}"), false),
        ] {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir_all(root.path().join("app")).unwrap();
            fs::write(root.path().join("app/Uses.java"), java).unwrap();
            fs::write(root.path().join("Greeter.java"), namesake).unwrap();
            fs::write(root.path().join("Big.kt"), &kotlin).unwrap();
            // A link is not a source the index skips.
            std::os::unix::fs::symlink("Big.kt", root.path().join("Link.kt")).unwrap();
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs()
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            let answer = index.lookup("app/Uses.java", 3, 14);
            let size = kotlin.len();
            assert_eq!(matches!(answer, Answer::Outside { .. }), outside, "{size}");
            assert!(!index.unsure_at("app/Uses.java", 3, 14), "{size}");
            assert!(matches!(
                index.lookup("app/Uses.java", 3, 25),
                Answer::Jump { .. }
            ));
            assert!(!index.unsure_at("app/Uses.java", 3, 25), "{size}");
        }
    }

    #[test]
    fn an_unindexed_overload_cannot_turn_a_list_into_a_jump() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let call = "namespace N; partial class Widget { void Run(){ this.Print(3); } }";
        let column = call.find("Print").unwrap() as u32 + 1;
        fs::write(root.path().join("Run.cs"), call).unwrap();
        fs::write(
            root.path().join("Widget.cs"),
            "namespace N; partial class Widget { void Print(double x) {} }",
        )
        .unwrap();
        // More.cs spells this member but not its type, so only a file whose
        // text was not read could change the answer.
        let color = "enum Color { Print } class Use { Color C() => Color.Print; }";
        fs::write(root.path().join("Color.cs"), color).unwrap();
        // A repository of its own is no missing part of this one.
        let git = ["init", "-q", "clone"];
        let git = std::process::Command::new("git")
            .args(git)
            .current_dir(root.path())
            .status();
        assert!(git.unwrap().success());
        fs::write(root.path().join("clone/a.cs"), "class Other {}").unwrap();
        let print = color.rfind("Print").unwrap() as u32 + 1;
        let mut more = b"namespace N; partial class Widget { void Print(int x) {} }".to_vec();
        let mut blobs = blobs();
        for (size, capture_limit, skipped) in
            [(256, 512, 0), (256, 128, 1), ((1 << 20) + 1, 2 << 20, 1)]
        {
            more.resize(size, b'\n');
            fs::write(root.path().join("More.cs"), &more).unwrap();
            let reader = reader.clone().with_budgets(Budgets {
                file_bytes: capture_limit,
                ..Default::default()
            });
            let shot = reader.snapshot("WORKTREE").unwrap();
            assert_eq!(shot.files()["More.cs"].unavailable(), size > capture_limit);
            assert_eq!(shot.omitted(), ["clone/"]);
            let index = RwLock::new(Index::default());
            let stats = blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            let answer = index.lookup("Run.cs", 1, column);
            let Answer::Matches { targets, .. } = &answer else {
                panic!("expected overload candidates for {size} bytes, got {answer:?}");
            };
            assert_eq!(targets.len(), 2 - skipped);
            assert_eq!(stats.skipped, skipped);
            // The skipped file marks the names it spells, not the side. One
            // the reader omits could spell any name.
            assert!(!index.incomplete);
            let run = call.find("Run").unwrap() as u32 + 1;
            assert_eq!(index.unsure_at("Run.cs", 1, run), size > capture_limit);
            let jumps = matches!(index.lookup("Color.cs", 1, print), Answer::Jump { .. });
            assert_eq!(jumps, size <= capture_limit);
            if skipped != 0 {
                assert!(matches!(
                    answer,
                    Answer::Matches {
                        badge: Badge::BestMatches,
                        ..
                    }
                ));
            }
        }
    }

    #[test]
    fn uses_through_a_skipped_default_chain_are_marked() {
        let files = [
            (
                "main.ts",
                "import M from \"./menu\";\nM();\nimport D from \"./d1\";\nD();\n\
                 import L from \"./lib\";\nL();\n",
            ),
            ("menu.ts", "export { default } from \"./impl\";\n"),
            ("impl.ts", "export default function Shown() {}\n"),
            ("d1.ts", "export { default } from \"./d2\";\n"),
            ("d2.ts", "import Dee from \"./d3\";\nexport default Dee;\n"),
            ("d3.ts", "export default function Dee() {}\n"),
            ("lib/index.ts", "export default function Lib() {}\n"),
        ];
        // Where used on each declaration, and from each use.
        let points = [
            ("impl.ts", 1, 25),
            ("d3.ts", 1, 25),
            ("lib/index.ts", 1, 25),
            ("main.ts", 2, 1),
            ("main.ts", 4, 1),
        ];
        let mut blobs = blobs();
        let mut full = Vec::new();
        for skip in ["", "main.ts", "menu.ts", "d1.ts", "d2.ts"] {
            let root = tempfile::tempdir().unwrap();
            let objects = tempfile::tempdir().unwrap();
            for (path, text) in files {
                let long = if path == skip {
                    "x".repeat(16 << 10)
                } else {
                    String::new()
                };
                fs::create_dir_all(root.path().join("lib")).unwrap();
                fs::write(root.path().join(path), format!("{text}// {long}\n")).unwrap();
            }
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            let stats = blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            assert_eq!(stats.skipped, usize::from(!skip.is_empty()));
            let index = index.into_inner().unwrap();
            for (k, &(path, line, column)) in points.iter().enumerate() {
                if path == skip {
                    continue;
                }
                let uses = format!("{:?}", index.references(path, line, column, 0));
                let marked = index.unsure_references(path);
                if skip.is_empty() {
                    assert!(uses.contains("main.ts"), "{path}: {uses}");
                    assert!(!marked, "{path}");
                    full.push(uses);
                } else if uses != full[k] {
                    assert!(marked, "{skip} skipped: {path}:{line}:{column} {uses}");
                }
            }
        }
    }

    #[test]
    fn a_skipped_file_in_a_reexport_chain_marks_the_answers_through_it() {
        let long = format!("\n// {}\n", "x".repeat(16 << 10));
        let main = "import { Card } from \"./barrel\";\nimport Menu from \"./menu\";\n\
                    import { Plain } from \"./plain\";\nimport { A } from \"./b\";\n\
                    import { B } from \"./a\";\nimport { Final } from \"./star.js\";\n\
                    Card(); Menu(); Plain(); A(); B(); Final();\n";
        let files = [
            ("main.ts", main),
            ("barrel.ts", "export { Inner as Card } from \"./middle\";\n"),
            ("middle.ts", "export { Last as Inner } from \"./target\";\n"),
            ("target.ts", "export function Last() {}\n"),
            ("star.ts", "export * from \"./final\";\n"),
            ("final.ts", "export function Final() {}\n"),
            ("menu.ts", "export { default } from \"./impl\";\n"),
            ("impl.ts", "export default function Shown() {}\n"),
            ("plain.ts", "export function Plain() {}\n"),
            // A re-export cycle that gathers from a skipped module.
            ("a.ts", "export * from \"./b\";\nexport function A() {}\n"),
            (
                "b.ts",
                "export * from \"./a\";\nexport * from \"./c\";\nexport function B() {}\n",
            ),
            ("c.ts", "export function C() {}\n"),
        ];
        let calls = ["Card", "Menu", "Plain", "A", "B", "Final"].map(|name| {
            let line = main.lines().last().unwrap();
            let at = line.find(&format!("{name}(")).unwrap();
            (name, at as u32 + 1)
        });
        let mut blobs = blobs();
        let skips = [
            "barrel.ts",
            "middle.ts",
            "target.ts",
            "star.ts",
            "impl.ts",
            "c.ts",
            "",
        ];
        for skip in skips {
            let root = tempfile::tempdir().unwrap();
            let objects = tempfile::tempdir().unwrap();
            for (path, text) in files {
                let text = text.to_owned() + if path == skip { &long } else { "" };
                fs::write(root.path().join(path), text).unwrap();
            }
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let build = |blobs: &mut Blobs| {
                let index = RwLock::new(Index::default());
                blobs
                    .build(&reader, &shot, &HashSet::new(), &index, || false)
                    .unwrap();
                index.into_inner().unwrap()
            };
            let read = |index: &Index, order: Vec<(&'static str, u32)>| {
                let mut seen = order
                    .into_iter()
                    .map(|(name, col)| {
                        let answer = format!("{:?}", index.lookup("main.ts", 7, col));
                        (name, answer, index.unsure_at("main.ts", 7, col))
                    })
                    .collect::<Vec<_>>();
                seen.sort();
                seen
            };
            // Marks and answers do not depend on which module is read first,
            // in a fresh index or in one that has answered before.
            let forward = read(&build(&mut blobs), calls.to_vec());
            let backward = build(&mut blobs);
            assert_eq!(
                read(&backward, calls.iter().rev().copied().collect()),
                forward
            );
            assert_eq!(read(&backward, calls.to_vec()), forward);
            let marked = forward
                .iter()
                .filter(|(_, _, unsure)| *unsure)
                .map(|(name, ..)| *name)
                .collect::<Vec<_>>();
            let expected: &[&str] = match skip {
                "barrel.ts" | "middle.ts" | "target.ts" => &["Card"],
                "star.ts" => &["Final"],
                "impl.ts" => &["Menu"],
                "c.ts" => &["A", "B"],
                _ => &[],
            };
            assert_eq!(marked, expected, "{skip} skipped");
        }
    }

    #[test]
    fn a_csharp_answer_read_between_batches_follows_the_later_batch() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let app = "using N;\nnamespace App { class C { T t; } }\n";
        fs::write(root.path().join("App.cs"), app).unwrap();
        fs::write(root.path().join("T.cs"), "namespace N { class T {} }\n").unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let shot = reader.snapshot("WORKTREE").unwrap();
        // One file per batch, so the reader sees App.cs before T.cs is indexed.
        let reader = reader.with_budgets(Budgets {
            bytes: app.len() + 100,
            ..Default::default()
        });
        let column = app.find("T t").unwrap() - app.find('\n').unwrap();
        let index = RwLock::new(Index::default());
        let early = std::sync::Mutex::new(vec![]);
        blobs()
            .build(&reader, &shot, &HashSet::new(), &index, || {
                if let Ok(index) = index.try_read() {
                    let answer = index.lookup("App.cs", 2, column as u32);
                    early
                        .lock()
                        .unwrap()
                        .push(matches!(answer, Answer::Jump { .. }));
                }
                false
            })
            .unwrap();
        // The early read found nothing, and must not stand once T.cs is in.
        let early = early.into_inner().unwrap();
        assert!(early.contains(&false), "{early:?}");
        let index = index.into_inner().unwrap();
        let answer = index.lookup("App.cs", 2, column as u32);
        assert!(
            matches!(&answer, Answer::Jump { target, .. } if target.path == "T.cs"),
            "{answer:?}"
        );
    }

    fn go_tree() -> (tempfile::TempDir, tempfile::TempDir, Reader) {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        for (path, text) in [
            ("go.mod", "module ex.org/c\n"),
            ("lib/lib.go", "package lib\n\nfunc Find() {}\n"),
            ("e2e/lib/lib.go", "package lib\n\nfunc Find() {}\n"),
            (
                "e2e/app/app.go",
                "package app\n\nimport \"ex.org/c/lib\"\n\nfunc run() { lib.Find(); lib.Find() }\n",
            ),
        ] {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        (root, objects, reader)
    }

    #[test]
    fn a_go_mod_on_one_side_of_a_comparison_moves_only_that_side() {
        let (root, _objects, reader) = go_tree();
        let nested = "module ex.org/c/e2e\nreplace ex.org/c/lib => ./lib\n";
        let mut blobs = blobs();
        let mut sides = vec![];
        for go_mod in [Some(nested), None, Some(nested)] {
            match go_mod {
                Some(text) => fs::write(root.path().join("e2e/go.mod"), text).unwrap(),
                None => fs::remove_file(root.path().join("e2e/go.mod")).unwrap(),
            }
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            (blobs.build(&reader, &shot, &HashSet::new(), &index, || false)).unwrap();
            sides.push(index.into_inner().unwrap());
        }
        let target = |index: &Index| match index.lookup("e2e/app/app.go", 5, 18) {
            Answer::Jump { target, .. } => target.path.to_owned(),
            other => panic!("{other:?}"),
        };
        let targets = sides.iter().map(target).collect::<Vec<_>>();
        assert_eq!(targets, ["e2e/lib/lib.go", "lib/lib.go", "e2e/lib/lib.go"]);
    }

    // The go command follows a link to a manifest, which is not read here.
    #[test]
    fn a_linked_go_manifest_keeps_imports_from_being_sure() {
        for (link, text) in [
            (
                "e2e/go.mod",
                "module ex.org/c/e2e\nreplace ex.org/c/lib => ./lib\n",
            ),
            ("go.work", "go 1.22\n\nuse ./e2e\n"),
        ] {
            let (root, _objects, reader) = go_tree();
            let nested = "module ex.org/c/e2e\nreplace ex.org/c/lib => ./lib\n";
            fs::write(root.path().join("e2e/go.mod"), nested).unwrap();
            let _ = fs::remove_file(root.path().join(link));
            fs::write(root.path().join("linked.txt"), text).unwrap();
            std::os::unix::fs::symlink(root.path().join("linked.txt"), root.path().join(link))
                .unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            (blobs().build(&reader, &shot, &HashSet::new(), &index, || false)).unwrap();
            let index = index.into_inner().unwrap();
            let answer = index.lookup("e2e/app/app.go", 5, 18);
            assert!(
                matches!(answer, Answer::Matches { .. }),
                "{link}: {answer:?}"
            );
            assert!(index.unsure_at("e2e/app/app.go", 5, 18), "{link}");
        }
    }
}
