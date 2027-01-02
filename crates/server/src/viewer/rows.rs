use super::colours::{Jobs, Late};
use super::*;
use crate::navigation::cache_language;
use rvw_git::{Budgets, Entry, FileRows, Notice, Row, SplitRow, Status};
use rvw_intelligence::{Grammar, Limit, QUERY_VERSION, Styles, Token, fallback};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::Instant,
};

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Layout {
    #[default]
    Unified,
    Split,
    New,
    // One side of the file and nothing of the other, for the second pane.
    Head,
    Base,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    path: String,
    side: Which,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    path: String,
    #[serde(default)]
    layout: Layout,
    #[serde(default)]
    changes_only: bool,
    // The unchanged lines that Changes only shows on each side of a change.
    context: Option<usize>,
    #[serde(default)]
    lines: Vec<[usize; 2]>,
    #[serde(default)]
    base_lines: Vec<[usize; 2]>,
    #[serde(default)]
    marks: bool,
    // Runs of lines to show that the layout leaves out.
    #[serde(default)]
    expanded: Expanded,
    // Lines to give the rows of, wherever the page is.
    locate: Option<Lines>,
    offset: Option<usize>,
    limit: Option<usize>,
}

/// The first and last old line of each run that was opened, of removed lines and of
/// unchanged ones. A run with any of its kind is open, so it stays so while the new
/// file changes around it or in it. In another old file the numbers mean nothing.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Expanded {
    base: String,
    removed: Vec<[usize; 2]>,
    unchanged: Vec<[usize; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lines {
    head: Vec<usize>,
    base: Vec<usize>,
}

#[derive(PartialEq)]
pub(super) struct FileKey {
    head: String,
    base: Option<String>,
    path: String,
    budgets: Budgets,
}

impl FileKey {
    pub(super) fn new(reader: &Reader, revision: &Revision, path: &str) -> Result<Self> {
        Ok(Self {
            head: revision.payload["head"]["manifest"]
                .as_str()
                .ok_or_else(|| invalid("Missing snapshot"))?
                .into(),
            base: revision.payload["base"]["manifest"]
                .as_str()
                .map(String::from),
            path: path.into(),
            budgets: reader.budgets().clone(),
        })
    }
}

struct File {
    path: String,
    previous: Option<String>,
    status: Option<Status>,
    comparison: bool,
    data: FileRows,
    base: Side,
    head: Side,
}

// Small, byte-bounded LRU lists shared across sessions. No lock held
// while reading objects, computing diffs, parsing, or serializing a page.
pub(super) struct Lru<K, V>(Mutex<VecDeque<(K, Arc<V>, usize)>>);
impl<K, V> Default for Lru<K, V> {
    fn default() -> Self {
        Self(Default::default())
    }
}
impl<K: PartialEq, V> Lru<K, V> {
    pub(super) fn get(&self, key: &K) -> Option<Arc<V>> {
        let mut list = self.0.lock().unwrap();
        let i = list.iter().position(|(k, _, _)| k == key)?;
        let item = list.remove(i)?;
        let result = item.1.clone();
        list.push_front(item);
        Some(result)
    }
    pub(super) fn clear(&self) {
        let list = std::mem::take(&mut *self.0.lock().unwrap());
        drop(list);
    }
    pub(super) fn insert(&self, key: K, value: V, cost: usize, budget: usize) -> Arc<V> {
        let value = Arc::new(value);
        if cost <= budget {
            let mut list = self.0.lock().unwrap();
            list.retain(|(k, _, _)| *k != key);
            let mut bytes = list.iter().map(|x| x.2).sum::<usize>() + cost;
            while bytes > budget || list.len() >= 64 {
                bytes -= list.pop_back().unwrap().2;
            }
            list.push_front((key, value.clone(), cost));
        }
        value
    }
}

// By blob and definition.
pub(super) type LateKey = (String, &'static str);

pub(super) struct Cache {
    files: Lru<FileKey, File>,
    // By blob, and by the language its path fixes: a `.h` file has none.
    tokens: Lru<(String, Option<Grammar>, u32), (Grammar, Styles)>,
    late: Lru<LateKey, Late>,
    pub(super) jobs: Jobs,
    // How much longer a first paint may take to see that a header the index
    // does not have yet is C++. Past it the header is painted as C.
    extra: Duration,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            files: Default::default(),
            tokens: Default::default(),
            late: Default::default(),
            jobs: Default::default(),
            extra: Duration::from_millis(75),
        }
    }
}

impl Cache {
    pub(super) fn clear(&self) {
        self.files.clear();
        self.tokens.clear();
        self.late.clear();
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.files.0.lock().unwrap().is_empty()
            && self.tokens.0.lock().unwrap().is_empty()
            && self.late.0.lock().unwrap().is_empty()
    }

