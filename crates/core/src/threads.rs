use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::ControlFlow::{Break, Continue},
};

enum CommentAnchor {
    Request(Value),
    Snapshot(Value, Box<Revision>),
    Quoted(Anchor),
}

enum Writer {
    Reader {
        assistant_drafted: bool,
        push: bool,
        call: Option<Call>,
    },
    Agent(Call),
}

impl Writer {
    fn call(&self) -> Option<&Call> {
        match self {
            Self::Reader { call, .. } => call.as_ref(),
            Self::Agent(call) => Some(call),
        }
    }
}

impl Store {
    pub async fn hold_comments(&self, id: Id, hold: bool) -> Result<()> {
        self.run(move |db| {
            db.active(id)?;
            db.sql.execute(
                "UPDATE reviews SET hold_comments=? WHERE id=?",
                params![hold, id],
            )?;
            db.changed.set(true);
            Ok(())
        })
        .await
    }

    pub async fn publish(&self, id: Id) -> Result<()> {
        self.run(move |db| {
            if db.summary(id)?.status == Status::Withdrawn {
                return Err(Conflict::Ended.into());
            }
            db.publish(id)
        })
        .await
    }

    pub async fn comment(
        &self,
        target: Target,
        anchor: Value,
        body: String,
        assistant_drafted: bool,
        push: bool,
    ) -> Result<Id> {
        self.add_thread(
            target,
            CommentAnchor::Request(anchor),
            body,
            Writer::Reader {
                assistant_drafted,
                push,
                call: None,
            },
        )
        .await
    }

    /// Start a published discussion on the latest submission or on a saved
    /// exploration. Never resolve an agent's location against the live checkout.
    pub async fn start_thread(
        &self,
        session: String,
        key: Option<String>,
        target: Target,
        anchor: Value,
        body: String,
        snapshot: Option<Revision>,
    ) -> Result<Id> {
        let call = Call::new(
            session,
            "start_thread",
            key,
            &(
                &target,
                &anchor,
                &body,
                snapshot.as_ref().map(|r| &r.payload),
            ),
        )?;
        let anchor = match (&target, snapshot) {
            (Target::Review { .. }, None) => CommentAnchor::Request(anchor),
            (Target::Scope { .. }, Some(revision)) if !anchor.is_null() => {
                CommentAnchor::Snapshot(anchor, Box::new(revision))
            }
            _ => {
                return Err(Error::Invalid(
                    "Choose a review revision or a file in a saved exploration".into(),
                ));
            }
        };
        self.add_thread(target, anchor, body, Writer::Agent(call))
            .await
    }

    pub async fn repository_threads(&self, scope: String) -> Result<Vec<Thread>> {
        self.read(move |db| {
            let mut stmt = db
                .sql
                .prepare("SELECT id FROM threads WHERE scope=? AND review IS NULL ORDER BY id")?;
            let threads = stmt
                .query_map([scope], |row| row.get(0))?
                .map(|id| db.thread(id?, None, true))
                .collect::<Result<_>>()?;
            db.with_turns(threads)
        })
        .await
    }

