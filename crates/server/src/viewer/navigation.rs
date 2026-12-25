//! One producer shared by owner sessions. Retain two recent comparisons and
//! forget their indexes after inactivity. Never hold the queue across Git or parsing.
use super::*;
use crate::navigation::{Blobs, Round, Stats};
use crate::scip;
use rvw_intelligence::Grammar;
use rvw_intelligence::navigation::{
    Answer, Badge, Candidates, Identifier, Index, Link, Location, Span,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Mutex, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// When to read files again that ran out of time, after the index is built and
/// after each try. A pause of the machine is over by the first, and a busy spell
/// can last until the third.
const AGAIN: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];
/// How long the worker sleeps with nothing to do.
const IDLE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Side {
    index: RwLock<Index>,
    done: AtomicBool,
    // What `parser_id` gave for this index once it was built.
    id: Mutex<Option<String>>,
}

/// The files of a comparison to read again, those of the head first. One
/// series of rounds serves both sides. Only the worker uses it.
#[derive(Default)]
struct Again {
    paths: [Vec<String>; 2],
    tries: usize,
    due: Option<Instant>,
}

impl Again {
    fn plan(&mut self, now: Instant) {
        let wait = AGAIN.get(self.tries);
        let left = self.paths.iter().any(|paths| !paths.is_empty());
        self.due = wait.filter(|_| left).map(|wait| now + *wait);
    }
}

/// Tells parser indexes of one snapshot apart by the files that ran out of
/// time. Without any it is None, so an index that was dropped and built again
/// with the same result keeps its id.
fn parser_id(stats: &Stats) -> Option<String> {
    let mut late: Vec<_> = stats.late().collect();
    late.sort_unstable();
    let hash = blake3::hash(late.join("\0").as_bytes()).to_hex();
    (!late.is_empty()).then(|| format!("without-{}", &hash[..16]))
}

/// The last id of each side of the recent comparisons, also of dropped ones.
/// Open pages may still hold it.
type Known = VecDeque<(String, Option<String>)>;
const KNOWN: usize = 64;

#[derive(Default)]
struct Attached {
    head: Vec<scip::Database>,
    base: Vec<scip::Database>,
}

pub(super) struct Subject {
    viewer: Weak<Viewer>,
    scope: String,
    directory: std::path::PathBuf,
    attached: Mutex<Option<Arc<Attached>>>,
    revision: Revision,
    reader: Reader,
    head: Side,
    base: Side,
    need_base: AtomicBool,
    cancelled: AtomicBool,
    again: Mutex<Again>,
    known: Arc<Mutex<Known>>,
}
type Queue = VecDeque<(Arc<Subject>, Instant)>;
#[derive(Default)]
pub(super) struct Background {
    jobs: Arc<Mutex<Queue>>,
    known: Arc<Mutex<Known>>,
    wake: Mutex<Option<mpsc::SyncSender<()>>>,
}

impl Background {
    pub(super) fn invalidate(&self, scope: &str) {
        // Refresh only the optional layer. Keep the parser warm and let
        // outstanding reads finish against their original attachment.
        let jobs: Vec<_> = self
            .jobs
            .lock()
            .unwrap()
            .iter()
            .filter(|(job, _)| job.scope == scope)
            .map(|(job, _)| job.clone())
            .collect();
        for job in jobs {
            job.attached.lock().unwrap().take();
        }
    }

    pub(super) fn schedule(
        &self,
        scope: String,
        reader: &Reader,
        rev: &Revision,
        base: bool,
        directory: std::path::PathBuf,
        viewer: Weak<Viewer>,
    ) -> Result<Arc<Subject>> {
        let mut jobs = self.jobs.lock().unwrap();
        let payload = serde_json::json!({"head":{"manifest":rev.payload["head"]["manifest"]},"base":rev.payload["base"]["manifest"].as_str().map(|m|serde_json::json!({"manifest":m}))});
        let subject = if let Some(i) = jobs.iter().position(|(job, _)| {
            job.scope == scope
                && job.revision.payload == payload
                && job.reader.budgets() == reader.budgets()
        }) {
            jobs.remove(i).unwrap().0
        } else {
            Arc::new(Subject {
                viewer,
                scope,
                directory,
                attached: Default::default(),
                reader: reader.clone(),
                revision: Revision {
                    payload,
                    ..Default::default()
                },
                head: Side::default(),
                base: Side::default(),
                need_base: false.into(),
                cancelled: false.into(),
                again: Default::default(),
                known: self.known.clone(),
            })
        };
        if base && !subject.revision.payload["base"].is_null() {
            subject.need_base.store(true, Ordering::Release)
        }
        jobs.push_front((subject.clone(), Instant::now()));
        let old = if jobs.len() > 2 {
            jobs.pop_back()
        } else {
            None
        };
        drop(jobs);
        if let Some((job, _)) = old {
            job.cancelled.store(true, Ordering::Release)
        }
        let mut wake = self.wake.lock().unwrap();
        if wake.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            let queue = Arc::downgrade(&self.jobs);
            std::thread::Builder::new()
                .name("navigation".into())
                .spawn(move || run(queue, rx))
                .map_err(Error::Io)?;
            *wake = Some(tx);
        }
        if let Err(mpsc::TrySendError::Disconnected(_)) = wake.as_ref().unwrap().try_send(()) {
            *wake = None;
            return Err(invalid("Index worker stopped"));
        }
        Ok(subject)
    }
}

