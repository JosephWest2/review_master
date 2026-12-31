//! One producer shared by owner sessions. Every comparison that a page asks for
//! waits its turn, and the worker keeps two indexes, also while it builds. It
//! forgets them after inactivity. Never hold the queue across Git or parsing.
use super::actions::Shot;
use super::*;
use crate::navigation::{Blobs, Source, Stats};
use crate::scip;
use rvw_intelligence::Grammar;
use rvw_intelligence::navigation::{
    Answer, Badge, Candidates, Identifier, Index, Link, Location, Span, Symbols,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Mutex, RwLock, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How long the worker sleeps with nothing to do.
const IDLE: Duration = Duration::from_secs(10);

/// How many comparisons have an index, with the one that is being built.
const KEPT: usize = 2;

/// How long after its last request a page still counts as waiting. A page that
/// waits asks at least every 1.5 s. Afterwards it is closed, or asks again.
const PATIENCE: Duration = Duration::from_secs(3);

/// How long an index stays that no page asks for.
const UNUSED: Duration = Duration::from_secs(60);

/// What a page asks for. It waits for `Links` without a person.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ask {
    Tree,
    Rows,
    /// One name, or whether the index changed. A page repeats these too, but
    /// only for what a person did there.
    Point,
    Links,
}

#[derive(Default)]
struct Side {
    index: RwLock<Index>,
    done: AtomicBool,
    // A page has the answers it waited for.
    read: AtomicBool,
    // What `parser_id` gave for this index once it was built.
    id: Mutex<Option<String>>,
    // The files that ran out of time. Only the worker uses it.
    again: Mutex<Vec<Source>>,
    // The estimated bytes of the index apart from its parsed files, also while
    // it is built.
    own: Arc<AtomicUsize>,
}

impl Side {
    /// A page got an answer. If the index was done it asks no more.
    fn answered(&self, pending: bool) {
        self.read.fetch_or(!pending, Ordering::AcqRel);
    }
}

/// Tells parser indexes of one snapshot apart by the files that ran out of
/// time. Without any it is None, so an index that was dropped and built again
/// with the same result keeps its id.
fn parser_id(stats: &Stats) -> Option<String> {
    let mut late: Vec<_> = stats.again.iter().map(|(path, _)| path.as_str()).collect();
    late.sort_unstable();
    let hash = blake3::hash(late.join("\0").as_bytes()).to_hex();
    (!late.is_empty()).then(|| format!("without-{}", &hash[..16]))
}

/// The id of a parser index that is not built yet. The page compares only what
/// comes before it.
const PENDING: &str = "pending";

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
    // A person came to this comparison, and it is not being built yet.
    called: AtomicBool,
    // By path, what a stopped build or the version before this one parsed.
    parsed: Mutex<HashMap<String, Arc<Symbols>>>,
    // A page came here from another version of the working tree.
    follows: bool,
    known: Arc<Mutex<Known>>,
    // What pages call it. Several explorations can have the same files.
    shots: Mutex<Vec<Shot>>,
}
type Queue = VecDeque<(Arc<Subject>, Instant)>;
#[derive(Default)]
pub(super) struct Background {
    jobs: Arc<Mutex<Queue>>,
    known: Arc<Mutex<Known>>,
    wake: Mutex<Option<mpsc::SyncSender<()>>>,
}

