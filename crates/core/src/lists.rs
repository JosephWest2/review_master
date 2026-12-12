//! Reading lists belong to a review revision or directly to a scope.
use super::*;
use reviews::{attribute, submitted_items, validate_items};
use std::ops::ControlFlow::{Break, Continue};

impl Store {
    /// A reader passes no session. Any agent session can append with a key.
    pub async fn add_items(
        &self,
        session: Option<String>,
        key: Option<String>,
        target: Target,
        items: Vec<Item>,
    ) -> Result<Vec<Item>> {
        if items.is_empty() {
            return Err(Error::Invalid("Give at least one item to add".into()));
        }
        if session.is_none() && key.is_some() {
            return Err(Error::Invalid("A key needs an agent session".into()));
        }
        let call = session
            .map(|s| Call::new(s, "add_items", key, &(&target, &items)))
            .transpose()?;
        let plan = self
            .run(move |db| {
                if let Some(call) = &call
                    && let Some(result) = call.replay(db)?
                {
                    return Ok(Break(result));
                }
                submitted_items(&items)?;
                let (scope, kind, revision) = match &target {
                    Target::Review { review, revision } => {
                        let summary = db.latest_list(*review, *revision)?;
                        (
                            summary.scope,
                            db.kind(&summary.kind)?,
                            Some(db.revision(*review, *revision)?),
                        )
                    }
                    Target::Scope { scope, kind } => {
                        db.scope_list(scope, kind)?;
                        (scope.clone(), db.kind(kind)?, None)
                    }
                };
                Ok(Continue((call, target, scope, kind, revision, items)))
            })
            .await?;
        let (call, target, scope, kind, revision, mut items) = match plan {
            Break(result) => return Ok(result),
            Continue(plan) => plan,
        };
        let mut items = blocking(move || {
            kind.prepare_items(&scope, revision.as_ref(), ItemSource::New, &mut items)?;
            validate_items(&items)?;
            Ok(items)
        })
        .await?;
        self.run(move |db| {
            if let Some(call) = &call
                && let Some(result) = call.replay(db)?
            {
                return Ok(result);
            }
            let author = call.as_ref().map_or(
                Author::Human {
                    assistant_drafted: false,
                },
                Call::author,
            );
            let actor = call.as_ref().map_or_else(|| "human".into(), Call::actor);
            attribute(&mut items, &[], &author);
            let ids: Vec<_> = items.iter().map(|i| &i.id).collect();
            let owner = match target {
                Target::Review { review, revision } => {
                    db.latest_list(review, revision)?;
                    let mut current = db.revision(review, revision)?;
                    current.items.extend_from_slice(&items);
                    validate_items(&current.items)?;
                    db.replace_revision(review, &current)?;
                    db.event(
                        review,
                        &actor,
                        "items.added",
                        json!({"revision":revision,"items":ids}),
                    )?;
                    Some(review)
                }
                Target::Scope { scope, kind } => {
                    let mut list = db.scope_list(&scope, &kind)?;
                    list.items.extend_from_slice(&items);
                    validate_items(&list.items)?;
                    db.sql.execute(
                        "UPDATE reading_lists SET document=? WHERE scope=?",
                        params![json!(list), scope],
                    )?;
                    db.list_event(&list, &actor, "items.added", json!({"items":ids}))?;
                    None
                }
            };
            match call {
                Some(call) => call.save(db, owner, items),
                None => Ok(items),
            }
        })
        .await
    }

