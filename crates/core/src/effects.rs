//! Durable work on resources named by a review. The SQLite transaction that
//! changes the review also records the work, so a crash cannot lose it.
use super::*;
use std::{collections::BTreeMap, sync::Weak};
use tokio::sync::{Mutex, OwnedMutexGuard};

/// Pinning and cleanup for one review must run in order. Other reviews
/// can proceed independently, including while a kind is blocked on I/O.
#[derive(Default)]
pub(super) struct Locks(Mutex<BTreeMap<Id, Weak<Mutex<()>>>>);

impl Locks {
    pub(super) async fn lock(&self, id: Id) -> OwnedMutexGuard<()> {
        let lock = {
            let mut active = self.0.lock().await;
            active.retain(|_, lock| lock.strong_count() != 0);
            let slot = active.entry(id).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let lock = Arc::new(Mutex::new(()));
                *slot = Arc::downgrade(&lock);
                lock
            })
        };
        lock.lock_owned().await
    }
}

impl Store {
    /// Retry failed or interrupted pins and removals. A pin warning remains
    /// part of the original receipt even after a successful retry.
    pub async fn retry_effects(&self) -> Result<()> {
        let pending = self
            .run(|db| {
                let mut stmt = db.sql.prepare(
                    "SELECT review,number FROM revisions WHERE pin_pending
                 UNION ALL SELECT id,NULL FROM removed WHERE cleanup_kind IS NOT NULL",
                )?;
                Ok(stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<(Id, Option<u32>)>>>()?)
            })
            .await?;
        let mut result = Ok(());
        for (id, number) in pending {
            let store = self.clone();
            let attempt = tokio::spawn(async move {
                let _guard = store.effects.lock(id).await;
                match number {
                    Some(n) => store.pin(id, n, true).await.map(|_| ()),
                    None => store.cleanup(id).await,
                }
            })
            .await
            .map_err(|_| Error::Panic)?;
            result = result.and(attempt);
        }
        result
    }

    /// Once a commit has been queued, a disconnected caller must not cancel
    /// its pin. Concurrent replays join the same work and get the same warning.
    pub(super) async fn commit_subject(
        &self,
        commit: impl FnOnce(&Db) -> Result<Receipt> + Send + 'static,
    ) -> Result<Receipt> {
        let store = self.clone();
        tokio::spawn(async move {
            let mut receipt = store.run(commit).await?;
            let id = receipt.review;
            let _guard = store.effects.lock(id).await;
            if !receipt
                .revision
                .warnings
                .iter()
                .any(|w| w["code"] == "pin_failed")
                && let Some(warning) = store.pin(id, receipt.revision.number, false).await?
            {
                receipt.revision.warnings.push(warning);
            }
            Ok(receipt)
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    async fn pin(&self, id: Id, n: u32, retry: bool) -> Result<Option<Value>> {
        let work = self
            .run(move |db| {
                let row = db
                    .sql
                    .query_row(
                        "SELECT r.scope,r.kind FROM reviews r JOIN revisions v ON v.review=r.id
                 WHERE r.id=? AND v.number=? AND v.pin_pending",
                        params![id, n],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                    )
                    .optional()?;
                row.map(|(scope, name)| Ok((scope, db.kind(&name)?, db.revision(id, n)?)))
                    .transpose()
            })
            .await?;
        let Some((scope, kind, revision)) = work else {
            return Ok(None);
        };
        let previous = revision
            .warnings
            .iter()
            .find(|w| w["code"] == "pin_failed")
            .cloned();
        if !retry && previous.is_some() {
            return Ok(previous);
        }
        if let Err(error) = blocking(move || kind.pin(&scope, id, &revision)).await {
            let warning = json!({"code":"pin_failed","message":error.to_string()});
            if previous.is_none() {
                let stored = warning.clone();
                self.run(move |db| {
                    db.sql.execute(
                        "UPDATE revisions SET document=json_insert(document,'$.warnings[#]',json(?))
                         WHERE review=? AND number=?",
                        params![stored, id, n],
                    )?;
                    db.sql.execute(
                        "UPDATE calls SET result=json_insert(result,'$.warnings[#]',json(?))
                         WHERE review=? AND tool IN ('submit_review','submit_revision')
                         AND json_extract(result,'$.revision')=?",
                        params![stored, id, n],
                    )?;
                    Ok(())
                })
                .await?;
            }
            return if retry { Err(error) } else { Ok(Some(warning)) };
        }
        self.run(move |db| {
            db.sql.execute(
                "UPDATE revisions SET pin_pending=0 WHERE review=? AND number=?",
                params![id, n],
            )?;
            Ok(None)
        })
        .await
    }

    pub(super) async fn cleanup(&self, id: Id) -> Result<()> {
        let work = self
            .run(move |db| {
                let row = db
                    .sql
                    .query_row(
                        "SELECT cleanup_scope,cleanup_kind FROM removed
                 WHERE id=? AND cleanup_kind IS NOT NULL",
                        [id],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                    )
                    .optional()?;
                row.map(|(scope, name)| Ok((scope, db.kind(&name)?)))
                    .transpose()
            })
            .await?;
        if let Some((scope, kind)) = work {
            blocking(move || kind.cleanup(&scope, id)).await?;
            self.run(move |db| {
                db.sql.execute(
                    "UPDATE removed SET cleanup_kind=NULL,cleanup_scope=NULL WHERE id=?",
                    [id],
                )?;
                Ok(())
            })
            .await?;
        }
        Ok(())
    }
}
