use super::*;
use std::collections::{BTreeMap, BTreeSet};

impl Store {
    pub async fn submit(&self, session: String, key: String, input: Submission) -> Result<Receipt> {
        self.keyed(session, "submit_review", key, input, |r: &Receipt| Some(r.review), |db, session, input| {
            let kind = db.kind(&input.kind)?;
            if let Some(id) = input.follows {
                db.summary(id)?;
            }
            db.sql.execute(
                "INSERT INTO reviews(scope,kind,agent,session,follows,blocking,latest,hold_comments,updated)
                VALUES(?,?,?,?,?,?,1,?,?)",
                params![input.scope, input.kind, input.agent, session, input.follows, input.mode == Mode::Blocking, db.settings.hold_comments, db.now],
            )?;
            let review = db.sql.last_insert_rowid();
            let prepared = kind.prepare(Prepare {
                scope: &input.scope,
                review,
                number: 1,
                payload: Some(input.payload),
                items: Some(input.items),
                previous: None,
            })?;
            let mode = db.apply_policy(review, input.mode, &prepared)?;
            let options = kind.options(&input.scope).resolve(mode, input.options)?;
            let revision = db.save(
                review,
                prepared,
                Revision {
                    number: 1,
                    title: input.title,
                    summary: input.summary,
                    notes: String::new(),
                    options,
                    payload: Value::Null,
                    rules: Value::Null,
                    items: vec![],
                    changed: BTreeSet::new(),
                    warnings: vec![],
                },
            )?;
            db.event(review, session, "review.submitted", json!({"revision":1,"mode":mode}))?;
            Ok(Receipt { review, mode, revision, carried: vec![] })
        })
        .await
    }

    pub async fn revise(
        &self,
        session: String,
        key: String,
        input: RevisionInput,
    ) -> Result<Receipt> {
        self.keyed(
            session,
            "submit_revision",
            key,
            input,
            |r: &Receipt| Some(r.review),
            |db, session, input| {
                let id = input.review;
                let review = db.active(id)?;
                let kind = db.kind(&review.kind)?;
                let old = db.revision(id, review.latest_revision)?;
                let number = old.number + 1;
                let prepared = kind.prepare(Prepare {
                    scope: &review.scope,
                    review: id,
                    number,
                    payload: Some(input.payload),
                    items: input.items,
                    previous: Some(&old),
                })?;
                let mode = db.apply_policy(id, review.mode, &prepared)?;
                if mode != review.mode {
                    db.event(id, "system", "review.mode_changed", json!({"mode":mode}))?;
                }
                let options = match input.options {
                    None => old.options.clone(),
                    some => kind.options(&review.scope).resolve(mode, some)?,
                };
                let revision = db.save(
                    id,
                    prepared,
                    Revision {
                        number,
                        notes: input.notes,
                        options,
                        ..old
                    },
                )?;
                let mut carried = vec![];
                let checks = db.checks(id, review.latest_revision)?;
                for item in &revision.items {
                    if let Some(check) = checks.get(&item.id)
                        && !revision.changed.contains(&item.id)
                    {
                        db.sql.execute(
                            "INSERT INTO checks VALUES(?,?,?,?,1)",
                            params![id, number, item.id, check.at],
                        )?;
                        carried.push(item.id.clone());
                    }
                }
                db.sql.execute(
                    "UPDATE reviews SET latest=?,updated=?,new_activity=0 WHERE id=?",
                    params![number, db.now, id],
                )?;
                db.event(
                    id,
                    session,
                    "revision.added",
                    json!({"revision":number,"notes":revision.notes,"carried":carried}),
                )?;
                db.move_threads(&review, &revision, session, &input.addresses)?;
                Ok(Receipt {
                    review: id,
                    mode,
                    revision,
                    carried,
                })
            },
        )
        .await
    }

