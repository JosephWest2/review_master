use super::*;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::ControlFlow::{Break, Continue},
};

/// A revision can be amended in place, and a newly anchored thread also
/// changes the inputs to remapping. The revision number alone misses both.
struct Snapshot {
    review: Summary,
    revision: Revision,
    generation: i64,
    kind: Arc<dyn Kind>,
}

impl Snapshot {
    fn check(&self, db: &Db) -> Result<Summary> {
        let current = db.active(self.review.id)?;
        if current.latest_revision != self.revision.number
            || db.generation(current.id)? != self.generation
        {
            return Err(Conflict::Stale(Box::new(current)).into());
        }
        Ok(current)
    }
}

impl Submitted {
    fn check_author(&self, review: &Summary) -> Result<()> {
        let id = review_id::format(review.id);
        for (name, given, saved) in [
            ("agent", &self.agent, &review.agent),
            ("session", &self.session, &review.session),
        ] {
            if given.as_ref().is_some_and(|given| given != saved) {
                return Err(Error::Invalid(format!(
                    "{id} was submitted with {name} {saved:?}, which an amendment keeps. Give that or leave {name} out."
                )));
            }
        }
        if self.follows.is_some() && self.follows != review.follows {
            return Err(Error::Invalid(format!(
                "{id} does not follow that review, and an amendment cannot change it. Leave follows out."
            )));
        }
        Ok(())
    }

    fn check_subject(self, base: &Snapshot) -> Result<()> {
        let scope = &base.review.scope;
        if let Some(options) = self.options {
            let kind = base.kind.configured(scope)?;
            let sets = kind.as_ref().unwrap_or(&base.kind).options(scope);
            if sets.resolve(base.review.mode, Some(options))? != base.revision.options {
                return Err(Error::Invalid(
                    "The options differ from the answers this revision offers, which an amendment keeps. Leave options out, or offer other answers with submit_revision (rvw revise).".into(),
                ));
            }
        }
        if !self.payload.is_null() {
            base.kind.describes(scope, &base.revision, self.payload)?;
        }
        Ok(())
    }
}

impl Store {
    pub async fn submit(
        &self,
        session: String,
        key: Option<String>,
        input: Submission,
    ) -> Result<Receipt> {
        self.submit_with_mode(session, key, input, false).await
    }

