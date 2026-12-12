//! Review state and behaviour shared by all kinds of review.
//!
//! Open one [Store] per daemon and clone it into request handlers. A single
//! worker owns SQLite and runs deadlines even if there are no requests.
//! All public operations complete after commit. A wait never occupies the worker.
mod kind;
mod model;
mod reviews;
mod threads;
mod wait;

pub use kind::*;
pub use model::*;
pub use wait::*;

use std::{
    cell::Cell,
    path::Path,
    sync::{Arc, mpsc},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, from_value, json};
use tokio::sync::{oneshot, watch};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("That key already identifies a different call in this session")]
    KeyConflict,
    #[error("The review for this call was removed")]
    Removed,
    #[error("Thread claimed by {0}")]
    Claimed(String),
    #[error("The review changed since this revision")]
    Stale(Box<Summary>),
    #[error("Review has ended")]
    Ended,
    #[error("No such {0}")]
    Missing(&'static str),
    #[error("Store worker stopped")]
    Stopped,
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub struct Settings {
    pub undo_ms: u32,
    pub claim_ms: u32,
    pub hold_comments: bool,
    pub auto_resolve: bool,
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            undo_ms: 15_000,
            claim_ms: 1_800_000,
            hold_comments: false,
            auto_resolve: false,
            clock: Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as Time
            }),
        }
    }
}

type Job = Box<dyn FnOnce(Result<&Db>) + Send>;

#[derive(Clone)]
pub struct Store {
    jobs: mpsc::Sender<Job>,
    changed: watch::Receiver<()>,
}

struct Db {
    sql: Connection,
    kinds: Vec<Arc<dyn Kind>>,
    settings: Settings,
    now: Time,
    notify: watch::Sender<()>,
    changed: Cell<bool>,
}

impl Store {
    pub async fn open(
        path: impl AsRef<Path>,
        kinds: Vec<Arc<dyn Kind>>,
        settings: Settings,
    ) -> Result<Self> {
        let path = path.as_ref().to_owned();
        let (jobs, rx) = mpsc::channel::<Job>();
        let (notify, changed) = watch::channel(());
        let (ready, start) = oneshot::channel();
        std::thread::Builder::new()
            .name("review-store".into())
            .spawn(move || {
                let init = || -> Result<Db> {
                    let sql = Connection::open(path)?;
                    sql.execute_batch(include_str!("schema.sql"))?;
                    let db = Db {
                        sql,
                        kinds,
                        now: (settings.clock)(),
                        settings,
                        notify,
                        changed: Cell::new(false),
                    };
                    db.expire()?;
                    Ok(db)
                };
                let mut db = match init() {
                    Ok(db) => db,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                db.serve(rx);
            })?;
        start.await.map_err(|_| Error::Stopped)??;
        Ok(Self { jobs, changed })
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (send, recv) = oneshot::channel();
        self.jobs
            .send(Box::new(move |db| {
                // A failed command (including a late undo) cannot roll back delivery.
                let result = db.and_then(|db| db.transaction(f));
                let _ = send.send(result);
            }))
            .map_err(|_| Error::Stopped)?;
        recv.await.map_err(|_| Error::Stopped)?
    }

    /// Call for session activity outside the keyed operations (including reads).
    pub async fn heartbeat(&self, session: String) -> Result<()> {
        self.run(move |db| db.touch(&session)).await
    }

    // A replay belongs to the review even when its input (submit) or
    // result (withdraw) does not name one.
    async fn keyed<I, T>(
        &self,
        session: String,
        tool: &'static str,
        key: String,
        input: I,
        owner: impl FnOnce(&T) -> Option<Id> + Send + 'static,
        apply: impl FnOnce(&Db, &str, I) -> Result<T> + Send + 'static,
    ) -> Result<T>
    where
        I: Serialize + Send + 'static,
        T: Serialize + DeserializeOwned + Send + 'static,
    {
        self.run(move |db| {
            if key.trim().is_empty() {
                return Err(Error::Invalid("A key is required".into()));
            }
            db.touch(&session)?;
            let request = serde_json::to_value(&input)?;
            let prior = db
                .sql
                .query_row(
                    "SELECT input,result FROM calls WHERE session=? AND tool=? AND key=?",
                    params![session, tool, key],
                    |r| Ok((r.get::<_, Value>(0)?, r.get::<_, Value>(1)?)),
                )
                .optional()?;
            if let Some((original, result)) = prior {
                if original.is_null() {
                    return Err(Error::Removed);
                }
                if original != request {
                    return Err(Error::KeyConflict);
                }
                return Ok(from_value(result)?);
            }
            let result = apply(db, &session, input)?;
            db.sql.execute(
                "INSERT INTO calls VALUES(?,?,?,?,?,?)",
                params![
                    session,
                    tool,
                    key,
                    owner(&result),
                    request,
                    serde_json::to_string(&result)?
                ],
            )?;
            Ok(result)
        })
        .await
    }
}

impl Db {
    fn kind(&self, name: &str) -> Result<&dyn Kind> {
        self.kinds
            .iter()
            .find(|k| k.name() == name)
            .map(AsRef::as_ref)
            .ok_or(Error::Missing("kind"))
    }

    fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let tx = self.sql.unchecked_transaction()?;
        self.changed.set(false);
        let result = f(self)?;
        tx.commit()?;
        if self.changed.get() {
            self.notify.send_replace(());
        }
        Ok(result)
    }

    fn serve(&mut self, jobs: mpsc::Receiver<Job>) {
        loop {
            let deadline = self.next_deadline();
            // Recheck the wall clock after suspend or a time adjustment.
            let ms = match &deadline {
                Ok(Some(at)) => at.saturating_sub((self.settings.clock)()).clamp(0, 60_000),
                Ok(None) => 60_000,
                Err(_) => 1_000,
            };
            let job = jobs.recv_timeout(Duration::from_millis(ms as u64));
            if matches!(job, Err(mpsc::RecvTimeoutError::Disconnected)) {
                break;
            }
            self.now = (self.settings.clock)();
            let ready = match deadline {
                Ok(Some(at)) if at <= self.now => self.expire(),
                Ok(_) => Ok(()),
                Err(error) => Err(error),
            };
            if let Ok(run) = job {
                run(ready.map(|_| &*self));
            } else if ready.is_err() {
                // Retry a failed timer without spinning on an overdue deadline.
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn next_deadline(&self) -> Result<Option<Time>> {
        Ok(self.sql.query_row(
            "SELECT min(t) FROM (SELECT min(due) t FROM responses WHERE due IS NOT NULL
             UNION ALL SELECT min(expires) FROM threads WHERE expires IS NOT NULL)",
            [],
            |r| r.get(0),
        )?)
    }

    fn expire(&self) -> Result<()> {
        self.transaction(|db| {
            let mut due = db
                .sql
                .prepare_cached("SELECT review FROM responses WHERE due<=? ORDER BY due,review")?;
            let ids = due
                .query_map([db.now], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<Id>>>()?;
            for id in ids {
                db.deliver(id)?;
            }
            db.expire_claims()
        })
    }

    fn touch(&self, session: &str) -> Result<()> {
        if session.trim().is_empty() {
            return Err(Error::Invalid("A session is required".into()));
        }
        self.sql.execute(
            "UPDATE threads SET expires=? WHERE claimed_by=?",
            params![self.now + i64::from(self.settings.claim_ms), session],
        )?;
        Ok(())
    }

    fn event(&self, id: Id, by: &str, name: &str, data: Value) -> Result<()> {
        self.sql.execute(
            "INSERT INTO events(scope,review,kind,actor,at,name,data)
            SELECT scope,id,kind,?,?,?,? FROM reviews WHERE id=?",
            params![by, self.now, name, data, id],
        )?;
        self.changed.set(true);
        Ok(())
    }
}