    pub async fn amend(&self, session: String, key: String, input: Amendment) -> Result<Receipt> {
        self.keyed(
            session,
            "amend_review",
            key,
            input,
            |r: &Receipt| Some(r.review),
            |db, session, input| {
                let id = input.review;
                let review = db.active(id)?;
                let n = input.revision;
                if review.latest_revision != n || review.response.is_some() {
                    return Err(Error::Stale(Box::new(review)));
                }
                let mut revision = db.revision(id, n)?;
                if let Some(title) = input.title {
                    revision.title = title;
                }
                if let Some(summary) = input.summary {
                    revision.summary = summary;
                }
                let mut lowered = vec![];
                let mut removed = vec![];
                let checks = db.checks(id, n)?;
                if let Some(items) = input.items {
                    let prepared = db.kind(&review.kind)?.prepare(Prepare {
                        scope: &review.scope,
                        review: id,
                        number: n,
                        payload: None,
                        items: Some(items),
                        previous: Some(&revision),
                    })?;
                    validate_items(&prepared.items)?;
                    for old in &revision.items {
                        let new = prepared.items.iter().find(|i| i.id == old.id);
                        if checks.contains_key(&old.id) {
                            match new {
                                None => removed.push(old.id.clone()),
                                Some(i) if i.priority > old.priority => {
                                    lowered.push(old.id.clone())
                                }
                                _ => {}
                            }
                            if new.is_none() || prepared.changed.contains(&old.id) {
                                db.sql.execute(
                                    "DELETE FROM checks WHERE review=? AND revision=? AND item=?",
                                    params![id, n, old.id],
                                )?;
                            }
                        }
                    }
                    revision.items = prepared.items;
                    revision.changed.extend(prepared.changed);
                    revision.warnings = prepared.warnings;
                }
                db.sql.execute(
                    "UPDATE revisions SET document=? WHERE review=? AND number=?",
                    params![json!(revision), id, n],
                )?;
                db.event(
                    id,
                    session,
                    "items.amended",
                    json!({"revision":n,"lowered":lowered,"removed":removed}),
                )?;
                Ok(Receipt {
                    review: id,
                    mode: review.mode,
                    revision,
                    carried: vec![],
                })
            },
        )
        .await
    }

    pub async fn check(&self, id: Id, n: u32, item: String, read: bool) -> Result<()> {
        self.run(move |db| {
            if !db.revision(id, n)?.items.iter().any(|i| i.id == item) {
                return Err(Error::Missing("item"));
            }
            if read {
                db.sql.execute(
                    "INSERT OR IGNORE INTO checks VALUES(?,?,?,?,0)",
                    params![id, n, item, db.now],
                )?;
            } else {
                db.sql.execute(
                    "DELETE FROM checks WHERE review=? AND revision=? AND item=?",
                    params![id, n, item],
                )?;
            }
            Ok(())
        })
        .await
    }

    pub async fn respond(
        &self,
        id: Id,
        n: u32,
        option: String,
        note: Option<String>,
        data: Value,
    ) -> Result<()> {
        self.run(move |db| {
            let review = db.active(id)?;
            let revision = db.revision(id, n)?;
            let choice = revision
                .options
                .iter()
                .find(|o| o.id == option)
                .ok_or(Error::Missing("option"))?;
            if db.answer(id, n)?.is_some() {
                return Err(Error::Invalid("That revision already has an answer".into()));
            }
            db.kind(&review.kind)?
                .validate_response(&revision, &option, &data)?;
            let require_read: bool = db.sql.query_row(
                "SELECT require_read FROM revisions WHERE review=? AND number=?",
                params![id, n],
                |r| r.get(0),
            )?;
            if require_read && choice.go_ahead && db.checks(id, n)?.len() != revision.items.len() {
                return Err(Error::Invalid(
                    "Read all items before giving the go-ahead".into(),
                ));
            }
            let response = Response {
                revision: n,
                option: choice.clone(),
                note,
                data,
                at: db.now,
            };
            db.sql.execute(
                "DELETE FROM responses WHERE review=? AND state='held'",
                [id],
            )?;
            db.sql.execute(
                "INSERT INTO responses VALUES(?,?,?,'held',?)",
                params![
                    id,
                    n,
                    json!(response),
                    db.now + i64::from(db.settings.undo_ms)
                ],
            )?;
            if db.settings.undo_ms == 0 {
                db.deliver(id)?;
            }
            Ok(())
        })
        .await
    }

