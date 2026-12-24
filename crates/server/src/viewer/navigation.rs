//! One producer shared by owner sessions. Retain two recent comparisons and
//! forget their indexes after inactivity. Never hold the queue across Git or parsing.
use super::*;
use crate::navigation::{Blobs, Stats};
use crate::scip;
use rvw_intelligence::Grammar;
use rvw_intelligence::navigation::{
    Answer, Badge, Candidates, Identifier, Index, Link, Location, Span,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Mutex, RwLock, Weak,
        atomic::{AtomicBool, AtomicU32, Ordering},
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
    again: Mutex<Again>,
    // Counts the indexes that replaced the first, for the reader's pages.
    replaced: AtomicU32,
}

/// The files of one side to read again. Only the worker uses it.
#[derive(Default)]
struct Again {
    paths: Vec<String>,
    tries: usize,
    due: Option<Instant>,
}

impl Again {
    fn plan(&mut self, paths: Vec<String>, now: Instant) {
        let wait = AGAIN.get(self.tries).filter(|_| !paths.is_empty());
        self.due = wait.map(|wait| now + *wait);
        self.paths = paths;
    }
}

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
}
type Queue = VecDeque<(Arc<Subject>, Instant)>;
#[derive(Default)]
pub(super) struct Background {
    jobs: Arc<Mutex<Queue>>,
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
        .flat_map(|(job, _)| [(job, false), (job, true)])
        .filter_map(|(job, base)| Some((job.side(base).again.lock().unwrap().due?, job, base)))
        .min_by_key(|(due, ..)| *due)
        .map(|(due, job, base)| (due, job.clone(), base));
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
        match job.build(cache, &side.index, base, false) {
            Ok(stats) => side
                .again
                .lock()
                .unwrap()
                .plan(stats.again, Instant::now().max(now)),
            Err(_) => side.index.write().unwrap().incomplete = true,
        }
        side.done.store(true, Ordering::Release);
        return Duration::ZERO;
    }
    match again {
        Some((due, job, base)) if due <= now => {
            job.read_again(cache, base, now);
            Duration::ZERO
        }
        Some((due, ..)) => IDLE.min(due - now),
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

    /// Reads the files again that ran out of time. When one fits now, builds a
    /// new index around it from the files already parsed, because answers
    /// anywhere may have depended on it. Readers use the old one until then.
    fn read_again(&self, cache: &mut Blobs, base: bool, now: Instant) {
        let side = self.side(base);
        let mut paths = {
            let mut again = side.again.lock().unwrap();
            again.tries += 1;
            again.due = None;
            std::mem::take(&mut again.paths)
        };
        let read = self.reader.saved(&self.revision).map(|(head, before)| {
            let snapshot = if base { before.unwrap() } else { head };
            cache.retry(&self.reader, &snapshot, &paths, || {
                self.cancelled.load(Ordering::Relaxed)
            })
        });
        // The files just read have to stay in the cache during the build.
        if let Ok(Ok(read)) = read
            && !read.is_empty()
        {
            let index = RwLock::default();
            // On a snapshot over the size limit both indexes stop early.
            let stopped = side.index.read().unwrap().stopped.is_some();
            if let Ok(stats) = self.build(cache, &index, base, true)
                && (!stats.limited || stopped && !self.cancelled.load(Ordering::Relaxed))
            {
                let mut index = index.into_inner().unwrap();
                {
                    let mut current = side.index.write().unwrap();
                    std::mem::swap(&mut *current, &mut index);
                    side.replaced.fetch_add(1, Ordering::Release);
                }
                drop(index);
                super::trim();
                paths = stats.again;
                if let Some(viewer) = self.viewer.upgrade() {
                    viewer.index_changed(&self.scope);
                }
            }
        }
        let later = Instant::now().max(now);
        side.again.lock().unwrap().plan(paths, later);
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
        rebuild: bool,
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
        if rebuild {
            cache.rebuild(&self.reader, snapshot, &changed, index, cancel)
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
                "head": self.head.identity(&self.current(&attached.head)),
                "base": self.base.identity(&self.current(&attached.base)),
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
            return links(side, &db, &req.path, req.offset);
        }
        let (Some(line @ 1..), Some(column @ 1..)) = (req.line, req.column) else {
            return Err(invalid("Expected a positive line and column"));
        };
        let pending = !side.done.load(Ordering::Acquire);
        let uses = matches!(req.action, Action::References);
        let semantic = scip::File::at(&db, &req.path, Some(line));
        let index = side.index.read().unwrap();
        let attachment = side.identity(&db);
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
        bytes.extend(links(&self.head, &self.current(&attached.head), head, 0)?);
        bytes.extend(b",\"base\":");
        if self.revision.payload["base"].is_null() {
            bytes.extend(b"null")
        } else {
            bytes.extend(links(&self.base, &self.current(&attached.base), base, 0)?)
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

impl Side {
    /// What the answers came from. The page asks again when it changes. A
    /// parser index that replaced another counts like an attached one. Call
    /// it with the index locked for answers from that index.
    fn identity(&self, dbs: &[&scip::Database]) -> Option<String> {
        let mut ids: Vec<_> = dbs.iter().map(|db| db.id.clone()).collect();
        let replaced = self.replaced.load(Ordering::Acquire);
        if replaced > 0 {
            ids.push(format!("parser-{replaced}"));
        }
        (!ids.is_empty()).then(|| ids.join(":"))
    }
}

fn links(side: &Side, db: &[&scip::Database], path: &str, offset: usize) -> Result<Vec<u8>> {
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
            serde_json::json!(side.identity(db)),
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
        _dirs: [tempfile::TempDir; 2],
        viewer: Arc<Viewer>,
        job: Arc<Subject>,
        queue: Mutex<Queue>,
        cache: Blobs,
        now: Instant,
    }

    impl Reading {
        fn new(files: &[(&str, &[u8])], limit: Duration) -> Self {
            let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
            for (path, text) in files {
                fs::write(dirs[0].path().join(path), text).unwrap();
            }
            let store = rvw_git::DirectoryStore::new(dirs[1].path()).unwrap();
            let reader = Reader::new(dirs[0].path(), Arc::new(store)).unwrap();
            let head = reader.capture("WORKTREE").unwrap();
            let viewer = Arc::new(Viewer::default());
            let job = Arc::new(Subject {
                viewer: Arc::downgrade(&viewer),
                scope: "test".into(),
                directory: dirs[1].path().into(),
                attached: Default::default(),
                revision: Revision {
                    payload: json!({"head":head,"base":null}),
                    ..Default::default()
                },
                reader,
                head: Side::default(),
                base: Side::default(),
                need_base: false.into(),
                cancelled: false.into(),
            });
            let now = Instant::now();
            let mut cache = Blobs::default();
            cache.set_limits(Some(limit), usize::MAX);
            Self {
                _dirs: dirs,
                viewer,
                queue: Mutex::new([(job.clone(), now)].into()),
                job,
                cache,
                now,
            }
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

        fn ask(&self, path: &str, action: &str) -> Value {
            let request = json!({"path":path,"side":"head","action":action,"line":2,"column":1});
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
        let other = [false, true].map(|rebuild| {
            let index = RwLock::default();
            let stats = at.job.build(&mut at.cache, &index, false, rebuild);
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
        // Another snapshot with the same file does not try it again.
        at.cache.set_limits(None, usize::MAX);
        let index = RwLock::default();
        let stats = at.job.build(&mut at.cache, &index, false, false).unwrap();
        assert_eq!((stats.skipped, stats.again.len()), (2, 0));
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
