use super::*;
use regex::{Regex, RegexBuilder};
use rvw_git::{Entry, Snapshot, Status};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filter {
    include: String,
    exclude: String,
    changed_only: bool,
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

/// What a window opens when nothing else says so: the first changed file, or the
/// first one when none has changed. The order is that of the tree.
#[derive(Serialize)]
struct First<'a> {
    path: &'a str,
    changed: bool,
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
    let mut paths = BTreeSet::new();
    if !filter.changed_only || changes.is_none() {
        paths.extend(view.at.files().keys());
    }
    if let Some(changes) = changes {
        paths.extend(changes.keys());
    }
    let mut files = vec![];
    let mut first: Option<First> = None;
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
        if first.is_none() || change.is_some() && first.as_ref().is_some_and(|f| !f.changed) {
            let (before, after) = view.entries(path);
            // A symlink does not open.
            if after.or(before).is_some_and(|entry| entry.mode != 0o120000) {
                first = Some(First {
                    path,
                    changed: change.is_some(),
                });
            }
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
        first,
        omitted: json!({"head":omitted(Some(view.at)),"base":omitted(view.base)}),
        maybe_changed: json!({"count":uncertain.len(),"paths":uncertain.iter().take(32).collect::<Vec<_>>()}),
        notices: &view.notices,
    })
}
