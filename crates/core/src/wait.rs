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
    Any,
}

#[derive(Debug)]
pub struct Feedback {
    pub events: Vec<Event>,
    pub reviews: BTreeMap<Id, Summary>,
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

impl Store {
    /// Subscribe before taking the snapshot. A commit during or just after the
    /// query makes changed() immediately ready, including for concurrent waiters.
    pub async fn wait(
        &self,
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
            let result = self.run(move |db| db.feedback(target, raw, until)).await?;
            if !result.timed_out || Instant::now() >= deadline {
                return Ok(result);
            }
            match timeout_at(deadline, changed.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return Err(Error::Stopped),
                Err(_) => return self.run(move |db| db.feedback(watch, cursor, until)).await,
            }
        }
    }
}

impl Db {
    fn feedback(&self, watch: Watch, raw: Option<String>, until: Until) -> Result<Feedback> {
        let mut cursor = Cursor::parse(raw.as_deref())?;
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
            Until::Response => "name IN ('response.set','review.closed','review.withdrawn')",
            Until::Actionable => {
                "name IN ('response.set','review.closed','review.withdrawn','review.mode_changed','thread.created')
                OR (name='comment.added' AND json_type(data,'$.comment.by.Human') IS NOT NULL)"
            }
        };
        let query = format!(
            "WITH selected AS (
            SELECT e.* FROM json_each(?1) p JOIN events e ON e.review=CAST(p.key AS INTEGER) AND e.seq>p.value
            UNION ALL SELECT * FROM events WHERE review IS NULL AND scope=?2 AND seq>?3)
            SELECT seq,scope,review,kind,actor,at,name,data FROM selected WHERE {filter} ORDER BY seq LIMIT 101"
        );
        let mut stmt = self.sql.prepare_cached(&query)?;
        let mut events = stmt
            .query_map(params![json!(positions), scope, after], |r| {
                Ok(Event {
                    seq: r.get(0)?,
                    scope: r.get(1)?,
                    review: r.get(2)?,
                    kind: r.get(3)?,
                    by: r.get(4)?,
                    at: r.get(5)?,
                    name: r.get(6)?,
                    data: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = events.len() > 100;
        events.truncate(100);
        for event in &events {
            if let Some(id) = event.review {
                cursor.reviews.insert(id, event.seq);
            } else {
                cursor.scopes.insert(event.scope.clone(), event.seq);
            }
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