// The unit tests check answers. A pause of the machine while a file is read
// must not leave that file out of them.
fn blobs() -> Blobs {
    if cfg!(test) {
        Blobs::without_time_limit()
    } else {
        Blobs::default()
    }
}

fn run(queue: Weak<Mutex<Queue>>, wake: mpsc::Receiver<()>) {
    let mut cache = blobs();
    while let Some(jobs) = queue.upgrade() {
        let wait = work(&jobs, &mut cache, Instant::now());
        drop(jobs);
        if matches!(
            wake.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ) {
            return;
        }
    }
}

/// Builds or repairs one index, and says how long to sleep then.
fn work(queue: &Mutex<Queue>, cache: &mut Blobs, now: Instant) -> Duration {
    let mut jobs = queue.lock().unwrap();
    let mut expired = vec![];
    while jobs
        .back()
        .is_some_and(|(_, t)| now.saturating_duration_since(*t) >= Duration::from_secs(60))
    {
        expired.push(jobs.pop_back().unwrap());
    }
    let next = jobs.iter().find_map(|(job, _)| {
        let base = job.head.done.load(Ordering::Acquire);
        (!base || job.need_base.load(Ordering::Acquire) && !job.base.done.load(Ordering::Acquire))
            .then(|| (job.clone(), base))
    });
    // Files left out wait until every first index is built.
    let again = jobs
        .iter()
        .filter_map(|(job, _)| Some((job.again.lock().unwrap().due?, job)))
        .min_by_key(|(due, _)| *due)
        .map(|(due, job)| (due, job.clone()));
    if jobs.is_empty() {
        *cache = blobs()
    }
    drop(jobs);
    if !expired.is_empty() {
        drop(expired);
        super::trim();
    }
    if let Some((job, base)) = next {
        let side = job.side(base);
        let id = match job.build(cache, &side.index, base, None) {
            Ok(stats) => {
                let id = parser_id(&stats);
                if !stats.again.is_empty() {
                    let mut again = job.again.lock().unwrap();
                    again.paths[usize::from(base)] = stats.again;
                    again.tries = 0;
                    again.plan(Instant::now().max(now));
                }
                id
            }
            Err(_) => {
                side.index.write().unwrap().incomplete = true;
                Some("failed".into())
            }
        };
        *side.id.lock().unwrap() = id.clone();
        side.done.store(true, Ordering::Release);
        job.publish(base, id);
        return Duration::ZERO;
    }
    match again {
        Some((due, job)) if due <= now => {
            job.read_again(cache, now);
            Duration::ZERO
        }
        Some((due, _)) => IDLE.min(due - now),
        None => IDLE,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Definition,
    References,
    Links,
    Attachments,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    path: String,
    side: Which,
    action: Action,
    line: Option<u32>,
    column: Option<u32>,
    #[serde(default)]
    offset: usize,
}
impl Subject {
    fn side(&self, base: bool) -> &Side {
        if base { &self.base } else { &self.head }
    }

    fn key(&self, base: bool) -> String {
        format!("{}\n{base}\n{}", self.scope, self.revision.payload)
    }

    /// Remembers the id of a finished index, and tells open pages if they can
    /// hold another one. A cancelled job is no longer what pages ask.
    fn publish(&self, base: bool, id: Option<String>) {
        if self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        let key = self.key(base);
        let changed = {
            let mut known = self.known.lock().unwrap();
            let last = known.iter().position(|(k, _)| *k == key);
            let last = last.and_then(|i| known.remove(i));
            let changed = last.is_some_and(|(_, last)| last != id);
            known.push_back((key, id));
            if known.len() > KNOWN {
                known.pop_front();
            }
            changed
        };
        if changed && let Some(viewer) = self.viewer.upgrade() {
            viewer.index_changed(&self.scope);
        }
    }

    /// What the answers came from. The page asks again when it changes. Files
    /// left out for lack of time count like an attached index. While a side is
    /// built again it keeps its last id. Call it with the index locked for
    /// answers from that index.
    fn identity(&self, base: bool, dbs: &[&scip::Database]) -> Option<String> {
        let side = self.side(base);
        let parser = if side.done.load(Ordering::Acquire) {
            side.id.lock().unwrap().clone()
        } else {
            let key = self.key(base);
            let known = self.known.lock().unwrap();
            let last = known.iter().find(|(k, _)| *k == key);
            last.and_then(|(_, id)| id.clone())
        };
        let ids: Vec<_> = dbs.iter().map(|db| db.id.clone()).chain(parser).collect();
        (!ids.is_empty()).then(|| ids.join(":"))
    }

    /// Reads the files again that ran out of time. When one fits now, builds a
    /// new index around it from the files already parsed, because answers
    /// anywhere may have depended on it. Readers use the old one until then.
    fn read_again(&self, cache: &mut Blobs, now: Instant) {
        let mut paths = {
            let mut again = self.again.lock().unwrap();
            again.tries += 1;
            again.due = None;
            std::mem::take(&mut again.paths)
        };
        if let Ok((head, before)) = self.reader.saved(&self.revision) {
            let mut round = Round::new();
            // The files just read have to stay in the cache during the builds.
            let read = [(Some(&head), false), (before.as_ref(), true)].map(|(snapshot, base)| {
                let paths = &mut paths[usize::from(base)];
                let all = paths.clone();
                let read = cache.retry(&self.reader, snapshot?, paths, &mut round, now, || {
                    self.cancelled.load(Ordering::Relaxed)
                });
                if read.is_err() {
                    *paths = all.clone();
                }
                read.ok()
                    .filter(|read| !read.is_empty())
                    .map(|read| (read, all))
            });
            for (base, read) in [false, true].into_iter().zip(&read) {
                let Some((_, all)) = read else { continue };
                let paths = &mut paths[usize::from(base)];
                if let Some(late) = self.replace(cache, base, paths) {
                    paths.extend(late);
                } else {
                    paths.clone_from(all);
                }
            }
        }
        let mut again = self.again.lock().unwrap();
        again.paths = paths;
        again.plan(Instant::now().max(now));
    }

    /// Builds one side again without the files in `late`, and puts the result
    /// in place of the current index unless it is worse. Gives any further
    /// files that ran out of time.
    fn replace(&self, cache: &mut Blobs, base: bool, late: &[String]) -> Option<Vec<String>> {
        let side = self.side(base);
        let index = RwLock::default();
        // On a snapshot over the size limit both indexes stop early.
        let stopped = side.index.read().unwrap().stopped.is_some();
        let mut stats = self.build(cache, &index, base, Some(late)).ok()?;
        if self.cancelled.load(Ordering::Relaxed) || stats.limited && !stopped {
            return None;
        }
        stats.again.retain(|path| !late.contains(path));
        let id = parser_id(&stats);
        let mut index = index.into_inner().unwrap();
        {
            let mut current = side.index.write().unwrap();
            std::mem::swap(&mut *current, &mut index);
            *side.id.lock().unwrap() = id.clone();
        }
        drop(index);
        super::trim();
        self.publish(base, id);
        Some(stats.again)
    }

    // This runs with the navigation response, after source rows have been
    // sent. Neither side waits for the parser queue or for the opposite
    // side to finish indexing.
    fn attached(&self) -> Arc<Attached> {
        self.attached
            .lock()
            .unwrap()
            .get_or_insert_with(|| {
                if !self.directory.join("scip").is_dir() {
                    return Arc::default();
                }
                let Ok((head, base)) = self.reader.saved(&self.revision) else {
                    return Arc::default();
                };
                let indexes = |snapshot, other| {
                    let all = scip::Database::all(&self.directory, &self.scope, snapshot, other);
                    scip::navigation(all, &self.reader, snapshot)
                };
                Arc::new(Attached {
                    head: indexes(&head, base.as_ref()),
                    base: base
                        .as_ref()
                        .map_or_else(Vec::new, |b| indexes(b, Some(&head))),
                })
            })
            .clone()
    }

    fn current<'a>(&self, all: &'a [scip::Database]) -> Vec<&'a scip::Database> {
        let mut seen = crate::indexing::Seen::new();
        all.iter()
            .filter(|db| {
                let stale = db.changed(&self.scope, &mut seen).is_some();
                if db.stale.swap(stale, Ordering::Relaxed) != stale
                    && let Some(viewer) = self.viewer.upgrade()
                {
                    viewer.index_changed(&self.scope);
                }
                !stale
            })
            .collect()
    }

    fn build(
        &self,
        cache: &mut Blobs,
        index: &RwLock<Index>,
        base: bool,
        late: Option<&[String]>,
    ) -> anyhow::Result<Stats> {
        let (head, before) = self.reader.saved(&self.revision)?;
        let snapshot = if base {
            before.as_ref().unwrap()
        } else {
            &head
        };
        let mut changed = HashSet::new();
        if let Some(before) = &before {
            let other = if base { &head } else { before };
            for (path, e) in snapshot.files() {
                if other.files().get(path) != Some(e) {
                    changed.insert(path.as_str());
                }
            }
        }
        let cancel = || self.cancelled.load(Ordering::Relaxed);
        if let Some(late) = late {
            let late = late.iter().map(String::as_str).collect();
            cache.rebuild(&late, &self.reader, snapshot, &changed, index, cancel)
        } else {
            cache.build(&self.reader, snapshot, &changed, index, cancel)
        }
    }

    /// The grammar one side's index reads a file with, if it has it already.
    /// Never waits for the index.
    pub(super) fn grammar(&self, base: bool, path: &str) -> Option<Grammar> {
        Some(
            self.side(base)
                .index
                .try_read()
                .ok()?
                .symbols(path)?
                .grammar(),
        )
    }

    pub(super) fn request(&self, req: Request) -> Result<Vec<u8>> {
        let attached = self.attached();
        if matches!(req.action, Action::Attachments) {
            return json(serde_json::json!({
                "head": self.identity(false, &self.current(&attached.head)),
                "base": self.identity(true, &self.current(&attached.base)),
            }));
        }
        let (side, db) = if req.side == Which::Base {
            if self.revision.payload["base"].is_null() {
                return Err(invalid("No base snapshot"));
            }
            (&self.base, &attached.base)
        } else {
            (&self.head, &attached.head)
        };
        let db = self.current(db);
        if matches!(req.action, Action::Links) {
            return links(self, req.side == Which::Base, &db, &req.path, req.offset);
        }
        let (Some(line @ 1..), Some(column @ 1..)) = (req.line, req.column) else {
            return Err(invalid("Expected a positive line and column"));
        };
        let pending = !side.done.load(Ordering::Acquire);
        let uses = matches!(req.action, Action::References);
        let semantic = scip::File::at(&db, &req.path, Some(line));
        let index = side.index.read().unwrap();
        let attachment = self.identity(req.side == Which::Base, &db);
        let parser_response = |columns, answer| {
            let incomplete = pending
                || if uses {
                    index.unsure_references(&req.path)
                } else {
                    index.unsure_at(&req.path, line, column)
                };
            json(serde_json::json!({
                "pending": pending,
                "attachment": attachment,
                "incomplete": incomplete,
                "columns": columns,
                "answer": answer,
            }))
        };
        if let Some((span, mut answer, exact, incomplete)) = semantic
            .as_ref()
            .and_then(|file| file.page(line, column, uses, req.offset))
        {
            // The export's uses are exact in the files it holds. Uses in the
            // others, such as skipped files, follow from the parser.
            let mut unchecked = false;
            if let Answer::Matches {
                badge: Badge::ScipUses,
                targets,
                truncated,
            } = &mut answer
                && !*truncated
            {
                let others = |path: &str| scip::owner(&db, path).is_none();
                if targets.is_empty() && req.offset > 0 {
                    let offset = req.offset.saturating_sub(exact);
                    let rest = index.references_in(&req.path, line, column, offset, others);
                    return parser_response(Some(span.columns), rest);
                }
                unchecked = pending;
                *truncated = pending
                    || matches!(
                        index.references_in(&req.path, line, column, 0, others),
                        Answer::Matches { targets, .. } if !targets.is_empty()
                    );
            }
            let external = matches!(answer, Answer::External { .. });
            if external
                && index
                    .name_span(&req.path, line, column)
                    .is_some_and(|s| s.columns == span.columns)
            {
                let mut local = index.lookup(&req.path, line, column);
                if prefer_parser(&local, &answer, semantic.as_ref(), &index, span) {
                    if let Some(file) = &semantic {
                        put_first(&mut local, |t| file.favors(span, &index, t));
                    }
                    return parser_response(Some(span.columns), local);
                }
            }
            // The parser may still find a local destination for this use.
            // Attached definitions and exact use lists are already final.
            let pending = pending && external;
            return json(serde_json::json!({
                "pending": pending,
                "attachment": attachment,
                "incomplete": pending || unchecked || incomplete,
                "columns": span.columns,
                "answer": answer,
            }));
        }
        let answer = match req.action {
            Action::References => index.references(&req.path, line, column, req.offset),
            _ => index.lookup(&req.path, line, column),
        };
        // A point lookup can reach the reader before the streamed links.
        // Return the same parser range for positioning the results then.
        let columns = index.name_span(&req.path, line, column).map(|s| s.columns);
        parser_response(columns, answer)
    }

    pub(super) fn both(&self, head: &str, base: &str) -> Result<Vec<u8>> {
        let mut bytes = b"{\"head\":".to_vec();
        let attached = self.attached();
        bytes.extend(links(self, false, &self.current(&attached.head), head, 0)?);
        bytes.extend(b",\"base\":");
        if self.revision.payload["base"].is_null() {
            bytes.extend(b"null")
        } else {
            bytes.extend(links(self, true, &self.current(&attached.base), base, 0)?)
        }
        bytes.extend(b"}\n");
        Ok(bytes)
    }
}

