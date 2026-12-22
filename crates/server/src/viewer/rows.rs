use super::*;
use rvw_git::{Budgets, Entry, FileRows, Notice, Row, SplitRow, Status};
use rvw_intelligence::{Grammar, Limit, QUERY_VERSION, Styles, Token};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Layout {
    #[default]
    Unified,
    Split,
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
    #[serde(default)]
    lines: Vec<[usize; 2]>,
    #[serde(default)]
    base_lines: Vec<[usize; 2]>,
    #[serde(default)]
    marks: bool,
    offset: Option<usize>,
    limit: Option<usize>,
    #[serde(default)]
    settle: bool,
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

#[derive(Default)]
pub(super) struct Cache {
    files: Lru<FileKey, File>,
    /// Blob, grammar from the path, whether it is a header, query version.
    tokens: Lru<(String, Grammar, bool, u32), Styles>,
    settle: Mutex<()>,
}

impl Cache {
    pub(super) fn document(
        &self,
        reader: &Reader,
        revision: &Revision,
        req: Document,
    ) -> Result<Vec<u8>> {
        // Use the same unfiltered rows as Source, including rename aliases,
        // omissions on either side and the original line endings.
        let file = self.file(reader, revision, &req.path, false)?;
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
        f(&self.file(reader, revision, path, false)?.data.rows)
    }

    fn file(
        &self,
        reader: &Reader,
        revision: &Revision,
        path: &str,
        settle: bool,
    ) -> Result<Arc<File>> {
        let key = FileKey::new(reader, revision, path)?;
        // A second request to settle the same file reuses the first answer.
        let _settle = settle.then(|| self.settle.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(file) = self.files.get(&key)
            && !(settle && (file.base.settling || file.head.settling))
        {
            return Ok(file);
        }
        let file = with_view(reader, revision, |view| {
            let path = view.canonical(path);
            let (before, after) = view.entries(path);
            if (before.is_none() && after.is_none())
                || before.into_iter().chain(after).any(|e| e.mode == 0o120000)
            {
                return Err(invalid(
                    "Choose a file in this snapshot, not a symbolic link",
                ));
            }
            let change = view.changed_paths().and_then(|c| c.get(path));
            let previous = change.and_then(|c| c.previous.clone());
            let data = view.rows(path).map_err(read_error)?;
            let left = || {
                self.side(
                    previous.as_deref().unwrap_or(path),
                    before,
                    &data,
                    settle,
                    |r| r.base,
                )
            };
            let right = || self.side(path, after, &data, settle, |r| r.head);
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
        let size = file.base.styles.as_ref().map_or(0, |s| s.bytes())
            + file.head.styles.as_ref().map_or(0, |s| s.bytes())
            + rows.capacity() * size_of::<Row>()
            + rows
                .iter()
                .map(|r| r.text.capacity() + r.ending.capacity() + 32)
                .sum::<usize>();
        Ok(self.files.insert(key, file, size, 10 << 20))
    }

    fn side(
        &self,
        path: &str,
        entry: Option<&Entry>,
        file: &FileRows,
        settle: bool,
        number: fn(&Row) -> Option<usize>,
    ) -> Side {
        let mut side = Side::default();
        let Some(entry) = entry else {
            return side;
        };
        let rows = || file.rows.iter().filter(|r| number(r).is_some());
        side.lines = rows().next_back().and_then(number).unwrap_or(0);
        side.language = Grammar::detect(path, rows().next().map_or("", |r| &r.text));
        let Some(grammar) = side.language else {
            return side;
        };
        if side.lines == 0 || file.notices.contains(&Notice::InvalidUtf8) {
            return side;
        }
        let header = Grammar::is_header(path);
        let key = (entry.id.clone(), grammar, header, QUERY_VERSION);
        if let Some(styles) = self.tokens.get(&key) {
            side.language = Some(styles.grammar());
            side.styles = Some(styles);
            return side;
        }
        let source = source(rows());
        let settle = settle.then(|| Instant::now() + Duration::from_secs(5));
        let styles;
        (styles, side.settling) = colour(grammar, header, &source, settle);
        match styles {
            Ok(styles) if side.settling => side.styles = Some(Arc::new(styles)),
            Ok(styles) => {
                side.language = Some(styles.grammar());
                let cost = styles.bytes();
                side.styles = Some(self.tokens.insert(key, styles, cost, 4 << 20));
            }
            Err(reason) => side.limit = Some(reason),
        }
        side
    }

    pub(super) fn page(
        &self,
        reader: &Reader,
        revision: &Revision,
        req: Request,
    ) -> Result<(Vec<u8>, String, String)> {
        let limit = req.limit.unwrap_or(128);
        if !(1..=512).contains(&limit) || req.lines.len() + req.base_lines.len() > 256 {
            return Err(invalid("Use 1 to 512 rows and at most 256 ranges"));
        }
        let file = self.file(reader, revision, &req.path, req.settle)?;
        let data = &file.data;
        let (base, head) = (&file.base, &file.head);
        let before = selection(base.lines, req.base_lines)?;
        let after = selection(head.lines, req.lines)?;
        let mut layout = match req.layout {
            Layout::Split if file.comparison => data.split(),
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
        if req.changes_only && file.comparison {
            let mut keep = vec![false; layout.len()];
            for (i, row) in layout.iter().enumerate() {
                if changed(row) {
                    keep[i.saturating_sub(3)..(i + 4).min(layout.len())].fill(true);
                }
            }
            let mut flags = keep.into_iter();
            layout.retain(|_| flags.next().unwrap());
        }
        let total = layout.len();
        let selected = |r: &SplitRow| {
            (
                r.left.and_then(|v| v.base).is_some_and(|n| before[n]),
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
                if a {
                    mark(&mut marks.base, i);
                }
                if b {
                    mark(&mut marks.head, i);
                }
                if changed(row) {
                    mark(&mut marks.changes, i);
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
        for r in layout.iter().skip(offset).take(limit) {
            if bytes >= 256 * 1024 {
                break;
            }
            let (a, b) = selected(r);
            if let Some(line) = r.right.and_then(|v| v.head) {
                last_head = line;
            }
            bytes += r.left.map_or(0, |v| v.text.len()) + r.right.map_or(0, |v| v.text.len());
            rows.push(DisplayRow {
                changed: changed(r),
                head_anchor: (r.right.is_none() && head.lines > 0)
                    .then_some((last_head + 1).min(head.lines)),
                base: r.left.map(|v| base.cell(v, v.base.unwrap(), a)),
                head: r.right.map(|v| head.cell(v, v.head.unwrap(), b)),
            });
        }
        let next = offset + rows.len();
        if file.comparison && base.lines > 0 && head.lines > 0 && rows.iter().any(|r| r.changed) {
            match req.layout {
                Layout::Split => mark_words(&mut rows, &layout[offset..next]),
                Layout::Unified => mark_words(&mut rows, &data.split()),
            }
        }
        let bytes = json(Page {
            path: &file.path,
            previous: file.previous.as_deref(),
            status: file.status,
            comparison: file.comparison,
            before: &data.before,
            after: &data.after,
            notices: &data.notices,
            base,
            head,
            offset,
            total,
            next: (next < total).then_some(next),
            rows,
            marks,
        })?;
        Ok((
            bytes,
            file.path.clone(),
            file.previous.clone().unwrap_or_else(|| file.path.clone()),
        ))
    }
}

/// A header is coloured as C until its grammar is decided: at once where
/// that is quick, otherwise by a settle request, which keeps the C colours
/// if it cannot decide by its deadline. Returns whether it is still open.
fn colour(
    grammar: Grammar,
    header: bool,
    source: &str,
    settle: Option<Instant>,
) -> (std::result::Result<Styles, Limit>, bool) {
    let paint = || Instant::now() + Duration::from_millis(500);
    if !header {
        return (grammar.highlight(source, paint()), false);
    }
    if let Some(deadline) = settle
        && let Ok((styles, _)) = Grammar::highlight_header(source, deadline, false)
    {
        return (Ok(styles), false);
    }
    match Grammar::highlight_header(source, paint(), true) {
        Ok((styles, decided)) => (Ok(styles), !decided),
        Err(reason) => (Err(reason), false),
    }
}

fn source<'a>(rows: impl Iterator<Item = &'a Row>) -> String {
    let mut text = String::new();
    for row in rows {
        text.push_str(&row.text);
        text.push_str(&row.ending);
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

#[derive(Serialize, Default)]
struct Marks {
    changes: Vec<[usize; 2]>,
    base: Vec<[usize; 2]>,
    head: Vec<[usize; 2]>,
}

#[derive(Serialize, Default)]
struct Side {
    language: Option<Grammar>,
    lines: usize,
    limit: Option<Limit>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    settling: bool,
    #[serde(skip)]
    styles: Option<Arc<Styles>>,
}
impl Side {
    fn cell<'a>(&self, r: &'a Row, line: usize, selected: bool) -> Cell<'a> {
        Cell {
            line,
            selected,
            text: &r.text,
            ending: &r.ending,
            words: vec![],
            tokens: self
                .styles
                .as_ref()
                .map_or_else(Vec::new, |s| s.tokens(line, &r.text)),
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
    #[serde(skip_serializing_if = "Option::is_none")]
    head_anchor: Option<usize>,
    base: Option<Cell<'a>>,
    head: Option<Cell<'a>>,
}
#[derive(Serialize)]
struct Page<'a> {
    path: &'a str,
    previous: Option<&'a str>,
    status: Option<Status>,
    comparison: bool,
    before: &'a Option<Entry>,
    after: &'a Option<Entry>,
    notices: &'a [Notice],
    base: &'a Side,
    head: &'a Side,
    offset: usize,
    total: usize,
    next: Option<usize>,
    rows: Vec<DisplayRow<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    marks: Option<Marks>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settle_that_cannot_decide_keeps_the_c_colours() {
        let source = "struct A { int f() const; };\n";
        let read = |settle| {
            let (styles, open) = colour(Grammar::C, true, source, settle);
            (styles.unwrap().grammar(), open)
        };
        assert_eq!(read(None), (Grammar::C, true));
        assert_eq!(read(Some(Instant::now())), (Grammar::C, true));
        let later = Instant::now() + Duration::from_secs(5);
        assert_eq!(read(Some(later)), (Grammar::Cpp, false));
    }
}
