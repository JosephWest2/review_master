//! What is in the directory of indexes, and which of them can go.
use super::*;
use std::collections::{BTreeSet, HashSet};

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

/// Removes the indexes built for changes that were never committed as they were
/// and that nothing shows any more. `shown` holds the trees to keep.
///
/// A file goes only when its name proves this: it was built in this repository
/// with a commit of `visited` checked out, on a tree that none of them has.
/// Whatever is in doubt stays, and so does every index attached by hand. The
/// caller lets no import run meanwhile. A reader keeps what it has open.
pub(crate) fn remove_unused(
    directory: &Path,
    scope: &str,
    shown: &HashSet<String>,
    visited: &BTreeSet<(String, String)>,
) -> std::io::Result<()> {
    let committed: HashSet<_> = visited.iter().map(|(_, tree)| tree).collect();
    for path in files(directory) {
        // Only a build records its inputs.
        let tree = open(&path).and_then(|conn| {
            let own = "SELECT tree FROM inputs WHERE repo=?";
            conn.query_row(own, [scope], |r| r.get::<_, String>(0))
        });
        let Some(tree) = tree
            .ok()
            .filter(|t| !shown.contains(t) && !committed.contains(t))
        else {
            continue;
        };
        let projects = path
            .parent()
            .filter(|p| p.extension().is_some_and(|e| e == "projects"));
        let stem = projects.unwrap_or(&path).file_name();
        let stem = stem
            .and_then(|n| n.to_str())
            .and_then(|n| n.split('.').next());
        if visited
            .iter()
            .any(|(commit, _)| stem == Some(&name(scope, commit, &tree)))
        {
            fs::remove_file(&path)?;
            if let Some(projects) = projects {
                // Fails while it holds the index of another project.
                let _ = fs::remove_dir(projects);
            }
        }
    }
    Ok(())
}