    pub async fn undo(&self, id: Id) -> Result<()> {
        self.run(move |db| {
            if db.sql.execute(
                "DELETE FROM responses WHERE review=? AND state='held'",
                [id],
            )? == 0
            {
                return Err(Error::Missing("held response"));
            }
            Ok(())
        })
        .await
    }

    pub async fn close(&self, id: Id) -> Result<()> {
        self.run(move |db| {
            db.active(id)?;
            db.deliver(id)?;
            db.sql.execute(
                "UPDATE reviews SET ended='closed',updated=? WHERE id=?",
                params![db.now, id],
            )?;
            db.event(id, "human", "review.closed", json!({}))
        })
        .await
    }

    pub async fn withdraw(&self, session: String, key: String, id: Id) -> Result<()> {
        self.keyed(
            session,
            "withdraw_review",
            key,
            id,
            move |_| Some(id),
            |db, session, id| {
                db.active(id)?;
                db.sql.execute(
                    "UPDATE responses SET state='unsent',due=NULL WHERE review=? AND state='held'",
                    [id],
                )?;
                db.sql.execute(
                    "UPDATE reviews SET ended='withdrawn',updated=? WHERE id=?",
                    params![db.now, id],
                )?;
                db.event(id, session, "review.withdrawn", json!({}))
            },
        )
        .await
    }

    pub async fn mode(&self, id: Id, mode: Mode) -> Result<()> {
        self.run(move |db| {
            if db.active(id)?.mode != mode {
                db.sql.execute(
                    "UPDATE reviews SET blocking=? WHERE id=?",
                    params![mode == Mode::Blocking, id],
                )?;
                db.event(id, "human", "review.mode_changed", json!({"mode":mode}))?;
            }
            Ok(())
        })
        .await
    }

    /// Explicit UI action. Reading a view alone does not mark it seen.
    pub async fn opened(&self, id: Id) -> Result<()> {
        self.run(move |db| {
            let review = db.summary(id)?;
            if db
                .sql
                .execute("UPDATE reviews SET opened=1 WHERE id=? AND opened=0", [id])?
                > 0
                && review.status == Status::Pending
            {
                db.event(id, "human", "review.opened", json!({}))?;
            }
            db.sql
                .execute("UPDATE reviews SET new_activity=0 WHERE id=?", [id])?;
            Ok(())
        })
        .await
    }

    /// Only latest revisions participate. A closed answer stands.
    pub async fn gate(&self, identity: String) -> Result<bool> {
        self.run(move |db| {
            Ok(db.sql.query_row(
                "SELECT coalesce(max(json_extract(a.answer,'$.option.go_ahead')),0)
                AND NOT coalesce(max(r.blocking AND r.ended IS NULL AND a.answer IS NULL),0)
             FROM revisions v JOIN reviews r ON r.id=v.review AND r.latest=v.number
             LEFT JOIN responses a ON a.review=r.id AND a.revision=r.latest AND a.state='delivered'
             WHERE v.identity=? AND r.ended IS NOT 'withdrawn'",
                [identity],
                |r| r.get(0),
            )?)
        })
        .await
    }

    pub async fn get(&self, id: Id) -> Result<Summary> {
        self.run(move |db| db.summary(id)).await
    }

    pub async fn get_review(&self, id: Id) -> Result<AgentReview> {
        self.run(move |db| {
            let review = db.summary(id)?;
            let revision = db.revision(id, review.latest_revision)?;
            let threads = db.review_threads(id, revision.number, false)?;
            Ok(AgentReview {
                review,
                revision,
                threads,
            })
        })
        .await
    }

    /// Agent-visible list. Hold and draft details are confined to the UI methods.
    pub async fn list(&self, scope: String) -> Result<Vec<Summary>> {
        self.run(move |db| {
            let mut stmt = db
                .sql
                .prepare("SELECT id FROM reviews WHERE scope=? ORDER BY updated DESC,id DESC")?;
            stmt.query_map([scope], |r| r.get(0))?
                .map(|id| db.summary(id?))
                .collect()
        })
        .await
    }