    /// The viewer has already quoted the immutable bytes on the selected side. A page that
    /// was closed or reloaded before the answer repeats the key.
    pub async fn comment_on_snapshot(
        &self,
        key: Option<String>,
        target: Target,
        anchor: Anchor,
        body: String,
        push: bool,
    ) -> Result<Id> {
        let call = Call::with_caller(
            Caller::Owner,
            "comment",
            key,
            &(&target, &anchor, &body, push),
        )?;
        self.add_thread(
            target,
            CommentAnchor::Quoted(anchor),
            body,
            Writer::Reader {
                assistant_drafted: false,
                push,
                call: Some(call),
            },
        )
        .await
    }
    async fn add_thread(
        &self,
        target: Target,
        anchor: CommentAnchor,
        body: String,
        writer: Writer,
    ) -> Result<Id> {
        let push = matches!(writer, Writer::Reader { push: true, .. });
        if !push && body.trim().is_empty() {
            return Err(Error::Invalid("A comment needs a body".into()));
        }
        let plan = self
            .run(move |db| {
                if let Some(call) = writer.call()
                    && let Some(id) = call.replay(db)?
                {
                    return Ok(Break(id));
                }
                let (scope, kind, id, revisions) = match target {
                    Target::Review {
                        review: id,
                        revision: n,
                    } => {
                        let review = db.active(id)?;
                        // Readers can post an old draft. An agent must address the
                        // exact current revision, including after preparation below.
                        if matches!(writer, Writer::Agent(_)) && n != review.latest_revision {
                            return Err(Conflict::Superseded(n, review.latest_revision).into());
                        }
                        let mut revisions = vec![db.revision(id, n)?];
                        for number in n + 1..=review.latest_revision {
                            revisions.push(db.revision(id, number)?);
                        }
                        (review.scope, db.kind(&review.kind)?, Some(id), revisions)
                    }
                    Target::Scope { scope, kind } => (scope, db.kind(&kind)?, None, vec![]),
                    // A comment is about the code, and not about a list of it.
                    Target::List { .. } => return Err(Error::Missing(Missing::Review)),
                };
                Ok(Continue((writer, scope, kind, id, revisions)))
            })
            .await?;
        let (writer, scope, kind, id, revisions) = match plan {
            Break(id) => return Ok(id),
            Continue(plan) => plan,
        };
        let (scope, name, original, n, mapped) = blocking(move || {
            let mut original = match anchor {
                CommentAnchor::Request(data) => kind.anchor(&scope, revisions.first(), data)?,
                CommentAnchor::Snapshot(data, revision) => {
                    kind.anchor(&scope, Some(&revision), data)?
                }
                CommentAnchor::Quoted(quoted) => quoted,
            };
            if !push {
                if !original.data.is_null() {
                    original.source = None;
                }
            } else if original.quote.is_none() {
                return Err(Error::Invalid(
                    "Point at a line or select code to push".into(),
                ));
            }
            let mut mapped = vec![];
            if let Some(from) = revisions.first() {
                for to in revisions.iter().skip(1) {
                    mapped.push((to.number, kind.remap(&scope, from, to, &original)?));
                }
            }
            Ok((
                scope,
                kind.name().to_string(),
                original,
                revisions.first().map(|r| r.number),
                mapped,
            ))
        })
        .await?;
        self.run(move |db| {
            if let Some(call) = writer.call()
                && let Some(id) = call.replay(db)?
            {
                return Ok(id);
            }
            if let (Some(id), Some(n)) = (id, n) {
                let review = db.active(id)?;
                if review.latest_revision != mapped.last().map_or(n, |(n, _)| *n) {
                    return Err(Conflict::Stale(Box::new(review)).into());
                }
                db.bump_generation(id)?;
            }
            db.sql.execute(
                "INSERT INTO threads(scope,kind,review,revision,state,original)
                 VALUES(?,?,?,?,?,?)",
                params![scope, name, id, n, json!(State::Open), json!(original)],
            )?;
            let thread = db.sql.last_insert_rowid();
            for (number, anchor) in mapped {
                db.map_anchor(thread, number, anchor)?;
            }
            match writer {
                Writer::Reader {
                    assistant_drafted,
                    push,
                    call,
                } => {
                    db.add_comment(
                        thread,
                        Author::Human { assistant_drafted },
                        body,
                        !push && db.holding(id)?,
                        push,
                    )?;
                    match call {
                        Some(call) => call.save(db, id, thread),
                        None => Ok(thread),
                    }
                }
                Writer::Agent(call) => {
                    db.add_comment(thread, call.author(), body, false, false)?;
                    if let Some(id) = id {
                        db.mark_activity(id)?;
                    }
                    call.save(db, id, thread)
                }
            }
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
            db.add_comment(
                thread,
                Author::Human { assistant_drafted },
                body,
                draft,
                false,
            )
        })
        .await
    }