// A partial export can omit a declaration. Even scoped and resolved
// parser targets can be namesakes, so check each against this same index.
fn prefer_parser(
    local: &Answer<'_>,
    external: &Answer<'_>,
    file: Option<&scip::File<'_>>,
    index: &Index,
    span: Span,
) -> bool {
    let missing = |target: &Location<'_>| file.is_some_and(|f| f.can_define(span, index, target));
    match local {
        Answer::Jump { target, .. } => missing(target),
        Answer::Matches {
            badge: Badge::Scoped | Badge::Resolved,
            targets,
            ..
        } => targets.iter().all(missing),
        // A guess list stays when one guess could be the omitted declaration.
        Answer::Matches {
            badge: Badge::BestMatches,
            targets,
            ..
        } => targets.iter().any(missing),
        Answer::Outside {
            reference: Some(_), ..
        } => matches!(
            external,
            Answer::External {
                signature: None,
                documentation: None,
                ..
            }
        ),
        _ => false,
    }
}

fn put_first<'a>(answer: &mut Answer<'a>, first: impl Fn(&Location<'a>) -> bool) {
    if let Answer::Matches {
        badge: Badge::BestMatches,
        targets,
        ..
    } = answer
    {
        targets.sort_by_cached_key(|target| !first(target));
    }
}

