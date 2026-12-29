//! Search the same immutable bytes used by the viewer, with backpressure
//! from the consumer and cancellation between bounded Git batches.
use super::*;
use axum::{
    body::Body,
    response::{IntoResponse, Response},
};
use regex::{Regex, RegexBuilder};
use rvw_git::Snapshot;
use serde_json::json;
use std::{
    cmp::Reverse,
    collections::VecDeque,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Query {
    text: String,
    lacks: String,
    case_sensitive: bool,
    word: bool,
    // The text is a name `f` picked up, which Whole word keeps whole: `$`
    // counts as part of a name, as the client reads names.
    name: bool,
    regex: bool,
    path: Option<String>,
    directory: String,
    /// The open file. The folders around it are searched first.
    near: String,
    changed_only: bool,
    files_only: bool,
}

impl Query {
    fn patterns(&self) -> Result<(Pattern, Option<Regex>)> {
        // A negative filter needs evidence from a readable file. Test both
        // literals in one scan so an omitted file can never pass by default.
        let lacks = if self.lacks.is_empty() {
            None
        } else {
            if !self.files_only || self.path.is_some() || self.lacks.len() > 4096 {
                return Err(invalid(
                    "Lacks takes up to 4096 bytes of text in a file filter",
                ));
            }
            Some(
                RegexBuilder::new(&regex::escape(&self.lacks))
                    .case_insensitive(true)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| invalid(e.to_string()))?,
            )
        };
        if (self.text.is_empty() && lacks.is_none()) || self.text.len() > 4096 {
            return Err(invalid("Enter 1 to 4096 bytes of search text"));
        }
        let mut pattern = if self.regex {
            self.text.clone()
        } else {
            regex::escape(&self.text)
        };
        // Whole word on literal text needs a boundary only at an edge that is
        // a word character, so text that starts or ends with punctuation is
        // found as typed. A name with `$` is checked as a name below.
        let names = self.word && self.name && !self.regex && !self.text.chars().all(word_character);
        if self.word && !self.text.is_empty() && !names {
            if self.regex {
                pattern = format!(r"\b(?:{pattern})\b");
            } else {
                let edge = |c: Option<char>| {
                    if c.is_some_and(word_character) {
                        r"\b"
                    } else {
                        ""
                    }
                };
                pattern = format!(
                    "{}{pattern}{}",
                    edge(self.text.chars().next()),
                    edge(self.text.chars().next_back())
                );
            }
        }
        let positive = RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(1 << 20)
            .build()
            .map_err(|e| invalid(e.to_string()))?;
        Ok((
            Pattern {
                re: positive,
                names,
            },
            lacks,
        ))
    }
}

fn word_character(c: char) -> bool {
    regex_syntax::is_word_character(c)
}
// `$` is part of a name too (`$foo`, `foo$`), as the client reads names.
fn name_character(c: char) -> bool {
    c == '$' || word_character(c)
}

/// The search pattern. For a name with `$` that `f` picked up, a match
/// that begins or ends with a name character must not continue a longer
/// name, and an edge of punctuation needs nothing.
#[derive(Clone)]
pub(crate) struct Pattern {
    re: Regex,
    names: bool,
}
impl Pattern {
    fn whole(text: &str, start: usize, end: usize) -> bool {
        let found = &text[start..end];
        let joins = |edge: Option<char>, next: Option<char>| {
            edge.is_some_and(name_character) && next.is_some_and(name_character)
        };
        !joins(found.chars().next(), text[..start].chars().next_back())
            && !joins(found.chars().next_back(), text[end..].chars().next())
    }
    fn find_at<'t>(&self, text: &'t str, mut at: usize) -> Option<regex::Match<'t>> {
        while let Some(m) = self.re.find_at(text, at) {
            if !self.names || Self::whole(text, m.start(), m.end()) {
                return Some(m);
            }
            at = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }
    fn find<'t>(&self, text: &'t str) -> Option<regex::Match<'t>> {
        self.find_at(text, 0)
    }
    fn is_match(&self, text: &str) -> bool {
        self.find(text).is_some()
    }
    fn find_iter<'a, 't: 'a>(
        &'a self,
        text: &'t str,
    ) -> Box<dyn Iterator<Item = regex::Match<'t>> + 'a> {
        if !self.names {
            return Box::new(self.re.find_iter(text));
        }
        // Literal text is never empty, so each match moves past the last.
        let mut at = 0;
        Box::new(std::iter::from_fn(move || {
            let m = self.find_at(text, at)?;
            at = m.end();
            Some(m)
        }))
    }
}

