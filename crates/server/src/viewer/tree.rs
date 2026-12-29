use super::*;
use regex::{Regex, RegexBuilder};
use rvw_git::{Entry, Snapshot, Status};
use serde_json::json;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filter {
    include: Paths,
    exclude: Paths,
    changed_only: bool,
    offset: usize,
    /// Instead of an offset, a page with this path in the middle, or where it
    /// would be. It is for pages without a pattern.
    around: Option<String>,
    limit: Option<usize>,
    /// Instead of the order of the paths.
    folders_first: bool,
    /// All files that open, by path and status only, for a window that finds one
    /// by its name.
    names: bool,
    /// With more files than fit one page, and without a pattern, what is directly in
    /// these folders. The root is "".
    folders: Option<Vec<String>>,
    /// Only these of the files, as a search found them.
    paths: Option<Vec<String>>,
}

/// A regular expression, or file patterns as the search of an editor has them.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Paths {
    Expression(String),
    Files(Vec<String>),
}
impl Default for Paths {
    fn default() -> Self {
        Self::Files(vec![])
    }
}

/// `*.yaml`, `docs/` and `playground` match at any depth, and a folder matches all
/// in it. A pattern that starts with `./` or `/` begins at the top.
fn files(pattern: &str) -> Option<String> {
    let pattern = pattern.trim().replace("//", "/");
    let path = pattern.strip_prefix('.').filter(|p| p.starts_with('/'));
    let path = path.unwrap_or(&pattern);
    let (start, path) = match path.strip_prefix('/') {
        Some(rest) => ("^", rest),
        None => ("^(?:.*/)?", path),
    };
    let (path, end) = match path.strip_suffix('/') {
        Some(folder) => (folder, "/"),
        None => (path, "(?:/|$)"),
    };
    let mut result = start.to_owned();
    let mut rest = path;
    let mut choice = false;
    while let Some(c) = rest.chars().next() {
        let (taken, text) = match c {
            '*' if rest.starts_with("**/") => (3, "(?:.*/)?".into()),
            '*' if rest.starts_with("**") => (2, ".*".into()),
            '*' => (1, "[^/]*".into()),
            '?' => (1, "[^/]".into()),
            '{' if !choice && rest.contains('}') => {
                choice = true;
                (1, "(?:".into())
            }
            ',' if choice => (1, "|".into()),
            '}' if choice => {
                choice = false;
                (1, ")".into())
            }
            _ => (c.len_utf8(), regex::escape(c.encode_utf8(&mut [0; 4]))),
        };
        result += &text;
        rest = &rest[taken..];
    }
    (!path.is_empty()).then(|| result + end)
}

pub(super) fn pattern(field: &str, paths: &Paths) -> Result<Option<Regex>> {
    let expression = match paths {
        Paths::Expression(s) => s.clone(),
        Paths::Files(all) => {
            let all: Vec<_> = all.iter().filter_map(|p| files(p)).collect();
            all.join("|")
        }
    };
    if expression.is_empty() {
        return Ok(None);
    }
    if expression.len() > 4096 {
        return Err(invalid(format!("{field} is too long")));
    }
    RegexBuilder::new(&expression)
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

#[derive(Serialize)]
#[serde(untagged)]
enum Row<'a> {
    File(File<'a>),
    /// With the number of changed files in it, and of all with the deleted ones.
    Folder {
        folder: String,
        count: usize,
        files: usize,
    },
}

/// The files of a comparison. The new ones, and those that are gone.
struct Files<'a> {
    view: &'a Comparison<'a>,
    changes: Option<&'a BTreeMap<String, rvw_git::Change>>,
    deleted: BTreeSet<&'a String>,
    items: BTreeMap<&'a str, Vec<&'a str>>,
}