enum Entry<'a> {
    Syntax(Identifier<'a>),
    Ready(Link<'a>),
    External(Identifier<'a>, Link<'a>),
}

// Merge before resolving syntax. Only an external answer on the same
// name needs a parser lookup. Attached definitions always take precedence.
fn merged<'a>(
    syntax: impl Iterator<Item = Identifier<'a>>,
    semantic: impl Iterator<Item = Link<'a>>,
) -> impl Iterator<Item = Entry<'a>> {
    let mut p = syntax.peekable();
    let mut s = semantic.peekable();
    std::iter::from_fn(move || {
        let Some(b) = s.peek() else {
            return p.next().map(Entry::Syntax);
        };
        let Some(a) = p.peek().copied() else {
            return s.next().map(Entry::Ready);
        };
        let span = a.span();
        if (span.line, span.columns[1]) < (b.span.line, b.span.columns[0]) {
            return p.next().map(Entry::Syntax);
        }
        if (b.span.line, b.span.columns[1]) < (span.line, span.columns[0]) {
            return s.next().map(Entry::Ready);
        }
        if span.columns == b.span.columns && matches!(b.answer, Answer::External { .. }) {
            p.next();
            return s.next().map(|link| Entry::External(a, link));
        }
        let end = (b.span.line, b.span.columns[1]);
        while p
            .next_if(|item| (item.span().line, item.span().columns[0]) <= end)
            .is_some()
        {}
        s.next().map(Entry::Ready)
    })
}