type Sender = mpsc::Sender<Vec<u8>>;
fn send(tx: &Sender, data: impl Serialize) -> Result<()> {
    send_bytes(tx, json(data)?)
}
fn send_bytes(tx: &Sender, mut line: Vec<u8>) -> Result<()> {
    line.push(b'\n');
    tx.blocking_send(line)
        .map_err(|_| invalid("Search stopped"))
}

impl Api {
    pub(crate) async fn search(&self, mut input: Value) -> Result<Response> {
        let (scope, revision) = self
            .viewer_subject(
                input
                    .as_object_mut()
                    .ok_or_else(|| invalid("Expected a search object"))?,
            )
            .await?;
        let query: Query = decode(input)?;
        let (pattern, lacks) = query.patterns()?;
        let permit = self
            .viewer
            .searches
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        let code = self.code.clone();
        let viewer = self.viewer.clone();
        let (tx, rx) = mpsc::channel(4);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let run = || {
                let reader = code.reader(&scope).map_err(read_error)?;
                if let Some(path) = &query.path {
                    return viewer.cache.with_rows(&reader, &revision, path, |rows| {
                        file_matches(rows, path, pattern, &tx)
                    });
                }
                with_view(&reader, &revision, |view| {
                    scan(&reader, view, query, pattern, lacks, &tx)
                })
            };
            if let Err(error) = run() {
                let _ = send(&tx, json!({"error":error.to_string()}));
            }
        });
        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv()
                .await
                .map(|bytes| (Ok::<_, std::io::Error>(bytes), rx))
        });
        Ok((
            [
                ("content-type", "application/x-ndjson"),
                ("cache-control", "no-store"),
            ],
            Body::from_stream(stream),
        )
            .into_response())
    }
}