    /// Change a comment that nobody but the person has seen, or discard it without a
    /// body. The caller gives its text, which only its author knows, so that this
    /// says nothing about what is held.
    pub async fn edit_held(
        &self,
        review: Id,
        thread: Option<Id>,
        text: String,
        body: Option<String>,
    ) -> Result<()> {
        if body.as_ref().is_some_and(|b| b.trim().is_empty()) {
            return Err(Error::Invalid("A comment needs a body".into()));
        }
        self.run(move |db| {
            db.active(review)?;
            let mut stmt = db.sql.prepare(
                "SELECT c.id,c.thread,c.draft FROM comments c JOIN threads t ON t.id=c.thread
                 WHERE t.review=?1 AND (?2 IS NULL OR t.id=?2) AND c.body=?3
                 AND c.author->>'by'='human' ORDER BY c.draft DESC,c.id DESC",
            )?;
            let found = stmt
                .query_map(params![review, thread, text], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<rusqlite::Result<Vec<(Id, Id, bool)>>>()?;
            let (comment, thread) = match found[..] {
                [] => return Err(Error::Missing(Missing::HeldComment)),
                [(_, _, false), ..] => return Err(Conflict::Published.into()),
                [(_, one, _), (_, other, true), ..] if one != other => {
                    return Err(Conflict::SameText.into());
                }
                [(comment, thread, true), ..] => (comment, thread),
            };
            if let Some(body) = body {
                db.sql.execute(
                    "UPDATE comments SET body=?,at=? WHERE id=?",
                    params![body, db.now, comment],
                )?;
            } else {
                db.sql
                    .execute("DELETE FROM comments WHERE id=?", [comment])?;
                db.sql.execute(
                    "DELETE FROM threads WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM comments WHERE thread=?1)",
                    [thread],
                )?;
            }
            db.changed.set(true);
            Ok(())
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
                None,
            )
        })
        .await
    }