    /// Human view. None selects the latest revision.
    pub async fn view(&self, id: Id, number: Option<u32>) -> Result<View> {
        self.run(move |db| {
            let entry = db.entry(id)?;
            let n = number.unwrap_or(entry.review.latest_revision);
            Ok(View {
                entry,
                revision: db.revision(id, n)?,
                checks: db.checks(id, n)?,
                response: db.answer(id, n)?,
                threads: db.review_threads(id, n, true)?,
            })
        })
        .await
    }

    /// Human queue and history. A hold moves only its own latest revision.
    pub async fn inbox(&self) -> Result<(Vec<Entry>, Vec<Entry>)> {
        self.run(|db| {
            let mut stmt = db
                .sql
                .prepare("SELECT id FROM reviews ORDER BY updated DESC,id DESC")?;
            let mut queue = vec![];
            let mut history = vec![];
            for id in stmt.query_map([], |r| r.get(0))? {
                let entry = db.entry(id?)?;
                let holding = entry
                    .held
                    .as_ref()
                    .is_some_and(|h| h.response.revision == entry.review.latest_revision);
                if entry.review.status == Status::Pending && !holding {
                    queue.push(entry)
                } else {
                    history.push(entry)
                }
            }
            queue.sort_by_key(|e| e.review.mode == Mode::NonBlocking);
            history.sort_by_key(|e| {
                std::cmp::Reverse(
                    e.held
                        .as_ref()
                        .filter(|h| h.due.is_some())
                        .map_or(e.review.updated, |h| h.response.at),
                )
            });
            Ok((queue, history))
        })
        .await
    }

    pub async fn remove(&self, id: Id) -> Result<()> {
        self.run(move |db| {
            let review = db.summary(id)?;
            if review.status == Status::Pending {
                return Err(Error::Invalid("Only history entries can be removed".into()));
            }
            let revisions = (1..=review.latest_revision)
                .map(|n| db.revision(id, n))
                .collect::<Result<Vec<_>>>()?;
            db.sql.execute(
                "INSERT INTO removed VALUES(?,?)",
                params![id, review.session],
            )?;
            // Keep the key reserved without retaining copies of removed content.
            db.sql.execute(
                "UPDATE calls SET input=NULL,result=NULL WHERE review=?",
                [id],
            )?;
            db.sql.execute("DELETE FROM reviews WHERE id=?", [id])?;
            db.kind(&review.kind)?
                .cleanup(&review.scope, id, &revisions)?;
            db.changed.set(true);
            Ok(())
        })
        .await
    }
}

fn validate_items(items: &[Item]) -> Result<()> {
    let mut ids = BTreeSet::new();
    if items
        .iter()
        .any(|i| i.id.trim().is_empty() || !ids.insert(&i.id))
    {
        return Err(Error::Invalid("Each item needs a unique id".into()));
    }
    Ok(())
}

impl Db {
    fn apply_policy(&self, id: Id, mode: Mode, p: &Prepared) -> Result<Mode> {
        if p.require_blocking && mode == Mode::NonBlocking {
            self.sql
                .execute("UPDATE reviews SET blocking=1 WHERE id=?", [id])?;
            Ok(Mode::Blocking)
        } else {
            Ok(mode)
        }
    }

    fn save(&self, id: Id, p: Prepared, mut revision: Revision) -> Result<Revision> {
        validate_items(&p.items)?;
        revision.payload = p.payload;
        revision.rules = p.rules;
        revision.warnings = p.warnings;
        revision.items = p.items;
        revision.changed = p.changed;
        self.sql.execute(
            "INSERT INTO revisions VALUES(?,?,?,?,?)",
            params![
                id,
                revision.number,
                json!(revision),
                p.identity,
                p.require_read
            ],
        )?;
        Ok(revision)
    }

