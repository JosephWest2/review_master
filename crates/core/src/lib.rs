//! Review state and behaviour shared by all kinds of review.
//!
//! Open one [Store] per daemon and clone it into request handlers. A single
//! worker owns SQLite and runs deadlines even if there are no requests.
//! All public operations complete after commit. A wait never occupies the worker.
mod effects;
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
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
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
    #[error(transparent)]
    Conflict(#[from] Conflict),
    #[error("{0}")]
    Precondition(&'static str),
    #[error("A store operation panicked")]
    Panic,
    #[error(
        "Database schema version {found} is unsupported. This build supports version {supported}"
    )]
    Schema { found: i64, supported: i64 },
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

#[derive(Debug, thiserror::Error)]
pub enum Conflict {
    #[error("The review changed during the operation")]
    Stale(Box<Summary>),
    #[error("Review has ended")]
    Ended,
    #[error("That revision already has an answer")]
    Answered,
    #[error("Thread is not open")]
    ThreadNotOpen,
    #[error("Thread already in that state")]
    Unchanged,
    #[error("Only history entries can be removed")]
    Pending,
    #[error("Delivery of the due response is pending")]
    DeliveryPending,
}

#[derive(Clone)]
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

type Job = Box<dyn FnOnce(&mut Db) + Send>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| Error::Panic)?
}

const SCHEMA: i64 = 1;

fn connect(path: &Path) -> Result<Connection> {
    let mut sql = Connection::open(path)?;
    sql.busy_timeout(Duration::from_secs(5))?;
    sql.pragma_update(None, "foreign_keys", true)?;
    let tx = sql.transaction()?;
    let found: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if found == 0
        && !tx
            .prepare("SELECT 1 FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'")?
            .exists([])?
    {
        tx.execute_batch(include_str!("schema.sql"))?;
    } else if found != SCHEMA {
        return Err(Error::Schema {
            found,
            supported: SCHEMA,
        });
    }
    tx.commit()?;
    sql.execute_batch(
        "CREATE TEMP TABLE waiting(session TEXT PRIMARY KEY, count INTEGER NOT NULL)",
    )?;
    Ok(sql)
}

#[derive(Clone)]
pub struct Store {
    jobs: mpsc::Sender<Job>,
    changed: watch::Receiver<()>,
    effects: Arc<effects::Locks>,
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
                    let sql = connect(&path)?;
                    Ok(Db {
                        sql,
                        kinds,
                        now: (settings.clock)(),
                        settings,
                        notify,
                        changed: Cell::new(false),
                    })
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
        let store = Self {
            jobs,
            changed,
            effects: Arc::default(),
        };
        if let Err(error) = store.retry_effects().await {
            eprintln!("Review resource retry failed: {error}");
        }
        Ok(store)
    }

    async fn dispatch<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (send, recv) = oneshot::channel();
        self.jobs
            .send(Box::new(move |db| {
                // Unwind through the transaction guard before answering the caller.
                let result = catch_unwind(AssertUnwindSafe(|| f(db))).unwrap_or(Err(Error::Panic));
                let _ = send.send(result);
            }))
            .map_err(|_| Error::Stopped)?;
        recv.await.map_err(|_| Error::Stopped)?
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.dispatch(move |db| db.transaction(f)).await
    }

    /// Keep the store clock. Existing holds keep their original deadlines.
    pub async fn update_settings(&self, settings: Settings) -> Result<()> {
        self.dispatch(move |db| {
            let delta = i64::from(settings.claim_ms) - i64::from(db.settings.claim_ms);
            db.sql.execute(
                "UPDATE threads SET expires=expires+? WHERE expires IS NOT NULL",
                [delta],
            )?;
            db.settings = Settings {
                clock: db.settings.clock.clone(),
                ..settings
            };
            Ok(())
        })
        .await
    }

    /// Call for session activity outside the keyed operations (including reads).
    pub async fn heartbeat(&self, session: String) -> Result<()> {
        self.run(move |db| db.touch(&session)).await
    }
}

/// Both preflight and commit check the key. A concurrent retry may have
/// completed while this request was preparing its subject.
struct Call {
    session: String,
    tool: &'static str,
    key: Option<String>,
    input: Value,
}

