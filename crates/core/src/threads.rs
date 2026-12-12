use super::*;

impl Store {
    pub async fn hold_comments(&self, id: Id, hold: bool) -> Result<()> {
        self.run(move |db| {
            db.active(id)?;
            db.sql.execute(
                "UPDATE reviews SET hold_comments=? WHERE id=?",
                params![hold, id],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn publish(&self, id: Id) -> Result<()> {
        self.run(move |db| {
            if db.summary(id)?.status == Status::Withdrawn {
                return Err(Error::Ended);
            }
            db.publish(id)
        })
        .await
    }

    pub async fn comment(
        &self,
        target: Target,
        anchor: Value,
        intent: Intent,
        body: String,
        assistant_drafted: bool,
    ) -> Result<Id> {
        self.run(move |db| {
            let (scope, kind, id, n, revision) = match target {
                Target::Review(id, n) => {
                    let review = db.active(id)?;
                    (review.scope, review.kind, Some(id), Some(n), Some(db.revision(id, n)?))
                }
                Target::Scope { scope, kind } => (scope, kind, None, None, None),
            };
            let original = db.kind(&kind)?.anchor(&scope, revision.as_ref(), anchor)?;
            db.sql.execute(
                "INSERT INTO threads(scope,kind,review,revision,intent,state,original) VALUES(?,?,?,?,?,?,?)",
                params![scope, kind, id, n, json!(intent), json!(State::Open), json!(original)],
            )?;
            let thread = db.sql.last_insert_rowid();
            if let (Some(id), Some(from)) = (id, revision) {
                for number in from.number + 1..=db.summary(id)?.latest_revision {
                    let mapped = db.kind(&kind)?.remap(&scope, &from, &db.revision(id, number)?, &original)?;
                    db.map_anchor(thread, number, mapped)?;
                }
            }
            db.add_comment(thread, Author::Human { assistant_drafted }, body, db.holding(id)?)?;
            Ok(thread)
        })
        .await
    }

    pub async fn human_reply(
        &self,
        thread: Id,
        body: String,
        assistant_drafted: bool,
    ) -> Result<()> {
        self.run(move |db| {
            let t = db.thread(thread, None, true)?;
            let draft = db.holding(t.review)? || t.comments.iter().all(|c| c.draft);
            db.add_comment(thread, Author::Human { assistant_drafted }, body, draft)
        })
        .await
    }

    pub async fn resolve(&self, thread: Id, resolved: bool) -> Result<()> {
        self.run(move |db| {
            let t = db.thread(thread, None, false)?;
            db.transition(
                &t,
                if resolved {
                    State::Resolved
                } else {
                    State::Open
                },
                None,
                "human",
            )
        })
        .await
    }

    pub async fn reply(&self, session: String, key: String, input: Reply) -> Result<Thread> {
        self.keyed(session, "reply_to_thread", key, input, |t: &Thread| t.review, |db, session, input| {
            let id = input.thread;
            let t = db.thread(id, None, false)?;
            t.available(session)?;
            if input.claim && t.claimed_by.is_none() {
                if t.state != State::Open {
                    return Err(Error::Invalid("Only open threads can be claimed".into()));
                }
                db.sql.execute("UPDATE threads SET claimed_by=?,expires=? WHERE id=?", params![session, db.now + i64::from(db.settings.claim_ms), id])?;
                db.thread_event(id, session, "thread.claimed", json!({"thread":id,"claimed_by":session}))?;
            }
            if let Some(body) = input.body {
                db.add_comment(id, Author::Agent { session: session.into() }, body, false)?;
                if let Some(review) = t.review {
                    db.sql.execute(
                        "UPDATE reviews SET new_activity=1 WHERE id=? AND
                        (ended IS NOT NULL OR EXISTS(SELECT 1 FROM responses WHERE review=? AND revision=reviews.latest))",
                        params![review, review],
                    )?;
                }
            }
            if let Some(state) = input.state {
                if !matches!(state, State::Addressed | State::Declined) || t.state != State::Open {
                    return Err(Error::Invalid("Agents can address or decline an open thread".into()));
                }
                db.transition(&t, state, None, session)?;
            }
            db.thread(id, None, false)
        })
        .await
    }

    pub async fn threads(&self, review: Id) -> Result<Vec<Thread>> {
        self.run(move |db| db.review_threads(review, db.summary(review)?.latest_revision, false))
            .await
    }

    /// Discover work in the scope, including threads with no review.
    pub async fn open_threads(&self, scope: String, session: String) -> Result<Vec<Thread>> {
        self.run(move |db| {
            let mut stmt = db.sql.prepare(
                "SELECT id FROM threads t WHERE scope=? AND state=?
                AND (claimed_by IS NULL OR claimed_by=?) AND EXISTS(SELECT 1 FROM comments WHERE thread=t.id AND NOT draft)
                ORDER BY id",
            )?;
            stmt.query_map(params![scope, json!(State::Open), session], |r| r.get(0))?.map(|id| db.thread(id?, None, false)).collect()
        })
        .await
    }
}

impl Thread {
    fn available(&self, session: &str) -> Result<()> {
        if let Some(owner) = &self.claimed_by
            && owner != session
        {
            return Err(Error::Claimed(owner.clone()));
        }
        Ok(())
    }
}

impl Db {
    fn holding(&self, id: Option<Id>) -> Result<bool> {
        let Some(id) = id else { return Ok(false) };
        self.active(id)?;
        Ok(self
            .sql
            .query_row("SELECT hold_comments FROM reviews WHERE id=?", [id], |r| {
                r.get(0)
            })?)
    }

    pub(super) fn review_threads(&self, id: Id, n: u32, human: bool) -> Result<Vec<Thread>> {
        let mut stmt = self.sql.prepare(
            "SELECT id FROM threads t WHERE review=? AND revision<=?
            AND (? OR EXISTS(SELECT 1 FROM comments WHERE thread=t.id AND NOT draft)) ORDER BY id",
        )?;
        stmt.query_map(params![id, n, human], |r| r.get(0))?
            .map(|row| self.thread(row?, Some(n), human))
            .collect()
    }

    fn thread(&self, id: Id, n: Option<u32>, human: bool) -> Result<Thread> {
        let (scope, review, revision, intent, state, addressed_in, claimed_by, original, mapped, kind) = self
            .sql
            .query_row(
                "SELECT t.scope,t.review,t.revision,t.intent,t.state,t.addressed_in,t.claimed_by,t.original,a.mapped,t.kind
             FROM threads t LEFT JOIN reviews r ON r.id=t.review
             LEFT JOIN anchors a ON a.thread=t.id AND a.revision=coalesce(?,r.latest) WHERE t.id=?",
                params![n, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get::<_, Option<Value>>(8)?, r.get(9)?)),
            )
            .optional()?
            .ok_or(Error::Missing("thread"))?;
        let mut stmt = self.sql.prepare("SELECT author,body,at,draft FROM comments WHERE thread=? AND (? OR NOT draft) ORDER BY id")?;
        let mut rows = stmt.query(params![id, human])?;
        let mut comments = vec![];
        while let Some(r) = rows.next()? {
            comments.push(Comment {
                by: from_value(r.get(0)?)?,
                body: r.get(1)?,
                at: r.get(2)?,
                draft: r.get(3)?,
            });
        }
        if comments.is_empty() {
            return Err(Error::Missing("thread"));
        }
        let original: Anchor = from_value(original)?;
        let outdated = mapped == Some(Value::Null);
        let anchor = match mapped {
            None | Some(Value::Null) => original.clone(),
            Some(other) => from_value(other)?,
        };
        Ok(Thread {
            id,
            kind,
            scope,
            review,
            revision,
            intent: from_value(intent)?,
            state: from_value(state)?,
            addressed_in,
            claimed_by,
            original,
            anchor,
            outdated,
            comments,
        })
    }

    fn map_anchor(&self, id: Id, n: u32, mapped: Option<Anchor>) -> Result<()> {
        self.sql.execute(
            "INSERT INTO anchors VALUES(?,?,?)",
            params![id, n, serde_json::to_string(&mapped)?],
        )?;
        Ok(())
    }

    pub(super) fn move_threads(
        &self,
        review: &Summary,
        to: &Revision,
        session: &str,
        addresses: &[Id],
    ) -> Result<()> {
        let kind = self.kind(&review.kind)?;
        let mut outstanding = addresses.to_vec();
        for mut thread in self.review_threads(review.id, review.latest_revision, true)? {
            let from = self.revision(
                review.id,
                thread.revision.ok_or(Error::Missing("revision"))?,
            )?;
            let mapped = kind.remap(&review.scope, &from, to, &thread.original)?;
            let changed = mapped.is_none();
            self.map_anchor(thread.id, to.number, mapped)?;
            if let Some(index) = outstanding.iter().position(|&id| id == thread.id) {
                if thread.comments.iter().all(|c| c.draft) || thread.state != State::Open {
                    return Err(Error::Missing("open thread"));
                }
                thread.available(session)?;
                self.transition(&thread, State::Addressed, Some(to.number), session)?;
                thread.state = State::Addressed;
                thread.addressed_in = Some(to.number);
                outstanding.swap_remove(index);
            }
            if self.settings.auto_resolve
                && changed
                && !thread.outdated
                && thread.state == State::Addressed
            {
                self.transition(&thread, State::Resolved, thread.addressed_in, "system")?;
            }
        }
        if !outstanding.is_empty() {
            return Err(Error::Missing("open thread in this review"));
        }
        Ok(())
    }

    fn transition(&self, t: &Thread, state: State, revision: Option<u32>, by: &str) -> Result<()> {
        if state == t.state {
            return Err(Error::Invalid("Thread already in that state".into()));
        }
        let addressed_in = if state == State::Resolved {
            revision.or(t.addressed_in)
        } else {
            revision
        };
        self.sql.execute(
            "UPDATE threads SET state=?,addressed_in=?,claimed_by=NULL,expires=NULL WHERE id=?",
            params![json!(state), addressed_in, t.id],
        )?;
        self.thread_event(
            t.id,
            by,
            "thread.state_changed",
            json!({"thread":t.id,"state":state,"revision":revision}),
        )
    }

    pub(super) fn expire_claims(&self) -> Result<()> {
        let mut stmt = self.sql.prepare_cached(
            "UPDATE threads SET claimed_by=NULL,expires=NULL WHERE expires<=? RETURNING id",
        )?;
        let ids = stmt
            .query_map([self.now], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<Id>>>()?;
        for id in ids {
            self.thread_event(
                id,
                "system",
                "thread.claimed",
                json!({"thread":id,"claimed_by":null}),
            )?;
        }
        Ok(())
    }

    fn add_comment(&self, id: Id, by: Author, body: String, draft: bool) -> Result<()> {
        if body.trim().is_empty() {
            return Err(Error::Invalid("A comment needs a body".into()));
        }
        self.sql.execute(
            "INSERT INTO comments(thread,author,body,at,draft) VALUES(?,?,?,?,?)",
            params![id, json!(by), body, self.now, draft],
        )?;
        if !draft {
            self.announce(id, self.sql.last_insert_rowid())?;
        }
        Ok(())
    }

    pub(super) fn publish(&self, id: Id) -> Result<()> {
        let mut stmt = self.sql.prepare(
            "SELECT c.id,c.thread FROM comments c JOIN threads t ON t.id=c.thread
            WHERE t.review=? AND c.draft ORDER BY c.id",
        )?;
        let drafts = stmt
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(Id, Id)>>>()?;
        for (comment, thread) in drafts {
            self.sql
                .execute("UPDATE comments SET draft=0 WHERE id=?", [comment])?;
            self.announce(thread, comment)?;
        }
        Ok(())
    }

    fn announce(&self, id: Id, comment: Id) -> Result<()> {
        let (author, body, at) = self.sql.query_row(
            "SELECT author,body,at FROM comments WHERE id=?",
            [comment],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let comment = Comment {
            by: from_value(author)?,
            body,
            at,
            draft: false,
        };
        let by = match &comment.by {
            Author::Human { .. } => "human",
            Author::Agent { session } => session,
        };
        let first: bool = self.sql.query_row(
            "SELECT count(*)=1 FROM comments WHERE thread=? AND NOT draft",
            [id],
            |r| r.get(0),
        )?;
        if first {
            self.thread_event(
                id,
                by,
                "thread.created",
                json!({"thread":self.thread(id,None,false)?}),
            )
        } else {
            self.thread_event(
                id,
                by,
                "comment.added",
                json!({"thread":id,"comment":comment}),
            )
        }
    }

    fn thread_event(&self, id: Id, by: &str, name: &str, data: Value) -> Result<()> {
        self.sql.execute(
            "INSERT INTO events(scope,review,kind,actor,at,name,data)
            SELECT scope,review,kind,?,?,?,? FROM threads WHERE id=?",
            params![by, self.now, name, data, id],
        )?;
        self.changed.set(true);
        Ok(())
    }
}