impl<'a> Files<'a> {
    fn file(&mut self, path: &'a str) -> File<'a> {
        let change = self.changes.and_then(|c| c.get(path));
        let (before, after) = self.view.entries(path);
        File {
            path,
            previous: change.and_then(|c| c.previous.as_deref()),
            status: change.map(|c| c.status),
            before,
            after,
            items: self.items.remove(path).unwrap_or_default(),
        }
    }
    fn gone(&self, folder: &str) -> impl Iterator<Item = &'a String> {
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let below = self.deleted.range::<String, _>(&prefix..).copied();
        below.take_while(move |path| path.starts_with(&prefix))
    }
    /// What is directly in a folder, in the order of the paths in it. Folders have a
    /// slash at the end.
    fn inside(&self, folder: &str) -> BTreeMap<String, Option<&'a str>> {
        let start = if folder.is_empty() {
            0
        } else {
            folder.len() + 1
        };
        let present = self.view.at.files().children(folder);
        let present = present.map(|child| match child.file {
            Some(_) => (child.path.to_owned(), Some(child.path)),
            None => (format!("{}/", child.path), None),
        });
        let gone = self.gone(folder).map(|path| match path[start..].find('/') {
            Some(end) => (path[..=start + end].to_owned(), None),
            None => (path.clone(), Some(path.as_str())),
        });
        present.chain(gone).collect()
    }
    /// The rows of these folders. A folder that has only one other is shown with it as one
    /// row, so that one comes too.
    fn folders(&mut self, mut asked: Vec<String>) -> BTreeMap<String, Vec<Row<'a>>> {
        let mut all = BTreeMap::new();
        let alone = |files: &Self, folder: &str| {
            let below = files.view.at.files().children(folder).take(2);
            let below: Vec<_> = below.map(|c| c.file.is_none()).collect();
            below == [true] && files.gone(folder).next().is_none()
        };
        while let Some(folder) = asked.pop() {
            if all.contains_key(&folder) {
                continue;
            }
            let mut rows = vec![];
            for (path, file) in self.inside(&folder) {
                rows.push(match file {
                    Some(path) => Row::File(self.file(path)),
                    None => {
                        let end = format!("{}0", path.trim_end_matches('/'));
                        let changed =
                            |c: &BTreeMap<String, _>| c.range(path.clone()..end.clone()).count();
                        let count = self.changes.map_or(0, changed);
                        let folder = path.trim_end_matches('/').to_owned();
                        let files =
                            self.view.at.files().count(&path, &end) + self.gone(&folder).count();
                        if alone(self, &folder) {
                            asked.push(folder.clone());
                        }
                        Row::Folder {
                            folder,
                            count,
                            files,
                        }
                    }
                });
            }
            all.insert(folder, rows);
        }
        all
    }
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

/// The one of these to open first, unless that takes more than they have: a README can
/// be a link.
pub(super) fn first<'a>(at: &'a Snapshot, root: bool) -> Option<&'a String> {
    let order = |path: &str| if root { rank(path, false) } else { 0 };
    let (path, entry) = at.files().iter().min_by_key(|(path, _)| order(path))?;
    matches!(entry.mode, 0o100644 | 0o100755).then_some(path)
}

/// A symlink does not open, nor does a file that was one.
fn opens(view: &Comparison<'_>, path: &str) -> bool {
    let (before, after) = view.entries(path);
    before.into_iter().chain(after).all(|e| e.mode != 0o120000)
}

/// The file that a link in the root names.
fn named<'a>(reader: &Reader, view: &Comparison<'a>, link: &str) -> Option<&'a str> {
    let text = reader.link_texts(view.at, &[link]).ok()?.pop()??;
    let path = std::str::from_utf8(&text).ok()?;
    let (path, _) = view
        .at
        .files()
        .get_key_value(path.strip_prefix("./").unwrap_or(path))?;
    opens(view, path).then_some(path)
}

fn names(view: &Comparison<'_>) -> Result<Vec<u8>> {
    #[derive(Serialize)]
    struct Name<'a> {
        path: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<Status>,
    }
    let changes = view.changed_paths();
    let files = view.at.files().iter().filter(|(_, e)| e.mode != 0o120000);
    let files = files.map(|(path, _)| Name {
        path,
        status: changes.and_then(|c| c.get(path)).map(|c| c.status),
    });
    let deleted = changes
        .into_iter()
        .flatten()
        .filter(|(path, change)| change.status == Status::Deleted && opens(view, path));
    let files = files.chain(deleted.map(|(path, change)| Name {
        path,
        status: Some(change.status),
    }));
    json(BTreeMap::from([("files", files.collect::<Vec<_>>())]))
}

/// A folder comes before the files beside it. Otherwise it is the order of the paths.
fn folders_first(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let same = x.iter().zip(y).take_while(|(x, y)| x == y).count();
    let name = x[..same]
        .iter()
        .rposition(|c| *c == b'/')
        .map_or(0, |i| i + 1);
    let folder = |path: &[u8]| path[name..].contains(&b'/');
    folder(y).cmp(&folder(x)).then_with(|| a.cmp(b))
}

fn omitted(s: Option<&Snapshot>) -> Value {
    json!({"count":s.map_or(0,Snapshot::omitted_count),"paths":s.map_or(&[][..],Snapshot::omitted)})
}

