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

fn cargo_manifest(path: &str) -> bool {
    path.rsplit('/').next() == Some("Cargo.toml")
}

// Cargo targets can live outside the directory containing the manifest.
// In that case there is no safe directory boundary for a dependency.
fn external_target(manifest: &toml::Table) -> bool {
    let outside = |value: &toml::Value| {
        value
            .as_str()
            .is_some_and(|path| path.starts_with('/') || path.split('/').any(|part| part == ".."))
    };
    let target = |t: &toml::Value| t.get("path").is_some_and(outside);
    manifest.get("lib").is_some_and(target)
        || manifest
            .get("package")
            .and_then(|p| p.get("build"))
            .is_some_and(outside)
        || ["bin", "test", "example", "bench"].iter().any(|key| {
            manifest
                .get(*key)
                .and_then(toml::Value::as_array)
                .is_some_and(|targets| targets.iter().any(target))
        })
}

// The dependency key, including a renamed or inherited one, is the crate
// name visible in source. The package named by its value can be different.
fn cargo_dependencies(index: &RwLock<Index>, path: &str, bytes: Option<&[u8]>) {
    let manifest = bytes
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|text| text.parse::<toml::Table>().ok());
    let path = if manifest.as_ref().is_some_and(external_target) {
        ""
    } else {
        path
    };
    index.write().unwrap().add_rust_dependencies(path, |name| {
        let Some(manifest) = &manifest else {
            return true;
        };
        let declares = |table: &toml::Table| {
            [
                "dependencies",
                "dev-dependencies",
                "build-dependencies",
                "dev_dependencies",
                "build_dependencies",
            ]
            .iter()
            .any(|key| {
                table
                    .get(*key)
                    .and_then(toml::Value::as_table)
                    .is_some_and(|t| t.contains_key(name))
            })
        };
        declares(manifest)
            || manifest
                .get("target")
                .and_then(toml::Value::as_table)
                .is_some_and(|targets| {
                    targets
                        .values()
                        .filter_map(toml::Value::as_table)
                        .any(declares)
                })
    });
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
                    if cargo_manifest(path) {
                        cargo_dependencies(index, path, None);
                    }
                    // Count source files skipped before parsing too. A missing
                    // overload can make the remaining candidate look unique.
                    if Grammar::detect(path, "").is_some_and(Grammar::navigable) {
                        stats.skipped += 1;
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
            for (path, bytes) in paths.iter().zip(&data) {
                if cargo_manifest(path) {
                    cargo_dependencies(index, path, bytes.as_deref());
                }
            }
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
        index.write().unwrap().incomplete = snapshot.omitted_count() > 0 || stats.skipped != 0;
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
    fn rust_string_methods_check_dependency_names_for_the_current_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        fs::create_dir_all(root.path().join("shop/src")).unwrap();
        let path = "shop/src/receipt.rs";
        let code = "use core::fmt::Write;\nfn f(s: String) { s.chars().count(); }";
        fs::write(root.path().join(path), code).unwrap();
        fs::write(root.path().join("other.rs"), format!("{code}\n")).unwrap();
        let mut blobs = Blobs::default();
        let mut previous: Option<Index> = None;
        let renamed = "[dependencies]\ncore = { package = 'foreign', path = '../other' }";
        let custom = "#[path = \"../../other.rs\"] mod receipt;";
        for (deps, module, inside, outside) in [
            ("[dependencies]\nforeign = '1'", "", true, true),
            (renamed, "mod receipt;", false, true),
            (
                "[dependencies.std]\npackage = 'foreign'\nversion = '1'",
                "",
                true,
                true,
            ),
            (
                "[target.'cfg(unix)'.dev-dependencies.core]\npackage = 'foreign'\nversion = '1'",
                "",
                false,
                true,
            ),
            ("[dependencies]\ncore.workspace = true", "", false, true),
            ("[package.metadata]\ncore = 'some text'", "", true, true),
            (renamed, custom, false, false),
            (
                "[dependencies]\ncore = '1'\n[[bin]]\npath = '../other.rs'",
                "",
                false,
                false,
            ),
            (
                "[dependencies]\ncore = '1'\n[lib]\npath = '../other.rs'",
                "",
                false,
                false,
            ),
            (
                "[dependencies]\ncore = '1'\n[lib]\npath = 'src/receipt.rs'",
                "",
                false,
                true,
            ),
            ("[dependencies]\nforeign = '1'", custom, true, true),
        ] {
            fs::write(root.path().join("shop/Cargo.toml"), deps).unwrap();
            fs::write(root.path().join("shop/src/main.rs"), module).unwrap();
            let shot = reader.snapshot("WORKTREE").unwrap();
            let index = RwLock::new(Index::default());
            blobs
                .build(&reader, &shot, &HashSet::new(), &index, || false)
                .unwrap();
            let index = index.into_inner().unwrap();
            assert!(!index.incomplete);
            if let Some(other) = &previous {
                assert!(std::ptr::eq(
                    index.symbols(path).unwrap(),
                    other.symbols(path).unwrap()
                ));
            }
            for method in ["chars", "count"] {
                let column = code.lines().nth(1).unwrap().find(method).unwrap() as u32 + 1;
                for (file, expected) in [(path, inside), ("other.rs", outside)] {
                    assert_eq!(
                        matches!(
                            index.lookup(file, 2, column),
                            Answer::Outside {
                                reference: Some(_),
                                ..
                            }
                        ),
                        expected,
                        "{file} {deps} {module} {method}"
                    );
                }
            }
            previous = Some(index);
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
