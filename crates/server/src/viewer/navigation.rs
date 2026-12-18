//! One producer shared by owner sessions. Retain two recent comparisons and
//! forget their indexes after inactivity. Never hold the queue across Git or parsing.
use super::*;
use crate::navigation::Blobs;
use rvw_intelligence::navigation::{Answer, Index};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Mutex, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Side {
    index: RwLock<Index>,
    done: AtomicBool,
}

pub(super) struct Subject {
    scope: String,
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
    pub(super) fn schedule(
        &self,
        scope: String,
        reader: &Reader,
        rev: &Revision,
        base: bool,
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
                scope,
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

fn run(queue: Weak<Mutex<Queue>>, wake: mpsc::Receiver<()>) {
    let mut cache = Blobs::default();
    loop {
        let Some(jobs) = queue.upgrade() else { return };
        let mut jobs = jobs.lock().unwrap();
        let mut expired = vec![];
        while jobs
            .back()
            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(60))
        {
            expired.push(jobs.pop_back().unwrap());
        }
        let next = jobs.iter().find_map(|(job, _)| {
            let base = job.head.done.load(Ordering::Acquire);
            (!base
                || job.need_base.load(Ordering::Acquire) && !job.base.done.load(Ordering::Acquire))
            .then(|| (job.clone(), base))
        });
        if jobs.is_empty() {
            cache = Blobs::default()
        }
        drop(jobs);
        if !expired.is_empty() {
            drop(expired);
            super::trim();
        }
        if let Some((job, base)) = next {
            let side = if base { &job.base } else { &job.head };
            if job.build(&mut cache, side, base).is_err() {
                side.index.write().unwrap().incomplete = true
            }
            side.done.store(true, Ordering::Release);
            continue;
        }
        if matches!(
            wake.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ) {
            return;
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Definition,
    References,
    Links,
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
    fn build(&self, cache: &mut Blobs, side: &Side, base: bool) -> anyhow::Result<()> {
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
        cache
            .build(&self.reader, snapshot, &changed, &side.index, || {
                self.cancelled.load(Ordering::Relaxed)
            })
            .map(|_| ())
    }

    pub(super) fn request(&self, req: Request) -> Result<Vec<u8>> {
        let side = if req.side == Which::Base {
            if self.revision.payload["base"].is_null() {
                return Err(invalid("No base snapshot"));
            }
            &self.base
        } else {
            &self.head
        };
        if matches!(req.action, Action::Links) {
            return links(side, &req.path, req.offset);
        }
        let (Some(line @ 1..), Some(column @ 1..)) = (req.line, req.column) else {
            return Err(invalid("Expected a positive line and column"));
        };
        let pending = !side.done.load(Ordering::Acquire);
        let index = side.index.read().unwrap();
        let answer = match req.action {
            Action::References => index.references(&req.path, line, column, req.offset),
            _ => index.lookup(&req.path, line, column),
        };
        // A point lookup can reach the reader before the streamed links.
        // Return the same parser range for positioning the results then.
        let columns = index.name_span(&req.path, line, column).map(|s| s.columns);
        json(serde_json::json!({
            "pending": pending,
            "incomplete": pending || index.incomplete,
            "columns": columns,
            "answer": answer,
        }))
    }

    pub(super) fn file_links(
        &self,
        head: &str,
        base: &str,
        side: Option<Which>,
    ) -> Result<Vec<u8>> {
        let mut bytes = b"{\"head\":".to_vec();
        if side == Some(Which::Base) {
            bytes.extend(b"null")
        } else {
            bytes.extend(links(&self.head, head, 0)?);
        }
        bytes.extend(b",\"base\":");
        if side == Some(Which::Head) || self.revision.payload["base"].is_null() {
            bytes.extend(b"null")
        } else {
            bytes.extend(links(&self.base, base, 0)?)
        }
        bytes.extend(b"}\n");
        Ok(bytes)
    }
}

fn links(side: &Side, path: &str, offset: usize) -> Result<Vec<u8>> {
    let pending = !side.done.load(Ordering::Acquire);
    let index = side.index.read().unwrap();
    let mut bytes = b"{\"links\":[".to_vec();
    let mut next = None;
    let start = Instant::now();
    // Each side and continuation can be decoded on its own. Count the
    // encoded dictionary against the same byte budget as the links.
    let mut ids = HashMap::new();
    let mut docs = Vec::new();
    for (i, mut link) in index.links_from(path, offset).enumerate() {
        if bytes.len() + docs.len() >= 4 << 20
            || i.is_multiple_of(128) && start.elapsed() > Duration::from_millis(40)
        {
            next = Some(offset + i);
            break;
        }
        if let Answer::Jump { target, .. } = &link.answer
            && let Some(text) = target.documentation_lines.or(target.documentation)
        {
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
    bytes.extend(
        format!(
            "],\"pending\":{pending},\"incomplete\":{},\"next\":{}}}",
            pending || index.incomplete,
            serde_json::json!(next)
        )
        .as_bytes(),
    );
    Ok(bytes)
}
