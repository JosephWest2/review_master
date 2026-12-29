use super::*;
use gix_imara_diff::{Algorithm, Diff, InternedInput};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};

mod renames;
mod words;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Status {
    Added,
    Modified,
    Deleted,
    Renamed,
}
#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub status: Status,
    pub previous: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Notice {
    Binary,
    Large,
    InvalidUtf8,
    LineEndings,
    Submodule,
    Lfs(u64),
    RawFilter,
    MaybeChanged,
    Changing,
    RenameLimit,
}
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub base: Option<usize>,
    pub head: Option<usize>,
    pub text: String,
    pub ending: &'static str,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct SplitRow<'a> {
    pub left: Option<&'a Row>,
    pub right: Option<&'a Row>,
}
#[derive(Default, Debug, Serialize)]
pub struct FileRows {
    pub before: Option<Entry>,
    pub after: Option<Entry>,
    pub notices: Vec<Notice>,
    /// Why a file has no rows, for a person.
    pub reason: Option<String>,
    pub rows: Vec<Row>,
}

impl FileRows {
    pub fn split(&self) -> Vec<SplitRow<'_>> {
        let mut result = Vec::new();
        let mut rows = self.rows.iter().peekable();
        while let Some(row) = rows.peek() {
            if row.head.is_some() && row.base.is_some() {
                result.push(SplitRow {
                    left: Some(*row),
                    right: Some(*row),
                });
                rows.next();
            } else {
                let start = result.len();
                while let Some(row) = rows.next_if(|r| r.head.is_none()) {
                    result.push(SplitRow {
                        left: Some(row),
                        right: None,
                    });
                }
                let mut index = start;
                while let Some(row) = rows.next_if(|r| r.base.is_none()) {
                    if index == result.len() {
                        result.push(SplitRow {
                            left: None,
                            right: Some(row),
                        });
                    } else {
                        result[index].right = Some(row);
                    }
                    index += 1;
                }
            }
        }
        result
    }
}

// The browser lays out all of a line at once: 1.5 s for 2 MB and 4 s for 5 MB.
const LONGEST_LINE: usize = 2 << 20;

fn over(what: String, limit: String) -> String {
    format!("{what}, over the {limit} that this view shows")
}

fn size(bytes: u64) -> String {
    let (n, unit) = match bytes {
        0..1024 => return format!("{bytes} bytes"),
        1024..1_048_576 => (bytes as f64 / 1024.0, "KB"),
        _ => (bytes as f64 / 1_048_576.0, "MB"),
    };
    // Up, so that what is over a limit does not read like the limit.
    let n = (n * 10.0).ceil() / 10.0;
    format!("{n} {unit}")
}

/// What differs between two snapshots, by path. The new one if it has two.
#[derive(Default)]
pub struct Changes {
    pub(super) changes: BTreeMap<String, Change>,
    aliases: BTreeMap<String, String>,
    pub notices: Vec<Notice>,
}

impl std::ops::Deref for Comparison<'_> {
    type Target = Changes;
    fn deref(&self) -> &Changes {
        &self.found
    }
}

pub struct Comparison<'a> {
    reader: &'a Reader,
    pub at: &'a Snapshot,
    pub base: Option<&'a Snapshot>,
    found: Arc<Changes>,
    // Items often name many ranges of one file.
    last: Mutex<Option<(String, Arc<FileRows>)>>,
}

impl Changes {
    fn find(op: &Operation<'_>, at: &Snapshot, old: &Snapshot) -> Result<Arc<Self>> {
        let known = at.manifest.as_deref().zip(old.manifest.as_deref());
        if let Some(found) = known.and_then(|(at, old)| kept::changes(at, old, &op.reader.budgets))
        {
            return Ok(found);
        }
        let mut view = Self::default();
        let (mut from, mut to) = (vec![], vec![]);
        for (path, before, after) in old.files.differences(&at.files) {
            op.check()?;
            let status = match (before, after) {
                (Some(before), Some(after)) => {
                    let same = before.mode == after.mode
                        && old
                            .content_id(path, before)
                            .is_some_and(|id| Some(id) == at.content_id(path, after));
                    if same {
                        continue;
                    }
                    Status::Modified
                }
                (Some(before), None) => {
                    from.push((path, before));
                    Status::Deleted
                }
                (_, after) => {
                    to.extend(after.map(|after| (path, after)));
                    Status::Added
                }
            };
            let previous = None;
            view.changes
                .insert(path.into(), Change { status, previous });
        }
        let (found, more) = renames::find(op, (old, at), from, to)?;
        for (from, to) in found {
            view.rename(from, to);
        }
        if more {
            view.notices.push(Notice::RenameLimit);
        }
        op.check()?;
        let view = Arc::new(view);
        if let Some((at, old)) = known {
            kept::keep_changes(at, old, &op.reader.budgets, &view);
        }
        Ok(view)
    }
    fn rename(&mut self, from: &str, to: &str) {
        self.changes.remove(from);
        self.aliases.insert(from.into(), to.into());
        self.changes.insert(
            to.into(),
            Change {
                status: Status::Renamed,
                previous: Some(from.into()),
            },
        );
    }
}