impl Call {
    fn new(
        session: String,
        tool: &'static str,
        key: Option<String>,
        input: &impl Serialize,
    ) -> Result<Self> {
        if key.as_ref().is_some_and(|k| k.trim().is_empty()) {
            return Err(Error::Invalid(
                "Omit the key or give it a nonempty name".into(),
            ));
        }
        let input = if key.is_some() {
            serde_json::to_value(input)?
        } else {
            Value::Null
        };
        Ok(Self {
            session,
            tool,
            key,
            input,
        })
    }

    fn actor(&self) -> String {
        format!("agent:{}", self.session)
    }

    fn replay<T: DeserializeOwned>(&self, db: &Db) -> Result<Option<T>> {
        db.touch(&self.session)?;
        let Some(key) = &self.key else {
            return Ok(None);
        };
        let prior = db
            .sql
            .query_row(
                "SELECT input,result FROM calls WHERE session=? AND tool=? AND key=?",
                params![self.session, self.tool, key],
                |r| Ok((r.get::<_, Value>(0)?, r.get::<_, Value>(1)?)),
            )
            .optional()?;
        let Some((original, result)) = prior else {
            return Ok(None);
        };
        if original.is_null() {
            return Err(Error::Removed);
        }
        if original != self.input {
            return Err(Error::KeyConflict);
        }
        Ok(Some(from_value(result)?))
    }

    fn save<T: Serialize>(&self, db: &Db, owner: Option<Id>, result: T) -> Result<T> {
        if let Some(key) = &self.key {
            db.sql.execute(
                "INSERT INTO calls VALUES(?,?,?,?,?,?)",
                params![
                    self.session,
                    self.tool,
                    key,
                    owner,
                    self.input,
                    serde_json::to_string(&result)?
                ],
            )?;
        }
        Ok(result)
    }
}

impl Db {
    fn kind(&self, name: &str) -> Result<Arc<dyn Kind>> {
        self.kinds
            .iter()
            .find(|k| k.name() == name)
            .cloned()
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
        let mut retry: Option<Instant> = None;
        loop {
            let deadline = self.next_deadline();
            // Back off a failed timer without sleeping through incoming work.
            let delay = if let Some(at) = retry {
                at.saturating_duration_since(Instant::now())
            } else {
                let ms = match &deadline {
                    Ok(Some(at)) => at.saturating_sub((self.settings.clock)()).clamp(0, 60_000),
                    Ok(None) => 60_000,
                    Err(_) => 0,
                };
                Duration::from_millis(ms as u64)
            };
            let job = jobs.recv_timeout(delay);
            if matches!(job, Err(mpsc::RecvTimeoutError::Disconnected)) {
                break;
            }
            self.now = (self.settings.clock)();
            if retry.is_none_or(|at| at <= Instant::now()) {
                retry = None;
                let result = match deadline {
                    Ok(Some(at)) if at <= self.now => self.expire(),
                    Ok(_) => Ok(()),
                    Err(error) => Err(error),
                };
                if let Err(error) = result {
                    eprintln!("Review deadline failed, retrying: {error}");
                    retry = Some(Instant::now() + Duration::from_millis(100));
                }
            }
            if let Ok(run) = job {
                run(self);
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
        let mut due = self
            .sql
            .prepare_cached("SELECT review FROM responses WHERE due<=? ORDER BY due,review")?;
        let ids = due
            .query_map([self.now], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<Id>>>()?;
        let mut result = self.transaction(|db| db.expire_claims());
        for id in ids {
            // One broken response must not roll back another review's delivery.
            result = result.and(self.transaction(|db| db.deliver(id)));
        }
        result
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn worker_unwinds_the_transaction_before_serving_the_next_call() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        let result: Result<()> = store
            .run(|db| {
                db.sql
                    .execute("INSERT INTO removed(id,session) VALUES(42,'s')", [])?;
                panic!("fault inside transaction")
            })
            .await;
        assert!(matches!(result, Err(Error::Panic)));
        store
            .run(|db| {
                assert!(!db.sql.prepare("SELECT 1 FROM removed")?.exists([])?);
                Ok(())
            })
            .await
            .unwrap();
    }
}