    pub(super) fn document(
        &self,
        reader: &Reader,
        revision: &Revision,
        req: Document,
    ) -> Result<Vec<u8>> {
        // Use the same unfiltered rows as Source, including rename aliases,
        // omissions on either side and the original line endings.
        let file = self.file(reader, revision, &req.path, None)?;
        let data = &file.data;
        let entry = match req.side {
            Which::Base => &data.before,
            Which::Head => &data.after,
        }
        .as_ref()
        .ok_or_else(|| invalid("No file on this side"))?;
        if data.notices.iter().any(|n| {
            matches!(
                n,
                Notice::Large | Notice::Submodule | Notice::Binary | Notice::InvalidUtf8
            )
        }) {
            return Err(invalid("Markdown needs readable UTF-8 source"));
        }
        markdown::check_size(entry.size)?;
        let rows = data.rows.iter().filter(|row| match req.side {
            Which::Base => row.base.is_some(),
            Which::Head => row.head.is_some(),
        });
        markdown::render(&source(rows))
    }

    pub(super) fn with_rows<T>(
        &self,
        reader: &Reader,
        revision: &Revision,
        path: &str,
        f: impl FnOnce(&[Row]) -> Result<T>,
    ) -> Result<T> {
        f(&self.file(reader, revision, path, None)?.data.rows)
    }

    pub(super) fn file_path(
        &self,
        reader: &Reader,
        revision: &Revision,
        path: &str,
    ) -> Result<String> {
        Ok(self.file(reader, revision, path, None)?.path.clone())
    }

    fn file(
        &self,
        reader: &Reader,
        revision: &Revision,
        path: &str,
        index: Option<&navigation::Subject>,
    ) -> Result<Arc<File>> {
        let key = FileKey::new(reader, revision, path)?;
        let known = |base, path: &str| index?.grammar(base, path);
        if let Some(file) = self.files.get(&key) {
            // The index has the last word on a header painted before it was ready.
            // Other files keep their language, which left-out rows can hide.
            let stale = |side: &Side, base, path| {
                known(base, path).is_some_and(|grammar| {
                    cache_language(path, grammar).is_none() && side.language != Some(grammar)
                })
            };
            let previous = file.previous.as_deref().unwrap_or(&file.path);
            if !stale(&file.base, true, previous) && !stale(&file.head, false, &file.path) {
                return Ok(file);
            }
        }
        let file = with_view(reader, revision, |view| {
            let path = view.canonical(path);
            let (before, after) = view.entries(path);
            let mut entries = before.into_iter().chain(after).peekable();
            if entries.peek().is_none() {
                return Err(invalid("This file is not in this version"));
            }
            if entries.any(|e| e.mode == 0o120000) {
                return Err(invalid("This is a symbolic link, which is not shown"));
            }
            let change = view.changed_paths().and_then(|c| c.get(path));
            let previous = change.and_then(|c| c.previous.clone());
            let data = view.rows(path).map_err(read_error)?;
            let left = || {
                let path = previous.as_deref().unwrap_or(path);
                self.side(path, before, &data, |r| r.base, known(true, path))
            };
            let right = || self.side(path, after, &data, |r| r.head, known(false, path));
            // A large comparison needs two independent parses. Join before
            // publishing the page so the two viewer permits bound all work.
            let (base, head) = if data.rows.len() >= 2000
                && before.zip(after).is_some_and(|(a, b)| a.id != b.id)
            {
                std::thread::scope(|scope| {
                    let worker = std::thread::Builder::new().spawn_scoped(scope, left);
                    let head = right();
                    let base = worker.ok().and_then(|w| w.join().ok()).unwrap_or_else(left);
                    (base, head)
                })
            } else {
                (left(), right())
            };
            Ok(File {
                path: path.into(),
                previous,
                base,
                head,
                status: change.map(|c| c.status),
                comparison: view.base.is_some(),
                data,
            })
        })?;
        let rows = &file.data.rows;
        let size = file.base.styles.as_ref().map_or(0, |s| s.1.bytes())
            + file.head.styles.as_ref().map_or(0, |s| s.1.bytes())
            + rows.capacity() * size_of::<Row>()
            + rows.iter().map(|r| r.text.capacity() + 16).sum::<usize>();
        // Each page of a file that is not kept reads all of it again. So one that needs more
        // is kept too, and leaves room for the next file, which the window reads ahead.
        Ok(self.files.insert(key, file, size.min(24 << 20), 32 << 20))
    }

    fn side(
        &self,
        path: &str,
        entry: Option<&Entry>,
        file: &FileRows,
        number: fn(&Row) -> Option<usize>,
        known: Option<Grammar>,
    ) -> Side {
        let mut side = Side::default();
        let Some(entry) = entry else {
            return side;
        };
        let rows = || file.rows.iter().filter(|r| number(r).is_some());
        side.lines = rows().next_back().and_then(number).unwrap_or(0);
        side.language = Grammar::detect(path, rows().next().map_or("", |r| &r.text));
        let Some(grammar) = side.language else {
            if side.lines > 0 && !file.notices.contains(&Notice::InvalidUtf8) {
                self.late(&mut side, path, &source(rows()));
            }
            return side;
        };
        let fixed = cache_language(path, grammar);
        let known = fixed.or(known);
        side.language = Some(known.unwrap_or(grammar));
        if side.lines == 0 || file.notices.contains(&Notice::InvalidUtf8) {
            return side;
        }
        let key = (entry.id.clone(), fixed, QUERY_VERSION);
        if let Some(styles) = self.tokens.get(&key)
            && known.is_none_or(|grammar| grammar == styles.0)
        {
            side.language = Some(styles.0);
            side.styles = Some(styles);
            return side;
        }
        let source = source(rows());
        let deadline = Instant::now() + HIGHLIGHT_TIME;
        let painted = if let Some(grammar) = known {
            grammar.highlight(&source, deadline).map(|s| (grammar, s))
        } else {
            let deadline = deadline + self.extra;
            Grammar::header(&source, deadline, self.extra).and_then(|(grammar, tree)| {
                let styles = grammar.highlight_tree(&source, &tree, deadline)?;
                Ok((grammar, styles))
            })
        };
        match painted {
            Ok(styles) => {
                side.language = Some(styles.0);
                let cost = styles.1.bytes();
                side.styles = Some(self.tokens.insert(key, styles, cost, 4 << 20));
            }
            Err(reason) => side.limit = Some(reason),
        }
        side
    }