impl<'a> Comparison<'a> {
    pub(super) fn new(
        mut op: Operation<'a>,
        at: &'a Snapshot,
        base: Option<&'a Snapshot>,
    ) -> Result<Self> {
        Self::build(&mut op, at, base)
    }
    pub(super) fn build<'r: 'a>(
        op: &mut Operation<'r>,
        at: &'a Snapshot,
        base: Option<&'a Snapshot>,
    ) -> Result<Self> {
        op.check()?;
        let reader = op.reader;
        let found = match base {
            None => Arc::default(),
            Some(old) => Changes::find(op, at, old)?,
        };
        Ok(Self {
            reader,
            at,
            base,
            found,
            last: Mutex::default(),
        })
    }

    /// No line diffs. None distinguishes an unpaired snapshot from an empty diff.
    pub fn changed_paths(&self) -> Option<&BTreeMap<String, Change>> {
        self.base.map(|_| &self.changes)
    }
    pub fn canonical<'b>(&'b self, path: &'b str) -> &'b str {
        self.aliases.get(path).map_or(path, String::as_str)
    }
    pub(super) fn base_path<'b>(&'b self, path: &'b str) -> &'b str {
        self.changes
            .get(path)
            .and_then(|c| c.previous.as_deref())
            .unwrap_or(path)
    }
    pub fn entries(&self, path: &str) -> (Option<&'a Entry>, Option<&'a Entry>) {
        let path = self.canonical(path);
        let previous = self.base_path(path);
        (
            self.base.and_then(|s| s.files.get(previous)),
            self.at.files.get(path),
        )
    }
    /// What a person has read of a changed file: its name, mode and content on both sides.
    /// It is the same wherever the same change is shown. None where an edit could go unseen.
    pub fn change_id(&self, path: &str) -> Option<String> {
        let previous = self.base_path(path);
        let side = |shot: &Snapshot, path: &str| {
            let Some(entry) = shot.files.get(path) else {
                return Some("-".to_owned());
            };
            if shot.uncertain.contains(path) {
                return None;
            }
            let id = shot.content_id(path, entry)?;
            Some(format!("{:o} {id}", entry.mode))
        };
        // A path has no NUL.
        let (before, after) = (side(self.base?, previous)?, side(self.at, path)?);
        Some(format!("{previous}\0{path}\0{before}\0{after}"))
    }
    pub fn rows(&self, path: &str) -> Result<FileRows> {
        self.render(&mut self.reader.operation(), path)
    }
    pub(super) fn read(&self, op: &mut Operation<'_>, path: &str) -> Result<Arc<FileRows>> {
        let mut last = self.last.lock().unwrap();
        if let Some((_, file)) = last.as_ref().filter(|(p, _)| p == path) {
            return Ok(file.clone());
        }
        let file = Arc::new(self.render(op, path)?);
        *last = Some((path.into(), file.clone()));
        Ok(file)
    }
    pub(super) fn render(&self, op: &mut Operation<'_>, path: &str) -> Result<FileRows> {
        let (before, after) = self.entries(path);
        ensure!(
            before.is_some() || after.is_some(),
            "no such file: {}",
            diagnostic(path)
        );
        if let Some(base) = self.base {
            op.load(base, before)?;
        }
        op.load(self.at, after)?;
        let mut result = FileRows {
            before: before.cloned(),
            after: after.cloned(),
            ..Default::default()
        };
        let path = self.canonical(path);
        let previous = self.base_path(path);
        if self.at.changing.contains(path)
            || self.base.is_some_and(|s| s.changing.contains(previous))
        {
            result.notices.push(Notice::Changing);
        }
        if self.at.raw_filters.contains(path)
            || self.base.is_some_and(|s| s.raw_filters.contains(previous))
        {
            result.notices.push(Notice::RawFilter);
        }
        if self.at.uncertain.contains(path)
            || self.base.is_some_and(|s| s.uncertain.contains(previous))
        {
            result.notices.push(Notice::MaybeChanged);
        }
        let data = |entry: Option<&Entry>| -> &[u8] {
            entry
                .and_then(|e| op.blobs.get(&e.id))
                .map_or(&[], AsRef::as_ref)
        };
        let a = data(before);
        let b = data(after);
        let budgets = &op.reader.budgets;
        // The new file first, whose size a person means.
        let sides = [
            (false, after, Some(self.at), path),
            (true, before, self.base, previous),
        ];
        // It begins a sentence, unless it says what the old version is or has.
        let of = |old: bool, verb: &str, what: String| {
            Some(if old && after.is_some() {
                format!("The old version {verb} {what}")
            } else {
                what[..1].to_uppercase() + &what[1..]
            })
        };
        for (old, entry, shot, path) in sides {
            let Some(entry) = entry else { continue };
            let untracked = || shot.is_some_and(|s| s.untracked.iter().any(|p| p == path));
            let absent = entry.unavailable();
            let limit = if absent {
                budgets.file_bytes.min(budgets.diff_bytes)
            } else {
                budgets.diff_bytes
            } as u64;
            let reason = if entry.size > limit {
                over(size(entry.size), size(limit))
            } else if absent && untracked() && entry.size > budgets.extra_bytes as u64 {
                format!(
                    "{}, over the {} for a file that Git does not track. After git add the limit is {}",
                    size(entry.size),
                    size(budgets.extra_bytes as u64),
                    size(limit)
                )
            } else if absent {
                format!(
                    "{}. The working tree has more changed text than one version keeps",
                    size(entry.size)
                )
            } else {
                String::new()
            };
            if !reason.is_empty() {
                result.notices.push(Notice::Large);
                result.reason = of(old, "has", reason);
                return Ok(result);
            }
            if entry.mode == 0o160000 {
                result.notices.push(Notice::Submodule);
                result.reason = of(old, "is a", "submodule".into());
                return Ok(result);
            }
        }
        for (old, bytes) in [(false, b), (true, a)] {
            if bytes.contains(&0) {
                result.notices.push(Notice::Binary);
                result.reason = of(
                    old,
                    "is a",
                    format!("binary file, {}", size(bytes.len() as u64)),
                );
                return Ok(result);
            }
            let (mut count, mut longest) = (0, 0);
            for line in bytes.split_inclusive(|b| *b == b'\n') {
                count += 1;
                longest = longest.max(line.len());
            }
            let reason = if count > budgets.diff_lines {
                over(format!("{count} lines"), budgets.diff_lines.to_string())
            } else if longest > LONGEST_LINE {
                let has = format!("one line of {}", size(longest as u64));
                over(has, size(LONGEST_LINE as u64))
            } else {
                String::new()
            };
            if !reason.is_empty() {
                result.notices.push(Notice::Large);
                result.reason = of(old, "has", reason);
                return Ok(result);
            }
        }
        for bytes in [a, b] {
            if std::str::from_utf8(bytes).is_err() {
                result.notices.push(Notice::InvalidUtf8);
            }
            if bytes.starts_with(b"version https://git-lfs.github.com/spec/v1\n")
                && let Some(size) = String::from_utf8_lossy(bytes)
                    .lines()
                    .find_map(|l| l.strip_prefix("size ")?.parse().ok())
            {
                result.notices.push(Notice::Lfs(size));
            }
        }
        if a != b
            && a.split_inclusive(|b| *b == b'\n')
                .map(strip)
                .eq(b.split_inclusive(|b| *b == b'\n').map(strip))
        {
            result.notices.push(Notice::LineEndings);
        }
        result.rows = rows(a, b, self.base.is_some());
        op.check()?;
        Ok(result)
    }
}

