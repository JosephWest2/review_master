//! SQLite holds the durable intent. The store worker owns retry times and
//! serializes callbacks for one review, including a pin followed by removal.
use super::*;
use std::sync::Weak;

// Bound thread creation when recovering a large backlog at startup.
const MAX_CALLBACKS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Effect {
    id: Id,
    revision: Option<u32>, // None releases the whole review.
}

type Warning = Option<Value>;
type Reply = watch::Receiver<Warning>;

struct Pending {
    retry: Backoff,
    deadline: Option<Instant>,
    first: Option<watch::Sender<Warning>>,
}

impl Pending {
    fn new(timeout_ms: u32) -> Self {
        Self {
            retry: Backoff::default(),
            deadline: Some(Instant::now() + Duration::from_millis(timeout_ms.into())),
            first: Some(watch::channel(None).0),
        }
    }

    fn answer(&mut self, warning: Warning) {
        if let Some(tx) = self.first.take() {
            tx.send_replace(warning);
        }
    }
}

pub(super) struct Queue {
    jobs: Weak<mpsc::Sender<Job>>,
    pending: BTreeMap<Effect, Pending>,
    running: BTreeMap<Id, Effect>,
    idle: Vec<oneshot::Sender<()>>,
}

impl Queue {
    pub(super) fn load(
        sql: &Connection,
        jobs: Weak<mpsc::Sender<Job>>,
        timeout_ms: u32,
    ) -> Result<Self> {
        let pending = sql
            .prepare(
                "SELECT review,number FROM revisions WHERE pin_pending
             UNION ALL SELECT id,NULL FROM removed WHERE cleanup_kind IS NOT NULL",
            )?
            .query_map([], |r| {
                Ok((
                    Effect {
                        id: r.get(0)?,
                        revision: r.get(1)?,
                    },
                    Pending::new(timeout_ms),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            jobs,
            pending,
            running: BTreeMap::new(),
            idle: vec![],
        })
    }

    fn available(&self, id: Id) -> bool {
        self.running.len() < MAX_CALLBACKS && !self.running.contains_key(&id)
    }

    fn subscribe(&self, key: Effect) -> Option<Reply> {
        self.pending
            .get(&key)?
            .first
            .as_ref()
            .map(watch::Sender::subscribe)
    }

    pub(super) fn replay(&self, receipt: Receipt) -> PinResult {
        let key = Effect {
            id: receipt.review,
            revision: Some(receipt.revision.number),
        };
        let reply = self.subscribe(key);
        PinResult(receipt, reply)
    }
}

pub(super) struct PinResult(Receipt, Option<Reply>);

impl PinResult {
    pub(super) async fn finish(self) -> Result<Receipt> {
        let Self(mut receipt, reply) = self;
        if let Some(mut rx) = reply
            && !receipt.revision.warnings.iter().any(pin_warning)
        {
            let _ = rx.changed().await;
            if let Some(warning) = rx.borrow().clone() {
                receipt.revision.warnings.push(warning);
            }
        }
        Ok(receipt)
    }
}

fn pin_warning(value: &Value) -> bool {
    value["code"] == "pin_failed"
}

impl Store {
    /// Wait for attempts due now, without advancing through future backoff.
    pub async fn wait_effects_idle(&self) -> Result<()> {
        let (send, recv) = oneshot::channel();
        self.dispatch(move |db| {
            db.effects.idle.push(send);
            Ok(())
        })
        .await?;
        recv.await.map_err(|_| Error::Stopped)
    }
}

impl Db {
    /// Register the first attempt in the same worker job as the commit, even
    /// if the client disconnects. A replay joins it without starting another.
    pub(super) fn pin_subject(&mut self, receipt: Receipt) -> PinResult {
        let key = Effect {
            id: receipt.review,
            revision: Some(receipt.revision.number),
        };
        self.enqueue(key);
        self.effects.replay(receipt)
    }
}

enum Completion {
    Done,
    Abandoned(String),
}

impl Db {
    fn effect_deadline(&self) -> Instant {
        Instant::now() + Duration::from_millis(self.settings.effect_timeout_ms.into())
    }

    fn enqueue(&mut self, key: Effect) {
        self.effects
            .pending
            .insert(key, Pending::new(self.settings.effect_timeout_ms));
    }

    pub(super) fn enqueue_cleanup(&mut self, id: Id) -> Reply {
        let key = Effect { id, revision: None };
        // Removal cascades to the revision rows. A pin already in progress
        // must finish before cleanup, but no further pin may start.
        self.effects.pending.retain(|effect, pending| {
            if effect.id != id {
                return true;
            }
            pending.answer(None);
            false
        });
        self.enqueue(key);
        self.effects.subscribe(key).unwrap()
    }

    /// A synchronous callback cannot be killed safely. On timeout answer
    /// the caller but keep its review occupied until the thread exits.
    pub(super) fn run_effects(&mut self) -> Duration {
        let now = Instant::now();
        let keys: Vec<_> = self.effects.pending.keys().copied().collect();
        for key in keys {
            let pending = &self.effects.pending[&key];
            if pending.deadline.is_some_and(|at| at <= now) {
                self.effect_failed(key, "Resource operation timed out".into());
            } else if pending.retry.next <= self.now
                && self.effects.available(key.id)
                && let Err(error) = guarded(|| self.start_effect(key))
            {
                if matches!(error, Error::Missing(Missing::Kind)) {
                    self.complete_effect(
                        key,
                        Ok(Completion::Abandoned("Kind is no longer registered".into())),
                    );
                } else {
                    self.complete_effect(key, Err(error));
                }
            }
        }
        if self.effects.running.is_empty() {
            for waiter in self.effects.idle.drain(..) {
                let _ = waiter.send(());
            }
        }
        let mut delay = Duration::from_secs(60);
        for (key, pending) in &self.effects.pending {
            if let Some(deadline) = pending.deadline {
                delay = delay.min(deadline.saturating_duration_since(Instant::now()));
            }
            if self.effects.available(key.id) {
                let ms = pending.retry.next.saturating_sub(self.now).max(0);
                delay = delay.min(Duration::from_millis(ms as u64));
            }
        }
        delay
    }

    fn start_effect(&mut self, key: Effect) -> Result<()> {
        let (scope, name, revision) = match key.revision {
            Some(n) => {
                let (scope, name) = self.sql.query_row(
                    "SELECT scope,kind FROM reviews WHERE id=?",
                    [key.id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )?;
                (scope, name, Some(self.revision(key.id, n)?))
            }
            None => self.sql.query_row(
                "SELECT cleanup_scope,cleanup_kind FROM removed WHERE id=?",
                [key.id],
                |r| Ok((r.get(0)?, r.get(1)?, None)),
            )?,
        };
        let kind = self.kind(&name)?;
        let jobs = self.effects.jobs.clone();
        // A stuck repository must not keep the async runtime alive at shutdown.
        std::thread::Builder::new()
            .name("review-resource".into())
            .spawn(move || {
                let result = guarded(|| match revision {
                    Some(revision) => kind.pin(&scope, key.id, &revision),
                    None => kind.cleanup(&scope, key.id),
                });
                if let Some(jobs) = jobs.upgrade() {
                    let _ = jobs.send(Box::new(move |db| {
                        db.complete_effect(
                            key,
                            match result {
                                Ok(()) => Ok(Completion::Done),
                                Err(Error::Permanent(reason)) => Ok(Completion::Abandoned(reason)),
                                Err(error) => Err(error),
                            },
                        )
                    }));
                }
            })?;
        self.effects.running.insert(key.id, key);
        let deadline = self.effect_deadline();
        self.effects
            .pending
            .get_mut(&key)
            .unwrap()
            .deadline
            .get_or_insert(deadline);
        Ok(())
    }

    fn complete_effect(&mut self, key: Effect, result: Result<Completion>) {
        self.effects.running.remove(&key.id);
        if !self.effects.pending.contains_key(&key) {
            return; // Removed during a pin.
        }
        let outcome = guarded(|| {
            let warning = match result? {
                Completion::Done => None,
                Completion::Abandoned(message) => {
                    let code = if key.revision.is_some() {
                        "pin_abandoned"
                    } else {
                        "cleanup_abandoned"
                    };
                    Some(json!({"code":code,"message":message}))
                }
            };
            self.transaction(|db| {
                if let Some(n) = key.revision {
                    if let Some(warning) = &warning {
                        db.save_pin_warning(key.id, n, warning)?;
                    }
                    let mut revision = db.revision(key.id, n)?;
                    if warning.is_some() || revision.warnings.iter().any(pin_warning) {
                        revision.warnings.retain(|w| !pin_warning(w));
                        revision.warnings.extend(warning.clone());
                        db.replace_revision(key.id, &revision)?;
                    }
                    db.sql.execute(
                        "UPDATE revisions SET pin_pending=0 WHERE review=? AND number=?",
                        params![key.id, n],
                    )?;
                } else {
                    db.sql.execute(
                        "UPDATE removed SET cleanup_kind=NULL,cleanup_scope=NULL WHERE id=?",
                        [key.id],
                    )?;
                }
                Ok(warning)
            })
        });
        match outcome {
            Ok(warning) => {
                if let Some(w) = &warning {
                    eprintln!("Abandoning {key:?}: {}", w["message"]);
                }
                self.effects.pending.remove(&key).unwrap().answer(warning);
            }
            Err(error) => self.effect_failed(key, error.to_string()),
        }
    }

    fn save_pin_warning(&self, id: Id, n: u32, warning: &Value) -> Result<()> {
        self.sql.execute(
            "UPDATE calls SET result=json_insert(result,'$.warnings[#]',json(?))
             WHERE review=? AND tool IN ('submit_review','submit_revision')
             AND json_extract(result,'$.revision')=?
             AND NOT EXISTS (SELECT 1 FROM json_each(result,'$.warnings')
                             WHERE json_extract(value,'$.code') IN ('pin_failed','pin_abandoned'))",
            params![warning, id, n],
        )?;
        Ok(())
    }

    fn effect_failed(&mut self, key: Effect, message: String) {
        let pending = self.effects.pending.get_mut(&key).unwrap();
        pending.deadline = None;
        pending.retry.fail(self.reader.now);
        if pending.first.is_none() {
            return;
        }
        let code = if key.revision.is_some() {
            "pin_failed"
        } else {
            "cleanup_failed"
        };
        let warning = json!({"code":code,"message":message});
        if let Some(n) = key.revision {
            // Never let a second storage fault turn a committed call into
            // an error. The durable pending bit predates both operations.
            // Save the receipt independently: a fault writing the revision
            // need not prevent a keyed replay from returning the same warning.
            let result = guarded(|| {
                self.save_pin_warning(key.id, n, &warning)?;
                let mut revision = self.revision(key.id, n)?;
                if !revision.warnings.iter().any(pin_warning) {
                    revision.warnings.push(warning.clone());
                    self.replace_revision(key.id, &revision)?;
                }
                Ok(())
            });
            if let Err(error) = result {
                eprintln!("Could not save pin warning for {key:?}: {error}");
            }
        }
        self.effects
            .pending
            .get_mut(&key)
            .unwrap()
            .answer(Some(warning));
    }
}
