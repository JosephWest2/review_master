//! What is in the directory of indexes, and which of them can go.
use super::*;
use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;
use std::time::SystemTime;

pub(super) fn files(directory: &Path) -> impl Iterator<Item = PathBuf> {
    project_files(&directory.join("scip"))
        .into_iter()
        .flat_map(|p| match p.extension() {
            Some(e) if e == "projects" => project_files(&p),
            _ => vec![p],
        })
        .filter(|p| p.extension().is_some_and(|s| s == "sqlite"))
}

pub(super) fn open(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// The repository and the tree that an index is for. Its file name is made from
/// both, so they never change and each file is opened for them once.
pub(super) fn origin(path: &Path) -> Option<(String, String)> {
    type Origins = Mutex<HashMap<PathBuf, (String, String)>>;
    static KNOWN: LazyLock<Origins> = LazyLock::new(Default::default);
    if let Some(known) = KNOWN.lock().unwrap().get(path) {
        return Some(known.clone());
    }
    let sql = "SELECT repo,json_extract(report,'$.tree') FROM publication";
    let read = open(path).and_then(|c| c.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?))));
    let origin: (String, String) = read.ok()?;
    KNOWN.lock().unwrap().insert(path.into(), origin.clone());
    Some(origin)
}

/// How many indexes a repository has, and their bytes.
pub(crate) fn size(directory: &Path, repo: &str) -> (usize, u64) {
    files(directory)
        .filter(|path| origin(path).is_some_and(|(r, _)| r == repo))
        .filter_map(|path| Some(fs::metadata(path).ok()?.len()))
        .fold((0, 0), |(count, bytes), len| (count + 1, bytes + len))
}

// Only discover repository names here. The current snapshot chooses the index.
pub(crate) fn repositories(directory: &Path) -> BTreeSet<String> {
    files(directory)
        .filter_map(|path| {
            let conn = open(&path).ok()?;
            conn.query_row("SELECT repo FROM publication", [], |r| r.get(0))
                .or_else(|_| conn.query_row("SELECT repo FROM inputs", [], |r| r.get(0)))
                .ok()
        })
        .collect()
}

/// The builds whose indexes are here, for any state of the code, the last first.
pub(crate) fn builds(directory: &Path, repo: &str) -> Vec<Built> {
    let read = |path: PathBuf| {
        let sql = "SELECT build FROM inputs WHERE repo=?";
        let built: String = open(&path)
            .ok()?
            .query_row(sql, [repo], |r| r.get(0))
            .ok()?;
        let mut built: Built = serde_json::from_str(&built).ok()?;
        if built.project.is_empty() {
            built.project = ".".into();
        }
        Some(built)
    };
    let mut all: Vec<_> = files(directory).filter_map(read).collect();
    all.sort_by_key(|b| std::cmp::Reverse(b.id));
    all
}

/// Their languages and projects.
pub(crate) fn built(directory: &Path, repo: &str) -> Vec<(String, String)> {
    let all = builds(directory, repo).into_iter();
    all.map(|b| (b.language, b.project)).collect()
}

/// Removes the indexes of trees that are not in `shown`: those built for changes
/// that were never committed as they were, unless a page read them `lately`, and
/// of the others, which are of commits, all but those of the `newest` trees. A
/// reader who follows the commits of an agent reads each of them.
///
/// A file counts as never committed only when its name proves this: it was built
/// in this repository with a commit of `visited` checked out, on a tree that none
/// of them has. Every index attached by hand stays. The caller lets no import run
/// meanwhile. A reader keeps what it has open.
pub(crate) fn remove_unused(
    directory: &Path,
    scope: &str,
    [shown, lately]: [&HashSet<String>; 2],
    visited: &BTreeSet<(String, String)>,
    newest: usize,
) {
    let mut commits: HashMap<String, (SystemTime, Vec<PathBuf>)> = HashMap::new();
    let committed: HashSet<_> = visited.iter().map(|(_, tree)| tree).collect();
    for path in files(directory) {
        // Only a build records its inputs.
        let tree = open(&path).and_then(|conn| {
            let own = "SELECT tree FROM inputs WHERE repo=?";
            conn.query_row(own, [scope], |r| r.get::<_, String>(0))
        });
        let Some(tree) = tree.ok().filter(|t| !shown.contains(t)) else {
            continue;
        };
        let projects = path
            .parent()
            .filter(|p| p.extension().is_some_and(|e| e == "projects"));
        let stem = projects.unwrap_or(&path).file_name();
        let stem = stem
            .and_then(|n| n.to_str())
            .and_then(|n| n.split('.').next());
        let mut built = visited.iter().map(|(commit, _)| name(scope, commit, &tree));
        if !committed.contains(&tree) && built.any(|name| stem == Some(&name)) {
            if !lately.contains(&tree) {
                remove(directory, &path);
            }
        } else if let Ok(written) = fs::metadata(&path).and_then(|m| m.modified()) {
            let (last, paths) = commits.entry(tree).or_insert((written, vec![]));
            *last = written.max(*last);
            paths.push(path);
        }
    }
    let mut commits: Vec<_> = commits.into_values().collect();
    commits.sort_by_key(|(written, _)| std::cmp::Reverse(*written));
    for path in commits.iter().skip(newest).flat_map(|(_, paths)| paths) {
        remove(directory, path);
    }
}

/// The others can go even if this one cannot. Whether that is news for the log:
/// each build tries again.
pub(super) fn remove(directory: &Path, path: &Path) -> bool {
    static STUCK: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let news = match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            let news = STUCK.lock().unwrap().insert(path.into());
            if news {
                let name = path.strip_prefix(directory).unwrap_or(path).display();
                eprintln!("Cannot remove {name}, an index that nothing uses: {e}");
            }
            news
        }
        _ => false,
    };
    let projects = path.parent().filter(|p| p.extension().is_some());
    if let Some(projects) = projects {
        // Fails while it holds the index of another project.
        let _ = fs::remove_dir(projects);
    }
    news
}
