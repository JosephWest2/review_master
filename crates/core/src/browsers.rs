//! Public session numbers are audit identifiers. Only the digest authenticates.
use super::*;
const IDLE: Time = 30 * 24 * 60 * 60 * 1000;

pub struct Browser(i64);
impl Browser {
    pub fn id(&self) -> i64 {
        self.0
    }
}

impl Store {
    pub async fn pair_browser(&self, digest: [u8; 32]) -> Result<i64> {
        self.run(move |db| {
            db.sql.execute("DELETE FROM browsers WHERE expires<=?",[db.now])?;
            db.sql.execute("INSERT INTO browsers(digest,paired,last_used,expires) VALUES(?,?,?,?)",
                params![digest,db.now,db.now,db.now+IDLE])?;
            let id=db.sql.last_insert_rowid();
            // No repository or review owns the pairing event.
            db.sql.execute("INSERT INTO events(scope,kind,actor,at,name,data) VALUES('','browser','human',?,'browser.paired',?)",
                params![db.now,json!({"browser_session":id,"paired_at":db.now})])?;
            Ok(id)
        }).await
    }

    pub async fn authenticate_browser(&self, id: i64, digest: [u8; 32]) -> Result<Option<Browser>> {
        self.run(move |db| {
            let expected: Option<Vec<u8>> = db
                .sql
                .query_row(
                    "SELECT digest FROM browsers WHERE id=? AND expires>?",
                    params![id, db.now],
                    |r| r.get(0),
                )
                .optional()?;
            if !expected.is_some_and(|d| constant_time_eq::constant_time_eq(&digest, &d)) {
                return Ok(None);
            }
            db.sql.execute(
                "UPDATE browsers SET last_used=?,expires=? WHERE id=?",
                params![db.now, db.now + IDLE, id],
            )?;
            Ok(Some(Browser(id)))
        })
        .await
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

    pub async fn revoke_browsers(&self, id: Option<i64>) -> Result<usize> {
        self.run(move |db| {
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
        now.store(IDLE - 1, Ordering::SeqCst);
        assert!(
            store
                .authenticate_browser(used, [1; 32])
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            store
                .authenticate_browser(idle, [1; 32])
                .await
                .unwrap()
                .is_none()
        );
        now.store(IDLE, Ordering::SeqCst);
        assert!(
            store
                .authenticate_browser(idle, [2; 32])
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(store.browsers().await.unwrap().len(), 1);
        now.store(2 * IDLE, Ordering::SeqCst);
        assert!(
            store
                .authenticate_browser(used, [1; 32])
                .await
                .unwrap()
                .is_none()
        );
    }
}