    pub async fn submit_with_mode(
        &self,
        session: String,
        key: Option<String>,
        input: Submission,
        use_default: bool,
    ) -> Result<Receipt> {
        let call = if use_default {
            Call::new(session, "submit_review", key, &(&input, "default"))?
        } else {
            Call::new(session, "submit_review", key, &input)?
        };
        let plan = self
            .run(move |db| {
                if let Some(result) = call.replay(db)? {
                    return Ok(Break(db.effects.replay(result)));
                }
                submitted_items(&input.items)?;
                if let Some(id) = input.follows {
                    db.summary(id)?;
                }
                let kind = db.kind(&input.kind)?;
                let id: Id = db.sql.query_row(
                    "UPDATE review_ids SET last_id=last_id+1 RETURNING last_id",
                    [],
                    |r| r.get(0),
                )?;
                Ok(Continue((id, call, kind, input)))
            })
            .await?;
        let (id, call, kind, input) = match plan {
            Break(result) => return result.finish().await,
            Continue(plan) => plan,
        };
        let (mode, mut revision, storage, warnings, input) = blocking(move || {
            let mut input = input;
            let kind = kind.configured(&input.scope)?.unwrap_or(kind);
            if use_default {
                input.mode = kind.default_mode();
            }
            let sets = kind.options(&input.scope);
            let options = sets.resolve(input.mode, input.options.clone())?;
            let prepared = kind.prepare(Prepare {
                scope: &input.scope,
                number: 1,
                payload: input.payload.take(),
                previous: None,
            })?;
            let mode = if prepared.require_blocking {
                Mode::Blocking
            } else {
                input.mode
            };
            let default_options = input.options.is_none();
            let options = if default_options && mode != input.mode {
                sets.resolve(mode, None)?
            } else {
                options
            };
            let mut revision = Revision {
                number: 1,
                repository_options: sets.repository_options(mode, input.options.as_ref()),
                title: std::mem::take(&mut input.title),
                why: std::mem::take(&mut input.why),
                summary: std::mem::take(&mut input.summary),
                options,
                default_options,
                payload: prepared.payload,
                rules: prepared.rules,
                blocking_required: Some(prepared.require_blocking),
                warnings: prepared.settings_warnings,
                ..Revision::default()
            };
            let mut items = std::mem::take(&mut input.items);
            let changes =
                kind.prepare_items(&input.scope, Some(&revision), ItemSource::New, &mut items)?;
            validate_items(&items)?;
            revision.items = items;
            revision.changed = changes.changed;
            let storage = Storage {
                identity: prepared.identity,
                require_read: prepared.require_read,
            };
            Ok((mode, revision, storage, changes.warnings, input))
        })
        .await?;
        self.dispatch(move |db| {
            let result = db.transaction(move |db| {
                if let Some(result) = call.replay(db)? {
                    return Ok(Break(result));
                }
                if let Some(id) = input.follows {
                    db.summary(id)?;
                }
                db.sql.execute(
                    "INSERT INTO reviews(id,scope,kind,agent,session,follows,blocking,latest,
                                     hold_comments,updated) VALUES(?,?,?,?,?,?,?,1,?,?)",
                    params![
                        id,
                        input.scope,
                        input.kind,
                        input.agent,
                        call.agent_name(),
                        input.follows,
                        mode == Mode::Blocking,
                        db.settings.hold_comments,
                        db.now
                    ],
                )?;
                attribute(&mut revision.items, &[], &call.author());
                db.insert_revision(id, &revision, &storage)?;
                revision.warnings.extend(warnings);
                db.event(
                    id,
                    &call.actor(),
                    "review.submitted",
                    json!({"revision":1,"mode":mode}),
                )?;
                call.save(
                    db,
                    Some(id),
                    Receipt {
                        review: id,
                        mode,
                        revision,
                        carried: vec![],
                    },
                )
                .map(Continue)
            })?;
            Ok(match result {
                Break(replay) => db.effects.replay(replay),
                Continue(saved) => db.pin_subject(saved),
            })
        })
        .await?
        .finish()
        .await
    }

    pub async fn revise(
        &self,
        session: String,
        key: Option<String>,
        input: RevisionInput,
    ) -> Result<Receipt> {
        let call = Call::new(session, "submit_revision", key, &input)?;
        let id = input.review;
        let plan = self
            .run(move |db| {
                if let Some(result) = call.replay(db)? {
                    return Ok(Break(db.effects.replay(result)));
                }
                if let Some(items) = &input.items {
                    submitted_items(items)?;
                }
                let base = db.snapshot(id)?;
                let threads = db.remap_inputs(&base.review, &input.addresses, call.agent_name())?;
                Ok(Continue((call, base, threads, input)))
            })
            .await?;
        let (call, base, threads, input) = match plan {
            Break(result) => return result.finish().await,
            Continue(plan) => plan,
        };
        let number = base.revision.number + 1;
        let replacement = input.items;
        let mut plan = blocking(move || {
            let mut base = base;
            let scope = &base.review.scope;
            if let Some(kind) = base.kind.configured(scope)? {
                base.kind = kind;
            }
            let sets = base.kind.options(scope);
            let options = match input.options.clone() {
                Some(o) => sets.resolve(base.review.mode, Some(o))?,
                None => base.revision.options.clone(),
            };
            let prepared = base.kind.prepare(Prepare {
                scope,
                number,
                payload: input.payload,
                previous: Some(&base.revision),
            })?;
            let mode = if prepared.require_blocking {
                Mode::Blocking
            } else {
                base.review.mode
            };
            let default_options = base.revision.default_options && input.options.is_none();
            let options = if default_options && mode != base.review.mode {
                sets.resolve(mode, None)?
            } else {
                options
            };
            let revision = Revision {
                number,
                repository_options: if input.options.is_some()
                    || (default_options && mode != base.review.mode)
                {
                    sets.repository_options(mode, input.options.as_ref())
                } else {
                    base.revision.repository_options
                },
                notes_why: input.why,
                notes: input.notes,
                payload: prepared.payload,
                rules: prepared.rules,
                blocking_required: Some(prepared.require_blocking),
                warnings: prepared.settings_warnings,
                options,
                default_options,
                title: base.revision.title.clone(),
                why: base.revision.why.clone(),
                summary: base.revision.summary.clone(),
                ..Revision::default()
            };
            let storage = Storage {
                identity: prepared.identity,
                require_read: prepared.require_read,
            };
            let mut mapped = BTreeMap::new();
            for (thread, from, original) in threads {
                mapped.insert(thread, base.kind.remap(scope, &from, &revision, &original)?);
            }
            Ok(RevisionPlan {
                base,
                storage,
                revision,
                mode,
                mapped,
                call,
                addresses: input.addresses,
                replacement,
                ranges_changed: BTreeSet::new(),
            })
        })
        .await?;

        loop {
            let warnings;
            (plan, warnings) = blocking(move || plan.prepare_list()).await?;
            let result = self
                .dispatch(
                    move |db| match db.transaction(|db| plan.commit(db, warnings))? {
                        RevisionCommit::Remap(updated) => Ok(Continue(updated)),
                        RevisionCommit::Saved(receipt) => Ok(Break(db.pin_subject(receipt))),
                        RevisionCommit::Replay(receipt) => Ok(Break(db.effects.replay(receipt))),
                    },
                )
                .await?;
            match result {
                Break(pin) => return pin.finish().await,
                Continue(updated) => {
                    plan = *updated;
                }
            }
        }
    }

    pub async fn amend(
        &self,
        session: String,
        key: Option<String>,
        input: Amendment,
    ) -> Result<Receipt> {
        self.amend_with(session, key, input, None).await
    }

    /// Amend from a whole submission. What it says beyond the amendment has to
    /// match the review, because nothing here can change it.
    pub async fn amend_with(
        &self,
        session: String,
        key: Option<String>,
        input: Amendment,
        submitted: Option<Submitted>,
    ) -> Result<Receipt> {
        let call = match &submitted {
            Some(submitted) => Call::new(session, "amend_review", key, &(&input, submitted))?,
            None => Call::new(session, "amend_review", key, &input)?,
        };
        self.amend_from(call, input, submitted, None).await
    }

    /// The reader can change whether the agent waits on the displayed revision.
    pub async fn mode(
        &self,
        browser: Option<Browser>,
        key: Option<String>,
        review: Id,
        revision: u32,
        mode: Mode,
    ) -> Result<()> {
        let input = Amendment {
            review,
            revision,
            mode: Some(mode),
            title: None,
            why: None,
            notes_why: None,
            summary: None,
            items: None,
        };
        let call = Call::with_caller(Caller::Owner, "amend_review", key, &input)?;
        self.amend_from(call, input, None, browser)
            .await
            .map(|_| ())
    }

    async fn amend_from(
        &self,
        call: Call,
        input: Amendment,
        submitted: Option<Submitted>,
        browser: Option<Browser>,
    ) -> Result<Receipt> {
        let id = input.review;
        let n = input.revision;
        let mode = input.mode;
        let plan = self
            .run(move |db| {
                if let Some(result) = call.replay(db)? {
                    return Ok(Break(result));
                }
                let base = db.snapshot(id)?;
                if base.review.latest_revision != n {
                    return Err(Conflict::Superseded(n, base.review.latest_revision).into());
                }
                db.check_amendment(&base.review, mode)?;
                if let Some(submitted) = &submitted {
                    submitted.check_author(&base.review)?;
                }
                if let Some(items) = &input.items {
                    submitted_items(items)?;
                }
                Ok(Continue((call, base, input, submitted)))
            })
            .await?;
        let (call, base, input, submitted) = match plan {
            Break(result) => return Ok(result),
            Continue(plan) => plan,
        };
        let (base, prepared) =
            if input.items.is_some() || mode == Some(Mode::NonBlocking) || submitted.is_some() {
                let author = call.author();
                blocking(move || {
                    if let Some(submitted) = submitted {
                        submitted.check_subject(&base)?;
                    }
                    if mode == Some(Mode::NonBlocking) {
                        let required = match base.revision.blocking_required {
                            Some(required) => required,
                            None => base
                                .kind
                                .legacy_requires_blocking(&base.review.scope, &base.revision)?,
                        };
                        if required {
                            return Err(Error::Precondition(Precondition::BlockingRequired));
                        }
                    }
                    let Some(mut items) = input.items else {
                        return Ok((base, None));
                    };
                    merge_reader_items(
                        base.kind.as_ref(),
                        &base.review.scope,
                        Some(&base.revision),
                        &mut items,
                        &reader_items(&base.revision.items),
                        ItemSource::Amendment(&base.revision.items),
                    )?;
                    let changes = base.kind.prepare_items(
                        &base.review.scope,
                        Some(&base.revision),
                        ItemSource::Amendment(&base.revision.items),
                        &mut items,
                    )?;
                    validate_items(&items)?;
                    attribute(&mut items, &base.revision.items, &author);
                    Ok((base, Some((items, changes))))
                })
                .await?
            } else {
                (base, None)
            };
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let review = base.check(db)?;
            db.check_amendment(&review, mode)?;
            let mut revision = db.revision(id, n)?;
            if prepared.is_some() && revision.items != base.revision.items {
                return Err(Conflict::Stale(Box::new(review)).into());
            }
            let mut fields = json!({"revision":n});
            if let Some(title) = input.title.filter(|t| *t != revision.title) {
                fields["title"] = json!(title);
                revision.title = title;
            }
            if let Some(why) = input.why.filter(|w| *w != revision.why) {
                fields["why"] = json!(why);
                revision.why = why;
            }
            if let Some(why) = input.notes_why.filter(|w| *w != revision.notes_why) {
                if n == 1 {
                    return Err(Error::Invalid(
                        "Revision 1 has no reason of its own. Give the reason for the change as why".into(),
                    ));
                }
                fields["notes_why"] = json!(why);
                revision.notes_why = why;
            }
            if let Some(summary) = input.summary.filter(|s| *s != revision.summary) {
                fields["summary"] = json!(summary);
                revision.summary = summary;
            }
            retain_resource_warnings(&mut revision);
            let advice = prepared
                .as_ref()
                .map(|(_, changes)| changes.warnings.clone());
            let prepared = prepared.filter(|(items, _)| *items != revision.items);
            let description = ["title", "why", "notes_why", "summary"]
                .iter()
                .any(|name| fields.get(name).is_some());
            let changed_revision = description || prepared.is_some();
            let new_mode = mode.filter(|m| *m != review.mode);
            if !changed_revision && new_mode.is_none() {
                return Err(Error::Invalid("The amendment changes nothing".into()));
            }
            if description {
                db.event(id, &call.actor(), "review.amended", fields)?;
            }
            if let Some((items, changes)) = prepared {
                let moved = section_moves(&revision.items, &items);
                let mut removed = vec![];
                for item in db.partial(id, n)?.keys() {
                    if changes.changed.contains(item) || !same_target(&revision.items, &items, item)
                    {
                        db.save_partial(id, n, item, &BTreeSet::new())?;
                    }
                }
                let checks = db.checks(id, n)?;
                let current: BTreeSet<_> = items.iter().map(|i| &i.id).collect();
                for old in &revision.items {
                    if !checks.contains_key(&old.id) {
                        continue;
                    }
                    if !current.contains(&old.id) {
                        removed.push(old.id.clone());
                    } else if !changes.changed.contains(&old.id) {
                        continue;
                    }
                    db.sql.execute(
                        "DELETE FROM checks WHERE review=? AND revision=? AND item=?",
                        params![id, n, old.id],
                    )?;
                }
                db.event(
                    id,
                    &call.actor(),
                    "items.amended",
                    json!({"revision":n,"moved":moved,"removed":removed}),
                )?;
                revision.items = items;
                revision.changed.extend(changes.changed);
            }
            if changed_revision {
                db.replace_revision(id, &revision)?;
            }
            if let Some(mode) = new_mode {
                db.sql.execute(
                    "UPDATE reviews SET blocking=? WHERE id=?",
                    params![mode == Mode::Blocking, id],
                )?;
                let mut data = json!({"mode":mode});
                if let Some(browser) = browser {
                    data["browser_session"] = json!(browser.id());
                }
                db.event(id, &call.actor(), "review.mode_changed", data)?;
            }
            db.bump_generation(id)?;
            if let Some(advice) = advice {
                revision.warnings.extend(advice);
            }
            call.save(
                db,
                Some(id),
                Receipt {
                    review: id,
                    mode: mode.unwrap_or(review.mode),
                    revision,
                    carried: vec![],
                },
            )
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
        self.respond_from(
            None,
            id,
            n,
            ReaderAnswer {
                option: Some(option),
                displayed: None,
                note,
                flag: None,
            },
            data,
        )
        .await
    }

    pub async fn respond_from(
        &self,
        browser: Option<Browser>,
        id: Id,
        n: u32,
        ReaderAnswer {
            option,
            displayed,
            note,
            flag,
        }: ReaderAnswer,
        data: Value,
    ) -> Result<()> {
        self.change_hold(id, "hold replaced", move |db| {
            let review = db.active(id)?;
            db.ensure_delivered(id)?;
            let mut response = db.prepare_response(&review, n, option, displayed, note, data)?;
            response.browser_session = browser.map(|b| b.id());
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
            // Tie a new flag to this response so Undo or replacement discards
            // it. A flag from an earlier delivery belongs to the whole review.
            if flag == Some(true) {
                db.sql.execute(
                    "INSERT INTO review_flags(review,revision) VALUES(?,?) ON CONFLICT(review) DO NOTHING",
                    params![id, n],
                )?;
            } else if flag == Some(false) {
                db.sql.execute("DELETE FROM review_flags WHERE review=?", [id])?;
            }
            if db.settings.undo_ms == 0 {
                db.deliver(id)?;
            }
            Ok(())
        })
        .await
    }

    pub async fn set_flag(&self, id: Id, flagged: bool) -> Result<()> {
        self.run(move |db| {
            let sql = if flagged {
                "INSERT INTO review_flags(review) VALUES(?)
                 ON CONFLICT(review) DO UPDATE SET revision=NULL WHERE revision IS NOT NULL"
            } else {
                "DELETE FROM review_flags WHERE review=?"
            };
            if db.sql.execute(sql, [id])? != 0 {
                db.changed.set(true);
            }
            Ok(())
        })
        .await
    }

    pub async fn undo(&self, id: Id) -> Result<()> {
        self.change_hold(id, "hold cancelled", move |db| {
            db.ensure_delivered(id)?;
            if db.sql.execute(
                "DELETE FROM responses WHERE review=? AND state='held'",
                [id],
            )? == 0
            {
                return Err(Error::Missing(Missing::HeldResponse));
            }
            Ok(())
        })
        .await
    }

    // A backwards clock step can make a failing hold replaceable again.
    // Retire its retry only after the replacement or cancellation commits.
    async fn change_hold(
        &self,
        id: Id,
        outcome: &'static str,
        f: impl FnOnce(&Db) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        self.dispatch(move |db| {
            db.transaction(|db| {
                db.changed.set(true);
                f(db)
            })?;
            db.end_delivery_retry(id, outcome);
            Ok(())
        })
        .await
    }

    pub async fn close(&self, id: Id) -> Result<()> {
        self.change_hold(id, "review ended", move |db| {
            db.active(id)?;
            if db.deliveries.contains_key(&id) {
                db.keep_unsent(id)?;
            } else {
                db.deliver(id)?;
            }
            db.close_review(id, "human")
        })
        .await
    }

    /// Record a delegated answer, close the review, or do both in one transaction.
    /// Only the reader can replace a private hold or send draft comments.
    pub async fn record_decision(
        &self,
        session: String,
        key: Option<String>,
        input: ReviewDecision,
    ) -> Result<Summary> {
        // Closing alone records no response.
        let wrote = |note: &String| !note.trim().is_empty();
        let responds = input.option.is_some() || input.note.as_ref().is_some_and(wrote);
        if !responds && !input.close {
            return Err(Error::Invalid(
                "Give the option that the reader chose, a note for a response without one, or close".into(),
            ));
        }
        let call = Call::new(session, "record_review_decision", key, &input)?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let id = input.review;
            let review = db.active(id)?;
            if review.latest_revision != input.revision {
                return Err(Conflict::Superseded(input.revision, review.latest_revision).into());
            }
            db.ensure_no_hold(id)?;
            let actor = call.actor();
            if responds {
                let mut answer = db.prepare_response(
                    &review,
                    input.revision,
                    input.option,
                    None,
                    input.note,
                    Value::Null,
                )?;
                answer.agent_session = Some(call.agent_name().to_owned());
                let answer = json!(answer);
                db.sql.execute(
                    "INSERT INTO responses VALUES(?,?,?,'delivered',NULL)",
                    params![id, input.revision, answer],
                )?;
                db.record_answer(id, &actor, answer)?;
            }
            if input.close {
                db.close_review(id, &actor)?;
            }
            call.save(db, Some(id), db.summary(id)?)
        })
        .await
    }

    pub async fn withdraw(&self, session: String, key: Option<String>, id: Id) -> Result<()> {
        let call = Call::new(session, "withdraw_review", key, &review_id::format(id))?;
        self.change_hold(id, "review ended", move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            db.active(id)?;
            db.keep_unsent(id)?;
            db.sql.execute(
                "UPDATE reviews SET ended='withdrawn',updated=? WHERE id=?",
                params![db.now, id],
            )?;
            db.event(id, &call.actor(), "review.withdrawn", json!({}))?;
            call.save(db, Some(id), ())
        })
        .await
    }

    /// Explicit UI action. Reading a view alone does not mark it seen.
    /// Without a revision it is the latest.
    pub async fn opened(&self, id: Id, revision: Option<u32>) -> Result<()> {
        self.run(move |db| {
            let review = db.summary(id)?;
            let revision = revision.unwrap_or(review.latest_revision);
            let before: u32 =
                db.sql
                    .query_row("SELECT opened FROM reviews WHERE id=?", [id], |r| r.get(0))?;
            if before < revision {
                db.sql.execute(
                    "UPDATE reviews SET opened=? WHERE id=?",
                    params![revision, id],
                )?;
                db.changed.set(true);
            }
            if before == 0 && review.status == Status::Pending {
                db.event(id, "human", "review.opened", json!({}))?;
            }
            if db.sql.execute(
                "UPDATE reviews SET new_activity=0 WHERE id=? AND new_activity=1",
                [id],
            )? > 0
            {
                db.changed.set(true);
            }
            Ok(())
        })
        .await
    }

    /// Match the hook's exact answer. Every pending blocker on this tree
    /// still participates, even if it belongs to a different review.
    pub async fn gate(
        &self,
        scope: String,
        identity: String,
        review: Id,
        revision: u32,
        option: String,
    ) -> Result<bool> {
        self.run(move |db| {
            Ok(db.sql.query_row(
                "SELECT coalesce(max(r.id=? AND v.number=? AND json_extract(a.answer,'$.option.id')=?),0)
                AND NOT coalesce(max(r.blocking AND r.ended IS NULL AND a.answer IS NULL),0)
             FROM revisions v JOIN reviews r ON r.id=v.review AND r.latest=v.number
             LEFT JOIN responses a ON a.review=r.id AND a.revision=r.latest AND a.state='delivered'
             WHERE r.scope=? AND v.identity=? AND r.ended IS NOT 'withdrawn'",
                params![review, revision, option, scope, identity],
                |r| r.get(0),
            )?)
        })
        .await
    }

    pub async fn get(&self, id: Id) -> Result<Summary> {
        self.run(move |db| db.summary(id)).await
    }

    pub async fn get_review(&self, id: Id) -> Result<AgentReview> {
        self.get_review_at(id, None).await
    }

    /// Keep the current summary and the selected revision in one read transaction.
    pub async fn get_review_at(&self, id: Id, number: Option<u32>) -> Result<AgentReview> {
        self.run(move |db| {
            let review = db.summary(id)?;
            let n = number.unwrap_or(review.latest_revision);
            let (mut revision, pin_pending) = db.revision_status(id, n)?;
            retain_resource_warnings(&mut revision);
            let response = if n == review.latest_revision {
                review.response.clone()
            } else {
                db.answer(id, n)?
            };
            Ok(AgentReview {
                pin_pending,
                review,
                revision,
                checks: db.checks(id, n)?,
                partial: db.partial(id, n)?,
                response,
                threads: db.review_threads(id, n, false)?,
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

    /// Read the inbox without opening an entry or loading any discussion bodies.
    pub async fn inbox_summaries(&self, open_for: Option<String>) -> Result<Vec<InboxSummary>> {
        self.run(move |db| {
            let available = open_for
                .map(|session| -> Result<_> {
                    Ok(db
                        .available_threads(None, &session)?
                        .into_iter()
                        .filter_map(|(_, review)| review)
                        .collect::<BTreeSet<_>>())
                })
                .transpose()?;
            let mut stmt = db
                .sql
                .prepare("SELECT id FROM reviews ORDER BY updated DESC,id DESC")?;
            let mut rows = Vec::new();
            for id in stmt.query_map([], |r| r.get(0))? {
                let id = id?;
                if available.as_ref().is_some_and(|ids| !ids.contains(&id)) {
                    continue;
                }
                let r = db.summary(id)?;
                rows.push(InboxSummary {
                    id,
                    scope: r.scope,
                    title: r.title,
                    mode: r.mode,
                    status: r.status,
                    latest_revision: r.latest_revision,
                    items: r.items,
                    open_threads: r.open_threads,
                    new_activity: r.new_activity,
                    updated: r.updated,
                });
            }
            Ok(rows)
        })
        .await
    }

    /// Load a saved subject without fetching threads, answers or check-offs.
    pub async fn subject(&self, id: Id, number: u32) -> Result<(String, Revision)> {
        self.read(move |db| {
            let revision = db.revision(id, number)?;
            let scope = db
                .sql
                .query_row("SELECT scope FROM reviews WHERE id=?", [id], |r| r.get(0))?;
            Ok((scope, revision))
        })
        .await
    }

    /// The payload of every revision of this scope's reviews, also of ended ones.
    pub async fn payloads(&self, scope: String) -> Result<Vec<Value>> {
        self.run(move |db| {
            let mut stmt = db.sql.prepare(
                "SELECT v.document->'payload' FROM revisions v JOIN reviews r ON r.id=v.review
                 WHERE r.scope=?",
            )?;
            let rows = stmt.query_map([scope], |row| row.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Human view. None selects the latest revision.
    pub async fn view(&self, id: Id, number: Option<u32>) -> Result<View> {
        let (mut view, legacy) = self.read(move |db| {
            let entry = db.entry(id)?;
            let n = number.unwrap_or(entry.review.latest_revision);
            let (mut revision, pin_pending) = db.revision_status(id, n)?;
            retain_resource_warnings(&mut revision);
            let legacy = if revision.blocking_required.is_none()
                && n == entry.review.latest_revision
                && entry.review.status == Status::Pending
            {
                db.kind(&entry.review.kind).ok()
            } else {
                None
            };
            let answered: Option<Response> = db
                .sql
                .query_row(
                    "SELECT answer FROM responses WHERE review=? AND revision<? AND state='delivered'
                     ORDER BY revision DESC LIMIT 1",
                    params![id, n],
                    |r| r.get(0),
                )
                .optional()?
                .map(from_value)
                .transpose()?;
            // The first revision has no notes. Its summary is that of the review.
            let from = answered.as_ref().map_or(1, |answer| answer.revision);
            let since = db
                .sql
                .prepare(
                    "SELECT number, coalesce(document->>'notes_why',''), coalesce(document->>'notes','')
                     FROM revisions WHERE review=? AND number>? AND number<? ORDER BY number DESC",
                )?
                .query_map(params![id, from, n], |r| {
                    Ok(Sent {
                        revision: r.get(0)?,
                        why: r.get(1)?,
                        notes: r.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let view = View {
                held_comments: db.sql.query_row(
                    "SELECT count(*) FROM comments c JOIN threads t ON c.thread=t.id WHERE t.review=? AND c.draft",
                    [id], |r| r.get(0),
                )?,
                pin_pending,
                entry,
                revision,
                checks: db.checks(id, n)?,
                partial: db.partial(id, n)?,
                response: db.answer(id, n)?,
                answered,
                since,
                threads: db.with_turns(db.review_threads(id, n, true)?)?,
            };
            Ok((view, legacy))
        })
        .await?;
        let Some(kind) = legacy else {
            return Ok(view);
        };
        blocking(move || {
            // Keep the discussion readable even when a saved manifest is unavailable.
            // Only the returned view is enriched. The amendment checks for itself.
            view.revision.blocking_required = kind
                .legacy_requires_blocking(&view.entry.review.scope, &view.revision)
                .ok();
            Ok(view)
        })
        .await
    }

    /// Human queue and history. A hold moves only its own latest revision.
    pub async fn inbox(&self) -> Result<(Vec<Entry>, Vec<Entry>)> {
        let (queue, history, ..) = self.inbox_since(String::new()).await?;
        Ok((queue, history))
    }

    /// Count submissions in the same snapshot as the list.
    pub async fn inbox_since(
        &self,
        after: String,
    ) -> Result<(Vec<Entry>, Vec<Entry>, String, i64)> {
        self.read(move |db| {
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
            let (store, cursor): (Option<String>, i64) = db.sql.query_row(
                "SELECT (SELECT data->>'nonce' FROM events WHERE review IS NULL AND scope=''
                         AND name='browser.paired' ORDER BY seq LIMIT 1), coalesce(max(seq),0) FROM events",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let prefix = format!("{}:", store.unwrap_or_default());
            let baseline = after.strip_prefix(&prefix).and_then(|s| s.parse::<u64>().ok())
                .filter(|&seq| seq <= cursor as u64);
            let arrivals = db.sql.query_row(
                "SELECT count(*) FROM events WHERE seq>? AND name='review.submitted'",
                [baseline],
                |r| r.get(0),
            )?;
            Ok((queue, history, format!("{prefix}{cursor}"), arrivals))
        })
        .await
    }

    pub async fn remove(&self, id: Id) -> Result<Removal> {
        let mut reply = self
            .dispatch(move |db| {
                db.transaction(|db| {
                    let entry = db.entry(id)?;
                    let review = entry.review;
                    let retrying_latest = db.deliveries.contains_key(&id)
                        && entry
                            .held
                            .is_some_and(|held| held.response.revision == review.latest_revision);
                    if review.status == Status::Pending && !retrying_latest {
                        return Err(Conflict::Pending.into());
                    }
                    db.sql.execute(
                        "INSERT INTO removed VALUES(?,?,?,?)",
                        params![id, review.session, review.kind, review.scope],
                    )?;
                    // Keep the key reserved without retaining copies of removed content.
                    db.sql.execute(
                        "UPDATE calls SET input=NULL,result=NULL WHERE review=?",
                        [id],
                    )?;
                    db.sql.execute("DELETE FROM reviews WHERE id=?", [id])?;
                    db.changed.set(true);
                    Ok(())
                })?;
                db.end_delivery_retry(id, "review removed");
                Ok(db.enqueue_cleanup(id))
            })
            .await?;
        let _ = reply.changed().await;
        Ok(Removal {
            warnings: reply.borrow().clone().into_iter().collect(),
        })
    }
}

// Kind advice belongs to the submitting caller. Pin status is shared.
fn retain_resource_warnings(revision: &mut Revision) {
    revision.warnings.retain(|w| {
        w["code"] == "pin_failed"
            || w["code"] == "pin_abandoned"
            || w["code"] == "repository_settings"
    });
}

pub(super) fn reader_items(items: &[Item]) -> Vec<Item> {
    items
        .iter()
        .filter(|i| matches!(i.added_by, Some(Author::Human { .. })))
        .cloned()
        .collect()
}

// Match on the target in the destination snapshot. The agent supplies the
// new note and section, while the reader keeps the id and its check-off.
pub(super) fn merge_reader_items(
    kind: &dyn Kind,
    scope: &str,
    revision: Option<&Revision>,
    items: &mut Vec<Item>,
    keep: &[Item],
    source: ItemSource<'_>,
) -> Result<()> {
    if keep.is_empty() {
        return Ok(());
    }
    let by_id: BTreeMap<_, _> = keep.iter().map(|i| (&i.id, i)).collect();
    let by_target: HashMap<_, _> = keep
        .iter()
        .filter(|i| kind.has_location(&i.target))
        .map(|i| (&i.target, i))
        .collect();
    // A returned owner id may still name yesterday's path. Never try to
    // resolve it against today's snapshot. Reserve those ids during assignment.
    let mut candidates: Vec<_> = items
        .iter()
        .filter(|i| !by_id.contains_key(&i.id))
        .cloned()
        .collect();
    // An amendment must preserve missing targets before matching by place.
    // A live reader range can now occupy the same line numbers.
    kind.prepare_items(scope, revision, source, &mut candidates)?;
    let mut candidates = candidates.into_iter();
    let mut matched = BTreeSet::new();
    items.retain_mut(|item| {
        let owner = if let Some(owner) = by_id.get(&item.id) {
            owner
        } else {
            *item = candidates
                .next()
                .expect("one prepared candidate per non-owner id");
            let Some(owner) = by_target.get(&item.target) else {
                return true;
            };
            owner
        };
        item.id.clone_from(&owner.id);
        item.target.clone_from(&owner.target);
        matched.insert(&owner.id)
    });
    items.extend(keep.iter().filter(|i| !matched.contains(&i.id)).cloned());
    validate_items(items)
}

pub(super) fn section_moves<'a>(before: &[Item], after: &'a [Item]) -> Vec<&'a str> {
    let titles: HashMap<_, _> = before.iter().map(|i| (&i.id, &i.section)).collect();
    after
        .iter()
        .filter(|i| titles.get(&i.id).is_some_and(|old| **old != i.section))
        .map(|i| i.id.as_str())
        .collect()
}

pub(super) fn submitted_items(items: &[Item]) -> Result<()> {
    if items
        .iter()
        .any(|i| i.section.as_ref().is_some_and(|s| s.trim().is_empty()))
    {
        return Err(Error::Invalid("Give the section a title or omit it".into()));
    }
    let mut ids = BTreeSet::new();
    if items
        .iter()
        .any(|i| !i.id.is_empty() && (i.id.trim().is_empty() || !ids.insert(&i.id)))
    {
        return Err(Error::Invalid("Each item needs a unique id".into()));
    }
    Ok(())
}

pub(super) fn validate_items(items: &[Item]) -> Result<()> {
    if items.iter().any(|i| i.id.is_empty()) {
        return Err(Error::Invalid("Missing item id".into()));
    }
    submitted_items(items)
}

/// A tick names a range by position, so it applies only while the item keeps
/// its exact target.
fn same_target(old: &[Item], new: &[Item], id: &str) -> bool {
    let target = |items: &[Item]| items.iter().find(|i| i.id == id).map(|i| i.target.clone());
    let kept = target(new);
    kept.is_some() && target(old) == kept
}

pub(super) fn attribute(items: &mut [Item], previous: &[Item], author: &Author) {
    let known: BTreeMap<_, _> = previous.iter().map(|i| (&i.id, &i.added_by)).collect();
    for item in items {
        item.added_by = known
            .get(&item.id)
            .map_or_else(|| Some(author.clone()), |by| (*by).clone());
    }
}

struct RevisionPlan {
    base: Snapshot,
    storage: Storage,
    revision: Revision,
    mode: Mode,
    mapped: BTreeMap<Id, Option<Anchor>>,
    call: Call,
    addresses: Vec<Id>,
    replacement: Option<Vec<Item>>,
    ranges_changed: BTreeSet<String>,
}

enum RevisionCommit {
    Saved(Receipt),
    Replay(Receipt),
    Remap(Box<RevisionPlan>),
}

impl RevisionPlan {
    fn prepare_list(mut self) -> Result<(Self, Vec<Value>)> {
        let mut items = self
            .replacement
            .clone()
            .unwrap_or_else(|| self.base.revision.items.clone());
        let mut mapped_changes = BTreeSet::new();
        if self.replacement.is_some() {
            let mut keep = reader_items(&self.base.revision.items);
            if !keep.is_empty() {
                mapped_changes = self
                    .base
                    .kind
                    .prepare_items(
                        &self.base.review.scope,
                        Some(&self.revision),
                        ItemSource::Inherited(&self.base.revision),
                        &mut keep,
                    )?
                    .changed;
                merge_reader_items(
                    self.base.kind.as_ref(),
                    &self.base.review.scope,
                    Some(&self.revision),
                    &mut items,
                    &keep,
                    ItemSource::Addition(&self.base.revision.items),
                )?;
            }
        }
        let changes = self.base.kind.prepare_items(
            &self.base.review.scope,
            Some(&self.revision),
            if self.replacement.is_none() {
                ItemSource::Inherited(&self.base.revision)
            } else {
                ItemSource::Replacement(&self.base.revision)
            },
            &mut items,
        )?;
        validate_items(&items)?;
        attribute(&mut items, &self.base.revision.items, &self.call.author());
        self.revision.items = items;
        self.revision.changed = changes.changed;
        self.ranges_changed = changes.ranges_changed;
        self.revision.changed.extend(mapped_changes);
        Ok((self, changes.warnings))
    }

    fn commit(mut self, db: &Db, warnings: Vec<Value>) -> Result<RevisionCommit> {
        if let Some(result) = self.call.replay(db)? {
            return Ok(RevisionCommit::Replay(result));
        }
        let review = self.base.check(db)?;
        let id = review.id;
        // Only appends can change this list without changing generation.
        // Re-merge the list without resolving the subject again.
        if review.items.read + review.items.unread > self.base.revision.items.len() {
            self.base.revision = db.revision(id, review.latest_revision)?;
            self.revision.items.clear();
            self.revision.changed.clear();
            return Ok(RevisionCommit::Remap(Box::new(self)));
        }
        let Self {
            call,
            storage,
            mut revision,
            mode,
            addresses,
            mapped,
            ranges_changed,
            ..
        } = self;
        let number = revision.number;
        if mode != review.mode {
            db.event(
                id,
                "system",
                "review.mode_changed",
                json!({"mode":mode,"cause":call.agent_name()}),
            )?;
        }
        db.insert_revision(id, &revision, &storage)?;
        revision.warnings.extend(warnings);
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
        for (item, ranges) in db.partial(id, review.latest_revision)? {
            if !revision.changed.contains(&item)
                && !ranges_changed.contains(&item)
                && same_target(&self.base.revision.items, &revision.items, &item)
            {
                db.save_partial(id, number, &item, &ranges)?;
            }
        }
        db.sql.execute(
            "UPDATE reviews SET latest=?,blocking=?,updated=?,new_activity=0 WHERE id=?",
            params![number, mode == Mode::Blocking, db.now, id],
        )?;
        db.event(
            id,
            &call.actor(),
            "revision.added",
            json!({"revision":number,"notes_why":revision.notes_why,"notes":revision.notes,"carried":carried,
                "moved":section_moves(&self.base.revision.items, &revision.items)}),
        )?;
        db.move_threads(&review, number, call.agent_name(), &addresses, mapped)?;
        call.save(
            db,
            Some(id),
            Receipt {
                review: id,
                mode,
                revision,
                carried,
            },
        )
        .map(RevisionCommit::Saved)
    }
}

struct Storage {
    identity: Option<String>,
    require_read: bool,
}

impl Db {
    pub(super) fn generation(&self, id: Id) -> Result<i64> {
        Ok(self
            .sql
            .query_row("SELECT generation FROM reviews WHERE id=?", [id], |r| {
                r.get(0)
            })?)
    }

    fn snapshot(&self, id: Id) -> Result<Snapshot> {
        let review = self.active(id)?;
        Ok(Snapshot {
            revision: self.revision(id, review.latest_revision)?,
            generation: self.generation(id)?,
            kind: self.kind(&review.kind)?,
            review,
        })
    }

    pub(super) fn replace_revision(&self, id: Id, revision: &Revision) -> Result<()> {
        self.sql.execute(
            "UPDATE revisions SET document=? WHERE review=? AND number=?",
            params![json!(revision), id, revision.number],
        )?;
        Ok(())
    }

    pub(super) fn bump_generation(&self, id: Id) -> Result<()> {
        self.sql.execute(
            "UPDATE reviews SET generation=generation+1 WHERE id=?",
            [id],
        )?;
        Ok(())
    }

    fn insert_revision(&self, id: Id, revision: &Revision, storage: &Storage) -> Result<()> {
        self.sql.execute(
            "INSERT INTO revisions(review,number,document,identity,require_read) VALUES(?,?,?,?,?)",
            params![
                id,
                revision.number,
                json!(revision),
                storage.identity,
                storage.require_read
            ],
        )?;
        if !revision.warnings.is_empty() {
            self.settings_warning(json!({
                "review_id":review_id::format(id), "revision":revision.number,
                "warnings":revision.warnings
            }))?;
        }
        Ok(())
    }
}

impl Reader {
    pub(super) fn revision(&self, id: Id, n: u32) -> Result<Revision> {
        Ok(self.revision_status(id, n)?.0)
    }

    fn revision_status(&self, id: Id, n: u32) -> Result<(Revision, bool)> {
        let (doc, pending) = self
            .sql
            .query_row(
                "SELECT document,pin_pending FROM revisions WHERE review=? AND number=?",
                params![id, n],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Missing(Missing::Revision))?;
        Ok((from_value(doc)?, pending))
    }

    pub(super) fn checks(&self, id: Id, n: u32) -> Result<BTreeMap<String, CheckOff>> {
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

    pub(super) fn partial(&self, id: Id, n: u32) -> Result<Partial> {
        let mut stmt = self
            .sql
            .prepare("SELECT item,ranges FROM partial_checks WHERE review=? AND revision=?")?;
        stmt.query_map(params![id, n], |r| Ok((r.get(0)?, r.get(1)?)))?
            .map(|row| {
                let (item, ranges) = row?;
                Ok((item, from_value(ranges)?))
            })
            .collect()
    }
}

impl Db {
    pub(super) fn save_partial(
        &self,
        id: Id,
        n: u32,
        item: &str,
        ranges: &BTreeSet<RangeRef>,
    ) -> Result<()> {
        if ranges.is_empty() {
            self.sql.execute(
                "DELETE FROM partial_checks WHERE review=? AND revision=? AND item=?",
                params![id, n, item],
            )?;
        } else {
            self.sql.execute(
                "INSERT OR REPLACE INTO partial_checks VALUES(?,?,?,?)",
                params![id, n, item, json!(ranges)],
            )?;
        }
        Ok(())
    }

    fn close_review(&self, id: Id, actor: &str) -> Result<()> {
        self.sql.execute(
            "UPDATE reviews SET ended='closed',updated=? WHERE id=?",
            params![self.now, id],
        )?;
        self.event(id, actor, "review.closed", json!({}))
    }

    fn prepare_response(
        &self,
        review: &Summary,
        n: u32,
        option: Option<String>,
        displayed: Option<Choice>,
        note: Option<String>,
        data: Value,
    ) -> Result<Response> {
        let id = review.id;
        let revision = self.revision(id, n)?;
        let choice = match &option {
            Some(id) => {
                let offered = revision.options.iter().find(|o| o.id == *id);
                Some(offered.ok_or(Error::Missing(Missing::Option))?)
            }
            None => None,
        };
        if displayed.is_some() && displayed.as_ref() != choice {
            return Err(Error::Invalid(
                "The answer changed. Check the current choices.".into(),
            ));
        }
        if self.answer(id, n)?.is_some() {
            return Err(Conflict::Answered.into());
        }
        self.kind(&review.kind)?
            .validate_response(&revision, option.as_deref(), &data)?;
        let require_read: bool = self.sql.query_row(
            "SELECT require_read FROM revisions WHERE review=? AND number=?",
            params![id, n],
            |r| r.get(0),
        )?;
        if require_read && self.checks(id, n)?.len() != revision.items.len() {
            return Err(Error::Precondition(Precondition::ReadAllItems));
        }
        Ok(Response {
            browser_session: None,
            agent_session: None,
            revision: n,
            option: choice.cloned(),
            repository_options: choice.is_some() && revision.repository_options,
            note,
            data,
            at: self.now,
        })
    }
}

impl Reader {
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
}

impl Db {
    pub(super) fn deliver(&self, id: Id) -> Result<()> {
        let Some(answer) = self
            .sql
            .query_row("UPDATE responses SET state='delivered',due=NULL WHERE review=? AND state='held' RETURNING answer", [id], |r| r.get::<_, Value>(0))
            .optional()?
        else {
            return Ok(());
        };
        self.publish(id)?;
        self.record_answer(id, "human", answer)
    }

    fn record_answer(&self, id: Id, actor: &str, mut answer: Value) -> Result<()> {
        // An answer may already have been held when the reader was upgraded.
        crate::legacy::answer(&mut answer);
        self.sql.execute(
            "UPDATE reviews SET updated=? WHERE id=? AND latest=?",
            params![self.now, id, answer["revision"]],
        )?;
        self.event(id, actor, "response.set", answer)
    }

    fn keep_unsent(&self, id: Id) -> Result<()> {
        self.sql.execute(
            "UPDATE responses SET state='unsent',due=NULL WHERE review=? AND state='held'",
            [id],
        )?;
        Ok(())
    }

    fn check_amendment(&self, review: &Summary, mode: Option<Mode>) -> Result<()> {
        if review.response.is_some() {
            return Err(Conflict::Answered.into());
        }
        // Holds are private and do not change the revision or its generation.
        if mode.is_some() {
            self.ensure_no_hold(review.id)?;
        }
        Ok(())
    }

    fn ensure_no_hold(&self, id: Id) -> Result<()> {
        if self
            .sql
            .prepare_cached("SELECT 1 FROM responses WHERE review=? AND state='held'")?
            .exists([id])?
        {
            return Err(Conflict::AnswerPending.into());
        }
        Ok(())
    }

    fn ensure_delivered(&self, id: Id) -> Result<()> {
        if self
            .sql
            .prepare_cached("SELECT 1 FROM responses WHERE review=? AND due<=?")?
            .exists(params![id, self.now])?
        {
            return Err(Conflict::DeliveryPending.into());
        }
        Ok(())
    }

    pub(super) fn active(&self, id: Id) -> Result<Summary> {
        let review = self.summary(id)?;
        if matches!(review.status, Status::Closed | Status::Withdrawn) {
            Err(Conflict::Ended.into())
        } else {
            Ok(review)
        }
    }
}

impl Reader {
    pub(super) fn summary(&self, id: Id) -> Result<Summary> {
        let (scope, kind, agent, session, follows, blocking, n, ended, updated, new_activity) = self
            .sql
            .query_row("SELECT scope,kind,agent,session,follows,blocking,latest,ended,updated,new_activity FROM reviews WHERE id=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get::<_, bool>(5)?, r.get(6)?, r.get::<_, Option<String>>(7)?, r.get(8)?, r.get(9)?))
            })
            .optional()?
            .ok_or(Error::Missing(Missing::Review))?;
        let response = self.answer(id, n)?;
        let status = match ended.as_deref() {
            Some("withdrawn") => Status::Withdrawn,
            Some(_) => Status::Closed,
            None if response.is_some() => Status::Responded,
            None => Status::Pending,
        };
        let revision = self.revision(id, n)?;
        let checks = self.checks(id, n)?;
        let open_threads = self.sql.query_row(
            "SELECT count(*) FROM threads t WHERE review=? AND state=?
             AND EXISTS(SELECT 1 FROM comments WHERE thread=t.id AND NOT draft)",
            params![id, json!(State::Open)],
            |r| r.get(0),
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
            // A discussion during the reader’s undo period can set the owner marker.
            // Summary is also returned to agents, who still see that review as pending.
            new_activity: response.is_some() && new_activity,
            response,
            items: Progress {
                read: checks.len(),
                unread: revision.items.len() - checks.len(),
            },
            open_threads,
            updated,
        })
    }

    fn entry(&self, id: Id) -> Result<Entry> {
        let review = self.summary(id)?;
        let (new_activity, hold_comments, opened, flagged) = self.sql.query_row(
            "SELECT new_activity,hold_comments,opened>=latest,EXISTS(
                SELECT 1 FROM review_flags LEFT JOIN responses USING(review,revision)
                WHERE review=reviews.id AND (revision IS NULL OR state='delivered')
             ) FROM reviews WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let held = self
            .sql
            .query_row(
                "SELECT answer,due,EXISTS(SELECT 1 FROM review_flags f
                    WHERE f.review=r.review AND f.revision=r.revision)
                 FROM responses r WHERE review=? AND state!='delivered'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .map(|(value, due, flag)| {
                from_value(value).map(|response| Held {
                    response,
                    flag,
                    due,
                })
            })
            .transpose()?;
        Ok(Entry {
            review,
            flagged,
            new_activity,
            hold_comments,
            opened,
            held,
        })
    }
}
