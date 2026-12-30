use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::collections::{BTreeMap, BTreeSet};
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Debug)]
pub enum Watch {
    Reviews(Vec<Id>),
    Session(String),
    /// Only standalone events. Reviews have their own independent positions.
    Scope(String),
}

#[derive(Clone, Copy, Debug, Default)]
pub enum Until {
    #[default]
    Actionable,
    Response,
    Push,
    Any,
}

#[derive(Debug, Serialize, serde::Deserialize)]
pub struct Feedback {
    pub events: Vec<Event>,
    #[serde(with = "summaries")]
    pub reviews: BTreeMap<Id, Summary>,
    #[serde(with = "review_id::list")]
    pub removed: Vec<Id>,
    pub cursor: Option<String>,
    pub timed_out: bool,
    pub more: bool,
}

#[derive(Default, Serialize, serde::Deserialize)]
struct Cursor {
    reviews: BTreeMap<Id, Id>,
    scopes: BTreeMap<String, Id>,
    removed: BTreeSet<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    push_start: Option<u64>,
    // A later push can pass a claimed one. Keep the skipped creation
    // sequence until this listener can answer it, even across pages.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    deferred: BTreeSet<Id>,
}

impl Cursor {
    fn parse(raw: Option<&str>) -> Result<Self> {
        let Some(raw) = raw else {
            return Ok(Self::default());
        };
        let invalid = || Error::Invalid("Invalid feedback cursor".into());
        let bytes = URL_SAFE_NO_PAD
            .decode(raw.strip_prefix("c_").ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    }

    fn encode(&self) -> Result<String> {
        Ok(format!(
            "c_{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(self)?)
        ))
    }
}

mod summaries {
    use super::*;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        reviews: &BTreeMap<Id, Summary>,
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        reviews
            .iter()
            .map(|(&id, v)| (review_id::format(id), v))
            .collect::<BTreeMap<_, _>>()
            .serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<BTreeMap<Id, Summary>, D::Error> {
        Ok(BTreeMap::<String, Summary>::deserialize(d)?
            .into_values()
            .map(|s| (s.id, s))
            .collect())
    }
}

// Count overlapping waits separately. Dropping a cancelled future also
// unregisters the session, even if its initial query is still in flight.
struct Waiting {
    jobs: Arc<mpsc::Sender<Job>>,
    session: String,
}
impl Drop for Waiting {
    fn drop(&mut self) {
        let session = self.session.clone();
        let _ = self.jobs.send(job(move |db| {
            let result = db.transaction(|db| {
                db.sql.execute(
                    "UPDATE waiting SET count=count-1 WHERE session=?",
                    [&session],
                )?;
                db.sql.execute("DELETE FROM waiting WHERE count=0", [])?;
                db.touch(&session)
            });
            if let Err(error) = result {
                eprintln!("Failed to end feedback wait: {error}");
            }
        }));
    }
}

impl Store {
    /// Whether a feedback wait for the session is registered and renewing its claims.
    pub async fn waiting(&self, session: String) -> Result<bool> {
        self.run(move |db| {
            Ok(db
                .sql
                .prepare_cached("SELECT 1 FROM waiting WHERE session=?")?
                .exists([session])?)
        })
        .await
    }

    /// Subscribe before taking the snapshot. A commit during or just after the
    /// query makes changed() immediately ready, including for concurrent waiters.
    pub async fn wait(
        &self,
        session: String,
        watch: Watch,
        cursor: Option<String>,
        until: Until,
        timeout: Duration,
    ) -> Result<Feedback> {
        let jobs = self.jobs.clone();
        let caller = session.clone();
        let _waiting = self.run(move |db| {
            db.touch(&session)?;
            db.sql.execute("INSERT INTO waiting VALUES(?,1) ON CONFLICT(session) DO UPDATE SET count=count+1", [&session])?;
            Ok(Waiting { jobs, session })
        }).await?;
        let listener = self.listen(&watch, until);
        let result = self
            .next(caller.clone(), watch, cursor, until, timeout)
            .await?;
        drop(listener);
        // Not in the query. An agent that is gone by now does not get the answer.
        let pushes: Vec<Id> = result
            .events
            .iter()
            .filter(|e| {
                e.name == "thread.created" && e.data["thread"]["comments"][0]["push"] == true
            })
            .map(|e| thread_id::deserialize(&e.data["thread"]["id"]))
            .collect::<std::result::Result<_, _>>()?;
        if !pushes.is_empty() {
            // The push matters more than the note of who has it.
            if let Err(error) = self.run(move |db| db.received(&pushes, &caller)).await {
                eprintln!("Failed to note who received a push: {error}");
            }
        }
        Ok(result)
    }