    pub async fn reply(
        &self,
        session: String,
        key: Option<String>,
        input: Reply,
    ) -> Result<Thread> {
        let call = Call::new(session, "reply_to_thread", key, &input)?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let session = call.agent_name();
            let id = input.thread;
            let t = db.thread(id, None, false)?;
            if let Some(review) = t.review {
                db.active(review)?;
            }
            t.available(session)?;
            if t.comments[0].push && input.body.is_some() && t.claimed_by.is_none() && !input.claim
            {
                return Err(Error::Invalid(
                    "Claim the push before or with your reply so only one listener answers".into(),
                ));
            }
            // A listener may have seen this push before another listener
            // answered and released its claim. A new question or Reopen can still follow.
            if input.claim
                && t.comments[0].push
                && matches!(t.comments.last().unwrap().by, Author::Agent { .. })
                && !db.with_turns(vec![t.clone()])?[0].person_last
            {
                return Err(Conflict::PushAnswered.into());
            }
            if input.release && (input.claim || input.state.is_some()) {
                return Err(Error::Invalid(
                    "Release a claim without claiming or changing the thread state".into(),
                ));
            }
            if input.claim && matches!(input.state, Some(State::Resolved | State::Open)) {
                return Err(Error::Invalid(
                    "Resolve or reopen without requesting a claim".into(),
                ));
            }
            if input.release || (input.claim && t.claimed_by.is_none()) {
                if t.state != State::Open {
                    return Err(Conflict::ThreadNotOpen(thread_id::format(id)).into());
                }
                if input.release && t.claimed_by.is_none() {
                    return Err(Conflict::Unclaimed.into());
                }
                let owner = input.claim.then_some(session);
                let expires = owner.map(|_| db.now + i64::from(db.settings.claim_ms));
                db.sql.execute(
                    "UPDATE threads SET claimed_by=?,expires=? WHERE id=?",
                    params![owner, expires, id],
                )?;
                // Once it gives the push back, it does not have it. Others still do.
                db.sql.execute(
                    "DELETE FROM receivers WHERE thread=? AND session=?",
                    params![id, session],
                )?;
                db.thread_event(
                    id,
                    &call.actor(),
                    "thread.claimed",
                    json!({"thread":thread_id::format(id),"claimed_by":owner}),
                )?;
            }
            let response = input.body.is_some() || input.state.is_some();
            if let Some(body) = input.body {
                db.add_comment(id, call.author(), body, false, false)?;
            }
            if let Some(state) = input.state {
                if matches!(state, State::Addressed | State::Declined) && t.state != State::Open {
                    return Err(Conflict::ThreadNotOpen(thread_id::format(id)).into());
                }
                db.transition(&t, state, None, &call.actor(), None)?;
            }
            if response && let Some(review) = t.review {
                db.mark_activity(review)?;
            }
            call.save(db, t.review, db.thread(id, None, false)?)
        })
        .await
    }

    pub async fn thread_scope(&self, id: Id) -> Result<String> {
        self.run(move |db| {
            db.sql
                .query_row("SELECT scope FROM threads WHERE id=?", [id], |r| r.get(0))
                .optional()?
                .ok_or(Error::Missing(Missing::Thread))
        })
        .await
    }

    pub async fn threads(&self, review: Id) -> Result<Vec<Thread>> {
        self.run(move |db| db.review_threads(review, db.summary(review)?.latest_revision, false))
            .await
    }

    /// Read the available discussions and their review summaries together. A
    /// reopen between separate reads could return a thread with a stale count.
    pub async fn list_open(
        &self,
        scope: String,
        session: String,
    ) -> Result<(Vec<Summary>, Vec<Thread>)> {
        self.run(move |db| {
            let threads = db.open_threads(&scope, &session)?;
            let ids: BTreeSet<_> = threads.iter().filter_map(|t| t.review).collect();
            let mut reviews = ids
                .into_iter()
                .map(|id| db.summary(id))
                .collect::<Result<Vec<_>>>()?;
            reviews.sort_unstable_by_key(|r| std::cmp::Reverse((r.updated, r.id)));
            Ok((reviews, threads))
        })
        .await
    }

    /// Discover work in the scope, including threads with no review.
    pub async fn open_threads(&self, scope: String, session: String) -> Result<Vec<Thread>> {
        self.run(move |db| db.open_threads(&scope, &session)).await
    }
}

impl Thread {
    // Called on the published discussion. A state change or a claim
    // without a message does not answer the reader.
    pub(super) fn answered(&self) -> bool {
        self.comments
            .iter()
            .any(|c| matches!(c.by, Author::Agent { .. }))
    }

    pub(super) fn available(&self, session: &str) -> Result<()> {
        if let Some(owner) = &self.claimed_by
            && owner != session
        {
            return Err(Error::Claimed(owner.clone()));
        }
        Ok(())
    }
}

impl Db {
    /// An agent's wait returns these pushes. Another agent can have claimed one.
    pub(super) fn received(&self, pushes: &[Id], session: &str) -> Result<()> {
        for id in pushes {
            let new = self.sql.execute(
                "INSERT OR IGNORE INTO receivers
                 SELECT id,?2 FROM threads WHERE id=?1 AND claimed_by IS NOT ?2",
                params![id, session],
            )?;
            if new > 0 {
                self.changed.set(true);
            }
        }
        Ok(())
    }