/// The part of a line that a list shows, with the byte `at`, and how many
/// characters come before that byte.
fn preview(text: &str, at: usize) -> (String, usize) {
    let start = text.floor_char_boundary(at.saturating_sub(64));
    let shown = text[start..].chars().take(180).collect();
    (shown, text[start..at].chars().count())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lines {
    side: Which,
    places: Vec<Use>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Use {
    path: String,
    line: usize,
    column: usize,
}

/// The text at each place, for the parser's uses, which are only positions. It
/// comes from the same snapshot, so the name is still there.
pub(super) fn source_lines(reader: &Reader, revision: &Revision, req: Lines) -> Result<Vec<u8>> {
    if req.places.len() > 256 {
        return Err(invalid("Ask for at most 256 lines"));
    }
    let (head, base) = reader.saved(revision).map_err(read_error)?;
    let snapshot = match req.side {
        Which::Head => &head,
        Which::Base => base.as_ref().ok_or_else(|| invalid("No base snapshot"))?,
    };
    let mut lines = vec![None; req.places.len()];
    let mut paths: Vec<_> = req.places.iter().map(|p| p.path.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    while !paths.is_empty() {
        let mut bytes = 0;
        let size = |path: &str| snapshot.files().get(path).map_or(0, |e| e.size);
        let more = paths.iter().skip(1).take_while(|path| {
            bytes += size(path);
            bytes < 2 << 20
        });
        let batch: Vec<_> = paths.drain(..1 + more.count()).collect();
        let texts = reader.text_batch(snapshot, &batch).map_err(read_error)?;
        for (at, text) in req.places.iter().zip(&mut lines) {
            let Some(source) = texts.get(at.path.as_str()) else {
                continue;
            };
            let line = std::str::from_utf8(source)
                .ok()
                .and_then(|source| source.lines().nth(at.line.checked_sub(1)?));
            *text = line.and_then(|line| {
                let (start, _) = line.char_indices().nth(at.column.checked_sub(1)?)?;
                Some(preview(line, start).0.trim().to_owned())
            });
        }
    }
    json(json!({ "lines": lines }))
}

// Borrow the open file's cached rows, including deletions, without rebuilding
// its diff on each keystroke. Serialize borrowed hits directly in bounded batches.
fn file_matches(rows: &[rvw_git::Row], path: &str, pattern: Pattern, tx: &Sender) -> Result<()> {
    #[derive(Serialize)]
    struct Hit<'a> {
        path: &'a str,
        side: &'static str,
        line: usize,
        start: usize,
        end: usize,
        // The new line that an old one comes before.
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<usize>,
    }
    #[derive(Serialize)]
    struct Batch<'a> {
        hits: Vec<Hit<'a>>,
    }
    let mut batch = Batch { hits: Vec::new() };
    let mut remaining = 100_000;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut next = 1;
    'scan: for row in rows {
        if tx.is_closed() || Instant::now() > deadline {
            return Err(invalid("Search stopped. Narrow the query."));
        }
        let (side, line) = match (row.head, row.base) {
            (Some(n), _) => {
                next = n + 1;
                ("head", n)
            }
            (_, Some(n)) => ("base", n),
            _ => continue,
        };
        let (mut offset, mut column) = (0, 0);
        for m in pattern.find_iter(&row.text) {
            column += row.text[offset..m.start()].chars().count();
            let end = column + m.as_str().chars().count();
            if batch.hits.len() == 4096 {
                send(tx, &batch)?;
                batch.hits.clear();
            }
            batch.hits.push(Hit {
                path,
                side,
                line,
                start: column,
                end,
                before: row.head.is_none().then_some(next),
            });
            remaining -= 1;
            if remaining == 0 {
                break 'scan;
            }
            offset = m.end();
            column = end;
        }
    }
    // The viewer needs the final count to mark matches. A separate short
    // write for the completion record can wait for a delayed TCP ACK.
    let done = json(json!({"done":true,"limited":remaining==0,"skipped":0}))?;
    if batch.hits.is_empty() {
        return send_bytes(tx, done);
    }
    let mut last = json(batch)?;
    last.push(b'\n');
    last.extend(done);
    send_bytes(tx, last)
}

/// The most results of a search over all files.
const RESULTS: usize = 10_000;
/// How many batches are read at once.
fn lanes() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

/// How much of a file that is too large for a search says whether it is text.
/// Git goes by as much.
const START: usize = 8000;

struct Scan<'a> {
    reader: &'a Reader,
    snapshot: &'a Snapshot,
    q: Query,
    pattern: Pattern,
    lacks: Option<Regex>,
    tx: &'a Sender,
    deadline: Instant,
}