    // A file without a grammar is shown first and coloured later.
    fn late(&self, side: &mut Side, path: &str, source: &str) {
        let Some(name) = fallback::detect(path, source) else {
            return;
        };
        side.limit = Grammar::check_size(source).err();
        let colours = OnceLock::new();
        if side.limit.is_some() {
            let _ = colours.set(Arc::default());
        }
        side.syntax = Some(Syntax { name, colours });
    }

    /// The sides that wait for colours, with their text.
    pub(super) fn uncoloured(
        &self,
        reader: &Reader,
        revision: &Revision,
        path: &str,
    ) -> Result<Vec<(LateKey, String)>> {
        let file = self.file(reader, revision, path, None)?;
        let data = &file.data;
        let mut sides = Vec::<(LateKey, String)>::new();
        for (side, entry, number) in [
            (&file.head, &data.after, (|r| r.head) as fn(&Row) -> _),
            (&file.base, &data.before, |r| r.base),
        ] {
            let Some(key) = side.waits(entry) else {
                continue;
            };
            if !self.has(&key) && sides.iter().all(|(k, _)| *k != key) {
                let rows = data.rows.iter().filter(|r| number(r).is_some());
                sides.push((key, source(rows)));
            }
        }
        Ok(sides)
    }

    pub(super) fn has(&self, key: &LateKey) -> bool {
        self.late.get(key).is_some()
    }

    pub(super) fn coloured(&self, key: LateKey, late: Late) {
        let budget = 4 << 20;
        let cost = late.styles.as_ref().map_or(0, Styles::bytes);
        self.late.insert(key, late, cost.min(budget), budget);
    }

