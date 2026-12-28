use super::*;
use regex::{Regex, RegexBuilder};
use rvw_git::{Entry, Snapshot, Status};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filter {
    include: String,
    exclude: String,
    changed_only: bool,
    /// Also name the changed files on either side of this one.
    beside: Option<String>,
    offset: usize,
    limit: Option<usize>,
}

pub(super) fn pattern(field: &str, s: &str) -> Result<Option<Regex>> {
    if s.is_empty() {
        return Ok(None);
    }
    if s.len() > 4096 {
        return Err(invalid(format!("{field} is too long")));
    }
    RegexBuilder::new(s)
        .size_limit(1 << 20)
        .build()
        .map(Some)
        .map_err(|e| invalid(format!("{field}: {e}")))
}

#[derive(Serialize)]
struct File<'a> {
    path: &'a str,
    previous: Option<&'a str>,
    status: Option<Status>,
    before: Option<&'a Entry>,
    after: Option<&'a Entry>,
    items: Vec<&'a str>,
}

/// What a window opens when nothing else says so: the first changed file. When none
/// has changed, the README of the root, else the first file there, else the first
/// one. The order is that of the tree.
#[derive(Serialize)]
struct First<'a> {
    path: &'a str,
    changed: bool,
}

fn rank(path: &str, changed: bool) -> u8 {
    let name = path.to_ascii_lowercase();
    match name.split_once('.') {
        _ if changed => 0,
        Some(("readme", "md")) => 1,
        None if name == "readme" => 2,
        Some(("readme", extension)) if !extension.contains(['.', '/']) => 2,
        _ if !name.contains('/') => 3,
        _ => 4,
    }
}

/// The changed files before and after one, for a reader without a list.
#[derive(Serialize)]
struct Beside<'a> {
    changed: bool,
    previous: Option<&'a str>,
    next: Option<&'a str>,
}

/// A symlink does not open.
fn opens(view: &Comparison<'_>, path: &str) -> bool {
    let (before, after) = view.entries(path);
    after.or(before).is_some_and(|entry| entry.mode != 0o120000)
}

fn omitted(s: Option<&Snapshot>) -> Value {
    json!({"count":s.map_or(0,Snapshot::omitted_count),"paths":s.map_or(&[][..],Snapshot::omitted)})
}

pub(super) fn page(view: &Comparison<'_>, revision: &Revision, filter: Filter) -> Result<Vec<u8>> {
    let limit = filter.limit.unwrap_or(1024);
    if !(1..=4096).contains(&limit) {
        return Err(invalid("Use 1 to 4096 files per page"));
    }
    let include = pattern("include", &filter.include)?;
    let exclude = pattern("exclude", &filter.exclude)?;
    let mut items: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for item in &revision.items {
        if let Some(path) = item.target["path"].as_str() {
            items
                .entry(view.canonical(path))
                .or_default()
                .push(&item.id);
        }
    }
    let changes = view.changed_paths();
    let touched = items
        .iter()
        .filter(|(path, _)| changes.is_some_and(|c| c.contains_key(**path)))
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    let mut paths = BTreeSet::new();
    if !filter.changed_only || changes.is_none() {
        paths.extend(view.at.files().keys());
    }
    if let Some(changes) = changes {
        paths.extend(changes.keys());
    }
    let mut files = vec![];
    let mut first: Option<(u8, First)> = None;
    let mut total = 0;
    // The unfiltered tree contains the head plus base-only deletions.
    // Renames already appear at the new path. Count before path matching,
    // including when the caller asked for changed paths only.
    let mut unfiltered_total = view.at.files().len();
    let mut path_bytes = 0;
    for path in paths {
        let change = changes.and_then(|c| c.get(path));
        if change.is_some_and(|c| c.status == Status::Deleted) {
            unfiltered_total += 1;
        }
        let previous = change.and_then(|c| c.previous.as_deref());
        let matches = |re: &Regex| re.is_match(path) || previous.is_some_and(|p| re.is_match(p));
        if include.as_ref().is_some_and(|re| !matches(re)) || exclude.as_ref().is_some_and(matches)
        {
            continue;
        }
        let changed = change.is_some();
        let rank = rank(path, changed);
        if first.as_ref().is_none_or(|(best, _)| rank < *best) && opens(view, path) {
            first = Some((rank, First { path, changed }));
        }
        if total >= filter.offset && files.len() < limit && path_bytes < 256 * 1024 {
            path_bytes += path.len() + previous.map_or(0, str::len);
            let (before, after) = view.entries(path);
            files.push(File {
                path,
                previous,
                status: change.map(|c| c.status),
                before,
                after,
                items: items.remove(path.as_str()).unwrap_or_default(),
            });
        }
        total += 1;
    }
    let beside = filter
        .beside
        .as_deref()
        .zip(changes)
        .map(|(path, changes)| {
            let path = view.canonical(path);
            let opens = |path: &&String| opens(view, path);
            let before = changes.range::<str, _>((Bound::Unbounded, Bound::Excluded(path)));
            let after = changes.range::<str, _>((Bound::Excluded(path), Bound::Unbounded));
            Beside {
                changed: changes.contains_key(path),
                previous: before.rev().map(|c| c.0).find(opens).map(String::as_str),
                next: after.map(|c| c.0).find(opens).map(String::as_str),
            }
        });
    let offset = filter.offset.min(total);
    let next = offset + files.len();
    #[derive(Serialize)]
    struct Page<'a> {
        comparison: bool,
        offset: usize,
        next: Option<usize>,
        total: usize,
        unfiltered_total: usize,
        files: Vec<File<'a>>,
        first: Option<First<'a>>,
        beside: Option<Beside<'a>>,
        /// The reading list's entries for changed files.
        touched: Vec<&'a str>,
        omitted: Value,
        maybe_changed: Value,
        notices: &'a [rvw_git::Notice],
    }
    let shots = std::iter::once(view.at).chain(view.base);
    let uncertain: BTreeSet<_> = shots.flat_map(Snapshot::uncertain).collect();
    json(Page {
        comparison: changes.is_some(),
        offset,
        next: (next < total).then_some(next),
        total,
        unfiltered_total,
        files,
        first: first.map(|(_, first)| first),
        beside,
        touched,
        omitted: json!({"head":omitted(Some(view.at)),"base":omitted(view.base)}),
        maybe_changed: json!({"count":uncertain.len(),"paths":uncertain.iter().take(32).collect::<Vec<_>>()}),
        notices: &view.notices,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_project_opens_on_its_readme() {
        let mut paths = [
            ".github/README.md",
            ".github/logo.svg",
            "README",
            "README.de.md",
            "Readme.md",
            "a.rs",
            "docs/readme.md",
        ];
        paths.sort_by_key(|path| super::rank(path, *path == "docs/readme.md"));
        assert_eq!(
            paths[..5],
            [
                "docs/readme.md",
                "Readme.md",
                "README",
                "README.de.md",
                "a.rs"
            ]
        );
    }
}