impl Scan<'_> {
    fn check(&self) -> Result<()> {
        if self.tx.is_closed() || Instant::now() > self.deadline {
            return Err(invalid("Search stopped. Narrow the query."));
        }
        Ok(())
    }

    /// The matches in these files, and the files that are too large to read here.
    fn read<'p>(&self, paths: &[&'p str]) -> Result<(Vec<Value>, Vec<&'p str>)> {
        let (mut hits, mut large) = (vec![], vec![]);
        self.check()?;
        let batch = self.reader.text_batch(self.snapshot, paths);
        let batch = batch.map_err(read_error)?;
        for path in paths {
            self.check()?;
            let Some(bytes) = batch.get(path) else {
                large.push(*path);
                continue;
            };
            let Some(text) = text(bytes) else { continue };
            if self.q.files_only {
                let lacks = self.lacks.as_ref();
                if self.pattern.is_match(text) && !lacks.is_some_and(|re| re.is_match(text)) {
                    hits.push(json!(path));
                }
            } else if self.q.regex || self.pattern.is_match(text) {
                for (index, line) in text.lines().enumerate() {
                    if index % 512 == 0 {
                        self.check()?;
                    }
                    if let Some(m) = self.pattern.find(line) {
                        let start = line[..m.start()].chars().count();
                        let (preview, offset) = preview(line, m.start());
                        hits.push(json!({"path":path,"side":"head","line":index + 1,
                            "start":start,"end":start+m.as_str().chars().count(),
                            "preview":preview,"offset":offset}));
                    }
                    if hits.len() == RESULTS {
                        return Ok((hits, large));
                    }
                }
            }
        }
        Ok((hits, large))
    }

    /// How many of these files are text by their first bytes, or cannot be read to
    /// know. The page has all matches before this.
    fn texts(&self, paths: &[&str]) -> usize {
        let is_text = |path: &&&str| {
            self.check().ok()?;
            let start = self.reader.start(self.snapshot, path, START).ok()?;
            // The last character can be cut.
            let whole = std::str::from_utf8(&start).map_err(|e| e.error_len());
            Some(!start.contains(&0) && !matches!(whole, Err(Some(_))))
        };
        let count = |part: &[&str]| {
            let texts = part.iter().filter(|path| is_text(path).unwrap_or(true));
            texts.count()
        };
        std::thread::scope(|threads| {
            let parts = paths.chunks(paths.len().div_ceil(lanes()).max(1));
            let parts: Vec<_> = parts.map(|part| threads.spawn(|| count(part))).collect();
            parts.into_iter().map(|part| part.join().unwrap_or(0)).sum()
        })
    }
}

fn text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!bytes.contains(&0)).then_some(text)
}