    pub(super) fn page(
        &self,
        reader: &Reader,
        revision: &Revision,
        req: Request,
        index: &navigation::Subject,
    ) -> Result<(Vec<u8>, String, String)> {
        let limit = req.limit.unwrap_or(128);
        if !(1..=512).contains(&limit) || req.lines.len() + req.base_lines.len() > 256 {
            return Err(invalid("Use 1 to 512 rows and at most 256 ranges"));
        }
        let context = req.context.unwrap_or(3);
        if context > 100 {
            return Err(invalid("Use 0 to 100 lines of context"));
        }
        let file = self.file(reader, revision, &req.path, Some(index))?;
        let data = &file.data;
        let (base, head) = (&file.base, &file.head);
        let mut colouring = false;
        for (side, entry) in [(base, &data.before), (head, &data.after)] {
            if let (Some(key), Some(syntax)) = (side.waits(entry), &side.syntax) {
                // In this order, a job that ends in between is not a failure.
                colouring |= self.jobs.running(&key);
                if let Some(late) = self.late.get(&key) {
                    let _ = syntax.colours.set(late);
                }
            }
        }
        let before = selection(base.lines, req.base_lines)?;
        let after = selection(head.lines, req.lines)?;
        let mut layout = match req.layout {
            Layout::Split | Layout::New if file.comparison => data.split(),
            Layout::Head => one_side(&data.rows, |r| r.head.is_some(), |r| [None, Some(r)]),
            Layout::Base => one_side(&data.rows, |r| r.base.is_some(), |r| [Some(r), None]),
            _ => data
                .rows
                .iter()
                .map(|r| SplitRow {
                    left: r.base.map(|_| r),
                    right: r.head.map(|_| r),
                })
                .collect(),
        };
        let changed = |r: &SplitRow| {
            file.comparison
                && r.left
                    .or(r.right)
                    .is_some_and(|v| v.base.is_none() || v.head.is_none())
        };
        let known = matches!(&data.before, Some(before) if before.id == req.expanded.base);
        let is_open = |opened: &[[usize; 2]], [first, last]: [usize; 2]| {
            known && opened.iter().any(|&[a, b]| a <= last && first <= b)
        };
        let new_only = matches!(req.layout, Layout::New) && file.comparison;
        let mut shown = Vec::new();
        // The unchanged lines left out between the pieces, by their old and
        // new numbers. Each has an empty row, which stays when they are shown.
        let mut gaps = Vec::new();
        if req.changes_only && file.comparison {
            let mut keep = vec![false; layout.len()];
            for (i, row) in layout.iter().enumerate() {
                if changed(row) {
                    // New only counts removed lines on a line beside them.
                    let counts = new_only && row.right.is_none();
                    let around = context.max(usize::from(counts));
                    keep[i.saturating_sub(around)..(i + around + 1).min(layout.len())].fill(true);
                }
            }
            let mut rows = Vec::new();
            let mut i = 0;
            while let Some(&kept) = keep.get(i) {
                let end = i + keep[i..].iter().take_while(|&&k| k == kept).count();
                let run = &layout[i..end];
                // A file without changes shows nothing. One line needs no more
                // room than the row that would stand for it.
                if !kept && run.len() > 1 && run.len() < layout.len() {
                    let ends = [&run[0], &run[run.len() - 1]];
                    let old = ends.map(|r| r.left.and_then(|v| v.base).unwrap());
                    let new = ends.map(|r| r.right.and_then(|v| v.head).unwrap());
                    gaps.push((old, new));
                    rows.push(SplitRow {
                        left: None,
                        right: None,
                    });
                    if is_open(&req.expanded.unchanged, old) {
                        shown.push(old);
                        rows.extend_from_slice(run);
                    }
                } else if kept || run.len() < layout.len() {
                    rows.extend_from_slice(run);
                }
                i = end;
            }
            layout = rows;
        }
        // Keep the split pairs for word marks. Count each run of unpaired
        // deletions on the row below it, before slicing out a page. A run
        // at the end of the file is counted on the last new line instead.
        let mut removed_before = HashMap::new();
        let mut removed_after = None;
        // The rows that count the removed lines left out.
        let mut counted = Vec::new();
        if new_only {
            let old = |row: &SplitRow| row.left.and_then(|v| v.base);
            let removed = layout.chunk_by(|a, b| a.right.is_none() == b.right.is_none());
            let open: Vec<_> = removed
                .filter(|run| run[0].right.is_none())
                .filter_map(|run| old(&run[0]).zip(old(&run[run.len() - 1])))
                .map(|(first, last)| is_open(&req.expanded.removed, [first, last]))
                .collect();
            let mut open = open.into_iter();
            let mut kept = 0;
            // The run being read, its old lines so far and whether it is open.
            let mut run: Option<([usize; 2], bool)> = None;
            let mut last = None;
            let mut folded = Vec::new();
            layout.retain(|row| {
                if row.left.is_none() && row.right.is_none() {
                    kept += 1;
                    return true;
                }
                if row.right.is_some() {
                    counted.extend(folded.drain(..).map(|n| (n, kept)));
                    if let Some((lines, false)) = run.take() {
                        removed_before.insert(kept, lines);
                    }
                    last = Some(kept);
                    kept += 1;
                    return true;
                }
                let base = row.left.and_then(|v| v.base).unwrap();
                let (lines, open) = run.get_or_insert_with(|| ([base; 2], open.next().unwrap()));
                lines[1] = base;
                if !*open {
                    folded.push(base);
                    return false;
                }
                // The count stays where it was, now on the first line of the
                // open run.
                removed_before.insert(kept + lines[0] - base, *lines);
                mark(&mut shown, base);
                kept += 1;
                true
            });
            if let Some(row) = last {
                counted.extend(folded.drain(..).map(|n| (n, row)));
            }
            if let Some(((lines, _), row)) = run.zip(last) {
                removed_before.remove(&(row + 1));
                removed_after = Some((row, lines));
            }
        }
        let total = layout.len();
        let left_out: HashMap<_, _> = layout
            .iter()
            .enumerate()
            .filter(|(_, r)| r.left.is_none() && r.right.is_none())
            .map(|(row, _)| row)
            .zip(gaps)
            .collect();
        let located = req.locate.map(|lines| {
            let mut rows = Located {
                head: vec![None; head.lines + 1],
                base: vec![None; base.lines + 1],
            };
            for (line, row) in counted {
                rows.base[line] = Some(Found {
                    row,
                    old: Some(Old::Removed),
                });
            }
            for (&row, &(old, new)) in &left_out {
                let at = Some(Found {
                    row,
                    old: Some(Old::Unchanged),
                });
                rows.base[old[0]..=old[1]].fill(at);
                rows.head[new[0]..=new[1]].fill(at);
            }
            for (row, r) in layout.iter().enumerate() {
                if let Some(line) = r.right.and_then(|v| v.head) {
                    rows.head[line] = Some(Found { row, old: None });
                }
                if let Some(line) = r.left.and_then(|v| v.base) {
                    let old = (new_only && r.right.is_some()).then_some(Old::Replaced);
                    rows.base[line] = Some(Found { row, old });
                }
            }
            let find = |lines: Vec<usize>, rows: &[Option<Found>]| {
                lines
                    .iter()
                    .map(|&n| rows.get(n).copied().flatten())
                    .collect()
            };
            Located {
                head: find(lines.head, &rows.head),
                base: find(lines.base, &rows.base),
            }
        });
        let selected = |r: &SplitRow| {
            (
                !(new_only && r.right.is_some())
                    && r.left.and_then(|v| v.base).is_some_and(|n| before[n]),
                r.right.and_then(|v| v.head).is_some_and(|n| after[n]),
            )
        };
        let offset = req
            .offset
            .unwrap_or_else(|| {
                layout
                    .iter()
                    .position(|r| selected(r) != (false, false))
                    .unwrap_or(0)
            })
            .min(total);
        let marks = req.marks.then(|| {
            let mut marks = Marks::default();
            for (i, row) in layout.iter().enumerate() {
                let (a, b) = selected(row);
                // New only shows old lines in open runs.
                if let Some(v) = row.left.filter(|_| !new_only || row.right.is_none()) {
                    widen(&mut marks.columns.base, &v.text);
                }
                if let Some(v) = row.right {
                    widen(&mut marks.columns.head, &v.text);
                }
                let before = removed_before.get(&i);
                let after = removed_after.as_ref().filter(|(row, _)| *row == i);
                let count = before
                    .into_iter()
                    .chain(after.map(|(_, lines)| lines))
                    .map(|[first, last]| last - first + 1)
                    .sum::<usize>();
                if count > 0 {
                    let added = row.right.is_some() && changed(row);
                    let sign = format!("{}−{count}", if added { "+" } else { "" });
                    marks.sign = marks.sign.max(sign.chars().count());
                }
                if a {
                    mark(&mut marks.base, i);
                }
                if b {
                    mark(&mut marks.head, i);
                }
                if changed(row)
                    || removed_before.contains_key(&i)
                    || removed_after.is_some_and(|(row, _)| row == i)
                {
                    mark(&mut marks.changes, i);
                    if marks.steps.len() < marks.changes.len() {
                        marks.steps.push(i);
                    } else if let Some(to) = marks.steps.last_mut()
                        && layout[*to].right.is_none()
                        && row.right.is_some()
                    {
                        *to = i;
                    }
                }
            }
            marks
        });
        let mut rows = Vec::new();
        let mut bytes = 0;
        // A page can begin (and end) inside a run of deletions.
        let mut last_head = layout[..offset]
            .iter()
            .rev()
            .find_map(|r| r.right?.head)
            .unwrap_or(0);
        for (i, r) in layout.iter().enumerate().skip(offset).take(limit) {
            if bytes >= 256 * 1024 {
                break;
            }
            let (a, b) = selected(r);
            if let Some(line) = r.right.and_then(|v| v.head) {
                last_head = line;
            }
            let left = if new_only && r.right.is_some() {
                None
            } else {
                r.left
            };
            bytes += left.map_or(0, |v| v.text.len()) + r.right.map_or(0, |v| v.text.len());
            rows.push(DisplayRow {
                changed: changed(r),
                head_anchor: (r.right.is_none() && head.lines > 0)
                    .then_some((last_head + 1).min(head.lines)),
                kept: r
                    .left
                    .filter(|v| new_only && v.head.is_some())
                    .and_then(|v| v.base),
                left_out: left_out.get(&i).map(|(old, _)| *old),
                removed_before: removed_before.get(&i).copied(),
                removed_after: removed_after
                    .filter(|(row, _)| *row == i)
                    .map(|(_, lines)| lines),
                base: left.map(|v| base.cell(v, v.base.unwrap(), a)),
                head: r.right.map(|v| head.cell(v, v.head.unwrap(), b)),
            });
        }
        let next = offset + rows.len();
        if file.comparison && base.lines > 0 && head.lines > 0 && rows.iter().any(|r| r.changed) {
            match req.layout {
                Layout::Split | Layout::New => mark_words(&mut rows, &layout[offset..next]),
                _ => mark_words(&mut rows, &data.split()),
            }
        }
        let bytes = json(Page {
            path: &file.path,
            previous: file.previous.as_deref(),
            status: file.status,
            comparison: file.comparison,
            colouring,
            before: &data.before,
            after: &data.after,
            notices: &data.notices,
            reason: data.reason.as_deref(),
            base,
            head,
            offset,
            total,
            next: (next < total).then_some(next),
            rows,
            marks,
            located,
            removed: shown,
        })?;
        Ok((
            bytes,
            file.path.clone(),
            file.previous.clone().unwrap_or_else(|| file.path.clone()),
        ))
    }
}

