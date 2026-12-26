//! One invalidation stream per window. Review state is read from the store on
//! wake. Settings notices need their own durable position because publishing
//! the policy comparison for a settings batch can lag behind later events.
use super::*;

impl Store {
    pub async fn owner_events(
        &self,
        version: Option<u64>,
        after: Option<Id>,
        wait: Duration,
    ) -> Result<Value> {
        let mut changes = self.changed.clone();
        let current = *changes.borrow_and_update();
        if version == Some(current) {
            let _ = tokio::time::timeout(wait, changes.changed()).await;
        }
        // Taken first, so that a write which the answer lacks still wakes the
        // window's next poll.
        let version = *self.changed.borrow();
        let run = self.run;
        self.read(move |db| {
            let start = if let Some(after) = after { after } else {
                // A new window starts with current state. Include any batch still
                // waiting for policy when the window connected.
                db.sql.query_row("SELECT coalesce(min(seq) FILTER (WHERE name='settings.changed' AND data->>'pending'=1)-1,max(seq),0) FROM events WHERE kind='settings'", [], |r|r.get(0))?
            };
            let notices = read_settings(&db.sql,start,true)?;
            let last=notices.last().and_then(|n|n["id"].as_i64()).unwrap_or(start);
            Ok(json!({"version":version,"run":run,"after":last,"events":notices}))
        }).await
    }

    pub async fn repositories(&self) -> Result<Vec<String>> {
        self.read(|db| {
            let mut q = db.sql.prepare(
                "SELECT name AS scope FROM scopes UNION SELECT scope FROM reviews UNION SELECT scope FROM reading_lists ORDER BY scope",
            )?;
            Ok(q.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
        .await
    }
}