    async fn next(
        &self,
        caller: String,
        watch: Watch,
        cursor: Option<String>,
        until: Until,
        timeout: Duration,
    ) -> Result<Feedback> {
        let mut changed = self.changed.clone();
        let deadline = Instant::now() + timeout;
        loop {
            changed.borrow_and_update();
            let target = watch.clone();
            let raw = cursor.clone();
            let session = caller.clone();
            let result = self
                .run(move |db| db.feedback(target, raw, until, &session))
                .await?;
            if !result.timed_out || Instant::now() >= deadline {
                return Ok(result);
            }
            match timeout_at(deadline, changed.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return Err(Error::Stopped),
                Err(_) => {
                    return self
                        .run(move |db| db.feedback(watch, cursor, until, &caller))
                        .await;
                }
            }
        }
    }
}

impl Db {
    fn feedback(
        &self,
        watch: Watch,
        raw: Option<String>,
        until: Until,
        session: &str,
    ) -> Result<Feedback> {
        let mut cursor = Cursor::parse(raw.as_deref())?;
        let pushes = matches!(until, Until::Push);
        // A daemon restart starts a new listener even if a client kept
        // its cursor. Ordinary feedback continues at its saved positions.
        if pushes && cursor.push_start != Some(self.started) {
            cursor.push_start = Some(self.started);
            cursor.reviews.clear();
            cursor.scopes.clear();
            cursor.deferred.clear();
        }
        let mut reviews = BTreeMap::new();
        let mut removed = vec![];
        let mut positions = BTreeMap::new();
        let mut scope = None;
        let ids = match watch {
            Watch::Reviews(ids) => ids,
            Watch::Session(session) => {
                let mut stmt = self.sql.prepare("SELECT id FROM reviews WHERE session=?1 UNION SELECT id FROM removed WHERE session=?1")?;
                stmt.query_map([session], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<Id>>>()?
            }
            Watch::Scope(name) => {
                scope = Some(name);
                vec![]
            }
        };
        for id in ids {
            if self
                .sql
                .prepare_cached("SELECT 1 FROM removed WHERE id=?")?
                .exists([id])?
            {
                if cursor.removed.insert(id) {
                    removed.push(id)
                }
                continue;
            }
            reviews.insert(id, self.summary(id)?);
            positions.insert(id, cursor.reviews.get(&id).copied().unwrap_or(0));
        }
        let after = scope
            .as_ref()
            .and_then(|s| cursor.scopes.get(s))
            .copied()
            .unwrap_or(0);
        // Filter before limiting. Never advance a position beyond the last
        // returned event for that target, even when other targets fill the page.
        let filter = match until {
            Until::Any => "1",
            Until::Push => {
                "name IN ('review.closed','review.withdrawn') OR
                (name='thread.created' AND json_extract(data,'$.thread.comments[0].push')=1)"
            }
            Until::Response => "name IN ('response.set','review.closed','review.withdrawn')",
            Until::Actionable => {
                "actor<>?4 AND name<>'review.opened'
                AND (actor<>'system' OR ('agent:' || json_extract(data,'$.cause')) IS NOT ?4)"
            }
        };
        let retry = if pushes && !cursor.deferred.is_empty() {
            "OR e.seq IN (SELECT value FROM json_each(?5))"
        } else {
            ""
        };
        // Push availability is checked below, before counting towards the page.
        let limit = if pushes { "" } else { "LIMIT 101" };
        let query = format!(
            "WITH selected AS (
            SELECT e.* FROM json_each(?1) p JOIN events e ON e.review=CAST(p.key AS INTEGER) AND (e.seq>p.value {retry})
            UNION ALL SELECT * FROM events e WHERE review IS NULL AND scope=?2 AND (e.seq>?3 {retry}))
            SELECT seq,scope,review,kind,actor,at,name,data FROM selected WHERE {filter} ORDER BY seq {limit}"
        );
        let mut stmt = self.sql.prepare_cached(&query)?;
        let bindings = params![
            json!(positions),
            scope,
            after,
            format!("agent:{session}"),
            json!(cursor.deferred)
        ];
        let count = stmt.parameter_count();
        let rows = stmt.query_map(&bindings[..count], |r| {
            let actor: String = r.get(4)?;
            let session = actor.strip_prefix("agent:").map(str::to_owned);
            let name: String = r.get(6)?;
            let mut data = r.get(7)?;
            if name == "response.set" {
                crate::legacy::answer(&mut data);
            }
            Ok(Event {
                seq: r.get(0)?,
                scope: r.get(1)?,
                review: r.get(2)?,
                kind: r.get(3)?,
                by: if session.is_some() {
                    "agent".into()
                } else {
                    actor
                },
                session,
                at: r.get(5)?,
                name,
                data,
            })
        })?;
        let mut events = vec![];
        let mut more = false;
        for row in rows {
            let event = row?;
            if pushes && event.name == "thread.created" {
                // The log supplies the original selection and its order. Only
                // the current published discussion says whether it needs work.
                if event.review.is_some_and(|id| {
                    matches!(reviews[&id].status, Status::Closed | Status::Withdrawn)
                }) {
                    cursor.deferred.remove(&event.seq);
                    continue;
                }
                let id = thread_id::deserialize(&event.data["thread"]["id"])?;
                let thread = self.thread(id, None, false)?;
                if thread.answered() {
                    cursor.deferred.remove(&event.seq);
                    continue;
                }
                if thread.state != State::Open || thread.available(session).is_err() {
                    cursor.deferred.insert(event.seq);
                    continue;
                }
            }
            if events.len() == 100 {
                more = true;
                break;
            }
            cursor.deferred.remove(&event.seq);
            let position = if let Some(id) = event.review {
                cursor.reviews.entry(id).or_default()
            } else {
                cursor.scopes.entry(event.scope.clone()).or_default()
            };
            *position = (*position).max(event.seq);
            events.push(event);
        }
        let timed_out = events.is_empty() && removed.is_empty();
        Ok(Feedback {
            events,
            reviews,
            removed,
            more,
            timed_out,
            cursor: if timed_out {
                raw
            } else {
                Some(cursor.encode()?)
            },
        })
    }
}