// The choices a hover card lists before its count.
const PREVIEW: usize = 5;

fn links(
    job: &Subject,
    base: bool,
    db: &[&scip::Database],
    path: &str,
    offset: usize,
) -> Result<Vec<u8>> {
    let side = job.side(base);
    let pending = !side.done.load(Ordering::Acquire);
    let semantic = scip::File::at(db, path, None).filter(|f| f.links().next().is_some());
    let index = side.index.read().unwrap();
    // While the index is being built, every file is still to come.
    let left_out = index.left_out(path).filter(|_| !pending);
    let mut bytes = b"{\"links\":[".to_vec();
    let mut next = None;
    let start = Instant::now();
    // Each side and continuation can be decoded on its own. Count the
    // encoded dictionary against the same byte budget as the links.
    let mut ids = HashMap::new();
    let mut docs = Vec::new();
    let mut choices = Vec::new();
    let mut lists = Candidates::default();
    let skip = if semantic.is_some() { offset } else { 0 };
    let all = merged(
        index.identifiers(path, offset - skip),
        semantic.iter().flat_map(scip::File::links),
    );
    for (i, entry) in all.skip(skip).enumerate() {
        if bytes.len() + docs.len() + choices.len() >= 4 << 20
            || i > 0 && i.is_multiple_of(128) && start.elapsed() > Duration::from_millis(40)
        {
            next = Some(offset + i);
            break;
        }
        let count = lists.answers().len();
        let mut link = match entry {
            Entry::Ready(link) => link,
            Entry::Syntax(id) => id.preload(&mut lists),
            Entry::External(id, link) => {
                // Only a ranked list can hold the declaration a stale or
                // partial export left out. An unused list costs some bytes.
                let mut local = id.basic();
                if matches!(local.answer, Answer::NameOnly) {
                    local = id.preload(&mut lists);
                }
                let answer = match local.answer {
                    Answer::Candidates { id } => &lists.answers()[id],
                    ref answer => answer,
                };
                if prefer_parser(answer, &link.answer, semantic.as_ref(), &index, link.span) {
                    if let Some(file) = &semantic {
                        let first = |t: &Location<'_>| file.favors(link.span, &index, t);
                        match &mut local.answer {
                            Answer::Candidates { id } => *id = lists.with_first(*id, first),
                            answer => put_first(answer, first),
                        }
                    }
                    local
                } else {
                    Link {
                        incomplete: local.incomplete,
                        ..link
                    }
                }
            }
        };
        for new in &lists.answers()[count..] {
            if !choices.is_empty() {
                choices.push(b',');
            }
            // Send what the hover card shows. Pinning a longer list asks for
            // the whole of it, so every reader is not sent every choice.
            let new = match new {
                Answer::Matches {
                    badge,
                    targets,
                    truncated,
                } if targets.len() > PREVIEW => {
                    serde_json::json!({
                        "kind": "matches", "badge": badge, "truncated": truncated,
                        "targets": &targets[..PREVIEW], "total": targets.len(), "preview": true,
                    })
                }
                _ => serde_json::to_value(new).map_err(|_| invalid("Cannot encode candidates"))?,
            };
            serde_json::to_writer(&mut choices, &new)
                .map_err(|_| invalid("Cannot encode candidates"))?;
        }
        let text = match &link.answer {
            Answer::Jump { target, .. } => target.documentation_lines.or(target.documentation),
            Answer::External { documentation, .. } => *documentation,
            _ => None,
        };
        if let Some(text) = text {
            let id = ids.len();
            if let std::collections::hash_map::Entry::Vacant(entry) = ids.entry(text) {
                entry.insert(id);
                if id != 0 {
                    docs.push(b',');
                }
                serde_json::to_writer(&mut docs, text)
                    .map_err(|_| invalid("Cannot encode documentation"))?;
            }
            link.doc = Some(ids[text]);
        }
        if i > 0 {
            bytes.push(b',')
        }
        serde_json::to_writer(&mut bytes, &link).map_err(|_| invalid("Cannot encode link"))?;
    }
    bytes.extend_from_slice(br#"],"docs":["#);
    bytes.extend_from_slice(&docs);
    bytes.extend_from_slice(br#"],"candidates":["#);
    bytes.extend_from_slice(&choices);
    bytes.extend(
        format!(
            "],\"scip\":{},\"attachment\":{},\"pending\":{pending},\"incomplete\":{},\"left_out\":{},\"next\":{}}}",
            semantic.is_some(),
            serde_json::json!(job.identity(base, db)),
            pending || index.incomplete || left_out.is_some(),
            serde_json::json!(left_out),
            serde_json::json!(next)
        )
        .as_bytes(),
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::fs;

    struct Reading {
        dirs: [tempfile::TempDir; 2],
        viewer: Arc<Viewer>,
        job: Arc<Subject>,
        queue: Mutex<Queue>,
        cache: Blobs,
        now: Instant,
    }

    impl Reading {
        fn new(files: &[(&str, &[u8])], limit: Duration) -> Self {
            Self::open(files, limit, false)
        }

        /// With `compare` the same files are on both sides.
        fn open(files: &[(&str, &[u8])], limit: Duration, compare: bool) -> Self {
            let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
            for (path, text) in files {
                fs::write(dirs[0].path().join(path), text).unwrap();
            }
            let store = rvw_git::DirectoryStore::new(dirs[1].path()).unwrap();
            let reader = Reader::new(dirs[0].path(), Arc::new(store)).unwrap();
            let viewer = Arc::new(Viewer::default());
            let job = Self::job(
                &viewer,
                &reader,
                dirs[1].path(),
                &Default::default(),
                compare,
            );
            let now = Instant::now();
            let mut cache = Blobs::default();
            cache.set_limits(Some(limit), usize::MAX);
            Self {
                dirs,
                viewer,
                queue: Mutex::new([(job.clone(), now)].into()),
                job,
                cache,
                now,
            }
        }

        fn job(
            viewer: &Arc<Viewer>,
            reader: &Reader,
            directory: &std::path::Path,
            known: &Arc<Mutex<Known>>,
            compare: bool,
        ) -> Arc<Subject> {
            let head = reader.capture("WORKTREE").unwrap();
            let base = if compare { head.clone() } else { Value::Null };
            Arc::new(Subject {
                viewer: Arc::downgrade(viewer),
                scope: "test".into(),
                directory: directory.into(),
                attached: Default::default(),
                revision: Revision {
                    payload: json!({"head":head,"base":base}),
                    ..Default::default()
                },
                reader: reader.clone(),
                head: Side::default(),
                base: Side::default(),
                need_base: compare.into(),
                cancelled: false.into(),
                again: Default::default(),
                known: known.clone(),
            })
        }

        /// Opens what is in the working tree now, as a request does.
        fn reopen(&mut self, compare: bool) {
            let old = &self.job;
            let (directory, known) = (self.dirs[1].path(), &old.known);
            self.job = Self::job(&self.viewer, &old.reader, directory, known, compare);
            let mut queue = self.queue.lock().unwrap();
            queue.push_front((self.job.clone(), self.now));
        }

        /// Lets the worker go on until it sleeps, then lets that time pass.
        fn step(&mut self) -> Duration {
            loop {
                let wait = work(&self.queue, &mut self.cache, self.now);
                if !wait.is_zero() {
                    self.now += wait;
                    // The reader keeps reading.
                    self.queue.lock().unwrap()[0].1 = self.now;
                    return wait;
                }
            }
        }

        fn step_until_empty(&mut self) {
            work(&self.queue, &mut self.cache, self.now);
            assert!(self.queue.lock().unwrap().is_empty());
        }

        fn ask(&self, path: &str, action: &str) -> Value {
            self.ask_side("head", path, action)
        }

        fn ask_side(&self, side: &str, path: &str, action: &str) -> Value {
            let request = json!({"path":path,"side":side,"action":action,"line":2,"column":1});
            let bytes = self.job.request(decode(request).unwrap()).unwrap();
            serde_json::from_slice(&bytes).unwrap()
        }
    }

    const LIB: (&str, &[u8]) = ("lib.ts", b"export function price() {}\n");
    const USE: (&str, &[u8]) = ("use.ts", b"import { price } from './lib';\nprice();\n");

    #[test]
    fn a_file_that_ran_out_of_time_says_so_and_comes_back() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        at.step();
        let page = at.ask("use.ts", "links");
        assert_eq!(page["links"], json!([]));
        assert_eq!(page["pending"], false);
        assert_eq!(page["incomplete"], true);
        assert_eq!(page["left_out"], "parse time limit");
        for action in ["definition", "references"] {
            let answer = at.ask("use.ts", action);
            assert_eq!(answer["answer"]["kind"], "none", "{action}");
            assert_eq!(answer["incomplete"], true, "{action}");
        }

        at.cache.set_limits(None, usize::MAX);
        // A file that another snapshot's build could read stays in later ones.
        let other = [None, Some(&[][..])].map(|late| {
            let index = RwLock::default();
            let stats = at.job.build(&mut at.cache, &index, false, late);
            stats.unwrap().skipped
        });
        assert_eq!(other, [0, 0]);
        at.step();
        let after = at.ask("use.ts", "links");
        assert_eq!(after["incomplete"], false);
        assert_eq!(after["left_out"], Value::Null);
        let jump = at.ask("use.ts", "definition");
        assert_eq!(jump["answer"]["target"]["path"], "lib.ts", "{jump}");
        assert_eq!(jump["incomplete"], false);
        // Open pages hear of it, and see that their answers are old.
        assert_eq!(*at.viewer.indexes.borrow(), (1, "test".into()));
        assert_ne!(page["attachment"], after["attachment"]);
        assert_eq!(after["attachment"], jump["attachment"]);
        assert_eq!(at.ask("", "attachments")["head"], after["attachment"]);
        assert_eq!(at.step(), IDLE);
    }

    #[test]
    fn a_file_that_needs_longer_is_tried_a_few_times_only() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        let waits: Vec<_> = (0..6).map(|_| at.step().as_secs()).collect();
        // The last wait is longer than the worker sleeps at once.
        assert_eq!(waits, [1, 5, 10, 10, 10, 10]);
        assert_eq!(at.viewer.indexes.borrow().0, 0);
        assert_eq!(at.ask("use.ts", "links")["left_out"], "parse time limit");
        // A new snapshot with the same files tries them once, without rounds.
        fs::write(at.dirs[0].path().join("new.txt"), "").unwrap();
        at.reopen(false);
        assert_eq!(at.step(), IDLE);
        assert_eq!(at.ask("use.ts", "links")["left_out"], "parse time limit");
        at.cache.set_limits(None, usize::MAX);
        fs::write(at.dirs[0].path().join("new.txt"), "more").unwrap();
        at.reopen(false);
        at.step();
        assert_eq!(at.ask("use.ts", "links")["left_out"], Value::Null);
    }

    #[test]
    fn a_busy_spell_costs_no_side_and_no_later_snapshot_its_rounds() {
        // Busy for both first builds and the first two rounds.
        let mut at = Reading::open(&[LIB, USE], Duration::ZERO, true);
        assert_eq!([at.step().as_secs(), at.step().as_secs()], [1, 5]);
        assert_eq!(at.step(), IDLE);
        at.cache.set_limits(None, usize::MAX);
        while at.step() != IDLE || at.job.again.lock().unwrap().due.is_some() {}
        for side in ["head", "base"] {
            let page = at.ask_side(side, "use.ts", "links");
            assert_eq!(page["left_out"], Value::Null, "{side}");
        }

        // Several snapshots in a spell, and one after it.
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        for text in ["1", "2", "3", "4"] {
            at.step();
            fs::write(at.dirs[0].path().join("new.txt"), text).unwrap();
            at.reopen(false);
        }
        at.cache.set_limits(None, usize::MAX);
        at.step();
        assert_eq!(at.ask("use.ts", "links")["left_out"], Value::Null);
    }

    #[test]
    fn an_index_built_again_with_the_same_result_keeps_its_id() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        at.step();
        let late = at.ask("use.ts", "links")["attachment"].clone();
        let expire = |at: &mut Reading| {
            at.now += Duration::from_secs(61);
            at.step_until_empty();
            at.reopen(false);
        };
        // The same files are late again. Meanwhile the page keeps its answers.
        expire(&mut at);
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        let pending = at.ask("use.ts", "links");
        assert_eq!(
            (&pending["pending"], &pending["attachment"]),
            (&json!(true), &late)
        );
        at.step();
        assert_eq!(at.ask("use.ts", "links")["attachment"], late);
        assert_eq!(at.viewer.indexes.borrow().0, 0);

        // Read again, dropped, and built once more with every file.
        at.cache.set_limits(None, usize::MAX);
        at.step();
        let all = at.ask("use.ts", "links")["attachment"].clone();
        assert_ne!(all, late);
        assert_eq!(at.viewer.indexes.borrow().0, 1);
        expire(&mut at);
        at.cache.set_limits(None, usize::MAX);
        assert_eq!(at.ask("use.ts", "links")["attachment"], all);
        at.step();
        assert_eq!(at.ask("use.ts", "links")["attachment"], all);
        assert_eq!(at.viewer.indexes.borrow().0, 1);

        // A page that holds the complete index hears that this one is not.
        expire(&mut at);
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        at.step();
        assert_eq!(at.ask("use.ts", "links")["attachment"], late);
        assert_eq!(at.viewer.indexes.borrow().0, 2);
    }

    #[test]
    fn a_file_comes_back_to_an_index_at_its_size_limit() {
        let mut at = Reading::new(&[LIB, USE, ("z.ts", LIB.1)], Duration::ZERO);
        // The first index had stopped there too.
        at.job.head.index.write().unwrap().stopped = Some("index size limit");
        at.step();
        at.cache.set_limits(None, 1);
        at.step();
        assert_eq!(at.viewer.indexes.borrow().0, 1);
        let page = at.ask("z.ts", "links");
        assert_eq!(page["left_out"], "index size limit");
        assert_eq!(page["incomplete"], true);
    }

    #[test]
    fn every_limit_that_leaves_a_file_out_is_named() {
        let long = format!("let a = 1; // {}\n", "x".repeat(17 << 10));
        let large = "let a = 1;\n".repeat(100_000);
        let mut at = Reading::new(
            &[
                ("long.ts", long.as_bytes()),
                ("large.ts", large.as_bytes()),
                ("nul.ts", b"let a = 1;\0\n"),
                ("latin.ts", b"let a = 1; // \xe9\n"),
                ("notes.txt", b"plain\n"),
            ],
            Duration::from_secs(3600),
        );
        assert_eq!(at.step(), IDLE);
        for (path, limit) in [
            ("long.ts", json!("file or line too long")),
            ("large.ts", json!("over 1 MiB")),
            ("nul.ts", json!("not text")),
            // Read with a replacement character, so its names are there.
            ("latin.ts", Value::Null),
            ("notes.txt", Value::Null),
        ] {
            let page = at.ask(path, "links");
            assert_eq!(page["left_out"], limit, "{path}");
            assert_eq!(page["incomplete"], !limit.is_null(), "{path}");
        }
    }
}