fn one_side(
    rows: &[Row],
    has: fn(&Row) -> bool,
    place: fn(&Row) -> [Option<&Row>; 2],
) -> Vec<SplitRow<'_>> {
    let rows = rows.iter().filter(|r| has(r));
    rows.map(|r| {
        let [left, right] = place(r);
        SplitRow { left, right }
    })
    .collect()
}

fn source<'a>(rows: impl Iterator<Item = &'a Row>) -> String {
    let mut text = String::new();
    for row in rows {
        text.push_str(&row.text);
        text.push_str(row.ending);
    }
    text
}

// In unified view the matching addition or removal can be on a different
// page. Use the full split alignment, but only diff pairs visible on this page.
fn mark_words(rows: &mut [DisplayRow<'_>], pairs: &[SplitRow<'_>]) {
    let (mut base, mut head) = (HashMap::new(), HashMap::new());
    for row in rows.iter_mut().filter(|r| r.changed) {
        if let Some(cell) = &mut row.base {
            base.insert(cell.line, cell);
        }
        if let Some(cell) = &mut row.head {
            head.insert(cell.line, cell);
        }
    }
    for pair in pairs {
        if base.is_empty() && head.is_empty() {
            break;
        }
        let (Some(left), Some(right)) = (pair.left, pair.right) else {
            continue;
        };
        let a = base.remove(&left.base.unwrap());
        let b = head.remove(&right.head.unwrap());
        if a.is_some() || b.is_some() {
            let [before, after] = pair.changed_words();
            if let Some(cell) = a {
                cell.words = before;
            }
            if let Some(cell) = b {
                cell.words = after;
            }
        }
    }
}

