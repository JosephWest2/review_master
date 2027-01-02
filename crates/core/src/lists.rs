//! A review revision has one reading list. A scope has one for each explanation.
use super::*;
use reviews::{
    attribute, merge_reader_items, reader_items, section_moves, submitted_items, validate_items,
};
use std::{
    collections::BTreeSet,
    ops::ControlFlow::{Break, Continue},
};

impl Store {
    /// Owner-only entry point, never exposed to agent sessions.
    pub async fn remove_own_item(
        &self,
        key: Option<String>,
        target: Target,
        item: String,
    ) -> Result<()> {
        let call = Call::with_caller(Caller::Owner, "remove_own_item", key, &(&target, &item))?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let remove = |items: &mut Vec<Item>| -> Result<()> {
                let index = items
                    .iter()
                    .position(|i| i.id == item)
                    .ok_or(Error::Missing(Missing::Item))?;
                if !matches!(items[index].added_by, Some(Author::Human { .. })) {
                    return Err(Error::Invalid("Choose an item you added".into()));
                }
                items.remove(index);
                Ok(())
            };
            let owner = match target {
                Target::Review { review, revision } => {
                    db.latest_list(review, revision)?;
                    let mut current = db.revision(review, revision)?;
                    remove(&mut current.items)?;
                    current.changed.remove(&item);
                    db.replace_revision(review, &current)?;
                    db.sql.execute(
                        "DELETE FROM checks WHERE review=? AND revision=? AND item=?",
                        params![review, revision, item],
                    )?;
                    db.save_partial(review, revision, &item, &BTreeSet::new())?;
                    db.bump_generation(review)?;
                    db.event(
                        review,
                        &call.actor(),
                        "item.removed",
                        json!({"revision":revision,"item":item}),
                    )?;
                    Some(review)
                }
                target => {
                    let mut list = db.stored_list(db.list_of(&target, None)?)?;
                    remove(&mut list.items)?;
                    let mut checks = db.list_checks(list.id)?;
                    checks.remove(&item);
                    let mut partial = db.list_partial(list.id)?;
                    partial.remove(&item);
                    db.sql.execute(
                        "UPDATE reading_lists SET document=?,checks=?,partial=? WHERE id=?",
                        params![json!(list), json!(checks), json!(partial), list.id],
                    )?;
                    db.list_event(&list, &call.actor(), "item.removed", json!({"item":item}))?;
                    None
                }
            };
            call.save(db, owner, ())
        })
        .await
    }

    pub async fn add_own_items(
        &self,
        key: Option<String>,
        target: Target,
        items: Vec<Item>,
    ) -> Result<Vec<Item>> {
        self.append(Caller::Owner, key, target, items, None).await
    }

    /// Check an exploration addition against the immutable view being read.
    /// The scope list itself keeps its normal, unpinned item model.
    pub async fn add_exploration_items(
        &self,
        key: Option<String>,
        target: Target,
        items: Vec<Item>,
        snapshot: Revision,
    ) -> Result<Vec<Item>> {
        self.append(Caller::Owner, key, target, items, Some(snapshot))
            .await
    }

    pub async fn add_items(
        &self,
        session: String,
        key: Option<String>,
        target: Target,
        items: Vec<Item>,
    ) -> Result<Vec<Item>> {
        self.append(
            Caller::Agent(AgentSession::new(session)?),
            key,
            target,
            items,
            None,
        )
        .await
    }

    async fn append(
        &self,
        caller: Caller,
        key: Option<String>,
        target: Target,
        items: Vec<Item>,
        snapshot: Option<Revision>,
    ) -> Result<Vec<Item>> {
        if items.is_empty() {
            return Err(Error::Invalid("Give at least one item to add".into()));
        }
        let reader = snapshot.is_some();
        let call = Call::with_caller(caller, "add_items", key, &(&target, &items))?;
        let plan = self
            .run(move |db| {
                if let Some(result) = call.replay(db)? {
                    return Ok(Break(result));
                }
                submitted_items(&items)?;
                let (scope, kind, revision, previous, version, target) = match target {
                    Target::Review { review, revision } => {
                        let summary = db.latest_list(review, revision)?;
                        (
                            summary.scope,
                            db.kind(&summary.kind)?,
                            Some(db.revision(review, revision)?),
                            Vec::new(),
                            0,
                            target,
                        )
                    }
                    target => {
                        let list = db.append_list(&target, call.session(), reader)?;
                        let version = db.list_version(list.id, false)?;
                        // Another list can become the newest one meanwhile.
                        let target = match list.id {
                            0 => target,
                            id => Target::List {
                                scope: list.scope.clone(),
                                list: id,
                            },
                        };
                        let kind = db.kind(&list.kind)?;
                        (list.scope, kind, None, list.items, version, target)
                    }
                };
                Ok(Continue((
                    call, target, scope, kind, revision, previous, version, items,
                )))
            })
            .await?;
        let (call, target, scope, kind, revision, previous, version, mut items) = match plan {
            Break(result) => return Ok(result),
            Continue(plan) => plan,
        };
        let mut items = blocking(move || {
            let existing = revision.as_ref().map_or(previous.as_slice(), |r| &r.items);
            check_addition(existing, &items)?;
            let kept = |items: &[_]| origin(kind.as_ref(), &scope, snapshot.as_ref(), items);
            let read = revision.as_ref().or(snapshot.as_ref());
            let mut origin = match read {
                Some(_) => None,
                None => kept(&items)?,
            };
            let source = ItemSource::Addition(existing);
            kind.prepare_items(&scope, read.or(origin.as_ref()), source, &mut items)?;
            if snapshot.is_some() {
                origin = kept(&items)?;
            }
            for item in &mut items {
                item.origin = origin.as_ref().map(|r| r.payload.clone());
            }
            validate_items(&items)?;
            check_addition(existing, &items)?;
            Ok(items)
        })
        .await?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            attribute(&mut items, &[], &call.author());
            let actor = call.actor();
            let ids: Vec<_> = items.iter().map(|i| &i.id).collect();
            let owner = match target {
                Target::Review { review, revision } => {
                    let summary = db.latest_list(review, revision)?;
                    let mut current = db.revision(review, revision)?;
                    if overlaps(&current.items, &items) {
                        return Err(Conflict::Stale(Box::new(summary)).into());
                    }
                    append_items(&mut current.items, &items);
                    db.replace_revision(review, &current)?;
                    db.event(
                        review,
                        &actor,
                        "items.added",
                        json!({"revision":revision,"items":ids}),
                    )?;
                    Some(review)
                }
                target => {
                    let list = db.append_list(&target, call.session(), reader);
                    let mut list = match list {
                        Err(Error::Missing(_)) => return Err(Conflict::StaleList.into()),
                        list => list?,
                    };
                    if db.list_version(list.id, false)? != version || overlaps(&list.items, &items)
                    {
                        return Err(Conflict::StaleList.into());
                    }
                    append_items(&mut list.items, &items);
                    if list.id == 0 {
                        list.id = db.new_list(&list, None)?;
                    }
                    db.sql.execute(
                        "UPDATE reading_lists SET document=? WHERE id=?",
                        params![json!(list), list.id],
                    )?;
                    db.list_event(&list, &actor, "items.added", json!({"items":ids}))?;
                    None
                }
            };
            call.save(db, owner, items)
        })
        .await
    }

    /// Writes the list with this id, or the session's own with this title. Otherwise it
    /// is a new one. The reader's entries stay, and so do ticks on what is as it was.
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
                let kind = db.kind(&list.kind)?;
                let id = db.list_to_set(&list, call.session())?;
                let version = db.list_version(id, true)?;
                let previous = match id {
                    0 => vec![],
                    id => db.stored_list(id)?.items,
                };
                Ok(Continue((call, kind, list, id, version, previous)))
            })
            .await?;
        let (call, kind, mut list, id, version, mut previous) = match plan {
            Break(result) => return Ok(result),
            Continue(plan) => plan,
        };
        let author = call.author();
        let (list, retained, moved) = blocking(move || {
            let origin = origin(kind.as_ref(), &list.scope, None, &list.items)?;
            // Agents read the lines as they are now, and send those back.
            let stored = previous.clone();
            kind.follow(&list.scope, None, &mut previous)?;
            let keep = reader_items(&previous);
            // Sent without that mark, one whose lines were gone has new lines.
            let renewed: BTreeSet<_> = list
                .items
                .iter()
                .filter(|i| kind.has_location(&i.target))
                .map(|i| &i.id)
                .collect();
            let stays = |old: &&Item| kind.has_location(&old.target) || !renewed.contains(&old.id);
            let known: Vec<_> = previous.iter().filter(stays).cloned().collect();
            let source = ItemSource::Amendment(&known);
            if keep.is_empty() {
                kind.prepare_items(&list.scope, origin.as_ref(), source, &mut list.items)?;
            } else {
                merge_reader_items(
                    kind.as_ref(),
                    &list.scope,
                    origin.as_ref(),
                    &mut list.items,
                    &keep,
                    source,
                )?;
            }
            validate_items(&list.items)?;
            // Identity continues only for the same id and prepared target, regardless
            // of title.
            let targets: BTreeMap<_, _> = list.items.iter().map(|i| (&i.id, &i.target)).collect();
            let retained: Vec<_> = previous
                .into_iter()
                .filter(|i| targets.get(&i.id).copied() == Some(&i.target))
                .collect();
            attribute(&mut list.items, &retained, &author);
            let moved = json!(section_moves(&retained, &list.items));
            // Lines that are gone, or that could not be looked for, keep their origin, so that
            // they are found later.
            let lost = |i: &&Item| i.origin.is_some() || !kind.has_location(&i.target);
            let lost: BTreeSet<_> = retained.iter().filter(lost).map(|i| i.id.clone()).collect();
            let ids: BTreeSet<_> = retained.into_iter().map(|i| i.id).collect();
            let stored = stored.into_iter().map(|i| (i.id.clone(), i));
            let mut stored: BTreeMap<_, _> = stored.collect();
            for item in &mut list.items {
                let own = matches!(item.added_by, Some(Author::Human { .. }));
                let stays = ids.contains(&item.id);
                let old = stored.remove(&item.id);
                match old.filter(|_| stays && (own || lost.contains(&item.id))) {
                    Some(old) => (item.target, item.origin) = (old.target, old.origin),
                    None => item.origin = origin.as_ref().map(|r| r.payload.clone()),
                }
            }
            Ok((list, ids, moved))
        })
        .await?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let mut list = list;
            let now = match db.list_to_set(&list, call.session()) {
                Err(Error::Missing(_)) => return Err(Conflict::StaleList.into()),
                now => now?,
            };
            if now != id || db.list_version(id, true)? != version {
                return Err(Conflict::StaleList.into());
            }
            list.id = match id {
                0 => db.new_list(&list, call.session())?,
                id => id,
            };
            let mut checks = db.list_checks(list.id)?;
            checks.retain(|id, _| retained.contains(id));
            let mut partial = db.list_partial(list.id)?;
            partial.retain(|id, _| retained.contains(id));
            db.sql.execute(
                "UPDATE reading_lists SET session=?,at=?,document=?,checks=?,partial=? WHERE id=?",
                params![
                    call.session(),
                    db.now,
                    json!(list),
                    json!(checks),
                    json!(partial),
                    list.id
                ],
            )?;
            let ids: Vec<_> = list.items.iter().map(|i| &i.id).collect();
            db.list_event(
                &list,
                &call.actor(),
                "reading_list.set",
                json!({"title":list.title,"items":ids,"moved":moved}),
            )?;
            call.save(db, None, list)
        })
        .await
    }

    pub async fn remove_reading_list(
        &self,
        session: String,
        key: Option<String>,
        target: Target,
    ) -> Result<()> {
        self.remove_list(Caller::Agent(AgentSession::new(session)?), key, target)
            .await
    }

    pub async fn remove_own_reading_list(&self, key: Option<String>, target: Target) -> Result<()> {
        self.remove_list(Caller::Owner, key, target).await
    }

    async fn remove_list(&self, caller: Caller, key: Option<String>, target: Target) -> Result<()> {
        let name = "remove_reading_list";
        let call = match &target {
            // Keep the input of older keyed calls identical on replay.
            Target::Scope { scope, .. } => Call::with_caller(caller, name, key, scope)?,
            target => Call::with_caller(caller, name, key, target)?,
        };
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let id = db.list_of(&target, call.session())?;
            let list = db.stored_list(id)?;
            if let Some(session) = call.session() {
                // Without an id, only its own.
                if matches!(target, Target::Scope { .. })
                    && db.list_session(id)?.as_deref() != Some(session)
                {
                    return Err(Error::Missing(Missing::ReadingList));
                }
                if !reader_items(&list.items).is_empty() {
                    return Err(Conflict::ReaderItems.into());
                }
            }
            db.sql.execute(
                "UPDATE reading_lists SET removed=? WHERE id=?",
                [db.now, id],
            )?;
            db.list_event(&list, &call.actor(), "reading_list.removed", json!({}))?;
            call.save(db, None, ())
        })
        .await
    }

    /// Takes a removal back, whoever removed it. Ticks and entries are as they were.
    pub async fn restore_reading_list(&self, scope: String, id: Id) -> Result<()> {
        self.run(move |db| {
            let restored = db.sql.execute(
                "UPDATE reading_lists SET removed=NULL WHERE removed IS NOT NULL AND id=? AND scope=?",
                params![id, scope],
            )?;
            if restored == 0 {
                return Err(Error::Missing(Missing::ReadingList));
            }
            let list = db.stored_list(id)?;
            db.list_event(&list, "human", "reading_list.restored", json!({}))
        })
        .await
    }

    /// The newest one.
    pub async fn reading_list(&self, scope: String) -> Result<ReadingList> {
        let kind = String::new();
        Ok(self.list_view(Target::Scope { scope, kind }).await?.list)
    }

    pub async fn list_view(&self, target: Target) -> Result<ListView> {
        self.list_view_for(None, target).await
    }

    pub async fn list_view_for(&self, session: Option<String>, target: Target) -> Result<ListView> {
        self.read(move |db| {
            let id = db.list_of(&target, session.as_deref())?;
            Ok(ListView {
                list: db.stored_list(id)?,
                checks: db.list_checks(id)?,
                partial: db.list_partial(id)?,
            })
        })
        .await
    }

    /// Those of a scope, or of all, the newest first.
    pub async fn reading_lists(&self, scope: Option<String>) -> Result<Vec<ListSummary>> {
        self.read(move |db| {
            let mut q = db.sql.prepare(
                "SELECT id,scope,document->>'title',session,at,
                   (SELECT count(*) FROM json_each(checks)),json_array_length(document,'$.items')
                 FROM reading_lists WHERE removed IS NULL AND (?1 IS NULL OR scope=?1)
                 ORDER BY at DESC,id DESC",
            )?;
            let rows = q.query_map([scope], |r| {
                Ok(ListSummary {
                    id: r.get(0)?,
                    scope: r.get(1)?,
                    title: r.get(2)?,
                    session: r.get(3)?,
                    at: r.get(4)?,
                    read: r.get(5)?,
                    total: r.get(6)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Apply a checkbox action to the prepared target shown in the owner view.
    /// With a range, only that range changes. The item becomes a check-off
    /// when its last range is ticked, and stops being one when any is cleared.
    pub async fn check_item(
        &self,
        destination: Target,
        item: String,
        expected: Value,
        range: Option<RangeRef>,
        read: bool,
    ) -> Result<()> {
        self.set_check(destination, item, Some(expected), range, read)
            .await
    }

    /// Check by current id. For a previously displayed item use [Self::check_item].
    pub async fn check(&self, review: Id, revision: u32, item: String, read: bool) -> Result<()> {
        self.set_check(Target::Review { review, revision }, item, None, None, read)
            .await
    }

    /// Check by current id. For a previously displayed item use [Self::check_item].
    pub async fn check_list_item(&self, scope: String, item: String, read: bool) -> Result<()> {
        let kind = String::new();
        self.set_check(Target::Scope { scope, kind }, item, None, None, read)
            .await
    }

    async fn set_check(
        &self,
        destination: Target,
        item: String,
        expected: Option<Value>,
        range: Option<RangeRef>,
        read: bool,
    ) -> Result<()> {
        self.run(move |db| {
            db.changed.set(true);
            let (items, mut checks, mut partial) = match &destination {
                &Target::Review { review, revision } => (
                    db.revision(review, revision)?.items,
                    db.checks(review, revision)?,
                    db.partial(review, revision)?,
                ),
                target => {
                    let id = db.list_of(target, None)?;
                    (
                        db.stored_list(id)?.items,
                        db.list_checks(id)?,
                        db.list_partial(id)?,
                    )
                }
            };
            let current = items
                .iter()
                .find(|i| i.id == item)
                .ok_or(Error::Missing(Missing::Item))?;
            if expected.is_some_and(|target| target != current.target) {
                return Err(Conflict::StaleItem.into());
            }
            let mut ticks = partial.remove(&item).unwrap_or_default();
            let read = if let Some(range) = range {
                let all: BTreeSet<_> = current.ranges().into_iter().map(|(r, _)| r).collect();
                if all.len() < 2 || !all.contains(&range) {
                    return Err(Error::Invalid("Choose one of the item's ranges".into()));
                }
                if checks.contains_key(&item) {
                    ticks.clone_from(&all);
                }
                if read {
                    ticks.insert(range);
                } else {
                    ticks.remove(&range);
                }
                ticks == all
            } else {
                ticks.clear();
                read
            };
            if read {
                ticks.clear();
            }
            match destination {
                Target::Review { review, revision } => {
                    if read {
                        db.sql.execute(
                            "INSERT OR IGNORE INTO checks VALUES(?,?,?,?,0)",
                            params![review, revision, item, db.now],
                        )?;
                    } else {
                        db.sql.execute(
                            "DELETE FROM checks WHERE review=? AND revision=? AND item=?",
                            params![review, revision, item],
                        )?;
                    }
                    db.save_partial(review, revision, &item, &ticks)?;
                }
                target => {
                    if !ticks.is_empty() {
                        partial.insert(item.clone(), ticks);
                    }
                    if read {
                        checks.entry(item).or_insert(CheckOff {
                            at: db.now,
                            carried: false,
                        });
                    } else {
                        checks.remove(&item);
                    }
                    db.sql.execute(
                        "UPDATE reading_lists SET checks=?,partial=? WHERE id=?",
                        params![json!(checks), json!(partial), db.list_of(&target, None)?],
                    )?;
                }
            }
            Ok(())
        })
        .await
    }
}

fn origin(
    kind: &dyn Kind,
    scope: &str,
    snapshot: Option<&Revision>,
    items: &[Item],
) -> Result<Option<Revision>> {
    Ok(kind
        .origin(scope, snapshot, items)?
        .map(|payload| Revision {
            payload,
            ..Default::default()
        }))
}

// An addition to an existing section goes after its last item. New
// sections and ungrouped additions follow the list in submission order.
fn append_items(current: &mut Vec<Item>, additions: &[Item]) {
    let last: BTreeMap<_, _> = current
        .iter()
        .enumerate()
        .filter_map(|(index, i)| Some((i.section.as_ref()?, index)))
        .collect();
    let mut at = BTreeMap::<_, Vec<_>>::new();
    let mut tail = Vec::new();
    for item in additions {
        if let Some(&index) = item.section.as_ref().and_then(|s| last.get(s)) {
            at.entry(index).or_default().push(item.clone());
        } else {
            tail.push(item.clone());
        }
    }
    if at.is_empty() {
        current.extend(tail);
        return;
    }
    let mut merged = Vec::with_capacity(current.len() + additions.len());
    for (index, item) in current.drain(..).enumerate() {
        merged.push(item);
        if let Some(group) = at.remove(&index) {
            merged.extend(group);
        }
    }
    merged.extend(tail);
    *current = merged;
}

fn overlaps(current: &[Item], items: &[Item]) -> bool {
    let ids: BTreeSet<_> = items.iter().map(|i| &i.id).collect();
    current.iter().any(|i| ids.contains(&i.id))
}

fn check_addition(current: &[Item], items: &[Item]) -> Result<()> {
    if overlaps(current, items) {
        return Err(Error::Invalid("Each item needs a unique id".into()));
    }
    Ok(())
}

impl Db {
    // A set or removal has a unique sequence even when the new document
    // is identical. Appends commute with other appends, but a replacement
    // needs to account for any reader additions made during preparation.
    fn list_version(&self, id: Id, include_additions: bool) -> Result<i64> {
        Ok(self.sql.query_row(
            "SELECT coalesce(max(seq),0) FROM events WHERE scope=(SELECT scope FROM reading_lists WHERE id=?1)
             AND review IS NULL AND data->>'list'=?2
             AND (name IN ('reading_list.set','reading_list.removed') OR (?3 AND name IN ('items.added','item.removed')))",
            params![id, list_id::format(id), include_additions], |r| r.get(0),
        )?)
    }

    /// The list that a set is for, or 0 for a new one.
    fn list_to_set(&self, list: &ReadingList, session: Option<&str>) -> Result<Id> {
        if list.id != 0 {
            let (scope, kind, list) = (list.scope.clone(), &list.kind, list.id);
            let id = self.list_of(&Target::List { scope, list }, None)?;
            return if self.stored_list(id)?.kind == *kind {
                Ok(id)
            } else {
                Err(Error::Missing(Missing::ReadingList))
            };
        }
        let own = self.sql.query_row(
            "SELECT id FROM reading_lists WHERE removed IS NULL AND scope=? AND session=?
             AND document->>'title'=?
             ORDER BY at DESC,id DESC LIMIT 1",
            params![list.scope, session, list.title],
            |r| r.get(0),
        );
        Ok(own.optional()?.unwrap_or(0))
    }

    fn new_list(&self, list: &ReadingList, session: Option<&str>) -> Result<Id> {
        self.sql.execute(
            "INSERT INTO reading_lists(scope,session,at,document) VALUES(?,?,?,?)",
            params![list.scope, session, self.now, json!(list)],
        )?;
        Ok(self.sql.last_insert_rowid())
    }

    fn latest_list(&self, id: Id, n: u32) -> Result<Summary> {
        let summary = self.active(id)?;
        if summary.latest_revision != n {
            return Err(Conflict::Superseded(n, summary.latest_revision).into());
        }
        Ok(summary)
    }
}

impl Reader {
    fn list_of(&self, target: &Target, session: Option<&str>) -> Result<Id> {
        let found = match target {
            Target::List { scope, list } => self.sql.query_row(
                "SELECT id FROM reading_lists WHERE removed IS NULL AND id=? AND scope=?",
                params![list, scope],
                |r| r.get(0),
            ),
            Target::Scope { scope, .. } => self.sql.query_row(
                "SELECT id FROM reading_lists WHERE removed IS NULL AND scope=?
                 ORDER BY coalesce(session=?,0) DESC,at DESC,id DESC LIMIT 1",
                params![scope, session],
                |r| r.get(0),
            ),
            Target::Review { .. } => Err(rusqlite::Error::QueryReturnedNoRows),
        };
        found
            .optional()?
            .ok_or(Error::Missing(Missing::ReadingList))
    }

    fn stored_list(&self, id: Id) -> Result<ReadingList> {
        let mut list: ReadingList = from_value(self.list_column(id, "document")?)?;
        list.id = id;
        Ok(list)
    }

    fn list_checks(&self, id: Id) -> Result<BTreeMap<String, CheckOff>> {
        Ok(from_value(self.list_column(id, "checks")?)?)
    }

    fn list_partial(&self, id: Id) -> Result<Partial> {
        Ok(from_value(self.list_column(id, "partial")?)?)
    }

    fn list_column(&self, id: Id, column: &str) -> Result<Value> {
        let query = format!("SELECT {column} FROM reading_lists WHERE id=?");
        Ok(self.sql.query_row(&query, [id], |r| r.get(0))?)
    }
}

impl Db {
    fn list_session(&self, id: Id) -> Result<Option<String>> {
        let query = "SELECT session FROM reading_lists WHERE id=?";
        Ok(self.sql.query_row(query, [id], |r| r.get(0))?)
    }

    /// The reader's first entry begins a list, which has no id yet.
    fn append_list(
        &self,
        target: &Target,
        session: Option<&str>,
        reader: bool,
    ) -> Result<ReadingList> {
        match (self.list_of(target, session), target) {
            (Err(Error::Missing(_)), Target::Scope { scope, kind }) if reader => Ok(ReadingList {
                id: 0,
                scope: scope.clone(),
                kind: kind.clone(),
                title: "Reading list".into(),
                items: vec![],
            }),
            (id, _) => self.stored_list(id?),
        }
    }

    fn list_event(
        &self,
        list: &ReadingList,
        actor: &str,
        name: &str,
        mut data: Value,
    ) -> Result<()> {
        data["list"] = json!(list_id::format(list.id));
        self.sql.execute(
            "INSERT INTO events(scope,kind,actor,at,name,data) VALUES(?,?,?,?,?,?)",
            params![list.scope, list.kind, actor, self.now, name, data],
        )?;
        self.changed.set(true);
        Ok(())
    }
}