/// What an index depends on in a payload.
fn sides(payload: &Value) -> Value {
    let base = payload["base"]["manifest"].as_str();
    serde_json::json!({
        "head": {"manifest": payload["head"]["manifest"]},
        "base": base.map(|m| serde_json::json!({"manifest": m})),
    })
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

    /// The page that shows `old` found `new` in the working tree and goes on to
    /// it. The new version gets the files that are parsed, and the last turn:
    /// what a person opened needs one build and is then at rest, and a tree that
    /// changes again and again would always be in front of it. That holds for
    /// the page in use too. A question about a name there, or a focus, puts the
    /// version on screen first, but the next version is last again.
    pub(super) fn follow(
        &self,
        scope: &str,
        reader: &Reader,
        [old, new]: [&Value; 2],
        directory: std::path::PathBuf,
        viewer: Weak<Viewer>,
    ) {
        let [old, new] = [old, new].map(sides);
        let same = |payload: &Value, job: &Subject| {
            job.scope == scope
                && job.revision.payload == *payload
                && job.reader.budgets() == reader.budgets()
        };
        let mut jobs = self.jobs.lock().unwrap();
        let left = jobs.iter().position(|(job, _)| same(&old, job));
        let left = left.and_then(|i| jobs.remove(i)).map(|(job, _)| job);
        // Another window can have gone on from the same version before.
        let left = left.or_else(|| {
            let mut others = jobs.iter().map(|(job, _)| job);
            let other = others.find(|job| job.follows && job.scope == scope && !same(&new, job));
            other.cloned()
        });
        if !jobs.iter().any(|(job, _)| same(&new, job)) {
            let revision = Revision {
                payload: new,
                ..Default::default()
            };
            let known = self.known.clone();
            let mut job = Subject::new(
                viewer,
                scope.into(),
                directory,
                reader.clone(),
                revision,
                known,
            );
            job.follows = true;
            // Behind all that do not follow the tree, but before older versions:
            // the newest one is on screen for the longest time from now.
            let place = jobs.iter().rposition(|(job, _)| !job.follows);
            let place = place.map_or(0, |i| i + 1);
            jobs.insert(place, (job.into(), Instant::now()));
        }
        drop(jobs);
        // A builder can hold the index of the old version for long, so not
        // while the queue is locked.
        if let Some(left) = left {
            left.hand_on(&self.jobs);
            // To free a large index takes a second or two.
            let _ = std::thread::Builder::new().spawn(move || drop(left));
        }
    }

    pub(super) fn schedule(
        &self,
        scope: String,
        reader: &Reader,
        rev: &Revision,
        ask: Ask,
        directory: std::path::PathBuf,
        viewer: Weak<Viewer>,
    ) -> Result<Arc<Subject>> {
        let mut jobs = self.jobs.lock().unwrap();
        let payload = sides(&rev.payload);
        let same = |job: &Subject| {
            job.scope == scope
                && job.revision.payload == payload
                && job.reader.budgets() == reader.budgets()
        };
        let subject = asked(&mut jobs, ask, Instant::now(), same, || {
            let revision = Revision {
                payload: payload.clone(),
                ..Default::default()
            };
            let (scope, known) = (scope.clone(), self.known.clone());
            Subject::new(viewer, scope, directory, reader.clone(), revision, known)
        });
        drop(jobs);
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

/// Gives the comparison that a page asks for its place in the queue, and stops
/// the build under way for one that a person opens or returns to.
fn asked(
    jobs: &mut Queue,
    ask: Ask,
    now: Instant,
    same: impl Fn(&Subject) -> bool,
    new: impl FnOnce() -> Subject,
) -> Arc<Subject> {
    let place = jobs.iter().position(|(job, _)| same(job));
    let (job, comes) = match place.and_then(|i| jobs.remove(i)) {
        Some((job, before)) => (job, now.saturating_duration_since(before) >= PATIENCE),
        None => (Arc::new(new()), true),
    };
    if ask != Ask::Tree && !job.revision.payload["base"].is_null() {
        job.need_base.store(true, Ordering::Release)
    }
    // Only for one that was not asked for lately, or two pages that both ask
    // again and again would stop each other's builds.
    if comes && ask != Ask::Links && job.unbuilt() {
        job.called.store(true, Ordering::Relaxed);
    }
    let first = ask == Ask::Point || comes && ask != Ask::Links;
    let i = if first {
        0
    } else {
        place.unwrap_or(jobs.len())
    };
    jobs.insert(i, (job.clone(), now));
    job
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
        let wait = work(&jobs, &mut cache, &Instant::now);
        // An open page goes on to look for changes, and agents go on too. What
        // that frees stays with the allocator until somebody asks for it.
        if jobs.lock().unwrap().is_empty() {
            super::trim();
        }
        drop(jobs);
        if matches!(
            wake.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ) {
            return;
        }
    }
}

/// The comparison to build next, if a page still waits for one.
fn next(jobs: &Queue, now: Instant) -> Option<Arc<Subject>> {
    let waits = |asked: Instant| now.saturating_duration_since(asked) < PATIENCE;
    let next = jobs
        .iter()
        .find(|(job, asked)| job.unbuilt() && waits(*asked));
    next.map(|(job, _)| job.clone())
}

/// Makes room for the index of `job`, and gives what it dropped. An index that
/// a page still waits to read stays, or two pages could take turns in dropping
/// each other's. Then the error says when to try again. One that lacks files
/// goes last, because its repair is what tells the open pages that they fit now.
fn make_room(
    jobs: &mut Queue,
    job: &Arc<Subject>,
    now: Instant,
) -> std::result::Result<Queue, Duration> {
    let mut dropped = Queue::new();
    loop {
        let held = |(other, _): &&(Arc<Subject>, _)| !Arc::ptr_eq(other, job) && other.has_index();
        if jobs.iter().filter(held).count() < KEPT {
            return Ok(dropped);
        }
        let left = |(other, asked): &(Arc<Subject>, Instant)| {
            if other.unbuilt() || other.read() {
                return Duration::ZERO;
            }
            PATIENCE.saturating_sub(now.saturating_duration_since(*asked))
        };
        let oldest = jobs.iter().enumerate().filter(|(_, entry)| held(entry));
        let (i, entry) = oldest
            .min_by_key(|(_, entry)| (left(entry), entry.0.lacks_files(), entry.1))
            .unwrap();
        if !left(entry).is_zero() {
            return Err(left(entry));
        }
        if entry.0.unbuilt() {
            // It keeps its turn, but starts over.
            let empty = Arc::new(entry.0.without_index());
            dropped.push_back((std::mem::replace(&mut jobs[i].0, empty), now));
        } else {
            dropped.push_back(jobs.remove(i).unwrap());
        }
    }
}

/// Takes out what nobody looks at any more, once all indexes together are over
/// the limit while the one of `job` is built. Two that are both shown stay.
/// `shared` counts each parsed file once, however many indexes hold it.
fn drop_unused(
    jobs: &mut Queue,
    job: &Subject,
    now: Instant,
    shared: &AtomicUsize,
    limit: usize,
) -> Queue {
    let own: usize = jobs.iter().map(|(job, _)| job.own()).sum();
    if shared.load(Ordering::Relaxed) + own <= limit {
        return Queue::new();
    }
    let (kept, unused) = jobs
        .drain(..)
        .partition(|(other, asked)| std::ptr::eq(&**other, job) || !other.left(*asked, now));
    *jobs = kept;
    unused
}

/// Builds or repairs one index, and says how long to sleep then.
fn work(queue: &Mutex<Queue>, cache: &mut Blobs, clock: &(dyn Fn() -> Instant + Sync)) -> Duration {
    let now = clock();
    let mut jobs = queue.lock().unwrap();
    // Without a finished index there is nothing to keep for a page that left.
    let (used, mut dropped): (Queue, Queue) = jobs.drain(..).partition(|(job, asked)| {
        let done = job.head.done.load(Ordering::Acquire);
        let time = if done { UNUSED } else { PATIENCE };
        now.saturating_duration_since(*asked) < time
    });
    *jobs = used;
    let next = next(&jobs, now);
    let mut wait = None;
    if let Some(job) = &next {
        match make_room(&mut jobs, job, now) {
            Ok(old) => {
                dropped.extend(old);
                job.called.store(false, Ordering::Relaxed);
            }
            Err(time) => wait = Some(time),
        }
    }
    // Files left out wait until every first index is built.
    let again = jobs
        .iter()
        .filter_map(|(job, _)| Some((job.due(cache, now)?, job)))
        .min_by_key(|(due, _)| *due)
        .map(|(due, job)| (due, job.clone()));
    if jobs.is_empty() {
        cache.clear();
    }
    drop(jobs);
    if !dropped.is_empty() {
        // Nobody has read anything for a minute.
        if queue.lock().unwrap().is_empty()
            && let Some(viewer) = dropped.iter().find_map(|(job, _)| job.viewer.upgrade())
        {
            viewer.rest();
        }
        drop(dropped);
        super::trim();
    }
    if let Some(wait) = wait {
        return wait;
    }
    if let Some(job) = next {
        cache.forget(now);
        job.build_first(queue, cache, clock);
        return Duration::ZERO;
    }
    match again {
        Some((due, job)) if due <= now => {
            job.read_again(queue, cache, clock, now);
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

/// The names that a person looks for, in all files or in one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Names {
    query: String,
    path: Option<String>,
    // Its name in the base.
    previous: Option<String>,
    // A pane can show the base alone.
    side: Option<Which>,
}
/// The most rows of one answer. A file is listed as a whole before anything is typed.
const NAMES: usize = 100;
const FILE_NAMES: usize = 1000;

impl Subject {
    pub(super) fn new(
        viewer: Weak<Viewer>,
        scope: String,
        directory: std::path::PathBuf,
        reader: Reader,
        revision: Revision,
        known: Arc<Mutex<Known>>,
    ) -> Self {
        Self {
            viewer,
            scope,
            directory,
            attached: Default::default(),
            revision,
            reader,
            head: Side::default(),
            base: Side::default(),
            need_base: false.into(),
            called: Default::default(),
            parsed: Default::default(),
            follows: false,
            known,
            shots: Default::default(),
        }
    }

    /// Notes what a page calls this comparison when it asks for it.
    pub(super) fn called_by(&self, shot: Shot) {
        let mut shots = self.shots.lock().unwrap();
        if !shots.contains(&shot) {
            shots.push(shot);
        }
    }

    /// No page waits for it, and no window shows it. A page in the background
    /// can ask less often than one that is seen.
    fn left(&self, asked: Instant, now: Instant) -> bool {
        now.saturating_duration_since(asked) >= PATIENCE
            && !self
                .viewer
                .upgrade()
                .is_some_and(|viewer| viewer.actions.show(&self.shots.lock().unwrap()))
    }

    /// What its indexes take apart from their parsed files.
    fn own(&self) -> usize {
        self.head.own.load(Ordering::Relaxed) + self.base.own.load(Ordering::Relaxed)
    }

    /// The same comparison without an index, or another one beside it.
    fn with_payload(&self, payload: Value) -> Self {
        let revision = Revision {
            payload,
            ..Default::default()
        };
        Self {
            need_base: self.need_base.load(Ordering::Acquire).into(),
            follows: self.follows,
            ..Self::new(
                self.viewer.clone(),
                self.scope.clone(),
                self.directory.clone(),
                self.reader.clone(),
                revision,
                self.known.clone(),
            )
        }
    }

    fn without_index(&self) -> Self {
        self.with_payload(self.revision.payload.clone())
    }

    fn sides(&self) -> impl Iterator<Item = &Side> {
        let base = self.need_base.load(Ordering::Acquire).then_some(&self.base);
        std::iter::once(&self.head).chain(base)
    }

    /// A side that a page needs has no finished index.
    fn unbuilt(&self) -> bool {
        self.sides().any(|side| !side.done.load(Ordering::Acquire))
    }

    fn read(&self) -> bool {
        self.sides().all(|side| side.read.load(Ordering::Acquire))
    }

    /// Files ran out of time, and are still to be read again.
    fn lacks_files(&self) -> bool {
        self.sides()
            .any(|side| !side.again.lock().unwrap().is_empty())
    }

    /// Also when it only has parsed files, because they take the most memory.
    fn has_index(&self) -> bool {
        self.head.done.load(Ordering::Acquire) || !self.parsed.lock().unwrap().is_empty()
    }

    fn all_parsed(&self) -> HashMap<String, Arc<Symbols>> {
        let mut all = self.parsed.lock().unwrap().clone();
        for side in [&self.base, &self.head] {
            let index = side.index.read().unwrap();
            all.extend(index.parsed().map(|(path, s)| (path.into(), s.clone())));
        }
        all
    }

    /// Keeps the files of an unfinished index for the next build.
    fn keep_parsed(&self) {
        let all = self.all_parsed();
        self.parsed.lock().unwrap().extend(all);
    }

    /// Gives all parsed files to the versions of the same tree that still have
    /// to be built. Never locks the queue and the files at the same time.
    fn hand_on(&self, queue: &Mutex<Queue>) {
        let jobs: Vec<_> = {
            let jobs = queue.lock().unwrap();
            let jobs = jobs.iter().map(|(job, _)| job);
            jobs.filter(|job| job.follows && job.scope == self.scope)
                .filter(|job| !std::ptr::eq(&***job, self))
                .cloned()
                .collect()
        };
        if jobs.is_empty() {
            return;
        }
        let all = self.all_parsed();
        for job in jobs {
            let mut parsed = job.parsed.lock().unwrap();
            // A finished build clears them after it says that it is done.
            if job.unbuilt() {
                parsed.extend(all.iter().map(|(path, s)| (path.clone(), s.clone())));
            }
        }
    }

    /// Builds the first index of one side. It stops for a comparison that a
    /// person comes to, once each time, and then goes on with the files that
    /// it has parsed. A page that only waits never stops it. It also stops when
    /// nobody wants it any more, and takes the room of others like that.
    fn build_first(
        self: &Arc<Self>,
        queue: &Mutex<Queue>,
        cache: &mut Blobs,
        clock: &(dyn Fn() -> Instant + Sync),
    ) {
        let base = self.head.done.load(Ordering::Acquire);
        let side = self.side(base);
        *side.index.write().unwrap() = Index::default();
        let stopped = AtomicBool::new(false);
        let (shared, limit) = (cache.shared.clone(), cache.max_total());
        let stop = || {
            let now = clock();
            let mut jobs = queue.lock().unwrap();
            let unused = drop_unused(&mut jobs, self, now, &shared, limit);
            // The page went on to the next version or was closed, or a person
            // came to another comparison.
            let left = jobs
                .iter()
                .find(|(job, _)| Arc::ptr_eq(job, self))
                .is_none_or(|(_, asked)| self.left(*asked, now));
            let next = next(&jobs, now);
            if left
                || next.is_some_and(|job| {
                    !Arc::ptr_eq(&job, self) && job.called.load(Ordering::Relaxed)
                })
            {
                stopped.store(true, Ordering::Relaxed);
            }
            drop(jobs);
            if !unused.is_empty() {
                drop(unused);
                super::trim();
            }
            stopped.load(Ordering::Relaxed)
        };
        let built = self.build(cache, &side.index, base, None, &stop);
        let finished = !stopped.load(Ordering::Relaxed);
        if finished {
            let id = match built {
                Ok(stats) => {
                    let id = parser_id(&stats);
                    for (_, blob) in &stats.again {
                        // One that is waiting already goes on doing so.
                        if cache.due(blob).is_none() {
                            cache.put_off(blob, clock());
                        }
                    }
                    *side.again.lock().unwrap() = stats.again;
                    id
                }
                Err(_) => {
                    side.index.write().unwrap().incomplete = true;
                    Some("failed".into())
                }
            };
            *side.id.lock().unwrap() = id.clone();
            side.done.store(true, Ordering::Release);
            self.publish(base, id);
            if !self.unbuilt() {
                self.parsed.lock().unwrap().clear();
            }
        } else {
            self.keep_parsed();
            // The last files were read after the page had gone on.
            let left = !queue
                .lock()
                .unwrap()
                .iter()
                .any(|(job, _)| Arc::ptr_eq(job, self));
            if left {
                self.hand_on(queue);
            }
        }
        let mut jobs = queue.lock().unwrap();
        let entry = jobs.iter_mut().find(|(job, _)| Arc::ptr_eq(job, self));
        // The page gets its time to read it, however long the build took.
        if let Some((_, asked)) = entry
            && finished
        {
            *asked = clock();
        }
    }

    fn side(&self, base: bool) -> &Side {
        if base { &self.base } else { &self.head }
    }

    fn key(&self, base: bool) -> String {
        format!("{}\n{base}\n{}", self.scope, self.revision.payload)
    }

    /// Remembers the id of a finished index, and tells open pages if they can
    /// hold another one.
    fn publish(&self, base: bool, id: Option<String>) {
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
    /// left out for lack of time count like an attached index. Call it with
    /// the index locked for answers from that index.
    fn identity(&self, base: bool, dbs: &[&scip::Database]) -> Option<String> {
        let side = self.side(base);
        let parser = if side.done.load(Ordering::Acquire) {
            side.id.lock().unwrap().clone()
        } else {
            Some(PENDING.into())
        };
        let ids: Vec<_> = dbs.iter().map(|db| db.id.clone()).chain(parser).collect();
        (!ids.is_empty()).then(|| ids.join(":"))
    }

    /// When the first of the files left out may be read again.
    fn due(&self, cache: &Blobs, now: Instant) -> Option<Instant> {
        let due = |base| {
            let again = self.side(base).again.lock().unwrap();
            let due = again.iter().map(|(_, id)| cache.due(id).unwrap_or(now));
            due.min()
        };
        [false, true].into_iter().filter_map(due).min()
    }

    /// Reads the files again that ran out of time. When one fits now, builds a
    /// new index around it from the files already parsed, because answers
    /// anywhere may have depended on it. Readers use the old one until then.
    /// A comparison that has no index yet does not wait for any of this.
    fn read_again(
        &self,
        queue: &Mutex<Queue>,
        cache: &mut Blobs,
        clock: &dyn Fn() -> Instant,
        now: Instant,
    ) {
        let stopped = AtomicBool::new(false);
        let stop = || {
            if next(&queue.lock().unwrap(), now).is_some() {
                stopped.store(true, Ordering::Relaxed);
            }
            stopped.load(Ordering::Relaxed)
        };
        let sides = [false, true].map(|base| (base, self.side(base).again.lock().unwrap().clone()));
        let Ok((head, before)) = self.reader.saved(&self.revision) else {
            for (_, id) in sides.iter().flat_map(|(_, files)| files) {
                cache.put_off(id, clock());
            }
            return;
        };
        // The files just read have to stay in the cache during the builds.
        let read = sides.map(|(base, files)| {
            let snapshot = if base { before.as_ref() } else { Some(&head) };
            let read = snapshot.map(|s| cache.retry(&self.reader, s, &files, clock, stop));
            (base, files, read.unwrap_or_default())
        });
        for (base, files, read) in &read {
            if read.is_empty() {
                continue;
            }
            let used = self.replace(cache, *base, files, read, &stop);
            for ((_, id), _) in read {
                if used {
                    cache.done(id);
                } else if !stop() {
                    cache.put_off(id, clock());
                }
                // Stopped, it goes on right after what it made room for.
            }
        }
    }

    /// Builds one side again with the files just read, and puts the result in
    /// place of the current index unless it is worse.
    fn replace(
        &self,
        cache: &mut Blobs,
        base: bool,
        files: &[Source],
        read: &[(Source, Arc<Symbols>)],
        stop: &(dyn Fn() -> bool + Sync),
    ) -> bool {
        let side = self.side(base);
        let index = RwLock::default();
        let read: HashSet<_> = read.iter().map(|((path, _), _)| path).collect();
        let late = files.iter().map(|(path, _)| path);
        let late = late.filter(|path| !read.contains(path));
        let late = late.map(String::as_str).collect();
        // On a snapshot over the size limit both indexes stop early.
        let limited = side.index.read().unwrap().stopped;
        let Ok(stats) = self.build(cache, &index, base, Some(&late), stop) else {
            return false;
        };
        if stop() || stats.limited && !limited {
            return false;
        }
        let id = parser_id(&stats);
        let mut index = index.into_inner().unwrap();
        {
            let mut current = side.index.write().unwrap();
            std::mem::swap(&mut *current, &mut index);
            *side.id.lock().unwrap() = id.clone();
        }
        *side.again.lock().unwrap() = stats.again;
        drop(index);
        super::trim();
        self.publish(base, id);
        true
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
                    scip::navigation(all, &self.scope, &self.reader, snapshot)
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

    /// The attached indexes that `identity` starts with. For lists of a
    /// comparison that no page shows, so it builds and announces nothing.
    pub(super) fn attached_ids(&self) -> Result<Vec<u8>> {
        // Without its files it is not known what is attached.
        self.reader
            .saved(&self.revision)
            .map_err(super::read_error)?;
        let attached = self.attached();
        let mut seen = crate::indexing::Seen::new();
        let [head, base] = [&attached.head, &attached.base].map(|all| {
            let current = all
                .iter()
                .filter(|db| db.changed(&self.scope, &mut seen).is_none());
            let ids: Vec<_> = current.map(|db| db.id.as_str()).collect();
            ids.join(":")
        });
        json(serde_json::json!({"head": head, "base": base}))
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
        late: Option<&HashSet<&str>>,
        stop: &(dyn Fn() -> bool + Sync),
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
        cache.own = self.side(base).own.clone();
        if let Some(late) = late {
            cache.rebuild(late, &self.reader, snapshot, &changed, index, stop)
        } else {
            cache.build(&self.reader, snapshot, &changed, index, stop)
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
            let pending = [&self.head, &self.base].map(|s| !s.done.load(Ordering::Acquire));
            let ids = serde_json::json!({
                "head": self.identity(false, &self.current(&attached.head)),
                "base": self.identity(true, &self.current(&attached.base)),
            });
            self.head.answered(pending[0]);
            self.base.answered(pending[1]);
            return json(ids);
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
        side.answered(pending);
        let uses = matches!(req.action, Action::References);
        let semantic = scip::File::at(&db, &req.path, Some(line));
        let index = side.index.read().unwrap();
        let attachment = self.identity(req.side == Which::Base, &db);
        let parser_response = |columns, answer, incomplete| {
            let incomplete = incomplete
                || pending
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
        if let Some((span, mut answer, exact, mut incomplete)) = semantic
            .as_ref()
            .and_then(|file| file.page(line, column, uses, req.offset))
        {
            // The export's uses are exact in the files it holds. Uses in the
            // others, such as skipped files, follow from the parser.
            let mut unchecked = false;
            let file = semantic.as_ref().filter(|_| uses);
            let unnamed = file.map(|f| f.unnamed(line, column)).unwrap_or_default();
            incomplete |= !unnamed.is_empty();
            if let Answer::Matches {
                badge: Badge::ScipUses,
                targets,
                truncated,
            } = &mut answer
                && !*truncated
            {
                let others = |path: &str, span: Span| match unnamed.get(path) {
                    Some(exact) => !exact.contains(&span),
                    None => scip::owner(&db, path).is_none(),
                };
                let offset = req.offset.saturating_sub(exact);
                let rest = index.references_in(&req.path, line, column, offset, others);
                let more = pending
                    || matches!(&rest, Answer::Matches { targets, .. } if !targets.is_empty());
                if targets.is_empty() && (more || req.offset > 0) {
                    return parser_response(Some(span.columns), rest, incomplete);
                }
                unchecked = pending;
                *truncated = more;
            }
            let package = !uses && semantic.as_ref().and_then(|f| f.package(span)).is_some();
            let external = package || matches!(answer, Answer::External { .. });
            if external
                && index
                    .name_span(&req.path, line, column)
                    .is_some_and(|s| s.columns == span.columns)
            {
                let mut local = index.lookup(&req.path, line, column);
                if prefer_parser(&local, &answer, semantic.as_ref(), &index, span) {
                    if let Some(file) = &semantic {
                        put_first(&mut local, |t| file.favors(span, &index, t));
                        if let Some(answer) = vendored(&local, file, &index, span) {
                            local = answer;
                        }
                    }
                    return parser_response(Some(span.columns), local, false);
                }
            }
            // The parser may still find a local destination for this use.
            // Attached definitions and exact use lists are already final.
            let pending = pending && external;
            let file = semantic.as_ref().filter(|_| external && !uses);
            return json(serde_json::json!({
                "pending": pending,
                "attachment": attachment,
                "incomplete": pending || unchecked || incomplete,
                "columns": span.columns,
                "answer": answer,
                "type": file.and_then(|f| f.type_of(line, column)),
            }));
        }
        let answer = match req.action {
            Action::References => index.references(&req.path, line, column, req.offset),
            _ => index.lookup(&req.path, line, column),
        };
        // A point lookup can reach the reader before the streamed links.
        // Return the same parser range for positioning the results then.
        let columns = index.name_span(&req.path, line, column).map(|s| s.columns);
        let left_out = uses && semantic.is_some_and(|file| file.leaves_out());
        parser_response(columns, answer, left_out)
    }

    /// What is there already, also while the index is built. Names that only the base has
    /// come last.
    pub(super) fn symbols(&self, names: &Names) -> Result<Vec<u8>> {
        let path = names.path.as_deref();
        let most = if path.is_some() { FILE_NAMES } else { NAMES };
        let compares = !self.revision.payload["base"].is_null();
        let done = |side: &Side| side.done.load(Ordering::Acquire);
        // Taken before the names, so that none can come unnoticed.
        let pending = !done(&self.head) || compares && !done(&self.base);
        let (head, base) = (
            self.head.index.read().unwrap(),
            self.base.index.read().unwrap(),
        );
        let alone = compares && names.side == Some(Which::Base);
        let shown = if alone { &base } else { &head };
        let (mut found, mut total) = shown.find(&names.query, path, most);
        // Until all is read, a name can be in a file of the head that is still to come.
        if compares && !pending && !alone {
            let path = names.previous.as_deref().or(path);
            let (removed, n) = base.find_removed(&head, &names.query, path, most);
            found.extend(removed);
            found.truncate(most);
            total += n;
        }
        json(serde_json::json!({
            "names": found,
            "total": total,
            "pending": pending,
            "incomplete": head.incomplete && !pending,
            "unread": match path {
                Some(path) => usize::from(shown.left_out(path).is_some()),
                None => head.unread_count(),
            },
            "reads": path.is_none_or(|path| {
                head.reads(path) || base.reads(names.previous.as_deref().unwrap_or(path))
            }),
        }))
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
        Answer::Jump { .. } if file.is_some_and(|f| f.package(span).is_some()) => true,
        Answer::Jump { target, .. } => missing(target),
        Answer::Matches {
            badge: Badge::Scoped | Badge::Resolved,
            targets,
            ..
        } if !matches!(external, Answer::External { saved: true, .. }) => {
            targets.iter().all(missing)
        }
        // A list stays when one of its places could be the omitted declaration,
        // if they are guesses or if it is certain that it was omitted.
        Answer::Matches {
            badge: Badge::Scoped | Badge::Resolved | Badge::BestMatches,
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

/// A jump in place of a list where the index says which of its places it is.
fn vendored<'a>(
    list: &Answer<'a>,
    file: &scip::File<'_>,
    index: &Index,
    span: Span,
) -> Option<Answer<'a>> {
    let Answer::Matches {
        targets,
        truncated: false,
        ..
    } = list
    else {
        return None;
    };
    let target = targets[file.vendored(span, index, targets)?].clone();
    let badge = Badge::Resolved;
    Some(Answer::Jump { badge, target })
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

// Merge before resolving syntax. Only an answer that yields to one on the same
// name needs a parser lookup. Other attached definitions take precedence.
fn merged<'a>(
    syntax: impl Iterator<Item = Identifier<'a>>,
    semantic: impl Iterator<Item = Link<'a>>,
    yields: impl Fn(&Link) -> bool,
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
        if span.columns == b.span.columns && yields(b) {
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
    let mut comments = HashMap::new();
    let skip = if semantic.is_some() { offset } else { 0 };
    let all = merged(
        index.identifiers(path, offset - skip),
        semantic.iter().flat_map(scip::File::links),
        |link| {
            let package = || semantic.as_ref()?.package(link.span);
            matches!(link.answer, Answer::External { .. }) || package().is_some()
        },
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
            Entry::Ready(mut link) => {
                if let Answer::Jump { target, .. } = &mut link.answer
                    && target.documentation.is_none()
                {
                    // Many names share a declaration. Its path is one string.
                    let place = (target.path.as_ptr(), target.span);
                    let find = || index.comment(target).unwrap_or_default();
                    (target.documentation, target.documentation_lines) =
                        *comments.entry(place).or_insert_with(find);
                }
                link
            }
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
                        if let Answer::Jump { target, .. } = &mut local.answer
                            && let Some(help) = file.package(link.span).filter(|h| !h.is_empty())
                        {
                            target.documentation = Some(help);
                        }
                        let first = |t: &Location<'_>| file.favors(link.span, &index, t);
                        let list = match &local.answer {
                            Answer::Candidates { id } => &lists.answers()[*id],
                            answer => answer,
                        };
                        if let Some(answer) = vendored(list, file, &index, link.span) {
                            local.answer = answer;
                        }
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
    if next.is_none() {
        side.answered(pending);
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

        /// With `compare` the base has one file less, `NEW`.
        fn open(files: &[(&str, &[u8])], limit: Duration, compare: bool) -> Self {
            let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
            for (path, text) in files {
                let path = dirs[0].path().join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            let store = rvw_git::DirectoryStore::new(dirs[1].path()).unwrap();
            let reader = Reader::new(dirs[0].path(), Arc::new(store)).unwrap();
            let base = if compare {
                reader.capture("WORKTREE").unwrap()
            } else {
                Value::Null
            };
            if compare {
                fs::write(dirs[0].path().join(NEW.0), NEW.1).unwrap();
            }
            let viewer = Arc::new(Viewer::default());
            let job = Self::job(&viewer, &reader, dirs[1].path(), &Default::default(), base);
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
            base: Value,
        ) -> Arc<Subject> {
            let head = reader.capture("WORKTREE").unwrap();
            let revision = Revision {
                payload: json!({"head":head,"base":&base}),
                ..Default::default()
            };
            let (viewer, reader) = (Arc::downgrade(viewer), reader.clone());
            let mut job = Subject::new(
                viewer,
                "test".into(),
                directory.into(),
                reader,
                revision,
                known.clone(),
            );
            *job.need_base.get_mut() = !base.is_null();
            job.into()
        }

        /// Opens what is in the working tree now, as a request does.
        fn reopen(&mut self) {
            let old = &self.job;
            let base = old.revision.payload["base"].clone();
            let (directory, known) = (self.dirs[1].path(), &old.known);
            self.job = Self::job(&self.viewer, &old.reader, directory, known, base);
            let mut queue = self.queue.lock().unwrap();
            queue.push_front((self.job.clone(), self.now));
        }

        /// Lets the worker go on until it sleeps, then lets that time pass.
        fn step(&mut self) -> Duration {
            loop {
                let wait = work(&self.queue, &mut self.cache, &|| self.now);
                if !wait.is_zero() {
                    self.now += wait;
                    // The readers keep reading.
                    for (_, used) in self.queue.lock().unwrap().iter_mut() {
                        *used = self.now;
                    }
                    return wait;
                }
            }
        }

        fn pass(&mut self, seconds: u64) {
            let end = self.now + Duration::from_secs(seconds);
            while self.now < end {
                self.step();
            }
        }

        /// Opens a window that shows this comparison.
        fn show(&self) {
            let snapshot = json!({"review_id":"rv_1","revision":1});
            self.job.called_by(crate::viewer::actions::shot(&snapshot));
            self.viewer.open("test", snapshot);
        }

        fn change(&mut self, text: &str) {
            fs::write(self.dirs[0].path().join("change.txt"), text).unwrap();
            self.reopen();
        }

        fn events(&self) -> u64 {
            self.viewer.indexes.borrow().0
        }

        fn step_until_empty(&mut self) {
            work(&self.queue, &mut self.cache, &|| self.now);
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

    const NEW: (&str, &[u8]) = ("new.ts", b"export const more = 1;\n");
    const LIB: (&str, &[u8]) = ("lib.ts", b"export function price() {}\n");
    const USE: (&str, &[u8]) = ("use.ts", b"import { price } from './lib';\nprice();\n");

    #[test]
    fn a_name_that_was_not_read_yet_is_not_said_to_be_missing() {
        let large = "// long\n".repeat(200_000);
        let files = [LIB, ("notes.txt", b"price"), ("large.ts", large.as_bytes())];
        let mut reading = Reading::open(&files, Duration::from_secs(60), true);
        let ask = |reading: &Reading, query: &str, path: Option<&str>| -> Value {
            let names = json!({"query":query,"path":path});
            let bytes = reading.job.symbols(&decode(names).unwrap()).unwrap();
            serde_json::from_slice(&bytes).unwrap()
        };
        let early = ask(&reading, "price", None);
        assert_eq!(json!([early["names"], early["pending"]]), json!([[], true]));
        reading.step();
        let found = ask(&reading, "price", None);
        assert_eq!(found["names"][0]["path"], "lib.ts");
        assert_eq!(
            json!([found["total"], found["pending"], found["unread"]]),
            json!([1, false, 1])
        );
        assert_eq!(ask(&reading, "", Some("lib.ts"))["reads"], true);
        assert_eq!(ask(&reading, "", Some("notes.txt"))["reads"], false);
        let left_out = ask(&reading, "", Some("large.ts"));
        assert_eq!(
            json!([left_out["reads"], left_out["unread"]]),
            json!([true, 1])
        );
    }

    #[test]
    fn a_file_that_ran_out_of_time_says_so_and_comes_back() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        at.step();
        let page = at.ask("use.ts", "links");
        assert_eq!(page["links"], json!([]));
        assert_eq!(page["pending"], false);
        assert_eq!(page["incomplete"], true);
        assert_eq!(page["left_out"], "parse time limit");
        assert!(page["attachment"].as_str().unwrap().starts_with("without-"));
        // No index is attached, so an open list has nothing to hear of.
        let attached = at.job.attached_ids().unwrap();
        assert_eq!(attached, br#"{"base":"","head":""}"#);
        for action in ["definition", "references"] {
            let answer = at.ask("use.ts", action);
            assert_eq!(answer["answer"]["kind"], "none", "{action}");
            assert_eq!(answer["incomplete"], true, "{action}");
        }

        at.cache.set_limits(None, usize::MAX);
        // A file that another snapshot's build could read stays in later ones.
        let other = [None, Some(&HashSet::new())].map(|late| {
            let index = RwLock::default();
            let stats = at.job.build(&mut at.cache, &index, false, late, &|| false);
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
    fn a_busy_spell_of_any_length_ends_with_every_file_back() {
        let mut at = Reading::open(&[LIB, USE], Duration::ZERO, true);
        at.job.need_base.store(false, Ordering::Release);
        at.pass(100);
        // The base is asked for, and then another snapshot, late in the spell.
        at.job.need_base.store(true, Ordering::Release);
        at.pass(1);
        at.change("late");
        at.pass(1);
        assert_eq!(at.ask("use.ts", "links")["left_out"], "parse time limit");
        // Every id is new to the page, so there is nothing to tell it.
        assert_eq!(at.events(), 0);
        at.cache.set_limits(None, usize::MAX);
        // No longer than the spell was.
        at.pass(100);
        let jobs: Vec<_> = at
            .queue
            .lock()
            .unwrap()
            .iter()
            .map(|j| j.0.clone())
            .collect();
        assert_eq!(jobs.len(), 2);
        for job in jobs {
            at.job = job;
            for side in ["head", "base"] {
                let page = at.ask_side(side, "use.ts", "links");
                assert_eq!(page["left_out"], Value::Null, "{side}");
            }
        }
        assert_eq!(at.events(), 4);
    }

    #[test]
    fn a_file_that_always_needs_longer_costs_less_and_less() {
        let mut at = Reading::new(&[LIB], Duration::ZERO);
        let blob = at.job.reader.saved(&at.job.revision).unwrap().0.files()[LIB.0]
            .id
            .clone();
        let mut dues = HashSet::new();
        // An hour of new snapshots.
        for i in 0..360 {
            at.change(&i.to_string());
            at.queue.lock().unwrap().truncate(2);
            let end = at.now + Duration::from_secs(10);
            while at.now < end {
                at.step();
                dues.insert(at.cache.due(&blob).unwrap());
            }
        }
        assert!(dues.len() < 25, "{} tries", dues.len());
        assert_eq!(at.events(), 0);
    }

    #[test]
    fn a_new_comparison_does_not_wait_for_files_read_again() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        at.step();
        at.cache.set_limits(None, usize::MAX);
        let first = at.job.clone();
        at.change("new");
        let second = at.queue.lock().unwrap().pop_front().unwrap();
        // The first file is read. Then someone opens the other comparison.
        let asked = std::sync::atomic::AtomicU32::new(0);
        let clock = || {
            if asked.fetch_add(1, Ordering::Relaxed) == 2 {
                at.queue.lock().unwrap().push_front(second.clone());
            }
            at.now
        };
        work(&at.queue, &mut at.cache, &clock);
        assert_eq!(
            at.queue.lock().unwrap().len(),
            2,
            "asked {}",
            asked.into_inner()
        );
        assert_eq!(at.events(), 0);
        work(&at.queue, &mut at.cache, &|| at.now);
        assert!(at.job.head.done.load(Ordering::Acquire));
        // The older one goes on right after that.
        at.step();
        assert_eq!(at.events(), 1);
        at.job = first;
        assert_eq!(at.ask("use.ts", "links")["left_out"], Value::Null);
    }

    /// Pages ask on until they have their links, and none of them can hurry.
    #[test]
    fn any_number_of_pages_left_alone_comes_to_rest() {
        let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
        let store = rvw_git::DirectoryStore::new(dirs[1].path()).unwrap();
        let reader = Reader::new(dirs[0].path(), Arc::new(store)).unwrap();
        // No file in common, and one small snapshot behind the large ones.
        let mut base = Value::Null;
        let mut pages = vec![];
        for (page, files) in [150, 150, 150, 1, 150].into_iter().enumerate() {
            for i in 0..150 {
                let path = dirs[0].path().join(format!("f{i}.ts"));
                if i < files {
                    let text = format!("export const f{i} = {page};\n").repeat(40);
                    fs::write(path, text).unwrap();
                } else {
                    fs::remove_file(path).unwrap();
                }
            }
            let head = reader.capture("WORKTREE").unwrap();
            let payload = json!({"head":head,"base":&base});
            base = head;
            let revision = Revision {
                payload,
                ..Default::default()
            };
            pages.push((revision, vec!["head", "base"]));
        }
        pages[0].1.pop();
        let background = Background::default();
        let viewer = Arc::new(Viewer::default());
        let ask = |revision: &Revision, ask, side: &str| {
            let (scope, directory) = ("test".into(), dirs[1].path().into());
            let viewer = Arc::downgrade(&viewer);
            let job = background.schedule(scope, &reader, revision, ask, directory, viewer);
            let request = json!({"path":"f0.ts","side":side,"action":"links"});
            let answer = job.unwrap().request(decode(request).unwrap()).unwrap();
            serde_json::from_slice::<Value>(&answer).unwrap()
        };
        for (revision, _) in &pages {
            ask(revision, Ask::Rows, "head");
        }
        let start = Instant::now();
        while pages.iter().any(|(_, waits)| !waits.is_empty()) {
            for (revision, waits) in &mut pages {
                waits.retain(|side| ask(revision, Ask::Links, side)["pending"] == true);
            }
            // Only ends a failure. It does not wait for this.
            let waited = start.elapsed();
            assert!(waited < Duration::from_secs(60), "still waiting");
        }
        let jobs = background.jobs.lock().unwrap();
        assert!(jobs.iter().filter(|(job, _)| job.has_index()).count() <= KEPT);
    }

    #[test]
    fn a_question_gives_a_comparison_its_place() {
        let at = Reading::new(&[LIB], Duration::ZERO);
        let old = at.job.reader.clone();
        let make = || {
            let revision = Revision {
                payload: json!({"head":{"manifest":"m"},"base":{"manifest":"b"}}),
                ..Default::default()
            };
            Subject::new(
                Weak::new(),
                "s".into(),
                "".into(),
                old.clone(),
                revision,
                Default::default(),
            )
        };
        // How long ago the middle one was asked for, if it is there at all. Then
        // where it goes, and whether it stops the build under way.
        let (recent, long) = (Some(Duration::from_secs(2)), Some(PATIENCE));
        for (ask, before, place, stops) in [
            (Ask::Links, None, 2, false),
            (Ask::Links, recent, 1, false),
            (Ask::Links, long, 1, false),
            (Ask::Rows, None, 0, true),
            (Ask::Rows, recent, 1, false),
            (Ask::Rows, long, 0, true),
            (Ask::Tree, None, 0, true),
            (Ask::Tree, recent, 1, false),
            (Ask::Point, None, 0, true),
            (Ask::Point, recent, 0, false),
            (Ask::Point, long, 0, true),
        ] {
            let now = at.now + PATIENCE;
            let mut jobs: Queue = [(make().into(), now), (make().into(), now)].into();
            let job = Arc::new(make());
            if let Some(ago) = before {
                jobs.insert(1, (job.clone(), now - ago));
            }
            let is = |other: &Subject| std::ptr::eq(other, &*job);
            let found = asked(&mut jobs, ask, now, is, make);
            let i = jobs.iter().position(|(job, _)| Arc::ptr_eq(job, &found));
            let called = found.called.load(Ordering::Relaxed);
            let case = format!("{ask:?} after {before:?}");
            assert_eq!((i, called), (Some(place), stops), "{case}");
            assert_eq!(jobs[place].1, now, "{case}");
            let base = found.need_base.load(Ordering::Relaxed);
            assert_eq!(base, ask != Ask::Tree, "{case}");
        }
    }

    // A person opens a commit beside a window whose tree changes all the time.
    #[test]
    fn a_tree_that_changes_waits_for_what_a_person_opened() {
        let mut at = Reading::new(&[LIB, USE], Duration::from_secs(3600));
        let background = Background::default();
        let reader = at.job.reader.clone();
        let directory = at.dirs[1].path().to_owned();
        let viewer = at.viewer.clone();
        let live = |text: &str| {
            fs::write(at.dirs[0].path().join("new.ts"), text).unwrap();
            fs::write(at.dirs[0].path().join("live.ts"), "let a = 1;\n").unwrap();
            sides(&json!({"head":reader.capture("WORKTREE").unwrap(),"base":null}))
        };
        let ask = |payload: &Value, ask| {
            let mut jobs = background.jobs.lock().unwrap();
            let same = |job: &Subject| job.revision.payload == *payload;
            let make = || panic!("{ask:?} for a version that is not there");
            asked(&mut jobs, ask, Instant::now(), same, make)
        };
        let mut shown = live("export const v = 0;\n");
        let opened = sides(&at.job.revision.payload);
        at.job = at.job.with_payload(opened.clone()).into();
        let first = Arc::new(at.job.with_payload(shown.clone()));
        let entries = [(at.job.clone(), at.now), (first, at.now)];
        background.jobs.lock().unwrap().extend(entries);
        for version in 1..5 {
            let next = live(&format!("export const v = {version};\n"));
            let owner = Arc::downgrade(&viewer);
            background.follow("test", &reader, [&shown, &next], directory.clone(), owner);
            // The page shows it, which is no more than the refresh.
            ask(&next, Ask::Rows);
            ask(&next, Ask::Tree);
            ask(&opened, Ask::Links);
            shown = next;
            if version == 1 {
                work(&background.jobs, &mut at.cache, &Instant::now);
                assert!(!ask(&opened, Ask::Links).unbuilt());
                assert!(ask(&shown, Ask::Links).unbuilt());
            } else {
                // Only what changed has to be parsed from here on.
                at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
            }
            work(&background.jobs, &mut at.cache, &Instant::now);
            let job = ask(&shown, Ask::Links);
            assert!(!job.unbuilt(), "version {version}");
            let index = job.head.index.read().unwrap();
            assert_eq!(index.left_out("live.ts"), None);
            let limit = (version > 1).then_some("parse time limit");
            assert_eq!(index.left_out("new.ts"), limit);
            // The one that a person opened keeps its index, and nothing piles up.
            let jobs = background.jobs.lock().unwrap();
            assert_eq!(jobs.len(), 2);
            assert!(jobs.iter().any(|(job, _)| Arc::ptr_eq(job, &at.job)));
        }
    }

    // Two windows show a tree that changes, and look at it at different times.
    #[test]
    fn two_windows_on_a_changing_tree_share_the_parsed_files() {
        for (third, files) in [(Some([1, 2]), 3), (None, 3)] {
            let more = ("more.ts", &b"export const c = 1;\n"[..]);
            let mut at = Reading::new(&[LIB, USE, more], Duration::from_secs(3600));
            let background = Background::default();
            let reader = at.job.reader.clone();
            let versions: Vec<_> = (0..3)
                .map(|i| {
                    fs::write(at.dirs[0].path().join("change.txt"), i.to_string()).unwrap();
                    sides(&json!({"head":reader.capture("WORKTREE").unwrap(),"base":null}))
                })
                .collect();
            at.job = at.job.with_payload(versions[0].clone()).into();
            let shown = (at.job.clone(), Instant::now());
            background.jobs.lock().unwrap().push_back(shown);
            work(&background.jobs, &mut at.cache, &Instant::now);
            assert!(!at.job.unbuilt());
            // Another page waits for a commit.
            let commit = Arc::new(at.job.with_payload(json!({"head":{"manifest":"c"}})));
            let waits = (commit.clone(), Instant::now());
            background.jobs.lock().unwrap().push_back(waits);
            for [from, to] in [[0, 1], [0, 2]].into_iter().chain(third) {
                let owner = Arc::downgrade(&at.viewer);
                let step = [&versions[from], &versions[to]];
                background.follow("test", &reader, step, at.dirs[1].path().into(), owner);
            }
            let jobs = background.jobs.lock().unwrap();
            let entries: Vec<_> = jobs
                .iter()
                .map(|(job, _)| job)
                .filter(|job| job.revision.payload == versions[2])
                .collect();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].parsed.lock().unwrap().len(), files);
            // The commit comes first, and then the newest version.
            assert!(Arc::ptr_eq(&jobs[0].0, &commit));
            assert_eq!(jobs[1].0.revision.payload, versions[2]);
            assert_eq!(jobs.len(), if third.is_some() { 2 } else { 3 });
            // It has none of these files, and a finished version needs none.
            assert!(commit.parsed.lock().unwrap().is_empty());
            let newest = jobs[1].0.clone();
            assert!(newest.without_index().follows);
            drop(jobs);
            background.jobs.lock().unwrap().pop_front();
            work(&background.jobs, &mut at.cache, &Instant::now);
            assert!(!newest.unbuilt());
            at.job.hand_on(&background.jobs);
            assert!(newest.parsed.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn only_a_page_that_goes_on_takes_its_index_along() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        fs::create_dir(&repo).unwrap();
        fs::write(repo.join("lib.ts"), "let a = 1;\n").unwrap();
        let api = crate::Api::open(root.path(), 0, "a".repeat(64)).await;
        let api = api.unwrap();
        let at = Instant::now();
        let shot = api.explore(json!({"repo":repo})).await.unwrap();
        let id = shot["exploration_id"].clone();
        let rows = json!({"exploration_id":id,"path":"lib.ts"});
        api.viewer_request("file_rows", rows).await.unwrap();
        let manifests = || {
            let jobs = api.viewer.background.jobs.lock().unwrap();
            let manifest = |job: &Subject| job.revision.payload["head"]["manifest"].clone();
            jobs.iter()
                .map(|(job, _)| manifest(job))
                .collect::<Vec<_>>()
        };
        let first = manifests();
        assert_eq!(first.len(), 1);
        // The daemon knows whether a window shows it.
        let job = api.viewer.background.jobs.lock().unwrap()[0].0.clone();
        let mut report = json!({"view":format!("vw_{:032}", 1),"report":1,"visit":0,"ack":0});
        report["context"] = json!({"snapshot":{"exploration_id":id},"files":{}});
        for (action, shown) in [("viewer_state", true), ("viewer_close", false)] {
            let sent = api.viewer_owner(1, action, report.clone()).await;
            sent.unwrap();
            assert_eq!(job.left(at, at + PATIENCE), !shown, "{action}");
        }
        // It may stay on its version however often that has a newer one.
        let from = json!({"exploration_id":id});
        for (file, changed) in [("lib.ts", true), ("other.ts", false)] {
            fs::write(repo.join(file), "let b = 2;\n").unwrap();
            let refresh = json!({"from":from,"refresh":true,"watching":"lib.ts"});
            let next = api.explore(refresh).await.unwrap();
            assert_eq!(next["changed"], changed);
            let mut tree = json!({"exploration_id":next["exploration_id"],"limit":9,"offset":0});
            api.viewer_request("file_tree", tree.clone()).await.unwrap();
            // Nor when a person looks at the names of files in that one.
            assert_eq!(manifests(), first, "{file}");
            if !changed {
                let goes = json!({"from":from,"follows":next["exploration_id"]});
                api.explore(goes).await.unwrap();
                let now = manifests();
                assert_eq!((now.len(), now == first), (1, false));
                // A page without code asks for its index with the names.
                api.viewer.background.jobs.lock().unwrap().clear();
                tree["navigation"] = json!(true);
                api.viewer_request("file_tree", tree).await.unwrap();
                assert_eq!(manifests(), now);
            }
            fs::write(repo.join("lib.ts"), "let a = 1;\n").unwrap();
        }
        // Another repository cannot get its files.
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let other = api.explore(json!({"path":elsewhere})).await.unwrap();
        let goes = json!({"from":from,"follows":other["exploration_id"]});
        assert!(api.explore(goes).await.is_err());
    }

    // Three pages, each with a file that does not fit in a first build beside
    // others. It comes back later, or it was there before the machine was busy.
    #[test]
    fn a_file_that_fitted_once_is_not_lost_again() {
        for before in [false, true] {
            let mut at = Reading::new(&[LIB], Duration::ZERO);
            let lines = if before { 4_000 } else { 1 };
            let pages: Vec<_> = (0..3)
                .map(|i| {
                    let text = format!("let a = {i};\n").repeat(lines);
                    fs::write(at.dirs[0].path().join(LIB.0), text).unwrap();
                    at.reopen();
                    at.job.clone()
                })
                .collect();
            at.queue.lock().unwrap().clear();
            let (mut heard, mut builds, mut waits) = (0, 0, [true; 3]);
            for round in 0..200 {
                // Another window's news makes every page read again.
                if heard != at.events() || round == 50 {
                    heard = at.events();
                    waits = [true; 3];
                }
                for (page, waits) in pages.iter().zip(&mut waits) {
                    if *waits {
                        let mut jobs = at.queue.lock().unwrap();
                        let same = |job: &Subject| job.revision.payload == page.revision.payload;
                        let new = || page.without_index();
                        let job = asked(&mut jobs, Ask::Links, at.now, same, new);
                        drop(jobs);
                        at.job = job;
                        let answer = at.ask(LIB.0, "links");
                        *waits = answer["pending"] == true;
                        assert!(!before || *waits || answer["left_out"].is_null());
                    }
                }
                let first = next(&at.queue.lock().unwrap(), at.now).is_some();
                let busy = first && !(before && round < 20);
                let limit = Duration::from_secs(if busy { 0 } else { 3600 });
                at.cache.set_limits(Some(limit), usize::MAX);
                builds += u32::from(first);
                at.now += work(&at.queue, &mut at.cache, &|| at.now).min(PATIENCE / 2);
            }
            assert!(waits == [false; 3] && builds < 20, "{builds} builds");
            let jobs = at.queue.lock().unwrap();
            assert!(!jobs.iter().any(|(job, _)| job.lacks_files()));
        }
    }

    #[test]
    fn only_a_person_stops_a_build_under_way() {
        for (called, first) in [(true, "new"), (false, "old")] {
            let mut at = Reading::new(&[LIB, USE], Duration::from_secs(3600));
            let old = at.job.clone();
            old.called.store(true, Ordering::Relaxed);
            at.change("new");
            let new = at.queue.lock().unwrap().pop_front().unwrap();
            new.0.called.store(called, Ordering::Relaxed);
            // The build cannot go on until this is released.
            let held = old.head.index.read().unwrap();
            let (queue, now) = (&at.queue, at.now);
            std::thread::scope(|s| {
                let cache = &mut at.cache;
                s.spawn(move || work(queue, cache, &|| now));
                while old.called.load(Ordering::Relaxed) {
                    std::thread::yield_now();
                }
                queue.lock().unwrap().push_front(new);
                drop(held);
            });
            at.step();
            let known = old.known.lock().unwrap();
            let (key, _) = known.front().unwrap();
            let done = if *key == old.key(false) { "old" } else { "new" };
            assert_eq!((done, known.len()), (first, 2));
        }
    }

    #[test]
    fn an_index_that_lacks_a_file_is_dropped_last() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        let late = at.job.clone();
        at.step();
        assert!(late.lacks_files());
        at.cache
            .set_limits(Some(Duration::from_secs(3600)), usize::MAX);
        let ask = |at: &Reading| assert_eq!(at.ask("use.ts", "links")["pending"], false);
        ask(&at);
        for text in ["second", "third"] {
            at.now += Duration::from_millis(1);
            at.change(text);
            work(&at.queue, &mut at.cache, &|| at.now);
            ask(&at);
        }
        let jobs = at.queue.lock().unwrap();
        let kept: Vec<_> = jobs.iter().map(|(job, _)| job.lacks_files()).collect();
        assert_eq!(kept, [false, true]);
    }

    // A person can open one change after another in less time than a build.
    #[test]
    fn a_stopped_build_goes_on_with_the_files_it_has() {
        let mut at = Reading::new(&[LIB, USE], Duration::from_secs(3600));
        let index = &at.job.head.index;
        let stopped = at.job.build(&mut at.cache, index, false, None, &|| false);
        assert_eq!(stopped.unwrap().skipped, 0);
        at.job.keep_parsed();
        assert!(at.job.has_index() && at.job.unbuilt());
        // No file can be parsed again.
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        // The build takes longer than a page has to read an index.
        at.show();
        let (start, calls) = (at.now, std::sync::atomic::AtomicU32::new(0));
        let clock = || start + 2 * PATIENCE * calls.fetch_add(1, Ordering::Relaxed).min(1);
        work(&at.queue, &mut at.cache, &clock);
        assert!(!at.job.unbuilt());
        assert_eq!(at.ask("use.ts", "links")["left_out"], Value::Null);
        assert_eq!(at.queue.lock().unwrap()[0].1, start + 2 * PATIENCE);
        // The index has them now.
        assert!(at.job.parsed.lock().unwrap().is_empty());
    }

    #[test]
    fn a_build_stops_for_a_person_or_when_its_page_goes_on() {
        for goes_on in [false, true] {
            let files: Vec<_> = (0..50).map(|i| format!("f{i}.ts")).collect();
            let files: Vec<_> = files.iter().map(|f| (f.as_str(), LIB.1)).collect();
            let mut at = Reading::new(&files, Duration::from_secs(3600));
            let old = at.job.clone();
            at.change("new");
            let new = at.queue.lock().unwrap().pop_front().unwrap();
            new.0.called.store(!goes_on, Ordering::Relaxed);
            let mut next = new.0.with_payload(new.0.revision.payload.clone());
            next.follows = goes_on;
            let new = (if goes_on { next.into() } else { new.0 }, new.1);
            // Each file asks for the time, before it is parsed.
            let (queue, calls) = (&at.queue, std::sync::atomic::AtomicU32::new(0));
            let clock = || {
                if calls.fetch_add(1, Ordering::Relaxed) == 10 {
                    let mut jobs = queue.lock().unwrap();
                    jobs.push_front(new.clone());
                    jobs.retain(|(job, _)| !goes_on || !Arc::ptr_eq(job, &old));
                }
                at.now
            };
            work(queue, &mut at.cache, &clock);
            assert!(old.unbuilt());
            // What is parsed is not parsed again.
            let parsed = old.parsed.lock().unwrap().len();
            assert!((1..files.len()).contains(&parsed), "{parsed} files");
            // The version that the page went on to gets them, also late.
            let given = new.0.parsed.lock().unwrap().len();
            assert_eq!(given, if goes_on { parsed } else { 0 });
        }
    }

    #[test]
    fn a_build_ends_soon_after_nobody_waits_for_it() {
        for (shown, asks, goes_on) in [
            (false, false, false),
            (true, false, true),
            (false, true, true),
        ] {
            let files: Vec<_> = (0..50).map(|i| format!("f{i}.ts")).collect();
            let files: Vec<_> = files.iter().map(|f| (f.as_str(), LIB.1)).collect();
            let mut at = Reading::new(&files, Duration::from_secs(3600));
            if shown {
                at.show();
            }
            // Each file asks for the time, before it is parsed.
            let (queue, calls) = (&at.queue, std::sync::atomic::AtomicU32::new(0));
            let later = AtomicBool::new(false);
            let clock = || {
                if calls.fetch_add(1, Ordering::Relaxed) == 10 {
                    if asks {
                        queue.lock().unwrap()[0].1 = at.now + PATIENCE;
                    }
                    later.store(true, Ordering::Release);
                }
                at.now + PATIENCE * u32::from(later.load(Ordering::Acquire))
            };
            work(queue, &mut at.cache, &clock);
            assert_eq!(at.job.unbuilt(), !goes_on, "shown {shown}, asks {asks}");
            // The files it has read are no answer for a page that comes now.
            assert_eq!(at.ask("f0.ts", "links")["pending"], !goes_on);
            let kept = at.job.parsed.lock().unwrap().len();
            assert_eq!((1..files.len()).contains(&kept), !goes_on, "{kept} files");
            at.now += PATIENCE;
            work(&at.queue, &mut at.cache, &|| at.now);
            assert_eq!(at.queue.lock().unwrap().is_empty(), !goes_on);
        }
    }

    #[test]
    fn a_large_index_that_nobody_looks_at_makes_room_for_the_next() {
        let far = Duration::from_secs(3600);
        for (related, shown, ago, small, stays) in [
            (false, false, PATIENCE, false, false),
            (false, true, PATIENCE, false, true),
            (false, false, Duration::ZERO, false, true),
            (false, false, PATIENCE, true, true),
            // Another review of the same repository shares the parsed files.
            (true, false, PATIENCE, false, true),
        ] {
            let mut at = Reading::open(&[LIB, USE], far, true);
            at.step();
            let first = at.job.clone();
            // It goes only above the limit.
            let (shared, next) = (&at.cache.shared, first.without_index());
            let total = shared.load(Ordering::Relaxed) + first.own();
            for (limit, stays) in [(total, true), (total - 1, false)] {
                let mut jobs = at.queue.lock().unwrap().clone();
                drop_unused(&mut jobs, &next, at.now + PATIENCE, shared, limit);
                assert_eq!(!jobs.is_empty(), stays);
            }
            let all = first.build(&mut at.cache, &RwLock::default(), false, None, &|| false);
            let size = all.unwrap().estimated_bytes;
            if shown {
                at.show();
            }
            // The limit is twice this. Both sides have the same files, so
            // two unrelated comparisons take a bit more than twice the size.
            at.cache
                .set_limits(Some(far), if small { 2 * size } else { size });
            at.now += ago;
            if !related {
                for (path, text) in [LIB, USE, NEW] {
                    let text = std::str::from_utf8(text).unwrap();
                    let text = text.replace("price", "other").replace("more", "less");
                    fs::write(at.dirs[0].path().join(path), text).unwrap();
                }
                let base = first.reader.capture("WORKTREE").unwrap();
                at.job = at
                    .job
                    .with_payload(json!({"head":&base,"base":&base}))
                    .into();
            }
            at.change("next");
            work(&at.queue, &mut at.cache, &|| at.now);
            assert!(!at.job.head.index.read().unwrap().stopped);
            work(&at.queue, &mut at.cache, &|| at.now);
            assert!(!at.job.unbuilt());
            let jobs = at.queue.lock().unwrap();
            let there = jobs.iter().any(|(job, _)| Arc::ptr_eq(job, &first));
            assert_eq!(
                there, stays,
                "related {related}, shown {shown}, {ago:?} ago, small {small}"
            );
            // Each file counts for as long as an index holds it.
            let held = at.cache.shared.load(Ordering::Relaxed);
            drop((jobs, first));
            let after = at.cache.shared.load(Ordering::Relaxed);
            assert_eq!(after < held, !stays);
        }
    }

    #[test]
    fn a_stopped_build_gives_its_room_to_the_ones_after_it() {
        let mut at = Reading::new(&[LIB, USE], Duration::from_secs(3600));
        let stopped = at.job.clone();
        let index = &stopped.head.index;
        let stats = stopped.build(&mut at.cache, index, false, None, &|| false);
        stopped.keep_parsed();
        assert!(stats.is_ok() && stopped.has_index());
        for text in ["second", "third"] {
            at.change(text);
            work(&at.queue, &mut at.cache, &|| at.now);
        }
        let jobs = at.queue.lock().unwrap();
        let built: Vec<_> = jobs.iter().map(|(job, _)| job.has_index()).collect();
        // It still has its turn.
        assert_eq!(built, [true, true, false]);
    }

    #[test]
    fn an_index_stays_until_its_page_has_read_it() {
        let mut at = Reading::new(&[LIB, USE], Duration::from_secs(3600));
        let pages: Vec<_> = (0..6)
            .map(|i| {
                at.change(&i.to_string());
                at.job.clone()
            })
            .collect();
        at.queue.lock().unwrap().clear();
        let wait = |at: &Reading, i: usize| {
            let entry = (pages[i].clone(), at.now);
            at.queue.lock().unwrap().push_back(entry);
        };
        let built = |at: &mut Reading| {
            let wait = work(&at.queue, &mut at.cache, &|| at.now);
            let jobs = at.queue.lock().unwrap();
            let has = |page| {
                jobs.iter()
                    .any(|(job, _)| Arc::ptr_eq(job, page) && job.has_index())
            };
            let built: Vec<_> = (0..6).filter(|i| has(&pages[*i])).collect();
            (wait, built)
        };
        for i in 0..3 {
            wait(&at, i);
        }
        assert_eq!(built(&mut at), (Duration::ZERO, vec![0]));
        assert_eq!(built(&mut at), (Duration::ZERO, vec![0, 1]));
        assert_eq!(built(&mut at), (PATIENCE, vec![0, 1]));
        at.job = pages[1].clone();
        assert_eq!(at.ask("use.ts", "links")["pending"], false);
        assert_eq!(built(&mut at), (Duration::ZERO, vec![0, 2]));
        // A page that is gone holds up another one only for a while.
        wait(&at, 3);
        assert_eq!(built(&mut at), (PATIENCE, vec![0, 2]));
        at.now += PATIENCE;
        at.queue.lock().unwrap().back_mut().unwrap().1 = at.now;
        assert_eq!(built(&mut at), (Duration::ZERO, vec![2, 3]));
        // A build that nobody waits for any more does not start, and does not
        // stop another one, even if a person asked for it.
        wait(&at, 4);
        pages[4].called.store(true, Ordering::Relaxed);
        at.now += PATIENCE;
        assert_eq!(built(&mut at), (IDLE, vec![2, 3]));
        assert_eq!(at.queue.lock().unwrap().len(), 2);
        wait(&at, 5);
        assert_eq!(built(&mut at), (Duration::ZERO, vec![3, 5]));
        assert!(!pages[5].unbuilt());
    }

    #[test]
    fn a_file_whose_second_index_never_fits_costs_less_and_less() {
        let mut at = Reading::new(&[LIB], Duration::ZERO);
        at.step();
        at.cache.set_limits(None, 1);
        let blob = at.job.head.again.lock().unwrap()[0].1.clone();
        let mut dues = HashSet::new();
        let end = at.now + Duration::from_secs(600);
        while at.now < end {
            at.step();
            dues.insert(at.cache.due(&blob));
        }
        assert!(dues.len() < 10, "{} tries", dues.len());
        at.cache.set_limits(None, usize::MAX);
        at.pass(240);
        assert_eq!(at.ask(LIB.0, "links")["left_out"], Value::Null);
        assert_eq!(at.cache.due(&blob), None);
    }

    #[test]
    fn a_file_that_is_slow_only_in_the_base_comes_back() {
        let mut at = Reading::open(&[LIB, USE], Duration::from_secs(3600), true);
        fs::remove_file(at.dirs[0].path().join(USE.0)).unwrap();
        at.reopen();
        at.queue.lock().unwrap().truncate(1);
        at.job.need_base.store(false, Ordering::Release);
        at.step();
        at.job.need_base.store(true, Ordering::Release);
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        at.step();
        let left_out = |at: &Reading| at.ask_side("base", USE.0, "links")["left_out"].clone();
        assert_eq!(left_out(&at), "parse time limit");
        assert!(at.job.head.again.lock().unwrap().is_empty());
        at.cache.set_limits(None, usize::MAX);
        at.pass(10);
        assert_eq!(left_out(&at), Value::Null);
    }

    #[test]
    fn a_file_is_not_given_up_when_its_second_index_fails() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        at.step();
        let left_out = |at: &Reading| at.ask("use.ts", "links")["left_out"].clone();
        // The snapshot cannot be read for a while.
        let objects = at.dirs[1].path().to_owned();
        let away = objects.with_extension("away");
        fs::rename(&objects, &away).unwrap();
        at.cache.set_limits(None, usize::MAX);
        at.step();
        assert_eq!(left_out(&at), "parse time limit");
        fs::rename(&away, &objects).unwrap();
        // Then the index would pass the size limit, which the first one did not.
        at.cache.set_limits(None, 1);
        at.step();
        assert_eq!(left_out(&at), "parse time limit");
        assert!(!at.job.head.index.read().unwrap().stopped);
        // Last, another file fits before this one does.
        at.cache.set_limits(None, usize::MAX);
        let files = at.job.head.again.lock().unwrap().clone();
        let (_, blob) = files.iter().find(|(path, _)| path == USE.0).unwrap();
        at.cache.put_off(blob, at.now);
        while at.events() == 0 {
            at.step();
        }
        assert_eq!(left_out(&at), "parse time limit");
        at.pass(120);
        assert_eq!(left_out(&at), Value::Null);
        assert_eq!(at.events(), 2);
    }

    #[test]
    fn an_index_built_again_with_the_same_result_keeps_its_id() {
        let mut at = Reading::new(&[LIB, USE], Duration::ZERO);
        at.step();
        let late = at.ask("use.ts", "links")["attachment"].clone();
        let expire = |at: &mut Reading| {
            at.now += Duration::from_secs(61);
            at.step_until_empty();
            at.reopen();
        };
        // The same files are late again. The page does not compare the id of an
        // index that is still being built.
        expire(&mut at);
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        let pending = at.ask("use.ts", "links");
        assert_eq!(
            (&pending["pending"], &pending["attachment"]),
            (&json!(true), &json!(PENDING))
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
        at.step();
        assert_eq!(at.ask("use.ts", "links")["attachment"], all);
        assert_eq!(at.viewer.indexes.borrow().0, 1);

        // A page that holds the complete index hears that this one is not. The
        // worker does not know any more that the files fitted.
        expire(&mut at);
        at.cache = Blobs::default();
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        at.step();
        assert_eq!(at.ask("use.ts", "links")["attachment"], late);
        assert_eq!(at.viewer.indexes.borrow().0, 2);

        // So is one without other files.
        let mut other = Reading::new(&[LIB], Duration::ZERO);
        other.step();
        assert_ne!(other.ask("lib.ts", "links")["attachment"], late);
    }

    #[test]
    fn the_files_read_last_are_forgotten_with_the_last_index() {
        let mut at = Reading::new(&[LIB], Duration::from_secs(3600));
        work(&at.queue, &mut at.cache, &|| at.now);
        let (reader, revision) = (&at.job.reader, &at.job.revision);
        let read = |_: &[rvw_git::Row]| Ok(());
        let cache = &at.viewer.cache;
        cache.with_rows(reader, revision, "lib.ts", read).unwrap();
        cache.coloured(("id".into(), "Ruby"), Default::default());
        at.now += Duration::from_secs(59);
        work(&at.queue, &mut at.cache, &|| at.now);
        assert!(!at.viewer.cache.is_empty());
        at.now += Duration::from_secs(2);
        at.step_until_empty();
        assert!(at.viewer.cache.is_empty());
    }

    #[test]
    fn a_file_comes_back_to_an_index_at_its_size_limit() {
        let lib = ("src/lib.rs", &b"mod part;\nfn f() {}\n"[..]);
        let part = ("src/part.rs", &b"pub fn g() {}\n"[..]);
        let files = [lib, part];
        let mut at = Reading::new(&files, Duration::from_secs(3600));
        std::os::unix::fs::symlink("lib.rs", at.dirs[0].path().join("src/link.rs")).unwrap();
        at.reopen();
        let all = at
            .job
            .build(&mut at.cache, &RwLock::default(), false, None, &|| false);
        let all = all.unwrap().estimated_bytes;
        at.now += Duration::from_secs(61);
        at.step_until_empty();
        at.reopen();
        at.cache = Blobs::default();
        at.cache.set_limits(Some(Duration::ZERO), usize::MAX);
        // The first index stops at the limit as well.
        at.step();
        at.job.head.index.write().unwrap().stopped = true;
        let events = at.events();
        at.cache.set_limits(None, all - 1);
        at.step();
        assert_eq!(at.events(), events + 1);
        let page = at.ask("src/part.rs", "links");
        assert_eq!(page["left_out"], "index size limit");
        assert_eq!(page["incomplete"], true);
        assert!(at.job.head.index.read().unwrap().stopped);
        // The index never reads these.
        for path in ["src/link.rs", "src/gone.rs"] {
            assert_eq!(at.ask(path, "links")["left_out"], Value::Null, "{path}");
        }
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