    pub(super) fn revision(&self, id: Id, n: u32) -> Result<Revision> {
        let doc = self
            .sql
            .query_row(
                "SELECT document FROM revisions WHERE review=? AND number=?",
                params![id, n],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing("revision"))?;
        Ok(from_value(doc)?)
    }

    fn checks(&self, id: Id, n: u32) -> Result<BTreeMap<String, CheckOff>> {
        let mut stmt = self
            .sql
            .prepare("SELECT item,at,carried FROM checks WHERE review=? AND revision=?")?;
        Ok(stmt
            .query_map(params![id, n], |r| {
                Ok((
                    r.get(0)?,
                    CheckOff {
                        at: r.get(1)?,
                        carried: r.get(2)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn answer(&self, id: Id, n: u32) -> Result<Option<Response>> {
        let value = self
            .sql
            .query_row(
                "SELECT answer FROM responses WHERE review=? AND revision=? AND state='delivered'",
                params![id, n],
                |r| r.get(0),
            )
            .optional()?;
        Ok(value.map(from_value).transpose()?)
    }

    pub(super) fn deliver(&self, id: Id) -> Result<()> {
        let Some(answer) = self
            .sql
            .query_row("UPDATE responses SET state='delivered',due=NULL WHERE review=? AND state='held' RETURNING answer", [id], |r| r.get::<_, Value>(0))
            .optional()?
        else {
            return Ok(());
        };
        self.publish(id)?;
        self.sql.execute(
            "UPDATE reviews SET updated=? WHERE id=? AND latest=?",
            params![self.now, id, answer["revision"]],
        )?;
        self.event(id, "human", "response.set", answer)
    }

    pub(super) fn active(&self, id: Id) -> Result<Summary> {
        let review = self.summary(id)?;
        if matches!(review.status, Status::Closed | Status::Withdrawn) {
            Err(Error::Ended)
        } else {
            Ok(review)
        }
    }

    pub(super) fn summary(&self, id: Id) -> Result<Summary> {
        let (scope, kind, agent, session, follows, blocking, n, ended, updated) = self
            .sql
            .query_row("SELECT scope,kind,agent,session,follows,blocking,latest,ended,updated FROM reviews WHERE id=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get::<_, bool>(5)?, r.get(6)?, r.get::<_, Option<String>>(7)?, r.get(8)?))
            })
            .optional()?
            .ok_or(Error::Missing("review"))?;
        let response = self.answer(id, n)?;
        let status = match ended.as_deref() {
            Some("withdrawn") => Status::Withdrawn,
            Some(_) => Status::Closed,
            None if response.is_some() => Status::Responded,
            None => Status::Pending,
        };
        let revision = self.revision(id, n)?;
        let checks = self.checks(id, n)?;
        let (open_threads, open_must_fix) = self.sql.query_row(
            "SELECT count(*),count(*) FILTER (WHERE intent=?) FROM threads t WHERE review=? AND state=?
             AND EXISTS(SELECT 1 FROM comments WHERE thread=t.id AND NOT draft)",
            params![json!(Intent::MustFix), id, json!(State::Open)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Summary {
            id,
            scope,
            kind,
            title: revision.title,
            agent,
            session,
            follows,
            mode: if blocking {
                Mode::Blocking
            } else {
                Mode::NonBlocking
            },
            status,
            latest_revision: n,
            response,
            read: checks.len(),
            unread: revision.items.len() - checks.len(),
            unread_unlisted: revision
                .items
                .iter()
                .filter(|i| i.priority == Priority::Unlisted && !checks.contains_key(&i.id))
                .count(),
            open_threads,
            open_must_fix,
            updated,
        })
    }

    fn entry(&self, id: Id) -> Result<Entry> {
        let review = self.summary(id)?;
        let (new_activity, hold_comments) = self.sql.query_row(
            "SELECT new_activity,hold_comments FROM reviews WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let held = self
            .sql
            .query_row(
                "SELECT answer,due FROM responses WHERE review=? AND state!='delivered'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .map(|(value, due)| from_value(value).map(|response| Held { response, due }))
            .transpose()?;
        Ok(Entry {
            review,
            new_activity,
            hold_comments,
            held,
        })
    }
}
