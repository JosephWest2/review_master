//! The changed files that the reader has marked as read. A mark belongs to the change itself,
//! under a digest that its caller makes, and to no review or repository. Agents never see one.
use super::*;

pub type Change = [u8; 32];

/// Nobody comes back to most changes, and nothing else says when a mark is of no more use.
const KEPT: Time = 365 * 86_400_000;

impl Store {
    /// No review changes with it, so no window has to load its review again.
    pub async fn mark_change(&self, change: Change, read: bool) -> Result<()> {
        self.run(move |db| {
            db.sql
                .execute("DELETE FROM read_changes WHERE at<?", [db.now - KEPT])?;
            if read {
                db.sql.execute(
                    "INSERT OR REPLACE INTO read_changes VALUES(?,?)",
                    params![change, db.now],
                )?;
            } else {
                db.sql
                    .execute("DELETE FROM read_changes WHERE change=?", [change])?;
            }
            Ok(())
        })
        .await
    }

    /// Which of these are marked. One that is not known never is.
    pub async fn read_changes(&self, changes: Vec<Option<Change>>) -> Result<Vec<bool>> {
        self.read(move |db| {
            let mut find = db
                .sql
                .prepare_cached("SELECT 1 FROM read_changes WHERE change=?")?;
            changes
                .iter()
                .map(|change| match change {
                    Some(change) => Ok(find.exists([change])?),
                    None => Ok(false),
                })
                .collect()
        })
        .await
    }
}