fn selection(count: usize, mut ranges: Vec<[usize; 2]>) -> Result<Vec<bool>> {
    let mut result = vec![false; count + 1];
    ranges.sort_unstable();
    let mut last = 0;
    for [a, b] in ranges {
        // A jump to a file names its first line, which an empty file lacks.
        if count == 0 && [a, b] == [1, 1] {
            continue;
        }
        if a == 0 || a > b || b > count {
            return Err(invalid("Range is outside the file"));
        }
        if b > last {
            result[a.max(last + 1)..=b].fill(true);
            last = b;
        }
    }
    Ok(result)
}

fn mark(ranges: &mut Vec<[usize; 2]>, i: usize) {
    if let Some([_, last]) = ranges.last_mut()
        && *last + 1 == i
    {
        *last = i;
    } else {
        ranges.push([i, i]);
    }
}

/// Where the layout has each line asked for, in the same order.
#[derive(Serialize)]
struct Located {
    head: Vec<Option<Found>>,
    base: Vec<Option<Found>>,
}

#[derive(Clone, Copy, Serialize)]
struct Found {
    row: usize,
    /// Why the row does not have the line itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    old: Option<Old>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Old {
    /// The row has its new version.
    Replaced,
    /// The row counts it with the other removed lines.
    Removed,
    /// The row counts it with the other unchanged lines.
    Unchanged,
}

#[derive(Serialize, Default)]
struct Marks {
    changes: Vec<[usize; 2]>,
    /// The row that a step goes to in each change: its first new line, or the first
    /// one of a change that only removes lines.
    steps: Vec<usize>,
    base: Vec<[usize; 2]>,
    head: Vec<[usize; 2]>,
    /// The widest line of each side, so that the viewer knows how far the
    /// file scrolls before it has the rows.
    columns: Columns,
    /// The longest sign that counts removed lines, in characters.
    sign: usize,
}

// For each tab width a person can choose, from 1.
type Widths = [usize; 16];

#[derive(Serialize, Default)]
struct Columns {
    base: Widths,
    head: Widths,
}

/// The width of a line in a fixed-width font. The viewer measures the text
/// that this can only estimate when it shows the line.
fn columns(text: &str) -> Widths {
    let mut widths = Widths::default();
    for (i, part) in text.split('\t').enumerate() {
        let part = part_columns(part);
        for (tab, n) in (1..).zip(&mut widths) {
            if i > 0 {
                *n += tab - *n % tab;
            }
            *n += part;
        }
    }
    widths
}

fn widen(widest: &mut Widths, text: &str) {
    for (n, width) in widest.iter_mut().zip(columns(text)) {
        *n = width.max(*n);
    }
}

// The width of text without tabs.
fn part_columns(text: &str) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    text.chars().fold(0, |n, c| match c as u32 {
        0x300..=0x36f => n,
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000.. => n + 2,
        _ => n + 1,
    })
}

#[derive(Serialize, Default)]
struct Side {
    language: Option<Grammar>,
    lines: usize,
    limit: Option<Limit>,
    #[serde(skip)]
    styles: Option<Arc<(Grammar, Styles)>>,
    /// What colours the file when no grammar does. It has no navigation.
    syntax: Option<Syntax>,
}

struct Syntax {
    name: &'static str,
    /// Set once the file was coloured, or cannot be.
    colours: OnceLock<Arc<Late>>,
}

impl Serialize for Syntax {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let late = self.colours.get();
        serde_json::json!({
            "name": self.name,
            "pending": late.is_none(),
            "limit": late.and_then(|late| late.limit),
        })
        .serialize(s)
    }
}

impl Side {
    // The key of the colours that this side still waits for.
    fn waits(&self, entry: &Option<Entry>) -> Option<LateKey> {
        let syntax = self.syntax.as_ref()?;
        let waits = syntax.colours.get().is_none();
        waits.then_some((entry.as_ref()?.id.clone(), syntax.name))
    }

    fn tokens(&self, line: usize, text: &str) -> Vec<Token> {
        let late = || self.syntax.as_ref()?.colours.get()?.styles.as_ref();
        let styles = self.styles.as_ref().map(|s| &s.1).or_else(late);
        styles.map_or_else(Vec::new, |s| s.tokens(line, text))
    }

    fn cell<'a>(&self, r: &'a Row, line: usize, selected: bool) -> Cell<'a> {
        Cell {
            line,
            selected,
            text: &r.text,
            ending: r.ending,
            words: vec![],
            tokens: self.tokens(line, &r.text),
        }
    }
}

