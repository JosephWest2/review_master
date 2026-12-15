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

// A target path or the edition can invalidate a conventional module walk.
// Read only saved files, using the same size limit as the source parser.
fn rust_package(
    index: &RwLock<Index>,
    snapshot: &Snapshot,
    path: &str,
    bytes: Option<&[u8]>,
    targets: &mut Vec<String>,
    target_dirs: &mut HashSet<String>,
) -> usize {
    let Some(manifest) = bytes
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|s| s.parse::<toml::Table>().ok())
    else {
        index.write().unwrap().rust_source_gap(None);
        return 0;
    };
    let Some(package) = manifest.get("package").or_else(|| manifest.get("project")) else {
        return 0;
    };
    let text = |key: &str| package.get(key)?.as_str();
    let disabled = |key: &str| package.get(key).and_then(toml::Value::as_bool) == Some(false);
    let sibling = |name: &str| format!("{}{name}", path.strip_suffix("Cargo.toml").unwrap());
    let build = text("build").filter(|p| *p != "build.rs");
    if build.is_none() && !disabled("build") {
        let script = sibling("build.rs");
        if snapshot.files().contains_key(&script) {
            targets.push(script);
        }
    }
    // A pathless target also uses the conventional layout when automatic
    // discovery is disabled. Explicit paths are handled below.
    for (kind, dir) in [
        ("example", "examples"),
        ("test", "tests"),
        ("bench", "benches"),
    ] {
        if !disabled(&format!("auto{dir}"))
            || manifest
                .get(kind)
                .and_then(toml::Value::as_array)
                .is_some_and(|targets| targets.iter().any(|t| t.get("path").is_none()))
        {
            target_dirs.insert(sibling(dir));
        }
    }
    if !disabled("autobins") {
        target_dirs.insert(sibling("src/bin"));
    } else {
        // An explicit bin without a path still selects its namesake.
        for bin in manifest
            .get("bin")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            if bin.get("path").is_none()
                && let Some(name) = bin.get("name").and_then(toml::Value::as_str)
            {
                for path in [
                    format!("src/bin/{name}.rs"),
                    format!("src/bin/{name}/main.rs"),
                ] {
                    let path = sibling(&path);
                    if snapshot.files().contains_key(&path) {
                        targets.push(path);
                    }
                }
            }
        }
    }
    let lib = manifest.get("lib");
    let implicit_disabled = lib.is_none() && disabled("autolib");
    let library = if implicit_disabled && snapshot.files().contains_key(&sibling("src/lib.rs")) {
        // An unused src/lib.rs must not establish a crate root.
        Some("src/lib.rs")
    } else {
        lib.and_then(|l| l.get("path")?.as_str())
            .filter(|p| *p != "src/lib.rs")
    };
    let library_name = lib
        .and_then(|l| l.get("name")?.as_str())
        .or_else(|| text("name"));
    let mut others = Vec::new();
    for target in ["bin", "example", "test", "bench"]
        .into_iter()
        .filter_map(|kind| manifest.get(kind)?.as_array())
        .flatten()
        .filter_map(|target| target.get("path")?.as_str())
        .filter(|p| *p != "src/main.rs")
    {
        // Keep explicit targets under src/bin local to their modules.
        // Noncanonical paths still take the general custom-target path.
        if target.starts_with("src/bin/") {
            let path = sibling(target);
            if snapshot.files().contains_key(&path) {
                targets.push(path);
                continue;
            }
        }
        others.push(target);
    }
    let dependencies = manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
        // An optional package may be inactive while another dependency
        // supplies a library under exactly this name.
        .filter(|(_, dep)| dep.get("optional").and_then(toml::Value::as_bool) != Some(true))
        .filter_map(|(name, dep)| {
            Some((
                name.as_str(),
                dep.get("path")?.as_str()?,
                dep.get("package").is_some(),
            ))
        });
    index.write().unwrap().rust_package(
        path,
        text("edition"),
        library,
        library_name,
        build.into_iter().chain(others),
        dependencies,
    )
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
        let mut targets = Vec::new();
        let mut target_dirs = HashSet::new();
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
                    if cargo_manifest(path) || Grammar::detect(path, "") == Some(Grammar::Rust) {
                        index.write().unwrap().rust_source_gap(None);
                    }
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
                if cargo_manifest(path) {
                    stats.estimated_bytes += rust_package(
                        index,
                        snapshot,
                        path,
                        data[i].as_deref(),
                        &mut targets,
                        &mut target_dirs,
                    );
                }
                if let Ok(Some(symbols)) = &result {
                    stats.estimated_bytes +=
                        symbols.estimated_bytes() + symbols.len() * 24 + path.len() * 2;
                }
                if stats.estimated_bytes > MAX_COST {
                    stats.limited = true;
                    return Ok(stats);
                }
                let symbols = match result {
                    Ok(Some(s)) => s,
                    Ok(None) => continue,
                    Err(()) => {
                        if Grammar::detect(path, "") == Some(Grammar::Rust) {
                            index.write().unwrap().rust_source_gap(data[i].as_deref());
                        }
                        stats.skipped += 1;
                        skipped_sources.push(path);
                        continue;
                    }
                };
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
        for target in targets {
            stats.estimated_bytes += index.rust_auto_target(&target);
        }
        // Check both examples/name.rs and examples/name/main.rs (likewise
        // tests, benches and src/bin). Scan once, even for nested Cargo packages.
        if !target_dirs.is_empty() {
            for path in snapshot.files().keys() {
                let Some((dir, file)) = path.rsplit_once('/') else {
                    continue;
                };
                if file.ends_with(".rs") && target_dirs.contains(dir)
                    || file == "main.rs"
                        && dir
                            .rsplit_once('/')
                            .is_some_and(|(parent, _)| target_dirs.contains(parent))
                {
                    stats.estimated_bytes += index.rust_auto_target(path);
                }
            }
        }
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

    fn rust_answer(files: &[(&str, &str)], path: &str, expected: Option<&str>) -> Vec<String> {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        for (file, src) in files {
            let name = root.path().join(file);
            fs::create_dir_all(name.parent().unwrap()).unwrap();
            fs::write(name, src).unwrap();
        }
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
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
        assert!(!stats.limited);
        assert_eq!(
            stats.skipped,
            files.iter().filter(|(_, src)| src.contains('\0')).count()
        );
        let index = index.into_inner().unwrap();
        let call = files.iter().find(|(p, _)| *p == path).unwrap().1;
        let column = call.find(".respond").unwrap() as u32 + 2;
        let link = index
            .links(path)
            .find(|l| l.span.columns[0] == column)
            .unwrap();
        let lookup = index.lookup(path, 1, column);
        if let Some(expected) = expected {
            for answer in [link.answer, lookup] {
                assert!(
                    matches!(answer, Answer::Jump { ref target, .. } if target.path == expected),
                    "{answer:?}"
                );
            }
            vec![expected.to_owned()]
        } else {
            assert!(matches!(link.answer, Answer::NameOnly), "{:?}", link.answer);
            let Answer::Matches {
                badge: Badge::BestMatches,
                targets,
                ..
            } = lookup
            else {
                panic!("{lookup:?}");
            };
            targets.into_iter().map(|t| t.path.to_owned()).collect()
        }
    }

    #[test]
    fn cargo_targets_can_change_which_crate_owns_a_module() {
        let caller = "src/caller.rs";
        for (target, expected) in [
            ("[lib]\npath='src/root.rs'", None),
            ("[[bin]]\nname='second'\npath='src/root.rs'", None),
            ("build='src/root.rs'", None),
            (
                "[[example]]\nname='tool'\npath='examples/tool.rs'",
                Some("src/lib.rs"),
            ),
        ] {
            let manifest =
                format!("[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{target}");
            rust_answer(
                &[
                    ("Cargo.toml", &manifest),
                    (
                        "src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (
                        "src/root.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                    ),
                    ("examples/tool.rs", "fn main() {}"),
                    (caller, "fn call(x: &crate::A) { x.respond(); }"),
                ],
                caller,
                expected,
            );
        }
    }

    const BINARY_MODULE: &str = "pub struct A; pub struct B; \
        impl B { pub fn respond(&self) -> bool { true } } \
        impl std::ops::Deref for A { type Target = B; fn deref(&self) -> &B { &B } } \
        pub fn check(x: &A) { let _ = x.respond(); } pub fn main() { check(&A); }";

    #[test]
    fn binary_module_can_have_a_library_only_impl() {
        for (caller, owner) in [
            ("src/bin/tool.rs", "bin::tool"),
            ("src/bin/tool/main.rs", "bin::tool::main"),
        ] {
            let lib =
                format!("pub mod bin; impl {owner}::A {{ pub fn respond(&self) -> u8 {{ 1 }} }}");
            for (settings, shared) in [
                ("".to_owned(), true),
                ("autobins=false".to_owned(), false),
                ("autobins=false\n[[bin]]\nname='tool'".to_owned(), true),
                (
                    format!("autobins=false\n[[bin]]\nname='other'\npath='{caller}'"),
                    true,
                ),
            ] {
                let manifest =
                    format!("[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{settings}");
                let mut files = vec![
                    ("Cargo.toml", manifest.as_str()),
                    ("src/lib.rs", lib.as_str()),
                    ("src/bin.rs", "pub mod tool;"),
                    (caller, BINARY_MODULE),
                ];
                if caller.ends_with("/main.rs") {
                    files.push(("src/bin/tool/mod.rs", "pub mod main;"));
                }
                for extra in [None, Some(("other/src/skip.rs", "\0"))] {
                    files.extend(extra);
                    let paths = rust_answer(&files, caller, (!shared).then_some("src/lib.rs"));
                    if shared {
                        assert_eq!(paths, ["src/lib.rs", caller]);
                    }
                }
            }
        }
    }

    #[test]
    fn a_binary_can_also_share_a_child_module_with_the_library() {
        let caller = "src/bin/tool/shared.rs";
        for (module, direct) in [
            ("pub mod shared; fn main() {}", false),
            ("fn main() {}", true),
        ] {
            let mut files = vec![
                (
                    "Cargo.toml",
                    "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                ),
                (
                    "src/lib.rs",
                    "pub mod bin; impl bin::tool::shared::A { pub fn respond(&self) -> u8 { 1 } }",
                ),
                ("src/bin.rs", "pub mod tool;"),
                ("src/bin/tool/mod.rs", "pub mod shared;"),
                ("src/bin/tool/main.rs", module),
                (caller, BINARY_MODULE),
            ];
            let paths = rust_answer(&files, caller, direct.then_some("src/lib.rs"));
            if !direct {
                assert_eq!(paths, ["src/lib.rs", caller]);
            }
            let local = BINARY_MODULE
                .replace("x: &A", "x: &B")
                .replace("check(&A)", "check(&B)");
            files.last_mut().unwrap().1 = &local;
            rust_answer(&files, caller, Some(caller));
        }
    }

    #[test]
    fn cargo_auto_targets_can_own_a_nested_src_tree() {
        for (kind, table) in [
            ("examples", "example"),
            ("tests", "test"),
            ("benches", "bench"),
        ] {
            let dir = format!("pkg/{kind}/demo/src");
            let caller = format!("{dir}/caller.rs");
            let lib = format!("{dir}/lib.rs");
            let inner = format!("pkg/{kind}/demo/Cargo.toml");
            let module_file = format!("{dir}/mod.rs");
            let other = format!("{dir}/lib/caller.rs");
            for (target, module, settings, direct) in [
                (
                    "demo/main.rs",
                    "mod src { pub mod caller; pub mod lib; }",
                    "",
                    false,
                ),
                ("demo/main.rs", "mod r#src;", "", false),
                (
                    "run.rs",
                    "mod demo { pub mod src { pub mod caller; } }",
                    "",
                    false,
                ),
                ("demo/main.rs", "mod other;", "", true),
                ("demo/main.rs", "mod src;", "off", true),
                ("demo/main.rs", "mod src;", "named", false),
            ] {
                let target = format!("pkg/{kind}/{target}");
                let mut manifest =
                    "[package]\nname='pkg'\nversion='0.1.0'\nedition='2024'".to_owned();
                if !settings.is_empty() {
                    manifest.push_str(&format!("\nauto{kind}=false"));
                }
                if settings == "named" {
                    manifest.push_str(&format!("\n[[{table}]]\nname='demo'"));
                }
                let source = format!(
                    "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {module} fn main() {{}}"
                );
                let mut files = vec![
                    ("pkg/Cargo.toml", manifest.as_str()),
                    ("pkg/src/lib.rs", ""),
                    (&target, &source),
                    (
                        &lib,
                        "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (&module_file, "pub mod caller;"),
                    (&other, "pub fn unrelated() {}"),
                    (&caller, "pub fn check(x: &crate::A) { x.respond(); }"),
                ];
                for extra in [
                    None,
                    Some((
                        inner.as_str(),
                        "[package]\nname='inner'\nversion='0.1.0'\nedition='2024'",
                    )),
                    Some(("other/src/skip.rs", "\0")),
                ] {
                    files.extend(extra);
                    let paths = rust_answer(&files, &caller, direct.then_some(&lib));
                    if !direct {
                        assert_eq!(paths, [lib.as_str(), target.as_str()]);
                    }
                }
            }
        }
    }

    #[test]
    fn repository_roots_can_own_nested_sources() {
        for root in ["lib.rs", "main.rs"] {
            for (module, direct) in [
                (
                    "pub mod demo { pub mod src { pub mod caller; pub mod lib; } }",
                    false,
                ),
                ("pub mod r#demo;", false),
                ("pub mod other;", true),
            ] {
                let src = format!(
                    "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {module} fn main() {{}}"
                );
                let lib = "demo/src/lib.rs";
                let caller = "demo/src/caller.rs";
                let paths = rust_answer(
                    &[
                        (root, &src),
                        ("demo.rs", "pub mod src { pub mod caller; pub mod lib; }"),
                        ("other.rs", ""),
                        (
                            lib,
                            "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                        ),
                        ("demo/src/lib/caller.rs", ""),
                        (caller, "pub fn check(x: crate::A) { x.respond(); }"),
                    ],
                    caller,
                    direct.then_some(lib),
                );
                if !direct {
                    assert_eq!(paths, [lib, root]);
                }
            }
        }
    }

    #[test]
    fn target_module_directories_use_normalized_identifiers() {
        for (name, dir) in [("cafe\u{301}", "café"), ("r#K", "K")] {
            let caller = format!("{dir}/src/caller.rs");
            let lib = format!("{dir}/src/lib.rs");
            let other = format!("{dir}/src/lib/caller.rs");
            let src = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} pub mod {name} {{ pub mod src {{ pub mod caller; pub mod lib; }} }} fn main() {{}}"
            );
            for root in ["build.rs", "lib.rs", "main.rs"] {
                let paths = rust_answer(
                    &[
                        (
                            "Cargo.toml",
                            "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                        ),
                        ("src/lib.rs", ""),
                        (root, &src),
                        (
                            &lib,
                            "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                        ),
                        (&other, ""),
                        (&caller, "pub fn check(x: crate::A) { x.respond(); }"),
                    ],
                    &caller,
                    None,
                );
                assert_eq!(paths, [lib.as_str(), root]);
            }
        }
    }

    #[test]
    fn build_scripts_can_own_a_nested_src_tree() {
        let caller = "demo/src/caller.rs";
        let lib = "demo/src/lib.rs";
        let package = "[package]\nname='app'\nversion='0.1.0'\nedition='2024'";
        for (settings, module, direct) in [
            (
                "",
                "mod demo { pub mod src { pub mod caller; pub mod lib; } }",
                false,
            ),
            ("", "mod demo;", false),
            ("build=true", "mod r#demo;", false),
            ("build='build.rs'", "mod demo;", false),
            ("build=false", "mod demo;", true),
            ("", "mod other;", true),
            ("", "mod other { pub mod demo {} }", true),
            (
                "",
                "macro_rules! load { () => { mod demo; } } load!();",
                false,
            ),
        ] {
            let manifest = format!("{package}\n{settings}");
            let build = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {module} fn main() {{}}"
            );
            for helper in ["demo.rs", "demo/mod.rs"] {
                let mut files = vec![
                    ("Cargo.toml", manifest.as_str()),
                    ("src/lib.rs", ""),
                    ("build.rs", &build),
                    (helper, "pub mod src { pub mod caller; pub mod lib; }"),
                    ("other.rs", ""),
                    (
                        lib,
                        "pub mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    ("demo/src/lib/caller.rs", ""),
                    (caller, "pub fn check(x: crate::A) { x.respond(); }"),
                ];
                for extra in [
                    None,
                    Some(("demo/Cargo.toml", package)),
                    Some(("other/src/skip.rs", "\0")),
                ] {
                    files.extend(extra);
                    let paths = rust_answer(&files, caller, direct.then_some(lib));
                    if !direct {
                        assert_eq!(paths, [lib, "build.rs"]);
                    }
                }
            }
        }
    }

    #[test]
    fn build_script_modules_can_share_or_displace_a_library_caller() {
        let caller = "src/caller.rs";
        for (settings, script, direct) in [
            ("", "mod src { pub mod caller; }", false),
            ("build='build.rs'", "mod src;", false),
            ("build=true", "mod r#src;", false),
            ("autolib=false", "mod src;", false),
            ("autolib=false", "", false),
            ("autolib=false\n[lib]", "", true),
            ("build=false", "mod src;", true),
            ("", "mod helpers;", true),
        ] {
            let manifest =
                format!("[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n{settings}");
            let build = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {script} fn main() {{}}"
            );
            rust_answer(
                &[
                    ("Cargo.toml", &manifest),
                    ("build.rs", &build),
                    ("helpers.rs", ""),
                    ("src/bin/app.rs", "fn main() {}"),
                    (
                        "src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    ("src/mod.rs", "pub mod caller;"),
                    (caller, "fn check(x: &crate::A) { x.respond(); }"),
                ],
                caller,
                direct.then_some("src/lib.rs"),
            );
        }
    }

    #[test]
    fn redirected_helpers_can_have_children_next_to_their_own_file() {
        let caller = "src/caller.rs";
        for (script, helper, direct) in [
            (
                r#"#[path = "setup.rs"] mod setup;"#,
                "mod src { pub mod caller; }",
                false,
            ),
            (
                r#"#[cfg_attr(all(), path = "./setup.rs")] mod other;"#,
                "mod src;",
                false,
            ),
            (
                r#"mod aux { #[path = "../setup.rs"] mod setup; }"#,
                "mod src;",
                false,
            ),
            (r#"include!("setup.rs");"#, "mod src;", false),
            ("mod setup;", "mod src { pub mod caller; }", true),
        ] {
            let build = format!(
                "pub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {script} fn main() {{}}"
            );
            rust_answer(
                &[
                    (
                        "Cargo.toml",
                        "[package]\nname='app'\nversion='0.1.0'\nedition='2024'",
                    ),
                    ("build.rs", &build),
                    ("setup.rs", helper),
                    ("setup/src/caller.rs", ""),
                    ("aux/placeholder.rs", ""),
                    (
                        "src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    ("src/mod.rs", "pub mod caller;"),
                    (caller, "fn check(x: &crate::A) { x.respond(); }"),
                ],
                caller,
                direct.then_some("src/lib.rs"),
            );
        }
    }

    #[test]
    fn a_dependency_key_alone_cannot_identify_the_imported_library() {
        let caller = "app/src/lib.rs";
        for (key, first_name, second_name, direct) in [
            ("support={path='../support'}", "different", "support", false),
            (
                "support={path='../support',optional=true}",
                "support",
                "support",
                false,
            ),
            ("support={path='../support'}", "support", "different", true),
            (
                "support={path='../support',package='support'}",
                "renamed",
                "different",
                true,
            ),
        ] {
            let manifest = |package: &str, name: &str| {
                format!(
                    "[package]\nname='{package}'\nversion='0.1.0'\nedition='2024'\n[lib]\nname='{name}'"
                )
            };
            let first = manifest("support", first_name);
            let second = manifest("other", second_name);
            let app = format!(
                "[package]\nname='app'\nversion='0.1.0'\nedition='2024'\n[dependencies]\n{key}\nother={{path='../other'}}"
            );
            for gap in ["", "// \0\n"] {
                let consuming = format!(
                    "{gap}pub trait U: Sized {{ fn respond(self) -> bool {{ true }} }} pub use U as T;"
                );
                rust_answer(
                    &[
                        ("app/Cargo.toml", &app),
                        (
                            caller,
                            "use support::T; struct A; impl A { fn respond(&self) {} } impl T for A {} fn f(x: A) { x.respond(); }",
                        ),
                        ("support/Cargo.toml", &first),
                        ("support/src/lib.rs", "pub trait T { fn respond(&self) {} }"),
                        ("other/Cargo.toml", &second),
                        ("other/src/lib.rs", &consuming),
                    ],
                    caller,
                    direct.then_some(caller),
                );
            }
        }
    }

    #[test]
    fn a_bare_use_in_a_child_needs_evidence_of_its_edition() {
        let caller = "src/child.rs";
        for edition in ["2015", "2018", "2021", "2024"] {
            let manifest = format!("[package]\nname='app'\nversion='0.1.0'\nedition='{edition}'");
            rust_answer(
                &[
                    ("Cargo.toml", &manifest),
                    ("src/lib.rs", "mod model; mod child;"),
                    (
                        "src/model.rs",
                        "pub struct A; impl A { pub fn respond(&self) -> bool { true } }",
                    ),
                    (
                        "src/child/model.rs",
                        "pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (
                        caller,
                        "mod model; use model::A; fn call(x: &A) { x.respond(); }",
                    ),
                ],
                caller,
                (edition != "2015").then_some("src/child/model.rs"),
            );
        }
    }

    #[test]
    fn an_unrelated_directory_cannot_rule_out_an_imported_trait() {
        let caller = "app/src/child.rs";
        for (edition, dependency, expected) in [
            ("2024", "support={path='../support'}", Some(caller)),
            (
                "2024",
                "support={path='../earlier',package='earlier'}",
                None,
            ),
            ("2024", "support='1'", None),
            ("2015", "earlier={path='../earlier'}", None),
        ] {
            let manifest = format!(
                "[package]\nname='app'\nversion='0.1.0'\nedition='{edition}'\n[dependencies]\n{dependency}"
            );
            let root = if edition == "2015" {
                "extern crate earlier; mod support { pub use earlier::T; } mod child;"
            } else {
                "mod child;"
            };
            rust_answer(
                &[
                    ("app/Cargo.toml", &manifest),
                    ("app/src/lib.rs", root),
                    (
                        caller,
                        "use support::T; struct A; impl A { fn respond(&self) {} } impl T for A {} fn f(x: A) { x.respond(); }",
                    ),
                    (
                        "support/Cargo.toml",
                        "[package]\nname='support'\nversion='0.1.0'",
                    ),
                    ("support/src/lib.rs", "pub trait T { fn respond(&self) {} }"),
                    (
                        "earlier/src/lib.rs",
                        "// skipped \0\npub trait T: Sized { fn respond(self) {} }",
                    ),
                ],
                caller,
                expected,
            );
        }
    }

    #[test]
    fn a_skipped_source_can_still_attach_a_file_from_another_crate() {
        let caller = "app/src/caller.rs";
        for redirect in [
            "",
            "#[path = \"../../app/src/caller.rs\"] mod caller;",
            "include!(\"../../app/src/caller.rs\");",
        ] {
            let other = format!(
                "// skipped \0\npub struct A; impl A {{ pub fn respond(&self) -> bool {{ true }} }} {redirect}"
            );
            rust_answer(
                &[
                    (
                        "app/src/lib.rs",
                        "mod caller; pub struct A; impl A { pub fn respond(&self) -> u8 { 1 } }",
                    ),
                    (caller, "fn call(x: &crate::A) { x.respond(); }"),
                    ("support/src/lib.rs", &other),
                ],
                caller,
                redirect.is_empty().then_some("app/src/lib.rs"),
            );
        }
    }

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