    pub async fn set_reading_list(
        &self,
        session: String,
        key: Option<String>,
        list: ReadingList,
    ) -> Result<ReadingList> {
        let call = Call::new(session, "set_reading_list", key, &list)?;
        let plan = self
            .run(move |db| {
                if let Some(result) = call.replay(db)? {
                    return Ok(Break(result));
                }
                if list.scope.trim().is_empty() || list.title.trim().is_empty() {
                    return Err(Error::Invalid(
                        "A repository list needs a scope and title".into(),
                    ));
                }
                submitted_items(&list.items)?;
                Ok(Continue((call, db.kind(&list.kind)?, list)))
            })
            .await?;
        let (call, kind, mut list) = match plan {
            Break(result) => return Ok(result),
            Continue(plan) => plan,
        };
        let mut list = blocking(move || {
            kind.prepare_items(&list.scope, None, ItemSource::New, &mut list.items)?;
            validate_items(&list.items)?;
            Ok(list)
        })
        .await?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            attribute(&mut list.items, &[], &call.author());
            db.sql.execute(
                "INSERT OR REPLACE INTO reading_lists(scope,document) VALUES(?,?)",
                params![list.scope, json!(list)],
            )?;
            let ids: Vec<_> = list.items.iter().map(|i| &i.id).collect();
            db.list_event(
                &list,
                &call.actor(),
                "reading_list.set",
                json!({"title":list.title,"items":ids}),
            )?;
            call.save(db, None, list)
        })
        .await
    }

    pub async fn remove_reading_list(
        &self,
        session: String,
        key: Option<String>,
        scope: String,
    ) -> Result<()> {
        let call = Call::new(session, "remove_reading_list", key, &scope)?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let list = db.reading_list(&scope)?;
            db.sql
                .execute("DELETE FROM reading_lists WHERE scope=?", [scope])?;
            db.list_event(&list, &call.actor(), "reading_list.removed", json!({}))?;
            call.save(db, None, ())
        })
        .await
    }

    pub async fn reading_list(&self, scope: String) -> Result<ReadingList> {
        self.run(move |db| db.reading_list(&scope)).await
    }

    pub async fn list_view(&self, scope: String) -> Result<ListView> {
        self.run(move |db| {
            Ok(ListView {
                list: db.reading_list(&scope)?,
                checks: db.list_checks(&scope)?,
            })
        })
        .await
    }

    pub async fn check_list_item(&self, scope: String, item: String, read: bool) -> Result<()> {
        self.run(move |db| {
            if !db.reading_list(&scope)?.items.iter().any(|i| i.id == item) {
                return Err(Error::Missing(Missing::Item));
            }
            let mut checks = db.list_checks(&scope)?;
            if read {
                checks.entry(item).or_insert(CheckOff {
                    at: db.now,
                    carried: false,
                });
            } else {
                checks.remove(&item);
            }
            db.sql.execute(
                "UPDATE reading_lists SET checks=? WHERE scope=?",
                params![json!(checks), scope],
            )?;
            Ok(())
        })
        .await
    }
}

impl Db {
    fn latest_list(&self, id: Id, n: u32) -> Result<Summary> {
        let summary = self.active(id)?;
        if summary.latest_revision != n {
            return Err(Conflict::Stale(Box::new(summary)).into());
        }
        Ok(summary)
    }

    fn reading_list(&self, scope: &str) -> Result<ReadingList> {
        let value = self
            .sql
            .query_row(
                "SELECT document FROM reading_lists WHERE scope=?",
                [scope],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing(Missing::ReadingList))?;
        Ok(from_value(value)?)
    }

    fn scope_list(&self, scope: &str, kind: &str) -> Result<ReadingList> {
        let list = self.reading_list(scope)?;
        if list.kind != kind {
            return Err(Error::Missing(Missing::ReadingList));
        }
        Ok(list)
    }

    fn list_checks(&self, scope: &str) -> Result<BTreeMap<String, CheckOff>> {
        Ok(from_value(self.sql.query_row(
            "SELECT checks FROM reading_lists WHERE scope=?",
            [scope],
            |r| r.get(0),
        )?)?)
    }

    fn list_event(&self, list: &ReadingList, actor: &str, name: &str, data: Value) -> Result<()> {
        self.sql.execute(
            "INSERT INTO events(scope,kind,actor,at,name,data) VALUES(?,?,?,?,?,?)",
            params![list.scope, list.kind, actor, self.now, name, data],
        )?;
        self.changed.set(true);
        Ok(())
    }
}
