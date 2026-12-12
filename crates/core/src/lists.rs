//! Reading lists belong to a review revision or directly to a scope.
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
                    db.bump_generation(review)?;
                    db.event(
                        review,
                        &call.actor(),
                        "item.removed",
                        json!({"revision":revision,"item":item}),
                    )?;
                    Some(review)
                }
                Target::Scope { scope, kind } => {
                    let mut list = db.scope_list(&scope, &kind)?;
                    remove(&mut list.items)?;
                    let mut checks = db.list_checks(&scope)?;
                    checks.remove(&item);
                    db.sql.execute(
                        "UPDATE reading_lists SET document=?,checks=? WHERE scope=?",
                        params![json!(list), json!(checks), scope],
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
        scope: String,
        items: Vec<Item>,
        snapshot: Revision,
    ) -> Result<Vec<Item>> {
        self.append(
            Caller::Owner,
            key,
            Target::Scope {
                scope,
                kind: "code".into(),
            },
            items,
            Some(snapshot),
        )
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
                let (scope, kind, revision, previous, version) = match &target {
                    Target::Review { review, revision } => {
                        let summary = db.latest_list(*review, *revision)?;
                        (
                            summary.scope,
                            db.kind(&summary.kind)?,
                            Some(db.revision(*review, *revision)?),
                            Vec::new(),
                            0,
                        )
                    }
                    Target::Scope { scope, kind } => {
                        let list = db.append_list(scope, kind, reader)?;
                        (
                            scope.clone(),
                            db.kind(kind)?,
                            None,
                            list.items,
                            db.list_version(scope, false)?,
                        )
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
            kind.prepare_items(
                &scope,
                revision.as_ref().or(snapshot.as_ref()),
                ItemSource::Addition(existing),
                &mut items,
            )?;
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
                Target::Scope { scope, kind } => {
                    if db.list_version(&scope, false)? != version {
                        return Err(Conflict::StaleList.into());
                    }
                    let mut list = db.append_list(&scope, &kind, reader)?;
                    if overlaps(&list.items, &items) {
                        return Err(Conflict::StaleList.into());
                    }
                    append_items(&mut list.items, &items);
                    db.sql.execute(
                        "INSERT INTO reading_lists(document,scope,checks) VALUES(?,?, '{}')
                        ON CONFLICT(scope) DO UPDATE SET document=excluded.document",
                        params![json!(list), scope],
                    )?;
                    db.list_event(&list, &actor, "items.added", json!({"items":ids}))?;
                    None
                }
            };
            call.save(db, owner, items)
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
                let kind = db.kind(&list.kind)?;
                let version = db.list_version(&list.scope, true)?;
                let previous = match db.reading_list(&list.scope) {
                    Ok(old) if old.kind == list.kind => old.items,
                    Ok(old) if !reader_items(&old.items).is_empty() => {
                        return Err(Conflict::ReaderItems.into());
                    }
                    Ok(_) => vec![],
                    Err(Error::Missing(Missing::ReadingList)) => vec![],
                    Err(error) => return Err(error),
                };
                Ok(Continue((call, kind, list, version, previous)))
            })
            .await?;
        let (call, kind, mut list, version, previous) = match plan {
            Break(result) => return Ok(result),
            Continue(plan) => plan,
        };
        let author = call.author();
        let (list, retained, moved) = blocking(move || {
            let keep = reader_items(&previous);
            if keep.is_empty() {
                let source = if previous.is_empty() {
                    ItemSource::New
                } else {
                    ItemSource::Addition(&previous)
                };
                kind.prepare_items(&list.scope, None, source, &mut list.items)?;
            } else {
                merge_reader_items(
                    kind.as_ref(),
                    &list.scope,
                    None,
                    &mut list.items,
                    &keep,
                    ItemSource::Addition(&previous),
                )?;
            }
            validate_items(&list.items)?;
            // A standalone list has no pinned snapshot. Identity continues
            // only for the same id and prepared target, regardless of title.
            let targets: BTreeMap<_, _> = list.items.iter().map(|i| (&i.id, &i.target)).collect();
            let retained: Vec<_> = previous
                .into_iter()
                .filter(|i| targets.get(&i.id).copied() == Some(&i.target))
                .collect();
            attribute(&mut list.items, &retained, &author);
            let moved = json!(section_moves(&retained, &list.items));
            let ids: BTreeSet<_> = retained.into_iter().map(|i| i.id).collect();
            Ok((list, ids, moved))
        })
        .await?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            if db.list_version(&list.scope, true)? != version {
                return Err(Conflict::StaleList.into());
            }
            let mut checks = BTreeMap::new();
            if !retained.is_empty() {
                checks = db.list_checks(&list.scope)?;
                checks.retain(|id, _| retained.contains(id));
            }
            db.sql.execute(
                "INSERT OR REPLACE INTO reading_lists(scope,document,checks) VALUES(?,?,?)",
                params![list.scope, json!(list), json!(checks)],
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
        scope: String,
    ) -> Result<()> {
        self.remove_list(Caller::Agent(AgentSession::new(session)?), key, scope)
            .await
    }

    pub async fn remove_own_reading_list(&self, key: Option<String>, scope: String) -> Result<()> {
        self.remove_list(Caller::Owner, key, scope).await
    }

    async fn remove_list(&self, caller: Caller, key: Option<String>, scope: String) -> Result<()> {
        let call = Call::with_caller(caller, "remove_reading_list", key, &scope)?;
        self.run(move |db| {
            if let Some(result) = call.replay(db)? {
                return Ok(result);
            }
            let list = db.reading_list(&scope)?;
            if matches!(call.caller, Caller::Agent(_))
                && list
                    .items
                    .iter()
                    .any(|i| matches!(i.added_by, Some(Author::Human { .. })))
            {
                return Err(Conflict::ReaderItems.into());
            }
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

    /// Apply a checkbox action to the prepared target shown in the owner view.
    pub async fn check_item(
        &self,
        destination: Target,
        item: String,
        expected: Value,
        read: bool,
    ) -> Result<()> {
        match destination {
            Target::Review { review, revision } => {
                self.set_review_check(review, revision, item, Some(expected), read)
                    .await
            }
            Target::Scope { scope, .. } => {
                self.set_list_check(scope, item, Some(expected), read).await
            }
        }
    }

    /// Check by current id. For a previously displayed item use [Self::check_item].
    pub async fn check_list_item(&self, scope: String, item: String, read: bool) -> Result<()> {
        self.set_list_check(scope, item, None, read).await
    }

    async fn set_list_check(
        &self,
        scope: String,
        item: String,
        expected: Option<Value>,
        read: bool,
    ) -> Result<()> {
        self.run(move |db| {
            db.changed.set(true);
            require_item(&db.reading_list(&scope)?.items, &item, expected.as_ref())?;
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

pub(super) fn require_item(items: &[Item], id: &str, expected: Option<&Value>) -> Result<()> {
    let item = items
        .iter()
        .find(|i| i.id == id)
        .ok_or(Error::Missing(Missing::Item))?;
    if expected.is_some_and(|target| target != &item.target) {
        return Err(Conflict::StaleItem.into());
    }
    Ok(())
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
    fn list_version(&self, scope: &str, include_additions: bool) -> Result<i64> {
        Ok(self.sql.query_row(
            "SELECT coalesce(max(seq),0) FROM events WHERE scope=? AND review IS NULL
             AND (name IN ('reading_list.set','reading_list.removed') OR (? AND name IN ('items.added','item.removed')))",
            params![scope, include_additions], |r| r.get(0),
        )?)
    }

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

    fn append_list(&self, scope: &str, kind: &str, reader: bool) -> Result<ReadingList> {
        match self.reading_list(scope) {
            Err(Error::Missing(Missing::ReadingList)) if reader => Ok(ReadingList {
                scope: scope.into(),
                kind: kind.into(),
                title: "Reading list".into(),
                items: vec![],
            }),
            Ok(list) if list.kind != kind => Err(Error::Missing(Missing::ReadingList)),
            other => other,
        }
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