fn scan(
    reader: &Reader,
    view: &Comparison<'_>,
    q: Query,
    pattern: Pattern,
    lacks: Option<Regex>,
    tx: &Sender,
) -> Result<()> {
    let reader = &reader.of_many();
    let dir = q.directory.trim_matches('/');
    let mut files: Vec<_> = view
        .at
        .files()
        .iter()
        .filter(|(name, entry)| {
            // A link or a submodule has no text of its own to skip.
            matches!(entry.mode, 0o100644 | 0o100755)
                && (dir.is_empty()
                    || name
                        .strip_prefix(dir)
                        .is_some_and(|rest| rest.starts_with('/')))
                && (!q.changed_only
                    || view
                        .changed_paths()
                        .is_some_and(|changes| changes.contains_key(*name)))
        })
        .map(|(name, entry)| (name.as_str(), entry.size))
        .collect();
    let folder = q.near.rsplit_once('/').map_or("", |(folder, _)| folder);
    let shared = |path: &str| {
        let folders = path.split('/').zip(folder.split('/'));
        folders.take_while(|(a, b)| a == b).count()
    };
    files.sort_by_key(|(path, _)| Reverse(shared(path)));
    let scan = Scan {
        reader,
        snapshot: view.at,
        q,
        pattern,
        lacks,
        tx,
        deadline: Instant::now() + Duration::from_secs(30),
    };
    let budgets = reader.budgets();
    // Most of the time goes to Git and to checking what it read, so several
    // batches are read at once. Their matches are sent in the order of the files.
    let lanes = lanes();
    std::thread::scope(|threads| {
        let mut reading = VecDeque::new();
        let (mut next, mut read, mut percent) = (0, 0, 0);
        let (mut remaining, mut large) = (RESULTS, vec![]);
        while remaining > 0 {
            while next < files.len() && reading.len() < lanes {
                let limit = if next == 0 { 64 } else { 512 };
                let mut bytes = 0;
                let batch = files[next..].iter().take(limit).take_while(|(_, size)| {
                    let room = bytes < budgets.batch_bytes.min(2 << 20) as u64;
                    bytes += size.min(&(budgets.diff_bytes as u64));
                    room
                });
                let paths: Vec<_> = batch.map(|(path, _)| *path).collect();
                next += paths.len();
                let scan = &scan;
                reading.push_back(threads.spawn(move || (paths.len(), scan.read(&paths))));
            }
            let Some(batch) = reading.pop_front() else {
                break;
            };
            let (count, found) = batch.join().map_err(|_| invalid("Search failed"))?;
            let (mut hits, unread) = found?;
            hits.truncate(remaining);
            remaining -= hits.len();
            large.extend(unread);
            read += count;
            let done = read * 100 / files.len();
            if !hits.is_empty() || done > percent {
                percent = done;
                send(tx, json!({"hits":hits,"percent":percent}))?;
            }
        }
        let skipped = scan.texts(&large);
        send(
            tx,
            json!({"done":true,"limited":remaining==0,"skipped":skipped}),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_git::DirectoryStore;
    use std::fs;

    fn records(chunk: &[u8]) -> impl Iterator<Item = Value> + '_ {
        assert!(chunk.ends_with(b"\n"));
        std::str::from_utf8(chunk)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
    }

    #[test]
    fn file_search_sends_completion_with_the_last_hits() {
        let pattern = Pattern {
            re: Regex::new("x").unwrap(),
            names: false,
        };
        for count in [0, 4000, 4096, 4097, 20_000, 100_001] {
            let row = rvw_git::Row {
                base: Some(3),
                head: None,
                text: format!("🦀{}", "x".repeat(count)),
                ending: "",
            };
            let (tx, mut rx) = mpsc::channel(32);
            file_matches(&[row], "f", pattern.clone(), &tx).unwrap();
            let total = count.min(100_000);
            assert_eq!(rx.len(), total.div_ceil(4096).max(1));
            let mut seen = 0;
            while let Ok(chunk) = rx.try_recv() {
                let mut lines = records(&chunk);
                if count > 0 {
                    let batch = lines.next().unwrap();
                    let hits = batch["hits"].as_array().unwrap();
                    assert_eq!(hits.len(), (total - seen).min(4096));
                    assert_eq!(hits[0]["side"], "base");
                    assert_eq!(hits[0]["before"], 1);
                    assert_eq!(hits[0]["start"], seen + 1);
                    seen += hits.len();
                    assert_eq!(hits.last().unwrap()["end"], seen + 1);
                }
                if rx.is_empty() {
                    assert_eq!(
                        lines.next().unwrap(),
                        json!({"done":true,"limited":count >= 100_000,"skipped":0})
                    );
                }
                assert!(lines.next().is_none());
            }
            assert_eq!(seen, total);
        }
    }

    #[test]
    fn whole_word_takes_dollar_names_and_punctuated_text() {
        let search = |name: bool, text: &str, line: &str| {
            let q: Query =
                decode(json!({"text": text, "word": true, "name": name, "case_sensitive": true}))
                    .unwrap();
            let re = q.patterns().unwrap().0;
            re.find_iter(line).map(|m| m.start()).collect::<Vec<_>>()
        };
        // A name `f` picked up.
        let named = |text, line| search(true, text, line);
        let line = "const $foo = $; let foo$ = $foo + $ + $foobar + a$foo;";
        assert_eq!(named("$foo", line), [6, 27]);
        assert_eq!(named("$", line), [13, 34]);
        assert_eq!(named("foo$", line), [20]);
        assert_eq!(named("$foo", "$foo$ $foo"), [6]);
        assert_eq!(named("len", "len + length + $len"), [0, 16]);
        // Typed or selected text finds everything the word boundary found,
        // and text that starts or ends with punctuation.
        let typed = |text, line| search(false, text, line);
        assert_eq!(typed("e.attr", "this.$e.attr(1); $e.attr(2)"), [6, 18]);
        assert_eq!(
            typed("outer.item", "($outer.item(i)).apply($outer.item(i))"),
            [2, 24]
        );
        assert_eq!(
            typed("KUBE_ROOT/build", r#"source "$KUBE_ROOT/build/x.sh""#),
            [9]
        );
        assert_eq!(typed("foo$", "use foo$0::Foo; foo$"), [4, 16]);
        assert_eq!(typed("a.b(c) && a.b(c)", "if (a.b(c) && a.b(c)) {"), [4]);
        assert_eq!(typed("len", "len + length + $len"), [0, 16]);
    }

    #[test]
    fn lacks_is_bounded_and_only_for_file_filters() {
        let valid = |input| decode::<Query>(input).unwrap().patterns().is_ok();
        assert!(!valid(json!({"files_only":true,"text":"","lacks":""})));
        assert!(!valid(json!({"text":"one","lacks":"two"})));
        assert!(!valid(
            json!({"files_only":true,"lacks":"two","path":"lib/f"})
        ));
        assert!(valid(json!({"files_only":true,"lacks":"é".repeat(2048)})));
        assert!(!valid(json!({"files_only":true,"lacks":"é".repeat(2049)})));
    }

    #[test]
    fn batches_that_are_read_at_once_come_in_order() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let store = Arc::new(DirectoryStore::new(objects.path()).unwrap());
        let reader = Reader::new(root.path(), store).unwrap();
        // Each large file nearly fills a batch. The small ones after them end sooner.
        for i in 0..12 {
            let lines = if i % 3 == 0 { 290_000 } else { 1 };
            let text = "filler\n".repeat(lines) + "pear\n";
            fs::write(root.path().join(format!("f{i:02}")), text).unwrap();
        }
        // The page shows a file of this size, but a search does not read it. Its first
        // bytes end within a character.
        let large = "fi\u{e9}rement\n".repeat(300_000) + "pear\n";
        fs::write(root.path().join("large"), large).unwrap();
        // Nobody misses a match in these.
        fs::write(root.path().join("picture"), vec![0; 3 << 20]).unwrap();
        fs::write(root.path().join("icon"), [0; 9]).unwrap();
        let head = reader.snapshot("WORKTREE").unwrap();
        let view = reader.compare(&head, None).unwrap();
        let q: Query = decode(json!({"text":"pear"})).unwrap();
        let (re, lacks) = q.patterns().unwrap();
        let (tx, mut rx) = mpsc::channel(32);
        scan(&reader, &view, q, re, lacks, &tx).unwrap();
        drop(tx);
        let (mut paths, mut percents) = (vec![], vec![]);
        while let Ok(chunk) = rx.try_recv() {
            for batch in records(&chunk) {
                if batch["done"] == true {
                    assert_eq!(batch["skipped"], 1);
                    continue;
                }
                percents.push(batch["percent"].as_u64().unwrap());
                let hits = batch["hits"].as_array().unwrap().iter();
                paths.extend(hits.map(|hit| hit["path"].as_str().unwrap().to_owned()));
            }
        }
        let expected: Vec<_> = (0..12).map(|i| format!("f{i:02}")).collect();
        assert_eq!(paths, expected);
        assert!(percents.len() > 2 && percents.is_sorted());
        assert_eq!(percents.last(), Some(&100));
    }

    #[test]
    fn search_uses_saved_bytes_and_reports_scalar_columns() {
        let root = tempfile::tempdir().unwrap();
        let objects = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            root.path(),
            Arc::new(DirectoryStore::new(objects.path()).unwrap()),
        )
        .unwrap();
        fs::create_dir(root.path().join("lib")).unwrap();
        let file = root.path().join("lib/f");
        fs::write(&file, "🦀 pear PEAR pears\r\npear").unwrap();
        fs::write(root.path().join("g"), "pear").unwrap();
        fs::write(root.path().join("empty"), "").unwrap();
        fs::write(root.path().join("binary"), b"other\x00text").unwrap();
        fs::write(root.path().join("invalid"), b"other\xfftext").unwrap();
        std::os::unix::fs::symlink("g", root.path().join("link")).unwrap();
        fs::write(root.path().join("literal"), "a.*b").unwrap();
        fs::write(root.path().join("deleted"), "pear").unwrap();
        let before = reader.snapshot("WORKTREE").unwrap();
        fs::remove_file(root.path().join("deleted")).unwrap();
        fs::write(&file, "🦀 pear PEAR pears\r\npear\n").unwrap();
        let head = reader.snapshot("WORKTREE").unwrap();
        fs::write(&file, "replaced").unwrap();
        let view = reader.compare(&head, Some(&before)).unwrap();
        let run = |input| {
            let q: Query = decode(input).unwrap();
            let (re, lacks) = q.patterns().unwrap();
            let (tx, mut rx) = mpsc::channel(8);
            if let Some(path) = &q.path {
                file_matches(&view.rows(path).unwrap().rows, path, re, &tx).unwrap();
            } else {
                scan(&reader, &view, q, re, lacks, &tx).unwrap();
            }
            let mut hits = vec![];
            loop {
                for batch in records(&rx.try_recv().unwrap()) {
                    if batch["done"] == true {
                        assert_eq!(batch["skipped"], 0);
                        return hits;
                    }
                    hits.extend(batch["hits"].as_array().unwrap().iter().cloned());
                }
            }
        };
        let found = run(json!({"text":"pear","path":"lib/f","word":true}));
        assert_eq!(found[0]["start"], 2);
        assert_eq!(found[1]["end"], 11);
        assert_eq!(found.iter().filter(|h| h["line"] == 1).count(), 2);
        let found =
            run(json!({"text":"^pear$","regex":true,"case_sensitive":true,"directory":"lib/"}));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["line"], 2);
        // A list says where the match is in the part of the line that it shows.
        let found = run(json!({"text":"PEARS","directory":"lib"}));
        assert_eq!(found[0]["preview"], "🦀 pear PEAR pears");
        assert_eq!(found[0]["offset"], 12);
        assert_eq!(
            run(json!({"text":"pear","changed_only":true,"files_only":true})),
            vec![json!("lib/f")]
        );
        assert_eq!(
            run(json!({"text":"PEAR","case_sensitive":true,"files_only":true})),
            vec![json!("lib/f")]
        );
        assert_eq!(
            run(json!({"text":"pear","files_only":true})),
            vec![json!("g"), json!("lib/f")]
        );
        // First the folders around the open file.
        assert_eq!(
            run(json!({"text":"pear","files_only":true,"near":"lib/new/file"})),
            vec![json!("lib/f"), json!("g")]
        );
        assert_eq!(
            run(json!({"lacks":"PeAr","files_only":true})),
            vec![json!("empty"), json!("literal")]
        );
        assert_eq!(
            run(json!({"lacks":".*","files_only":true})),
            vec![json!("empty"), json!("g"), json!("lib/f")]
        );
        assert_eq!(
            run(json!({"text":"PEAR","lacks":"PeArS","files_only":true})),
            vec![json!("g")]
        );
        // Nobody reads the answer any more.
        let q: Query = decode(json!({"text":"pear"})).unwrap();
        let (re, lacks) = q.patterns().unwrap();
        let (tx, rx) = mpsc::channel(8);
        drop(rx);
        assert!(scan(&reader, &view, q, re, lacks, &tx).is_err());
        assert!(
            run(json!({"text":"pear","lacks":"pears","files_only":true,"changed_only":true}))
                .is_empty()
        );
        assert_eq!(
            run(json!({"lacks":"REPLACED","files_only":true,"changed_only":true})),
            vec![json!("lib/f")]
        );
    }
}
