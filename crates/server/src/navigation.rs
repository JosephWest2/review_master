//! Batch loader for a review side or a standalone snapshot. Never materialize a checkout.
use rvw_git::{Reader, Snapshot};
use rvw_intelligence::{
    Grammar,
    navigation::{Index, Symbols},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock, Weak},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Blobs {
    parsed: HashMap<(String, Grammar), Weak<Symbols>>,
}

// Estimated retained bytes per side, including the reverse index.
const MAX_COST: usize = 1024 << 20;

/// Large index allocations raise glibc's automatic trim threshold for every
/// worker. Even malloc_trim can leave tens of MiB free at the ends of their
/// heaps after eviction. Trim those tails from 1 MiB, keeping smaller chunks
/// available between batches.
///
/// # Safety
/// Call once at daemon startup, before starting any other threads.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub unsafe fn limit_idle_memory() {
    // SAFETY: the caller guarantees single-threaded initialization.
    unsafe {
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20);
    }
}

#[derive(Debug, Default)]
pub struct Stats {
    pub skipped: usize,
    pub limited: bool,
    pub estimated_bytes: usize,
}
type Parsed = Option<Arc<Symbols>>;
fn parse(
    path: &str,
    bytes: &[u8],
    cached: &HashMap<(String, Grammar), Weak<Symbols>>,
    id: &str,
) -> Result<Parsed, ()> {
    if bytes.contains(&0) {
        return Ok(None);
    }
    let Ok(src) = std::str::from_utf8(bytes) else {
        return Ok(None);
    };
    let Some(grammar) =
        Grammar::detect(path, src.lines().next().unwrap_or("")).filter(|g| g.navigable())
    else {
        return Ok(None);
    };

    // A .h file is shared by C and C++. Prefer the C++ grammar when
    // the source contains C++ declarations that C would recover as errors.
    let grammar = if grammar == Grammar::C
        && path.ends_with(".h")
        && (src.contains("template <") || src.contains("template<") || src.contains("namespace "))
    {
        Grammar::Cpp
    } else {
        grammar
    };
    if let Some(symbols) = cached.get(&(id.into(), grammar)).and_then(Weak::upgrade) {
        return Ok(Some(symbols));
    }
    grammar
        .symbols(src, Instant::now() + Duration::from_millis(500))
        .map(|s| Some(Arc::new(s)))
        .map_err(|_| ())
}

impl Blobs {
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
        self.parsed.retain(|_, s| s.strong_count() > 0);
        index.write().unwrap().incomplete = true;
        let mut incomplete = snapshot.omitted_count() > 0;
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
        let mut entries = snapshot
            .files()
            .iter()
            .filter(|(_, e)| {
                matches!(e.mode, 0o100644 | 0o100755) && !e.unavailable() && e.size <= 1 << 20
            })
            .peekable();
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        while entries.peek().is_some() {
            if cancel() {
                stats.limited = true;
                return Ok(stats);
            }
            let mut bytes = 0;
            let mut batch = vec![];
            let limit = reader.budgets().bytes.min(4 << 20);
            while let Some(&(path, e)) = entries.peek() {
                if !batch.is_empty()
                    && (batch.len() >= 1024 || bytes + e.size as usize + 100 > limit)
                {
                    break;
                }
                entries.next();
                bytes += e.size as usize + 100;
                batch.push((path.as_str(), e.id.as_str()));
            }
            let paths = batch.iter().map(|(path, _)| *path).collect::<Vec<_>>();
            let data = reader.contents(snapshot, &paths)?;
            let cache = &self.parsed;
            let process = |i: usize| {
                let (path, id) = batch[i];
                if cancel() {
                    return Ok(None);
                }
                parse(path, data[i].as_deref().ok_or(())?, cache, id)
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
                let handles = (1..workers.min(batch.len()))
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
                let symbols = match result {
                    Ok(Some(s)) => s,
                    Ok(None) => continue,
                    Err(()) => {
                        stats.skipped += 1;
                        incomplete = true;
                        continue;
                    }
                };
                stats.estimated_bytes +=
                    symbols.estimated_bytes() + symbols.len() * 24 + path.len() * 2;
                if stats.estimated_bytes > MAX_COST {
                    stats.limited = true;
                    return Ok(stats);
                }
                self.parsed
                    .insert((id.into(), symbols.grammar()), Arc::downgrade(&symbols));
                index
                    .write()
                    .unwrap()
                    .insert(path.into(), symbols, changed.contains(path));
            }
        }
        index.write().unwrap().incomplete = incomplete;
        Ok(stats)
    }
}