pub(super) fn page(
    reader: &Reader,
    view: &Comparison<'_>,
    revision: &Revision,
    filter: Filter,
) -> Result<Vec<u8>> {
    if filter.names {
        return names(view);
    }
    let limit = filter.limit.unwrap_or(1024);
    if !(1..=16384).contains(&limit) {
        return Err(invalid("Use 1 to 16384 files per page"));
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
    let gone = changes.into_iter().flatten();
    let gone = gone.filter(|(_, change)| change.status == Status::Deleted);
    let mut listed = Files {
        view,
        changes,
        deleted: gone.map(|(path, _)| path).collect(),
        items,
    };
    // Renames already appear at the new path. Count before path matching, including when
    // the caller asked for changed paths only.
    let unfiltered_total = view.at.files().len() + listed.deleted.len();
    let every = !filter.changed_only || changes.is_none();
    let plain = every && include.is_none() && exclude.is_none();
    let folders = filter.folders.filter(|_| plain && unfiltered_total > limit);
    let mut paths = BTreeSet::new();
    if folders.is_some() {
        // Enough to choose the first one from.
        paths.extend(changes.into_iter().flatten().map(|(path, _)| path));
        let top = view.at.files().children("").filter(|c| c.file.is_some());
        let top = top.filter_map(|c| view.at.files().get_key_value(c.path));
        paths.extend(top.map(|(path, _)| path));
        let mut any = view.at.files().keys();
        paths.extend(any.find(|path| opens(view, path)));
    } else if let Some(asked) = &filter.paths {
        let changed = |path: &str| Some(changes?.get_key_value(path)?.0);
        let there = |path: &str| Some(view.at.files().get_key_value(path)?.0);
        let changed = |path: &String| changed(path).or_else(|| there(path).filter(|_| every));
        paths.extend(asked.iter().filter_map(changed));
    } else if every {
        paths.extend(view.at.files().keys());
        paths.extend(&listed.deleted);
    } else if let Some(changes) = changes {
        paths.extend(changes.keys());
    }
    let order = if filter.folders_first {
        folders_first
    } else {
        |a: &str, b: &str| a.cmp(b)
    };
    let mut paths: Vec<&String> = paths.into_iter().collect();
    if filter.folders_first {
        paths.sort_by(|a, b| order(a, b));
    }
    let (start, position) = filter
        .around
        .as_deref()
        .map_or((filter.offset, None), |path| {
            let mut bytes = 0;
            let path = view.canonical(path).to_owned();
            let position = paths.partition_point(|p| order(p, &path).is_lt());
            let near = paths[..position].iter().rev().take(limit / 2);
            // The page ends early with very long paths. This one has to be on it.
            let near = near.take_while(|path| {
                bytes += path.len();
                bytes < 64 * 1024
            });
            let near = near.count();
            (position - near, Some(position))
        });
    let mut files = vec![];
    let mut first: Option<(u8, First)> = None;
    let mut total = 0;
    let mut path_bytes = 0;
    for path in paths {
        let change = changes.and_then(|c| c.get(path));
        let previous = change.and_then(|c| c.previous.as_deref());
        let matches = |re: &Regex| re.is_match(path) || previous.is_some_and(|p| re.is_match(p));
        if include.as_ref().is_some_and(|re| !matches(re)) || exclude.as_ref().is_some_and(matches)
        {
            continue;
        }
        let changed = change.is_some();
        let rank = rank(path, changed);
        if first.as_ref().is_none_or(|(best, _)| rank < *best) {
            // A README is often a link to the one in another folder.
            let opened = if opens(view, path) {
                Some(path.as_str())
            } else if matches!(rank, 1 | 2) && start == 0 {
                named(reader, view, path)
            } else {
                None
            };
            if let Some(path) = opened {
                first = Some((rank, First { path, changed }));
            }
        }
        if folders.is_none() && total >= start && files.len() < limit && path_bytes < 1 << 20 {
            path_bytes += path.len() + previous.map_or(0, str::len);
            files.push(listed.file(path));
        }
        total += 1;
    }
    if folders.is_some() {
        total = unfiltered_total;
    }
    let offset = start.min(total);
    let next = offset + files.len();
    let more = next < total && folders.is_none();
    #[derive(Serialize)]
    struct Page<'a> {
        comparison: bool,
        offset: usize,
        /// Where the path that was asked for is in the list, or would be.
        position: Option<usize>,
        next: Option<usize>,
        total: usize,
        unfiltered_total: usize,
        files: Vec<File<'a>>,
        /// Instead of the files.
        #[serde(skip_serializing_if = "Option::is_none")]
        folders: Option<BTreeMap<String, Vec<Row<'a>>>>,
        first: Option<First<'a>>,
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
        position,
        next: more.then_some(next),
        total,
        unfiltered_total,
        files,
        folders: folders.map(|asked| listed.folders(asked)),
        first: first.map(|(_, first)| first),
        touched,
        omitted: json!({"head":omitted(Some(view.at)),"base":omitted(view.base)}),
        maybe_changed: json!({"count":uncertain.len(),"paths":uncertain.iter().take(32).collect::<Vec<_>>()}),
        notices: &view.notices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_patterns_are_read_as_in_the_search_of_an_editor() {
        let paths = [
            "a.yaml",
            "docs/a.yml",
            "docs/deep/b.yaml",
            "lib/docs/c.rs",
            "lib/docs.rs",
            "playground/x.ts",
            "playgrounds/x.ts",
            "app/[id]/page+.tsx",
        ];
        for (patterns, expected) in [
            (&["*.yaml"][..], &[0, 2][..]),
            (&["docs/"], &[1, 2, 3]),
            (&["./docs"], &[1, 2]),
            (&["/docs/*.yml"], &[1]),
            (&["playground", " lib/docs "], &[3, 5]),
            (&["*.{yaml,yml}"], &[0, 1, 2]),
            (&["docs/**/*.yaml"], &[2]),
            (&["docs/**"], &[1, 2, 3]),
            (&["play*/?.ts"], &[5, 6]),
            (&["[id]/page+.tsx"], &[7]),
            (&["yaml"], &[]),
            (&["*.{yaml"], &[]),
        ] {
            let all = Paths::Files(patterns.iter().map(|p| p.to_string()).collect());
            let re = pattern("include", &all).unwrap().unwrap();
            let found: Vec<_> = (0..paths.len())
                .filter(|i| re.is_match(paths[*i]))
                .collect();
            assert_eq!(found, expected, "{patterns:?}");
        }
        for none in [vec![], vec!["".into(), " / ".into()]] {
            assert!(pattern("include", &Paths::Files(none)).unwrap().is_none());
        }
    }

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

    #[tokio::test]
    async fn folders_can_come_before_files() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        for path in ["a.rs", "b/x/one", "b/two", "b.d/three", "c", "d/four"] {
            let path = repo.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let api = crate::Api::open(root.path(), 0, "a".repeat(64)).await;
        let api = api.unwrap();
        let shot = api.explore(json!({"repo":repo})).await.unwrap();
        let order = ["b.d/three", "b/x/one", "b/two", "d/four", "a.rs", "c"];
        for (at, around) in order.iter().enumerate() {
            let page = json!({"exploration_id":shot["exploration_id"],"around":around,"folders_first":true});
            let page = api.viewer_request("file_tree", page).await.unwrap();
            let page = axum::body::to_bytes(page.into_body(), 1 << 20).await;
            let page: Value = serde_json::from_slice(&page.unwrap()).unwrap();
            let paths = page["files"].as_array().unwrap().iter();
            let paths: Vec<_> = paths.map(|f| f["path"].as_str().unwrap()).collect();
            assert_eq!(paths, order);
            assert_eq!(page["position"], at);
        }
        api.shutdown().await;
    }

    #[tokio::test]
    async fn a_page_can_begin_around_a_file() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        for i in 0..10 {
            std::fs::write(repo.join(format!("f{i}")), "").unwrap();
        }
        let api = crate::Api::open(root.path(), 0, "a".repeat(64)).await;
        let api = api.unwrap();
        let shot = api.explore(json!({"repo":repo})).await.unwrap();
        for (around, position, first, last) in [
            ("f5", 5, 3, 6),
            // It is not there, and would be after f5.
            ("f5x", 6, 4, 7),
            ("f0", 0, 0, 3),
            ("g", 10, 8, 9),
        ] {
            let page = json!({"exploration_id":shot["exploration_id"],"around":around,"limit":4});
            let page = api.viewer_request("file_tree", page).await.unwrap();
            let page = axum::body::to_bytes(page.into_body(), 1 << 20).await;
            let page: Value = serde_json::from_slice(&page.unwrap()).unwrap();
            let paths = page["files"].as_array().unwrap().iter();
            let paths: Vec<_> = paths.map(|f| f["path"].as_str().unwrap()).collect();
            let expected: Vec<_> = (first..=last).map(|i| format!("f{i}")).collect();
            assert_eq!(paths, expected, "{around}");
            assert_eq!(page["offset"], first);
            assert_eq!(page["position"], position);
            assert_eq!(page["next"].as_u64(), (last < 9).then_some(last + 1));
        }
        api.shutdown().await;
    }
}