    fn mark_activity(&self, review: Id) -> Result<()> {
        self.sql.execute(
            "UPDATE reviews SET new_activity=1 WHERE id=? AND EXISTS(
                SELECT 1 FROM responses WHERE review=? AND revision=reviews.latest)",
            params![review, review],
        )?;
        Ok(())
    }

    fn open_threads(&self, scope: &str, session: &str) -> Result<Vec<Thread>> {
        self.available_threads(Some(scope), session)?
            .into_iter()
            .map(|(id, _)| self.thread(id, None, false))
            .collect()
    }

    /// Standalone threads belong only to the single-repository view.
    pub(super) fn available_threads(
        &self,
        scope: Option<&str>,
        session: &str,
    ) -> Result<Vec<(Id, Option<Id>)>> {
        let mut stmt = self.sql.prepare(
            "SELECT id, review FROM threads t
             WHERE (scope=?1 OR (?1 IS NULL AND review IS NOT NULL)) AND state=?2
             AND (claimed_by IS NULL OR claimed_by=?3)
             AND NOT EXISTS(SELECT 1 FROM reviews WHERE id=t.review AND ended IS NOT NULL)
             AND EXISTS(SELECT 1 FROM comments WHERE thread=t.id AND NOT draft)
             ORDER BY id",
        )?;
        Ok(stmt
            .query_map(params![scope, json!(State::Open), session], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn holding(&self, id: Option<Id>) -> Result<bool> {
        let Some(id) = id else { return Ok(false) };
        self.active(id)?;
        Ok(self
            .sql
            .query_row("SELECT hold_comments FROM reviews WHERE id=?", [id], |r| {
                r.get(0)
            })?)
    }
}

impl Reader {
    pub(super) fn review_threads(&self, id: Id, n: u32, human: bool) -> Result<Vec<Thread>> {
        let mut stmt = self.sql.prepare(
            "SELECT id FROM threads t WHERE review=? AND revision<=?
            AND (? OR EXISTS(SELECT 1 FROM comments WHERE thread=t.id AND NOT draft)) ORDER BY id",
        )?;
        stmt.query_map(params![id, n, human], |r| r.get(0))?
            .map(|row| self.thread(row?, Some(n), human))
            .collect()
    }

    // For the threads of one review or repository. The log has the order: a comment
    // that was held keeps the time it was written at.
    pub(super) fn with_turns(&self, mut threads: Vec<Thread>) -> Result<Vec<Thread>> {
        let Some(Thread { review, scope, .. }) = threads.first() else {
            return Ok(threads);
        };
        let mut stmt = self.sql.prepare(
            "SELECT data->>'thread',actor='human',max(seq) FROM events
            WHERE review IS ? AND scope=? AND name IN ('comment.added','thread.state_changed')
            GROUP BY 1",
        )?;
        let last = stmt
            .query_map(params![review, scope], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<BTreeMap<String, bool>>>()?;
        for t in &mut threads {
            t.person_last = last.get(&thread_id::format(t.id)) == Some(&true);
        }
        Ok(threads)
    }

    pub(super) fn thread(&self, id: Id, n: Option<u32>, human: bool) -> Result<Thread> {
        let (scope, review, revision, legacy_intent, state, addressed_in, claimed_by, original, mapped, kind, state_session, received_by) = self
            .sql
            .query_row(
                "SELECT t.scope,t.review,t.revision,t.legacy_intent,t.state,t.addressed_in,t.claimed_by,t.original,a.mapped,t.kind,t.state_session,
                (SELECT session FROM receivers WHERE thread=t.id ORDER BY rowid DESC LIMIT 1)
             FROM threads t LEFT JOIN reviews r ON r.id=t.review
             LEFT JOIN anchors a ON a.thread=t.id AND a.revision=coalesce(?,r.latest)
             WHERE t.id=?",
                params![n, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, Option<Value>>(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get::<_, Option<Value>>(8)?, r.get(9)?, r.get(10)?, r.get::<_, Option<String>>(11)?)),
            )
            .optional()?
            .ok_or(Error::Missing(Missing::Thread))?;
        let mut stmt = self.sql.prepare("SELECT author,body,at,draft,push FROM comments WHERE thread=? AND (? OR NOT draft) ORDER BY id")?;
        let mut rows = stmt.query(params![id, human])?;
        let mut comments = vec![];
        while let Some(r) = rows.next()? {
            comments.push(Comment {
                by: from_value(r.get(0)?)?,
                body: r.get(1)?,
                at: r.get(2)?,
                draft: r.get(3)?,
                push: r.get(4)?,
            });
        }
        if comments.is_empty() {
            return Err(Error::Missing(Missing::Thread));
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
            legacy_intent: legacy_intent.map(from_value).transpose()?,
            state: from_value(state)?,
            state_session,
            person_last: false,
            addressed_in,
            claimed_by,
            received_by: received_by.filter(|_| human),
            original,
            anchor,
            outdated,
            comments,
        })
    }
}

impl Db {
    fn map_anchor(&self, id: Id, n: u32, mapped: Option<Anchor>) -> Result<()> {
        self.sql.execute(
            "INSERT INTO anchors VALUES(?,?,?)",
            params![id, n, serde_json::to_string(&mapped)?],
        )?;
        Ok(())
    }

    fn check_addresses(&self, review: Id, addresses: &[Id], session: &str) -> Result<()> {
        let mut seen = BTreeSet::new();
        for &id in addresses {
            if !seen.insert(id) {
                return Err(Error::Invalid("Duplicate addressed thread".into()));
            }
            let thread = self.thread(id, None, false)?;
            if thread.review != Some(review) {
                return Err(Error::Missing(Missing::ReviewThread));
            }
            if !matches!(thread.state, State::Open | State::Addressed) {
                return Err(Conflict::ThreadNotOpen(thread_id::format(id)).into());
            }
            thread.available(session)?;
        }
        Ok(())
    }

    pub(super) fn remap_inputs(
        &self,
        review: &Summary,
        addresses: &[Id],
        session: &str,
    ) -> Result<Vec<(Id, Arc<Revision>, Anchor)>> {
        self.check_addresses(review.id, addresses, session)?;
        let mut revisions = BTreeMap::new();
        let mut stmt = self
            .sql
            .prepare("SELECT id,revision,original FROM threads WHERE review=? ORDER BY id")?;
        let mut rows = stmt.query([review.id])?;
        let mut inputs = vec![];
        while let Some(row) = rows.next()? {
            let n = row.get(1)?;
            if let std::collections::btree_map::Entry::Vacant(e) = revisions.entry(n) {
                e.insert(Arc::new(self.revision(review.id, n)?));
            }
            inputs.push((row.get(0)?, revisions[&n].clone(), from_value(row.get(2)?)?));
        }
        Ok(inputs)
    }

    pub(super) fn move_threads(
        &self,
        review: &Summary,
        number: u32,
        session: &str,
        addresses: &[Id],
        mapped: BTreeMap<Id, Option<Anchor>>,
    ) -> Result<()> {
        self.check_addresses(review.id, addresses, session)?;
        for (id, anchor) in mapped {
            let mut thread = self.thread(id, Some(review.latest_revision), true)?;
            let changed = anchor.is_none();
            self.map_anchor(id, number, anchor)?;
            if addresses.contains(&id) {
                self.transition(
                    &thread,
                    State::Addressed,
                    Some(number),
                    &format!("agent:{session}"),
                    None,
                )?;
                thread.state = State::Addressed;
                thread.addressed_in = Some(number);
            }
            if self.settings.auto_resolve
                && changed
                && !thread.outdated
                && thread.state == State::Addressed
            {
                self.transition(
                    &thread,
                    State::Resolved,
                    thread.addressed_in,
                    "system",
                    Some(session),
                )?;
            }
        }
        Ok(())
    }

    fn transition(
        &self,
        t: &Thread,
        state: State,
        revision: Option<u32>,
        by: &str,
        cause: Option<&str>,
    ) -> Result<()> {
        // An addressed thread can be addressed again, in a later revision.
        if state == t.state && revision.is_none() {
            return Err(Conflict::Unchanged.into());
        }
        let addressed_in = if state == State::Resolved {
            revision.or(t.addressed_in)
        } else {
            revision
        };
        self.sql.execute(
            "UPDATE threads SET state=?,state_session=?,addressed_in=?,claimed_by=NULL,expires=NULL WHERE id=?",
            params![json!(state), by.strip_prefix("agent:"), addressed_in, t.id],
        )?;
        let mut data = json!({"thread":thread_id::format(t.id),"state":state,"revision":revision});
        if let Some(session) = cause {
            data["cause"] = json!(session);
        }
        self.thread_event(t.id, by, "thread.state_changed", data)
    }

    pub(super) fn expire_claims(&self) -> Result<()> {
        if self.settings.claim_ms > 0 {
            self.sql.execute("UPDATE threads SET expires=? WHERE expires<=? AND claimed_by IN (SELECT session FROM waiting)",
                params![self.now + i64::from(self.settings.claim_ms), self.now])?;
        }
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
                json!({"thread":thread_id::format(id),"claimed_by":null}),
            )?;
        }
        Ok(())
    }

    fn add_comment(&self, id: Id, by: Author, body: String, draft: bool, push: bool) -> Result<()> {
        if !push && body.trim().is_empty() {
            return Err(Error::Invalid("A comment needs a body".into()));
        }
        self.sql.execute(
            "INSERT INTO comments(thread,author,body,at,draft,push) VALUES(?,?,?,?,?,?)",
            params![id, json!(by), body, self.now, draft, push],
        )?;
        if draft {
            self.changed.set(true);
        } else {
            self.announce(id, self.sql.last_insert_rowid(), false)?;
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
            self.announce(thread, comment, true)?;
        }
        Ok(())
    }

    fn announce(&self, id: Id, comment: Id, held: bool) -> Result<()> {
        let (author, body, at, push) = self.sql.query_row(
            "SELECT author,body,at,push FROM comments WHERE id=?",
            [comment],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let comment = Comment {
            by: from_value(author)?,
            body,
            at,
            draft: false,
            push,
        };
        let by = match &comment.by {
            Author::Human { .. } => "human".to_string(),
            Author::Agent { session } => format!("agent:{session}"),
        };
        let first: bool = self.sql.query_row(
            "SELECT count(*)=1 FROM comments WHERE thread=? AND NOT draft",
            [id],
            |r| r.get(0),
        )?;
        if first {
            self.thread_event(
                id,
                &by,
                "thread.created",
                json!({"thread":self.thread(id,None,false)?}),
            )
        } else {
            self.thread_event(
                id,
                &by,
                "comment.added",
                json!({"thread":thread_id::format(id),"comment":comment}),
            )?;
            // An answer to an agent that closed the thread is work again. So is one to a
            // resolved thread, or nobody who lists the open ones would see it. But one that
            // the person resolved after writing a held comment stays closed.
            let t = self.thread(id, None, false)?;
            let open = by == "human" && t.state != State::Open;
            if open && !(held && self.resolved_since(&t, at)?) {
                self.transition(&t, State::Open, None, &by, None)?;
            }
            Ok(())
        }
    }

    // Whether the last thing that the person did to the state is Resolve, after this time.
    fn resolved_since(&self, t: &Thread, at: Time) -> Result<bool> {
        let last = self
            .sql
            .query_row(
                "SELECT data->>'state'='resolved' AND at>? FROM events
                WHERE review IS ? AND scope=? AND name='thread.state_changed' AND actor='human'
                AND data->>'thread'=? ORDER BY seq DESC LIMIT 1",
                params![at, t.review, t.scope, thread_id::format(t.id)],
                |r| r.get(0),
            )
            .optional()?;
        Ok(last.unwrap_or(false))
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