// Above 100,000 lines Myers, because Histogram is quadratic where equal lines moved: 24 s
// for 300,000. The step that moves changes to better places is quadratic too, between
// equal lines, and only makes them read better.
fn compare(input: &InternedInput<&[u8]>) -> Diff {
    if input.before.len().max(input.after.len()) > 100_000 {
        return Diff::compute(Algorithm::Myers, input);
    }
    let mut diff = Diff::compute(Algorithm::Histogram, input);
    diff.postprocess_lines(input);
    diff
}

pub(super) fn strip(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
}

/// Where the lines from `first` to `last` of the old text begin in the new one. None if
/// one of them changed, or if equal lines leave open which of them are meant.
pub(super) fn kept(a: &[u8], b: &[u8], [first, last]: [usize; 2], limit: usize) -> Option<usize> {
    fn lines(text: &[u8]) -> Vec<&[u8]> {
        text.split_inclusive(|b| *b == b'\n').map(strip).collect()
    }
    let (old, new) = (lines(a), lines(b));
    let start = first.checked_sub(1)?;
    let seen = old.get(start..last).filter(|seen| !seen.is_empty())?;
    // All that changed is below them, or all of it is above them.
    let same = |pairs: &mut dyn Iterator<Item = (&&[u8], &&[u8])>| {
        pairs.take_while(|(a, b)| a == b).count()
    };
    if last <= same(&mut old.iter().zip(&new)) {
        return Some(first);
    }
    if old.len() - start <= same(&mut old.iter().rev().zip(new.iter().rev())) {
        return Some(new.len() - (old.len() - start) + 1);
    }
    if old.len().max(new.len()) > limit {
        return None;
    }
    // With changes on both sides a diff can take equal lines for one another.
    let once = |text: &[&[u8]]| {
        text.windows(seen.len())
            .filter(|w| *w == seen)
            .take(2)
            .count()
            == 1
    };
    if !once(&old) || !once(&new) {
        return None;
    }
    let input = InternedInput::new(a, b);
    let diff = compare(&input);
    let mut at = first;
    for hunk in diff.hunks() {
        let (from, to) = (hunk.before.start as usize, hunk.before.end as usize);
        if from >= last {
            break;
        }
        if to > start {
            return None;
        }
        at = hunk.after.end as usize + first - to;
    }
    Some(at)
}

