//! Public session numbers are audit identifiers. Only the digest authenticates.
use super::*;

// Every request authenticates, and a renewal waits for the disk with the whole
// store behind it. Sessions last days, so record their use this often instead.
// A use in the future was recorded before the clock was set back.
const RENEW_MS: Time = 10 * 60_000;

fn stale(now: Time, last_used: Time) -> bool {
    !(0..RENEW_MS).contains(&(now - last_used))
}

pub struct Browser(i64);
impl Browser {
    pub fn id(&self) -> i64 {
        self.0
    }
}

impl Db {
    // Archive only public metadata, then destroy the authenticator in the same transaction.
    pub(super) fn expire_browsers(&self) -> Result<()> {
        self.sql.execute(
            "INSERT INTO events(scope,kind,actor,at,name,data)
             SELECT '','browser','system',expires,'browser.expired',
                    json_object('browser_session',id,'last_used',last_used)
             FROM browsers WHERE expires<=?",
            [self.now],
        )?;
        self.sql
            .execute("DELETE FROM browsers WHERE expires<=?", [self.now])?;
        Ok(())
    }
}

impl Store {
    pub async fn pair_browser(&self, digest: [u8; 32]) -> Result<i64> {
        self.run(move |db| {
            db.sql.execute("INSERT INTO browsers(digest,paired,last_used,expires) VALUES(?,?,?,?)",
                params![digest,db.now,db.now,db.now+db.settings.browser_idle_ms])?;
            let id=db.sql.last_insert_rowid();
            // No repository or review owns the pairing event.
            db.sql.execute("INSERT INTO events(scope,kind,actor,at,name,data) VALUES('','browser','human',?,'browser.paired',
                json_object('browser_session',?,'paired_at',?,'nonce',hex(randomblob(16))))",
                params![db.now,id,db.now])?;
            Ok(id)
        }).await
    }

    pub async fn authenticate_browser(
        &self,
        id: i64,
        digest: [u8; 32],
        renew: bool,
    ) -> Result<Option<Browser>> {
        let found = self.read(move |db| {
            let found: Option<(Vec<u8>, Time)> = db
                .sql
                .query_row(
                    "SELECT digest,last_used FROM browsers WHERE id=? AND expires>?",
                    params![id, db.now],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            Ok(found
                .filter(|(d, _)| constant_time_eq::constant_time_eq(&digest, d))
                .map(|(_, last_used)| (db.now, stale(db.now, last_used))))
        });
        let Some((now, stale)) = found.await? else {
            return Ok(None);
        };
        if renew && stale {
            self.renew_browser(id, now)?;
        }
        Ok(Some(Browser(id)))
    }

    /// Queue the write without waiting for it. Several requests can ask for the
    /// same one, and only the first still finds it to do. What counts is when the
    /// session was used, not when the write has its turn.
    fn renew_browser(&self, id: i64, now: Time) -> Result<()> {
        let renew = move |db: &Db| -> Result<()> {
            let used = db
                .sql
                .query_row("SELECT last_used FROM browsers WHERE id=?", [id], |r| {
                    r.get(0)
                });
            if used.optional()?.is_some_and(|used| stale(now, used)) {
                db.sql.execute(
                    "UPDATE browsers SET last_used=?,expires=? WHERE id=?",
                    params![now, now + db.settings.browser_idle_ms, id],
                )?;
            }
            Ok(())
        };
        self.jobs
            .send(Box::new(move |db| {
                if let Err(error) = guarded(|| db.transaction(renew)) {
                    eprintln!("Could not record the use of a browser session: {error}");
                }
            }))
            .map_err(|_| Error::Stopped)
    }

    pub async fn browsers(&self) -> Result<Vec<Value>> {
        self.run(|db| {
            let mut query = db.sql.prepare(
                "SELECT id,paired,last_used,expires FROM browsers WHERE expires>? ORDER BY id",
            )?;
            Ok(query
                .query_map([db.now], |r| {
                    Ok(
                        json!({"id":r.get::<_,i64>(0)?,"paired_at":r.get::<_,Time>(1)?,
                "last_used":r.get::<_,Time>(2)?,"expires":r.get::<_,Time>(3)?}),
                    )
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    pub async fn browser_history(&self) -> Result<Vec<Value>> {
        self.run(|db| {
            let mut sessions=BTreeMap::new();
            let mut query=db.sql.prepare(
                "SELECT json_extract(data,'$.browser_session'), name, at,
                        json_extract(data,'$.last_used'), review, json_extract(data,'$.revision')
                 FROM events WHERE name IN ('browser.paired','browser.expired','browser.revoked','response.set')
                 ORDER BY seq")?;
            let mut rows=query.query([])?;
            while let Some(row)=rows.next()? {
                let Some(id)=row.get::<_,Option<i64>>(0)? else { continue };
                let name:String=row.get(1)?;
                let at:Time=row.get(2)?;
                if name=="browser.paired" {
                    // Older stores did not record why or when a session ended.
                    sessions.insert(id,json!({"id":id,"paired_at":at,"last_used":null,
                        "ended":"unknown","ended_at":null,"responses":[]}));
                } else if let Some(session)=sessions.get_mut(&id) {
                    if name=="response.set" {
                        session["responses"].as_array_mut().unwrap().push(json!({
                            "review_id":review_id::format(row.get(4)?),"revision":row.get::<_,u32>(5)?
                        }));
                    } else {
                        session["ended"]=json!(name.trim_start_matches("browser."));
                        session["ended_at"]=json!(at);
                        session["last_used"]=json!(row.get::<_,Time>(3)?);
                    }
                }
            }
            let mut active=db.sql.prepare("SELECT id,last_used FROM browsers")?;
            let mut rows=active.query([])?;
            while let Some(row)=rows.next()? {
                if let Some(session)=sessions.get_mut(&row.get::<_,i64>(0)?) {
                    session["last_used"]=json!(row.get::<_,Time>(1)?);
                    session["ended"]=Value::Null;
                }
            }
            Ok(sessions.into_values().collect())
        }).await
    }

    pub async fn revoke_browsers(&self, id: Option<i64>) -> Result<usize> {
        self.run(move |db| {
            db.sql.execute(
                "INSERT INTO events(scope,kind,actor,at,name,data)
                 SELECT '','browser','human',?2,'browser.revoked',
                        json_object('browser_session',id,'last_used',last_used)
                 FROM browsers WHERE ?1 IS NULL OR id=?1",
                params![id, db.now],
            )?;
            Ok(db
                .sql
                .execute("DELETE FROM browsers WHERE ?1 IS NULL OR id=?1", [id])?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};
    #[tokio::test]
    async fn frequent_requests_do_not_write_to_the_store() {
        let now = Arc::new(AtomicI64::new(0));
        let clock = now.clone();
        let store = Store::open(
            ":memory:",
            vec![],
            Settings {
                clock: Arc::new(move || clock.load(Ordering::SeqCst)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let id = store.pair_browser([1; 32]).await.unwrap();
        let changes = || store.run(|db| Ok(db.sql.total_changes()));
        let paired = changes().await.unwrap();
        for (at, writes) in [(1, 0), (RENEW_MS - 1, 0), (RENEW_MS, 1), (RENEW_MS + 1, 1)] {
            now.store(at, Ordering::SeqCst);
            let found = store.authenticate_browser(id, [1; 32], true).await.unwrap();
            assert!(found.is_some());
            assert_eq!(changes().await.unwrap() - paired, writes, "at {at}");
        }
    }

    #[tokio::test]
    async fn a_clock_set_back_does_not_extend_a_session() {
        const DAY: Time = 86_400_000;
        let now = Arc::new(AtomicI64::new(10 * DAY));
        let clock = now.clone();
        let store = Store::open(
            ":memory:",
            vec![],
            Settings {
                clock: Arc::new(move || clock.load(Ordering::SeqCst)),
                browser_idle_ms: DAY,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let id = store.pair_browser([1; 32]).await.unwrap();
        for (at, valid) in [(8 * DAY, true), (9 * DAY + 1, false)] {
            now.store(at, Ordering::SeqCst);
            let found = store.authenticate_browser(id, [1; 32], true).await.unwrap();
            assert_eq!(found.is_some(), valid, "at {at}");
            // The renewal was queued before this.
            store.heartbeat("s".into()).await.unwrap();
        }
    }

    #[tokio::test]
    async fn expiry_slides_only_on_authenticated_use() {
        let now = Arc::new(AtomicI64::new(0));
        let clock = now.clone();
        let store = Store::open(
            ":memory:",
            vec![],
            Settings {
                clock: Arc::new(move || clock.load(Ordering::SeqCst)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let used = store.pair_browser([1; 32]).await.unwrap();
        let idle = store.pair_browser([2; 32]).await.unwrap();
        now.store(Settings::default().browser_idle_ms - 1, Ordering::SeqCst);
        assert!(
            store
                .authenticate_browser(used, [1; 32], true)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            store
                .authenticate_browser(idle, [1; 32], true)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .authenticate_browser(idle, [2; 32], false)
                .await
                .unwrap()
                .is_some()
        );
        now.store(Settings::default().browser_idle_ms, Ordering::SeqCst);
        assert!(
            store
                .authenticate_browser(idle, [2; 32], true)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(store.browsers().await.unwrap().len(), 1);
        now.store(2 * Settings::default().browser_idle_ms, Ordering::SeqCst);
        assert!(
            store
                .authenticate_browser(used, [1; 32], true)
                .await
                .unwrap()
                .is_none()
        );
    }
}