#[derive(Serialize)]
struct Cell<'a> {
    line: usize,
    selected: bool,
    text: &'a str,
    ending: &'a str,
    tokens: Vec<Token>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<[usize; 2]>,
}
#[derive(Serialize)]
struct DisplayRow<'a> {
    changed: bool,
    /// The first and last old line that this row stands for, or stands above
    /// once they are shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    left_out: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    head_anchor: Option<usize>,
    // The old line of an unchanged line, whose old side New only leaves out.
    #[serde(skip_serializing_if = "Option::is_none")]
    kept: Option<usize>,
    // The first and last old line of a run that is counted on this row.
    #[serde(skip_serializing_if = "Option::is_none")]
    removed_before: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed_after: Option<[usize; 2]>,
    base: Option<Cell<'a>>,
    head: Option<Cell<'a>>,
}
#[derive(Serialize)]
struct Page<'a> {
    path: &'a str,
    previous: Option<&'a str>,
    status: Option<Status>,
    comparison: bool,
    // Whether the colours that are pending will come soon.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    colouring: bool,
    before: &'a Option<Entry>,
    after: &'a Option<Entry>,
    notices: &'a [Notice],
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    base: &'a Side,
    head: &'a Side,
    offset: usize,
    total: usize,
    next: Option<usize>,
    rows: Vec<DisplayRow<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    marks: Option<Marks>,
    // Old line numbers of the open runs in the new-only layout.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    located: Option<Located>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::Path};

    // Without it, each page reads and compares all of the file again.
    #[test]
    fn a_long_file_is_kept_between_its_pages() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let store = Arc::new(rvw_git::DirectoryStore::new(objects.path()).unwrap());
        let reader = Reader::new(root.path(), store).unwrap();
        fs::write(
            root.path().join("long.ts"),
            "f(1, \"ab\");\n".repeat(400_000),
        )
        .unwrap();
        fs::write(root.path().join("next.ts"), "f(1);\n").unwrap();
        let head = reader.capture("WORKTREE").unwrap();
        let revision = Revision {
            payload: json!({ "head": head }),
            ..Default::default()
        };
        let cache = Cache::default();
        let read = |path| cache.file(&reader, &revision, path, None).unwrap();
        let long = read("long.ts");
        read("next.ts");
        assert!(Arc::ptr_eq(&long, &read("long.ts")));
    }

    // c.hl.header-uses-c-query
    #[test]
    fn a_header_is_coloured_as_navigation_reads_it() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(rvw_git::DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        let write = |path: &str, text: &str| fs::write(root.path().join(path), text).unwrap();
        // Long enough for the renamed header to match its old version.
        let cpp = "namespace a { template<class T> class B {}; }\n// Same.\n// Same.\n";
        write("old.h", cpp);
        write("same.c", cpp);
        write("same.h", cpp);
        let moved = "namespace b { template<class T> T moved(); }\n// Moved.\n";
        write("moved.h", moved);
        write("tool", "#!/usr/bin/env python3\n");
        let base = reader.capture("WORKTREE").unwrap();
        fs::remove_file(root.path().join("old.h")).unwrap();
        write("new.h", &format!("{cpp}int added;\n"));
        fs::rename(root.path().join("moved.h"), root.path().join("moved.c")).unwrap();
        write(
            "added.h",
            "namespace c { template<class T> class Added {}; }\n",
        );
        let latin = b"namespace d { template<class T> class E {}; } // \xe9\n";
        fs::write(root.path().join("latin.h"), latin).unwrap();
        write("tool", "binary\0");
        let head = reader.capture("WORKTREE").unwrap();
        let revision = Revision {
            payload: serde_json::json!({"head":head,"base":base}),
            ..Default::default()
        };
        let read = |side: &Side| {
            let line = cpp.lines().next().unwrap();
            let tokens = side.styles.as_ref().unwrap().1.tokens(1, line);
            assert_eq!(
                tokens.contains(&(1, 9, "keyword")),
                side.language == Some(Grammar::Cpp)
            );
            side.language.unwrap()
        };
        let sides = |cache: &Cache, index| {
            let file = cache.file(&reader, &revision, "new.h", index).unwrap();
            assert_eq!(file.previous.as_deref(), Some("old.h"));
            (read(&file.base), read(&file.head))
        };
        let cache = |extra| Cache {
            extra,
            ..Default::default()
        };

        let cpp_sides = (Grammar::Cpp, Grammar::Cpp);
        let slow = Duration::from_secs(3600);
        assert_eq!(sides(&cache(slow), None), cpp_sides);
        // The same bytes under .c are C, whichever is opened first.
        for order in [["same.h", "same.c"], ["same.c", "same.h"]] {
            let cache = cache(slow);
            for path in order {
                let file = cache.file(&reader, &revision, path, None).unwrap();
                let header = path.ends_with(".h");
                let grammar = if header { Grammar::Cpp } else { Grammar::C };
                assert_eq!(read(&file.head), grammar, "{path} in {order:?}");
            }
        }

        let background = navigation::Background::default();
        let job = background
            .schedule(
                "test".into(),
                &reader,
                &revision,
                navigation::Ask::Rows,
                objects.path().into(),
                Default::default(),
            )
            .unwrap();
        while String::from_utf8(job.both("new.h", "old.h").unwrap())
            .unwrap()
            .contains("\"pending\":true")
        {
            std::thread::yield_now();
        }
        // With no time to see C++, a header is C until the index has it.
        let cache = cache(Duration::ZERO);
        let languages = |path: &str, index| {
            let file = cache.file(&reader, &revision, path, index).unwrap();
            [file.base.language, file.head.language]
        };
        let (c, cpp) = (Some(Grammar::C), Some(Grammar::Cpp));
        for (path, before, after) in [
            ("new.h", [c, c], [cpp, cpp]),
            ("moved.c", [c, c], [cpp, c]),
            ("added.h", [None, c], [None, cpp]),
            // Shown without colour, and named all the same.
            ("latin.h", [None, c], [None, cpp]),
        ] {
            assert_eq!(languages(path, None), before, "{path}");
            let request = decode(serde_json::json!({"path":path})).unwrap();
            cache.page(&reader, &revision, request, &job).unwrap();
            assert_eq!(languages(path, None), after, "{path}");
        }
        assert_eq!(sides(&cache, None), cpp_sides);

        // Without rows the script has no language here, though the index has
        // one. That is no reason to prepare the file again.
        assert_eq!(job.grammar(true, "tool"), Some(Grammar::Python));
        assert_eq!(languages("tool", Some(&job)), [None, None]);
        let tool = || cache.file(&reader, &revision, "tool", Some(&job)).unwrap();
        assert!(Arc::ptr_eq(&tool(), &tool()));
    }

    async fn read(api: &Api, name: &str, input: Value) -> Value {
        let reply = api.viewer_request(name, input).await.unwrap();
        let bytes = axum::body::to_bytes(reply.into_body(), 1 << 20).await;
        serde_json::from_slice(&bytes.unwrap()).unwrap()
    }

    fn git(repo: &Path, args: &[&str]) {
        let name = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ];
        let mut git = std::process::Command::new("git");
        git.current_dir(repo).env("GIT_CONFIG_NOSYSTEM", "1");
        git.env("GIT_CONFIG_GLOBAL", "/dev/null");
        assert!(git.args(name).args(args).status().unwrap().success());
    }

    #[tokio::test]
    async fn rows_carry_the_colours_of_each_sides_language() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        fs::create_dir(&repo).unwrap();
        fs::write(repo.join("old.rs"), "fn pear() {}\r\n// next").unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "before"]);
        fs::rename(repo.join("old.rs"), repo.join("new.py")).unwrap();
        let api = Api::open(root.path(), 0, "a".repeat(64)).await.unwrap();
        let shot = api.explore(json!({"repo":repo,"compare":"HEAD"})).await;
        let id = &shot.unwrap()["exploration_id"];
        let page = read(
            &api,
            "file_rows",
            json!({"exploration_id":id,"path":"new.py"}),
        )
        .await;
        let row = &page["rows"][0];
        assert_eq!(row["base"]["tokens"][0], json!([1, 2, "keyword"]));
        assert_ne!(row["base"]["tokens"], row["head"]["tokens"]);
        // A tab from before the update names the open runs in another way.
        let old = json!({"exploration_id":id,"path":"new.py","expanded":[1]});
        let error = api.viewer_request("file_rows", old).await.err().unwrap();
        assert!(error.to_string().contains("Reload this page"), "{error}");
    }

    #[tokio::test]
    async fn javascript_bindings_in_rows_and_markdown() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        let source = r#"class X { [require("key")](require) { return require("val"); } } require("next");
{ using console = open(); console.log(); } console.log();
{ await using require = open(); require("in"); } require("out");
function log(out = console) { out.log(1); } console.log(2);
export { console, require } from "tools"; console.log(require("x"));"#;
        let extensions = ["js", "jsx", "ts", "tsx"];
        for ext in extensions {
            fs::write(repo.join(format!("sample.{ext}")), source).unwrap();
        }
        let api = Api::open(root.path(), 0, "a".repeat(64)).await.unwrap();
        let shot = api.explore(json!({"repo":repo})).await.unwrap();
        let id = &shot["exploration_id"];
        for ext in extensions {
            let input = json!({"exploration_id":id,"path":format!("sample.{ext}")});
            let page = read(&api, "file_rows", input).await;
            let text = format!("~~~{ext}\n{source}\n~~~");
            let doc = read(&api, "markdown", json!({"text":text})).await;
            let parameter = if matches!(ext, "ts" | "tsx") {
                "variable.parameter"
            } else {
                "variable"
            };
            // In source order, for each occurrence of require, console and out.
            let global = "variable.builtin";
            let loader = "function.builtin";
            let expected: [&[&str]; 5] = [
                &[loader, parameter, "function", loader],
                &["variable", "variable", global],
                &["variable", "function", loader],
                &[parameter, global, "variable", global],
                &["variable", "variable", global, loader],
            ];
            for (i, (line, want)) in source.lines().zip(expected).enumerate() {
                let tokens = &page["rows"][i]["head"]["tokens"];
                assert_eq!(tokens, &doc["events"][0]["tokens"][i], "{ext} {line}");
                let classes: Vec<_> = tokens
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|token| {
                        let start = token[0].as_u64().unwrap() as usize - 1;
                        let end = token[1].as_u64().unwrap() as usize;
                        matches!(&line[start..end], "require" | "console" | "out")
                            .then(|| token[2].as_str().unwrap())
                    })
                    .collect();
                assert_eq!(classes, want, "{ext} {line}");
            }
        }
    }

    #[test]
    fn columns_count_tabs_and_wide_text() {
        // The same line at each tab width from 1.
        let widths = super::columns("a\tbc\td");
        assert_eq!(widths[..5], [6, 7, 7, 9, 11]);
        for (text, width) in [
            ("plain", 5),
            ("\ta\tb", 9),
            ("漢字\t🍐", 10),
            ("e\u{301}é", 2),
            ("", 0),
        ] {
            assert_eq!(super::columns(text)[3], width, "{text:?}");
        }
    }
}