#[test]
fn only_the_very_lines_are_kept() {
    let find = |old: &[String], new: &[String], lines| {
        kept(
            old.concat().as_bytes(),
            new.concat().as_bytes(),
            lines,
            1000,
        )
    };
    let some = |name: &str, n: usize| (1..=n).map(|i| format!("{name} {i}\n")).collect::<Vec<_>>();
    let edit = |text: &[String], line: usize| {
        let mut text = text.to_vec();
        text[line - 1] = "changed\n".into();
        text
    };
    // The block on screen is in the file twice, and a line of it changes.
    let block = some("block", 50);
    let twice = [some("a", 100), block.clone(), some("b", 100), block].concat();
    assert_eq!(find(&twice, &edit(&twice, 121), [106, 140]), None);
    assert_eq!(find(&twice, &edit(&twice, 271), [106, 140]), Some(106));
    assert_eq!(find(&twice, &edit(&twice, 121), [256, 290]), Some(256));
    // Another line of the file becomes what the changed one was.
    let mut swapped = twice.clone();
    swapped[270] = "other\n".into();
    let mut after = swapped.clone();
    after.swap(120, 270);
    assert_eq!(find(&swapped, &after, [106, 140]), None);
    // Equal lines, with one of them changed, and with changes on both sides.
    for line in ["{ \"count\": 0 },\n", "\n"] {
        let equal = vec![line.to_owned(); 300];
        assert_eq!(find(&equal, &edit(&equal, 166), [151, 190]), None);
        assert_eq!(find(&equal, &edit(&equal, 200), [151, 190]), Some(151));
        let both = edit(&edit(&equal, 100), 200);
        assert_eq!(find(&equal, &both, [151, 190]), None);
    }
    // Lines that are nowhere else are found between changes, and not in two pieces.
    let old = some("line", 300);
    let mut new = edit(&edit(&old, 5), 280);
    new.splice(10..12, some("new", 9));
    assert_eq!(find(&old, &new, [101, 140]), Some(108));
    new.insert(120, "between\n".into());
    assert_eq!(find(&old, &new, [101, 140]), None);
    // A line can come after the last one, which had no end.
    assert_eq!(kept(b"a\nb", b"a\nb\nc", [1, 2], 9), Some(1));
    assert_eq!(kept(b"a\nb", b"0\na\nb\n", [2, 2], 9), Some(3));
    assert_eq!(kept(b"a\n", b"", [1, 1], 9), None);
    assert_eq!(kept(b"a\n", b"a\n", [1, 2], 9), None);
}

fn rows(a: &[u8], b: &[u8], paired: bool) -> Vec<Row> {
    let mut old = a.split_inclusive(|b| *b == b'\n');
    let mut new = b.split_inclusive(|b| *b == b'\n');
    let mut result = Vec::new();
    let mut push = |line: &[u8], base, head| {
        let content = strip(line);
        result.push(Row {
            base,
            head,
            text: String::from_utf8_lossy(content).into_owned(),
            ending: ["", "\n", "\r\n"][line.len() - content.len()],
        });
    };
    let (mut i, mut j) = (0, 0);
    if paired && a != b {
        let input = InternedInput::new(a, b);
        let diff = compare(&input);
        for hunk in diff.hunks() {
            while i < hunk.before.start as usize {
                old.next();
                i += 1;
                j += 1;
                push(new.next().unwrap(), Some(i), Some(j));
            }
            while i < hunk.before.end as usize {
                i += 1;
                push(old.next().unwrap(), Some(i), None);
            }
            while j < hunk.after.end as usize {
                j += 1;
                push(new.next().unwrap(), None, Some(j));
            }
        }
    }
    for line in new {
        i += 1;
        j += 1;
        push(line, paired.then_some(i), Some(j));
    }
    result
}
