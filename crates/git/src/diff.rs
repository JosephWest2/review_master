use super::*;
use gix_imara_diff::{Algorithm, Diff, InternedInput};
use std::collections::HashMap;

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
    pub ending: String,
}
#[derive(Debug, Serialize)]
pub struct SplitRow<'a> {
    pub left: Option<&'a Row>,
    pub right: Option<&'a Row>,
}
#[derive(Default, Debug, Serialize)]
pub struct FileRows {
    pub before: Option<Entry>,
    pub after: Option<Entry>,
    pub notices: Vec<Notice>,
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

pub struct Comparison<'a> {
    reader: &'a Reader,
    pub at: &'a Snapshot,
    pub base: Option<&'a Snapshot>,
    pub(super) changes: BTreeMap<String, Change>,
    aliases: BTreeMap<String, String>,
    pub notices: Vec<Notice>,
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
        let mut view = Self {
            reader: op.reader,
            at,
            base,
            changes: BTreeMap::new(),
            aliases: BTreeMap::new(),
            notices: vec![],
        };
        let Some(old) = base else { return Ok(view) };
        let mut deleted = BTreeMap::<_, Vec<_>>::new();
        for (path, entry) in &old.files {
            op.check()?;
            if !at.files.contains_key(path) {
                if !entry.unavailable() {
                    deleted.entry(&entry.id).or_default().push(path);
                }
                view.changes.insert(
                    path.clone(),
                    Change {
                        status: Status::Deleted,
                        previous: None,
                    },
                );
            }
        }
        for (path, entry) in &at.files {
            op.check()?;
            let status = match old.files.get(path) {
                Some(before)
                    if before.mode == entry.mode
                        && old
                            .content_id(path, before)
                            .is_some_and(|id| Some(id) == at.content_id(path, entry)) =>
                {
                    continue;
                }
                Some(_) => Status::Modified,
                None => {
                    if let Some(from) = deleted.get_mut(&entry.id).and_then(Vec::pop) {
                        view.rename(from, path);
                        continue;
                    }
                    Status::Added
                }
            };
            view.changes.insert(
                path.clone(),
                Change {
                    status,
                    previous: None,
                },
            );
        }
        let paths = |status| {
            view.changes
                .iter()
                .filter(|(_, c)| c.status == status)
                .map(|(p, _)| p.clone())
                .collect::<Vec<_>>()
        };
        let removed = paths(Status::Deleted);
        let added = paths(Status::Added);
        if !added.is_empty() && !removed.is_empty() {
            let size: u64 = removed
                .iter()
                .map(|p| old.files[p].size)
                .chain(added.iter().map(|p| at.files[p].size))
                .fold(0, u64::saturating_add);
            if removed.len().saturating_mul(added.len()) > op.reader.budgets.rename_pairs
                || size > op.reader.budgets.batch_bytes as u64
            {
                view.notices.push(Notice::RenameLimit);
            } else {
                op.load(old, removed.iter().map(|p| &old.files[p]))?;
                op.load(at, added.iter().map(|p| &at.files[p]))?;
                let mut pairs = vec![];
                for from in &removed {
                    for to in &added {
                        op.check()?;
                        if let (Some(a), Some(b)) = (
                            op.blobs.get(&old.files[from].id),
                            op.blobs.get(&at.files[to].id),
                        ) {
                            let score = similarity(a, b);
                            if score >= op.reader.budgets.similarity {
                                pairs.push((std::cmp::Reverse(score), from, to));
                            }
                        }
                    }
                }
                pairs.sort();
                for (_, from, to) in pairs {
                    if view.changes.contains_key(from) && view.changes[to].status == Status::Added {
                        view.rename(from, to);
                    }
                }
            }
        }
        let mut uncertain = at.uncertain.iter().chain(&old.uncertain);
        if uncertain.any(|p| !view.changes.contains_key(view.canonical(p))) {
            view.notices.push(Notice::MaybeChanged);
        }
        op.check()?;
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
    pub fn rows(&self, path: &str) -> Result<FileRows> {
        self.render(&mut self.reader.operation(), path)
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
        for entry in [before, after].into_iter().flatten() {
            if entry.unavailable() || entry.size > op.reader.budgets.diff_bytes as u64 {
                result.notices.push(Notice::Large);
                return Ok(result);
            }
            if entry.mode == 0o160000 {
                result.notices.push(Notice::Submodule);
                return Ok(result);
            }
        }
        for bytes in [a, b] {
            if bytes.contains(&0) {
                result.notices.push(Notice::Binary);
                return Ok(result);
            }
            if bytes.split_inclusive(|b| *b == b'\n').count() > op.reader.budgets.diff_lines {
                result.notices.push(Notice::Large);
                return Ok(result);
            }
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

// Git's similarity measure counts bytes in common spans, breaking on LF
// or after 64 bytes. No line alignment is needed for the explorer.
fn similarity(a: &[u8], b: &[u8]) -> usize {
    let size = a.len().max(b.len());
    if size == 0 || a.len().min(b.len()) * 2 < size {
        return 0;
    }
    fn spans(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
        bytes
            .split_inclusive(|b| *b == b'\n')
            .flat_map(|line| line.chunks(64))
    }
    let mut counts = HashMap::new();
    for span in spans(a) {
        *counts.entry(span).or_insert(0usize) += 1;
    }
    let mut common = 0;
    for span in spans(b) {
        if let Some(n) = counts.get_mut(span)
            && *n > 0
        {
            *n -= 1;
            common += span.len();
        }
    }
    common * 100 / size
}

pub(super) fn strip(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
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
            ending: String::from_utf8_lossy(&line[content.len()..]).into_owned(),
        });
    };
    let (mut i, mut j) = (0, 0);
    if paired && a != b {
        let input = InternedInput::new(a, b);
        let mut diff = Diff::compute(Algorithm::Histogram, &input);
        diff.postprocess_lines(&input);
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
