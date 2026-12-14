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

// A shared header chooses its grammar from the blob. The same bytes
// under .c or .cpp must still use the language fixed by that suffix.
type Cache = HashMap<(String, Option<Grammar>), Weak<Symbols>>;

#[derive(Default)]
pub struct Blobs {
    parsed: Cache,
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
fn parse(path: &str, bytes: Option<&[u8]>, cached: &Cache, id: &str) -> Result<Parsed, ()> {
    // A path or a readable first line can identify source even when the
    // reader omitted the blob or the rest of it isn't usable text.
    let first_line = bytes
        .and_then(|b| b.split(|&c| c == b'\n').next())
        .and_then(|line| std::str::from_utf8(line).ok())
        .unwrap_or("");
    let Some(grammar) = Grammar::detect(path, first_line).filter(|g| g.navigable()) else {
        return Ok(None);
    };
    let bytes = bytes.filter(|b| !b.contains(&0)).ok_or(())?;
    let src = std::str::from_utf8(bytes).map_err(|_| ())?;

    let language = cache_language(path, grammar);
    if let Some(symbols) = cached.get(&(id.into(), language)).and_then(Weak::upgrade) {
        return Ok(Some(symbols));
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    match language {
        Some(grammar) => grammar.symbols(src, deadline),
        None => Grammar::header_symbols(src, deadline),
    }
    .map(|s| Some(Arc::new(s)))
    .map_err(|_| ())
}

fn cache_language(path: &str, grammar: Grammar) -> Option<Grammar> {
    (!path.ends_with(".h")).then_some(grammar)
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
        let mut skipped_sources = Vec::new();
        let mut entries = snapshot
            .files()
            .iter()
            .filter(|(_, e)| matches!(e.mode, 0o100644 | 0o100755))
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
                if e.unavailable() || e.size > 1 << 20 {
                    // Count source files skipped before parsing too. A missing
                    // overload can make the remaining candidate look unique.
                    if Grammar::detect(path, "").is_some_and(Grammar::navigable) {
                        stats.skipped += 1;
                        skipped_sources.push(path.as_str());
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
            let paths = batch.iter().map(|(path, _)| *path).collect::<Vec<_>>();
            let data = reader.contents(snapshot, &paths)?;
            let cache = &self.parsed;
            let process = |i: usize| {
                let (path, id) = batch[i];
                if cancel() {
                    return Ok(None);
                }
                parse(path, data[i].as_deref(), cache, id)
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
                        skipped_sources.push(path);
                        continue;
                    }
                };
                stats.estimated_bytes +=
                    symbols.estimated_bytes() + symbols.len() * 24 + path.len() * 2;
                if stats.estimated_bytes > MAX_COST {
                    stats.limited = true;
                    return Ok(stats);
                }
                self.parsed.insert(
                    (id.into(), cache_language(path, symbols.grammar())),
                    Arc::downgrade(&symbols),
                );
                index
                    .write()
                    .unwrap()
                    .insert(path.into(), symbols, changed.contains(path));
            }
        }
        let mut index = index.write().unwrap();
        index.incomplete = snapshot.omitted_count() > 0 || stats.skipped != 0;
        if index.incomplete && snapshot.omitted_count() == 0 {
            index.finish_rust_sources(&skipped_sources);
        }
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_git::{Budgets, DirectoryStore};
    use rvw_intelligence::navigation::{Answer, Badge};
    use std::fs;

    #[test]
    fn skipped_nested_and_redirected_modules_can_hide_rust_methods() {
        for (declaration, path) in [
            ("mod src;", "src/src/mod.rs"),
            (
                "#[path = \"../shared/extra.rs\"] mod extra;",
                "shared/extra.rs",
            ),
        ] {
            let root = tempfile::tempdir().unwrap();
            let objects = tempfile::tempdir().unwrap();
            let reader = Reader::new(
                root.path(),
                Arc::new(DirectoryStore::new(objects.path()).unwrap()),
            )
            .unwrap();
            let other = root.path().join(path);
            fs::create_dir_all(other.parent().unwrap()).unwrap();
            fs::create_dir_all(root.path().join("src")).unwrap();
            let call = "fn check(mut x: A) { let _: bool = x.respond(); }";
            let source = format!(
                "pub struct A; impl A {{ fn respond(&mut self) -> u8 {{ 1 }} }}
                use ext::T; {declaration}\n{call}"
            );
            fs::write(root.path().join("src/lib.rs"), source).unwrap();
            fs::write(
                other,
                b"// comment \0\nimpl crate::T for crate::A { fn respond(&self) -> bool { true } }",
            )
            .unwrap();
            let index = RwLock::new(Index::default());
            let stats = Blobs::default()
                .build(
                    &reader,
                    &reader.snapshot("WORKTREE").unwrap(),
                    &HashSet::new(),
                    &index,
                    || false,
                )
                .unwrap();
            let index = index.into_inner().unwrap();
            assert_eq!(stats.skipped, 1);
            assert!(index.incomplete);
            let column = call.find("respond").unwrap() as u32 + 1;
            let link = index
                .links("src/lib.rs")
                .find(|l| l.span.line == 3 && l.span.columns[0] == column)
                .unwrap();
            assert!(matches!(link.answer, Answer::NameOnly));
            assert!(matches!(index.lookup("src/lib.rs", 3, column),
                Answer::Matches { badge: Badge::BestMatches, targets, .. } if targets.len() == 1));
        }
    }

    #[test]
    fn rust_method_links_need_complete_evidence_in_the_receivers_source_tree() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let src = root.path().join("service/src");
        fs::create_dir_all(&src).unwrap();
        let call = "mod state; use crate::state::State; fn send(s: &State) { s.respond(); }";
        let column = call.find("respond").unwrap() as u32 + 1;
        fs::write(src.join("lib.rs"), call).unwrap();
        fs::write(
            src.join("state.rs"),
            "pub struct State; impl State { pub fn respond(&self) {} }",
        )
        .unwrap();
        let mut blobs = Blobs::default();
        let build = |blobs: &mut Blobs| {
            let snapshot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            let stats = blobs
                .build(&reader, &snapshot, &HashSet::new(), &index, || false)
                .unwrap();
            assert!(!stats.limited);
            (index.into_inner().unwrap(), stats.skipped)
        };
        let path = "service/src/lib.rs";
        let (complete, skipped) = build(&mut blobs);
        assert_eq!(skipped, 0);
        assert!(!complete.incomplete);
        fs::write(root.path().join("fixture.rs"), b"\0").unwrap();
        let (partial, skipped) = build(&mut blobs);
        assert_eq!(skipped, 1);
        assert!(partial.incomplete);
        for index in [&complete, &partial] {
            let link = index
                .links(path)
                .find(|l| l.span.columns[0] == column)
                .unwrap();
            for answer in [link.answer, index.lookup(path, 1, column)] {
                assert!(
                    matches!(answer, Answer::Jump {badge: Badge::Resolved,target}
                    if target.path=="service/src/state.rs" && target.container == Some("State"))
                );
            }
        }
        fs::write(src.join("more.RUST"), b"\0").unwrap();
        let (missing, skipped) = build(&mut blobs);
        assert_eq!(skipped, 2);
        assert!(matches!(
            missing.lookup(path, 1, column),
            Answer::Matches {
                badge: Badge::BestMatches,
                ..
            }
        ));
        assert!(matches!(
            missing
                .links(path)
                .find(|l| l.span.columns[0] == column)
                .unwrap()
                .answer,
            Answer::NameOnly
        ));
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
        let mut more = b"namespace N; partial class Widget { void Print(int x) {} }".to_vec();
        let mut blobs = Blobs::default();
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
            assert_eq!(index.incomplete, skipped != 0);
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
}
