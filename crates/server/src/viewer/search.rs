//! Search the same immutable bytes used by the viewer, with backpressure
//! from the consumer and cancellation between bounded Git batches.
use super::*;
use axum::{
    body::Body,
    response::{IntoResponse, Response},
};
use regex::{Regex, RegexBuilder};
use serde_json::json;
use std::time::{Duration, Instant};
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

struct Results<'a> {
    tx: &'a Sender,
    pattern: Pattern,
    pending: Vec<Value>,
    remaining: usize,
    deadline: Instant,
}

impl Results<'_> {
    fn flush(&mut self) -> Result<()> {
        if !self.pending.is_empty() {
            send(self.tx, json!({"hits":std::mem::take(&mut self.pending)}))?;
        }
        Ok(())
    }
    fn check(&self) -> Result<()> {
        if self.tx.is_closed() || Instant::now() > self.deadline {
            return Err(invalid("Search stopped. Narrow the query."));
        }
        Ok(())
    }
    fn line(&mut self, path: &str, line: usize, text: &str) -> Result<()> {
        if let Some(m) = self.pattern.find(text) {
            let column = text[..m.start()].chars().count();
            let preview = preview(text, m.start());
            self.pending
                .push(json!({"path":path,"side":"head","line":line,"start":column,
                "end":column+m.as_str().chars().count(),"preview":preview}));
            self.remaining -= 1;
            if self.pending.len() >= 128 {
                self.flush()?;
                self.check()?;
            }
        }
        Ok(())
    }
}

/// The part of a line that a list shows, with the byte `at`.
fn preview(text: &str, at: usize) -> String {
    let start = text.floor_char_boundary(at.saturating_sub(64));
    text[start..].chars().take(180).collect()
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
                Some(preview(line, start).trim().to_owned())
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

fn scan(
    reader: &Reader,
    view: &Comparison<'_>,
    q: Query,
    pattern: Pattern,
    lacks: Option<Regex>,
    tx: &Sender,
) -> Result<()> {
    let reader = &reader.of_many();
    let mut out = Results {
        tx,
        pattern,
        pending: vec![],
        remaining: 10_000,
        deadline: Instant::now() + Duration::from_secs(30),
    };
    let mut skipped = 0;
    let dir = q.directory.trim_matches('/');
    let mut files = view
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
        .peekable();
    let mut first = true;
    while files.peek().is_some() && out.remaining > 0 {
        out.check()?;
        let mut paths = vec![];
        let mut bytes = 0;
        let limit = if first { 64 } else { 512 };
        for (path, entry) in files.by_ref().take(limit) {
            paths.push(path.as_str());
            bytes += entry.size.min(reader.budgets().diff_bytes as u64);
            if bytes >= reader.budgets().batch_bytes.min(2 << 20) as u64 {
                break;
            }
        }
        let batch = reader.text_batch(view.at, &paths).map_err(read_error)?;
        for path in paths {
            out.check()?;
            let Some(text) = batch
                .get(path)
                .filter(|data| !data.contains(&0))
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
            else {
                skipped += 1;
                continue;
            };
            if q.files_only {
                if out.pattern.is_match(text) && !lacks.as_ref().is_some_and(|re| re.is_match(text))
                {
                    out.pending.push(json!(path));
                }
            } else if out.pattern.is_match(text) || q.regex {
                for (index, line) in text.lines().enumerate() {
                    if index % 512 == 0 {
                        out.check()?;
                    }
                    out.line(path, index + 1, line)?;
                    if out.remaining == 0 {
                        break;
                    }
                }
            }
            if out.remaining == 0 {
                break;
            }
        }
        out.flush()?;
        first = false;
    }
    out.flush()?;
    send(
        tx,
        json!({"done":true,"limited":out.remaining==0,"skipped":skipped}),
    )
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
                        // The binary and the invalid file at most, not the link.
                        assert!(batch["skipped"].as_u64() <= Some(2), "{batch}");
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
