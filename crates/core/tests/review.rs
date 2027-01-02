use rvw_core::*;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::Duration,
};

#[derive(Default)]
struct Sample {
    alternate: bool,
    prepares: AtomicI64,
    entered: tokio::sync::Notify,
    pause: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    pause_items: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    number_ids: AtomicBool,
    fail_pin: AtomicBool,
    pin_calls: AtomicI64,
    pinned: tokio::sync::Notify,
    pause_cleanup: AtomicBool,
    fail_cleanup: AtomicBool,
    named: std::sync::Mutex<Vec<Id>>,
}
impl Kind for Sample {
    fn name(&self) -> &str {
        if self.alternate {
            "alternate"
        } else {
            "sample"
        }
    }

    fn options(&self, _: &str) -> OptionSets {
        let choice = |id: &str, label: &str| Choice {
            id: id.into(),
            label: label.into(),
            detail: None,
        };
        OptionSets {
            sets: std::collections::BTreeMap::from([
                (
                    "approve_or_reject".into(),
                    vec![
                        choice("approve", "Approve"),
                        choice("reject", "Request changes"),
                    ],
                ),
                ("seen".into(), vec![choice("seen", "Seen")]),
            ]),
            blocking: "approve_or_reject".into(),
            non_blocking: "seen".into(),
        }
    }

    fn schemas(&self) -> Schemas {
        Schemas {
            payload: json!({"type":"string"}),
            target: json!({"type":"string"}),
            anchor: json!({"type":"string"}),
            response: json!({"type":"null"}),
        }
    }

    fn prepare(&self, request: Prepare<'_>) -> Result<Prepared> {
        self.prepares.fetch_add(1, Ordering::SeqCst);
        if request.payload == "panic" {
            panic!("preparation fault");
        }
        if request.payload == "slow" {
            let release = self.pause.lock().unwrap().take().unwrap();
            self.entered.notify_one();
            release
                .recv_timeout(Duration::from_secs(5))
                .expect("release preparation");
        }
        let payload = request.payload;
        let identity = payload
            .get("identity")
            .unwrap_or(&payload)
            .as_str()
            .ok_or(Error::Invalid("Expected a name".into()))?
            .to_owned();
        Ok(Prepared {
            payload,
            rules: json!({"edition":request.number}),
            settings_warnings: vec![],
            require_blocking: identity == "strict",
            require_read: identity == "strict",
            identity: Some(identity),
        })
    }

    fn prepare_items(
        &self,
        _: &str,
        revision: Option<&Revision>,
        source: ItemSource<'_>,
        items: &mut [Item],
    ) -> Result<ItemChanges> {
        let pause = self.pause_items.lock().unwrap().take();
        if let Some(pause) = pause {
            self.entered.notify_one();
            pause.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        let existing = match source {
            ItemSource::Addition(existing) => existing,
            _ => &[],
        };
        let mut used: std::collections::BTreeSet<_> = existing
            .iter()
            .chain(items.iter())
            .map(|i| i.id.clone())
            .collect();
        let mut next = 1;
        let mut result = ItemChanges::default();
        for item in items.iter_mut() {
            let Some(target) = item.target.as_str() else {
                return Err(Error::Invalid("Invalid target".into()));
            };
            let target = target.trim_start_matches("./").to_owned();
            item.target = json!(target);
            if item.id.is_empty() {
                if self.number_ids.load(Ordering::SeqCst) {
                    loop {
                        item.id = format!("it_{next}");
                        next += 1;
                        if used.insert(item.id.clone()) {
                            break;
                        }
                    }
                } else {
                    item.id = format!("item-{target}");
                }
            }
            if matches!(source, ItemSource::Inherited(_))
                && let Some(new) = revision.and_then(|r| r.payload["changed"].get(&item.id))
            {
                item.target = if new.is_null() {
                    json!(format!("gone:{target}"))
                } else {
                    new.clone()
                };
                result.changed.insert(item.id.clone());
            }
        }
        if revision.is_some_and(|r| r.payload == "partial")
            && !items.iter().any(|i| i.target == "time.rs")
        {
            result
                .warnings
                .push(json!({"code":"unlisted_changes","paths":["time.rs"]}));
        }
        Ok(result)
    }

    fn pin(&self, _: &str, id: Id, revision: &Revision) -> Result<()> {
        self.pin_calls.fetch_add(1, Ordering::SeqCst);
        if revision.payload == "permanent" {
            return Err(Error::Permanent("commit unavailable".into()));
        }
        if revision.payload == "pin_panic" {
            panic!("pin panic");
        }
        if revision.payload == "pin_pause" && self.pause.lock().unwrap().is_some() {
            let release = self.pause.lock().unwrap().take().unwrap();
            self.entered.notify_one();
            release
                .recv_timeout(Duration::from_secs(5))
                .expect("release pin");
        }
        if self.fail_pin.load(Ordering::SeqCst) {
            return Err(Error::Invalid("pin fault".into()));
        }
        let mut named = self.named.lock().unwrap();
        if !named.contains(&id) {
            named.push(id);
        }
        self.pinned.notify_one();
        Ok(())
    }

    fn cleanup(&self, _: &str, id: Id) -> Result<()> {
        if self.pause_cleanup.swap(false, Ordering::SeqCst) {
            let release = self.pause.lock().unwrap().take().unwrap();
            release
                .recv_timeout(Duration::from_secs(5))
                .expect("release cleanup");
        }
        if self.fail_cleanup.load(Ordering::SeqCst) {
            return Err(Error::Invalid("cleanup fault".into()));
        }
        self.named.lock().unwrap().retain(|&n| n != id);
        Ok(())
    }

    fn anchor(&self, _: &str, _: Option<&Revision>, data: Value) -> Result<Anchor> {
        if data == "pause" {
            let pause = self.pause.lock().unwrap().take();
            if let Some(pause) = pause {
                self.entered.notify_one();
                pause.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        }
        let summary = data
            .as_str()
            .ok_or(Error::Invalid("Expected a position".into()))?
            .to_owned();
        Ok(Anchor {
            summary,
            quote: Some("expired".into()),
            source: None,
            data,
        })
    }

    fn remap(
        &self,
        _: &str,
        _: &Revision,
        to: &Revision,
        original: &Anchor,
    ) -> Result<Option<Anchor>> {
        if original.summary == "survives" {
            return Ok(Some(Anchor {
                summary: format!("moved to {}", to.number),
                ..original.clone()
            }));
        }
        Ok(None)
    }
}

#[derive(Clone, Default)]
struct Clock(Arc<AtomicI64>);
impl Clock {
    fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
    async fn open(&self, path: impl AsRef<std::path::Path>) -> Store {
        let time = self.0.clone();
        Store::open(
            path,
            vec![Arc::new(Sample::default())],
            Settings {
                clock: Arc::new(move || time.load(Ordering::SeqCst)),
                ..Settings::default()
            },
        )
        .await
        .unwrap()
    }
    async fn memory(&self) -> Store {
        self.open(":memory:").await
    }
}

fn input(name: &str) -> Submission {
    Submission {
        scope: "example".into(),
        kind: "sample".into(),
        agent: "testing".into(),
        mode: Mode::Blocking,
        follows: None,
        title: "Sessions".into(),
        why: String::new(),
        summary: "Expiry".into(),
        payload: json!(name),
        items: vec![Item {
            added_by: None,
            origin: None,
            id: "it_1".into(),
            section: Some("high".into()),
            note: "check".into(),
            target: json!("session.rs 41-97"),
        }],
        options: None,
    }
}

fn extra(id: &str) -> Item {
    Item {
        id: id.into(),
        added_by: None,
        origin: None,
        section: None,
        note: "Clock source".into(),
        target: json!("time.rs"),
    }
}

async fn submit(db: &Store, name: &str) -> Id {
    db.submit("s".into(), Some(name.into()), input(name))
        .await
        .unwrap()
        .review
}
fn next(id: Id) -> RevisionInput {
    RevisionInput {
        review: id,
        payload: json!("second"),
        why: String::new(),
        notes: "fix".into(),
        items: None,
        options: None,
        addresses: vec![],
    }
}
async fn comment(db: &Store, id: Id) -> Id {
    db.comment(
        Target::Review {
            review: id,
            revision: 1,
        },
        json!("session.rs 61-64"),
        "Delete it".into(),
        true,
        false,
    )
    .await
    .unwrap()
}
async fn matches_answer(db: &Store, tree: &str, id: Id, n: u32, option: &str) -> bool {
    db.gate("example".into(), tree.into(), id, n, option.into())
        .await
        .unwrap()
}

async fn approve(db: &Store, id: Id, n: u32) {
    db.respond(id, n, "approve".into(), None, Value::Null)
        .await
        .unwrap();
}
async fn poll(db: &Store, id: Id, until: Until) -> Feedback {
    db.wait(
        "s".into(),
        Watch::Reviews(vec![id]),
        None,
        until,
        Duration::ZERO,
    )
    .await
    .unwrap()
}
fn names(page: &Feedback) -> Vec<&str> {
    page.events.iter().map(|e| e.name.as_str()).collect()
}

#[tokio::test]
async fn start_thread_rechecks_the_revision_and_retry_in_the_write_transaction() {
    for action in ["revise", "close", "retry"] {
        let kind = Arc::new(Sample::default());
        let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
            .await
            .unwrap();
        let review = submit(&db, "first").await;
        let start = || {
            let db = db.clone();
            async move {
                db.start_thread(
                    "helper".into(),
                    Some("why".into()),
                    Target::Review {
                        review,
                        revision: 1,
                    },
                    json!("pause"),
                    "Question".into(),
                    None,
                )
                .await
            }
        };
        let (release, pause) = std::sync::mpsc::channel();
        *kind.pause.lock().unwrap() = Some(pause);
        let task = tokio::spawn(start());
        tokio::time::timeout(Duration::from_secs(5), kind.entered.notified())
            .await
            .unwrap();
        let other = match action {
            "revise" => {
                db.revise("s".into(), None, next(review)).await.unwrap();
                None
            }
            "close" => {
                db.close(review).await.unwrap();
                None
            }
            _ => Some(start().await.unwrap()),
        };
        release.send(()).unwrap();
        let result = task.await.unwrap();
        let threads = db.threads(review).await.unwrap();
        if let Some(id) = other {
            assert_eq!(result.unwrap(), id);
            assert_eq!(threads.len(), 1);
            assert_eq!(
                names(&poll(&db, review, Until::Actionable).await),
                ["thread.created"]
            );
        } else {
            assert!(matches!(
                result,
                Err(Error::Conflict(Conflict::Stale(_) | Conflict::Ended))
            ));
            assert!(threads.is_empty());
        }
    }
}

#[tokio::test]
async fn start_thread_keeps_pending_answers_private_and_marks_new_activity_after_delivery() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let review = submit(&db, "first").await;
    let target = Target::Review {
        review,
        revision: 1,
    };
    let start = |key: &str| {
        db.start_thread(
            "helper".into(),
            Some(key.into()),
            target.clone(),
            json!("survives"),
            "Why?".into(),
            None,
        )
    };
    db.hold_comments(review, true).await.unwrap();
    comment(&db, review).await;
    approve(&db, review, 1).await;
    let before = poll(&db, review, Until::Any).await.cursor;
    let first = start("first").await.unwrap();
    let state = db.view(review, None).await.unwrap();
    assert_eq!(state.held_comments, 1);
    assert!(state.entry.held.is_some());
    let events = poll(&db, review, Until::Actionable).await;
    assert_eq!(names(&events), ["thread.created"]);
    assert!(events.reviews[&review].response.is_none());
    assert!(
        db.wait(
            "helper".into(),
            Watch::Reviews(vec![review]),
            before,
            Until::Actionable,
            Duration::ZERO
        )
        .await
        .unwrap()
        .events
        .is_empty()
    );
    clock.advance(60_000);
    assert_eq!(db.get(review).await.unwrap().status, Status::Responded);
    db.opened(review, None).await.unwrap();
    assert_eq!(start("first").await.unwrap(), first);
    assert!(!db.view(review, None).await.unwrap().entry.new_activity);
    assert_ne!(start("second").await.unwrap(), first);
    assert!(db.view(review, None).await.unwrap().entry.new_activity);
    db.close(review).await.unwrap();
    assert!(matches!(
        start("late").await,
        Err(Error::Conflict(Conflict::Ended))
    ));
    assert_eq!(start("first").await.unwrap(), first);
    db.remove(review).await.unwrap();
    assert!(matches!(start("first").await, Err(Error::Removed)));
}

#[tokio::test]
async fn two_revisions_step_by_step() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let mut submission = input("first");
    submission.items.push(extra("it_2"));
    let id = db
        .submit("s".into(), None, submission)
        .await
        .unwrap()
        .review;
    let first = db.view(id, None).await.unwrap();
    assert_eq!(first.entry.review.status, Status::Pending);
    assert_eq!(first.entry.review.mode, Mode::Blocking);
    assert_eq!(first.entry.review.items.unread, 2);
    assert_eq!(first.revision.items.len(), 2);
    assert_eq!(first.revision.items[0].section.as_deref(), Some("high"));
    assert_eq!(first.revision.items[1].section, None);
    assert_eq!(first.revision.options[0].label, "Approve");
    assert_eq!(first.revision.options[1].label, "Request changes");
    assert_eq!(first.revision.rules, json!({"edition":1}));
    assert_eq!(db.inbox().await.unwrap().0.len(), 1);

    db.check(id, 1, "it_2".into(), true).await.unwrap();
    let thread = comment(&db, id).await;
    let page = poll(&db, id, Until::Actionable).await;
    assert_eq!(names(&page), ["thread.created"]);
    assert_eq!(page.events[0].data["thread"]["anchor"]["quote"], "expired");
    assert_eq!(page.reviews[&id].open_threads, 1);
    assert_eq!(page.reviews[&id].items.read, 1);
    approve(&db, id, 1).await;
    assert_eq!(
        db.inbox().await.unwrap().1[0].held.as_ref().unwrap().due,
        Some(15000)
    );
    assert!(db.get(id).await.unwrap().response.is_none());
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted", "thread.created"]
    );
    assert!(!matches_answer(&db, "first", id, 1, "approve").await);

    clock.advance(5000);
    let mut revision = next(id);
    revision.payload = json!({"identity":"second","changed":{"it_1":"session.rs 41-110"}});
    revision.addresses.push(thread);
    db.revise("s".into(), Some("2".into()), revision)
        .await
        .unwrap();
    let second = db.view(id, None).await.unwrap();
    assert_eq!(second.revision.number, 2);
    assert_eq!(second.revision.items.len(), 2);
    assert!(second.revision.changed.contains("it_1"));
    assert!(!second.checks.contains_key("it_1"));
    assert!(second.checks["it_2"].carried);
    assert!(second.threads[0].outdated);
    assert_eq!(second.threads[0].state, State::Addressed);
    assert_eq!(second.threads[0].addressed_in, Some(2));
    assert_eq!(second.revision.options, first.revision.options);
    assert_eq!(db.inbox().await.unwrap().0.len(), 1);
    let inspected = db.get_review_at(id, Some(1)).await.unwrap();
    assert!(inspected.response.is_none());
    assert!(!inspected.threads[0].outdated);
    assert_eq!(inspected.threads[0].state, State::Addressed);

    clock.advance(10000);
    let page = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            page.cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["response.set"]);
    assert_eq!(page.events[0].data["revision"], 1);
    assert_eq!(page.reviews[&id].status, Status::Pending);
    assert_eq!(page.reviews[&id].latest_revision, 2);
    assert!(page.reviews[&id].response.is_none());
    let inspected = db.get_review_at(id, Some(1)).await.unwrap();
    assert_eq!(inspected.response.unwrap().revision, 1);
    assert_eq!(inspected.revision.rules, first.revision.rules);
    assert_eq!(inspected.review.latest_revision, 2);
    assert!(inspected.review.response.is_none());
    for name in ["first", "second"] {
        assert!(!matches_answer(&db, name, id, 2, "approve").await);
    }

    db.check(id, 2, "it_1".into(), true).await.unwrap();
    approve(&db, id, 2).await;
    assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
    clock.advance(15000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
    assert!(db.inbox().await.unwrap().0.is_empty());
    assert!(matches_answer(&db, "second", id, 2, "approve").await);

    clock.advance(604800000);
    let old = db.view(id, Some(1)).await.unwrap();
    assert_eq!(old.revision.items, first.revision.items);
    assert_eq!(old.revision.rules, first.revision.rules);
    assert_eq!(old.checks.len(), 1);
    assert!(!old.checks["it_2"].carried);
    assert_eq!(old.threads[0].anchor.summary, "session.rs 61-64");
    assert!(!old.threads[0].outdated);
    assert_eq!(old.response.unwrap().option.unwrap().id, "approve");
}

#[tokio::test]
async fn flags_follow_delivered_reviews_and_stay_private() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "flag").await;
    db.set_flag(id, true).await.unwrap();
    assert!(db.inbox().await.unwrap().0[0].flagged);
    db.set_flag(id, false).await.unwrap();
    let answer = || ReaderAnswer {
        option: Some("approve".into()),
        displayed: None,
        note: None,
        flag: Some(true),
    };
    db.respond_from(None, id, 1, answer(), Value::Null)
        .await
        .unwrap();
    assert!(!db.view(id, None).await.unwrap().entry.flagged);
    let held = || async { db.view(id, None).await.unwrap().entry.held.unwrap() };
    assert!(held().await.flag);
    db.undo(id).await.unwrap();
    approve(&db, id, 1).await;
    assert!(!held().await.flag);
    clock.advance(15000);
    assert!(!db.view(id, None).await.unwrap().entry.flagged);

    db.revise("s".into(), None, next(id)).await.unwrap();
    db.respond_from(None, id, 2, answer(), Value::Null)
        .await
        .unwrap();
    clock.advance(15000);
    assert!(db.inbox().await.unwrap().1[0].flagged);
    let snapshot = json!(db.get_review(id).await.unwrap());
    assert!(snapshot["review"].get("flagged").is_none());
    assert!(snapshot["response"].get("flag").is_none());
    db.revise("s".into(), None, next(id)).await.unwrap();
    assert!(db.inbox().await.unwrap().0[0].flagged);
    // Opening an older revision leaves the notice of the latest in place.
    db.opened(id, Some(2)).await.unwrap();
    assert!(!db.inbox().await.unwrap().0[0].opened);
    db.opened(id, None).await.unwrap();
    assert!(db.inbox().await.unwrap().0[0].opened);
    let mut clear = answer();
    clear.flag = Some(false);
    db.respond_from(None, id, 3, clear, Value::Null)
        .await
        .unwrap();
    assert!(!db.view(id, None).await.unwrap().entry.flagged);
    db.set_flag(id, true).await.unwrap();
    db.undo(id).await.unwrap();
    assert!(db.view(id, None).await.unwrap().entry.flagged);
}

#[tokio::test]
async fn push_skips_held_comments_and_only_the_claimant_answers() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    let target = Target::Review {
        review: id,
        revision: 1,
    };
    assert!(
        db.comment(target.clone(), json!("line"), "".into(), false, false)
            .await
            .is_err()
    );
    db.hold_comments(id, true).await.unwrap();
    let first = comment(&db, id).await;
    db.human_reply(first, "Second".into(), false).await.unwrap();
    let thread = db
        .comment(target, json!("line"), "".into(), false, true)
        .await
        .unwrap();
    let third = comment(&db, id).await;
    let view = db.view(id, None).await.unwrap();
    assert!(view.entry.hold_comments);
    assert_eq!(view.held_comments, 3);
    assert_eq!(view.entry.review.status, Status::Pending);
    assert!(view.entry.review.response.is_none());
    assert_eq!(db.threads(id).await.unwrap().len(), 1);
    let pushes = poll(&db, id, Until::Push).await;
    assert_eq!(names(&pushes), ["thread.created"]);
    assert_eq!(pushes.events[0].data["thread"]["comments"][0]["push"], true);
    assert_eq!(
        names(&poll(&db, id, Until::Actionable).await),
        ["thread.created"]
    );
    let answer = |claim| Reply {
        thread,
        claim,
        body: Some("Answer".into()),
        ..Default::default()
    };
    assert!(db.reply("a".into(), None, answer(false)).await.is_err());
    db.reply("a".into(), None, answer(true)).await.unwrap();
    assert!(db.reply("b".into(), None, answer(true)).await.is_err());
    db.reply(
        "a".into(),
        None,
        Reply {
            thread,
            release: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        db.reply("b".into(), None, answer(true)).await,
        Err(Error::Conflict(Conflict::PushAnswered))
    ));
    assert!(poll(&db, id, Until::Push).await.timed_out);
    assert!(names(&poll(&db, id, Until::Any).await).contains(&"thread.created"));
    db.publish(id).await.unwrap();
    let all = poll(&db, id, Until::Actionable).await;
    let published = &all.events[all.events.len() - 3..];
    assert_eq!(published[0].data["thread"]["id"], thread_id::format(first));
    assert_eq!(published[1].data["comment"]["body"], "Second");
    assert_eq!(published[2].data["thread"]["id"], thread_id::format(third));
    // Reopened by the person, one agent can answer again.
    for _ in 0..2 {
        db.resolve(thread, true).await.unwrap();
        db.resolve(thread, false).await.unwrap();
        db.reply("b".into(), None, answer(true)).await.unwrap();
        assert!(matches!(
            db.reply("a".into(), None, answer(true)).await,
            Err(Error::Claimed(_))
        ));
        let release = Reply {
            thread,
            release: true,
            ..Default::default()
        };
        db.reply("b".into(), None, release).await.unwrap();
        assert!(matches!(
            db.reply("a".into(), None, answer(true)).await,
            Err(Error::Conflict(Conflict::PushAnswered))
        ));
    }
    // Follow-ups can be discussed, without re-queuing the original push.
    db.human_reply(thread, "And this?".into(), false)
        .await
        .unwrap();
    db.publish(id).await.unwrap();
    assert!(poll(&db, id, Until::Push).await.timed_out);
    db.reply("b".into(), None, answer(true)).await.unwrap();
    // An ordinary thread can still be claimed after another agent replied.
    let ordinary = |claim| Reply {
        thread: first,
        ..answer(claim)
    };
    db.reply("a".into(), None, ordinary(false)).await.unwrap();
    db.reply("b".into(), None, ordinary(true)).await.unwrap();
    assert!(
        db.wait(
            "b".into(),
            Watch::Reviews(vec![id]),
            pushes.cursor,
            Until::Push,
            Duration::ZERO
        )
        .await
        .unwrap()
        .timed_out
    );
}

#[tokio::test]
async fn a_published_clarification_does_not_answer_a_push() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    let thread = db
        .comment(on_review(id), json!("line"), "Why?".into(), false, true)
        .await
        .unwrap();
    db.human_reply(thread, "I mean the early return.".into(), false)
        .await
        .unwrap();
    assert_eq!(db.threads(id).await.unwrap()[0].comments.len(), 2);
    let pushes = poll(&db, id, Until::Push).await;
    assert_eq!(names(&pushes), ["thread.created"]);
    assert_eq!(
        pushes.events[0].data["thread"]["id"],
        thread_id::format(thread)
    );
}

#[tokio::test]
async fn push_pages_pass_a_busy_thread_then_recover_it_once_after_expiry() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "a").await;
    let push = |n: usize| db.comment(on_review(id), json!("line"), n.to_string(), false, true);
    let busy = push(0).await.unwrap();
    let closed = push(1).await.unwrap();
    db.reply(
        "other".into(),
        None,
        Reply {
            thread: busy,
            claim: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    db.resolve(closed, true).await.unwrap();
    for n in 2..103 {
        push(n).await.unwrap();
    }
    let wait = |cursor| {
        db.wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            cursor,
            Until::Push,
            Duration::ZERO,
        )
    };
    let page = wait(None).await.unwrap();
    assert!(page.more);
    let bodies = |page: &Feedback| {
        page.events
            .iter()
            .map(|e| {
                e.data["thread"]["comments"][0]["body"]
                    .as_str()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(bodies(&page), (2..102).collect::<Vec<_>>());
    let last = wait(page.cursor).await.unwrap();
    assert!(!last.more);
    assert_eq!(bodies(&last), [102]);
    clock.advance(1_800_000);
    let recovered = wait(last.cursor).await.unwrap();
    assert_eq!(bodies(&recovered), [0]);
    db.resolve(closed, false).await.unwrap();
    let reopened = wait(recovered.cursor).await.unwrap();
    assert_eq!(bodies(&reopened), [1]);
    assert!(wait(reopened.cursor).await.unwrap().timed_out);
    db.close(id).await.unwrap();
    assert_eq!(names(&wait(None).await.unwrap()), ["review.closed"]);
    let other = submit(&db, "b").await;
    db.comment(on_review(other), json!("line"), String::new(), false, true)
        .await
        .unwrap();
    db.withdraw("s".into(), None, other).await.unwrap();
    assert_eq!(
        names(&poll(&db, other, Until::Push).await),
        ["review.withdrawn"]
    );
}

#[tokio::test]
async fn undo_replacement_and_drafts() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "a").await;
    db.hold_comments(id, true).await.unwrap();
    let thread = comment(&db, id).await;
    db.human_reply(thread, "And test".into(), false)
        .await
        .unwrap();
    approve(&db, id, 1).await;
    db.undo(id).await.unwrap();
    clock.advance(15000);
    assert!(db.threads(id).await.unwrap().is_empty());
    let snapshot = db.get_review(id).await.unwrap();
    assert!(snapshot.threads.is_empty());
    assert!(snapshot.review.response.is_none());
    assert_eq!(db.get(id).await.unwrap().open_threads, 0);
    assert!(poll(&db, id, Until::Actionable).await.timed_out);
    assert!(db.view(id, None).await.unwrap().threads[0].comments[0].draft);
    assert!(
        db.reply(
            "s".into(),
            Some("guess".into()),
            Reply {
                thread,
                claim: true,
                ..Reply::default()
            }
        )
        .await
        .is_err()
    );

    approve(&db, id, 1).await;
    clock.advance(12000);
    db.respond(id, 1, "reject".into(), Some("fix".into()), Value::Null)
        .await
        .unwrap();
    clock.advance(14999);
    assert!(poll(&db, id, Until::Actionable).await.timed_out);
    clock.advance(1);
    assert!(db.undo(id).await.is_err());
    let page = poll(&db, id, Until::Actionable).await;
    assert_eq!(
        names(&page),
        ["thread.created", "comment.added", "response.set"]
    );
    assert_eq!(
        page.reviews[&id]
            .response
            .as_ref()
            .unwrap()
            .option
            .as_ref()
            .unwrap()
            .id,
        "reject"
    );
    assert!(matches!(
        db.threads(id).await.unwrap()[0].comments[0].by,
        Author::Human {
            assistant_drafted: true
        }
    ));
    assert!(!matches_answer(&db, "a", id, 1, "approve").await);
    assert!(matches!(
        db.respond(id, 1, "approve".into(), None, Value::Null).await,
        Err(Error::Conflict(Conflict::Answered))
    ));
}

#[test]
fn decision_uses_the_published_review_id_format() {
    let parse = |id| {
        serde_json::from_value::<ReviewDecision>(json!({"review_id":id,"revision":1,"close":true}))
    };
    assert_eq!(parse("rv_0ab").unwrap().review, 0xab);
    for id in ["rv_+ab", "rv_AB", "rv_1A", "rv_0", "rv_", "rv_-1", "th_1"] {
        assert!(parse(id).is_err(), "{id}");
    }
}

#[tokio::test]
async fn agent_decision_checks_the_revision_choice_and_reading_policy_before_closing() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "strict").await;
    let mut close = ReviewDecision {
        review: id,
        revision: 1,
        option: Some("approve".into()),
        note: Some("Looks good.".into()),
        close: true,
    };
    let attempt = |input| db.record_decision("s".into(), Some("finish".into()), input);
    assert!(matches!(
        attempt(close.clone()).await,
        Err(Error::Precondition(Precondition::ReadAllItems))
    ));
    close.option = None;
    assert!(matches!(
        attempt(close.clone()).await,
        Err(Error::Precondition(Precondition::ReadAllItems))
    ));
    assert!(matches!(
        attempt(ReviewDecision {
            note: None,
            close: false,
            ..close.clone()
        })
        .await,
        Err(Error::Invalid(_))
    ));
    close.option = Some("unknown".into());
    assert!(matches!(
        attempt(close.clone()).await,
        Err(Error::Missing(Missing::Option))
    ));
    assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
    assert!(poll(&db, id, Until::Response).await.events.is_empty());
    db.check(id, 1, "it_1".into(), true).await.unwrap();
    close.option = Some("approve".into());
    let closed = attempt(close.clone()).await.unwrap();
    assert_eq!(closed.status, Status::Closed);
    assert!(matches_answer(&db, "strict", id, 1, "approve").await);
    assert_eq!(json!(attempt(close.clone()).await.unwrap()), json!(closed));
    close.option = Some("reject".into());
    assert!(matches!(
        attempt(close.clone()).await,
        Err(Error::KeyConflict)
    ));
    assert_eq!(
        names(&poll(&db, id, Until::Response).await),
        ["response.set", "review.closed"]
    );
    assert!(poll(&db, id, Until::Actionable).await.events.is_empty());

    let id = submit(&db, "original").await;
    db.revise("s".into(), None, next(id)).await.unwrap();
    close.review = id;
    for option in [Some("approve".into()), None] {
        close.option = option;
        close.note = None;
        assert!(matches!(
            db.record_decision("s".into(), None, close.clone()).await,
            Err(Error::Conflict(Conflict::Superseded(..)))
        ));
    }
    assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
    assert!(poll(&db, id, Until::Response).await.events.is_empty());
}

#[tokio::test]
async fn agent_close_preserves_private_work_and_delivered_answers() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let close = |review, option: Option<&str>| {
        db.record_decision(
            "second".into(),
            None,
            ReviewDecision {
                review,
                revision: 1,
                option: option.map(str::to_owned),
                note: None,
                close: true,
            },
        )
    };
    let id = submit(&db, "held").await;
    approve(&db, id, 1).await;
    for choice in [None, Some("reject")] {
        assert!(matches!(
            close(id, choice).await,
            Err(Error::Conflict(Conflict::AnswerPending))
        ));
    }
    assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
    clock.advance(15000);
    assert!(matches!(
        close(id, Some("reject")).await,
        Err(Error::Conflict(Conflict::Answered))
    ));
    let original = db.get(id).await.unwrap();
    assert_eq!(original.status, Status::Responded);
    let closed = close(id, None).await.unwrap();
    assert_eq!(closed.status, Status::Closed);
    assert_eq!(json!(closed.response), json!(original.response));
    assert_eq!(
        names(&poll(&db, id, Until::Response).await),
        ["response.set", "review.closed"]
    );
    assert!(matches_answer(&db, "held", id, 1, "approve").await);

    for choice in [None, Some("reject")] {
        let id = submit(&db, choice.unwrap_or("no answer")).await;
        db.hold_comments(id, true).await.unwrap();
        comment(&db, id).await;
        let closed = close(id, choice).await.unwrap();
        assert_eq!(closed.status, Status::Closed);
        assert_eq!(closed.response.is_some(), choice.is_some());
        assert!(db.threads(id).await.unwrap().is_empty());
        assert!(db.view(id, None).await.unwrap().threads[0].comments[0].draft);
        assert!(matches!(
            close(id, None).await,
            Err(Error::Conflict(Conflict::Ended))
        ));
        db.publish(id).await.unwrap();
        assert_eq!(db.threads(id).await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn closing_delivers_with_drafts_but_withdrawing_keeps_them_private() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let a = submit(&db, "a").await;
    let b = submit(&db, "b").await;
    for id in [a, b] {
        db.hold_comments(id, true).await.unwrap();
        comment(&db, id).await;
        approve(&db, id, 1).await;
    }
    db.close(a).await.unwrap();
    db.withdraw("s".into(), Some("withdraw".into()), b)
        .await
        .unwrap();
    clock.advance(30000);
    assert_eq!(
        names(&poll(&db, a, Until::Actionable).await),
        ["thread.created", "response.set", "review.closed"]
    );
    assert_eq!(
        names(&poll(&db, b, Until::Response).await),
        ["review.withdrawn"]
    );
    assert!(matches_answer(&db, "a", a, 1, "approve").await);
    assert!(!matches_answer(&db, "b", b, 1, "approve").await);
    let history = db.view(b, None).await.unwrap();
    assert_eq!(history.entry.held.unwrap().due, None);
    assert!(history.threads[0].comments[0].draft);
    assert!(db.publish(b).await.is_err());
    assert!(db.threads(b).await.unwrap().is_empty());
    for id in [a, b] {
        assert!(matches!(
            db.revise("s".into(), Some(format!("rev{id}")), next(id))
                .await,
            Err(Error::Conflict(Conflict::Ended))
        ));
        assert!(db.mode(None, None, id, 1, Mode::NonBlocking).await.is_err());
    }
}

#[tokio::test]
async fn restart_drains_due_answers_and_retains_future_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let clock = Clock::default();
    let db = clock.open(&path).await;
    let a = submit(&db, "a").await;
    let b = submit(&db, "b").await;
    db.hold_comments(a, true).await.unwrap();
    comment(&db, a).await;
    approve(&db, a, 1).await;
    clock.advance(8000);
    approve(&db, b, 1).await;
    let cursor = poll(&db, a, Until::Any).await.cursor;
    db.shutdown().await;
    clock.advance(8000);
    let db = clock.open(&path).await;
    assert_eq!(submit(&db, "a").await, a);
    let page = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![a]),
            cursor,
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.created", "response.set"]);
    assert_eq!(db.get(b).await.unwrap().status, Status::Pending);
    assert_eq!(
        db.view(b, None).await.unwrap().entry.held.unwrap().due,
        Some(23000)
    );
    clock.advance(7000);
    assert!(matches_answer(&db, "b", b, 1, "approve").await);
    assert_eq!(
        names(&poll(&db, a, Until::Response).await),
        ["response.set"]
    );
}

#[tokio::test]
async fn changing_wait_set_preserves_each_position_and_replays() {
    let db = Clock::default().memory().await;
    let a = submit(&db, "a").await;
    comment(&db, a).await;
    let b = submit(&db, "b").await;
    let b_cursor = poll(&db, b, Until::Any).await.cursor;
    let both = Watch::Reviews(vec![a, b]);
    let page = db
        .wait(
            "s".into(),
            both.clone(),
            b_cursor.clone(),
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.created"]);
    assert_eq!(page.events[0].review, Some(a));
    let replay = db
        .wait(
            "s".into(),
            Watch::Session("s".into()),
            b_cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(page.events[0].seq, replay.events[0].seq);
    assert_eq!(page.cursor, replay.cursor);
    let empty = db
        .wait(
            "s".into(),
            both.clone(),
            page.cursor.clone(),
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert!(empty.timed_out);
    assert_eq!(empty.cursor, page.cursor);
    db.opened(a, None).await.unwrap();
    db.opened(a, None).await.unwrap();
    db.mode(None, None, b, 1, Mode::NonBlocking).await.unwrap();
    let page = db
        .wait(
            "s".into(),
            both.clone(),
            page.cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["review.mode_changed"]);
    db.close(a).await.unwrap();
    let end = db
        .wait(
            "s".into(),
            both.clone(),
            page.cursor,
            Until::Response,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&end), ["review.closed"]);
    db.remove(a).await.unwrap();
    assert!(matches!(
        db.get_review_at(a, Some(1)).await,
        Err(Error::Missing(Missing::Review))
    ));
    let removed = db
        .wait("s".into(), both, end.cursor, Until::Any, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(removed.removed, [a]);
    assert!(matches!(
        db.submit("s".into(), Some("a".into()), input("a")).await,
        Err(Error::Removed)
    ));
    assert!(!removed.timed_out);
    assert!(
        db.wait(
            "s".into(),
            Watch::Reviews(vec![b]),
            Some("garbage".into()),
            Until::Any,
            Duration::ZERO
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn pagination_and_order_across_reviews() {
    let db = Clock::default().memory().await;
    let ids = [submit(&db, "a").await, submit(&db, "b").await];
    for i in 0..103 {
        comment(&db, ids[i % 2]).await;
    }
    let watch = Watch::Session("s".into());
    let first = db
        .wait(
            "s".into(),
            watch.clone(),
            None,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert!(first.more);
    assert_eq!(first.events.len(), 100);
    let last = db
        .wait(
            "s".into(),
            watch,
            first.cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert!(!last.more);
    assert_eq!(last.events.len(), 3);
    for (i, e) in first.events.iter().chain(&last.events).enumerate() {
        assert_eq!(e.seq, 3 + i as Id);
        assert_eq!(e.review, Some(ids[i % 2]));
    }
}

#[tokio::test]
async fn long_polls_wake_on_commit_and_deadline_without_a_reader() {
    let db = Store::open(
        ":memory:",
        vec![Arc::new(Sample::default())],
        Settings {
            undo_ms: 50,
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    let id = submit(&db, "a").await;
    let wait = || {
        db.wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            None,
            Until::Response,
            Duration::from_secs(3),
        )
    };
    let (a, b, ()) = tokio::time::timeout(Duration::from_secs(2), async {
        tokio::join!(wait(), wait(), approve(&db, id, 1))
    })
    .await
    .expect("both waiters wake before the long poll times out");
    for page in [a.unwrap(), b.unwrap()] {
        assert_eq!(names(&page), ["response.set"]);
        assert_eq!(page.reviews[&id].status, Status::Responded);
    }
}

#[tokio::test]
async fn keys_are_per_tool_and_session_and_replay_the_first_result() {
    let db = Clock::default().memory().await;
    let a = submit(&db, "a").await;
    let b = db
        .submit("other".into(), Some("a".into()), input("a"))
        .await
        .unwrap()
        .review;
    assert_ne!(a, b);
    let rev = db
        .revise("s".into(), Some("a".into()), next(a))
        .await
        .unwrap();
    assert_eq!(rev.revision.number, 2);
    assert_eq!(
        db.submit("s".into(), Some("a".into()), input("a"))
            .await
            .unwrap()
            .revision
            .number,
        1
    );
    assert!(matches!(
        db.submit("s".into(), Some("a".into()), input("b")).await,
        Err(Error::KeyConflict)
    ));
    assert_eq!(
        names(&poll(&db, a, Until::Any).await),
        ["review.submitted", "revision.added"]
    );
    let mut bad = next(a);
    bad.addresses.push(9999);
    assert!(
        db.revise("s".into(), Some("bad".into()), bad)
            .await
            .is_err()
    );
    assert_eq!(db.get(a).await.unwrap().latest_revision, 2);
    assert_eq!(poll(&db, a, Until::Any).await.events.len(), 2);
    assert_eq!(
        db.revise("s".into(), Some("bad".into()), next(a))
            .await
            .unwrap()
            .revision
            .number,
        3
    );
}

#[tokio::test]
async fn gate_matches_the_named_answer_only_on_that_review_and_latest_revision() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let mut request = input("tree");
    request.options = Some(Options::Inline(vec![
        Choice {
            id: "keep".into(),
            label: "Request changes".into(),
            detail: None,
        }
        .into(),
        Choice {
            id: "other".into(),
            label: "Approve".into(),
            detail: None,
        }
        .into(),
    ]));
    let a = db
        .submit("s".into(), None, request.clone())
        .await
        .unwrap()
        .review;
    let b = db.submit("s".into(), None, request).await.unwrap().review;
    db.respond(a, 1, "keep".into(), None, Value::Null)
        .await
        .unwrap();
    db.respond(b, 1, "other".into(), None, Value::Null)
        .await
        .unwrap();
    clock.advance(15000);
    assert!(matches_answer(&db, "tree", a, 1, "keep").await);
    assert!(!matches_answer(&db, "tree", a, 1, "other").await);
    assert!(!matches_answer(&db, "tree", b, 1, "keep").await);
    assert!(!matches_answer(&db, "tree", a, 1, "Request changes").await);
    assert!(!matches_answer(&db, "tree", a, 2, "keep").await);
    assert!(!matches_answer(&db, "different", a, 1, "keep").await);

    let mut update = next(a);
    update.payload = json!({"identity":"tree","v":2});
    db.revise("s".into(), None, update).await.unwrap();
    db.respond(a, 2, "keep".into(), None, Value::Null)
        .await
        .unwrap();
    clock.advance(15000);
    assert!(!matches_answer(&db, "tree", a, 1, "keep").await);
    assert!(matches_answer(&db, "tree", a, 2, "keep").await);
}

#[tokio::test]
async fn a_response_without_an_option_reaches_the_agent_and_approves_nothing() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "tree").await;
    let answer = |note: Option<&str>| ReaderAnswer {
        option: None,
        displayed: None,
        note: note.map(str::to_owned),
        flag: None,
    };
    let respond = |note| db.respond_from(None, id, 1, answer(note), Value::Null);
    respond(Some("Undone")).await.unwrap();
    db.undo(id).await.unwrap();
    respond(None).await.unwrap();
    assert!(poll(&db, id, Until::Response).await.timed_out);
    clock.advance(15000);
    let page = poll(&db, id, Until::Response).await;
    assert_eq!(names(&page), ["response.set"]);
    let event = json!(page.events[0]);
    assert_eq!(event["option"], Value::Null);
    assert_eq!(event["note"], Value::Null);
    assert!(event.as_object().unwrap().contains_key("option"));
    let review = db.get(id).await.unwrap();
    assert_eq!(review.status, Status::Responded);
    assert!(review.response.unwrap().option.is_none());
    for option in ["approve", "reject", "null", ""] {
        assert!(!matches_answer(&db, "tree", id, 1, option).await);
    }
    assert!(matches!(
        respond(None).await,
        Err(Error::Conflict(Conflict::Answered))
    ));
}

#[tokio::test]
async fn gate_requires_the_requested_latest_answer_and_no_pending_blocker() {
    let clock = Clock::default();
    let db = clock.memory().await;
    assert!(!matches_answer(&db, "tree", 1, 1, "approve").await);
    let a = submit(&db, "tree").await;
    approve(&db, a, 1).await;
    clock.advance(15000);
    assert!(matches_answer(&db, "tree", a, 1, "approve").await);
    let mut request = input("tree");
    request.options = Some(Options::Named("seen".into()));
    let b = db
        .submit("s".into(), Some("b".into()), request)
        .await
        .unwrap()
        .review;
    assert!(!matches_answer(&db, "tree", a, 1, "approve").await);
    db.respond(b, 1, "seen".into(), None, Value::Null)
        .await
        .unwrap();
    assert!(!matches_answer(&db, "tree", a, 1, "approve").await);
    clock.advance(15000);
    assert!(matches_answer(&db, "tree", a, 1, "approve").await);
    db.withdraw("s".into(), Some("end".into()), a)
        .await
        .unwrap();
    assert!(!matches_answer(&db, "tree", a, 1, "approve").await);
    let mut request = input("tree");
    request.options = Some(Options::Inline(vec![
        Choice {
            id: "ship".into(),
            label: "Ship".into(),
            detail: None,
        }
        .into(),
    ]));
    let c = db
        .submit("s".into(), Some("c".into()), request)
        .await
        .unwrap()
        .review;
    db.respond(c, 1, "ship".into(), None, Value::Null)
        .await
        .unwrap();
    db.close(c).await.unwrap();
    assert!(matches_answer(&db, "tree", c, 1, "ship").await);
    let d = db
        .submit("s".into(), Some("d".into()), input("tree"))
        .await
        .unwrap()
        .review;
    db.mode(None, None, d, 1, Mode::NonBlocking).await.unwrap();
    assert!(matches_answer(&db, "tree", c, 1, "ship").await);
}

#[tokio::test]
async fn standalone_claims_lapse_after_inactivity_and_replies_are_atomic() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let thread = db
        .comment(
            Target::Scope {
                scope: "example".into(),
                kind: "sample".into(),
            },
            json!("paragraph"),
            "Why?".into(),
            false,
            false,
        )
        .await
        .unwrap();
    let watch = Watch::Scope("example".into());
    let page = db
        .wait(
            "s".into(),
            watch.clone(),
            None,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.created"]);
    assert!(page.events[0].review.is_none());
    let claim = Reply {
        thread,
        claim: true,
        ..Reply::default()
    };
    db.reply("one".into(), Some("take".into()), claim.clone())
        .await
        .unwrap();
    clock.advance(1799999);
    db.heartbeat("one".into()).await.unwrap();
    clock.advance(1);
    assert!(
        db.open_threads("example".into(), "two".into())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        matches!(db.reply("two".into(),Some("take".into()),claim.clone()).await,Err(Error::Claimed(s)) if s=="one")
    );
    clock.advance(1799999);
    assert_eq!(
        db.open_threads("example".into(), "two".into())
            .await
            .unwrap()
            .len(),
        1
    );
    let lapsed = db
        .wait(
            "one".into(),
            watch.clone(),
            page.cursor.clone(),
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&lapsed), ["thread.claimed"]);
    assert_eq!(lapsed.events[0].by, "system");
    db.reply("two".into(), Some("take".into()), claim)
        .await
        .unwrap();
    let mut reply = Reply {
        thread,
        body: Some("Done".into()),
        state: Some(State::Open),
        ..Default::default()
    };
    assert!(
        db.reply("two".into(), Some("answer".into()), reply.clone())
            .await
            .is_err()
    );
    reply.state = Some(State::Addressed);
    let t = db
        .reply("two".into(), Some("answer".into()), reply)
        .await
        .unwrap();
    assert_eq!(t.state, State::Addressed);
    assert_eq!(t.comments.len(), 2);
    assert!(matches!(&t.comments[1].by,Author::Agent{session} if session=="two"));
    db.resolve(thread, true).await.unwrap();
    db.resolve(thread, false).await.unwrap();
    let log = db
        .wait("s".into(), watch, page.cursor, Until::Any, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(
        names(&log),
        [
            "thread.claimed",
            "thread.claimed",
            "thread.claimed",
            "comment.added",
            "thread.state_changed",
            "thread.state_changed",
            "thread.state_changed"
        ]
    );
    assert!(log.events[1].data["claimed_by"].is_null());
}

#[tokio::test]
async fn listing_open_work_during_a_reopen_keeps_activity_and_counts_together() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "answered").await;
    let thread = comment(&db, id).await;
    db.resolve(thread, true).await.unwrap();
    approve(&db, id, 1).await;
    clock.advance(15000);
    let before = db.get(id).await.unwrap();
    assert_eq!(before.status, Status::Responded);
    assert_eq!(before.open_threads, 0);
    assert!(!before.new_activity);

    // Queue the reopen while the list is awaiting its first store read.
    let list = || db.list_open("example".into(), "reader".into());
    let reopen = Reply {
        thread,
        state: Some(State::Open),
        ..Reply::default()
    };
    let (during, reopened) = tokio::join!(
        biased;
        list(),
        db.reply("author".into(), None, reopen)
    );
    reopened.unwrap();
    let (reviews, threads) = during.unwrap();
    assert!(reviews.is_empty() && threads.is_empty());

    let (reviews, threads) = list().await.unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, thread);
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].id, id);
    assert_eq!(reviews[0].open_threads, 1);
    assert!(reviews[0].new_activity);
}

#[tokio::test]
async fn list_open_returns_each_review_once_with_all_available_threads() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let first = submit(&db, "first").await;
    let a = comment(&db, first).await;
    let b = comment(&db, first).await;
    let second = submit(&db, "second").await;
    let c = comment(&db, second).await;
    let d = comment(&db, second).await;
    db.reply(
        "other".into(),
        None,
        Reply {
            thread: d,
            claim: true,
            ..Reply::default()
        },
    )
    .await
    .unwrap();

    let (reviews, threads) = db
        .list_open("example".into(), "reader".into())
        .await
        .unwrap();
    assert_eq!(
        json!(reviews),
        json!(db.list("example".into()).await.unwrap())
    );
    assert_eq!(reviews.len(), 2);
    assert_eq!(reviews[0].id, second);
    assert_eq!(reviews[0].open_threads, 2);
    assert_eq!(threads.iter().map(|t| t.id).collect::<Vec<_>>(), [a, b, c]);
}

#[tokio::test]
async fn agent_thread_state_survives_restart_and_marks_answered_reviews() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "first").await;
    let thread = comment(&db, id).await;
    let mut revision = next(id);
    revision.addresses.push(thread);
    db.revise("s".into(), None, revision).await.unwrap();
    db.check(id, 2, "it_1".into(), true).await.unwrap();
    approve(&db, id, 2).await;
    clock.advance(15000);
    db.hold_comments(id, true).await.unwrap();
    db.human_reply(thread, "Private".into(), false)
        .await
        .unwrap();
    let hidden = comment(&db, id).await;
    let change = |thread, state| Reply {
        thread,
        state: Some(state),
        ..Default::default()
    };
    assert!(matches!(
        db.reply("s".into(), None, change(hidden, State::Resolved))
            .await,
        Err(Error::Missing(Missing::Thread))
    ));
    let cursor = poll(&db, id, Until::Any).await.cursor;
    let resolve = change(thread, State::Resolved);
    let resolved = db
        .reply("s".into(), Some("done".into()), resolve.clone())
        .await
        .unwrap();
    assert_eq!(resolved.state, State::Resolved);
    assert_eq!(resolved.addressed_in, Some(2));
    assert_eq!(resolved.state_session.as_deref(), Some("s"));
    assert_eq!(resolved.comments.len(), 1);
    assert!(db.inbox().await.unwrap().1[0].new_activity);
    db.shutdown().await;

    let db = clock.open(file.path()).await;
    assert_eq!(json!(db.threads(id).await.unwrap()), json!([resolved]));
    let view = db.view(id, None).await.unwrap();
    assert!(view.checks.contains_key("it_1"));
    assert_eq!(view.held_comments, 2);
    assert_eq!(view.entry.review.status, Status::Responded);
    db.opened(id, None).await.unwrap();
    let reopened = db
        .reply("other".into(), None, change(thread, State::Open))
        .await
        .unwrap();
    assert_eq!(reopened.state, State::Open);
    assert_eq!(reopened.addressed_in, None);
    assert_eq!(reopened.state_session.as_deref(), Some("other"));
    assert_eq!(db.get(id).await.unwrap().open_threads, 1);
    assert!(db.inbox().await.unwrap().1[0].new_activity);
    db.opened(id, None).await.unwrap();
    let replay = db
        .reply("s".into(), Some("done".into()), resolve)
        .await
        .unwrap();
    assert_eq!(json!(replay), json!(resolved));
    assert!(matches!(
        db.reply("s".into(), Some("done".into()), change(thread, State::Open))
            .await,
        Err(Error::KeyConflict)
    ));
    assert!(!db.inbox().await.unwrap().1[0].new_activity);
    assert_eq!(json!(db.threads(id).await.unwrap()), json!([reopened]));
    let page = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.state_changed"]);
    assert_eq!(page.events[0].session.as_deref(), Some("other"));
    assert_eq!(page.events[0].data["state"], "open");
    db.resolve(thread, true).await.unwrap();
    assert!(db.threads(id).await.unwrap()[0].state_session.is_none());
}

#[tokio::test]
async fn a_person_sees_whether_they_acted_last_on_a_discussion() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "first").await;
    let thread = comment(&db, id).await;
    let last = async || db.view(id, None).await.unwrap().threads[0].person_last;
    let agent = async |body: Option<&str>, state| {
        let input = Reply {
            thread,
            body: body.map(Into::into),
            state,
            ..Default::default()
        };
        db.reply("s".into(), None, input).await.unwrap();
    };
    agent(Some("Because."), None).await;
    db.resolve(thread, true).await.unwrap();
    db.resolve(thread, false).await.unwrap();
    assert!(last().await);
    // Written before the agent acts and published after it.
    db.hold_comments(id, true).await.unwrap();
    db.human_reply(thread, "Still wrong".into(), false)
        .await
        .unwrap();
    agent(None, Some(State::Addressed)).await;
    assert!(!last().await);
    db.publish(id).await.unwrap();
    assert!(last().await);
    agent(Some("Fixed."), None).await;
    assert!(!last().await);
}

#[tokio::test]
async fn a_persons_reply_opens_a_closed_discussion_for_agents() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "first").await;
    let thread = comment(&db, id).await;
    let reply = |state| Reply {
        thread,
        state,
        body: Some("Answer".into()),
        ..Default::default()
    };
    let open = async || {
        let (_, threads) = db.list_open("example".into(), "b".into()).await.unwrap();
        assert_eq!(db.get(id).await.unwrap().open_threads, threads.len());
        threads.len()
    };
    for held in [false, true] {
        for state in [State::Declined, State::Addressed, State::Resolved] {
            db.hold_comments(id, held).await.unwrap();
            db.reply("a".into(), None, reply(Some(state)))
                .await
                .unwrap();
            let cursor = poll(&db, id, Until::Any).await.cursor;
            for _ in 0..2 {
                db.human_reply(thread, "Then say so".into(), false)
                    .await
                    .unwrap();
            }
            if held {
                assert_eq!(open().await, 0);
                db.publish(id).await.unwrap();
            }
            assert_eq!(open().await, 1);
            let watch = Watch::Reviews(vec![id]);
            let until = Until::Actionable;
            let page = db.wait("a".into(), watch, cursor, until, Duration::ZERO);
            let page = page.await.unwrap();
            // The answers, and once that it is open.
            let told = ["comment.added", "thread.state_changed", "comment.added"];
            assert_eq!(names(&page), told);
            assert_eq!(page.events[1].data["state"], "open");
            let claim = Reply {
                claim: true,
                ..reply(None)
            };
            db.reply("b".into(), None, claim).await.unwrap();
            let release = Reply {
                thread,
                release: true,
                ..Default::default()
            };
            db.reply("b".into(), None, release).await.unwrap();
        }
    }
}

#[tokio::test]
async fn a_held_reply_leaves_a_discussion_closed_that_the_person_resolved_after_it() {
    use State::{Addressed, Declined, Open, Resolved};
    // What happens after a first word: an agent sets a state, the person replies, resolves
    // or reopens. Then the held replies go out.
    enum Step {
        Agent(State),
        Reply,
        Resolve(bool),
    }
    use Step::{Agent, Reply as Write, Resolve};
    for (steps, state) in [
        (vec![Agent(Declined), Write, Resolve(true)], Resolved),
        (vec![Write, Resolve(true)], Resolved),
        (vec![Resolve(true), Write], Open),
        (vec![Write, Resolve(true), Write], Open),
        (vec![Write, Resolve(true), Resolve(false)], Open),
        (vec![Agent(Declined), Write], Open),
        (vec![Agent(Addressed), Write], Open),
        (vec![Write, Agent(Declined)], Open),
        (vec![Write, Agent(Addressed)], Open),
        (vec![Write, Agent(Resolved)], Open),
        (
            vec![Write, Resolve(true), Resolve(false), Agent(Declined)],
            Open,
        ),
    ] {
        for answers in [false, true] {
            let clock = Clock::default();
            let db = clock.memory().await;
            let id = submit(&db, "first").await;
            let thread = comment(&db, id).await;
            db.hold_comments(id, true).await.unwrap();
            for step in &steps {
                clock.advance(1);
                match *step {
                    Agent(state) => {
                        let input = Reply {
                            thread,
                            state: Some(state),
                            ..Default::default()
                        };
                        db.reply("a".into(), None, input).await.map(drop)
                    }
                    Write => db.human_reply(thread, "OK".into(), false).await,
                    Resolve(resolved) => db.resolve(thread, resolved).await,
                }
                .unwrap();
            }
            clock.advance(1);
            if answers {
                approve(&db, id, 1).await;
                clock.advance(15000);
            } else {
                db.publish(id).await.unwrap();
            }
            let threads = db.threads(id).await.unwrap();
            assert!(threads[0].comments.iter().all(|c| !c.draft));
            assert_eq!(threads[0].state, state, "answers: {answers}");
        }
    }
    // Sent at once, a reply opens it also when the clock went back.
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "first").await;
    let thread = comment(&db, id).await;
    db.resolve(thread, true).await.unwrap();
    clock.advance(-10);
    db.human_reply(thread, "Wait".into(), false).await.unwrap();
    assert_eq!(db.threads(id).await.unwrap()[0].state, Open);
}

#[tokio::test]
async fn an_agents_reply_without_a_state_leaves_a_closed_discussion_closed() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "first").await;
    let thread = comment(&db, id).await;
    for state in [State::Declined, State::Addressed, State::Resolved] {
        for state in [Some(state), None] {
            let input = Reply {
                thread,
                state,
                body: Some("A last word".into()),
                ..Default::default()
            };
            db.reply("a".into(), None, input).await.unwrap();
        }
        assert_eq!(db.threads(id).await.unwrap()[0].state, state);
        db.resolve(thread, false).await.unwrap();
    }
}

#[tokio::test]
async fn agent_release_returns_open_work_to_waiters_without_replaying_changes() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "claim").await;
    let thread = comment(&db, id).await;
    approve(&db, id, 1).await;
    clock.advance(15000);
    let take = Reply {
        thread,
        claim: true,
        ..Default::default()
    };
    let release = Reply {
        thread,
        release: true,
        ..Default::default()
    };
    db.reply("s".into(), None, take.clone()).await.unwrap();
    let cursor = poll(&db, id, Until::Any).await.cursor;
    let waiter = db.wait(
        "other".into(),
        Watch::Reviews(vec![id]),
        cursor.clone(),
        Until::Actionable,
        Duration::from_secs(3),
    );
    let handoff = async {
        tokio::task::yield_now().await;
        db.reply("s".into(), Some("release".into()), release.clone())
            .await
            .unwrap()
    };
    let (page, result) = tokio::time::timeout(Duration::from_secs(2), async {
        tokio::join!(waiter, handoff)
    })
    .await
    .expect("release wakes the other session before the wait deadline");
    assert!(result.claimed_by.is_none());
    assert!(!db.inbox().await.unwrap().1[0].new_activity);
    let page = page.unwrap();
    assert_eq!(names(&page), ["thread.claimed"]);
    assert_eq!(page.events[0].by, "agent");
    assert_eq!(page.events[0].session.as_deref(), Some("s"));
    assert_eq!(
        page.events[0].data,
        json!({"thread":thread_id::format(thread),"claimed_by":null})
    );
    assert!(
        db.wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            cursor,
            Until::Actionable,
            Duration::ZERO
        )
        .await
        .unwrap()
        .timed_out
    );
    assert_eq!(
        db.open_threads("example".into(), "other".into())
            .await
            .unwrap()
            .len(),
        1
    );
    db.reply("other".into(), None, take).await.unwrap();
    let replay = db
        .reply("s".into(), Some("release".into()), release.clone())
        .await
        .unwrap();
    assert!(replay.claimed_by.is_none());
    assert_eq!(
        db.threads(id).await.unwrap()[0].claimed_by.as_deref(),
        Some("other")
    );
    assert!(
        matches!(db.reply("s".into(), None, release.clone()).await, Err(Error::Claimed(owner)) if owner == "other")
    );
    clock.advance(1800000);
    assert!(matches!(
        db.reply("other".into(), None, release).await,
        Err(Error::Conflict(_))
    ));
    let page = db
        .wait(
            "other".into(),
            Watch::Reviews(vec![id]),
            page.cursor,
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.claimed", "thread.claimed"]);
    assert_eq!(page.events[1].by, "system");
}

#[tokio::test]
async fn an_answer_to_a_poll_names_the_run_of_the_daemon() {
    let file = DbFile::new().unwrap();
    let mut runs = Vec::new();
    for _ in 0..2 {
        let db = Clock::default().open(file.path()).await;
        for _ in 0..2 {
            let news = db.owner_events(None, None, Duration::ZERO).await.unwrap();
            runs.push(news["run"].as_u64().unwrap());
        }
        db.shutdown().await;
    }
    assert!(runs[0] == runs[1] && runs[1] != runs[2] && runs[2] == runs[3]);
}

#[tokio::test]
async fn thread_action_conflicts_leave_the_claim_comments_events_and_key_alone() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "first").await;
    let thread = comment(&db, id).await;
    approve(&db, id, 1).await;
    clock.advance(15000);
    let take = Reply {
        thread,
        claim: true,
        ..Default::default()
    };
    let claimed = db.reply("s".into(), None, take).await.unwrap();
    let cursor = poll(&db, id, Until::Any).await.cursor;
    let owner = db.owner_events(None, None, Duration::ZERO).await.unwrap();
    let send = |mut action: Value| {
        action["thread_id"] = json!(thread_id::format(thread));
        db.reply(
            "s".into(),
            Some("key".into()),
            serde_json::from_value(action).unwrap(),
        )
    };
    for args in [
        json!({"release":true,"claim":true,"body":"Both"}),
        json!({"release":true,"state":"resolved","body":"Not a handoff"}),
        json!({"claim":true,"state":"resolved","body":"Both"}),
        json!({"claim":true,"state":"open","body":"Both"}),
        json!({"state":"open","body":"Already open"}),
        json!({"release":true,"body":" "}),
    ] {
        assert!(send(args.clone()).await.is_err(), "{args}");
    }
    // A failed event write rolls back an otherwise valid compound action.
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        "CREATE TRIGGER fail_thread BEFORE INSERT ON events
         WHEN NEW.name IN ('thread.claimed','thread.state_changed')
         BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    let resolve = json!({"state":"resolved","body":"Done"});
    assert!(matches!(send(resolve.clone()).await, Err(Error::Sql(_))));
    assert!(matches!(
        send(json!({"release":true,"body":"Handoff"})).await,
        Err(Error::Sql(_))
    ));
    sql.execute_batch("DROP TRIGGER fail_thread").unwrap();
    assert_eq!(json!(db.threads(id).await.unwrap()), json!([claimed]));
    assert_eq!(poll(&db, id, Until::Any).await.cursor, cursor);
    assert_eq!(
        db.owner_events(None, None, Duration::ZERO).await.unwrap(),
        owner
    );
    assert!(!db.inbox().await.unwrap().1[0].new_activity);
    let done = send(resolve).await.unwrap();
    assert_eq!(done.state, State::Resolved);
    assert_eq!(done.comments.len(), 2);
    assert!(done.claimed_by.is_none());
    assert!(db.inbox().await.unwrap().1[0].new_activity);
    for state in [State::Declined, State::Addressed, State::Resolved] {
        let invalid = Reply {
            thread,
            state: Some(state),
            body: Some("Again".into()),
            ..Default::default()
        };
        assert!(matches!(
            db.reply("s".into(), None, invalid).await,
            Err(Error::Conflict(_))
        ));
    }
    assert_eq!(json!(db.threads(id).await.unwrap()), json!([done]));
}

#[tokio::test]
async fn amendments_track_moved_and_removed_items_and_refuse_stale_edits() {
    let db = Clock::default().memory().await;
    let mut request = input("a");
    let mut moved = request.items[0].clone();
    moved.id = "third".into();
    request.items.push(moved.clone());
    let id = db
        .submit("s".into(), Some("a".into()), request)
        .await
        .unwrap()
        .review;
    for item in ["it_1", "third"] {
        db.check(id, 1, item.into(), true).await.unwrap();
    }
    moved.section = Some("Entry point".into());
    let edit = Amendment {
        review: id,
        revision: 1,
        mode: None,
        title: Some("Changed".into()),
        why: None,
        notes_why: None,
        summary: None,
        items: Some(vec![moved]),
    };
    db.amend("s".into(), Some("edit".into()), edit.clone())
        .await
        .unwrap();
    let page = poll(&db, id, Until::Any).await;
    assert_eq!(
        page.events[2].data,
        json!({"revision":1,"moved":["third"],"removed":["it_1"]})
    );
    assert_eq!(page.reviews[&id].items.read, 1);
    db.revise("s".into(), Some("r".into()), next(id))
        .await
        .unwrap();
    assert!(matches!(
        db.amend("s".into(), Some("again".into()), edit).await,
        Err(Error::Conflict(Conflict::Superseded(1, 2)))
    ));
}

#[tokio::test]
async fn old_revision_can_be_answered_and_a_second_hold_supersedes_it() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "a").await;
    let mut revision = next(id);
    revision.options = Some(Options::Named("seen".into()));
    db.revise("s".into(), Some("r".into()), revision)
        .await
        .unwrap();
    approve(&db, id, 1).await;
    assert_eq!(db.inbox().await.unwrap().0.len(), 1);
    assert!(
        db.respond(id, 2, "approve".into(), None, Value::Null)
            .await
            .is_err()
    );
    db.respond(id, 2, "seen".into(), None, Value::Null)
        .await
        .unwrap();
    clock.advance(15000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
    assert!(db.view(id, Some(1)).await.unwrap().response.is_none());
    assert_eq!(
        names(&poll(&db, id, Until::Response).await),
        ["response.set"]
    );
}

#[tokio::test]
async fn history_activity_and_queue_order() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let a = submit(&db, "a").await;
    let thread = comment(&db, a).await;
    clock.advance(1);
    let mut request = input("b");
    request.mode = Mode::NonBlocking;
    let b = db
        .submit("s".into(), Some("b".into()), request)
        .await
        .unwrap();
    assert_eq!(b.revision.options[0].id, "seen");
    assert_eq!(db.inbox().await.unwrap().0[0].review.id, a);
    approve(&db, a, 1).await;
    clock.advance(15000);
    let reply = Reply {
        thread,
        body: Some("Thanks".into()),
        ..Reply::default()
    };
    db.reply("s".into(), Some("reply".into()), reply)
        .await
        .unwrap();
    let (queue, history) = db.inbox().await.unwrap();
    assert_eq!(queue.len(), 1);
    assert!(history[0].new_activity);
    db.opened(a, None).await.unwrap();
    assert!(!db.inbox().await.unwrap().1[0].new_activity);
    db.revise("s".into(), Some("r".into()), next(a))
        .await
        .unwrap();
    assert_eq!(db.inbox().await.unwrap().0.len(), 2);
    assert!(!matches_answer(&db, "a", a, 1, "approve").await);
}

#[tokio::test]
async fn invalid_kind_data_and_options_are_rejected_without_events() {
    let db = Clock::default().memory().await;
    let mut bad = input("a");
    bad.payload = Value::Null;
    assert!(db.submit("s".into(), Some("a".into()), bad).await.is_err());
    let mut bad = input("a");
    bad.items[0].target = Value::Null;
    assert!(db.submit("s".into(), Some("a".into()), bad).await.is_err());
    for options in [Options::Named("unknown".into()), Options::Inline(vec![])] {
        let mut bad = input("a");
        bad.options = Some(options);
        assert!(db.submit("s".into(), Some("a".into()), bad).await.is_err());
    }
    assert!(db.list("example".into()).await.unwrap().is_empty());
    let id = submit(&db, "a").await;
    assert!(
        db.comment(
            Target::Review {
                review: id,
                revision: 1
            },
            Value::Null,
            "bad".into(),
            false,
            false,
        )
        .await
        .is_err()
    );
    assert!(
        db.respond(id, 1, "approve".into(), None, json!("bad"))
            .await
            .is_err()
    );
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted"]
    );
}

#[tokio::test]
#[ignore = "manual store-only measurement"]
async fn twenty_items_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let db = Clock::default().open(dir.path().join("store")).await;
    let mut request = input("sample");
    request.items = (1..=20)
        .map(|i| Item {
            added_by: None,
            origin: None,
            id: format!("it_{i}"),
            section: Some("Tests".into()),
            note: "Inspect this section".into(),
            target: json!(format!("section {i}")),
        })
        .collect();
    let mut times = vec![];
    for i in 0..50 {
        let start = std::time::Instant::now();
        db.submit("s".into(), Some(i.to_string()), request.clone())
            .await
            .unwrap();
        times.push(start.elapsed());
    }
    times.sort();
    println!(
        "20 items, 50 submissions: median {:?}, p95 {:?}",
        times[24], times[47]
    );
}

#[tokio::test]
async fn event_failure_rolls_back_delivery_drafts_and_close() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let db = Clock::default().open(&path).await;
    let id = submit(&db, "a").await;
    db.hold_comments(id, true).await.unwrap();
    comment(&db, id).await;
    approve(&db, id, 1).await;
    let fault = rusqlite::Connection::open(&path).unwrap();
    fault
        .execute_batch(
            "CREATE TRIGGER fail_delivery BEFORE INSERT ON events
        WHEN NEW.name='response.set' BEGIN SELECT RAISE(ABORT,'injected fault'); END;",
        )
        .unwrap();
    assert!(matches!(db.close(id).await, Err(Error::Sql(_))));
    let view = db.view(id, None).await.unwrap();
    assert!(view.entry.held.is_some());
    assert!(view.threads[0].comments[0].draft);
    assert_eq!(view.entry.review.status, Status::Pending);
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted"]
    );
    fault.execute_batch("DROP TRIGGER fail_delivery").unwrap();
    db.close(id).await.unwrap();
    assert_eq!(
        names(&poll(&db, id, Until::Actionable).await),
        ["thread.created", "response.set", "review.closed"]
    );
}

#[tokio::test]
async fn explicit_publish_human_replies_and_agent_actions_use_distinct_filters() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    let thread = comment(&db, id).await;
    let cursor = poll(&db, id, Until::Actionable).await.cursor;
    db.hold_comments(id, true).await.unwrap();
    db.human_reply(thread, "Draft".into(), false).await.unwrap();
    let reply = Reply {
        thread,
        body: Some("Because".into()),
        state: Some(State::Declined),
        ..Reply::default()
    };
    let result = db
        .reply("s".into(), Some("key".into()), reply.clone())
        .await
        .unwrap();
    assert_eq!(result.comments.len(), 2);
    db.publish(id).await.unwrap();
    let replay = db
        .reply("s".into(), Some("key".into()), reply)
        .await
        .unwrap();
    assert_eq!(replay.comments.len(), 2);
    let page = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["comment.added", "thread.state_changed"]);
    assert_eq!(page.events[0].data["comment"]["body"], "Draft");
    assert!(poll(&db, id, Until::Response).await.timed_out);
    assert_eq!(db.threads(id).await.unwrap()[0].state, State::Open);
}

#[tokio::test]
async fn policy_precedes_defaults_and_requires_reading_for_every_answer() {
    let db = Clock::default().memory().await;
    let mut input = input("strict");
    input.mode = Mode::NonBlocking;
    let receipt = db
        .submit("s".into(), Some("policy".into()), input)
        .await
        .unwrap();
    let id = receipt.review;
    assert_eq!(receipt.mode, Mode::Blocking);
    assert_eq!(receipt.revision.options[0].id, "approve");
    for option in ["reject", "approve"] {
        assert!(matches!(
            db.respond(id, 1, option.into(), None, Value::Null).await,
            Err(Error::Precondition(Precondition::ReadAllItems))
        ));
        assert!(db.view(id, None).await.unwrap().entry.held.is_none());
    }
    for item in receipt.revision.items {
        db.check(id, 1, item.id, true).await.unwrap();
    }
    approve(&db, id, 1).await;
}

#[tokio::test]
async fn surviving_anchors_move_and_only_changed_addressed_threads_auto_resolve() {
    let db = Store::open(
        ":memory:",
        vec![Arc::new(Sample::default())],
        Settings {
            auto_resolve: true,
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    let id = submit(&db, "a").await;
    let changed = comment(&db, id).await;
    let survives = db
        .comment(
            Target::Review {
                review: id,
                revision: 1,
            },
            json!("survives"),
            "Read".into(),
            false,
            false,
        )
        .await
        .unwrap();
    let mut revision = next(id);
    revision.addresses = vec![changed, survives];
    db.revise("s".into(), Some("revision".into()), revision)
        .await
        .unwrap();
    let threads = db.threads(id).await.unwrap();
    assert_eq!(threads[0].state, State::Resolved);
    assert!(threads[0].state_session.is_none());
    assert_eq!(threads[1].state, State::Addressed);
    assert_eq!(threads[1].state_session.as_deref(), Some("s"));
    assert_eq!(threads[1].original.summary, "survives");
    assert_eq!(threads[1].anchor.summary, "moved to 2");
    assert_eq!(
        db.view(id, Some(1)).await.unwrap().threads[1]
            .anchor
            .summary,
        "survives"
    );
}

#[tokio::test]
async fn regression_human_thread_state_wakes_default_wait() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "state").await;
    let t = comment(&db, id).await;
    let mut cursor = poll(&db, id, Until::default()).await.cursor;
    for resolved in [true, false] {
        db.resolve(t, resolved).await.unwrap();
        let page = db
            .wait(
                "s".into(),
                Watch::Reviews(vec![id]),
                cursor,
                Until::default(),
                Duration::ZERO,
            )
            .await
            .unwrap();
        assert_eq!(names(&page), ["thread.state_changed"]);
        cursor = page.cursor;
    }
}

#[tokio::test]
async fn regression_prepare_panic_is_local() {
    let db = Clock::default().memory().await;
    assert!(matches!(
        db.submit("s".into(), Some("fault".into()), input("panic"))
            .await,
        Err(Error::Panic)
    ));
    assert!(db.list("example".into()).await.unwrap().is_empty());
    submit(&db, "works").await;
}

#[tokio::test]
async fn regression_unknown_options_skip_preparation() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let mut bad = input("a");
    bad.options = Some(Options::Named("missing".into()));
    assert!(db.submit("s".into(), Some("a".into()), bad).await.is_err());
    assert_eq!(kind.prepares.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn regression_rollback_never_reuses_or_names_an_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let kind = Arc::new(Sample::default());
    let db = Store::open(&path, vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_submit BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    assert!(matches!(
        db.submit("s".into(), Some("key".into()), input("a")).await,
        Err(Error::Sql(_))
    ));
    assert_eq!(kind.prepares.load(Ordering::SeqCst), 1);
    let named = kind.named.lock().unwrap().clone();
    sql.execute_batch("DROP TRIGGER fail_submit").unwrap();
    db.shutdown().await;
    let db = Store::open(&path, vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let id = submit(&db, "b").await;
    assert!(named.is_empty() && id > 1, "named {named:?}, next id {id}");
    assert_eq!(*kind.named.lock().unwrap(), [id]);
}

#[tokio::test]
async fn regression_failed_deadline_allows_unrelated_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let clock = Clock::default();
    let db = clock.open(&path).await;
    let a = submit(&db, "a").await;
    let b = submit(&db, "b").await;
    approve(&db, a, 1).await;
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_due BEFORE INSERT ON events WHEN NEW.name='response.set' BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    clock.advance(15000);
    assert_eq!(db.get(b).await.unwrap().status, Status::Pending);
    db.close(b).await.unwrap();
    assert_eq!(db.get(a).await.unwrap().status, Status::Pending);
    sql.execute_batch("DROP TRIGGER fail_due").unwrap();
    clock.advance(1_000);
    let page = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![a]),
            None,
            Until::Response,
            Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["response.set"]);
}

#[tokio::test]
async fn preparation_allows_gate_and_rechecks_the_revision_at_commit() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    for close in [false, true] {
        let id = db
            .submit("s".into(), None, input("start"))
            .await
            .unwrap()
            .review;
        let (release, pause) = std::sync::mpsc::channel();
        *kind.pause.lock().unwrap() = Some(pause);
        let worker = db.clone();
        let task = tokio::spawn(async move {
            let mut rev = next(id);
            rev.payload = json!("slow");
            worker.revise("s".into(), None, rev).await
        });
        kind.entered.notified().await;
        tokio::time::timeout(Duration::from_secs(2), async {
            assert!(!matches_answer(&db, "start", id, 1, "approve").await);
            if close {
                db.close(id).await.unwrap();
            } else {
                db.revise("s".into(), None, next(id)).await.unwrap();
            }
        })
        .await
        .expect("SQLite can serve other jobs while the kind is blocked");
        release.send(()).unwrap();
        let result = task.await.unwrap();
        if close {
            assert!(matches!(result, Err(Error::Conflict(Conflict::Ended))));
        } else {
            assert!(matches!(result, Err(Error::Conflict(Conflict::Stale(_)))));
        }
    }
}

#[tokio::test]
async fn pin_and_cleanup_fail_after_commit_and_retry_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let kind = Arc::new(Sample::default());
    let open = || Store::open(&path, vec![kind.clone()], Settings::default());
    let db = open().await.unwrap();
    kind.fail_pin.store(true, Ordering::SeqCst);
    let receipt = db
        .submit("s".into(), Some("p".into()), input("name"))
        .await
        .unwrap();
    let id = receipt.review;
    assert_eq!(
        receipt.revision.warnings,
        [json!({"code":"pin_failed","message":"pin fault"})]
    );
    db.wait_effects_idle().await.unwrap();
    assert_eq!(
        db.get_review(id).await.unwrap().revision.warnings,
        receipt.revision.warnings
    );
    kind.fail_pin.store(false, Ordering::SeqCst);
    db.shutdown().await;
    let db = open().await.unwrap();
    db.wait_effects_idle().await.unwrap();
    assert_eq!(*kind.named.lock().unwrap(), [id]);
    let replay = db
        .submit("s".into(), Some("p".into()), input("name"))
        .await
        .unwrap();
    assert_eq!(json!(receipt), json!(replay));
    db.close(id).await.unwrap();
    kind.fail_cleanup.store(true, Ordering::SeqCst);
    assert_eq!(
        db.remove(id).await.unwrap().warnings[0]["code"],
        "cleanup_failed"
    );
    assert!(matches!(
        db.get(id).await,
        Err(Error::Missing(Missing::Review))
    ));
    kind.fail_cleanup.store(false, Ordering::SeqCst);
    db.shutdown().await;
    let db = open().await.unwrap();
    db.wait_effects_idle().await.unwrap();
    assert!(kind.named.lock().unwrap().is_empty());
}

#[tokio::test]
async fn schema_is_versioned_and_unknown_versions_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    Clock::default().open(&path).await.shutdown().await;
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.pragma_update(None, "journal_mode", "DELETE").unwrap();
    assert_eq!(
        sql.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
    for version in [27, 0] {
        sql.pragma_update(None, "user_version", version).unwrap();
        let before = std::fs::read(&path).unwrap();
        let Err(error) = Store::open(&path, vec![], Settings::default()).await else {
            panic!("accepted schema {version}")
        };
        assert!(matches!(error, Error::Schema { found, supported:8 } if found == version));
        assert!(error.to_string().contains(&format!("version {version}")));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(
            sql.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            version
        );
    }
}

#[tokio::test]
async fn old_revision_comments_and_undo_preserve_the_latest() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "old").await;
    approve(&db, id, 1).await;
    db.revise("s".into(), None, next(id)).await.unwrap();
    db.undo(id).await.unwrap();
    clock.advance(15000);
    db.comment(
        Target::Review {
            review: id,
            revision: 1,
        },
        json!("survives"),
        "Earlier".into(),
        false,
        false,
    )
    .await
    .unwrap();
    let old = db.view(id, Some(1)).await.unwrap();
    assert!(old.response.is_none() && old.entry.held.is_none());
    assert_eq!(old.threads[0].anchor.summary, "survives");
    let latest = db.get_review(id).await.unwrap();
    assert_eq!(latest.threads[0].revision, Some(1));
    assert_eq!(latest.threads[0].anchor.summary, "moved to 2");
    assert_eq!(latest.review.status, Status::Pending);
    assert!(poll(&db, id, Until::Response).await.timed_out);
}

#[tokio::test]
async fn deadline_beats_withdrawal_and_gate_checks_scope_and_answer_separately() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "tree").await;
    approve(&db, id, 1).await;
    clock.advance(15000);
    db.withdraw("s".into(), None, id).await.unwrap();
    assert_eq!(
        names(&poll(&db, id, Until::Response).await),
        ["response.set", "review.withdrawn"]
    );
    assert_eq!(
        db.get(id)
            .await
            .unwrap()
            .response
            .unwrap()
            .option
            .unwrap()
            .id,
        "approve"
    );
    assert!(
        !matches_answer(&db, "tree", id, 1, "approve").await,
        "withdrawn approval"
    );

    let mut request = input("separate");
    request.options = Some(Options::Named("seen".into()));
    let answered = db.submit("s".into(), None, request).await.unwrap().review;
    db.respond(answered, 1, "seen".into(), None, Value::Null)
        .await
        .unwrap();
    clock.advance(15000);
    assert_eq!(db.get(answered).await.unwrap().status, Status::Responded);
    assert!(
        !db.gate(
            "example".into(),
            "separate".into(),
            answered,
            1,
            "approve".into()
        )
        .await
        .unwrap(),
        "a different option was selected"
    );

    assert!(
        db.gate(
            "example".into(),
            "separate".into(),
            answered,
            1,
            "seen".into()
        )
        .await
        .unwrap()
    );
    let approval = submit(&db, "shared").await;
    approve(&db, approval, 1).await;
    clock.advance(15000);
    let mut other = input("shared");
    other.scope = "other".into();
    db.submit("s".into(), None, other).await.unwrap();
    assert!(
        db.gate(
            "example".into(),
            "shared".into(),
            approval,
            1,
            "approve".into()
        )
        .await
        .unwrap()
    );
    assert!(
        !db.gate(
            "other".into(),
            "shared".into(),
            approval,
            1,
            "approve".into()
        )
        .await
        .unwrap()
    );
}

#[tokio::test]
async fn switching_mode_preserves_choices_and_a_new_revision_still_applies_policy() {
    let db = Clock::default().memory().await;
    for explicit in [false, true] {
        let mut request = input("mode");
        request.mode = Mode::NonBlocking;
        request.options = explicit.then(|| Options::Named("seen".into()));
        let receipt = db.submit("s".into(), None, request).await.unwrap();
        assert_eq!(receipt.revision.options[0].id, "seen");
        let id = receipt.review;
        db.mode(None, None, id, 1, Mode::Blocking).await.unwrap();
        assert_eq!(
            json!(db.get_review(id).await.unwrap().revision),
            json!(receipt.revision)
        );
        db.mode(None, None, id, 1, Mode::NonBlocking).await.unwrap();
        let mut revision = next(id);
        revision.payload = json!("strict");
        let receipt = db.revise("s".into(), None, revision).await.unwrap();
        assert_eq!(receipt.mode, Mode::Blocking);
        assert!(matches!(
            db.mode(None, None, id, 2, Mode::NonBlocking).await,
            Err(Error::Precondition(Precondition::BlockingRequired))
        ));
        assert_eq!(
            receipt.revision.options[0].id,
            if explicit { "seen" } else { "approve" }
        );
    }
}

#[tokio::test]
async fn mode_only_keeps_the_reader_view_and_retries_across_sessions_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let clock = Clock::default();
    let db = clock.open(&path).await;
    let id = submit(&db, "first").await;
    db.check(id, 1, "it_1".into(), true).await.unwrap();
    comment(&db, id).await;
    db.revise("s".into(), None, next(id)).await.unwrap();
    db.hold_comments(id, true).await.unwrap();
    comment(&db, id).await;
    let before = json!(db.view(id, None).await.unwrap());
    assert_eq!(before["held_comments"], 1);
    assert_eq!(before["checks"]["it_1"]["carried"], true);
    let key = || Some("switch".into());
    let edit = Amendment {
        revision: 2,
        mode: Some(Mode::NonBlocking),
        ..amendment(id)
    };
    let cursor = poll(&db, id, Until::Any).await.cursor;
    clock.advance(100);
    let switched = db.amend("human".into(), key(), edit.clone()).await.unwrap();
    let mut expected = before.clone();
    expected["entry"]["review"]["mode"] = json!("non_blocking");
    assert_eq!(json!(db.view(id, None).await.unwrap()), expected);
    assert_eq!(json!(switched.revision), before["revision"]);
    assert_eq!(switched.mode, Mode::NonBlocking);
    assert!(matches!(
        db.amend(
            "human".into(),
            key(),
            Amendment {
                mode: Some(Mode::Blocking),
                ..edit.clone()
            }
        )
        .await,
        Err(Error::KeyConflict)
    ));
    // A human reader and an agent named "human" have distinct keys and events.
    db.mode(None, key(), id, 2, Mode::Blocking).await.unwrap();
    db.shutdown().await;
    let db = clock.open(&path).await;
    assert_eq!(
        json!(db.amend("human".into(), key(), edit).await.unwrap()),
        json!(switched)
    );
    db.mode(None, key(), id, 2, Mode::Blocking).await.unwrap();
    assert_eq!(json!(db.view(id, None).await.unwrap()), before);
    let events = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(
        names(&events),
        ["review.mode_changed", "review.mode_changed"]
    );
    assert_eq!(events.events[0].by, "agent");
    assert_eq!(events.events[0].session.as_deref(), Some("human"));
    assert_eq!(events.events[1].by, "human");
    assert_eq!(events.events[1].session, None);
    assert!(poll(&db, id, Until::Response).await.timed_out);
}

#[tokio::test]
async fn mixed_mode_amendment_rolls_back_on_event_failure_and_retries_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let db = Clock::default().open(&path).await;
    let id = submit(&db, "first").await;
    db.check(id, 1, "it_1".into(), true).await.unwrap();
    let before = json!(db.view(id, None).await.unwrap());
    let edit = Amendment {
        mode: Some(Mode::NonBlocking),
        title: Some("For reference".into()),
        why: None,
        notes_why: None,
        summary: Some("Read later".into()),
        items: Some(vec![]),
        ..amendment(id)
    };
    let apply = || db.amend("s".into(), Some("edit".into()), edit.clone());
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute_batch(
        "CREATE TRIGGER fail_mode BEFORE INSERT ON events
        WHEN NEW.name='review.mode_changed' BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    assert!(matches!(apply().await, Err(Error::Sql(_))));
    assert_eq!(json!(db.view(id, None).await.unwrap()), before);
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted"]
    );
    sql.execute_batch("DROP TRIGGER fail_mode").unwrap();
    let (a, b) = tokio::join!(apply(), apply());
    let saved = a.unwrap();
    assert_eq!(json!(saved), json!(b.unwrap()));
    assert_eq!(saved.mode, Mode::NonBlocking);
    assert_eq!(json!(saved.revision.options), before["revision"]["options"]);
    let after = db.view(id, None).await.unwrap();
    assert!(after.checks.is_empty());
    assert_eq!(after.entry.review.title, "For reference");
    assert_eq!(after.revision.summary, "Read later");
    assert!(after.revision.items.is_empty());
    assert_eq!(json!(after.revision), json!(saved.revision));
    assert!(matches!(
        db.amend("s".into(), None, edit.clone()).await,
        Err(Error::Invalid(_))
    ));
    // Keeping the same mode in another edit emits only the changed fields.
    db.amend(
        "s".into(),
        None,
        Amendment {
            title: Some("Final".into()),
            ..edit
        },
    )
    .await
    .unwrap();
    let page = poll(&db, id, Until::Any).await;
    assert_eq!(
        names(&page),
        [
            "review.submitted",
            "review.amended",
            "items.amended",
            "review.mode_changed",
            "review.amended"
        ]
    );
    assert_eq!(
        page.events[1].data,
        json!({"title":"For reference","summary":"Read later","revision":1})
    );
    assert_eq!(page.events[2].data["removed"], json!(["it_1"]));
    assert_eq!(page.events[3].data, json!({"mode":"non_blocking"}));
    assert_eq!(page.events[4].data, json!({"revision":1,"title":"Final"}));
    assert!(poll(&db, id, Until::Actionable).await.timed_out);
}

#[tokio::test]
async fn no_key_skips_dedup_and_bad_items_never_reach_preparation() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let mut bad = input("x");
    bad.items[0].id = " ".into();
    assert!(matches!(
        db.submit("s".into(), None, bad).await,
        Err(Error::Invalid(_))
    ));
    let mut bad = input("x");
    bad.items.push(bad.items[0].clone());
    assert!(matches!(
        db.submit("s".into(), None, bad).await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(kind.prepares.load(Ordering::SeqCst), 0);
    let a = db.submit("s".into(), None, input("x")).await.unwrap();
    let b = db.submit("s".into(), None, input("x")).await.unwrap();
    assert_ne!(a.review, b.review);
    let thread = comment(&db, a.review).await;
    db.resolve(thread, true).await.unwrap();
    let mut revision = next(a.review);
    revision.addresses.push(thread);
    let refused = db.revise("s".into(), None, revision).await.unwrap_err();
    assert_eq!(refused.to_string(), "Thread th_1 is not open");
    assert_eq!(kind.prepares.load(Ordering::SeqCst), 2);
    // An agent can have marked the thread before it revises.
    db.resolve(thread, false).await.unwrap();
    let marked = Reply {
        thread,
        state: Some(State::Addressed),
        ..Default::default()
    };
    db.reply("s".into(), None, marked).await.unwrap();
    let mut revision = next(a.review);
    revision.addresses.push(thread);
    db.revise("s".into(), None, revision).await.unwrap();
    let t = &db.threads(a.review).await.unwrap()[0];
    assert_eq!((t.state, t.addressed_in), (State::Addressed, Some(2)));
}

#[tokio::test]
async fn a_held_comment_changes_or_goes_and_no_agent_hears_of_it() {
    let db = Clock::default().memory().await;
    let review = db
        .submit("s".into(), None, input("x"))
        .await
        .unwrap()
        .review;
    let edit = |text: &str, body: Option<&str>| {
        db.edit_held(review, None, text.into(), body.map(Into::into))
    };
    let open = comment(&db, review).await;
    let before = names(&poll(&db, review, Until::Any).await).len();
    db.hold_comments(review, true).await.unwrap();
    let only = comment(&db, review).await;
    db.human_reply(open, "Agian".into(), false).await.unwrap();
    db.human_reply(open, "Nothing".into(), false).await.unwrap();

    edit("Agian", Some("Again")).await.unwrap();
    assert!(edit("Again", Some(" ")).await.is_err());
    edit("Nothing", None).await.unwrap();
    // The only comment of its thread. Its text is also that of a published one.
    edit("Delete it", None).await.unwrap();
    let view = db.view(review, None).await.unwrap();
    assert_eq!(view.held_comments, 1);
    assert_eq!(view.threads.len(), 1);
    let bodies = |t: &Thread| {
        t.comments
            .iter()
            .map(|c| c.body.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(bodies(&view.threads[0]), ["Delete it", "Again"]);
    assert!(db.human_reply(only, "Late".into(), false).await.is_err());
    // A text on two threads names neither.
    let one = comment(&db, review).await;
    comment(&db, review).await;
    assert!(matches!(
        edit("Delete it", None).await,
        Err(Error::Conflict(Conflict::SameText))
    ));
    db.edit_held(review, Some(one), "Delete it".into(), None)
        .await
        .unwrap();
    edit("Delete it", None).await.unwrap();
    assert_eq!(
        names(&poll(&db, review, Until::Any).await).len(),
        before,
        "no event"
    );

    db.publish(review).await.unwrap();
    let page = poll(&db, review, Until::Any).await;
    assert_eq!(page.events.len(), before + 1);
    assert_eq!(page.events[before].data["comment"]["body"], "Again");
    for body in [Some("Late"), None] {
        assert!(matches!(
            edit("Again", body).await,
            Err(Error::Conflict(Conflict::Published))
        ));
    }
    assert!(matches!(
        edit("Agian", None).await,
        Err(Error::Missing(Missing::HeldComment))
    ));
}

#[tokio::test]
async fn both_authors_get_a_conflict_after_either_end() {
    let db = Clock::default().memory().await;
    for close in [true, false] {
        let id = db
            .submit("s".into(), None, input("end"))
            .await
            .unwrap()
            .review;
        let thread = comment(&db, id).await;
        if close {
            db.close(id).await.unwrap();
        } else {
            db.withdraw("s".into(), None, id).await.unwrap();
        }
        for state in [None, Some(State::Resolved), Some(State::Open)] {
            let reply = Reply {
                thread,
                body: Some("after".into()),
                state,
                ..Default::default()
            };
            assert!(matches!(
                db.reply("s".into(), None, reply).await,
                Err(Error::Conflict(Conflict::Ended))
            ));
        }
        let release = Reply {
            thread,
            release: true,
            ..Default::default()
        };
        assert!(matches!(
            db.reply("s".into(), None, release).await,
            Err(Error::Conflict(Conflict::Ended))
        ));
        assert!(matches!(
            db.human_reply(thread, "after".into(), false).await,
            Err(Error::Conflict(Conflict::Ended))
        ));
    }
}

#[tokio::test]
async fn settings_apply_live_and_waiting_keeps_claims_until_an_ordinary_commit() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let old = submit(&db, "old").await;
    let thread = comment(&db, old).await;
    approve(&db, old, 1).await;
    db.update_settings(Settings {
        undo_ms: 0,
        claim_ms: 100,
        auto_resolve: true,
        hold_comments: true,
        ..Default::default()
    })
    .await
    .unwrap();
    let new = submit(&db, "new").await;
    assert!(db.view(new, None).await.unwrap().entry.hold_comments);
    approve(&db, new, 1).await;
    assert_eq!(db.get(new).await.unwrap().status, Status::Responded);
    assert_eq!(
        db.view(old, None).await.unwrap().entry.held.unwrap().due,
        Some(15000)
    );
    db.reply(
        "listener".into(),
        None,
        Reply {
            thread,
            claim: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let cursor = poll(&db, old, Until::Any).await.cursor;
    let listener = db.clone();
    let task = tokio::spawn(async move {
        listener
            .wait(
                "listener".into(),
                Watch::Reviews(vec![old]),
                cursor,
                Until::Actionable,
                Duration::from_secs(5),
            )
            .await
            .unwrap()
    });
    tokio::task::yield_now().await;
    db.get(old).await.unwrap();
    clock.advance(500);
    assert_eq!(
        db.threads(old).await.unwrap()[0].claimed_by.as_deref(),
        Some("listener")
    );
    db.human_reply(thread, "wake".into(), false).await.unwrap();
    let page = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(names(&page), ["comment.added"]);
    db.get(old).await.unwrap();
    clock.advance(100);
    assert!(db.threads(old).await.unwrap()[0].claimed_by.is_none());
    let mut rev = next(old);
    rev.addresses.push(thread);
    db.revise("s".into(), None, rev).await.unwrap();
    assert_eq!(db.threads(old).await.unwrap()[0].state, State::Resolved);
}

#[tokio::test]
async fn agent_thread_and_reply_never_wake_their_own_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let db = Clock::default().open(&path).await;
    let id = submit(&db, "work").await;
    let thread = comment(&db, id).await;
    // The public creation operation is human-only. Give the event an agent
    // actor to exercise the filter independently of the comment payload.
    let sql = rusqlite::Connection::open(path).unwrap();
    sql.execute(
        "UPDATE events SET actor='agent:s' WHERE name='thread.created'",
        [],
    )
    .unwrap();
    db.reply(
        "s".into(),
        None,
        Reply {
            thread,
            body: Some("reply".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    db.opened(id, None).await.unwrap();
    assert!(poll(&db, id, Until::Actionable).await.timed_out);
    let other = db
        .wait(
            "other".into(),
            Watch::Reviews(vec![id]),
            None,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(
        names(&other),
        ["review.submitted", "thread.created", "comment.added"]
    );
}

#[tokio::test]
async fn json_for_each_event_and_stored_document() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "tree").await;
    db.opened(id, None).await.unwrap();
    let mut edit = Amendment {
        review: id,
        revision: 1,
        mode: None,
        title: Some("New title".into()),
        why: None,
        notes_why: None,
        summary: None,
        items: None,
    };
    db.amend("s".into(), None, edit.clone()).await.unwrap();
    edit.title = None;
    edit.items = Some(vec![]);
    db.amend("s".into(), None, edit).await.unwrap();
    let thread = comment(&db, id).await;
    db.reply(
        "s".into(),
        None,
        Reply {
            thread,
            claim: true,
            body: Some("fixed".into()),
            state: Some(State::Addressed),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    db.mode(None, None, id, 1, Mode::NonBlocking).await.unwrap();
    db.revise("s".into(), None, next(id)).await.unwrap();
    approve(&db, id, 2).await;
    db.close(id).await.unwrap();
    let second = submit(&db, "other").await;
    db.withdraw("s".into(), None, second).await.unwrap();
    let page = db
        .wait(
            "s".into(),
            Watch::Session("s".into()),
            None,
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap();
    let anchor = json!({"summary":"session.rs 61-64","data":"session.rs 61-64","quote":"expired"});
    let expected = [
        json!({"type":"review.submitted","by":"agent","session":"s","revision":1,"mode":"blocking"}),
        json!({"type":"review.opened","by":"human"}),
        json!({"type":"review.amended","by":"agent","session":"s","revision":1,"title":"New title"}),
        json!({"type":"items.amended","by":"agent","session":"s","revision":1,"removed":[],"moved":[]}),
        json!({"type":"thread.created","by":"human","thread":{
            "id":"th_1","scope":"example","kind":"sample","review":"rv_1","revision":1,
           "state":"open","addressed_in":null,"claimed_by":null,
            "original":anchor,"anchor":anchor,"outdated":false,
            "comments":[{"by":"human","assistant_drafted":true,"body":"Delete it","at":0,"draft":false,"push":false}]}}),
        json!({"type":"thread.claimed","by":"agent","session":"s","thread":"th_1","claimed_by":"s"}),
        json!({"type":"comment.added","by":"agent","session":"s","thread":"th_1",
            "comment":{"by":"agent","session":"s","body":"fixed","at":0,"draft":false,"push":false}}),
        json!({"type":"thread.state_changed","by":"agent","session":"s","thread":"th_1","state":"addressed","revision":null}),
        json!({"type":"review.mode_changed","by":"human","mode":"non_blocking"}),
        json!({"type":"revision.added","by":"agent","session":"s","revision":2,"notes_why":"","notes":"fix","carried":[],"moved":[]}),
        json!({"type":"response.set","by":"human","revision":2,"answered_at":0,
            "option":{"id":"approve","label":"Approve"},"note":null}),
        json!({"type":"review.closed","by":"human"}),
        json!({"type":"review.submitted","by":"agent","session":"s","revision":1,"mode":"blocking"}),
        json!({"type":"review.withdrawn","by":"agent","session":"s"}),
    ];
    let encoded = json!(page);
    assert_eq!(page.events.len(), expected.len());
    for (i, mut event) in expected.into_iter().enumerate() {
        event["seq"] = json!(i + 1);
        event["scope"] = json!("example");
        event["kind"] = json!("sample");
        event["review"] = json!(if i < 12 { "rv_1" } else { "rv_2" });
        event["at"] = json!(0);
        assert_eq!(encoded["events"][i], event);
    }
    assert_eq!(
        encoded["reviews"]["rv_1"]["items"],
        json!({"read":0,"unread":0})
    );
    let decoded: Feedback = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(json!(decoded), encoded);
    let revision = db.get_review(id).await.unwrap().revision;
    assert_eq!(
        json!(revision),
        json!({
            "revision":2,"title":"New title","summary":"Expiry","why":"","notes_why":"","notes":"fix","payload":"second",
            "items":[],
            "changed":[],"rules":{"edition":2},"blocking_required":false,"default_options":true,
            "options":[{"id":"approve","label":"Approve"},{"id":"reject","label":"Request changes"}],"warnings":[]
        })
    );
    assert_eq!(
        json!(Target::Review {
            review: id,
            revision: 1
        }),
        json!({"type":"review","review":"rv_1","revision":1})
    );
    assert_eq!(
        json!(Target::Scope {
            scope: "example".into(),
            kind: "sample".into()
        }),
        json!({"type":"scope","scope":"example","kind":"sample"})
    );
    assert_eq!(
        json!(Author::Human {
            assistant_drafted: false
        }),
        json!({"by":"human"})
    );
    assert_eq!(
        json!(Author::Agent {
            session: "s".into()
        }),
        json!({"by":"agent","session":"s"})
    );
}

#[tokio::test]
async fn concurrent_replay_waits_for_the_first_pin_warning() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    kind.fail_pin.store(true, Ordering::SeqCst);
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause.lock().unwrap() = Some(pause);
    let issue = || {
        let db = db.clone();
        tokio::spawn(async move {
            db.submit("s".into(), Some("retry".into()), input("pin_pause"))
                .await
                .unwrap()
        })
    };
    let first = issue();
    kind.entered.notified().await;
    let mut second = issue();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut second)
            .await
            .is_err()
    );
    assert_eq!(db.list("example".into()).await.unwrap().len(), 1);
    release.send(()).unwrap();
    let receipt = first.await.unwrap();
    assert_eq!(receipt.revision.warnings[0]["code"], "pin_failed");
    assert_eq!(json!(receipt), json!(second.await.unwrap()));
    assert_eq!(kind.pin_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn failed_first_pin_after_restart_persists_the_warning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let db = Clock::default().open(&path).await;
    let id = submit(&db, "restart").await;
    db.shutdown().await;
    // Recreate the durable state immediately after commit, before pin.
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute("UPDATE revisions SET pin_pending=1", [])
        .unwrap();
    let kind = Arc::new(Sample::default());
    kind.fail_pin.store(true, Ordering::SeqCst);
    let db = Store::open(&path, vec![kind], Settings::default())
        .await
        .unwrap();
    db.wait_effects_idle().await.unwrap();
    let warnings = db.get_review(id).await.unwrap().revision.warnings;
    assert_eq!(warnings[0]["code"], "pin_failed");
    let receipt = db
        .submit("s".into(), Some("restart".into()), input("restart"))
        .await
        .unwrap();
    assert_eq!(warnings, receipt.revision.warnings);
}

fn amendment(review: Id) -> Amendment {
    Amendment {
        review,
        revision: 1,
        mode: None,
        title: None,
        why: None,
        notes_why: None,
        summary: None,
        items: None,
    }
}

async fn paused_revision(
    db: &Store,
    kind: &Sample,
    id: Id,
) -> (
    std::sync::mpsc::Sender<()>,
    tokio::task::JoinHandle<Result<Receipt>>,
) {
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause.lock().unwrap() = Some(pause);
    let worker = db.clone();
    let task = tokio::spawn(async move {
        let mut revision = next(id);
        revision.payload = json!("slow");
        worker
            .revise("s".into(), Some("revision".into()), revision)
            .await
    });
    kind.entered.notified().await;
    (release, task)
}

async fn stale_on_change(change: &str) {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let id = submit(&db, "base").await;
    let (release, task) = paused_revision(&db, &kind, id).await;
    match change {
        "mode" => db.mode(None, None, id, 1, Mode::NonBlocking).await.unwrap(),
        "comment" => {
            comment(&db, id).await;
        }
        "start_thread" => {
            db.start_thread(
                "helper".into(),
                None,
                on_review(id),
                json!("survives"),
                "Why?".into(),
                None,
            )
            .await
            .unwrap();
        }
        "amend" => {
            let mut edit = amendment(id);
            edit.title = Some("Changed".into());
            db.amend("s".into(), None, edit).await.unwrap();
        }
        _ => unreachable!(),
    }
    release.send(()).unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(Error::Conflict(Conflict::Stale(_)))
    ));
}

#[tokio::test]
async fn generation_change_mode() {
    stale_on_change("mode").await
}
#[tokio::test]
async fn generation_change_comment() {
    stale_on_change("comment").await
}
#[tokio::test]
async fn start_thread_invalidates_an_in_flight_revision() {
    stale_on_change("start_thread").await
}
#[tokio::test]
async fn generation_change_amendment() {
    stale_on_change("amend").await
}

#[tokio::test]
async fn empty_amendment_does_not_invalidate_preparation() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let id = submit(&db, "base").await;
    let (release, task) = paused_revision(&db, &kind, id).await;
    let mut same = amendment(id);
    same.title = Some(input("base").title);
    same.items = Some(input("base").items);
    for edit in [amendment(id), same] {
        assert!(matches!(
            db.amend("s".into(), None, edit).await,
            Err(Error::Invalid(_))
        ));
    }
    release.send(()).unwrap();
    task.await.unwrap().unwrap();
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted", "revision.added"]
    );
}

async fn racing_replay(revise: bool) {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let id = if revise {
        Some(submit(&db, "base").await)
    } else {
        None
    };
    let issue = || {
        let worker = db.clone();
        tokio::spawn(async move {
            let key = Some("race".into());
            if let Some(id) = id {
                let mut revision = next(id);
                revision.payload = json!("slow");
                worker.revise("s".into(), key, revision).await
            } else {
                worker.submit("s".into(), key, input("slow")).await
            }
        })
    };
    let pause_one = || async {
        let (release, pause) = std::sync::mpsc::channel();
        *kind.pause.lock().unwrap() = Some(pause);
        let task = issue();
        kind.entered.notified().await;
        (release, task)
    };
    let (a, first) = pause_one().await;
    let (b, second) = pause_one().await;
    a.send(()).unwrap();
    let receipt = first.await.unwrap().unwrap();
    b.send(()).unwrap();
    assert_eq!(json!(receipt), json!(second.await.unwrap().unwrap()));
    assert_eq!(
        kind.pin_calls.load(Ordering::SeqCst),
        if revise { 2 } else { 1 }
    );
}

#[tokio::test]
async fn commit_replay_submit() {
    racing_replay(false).await
}
#[tokio::test]
async fn commit_replay_revise() {
    racing_replay(true).await
}

#[tokio::test]
async fn actionable_skips_policy_and_auto_resolution_caused_by_own_revision() {
    let db = Store::open(
        ":memory:",
        vec![Arc::new(Sample::default())],
        Settings {
            auto_resolve: true,
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    let mut request = input("base");
    request.mode = Mode::NonBlocking;
    let id = db.submit("s".into(), None, request).await.unwrap().review;
    let thread = comment(&db, id).await;
    let cursor = poll(&db, id, Until::Any).await.cursor;
    let mut revision = next(id);
    revision.addresses.push(thread);
    revision.payload = json!("strict");
    db.revise("s".into(), None, revision).await.unwrap();
    for session in ["other", "s"] {
        let page = db
            .wait(
                session.into(),
                Watch::Reviews(vec![id]),
                cursor.clone(),
                Until::Actionable,
                Duration::ZERO,
            )
            .await
            .unwrap();
        if session == "s" {
            assert!(page.timed_out, "{:?}", names(&page));
        } else {
            assert_eq!(
                names(&page),
                [
                    "review.mode_changed",
                    "revision.added",
                    "thread.state_changed",
                    "thread.state_changed"
                ]
            );
        }
    }
}

#[tokio::test]
async fn version_without_tables_is_refused() {
    let file = DbFile::new().unwrap();
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.pragma_update(None, "user_version", 1).unwrap();
    let before = std::fs::read(file.path()).unwrap();
    let Err(error) = Store::open(file.path(), vec![], Settings::default()).await else {
        panic!("accepted empty schema")
    };
    assert!(error.to_string().contains("missing table"));
    assert_eq!(std::fs::read(file.path()).unwrap(), before);
}

#[tokio::test]
async fn concurrent_open_initializes_once() {
    let file = DbFile::new().unwrap();
    let open = || Store::open(file.path(), vec![], Settings::default());
    let (a, b) = tokio::join!(open(), open());
    a.unwrap();
    b.unwrap();
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    assert_eq!(
        sql.query_row("SELECT count(*) FROM review_ids", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

async fn failed_delivery(action: &str) {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    let id = submit(&db, "held").await;
    db.hold_comments(id, true).await.unwrap();
    comment(&db, id).await;
    approve(&db, id, 1).await;
    sql.execute_batch("CREATE TRIGGER fail_due BEFORE INSERT ON events WHEN NEW.name='response.set' BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    clock.advance(15_000);
    assert!(matches!(
        db.undo(id).await,
        Err(Error::Conflict(Conflict::DeliveryPending))
    ));
    assert!(matches!(
        db.respond(id, 1, "approve".into(), None, Value::Null).await,
        Err(Error::Conflict(Conflict::DeliveryPending))
    ));
    match action {
        "close" => db.close(id).await.unwrap(),
        "withdraw" => db.withdraw("s".into(), None, id).await.unwrap(),
        "remove" => {
            db.remove(id).await.unwrap();
            assert!(db.list("example".into()).await.unwrap().is_empty());
            return;
        }
        "backoff" => {
            clock.advance(1_000);
            assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
            sql.execute_batch("DROP TRIGGER fail_due").unwrap();
            clock.advance(1_999);
            assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
            clock.advance(1);
            assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
            return;
        }
        _ => unreachable!(),
    }
    clock.advance(60_000);
    let view = db.view(id, None).await.unwrap();
    assert_eq!(
        view.entry.review.status,
        if action == "close" {
            Status::Closed
        } else {
            Status::Withdrawn
        }
    );
    assert_eq!(view.entry.held.unwrap().due, None);
    assert!(view.threads[0].comments[0].draft);
    assert!(view.response.is_none());
}

#[tokio::test]
async fn failed_delivery_close() {
    failed_delivery("close").await
}
#[tokio::test]
async fn failed_delivery_withdraw() {
    failed_delivery("withdraw").await
}
#[tokio::test]
async fn failed_delivery_remove() {
    failed_delivery("remove").await
}
#[tokio::test]
async fn failed_delivery_backoff() {
    failed_delivery("backoff").await
}

#[tokio::test]
async fn post_commit_pin_store_fault_returns_warning_and_retries() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_pin BEFORE UPDATE OF pin_pending ON revisions BEGIN SELECT RAISE(ABORT,'pin write fault'); END;").unwrap();
    let receipt = db.submit("s".into(), None, input("a")).await.unwrap();
    assert_eq!(receipt.revision.warnings[0]["code"], "pin_failed");
    assert_eq!(db.list("example".into()).await.unwrap().len(), 1);
    sql.execute_batch("DROP TRIGGER fail_pin").unwrap();
    clock.advance(1_000);
    db.wait_effects_idle().await.unwrap();
    assert!(
        db.get_review(receipt.review)
            .await
            .unwrap()
            .revision
            .warnings
            .is_empty()
    );
    assert_eq!(
        sql.query_row("SELECT pin_pending FROM revisions", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn live_pin_retries_back_off_and_preserve_keyed_warning() {
    let kind = Arc::new(Sample::default());
    let clock = Clock::default();
    let time = clock.0.clone();
    let db = Store::open(
        ":memory:",
        vec![kind.clone()],
        Settings {
            clock: Arc::new(move || time.load(Ordering::SeqCst)),
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    kind.fail_pin.store(true, Ordering::SeqCst);
    let issue = || db.submit("s".into(), Some("key".into()), input("a"));
    let receipt = issue().await.unwrap();
    assert!(db.view(receipt.review, None).await.unwrap().pin_pending);
    let mut count = 1;
    for delay in [1000, 2000, 4000, 8000, 16000, 32000, 60000, 60000] {
        clock.advance(delay - 1);
        db.wait_effects_idle().await.unwrap();
        assert_eq!(kind.pin_calls.load(Ordering::SeqCst), count);
        clock.advance(1);
        db.wait_effects_idle().await.unwrap();
        count += 1;
        assert_eq!(kind.pin_calls.load(Ordering::SeqCst), count);
    }
    kind.fail_pin.store(false, Ordering::SeqCst);
    clock.advance(60_000);
    db.wait_effects_idle().await.unwrap();
    assert_eq!(*kind.named.lock().unwrap(), [receipt.review]);
    assert!(!db.get_review(receipt.review).await.unwrap().pin_pending);
    assert!(
        db.get_review(receipt.review)
            .await
            .unwrap()
            .revision
            .warnings
            .is_empty()
    );
    assert_eq!(json!(receipt), json!(issue().await.unwrap()));
}

#[tokio::test]
async fn open_and_other_reviews_do_not_wait_for_blocked_pin() {
    let file = DbFile::new().unwrap();
    let db = Clock::default().open(file.path()).await;
    submit(&db, "pin_pause").await;
    let other = submit(&db, "fast").await;
    db.shutdown().await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute("UPDATE revisions SET pin_pending=1", [])
        .unwrap();
    let kind = Arc::new(Sample::default());
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause.lock().unwrap() = Some(pause);
    tokio::time::timeout(Duration::from_secs(2), async {
        let db = Store::open(file.path(), vec![kind.clone()], Settings::default())
            .await
            .unwrap();
        kind.entered.notified().await;
        kind.pinned.notified().await;
        assert!(kind.named.lock().unwrap().contains(&other));
        release.send(()).unwrap();
        db.wait_effects_idle().await.unwrap();
        assert_eq!(kind.named.lock().unwrap().len(), 2);
    })
    .await
    .expect("startup and independent retries cannot wait for a blocked pin");
}

#[tokio::test]
async fn hung_pin_times_out_and_removal_can_commit() {
    let clock = Clock::default();
    let time = clock.0.clone();
    let kind = Arc::new(Sample::default());
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause.lock().unwrap() = Some(pause);
    let db = Store::open(
        ":memory:",
        vec![kind.clone()],
        Settings {
            clock: Arc::new(move || time.load(Ordering::SeqCst)),
            effect_timeout_ms: 100,
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        let receipt = db
            .submit("s".into(), None, input("pin_pause"))
            .await
            .unwrap();
        assert_eq!(receipt.revision.warnings[0]["code"], "pin_failed");
        db.close(receipt.review).await.unwrap();
        let removal = db.remove(receipt.review).await.unwrap();
        assert_eq!(removal.warnings[0]["code"], "cleanup_failed");
        clock.advance(1_000);
        release.send(()).unwrap();
        db.wait_effects_idle().await.unwrap();
        assert!(kind.named.lock().unwrap().is_empty());
    })
    .await
    .expect("hung pin blocked the call or removal");
}

#[tokio::test]
async fn cleanup_timeout_returns_warning_and_finishes_late() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let id = submit(&db, "a").await;
    db.close(id).await.unwrap();
    db.update_settings(Settings {
        effect_timeout_ms: 100,
        ..Settings::default()
    })
    .await
    .unwrap();
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause.lock().unwrap() = Some(pause);
    kind.pause_cleanup.store(true, Ordering::SeqCst);
    let removal = tokio::time::timeout(Duration::from_secs(2), db.remove(id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(removal.warnings[0]["code"], "cleanup_failed");
    assert!(matches!(
        db.get(id).await,
        Err(Error::Missing(Missing::Review))
    ));
    release.send(()).unwrap();
    db.wait_effects_idle().await.unwrap();
    assert!(kind.named.lock().unwrap().is_empty());
}

#[tokio::test]
async fn panic_on_retry_is_local_and_unknown_kinds_are_retired() {
    let file = DbFile::new().unwrap();
    let db = Clock::default().open(file.path()).await;
    let broken = db
        .submit("s".into(), None, input("pin_panic"))
        .await
        .unwrap();
    assert_eq!(broken.revision.warnings[0]["code"], "pin_failed");
    let fast = submit(&db, "fast").await;
    let removed = submit(&db, "old").await;
    db.close(removed).await.unwrap();
    db.remove(removed).await.unwrap();
    db.shutdown().await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute("UPDATE revisions SET pin_pending=1", [])
        .unwrap();
    sql.execute(
        "UPDATE removed SET cleanup_kind='unknown',cleanup_scope='example'",
        [],
    )
    .unwrap();
    let kind = Arc::new(Sample::default());
    let db = Store::open(file.path(), vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    db.wait_effects_idle().await.unwrap();
    assert_eq!(*kind.named.lock().unwrap(), [fast]);
    assert!(db.get_review(broken.review).await.unwrap().pin_pending);
    assert!(
        !sql.prepare("SELECT 1 FROM removed WHERE cleanup_kind IS NOT NULL")
            .unwrap()
            .exists([])
            .unwrap()
    );
    db.shutdown().await;
    let db = Store::open(file.path(), vec![], Settings::default())
        .await
        .unwrap();
    db.wait_effects_idle().await.unwrap();
    let live = db.get_review(broken.review).await.unwrap();
    assert!(!live.pin_pending);
    assert_eq!(live.revision.warnings[0]["code"], "pin_abandoned");
    db.shutdown().await;
    let db = Store::open(file.path(), vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    db.wait_effects_idle().await.unwrap();
    assert_eq!(kind.pin_calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn revision_write_fault_does_not_lose_keyed_warning() {
    let file = DbFile::new().unwrap();
    let db = Clock::default().open(file.path()).await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_pin BEFORE UPDATE ON revisions BEGIN SELECT RAISE(ABORT,'write fault'); END;").unwrap();
    let issue = || db.submit("s".into(), Some("key".into()), input("x"));
    let receipt = issue().await.unwrap();
    assert_eq!(receipt.revision.warnings[0]["code"], "pin_failed");
    assert!(db.get_review(receipt.review).await.unwrap().pin_pending);
    assert_eq!(json!(receipt), json!(issue().await.unwrap()));
    db.shutdown().await;
    sql.execute_batch("DROP TRIGGER fail_pin").unwrap();
    let db = Clock::default().open(file.path()).await;
    db.wait_effects_idle().await.unwrap();
    assert!(!db.view(receipt.review, None).await.unwrap().pin_pending);
    assert_eq!(
        json!(receipt),
        json!(
            db.submit("s".into(), Some("key".into()), input("x"))
                .await
                .unwrap()
        )
    );
}

#[tokio::test]
async fn worker_timer_retries_a_pin_without_another_request() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    kind.fail_pin.store(true, Ordering::SeqCst);
    let id = submit(&db, "a").await;
    kind.fail_pin.store(false, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(5), kind.pinned.notified())
        .await
        .expect("worker did not wake on the retry deadline");
    db.wait_effects_idle().await.unwrap();
    assert_eq!(*kind.named.lock().unwrap(), [id]);
}

#[tokio::test]
async fn delivery_backoff_is_local_to_one_review() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let first = submit(&db, "first").await;
    let second = submit(&db, "second").await;
    approve(&db, first, 1).await;
    clock.advance(500);
    approve(&db, second, 1).await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_first BEFORE INSERT ON events WHEN NEW.name='response.set' AND NEW.review=1 BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    clock.advance(14_500);
    assert_eq!(db.get(first).await.unwrap().status, Status::Pending);
    // A different due response wakes the timer during the first retry delay.
    sql.execute_batch("DROP TRIGGER fail_first").unwrap();
    clock.advance(500);
    assert_eq!(db.get(second).await.unwrap().status, Status::Responded);
    assert_eq!(db.get(first).await.unwrap().status, Status::Pending);
    clock.advance(499);
    assert_eq!(db.get(first).await.unwrap().status, Status::Pending);
    clock.advance(1);
    assert_eq!(db.get(first).await.unwrap().status, Status::Responded);
}

#[tokio::test]
async fn restarted_replay_times_out_behind_an_earlier_pin() {
    let file = DbFile::new().unwrap();
    let db = Clock::default().open(file.path()).await;
    let id = submit(&db, "pin_pause").await;
    db.revise("s".into(), Some("revision".into()), next(id))
        .await
        .unwrap();
    db.shutdown().await;
    rusqlite::Connection::open(file.path())
        .unwrap()
        .execute("UPDATE revisions SET pin_pending=1", [])
        .unwrap();

    let kind = Arc::new(Sample::default());
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause.lock().unwrap() = Some(pause);
    let db = Store::open(
        file.path(),
        vec![kind.clone()],
        Settings {
            effect_timeout_ms: 100,
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    // The earlier pin is held until release, so a replay that waits on it
    // never returns. The bound only ends that wait; the replay itself takes
    // the 100 ms effect timeout, which a loaded machine can stretch past 2 s.
    tokio::time::timeout(Duration::from_secs(30), kind.entered.notified())
        .await
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        db.revise("s".into(), Some("revision".into()), next(id)),
    )
    .await;
    release.send(()).unwrap();
    let receipt = result.expect("replay waited for the earlier pin").unwrap();
    assert_eq!(receipt.revision.warnings[0]["code"], "pin_failed");
    db.wait_effects_idle().await.unwrap();
}

#[tokio::test]
async fn retry_for_an_older_hold_does_not_allow_queue_removal() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "held").await;
    approve(&db, id, 1).await;
    db.revise("s".into(), None, next(id)).await.unwrap();
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_due BEFORE INSERT ON events WHEN NEW.name='response.set' BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    clock.advance(15_000);
    assert!(matches!(
        db.remove(id).await,
        Err(Error::Conflict(Conflict::Pending))
    ));
    assert_eq!(db.inbox().await.unwrap().0[0].review.id, id);
}

#[tokio::test]
async fn broken_claim_expiry_does_not_block_delivery() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "held").await;
    let thread = comment(&db, id).await;
    db.reply(
        "other".into(),
        None,
        Reply {
            thread,
            claim: true,
            ..Reply::default()
        },
    )
    .await
    .unwrap();
    approve(&db, id, 1).await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        "CREATE TRIGGER fail_expiry BEFORE UPDATE OF claimed_by ON threads
        WHEN NEW.claimed_by IS NULL BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    clock.advance(1_800_000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
    assert_eq!(
        db.get_review(id).await.unwrap().threads[0]
            .claimed_by
            .as_deref(),
        Some("other")
    );
}

fn on_review(review: Id) -> Target {
    Target::Review {
        review,
        revision: 1,
    }
}

#[tokio::test]
async fn coverage_advice_is_only_in_the_submission_receipt() {
    let db = Clock::default().memory().await;
    let mut request = input("partial");
    request.items.clear();
    for _ in 0..2 {
        let result = db
            .submit("s".into(), Some("key".into()), request.clone())
            .await
            .unwrap();
        assert!(result.revision.items.is_empty());
        assert_eq!(
            result.revision.warnings,
            [json!({"code":"unlisted_changes","paths":["time.rs"]})]
        );
        let view = db.view(result.review, None).await.unwrap();
        assert!(view.revision.items.is_empty());
        assert!(view.revision.warnings.is_empty());
        assert_eq!(json!(view.entry.review.items), json!({"read":0,"unread":0}));
        assert!(
            db.get_review(result.review)
                .await
                .unwrap()
                .revision
                .warnings
                .is_empty()
        );
    }
}

#[tokio::test]
async fn review_additions_are_attributed_keyed_and_independent_of_the_answer() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "first").await;
    let mut item = extra("it_2");
    item.added_by = Some(Author::Human {
        assistant_drafted: false,
    });
    for _ in 0..2 {
        let result = db
            .add_items(
                "s".into(),
                Some("k".into()),
                on_review(id),
                vec![item.clone()],
            )
            .await
            .unwrap();
        assert_eq!(
            json!(result[0].added_by),
            json!({"by":"agent","session":"s"})
        );
    }
    assert!(matches!(
        db.add_items(
            "s".into(),
            Some("k".into()),
            on_review(id),
            vec![extra("x")]
        )
        .await,
        Err(Error::KeyConflict)
    ));
    approve(&db, id, 1).await;
    db.add_items("other".into(), None, on_review(id), vec![extra("third")])
        .await
        .unwrap();
    clock.advance(15_000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
    db.add_own_items(None, on_review(id), vec![extra("")])
        .await
        .unwrap();
    let view = db.view(id, None).await.unwrap();
    assert_eq!(view.entry.review.status, Status::Responded);
    assert_eq!(view.entry.review.items.unread, 4);
    assert_eq!(view.response.unwrap().option.unwrap().id, "approve");
    assert_eq!(
        json!(view.revision.items[0].added_by),
        json!({"by":"agent","session":"s"})
    );
    assert_eq!(
        json!(view.revision.items[2].added_by),
        json!({"by":"agent","session":"other"})
    );
    assert_eq!(
        json!(view.revision.items[3].added_by),
        json!({"by":"human"})
    );
    let page = poll(&db, id, Until::Any).await;
    assert_eq!(
        names(&page),
        [
            "review.submitted",
            "items.added",
            "items.added",
            "response.set",
            "items.added"
        ]
    );
    assert_eq!(
        json!(page.events[2]),
        json!({"seq":3,"scope":"example","review":"rv_1","kind":"sample","by":"agent","session":"other","at":0,"type":"items.added","revision":1,"items":["third"]})
    );
    assert_eq!(
        json!(page.events[4]),
        json!({"seq":5,"scope":"example","review":"rv_1","kind":"sample","by":"human","at":15000,"type":"items.added","revision":1,"items":["item-time.rs"]})
    );
    db.close(id).await.unwrap();
    assert!(matches!(
        db.add_own_items(None, on_review(id), vec![extra("new")])
            .await,
        Err(Error::Conflict(Conflict::Ended))
    ));
    db.remove(id).await.unwrap();
    assert!(matches!(
        db.add_items("s".into(), Some("k".into()), on_review(id), vec![item])
            .await,
        Err(Error::Removed)
    ));
}

#[tokio::test]
async fn invalid_additions_leave_the_list_and_events_alone() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    let mut bad = extra("bad");
    bad.target = Value::Null;
    for items in [
        vec![],
        vec![bad],
        vec![extra("it_1")],
        vec![extra("x"), extra("x")],
        vec![extra(""), extra("")],
    ] {
        assert!(matches!(
            db.add_own_items(None, on_review(id), items).await,
            Err(Error::Invalid(_))
        ));
    }
    assert_eq!(db.get(id).await.unwrap().items.unread, 1);
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted"]
    );
    db.revise("s".into(), None, next(id)).await.unwrap();
    assert!(matches!(
        db.add_own_items(None, on_review(id), vec![extra("x")])
            .await,
        Err(Error::Conflict(Conflict::Superseded(..)))
    ));
    db.withdraw("s".into(), None, id).await.unwrap();
    assert!(matches!(
        db.add_items(
            "s".into(),
            None,
            Target::Review {
                review: id,
                revision: 2
            },
            vec![extra("x")]
        )
        .await,
        Err(Error::Conflict(Conflict::Ended))
    ));
}

#[tokio::test]
async fn an_append_during_revision_preparation_is_mapped_and_checked_like_submitted_items() {
    let kind = Arc::new(Sample::default());
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    let id = submit(&db, "a").await;
    let (release, task) = paused_revision(&db, &kind, id).await;
    db.add_own_items(None, on_review(id), vec![extra("late")])
        .await
        .unwrap();
    db.check(id, 1, "late".into(), true).await.unwrap();
    release.send(()).unwrap();
    let receipt = task.await.unwrap().unwrap();
    assert_eq!(receipt.carried, ["late"]);
    assert_eq!(kind.prepares.load(Ordering::SeqCst), 2);
    let view = db.view(id, None).await.unwrap();
    assert_eq!(view.revision.items[1].id, "late");
    assert_eq!(
        json!(view.revision.items[1].added_by),
        json!({"by":"human"})
    );
    assert!(view.checks["late"].carried);
    let mut changed = next(id);
    changed.payload = json!({"identity":"new","changed":{"late":"new target"}});
    db.revise("s".into(), None, changed).await.unwrap();
    let changed = db.view(id, None).await.unwrap();
    assert_eq!(changed.revision.items[1].target, "new target");
    assert!(!changed.checks.contains_key("late"));
    let mut replacement = next(id);
    replacement.items = Some(vec![]);
    let result = db.revise("s".into(), None, replacement).await.unwrap();
    assert_eq!(result.revision.items.len(), 1);
    assert_eq!(result.revision.items[0].id, "late");
    assert_eq!(db.view(id, Some(1)).await.unwrap().revision.items.len(), 2);
}

fn repo_target() -> Target {
    Target::Scope {
        scope: "example".into(),
        kind: "sample".into(),
    }
}

fn reading_list() -> ReadingList {
    ReadingList {
        id: 0,
        scope: "example".into(),
        kind: "sample".into(),
        title: "Time".into(),
        items: vec![extra("a")],
    }
}

#[tokio::test]
async fn repository_list_and_progress_survive_restart_without_a_review() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    assert!(matches!(
        db.add_own_items(None, repo_target(), vec![extra("x")])
            .await,
        Err(Error::Missing(Missing::ReadingList))
    ));
    for _ in 0..2 {
        db.set_reading_list("s".into(), Some("create".into()), reading_list())
            .await
            .unwrap();
    }
    db.check_list_item("example".into(), "a".into(), true)
        .await
        .unwrap();
    db.add_own_items(None, repo_target(), vec![extra("b")])
        .await
        .unwrap();
    db.add_items(
        "other".into(),
        Some("append".into()),
        repo_target(),
        vec![extra("c")],
    )
    .await
    .unwrap();
    db.shutdown().await;
    let db = clock.open(file.path()).await;
    let view = db.list_view(repo_target()).await.unwrap();
    assert_eq!(view.list.title, "Time");
    assert_eq!(view.list.items.len(), 3);
    assert_eq!(
        json!(view.list.items[0].added_by),
        json!({"by":"agent","session":"s"})
    );
    assert_eq!(json!(view.list.items[1].added_by), json!({"by":"human"}));
    assert_eq!(json!(view.checks), json!({"a":{"at":0,"carried":false}}));
    assert!(
        json!(db.reading_list("example".into()).await.unwrap())
            .get("checks")
            .is_none()
    );
    db.check_list_item("example".into(), "a".into(), false)
        .await
        .unwrap();
    assert!(db.list_view(repo_target()).await.unwrap().checks.is_empty());
    assert!(matches!(
        db.check_list_item("example".into(), "missing".into(), true)
            .await,
        Err(Error::Missing(Missing::Item))
    ));
    db.check_list_item("example".into(), "a".into(), true)
        .await
        .unwrap();
    db.check_list_item("example".into(), "b".into(), true)
        .await
        .unwrap();
    let mut replacement = reading_list();
    replacement.title = "New".into();
    replacement.id = db.reading_list("example".into()).await.unwrap().id;
    db.set_reading_list("other".into(), None, replacement)
        .await
        .unwrap();
    let view = db.list_view(repo_target()).await.unwrap();
    assert_eq!(json!(view.checks), json!({"b":{"at":0,"carried":false}}));
    assert_eq!(view.list.items.len(), 1);
    assert_eq!(view.list.items[0].id, "b");
    assert_eq!(json!(view.list.items[0].added_by), json!({"by":"human"}));
    assert_eq!(view.list.title, "New");
    db.add_items(
        "other".into(),
        Some("append".into()),
        repo_target(),
        vec![extra("c")],
    )
    .await
    .unwrap();
    assert_eq!(
        db.reading_list("example".into()).await.unwrap().items.len(),
        1
    );
    assert!(matches!(
        db.remove_reading_list("other".into(), None, repo_target())
            .await,
        Err(Error::Conflict(Conflict::ReaderItems))
    ));
    for _ in 0..2 {
        db.remove_own_reading_list(Some("remove".into()), repo_target())
            .await
            .unwrap();
    }
    assert!(matches!(
        db.reading_list("example".into()).await,
        Err(Error::Missing(Missing::ReadingList))
    ));
    let (queue, history) = db.inbox().await.unwrap();
    assert!(queue.is_empty() && history.is_empty());
    let events = db
        .wait(
            "s".into(),
            Watch::Scope("example".into()),
            None,
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap()
        .events;
    assert_eq!(
        json!(events),
        json!([
            {"seq":1,"scope":"example","review":null,"kind":"sample","by":"agent","session":"s","at":0,"type":"reading_list.set","title":"Time","items":["a"],"moved":[],"list":"rl_1"},
            {"seq":2,"scope":"example","review":null,"kind":"sample","by":"human","at":0,"type":"items.added","items":["b"],"list":"rl_1"},
            {"seq":3,"scope":"example","review":null,"kind":"sample","by":"agent","session":"other","at":0,"type":"items.added","items":["c"],"list":"rl_1"},
            {"seq":4,"scope":"example","review":null,"kind":"sample","by":"agent","session":"other","at":0,"type":"reading_list.set","title":"New","items":["b"],"moved":[],"list":"rl_1"},
            {"seq":5,"scope":"example","review":null,"kind":"sample","by":"human","at":0,"type":"reading_list.removed","list":"rl_1"}
        ])
    );
}

#[tokio::test]
async fn repository_list_validation_and_events_are_atomic_and_scoped() {
    let file = DbFile::new().unwrap();
    let db = Clock::default().open(file.path()).await;
    let mut invalid = reading_list();
    invalid.title.clear();
    assert!(
        db.set_reading_list("s".into(), None, invalid)
            .await
            .is_err()
    );
    let mut invalid = reading_list();
    invalid.items[0].target = Value::Null;
    assert!(
        db.set_reading_list("s".into(), None, invalid)
            .await
            .is_err()
    );
    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
    let mut other = reading_list();
    other.scope = "other".into();
    db.set_reading_list("s".into(), None, other).await.unwrap();
    db.remove_reading_list(
        "s".into(),
        None,
        Target::Scope {
            scope: "other".into(),
            kind: "sample".into(),
        },
    )
    .await
    .unwrap();
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        "CREATE TRIGGER fail_event BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    assert!(
        db.add_own_items(None, repo_target(), vec![extra("b")])
            .await
            .is_err()
    );
    assert!(
        db.remove_reading_list("s".into(), None, repo_target())
            .await
            .is_err()
    );
    assert_eq!(
        db.reading_list("example".into()).await.unwrap().items.len(),
        1
    );
}

#[tokio::test]
async fn version_one_upgrade_keeps_curated_items_checks_and_keyed_receipts() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "old").await;
    db.check(id, 1, "it_1".into(), true).await.unwrap();
    db.revise("s".into(), Some("r".into()), next(id))
        .await
        .unwrap();
    db.shutdown().await;
    // Version 1 had a fourth, generated priority and no list table.
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        r#"
        PRAGMA journal_mode=DELETE;
        DROP TABLE reading_lists;
        ALTER TABLE comments DROP COLUMN push;
        ALTER TABLE threads DROP COLUMN state_session;
        ALTER TABLE threads RENAME COLUMN legacy_intent TO intent;
        PRAGMA user_version=1;
        UPDATE revisions SET document=json_insert(json_remove(document,'$.items[0].added_by','$.items[0].section'),'$.items[0].priority','high',
            '$.items[#]',json('{"id":"old","priority":"generated","target":"other","note":""}'));
        INSERT INTO checks VALUES(1,2,'old',0,1);
        UPDATE calls SET result=json_insert(json_remove(result,'$.items[0].added_by','$.items[0].section'),'$.items[0].priority','high',
            '$.items[#]',json('{"id":"old","priority":"generated","target":"other","note":""}'),
            '$.carried[#]','old');
    "#,
    )
    .unwrap();
    let db = clock.open(file.path()).await;
    let view = db.view(id, None).await.unwrap();
    assert_eq!(view.revision.items, input("old").items);
    assert_eq!(view.checks.len(), 1);
    assert!(view.checks["it_1"].carried);
    let replay = db
        .revise("s".into(), Some("r".into()), next(id))
        .await
        .unwrap();
    assert_eq!(replay.revision.items, view.revision.items);
    assert_eq!(replay.carried, ["it_1"]);
    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
}

#[tokio::test]
async fn replacement_after_a_clock_step_does_not_inherit_a_failed_delivery() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "held").await;
    approve(&db, id, 1).await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_due BEFORE INSERT ON events WHEN NEW.name='response.set' BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    clock.advance(15_000);
    assert!(matches!(
        db.undo(id).await,
        Err(Error::Conflict(Conflict::DeliveryPending))
    ));
    clock.advance(-500);
    approve(&db, id, 1).await;
    assert!(matches!(
        db.remove(id).await,
        Err(Error::Conflict(Conflict::Pending))
    ));
    sql.execute_batch("DROP TRIGGER fail_due").unwrap();
    clock.advance(15_000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
}

async fn list_store() -> (Store, Arc<Sample>) {
    let kind = Arc::new(Sample::default());
    kind.number_ids.store(true, Ordering::SeqCst);
    let db = Store::open(":memory:", vec![kind.clone()], Settings::default())
        .await
        .unwrap();
    (db, kind)
}

async fn pause_items<T: Send + 'static>(
    kind: &Sample,
    work: impl Future<Output = T> + Send + 'static,
) -> (std::sync::mpsc::Sender<()>, tokio::task::JoinHandle<T>) {
    let (release, pause) = std::sync::mpsc::channel();
    *kind.pause_items.lock().unwrap() = Some(pause);
    let task = tokio::spawn(work);
    tokio::time::timeout(Duration::from_secs(5), kind.entered.notified())
        .await
        .expect("item preparation did not start");
    (release, task)
}

#[tokio::test]
async fn each_explanation_has_a_list_of_its_own() {
    let (file, clock) = (DbFile::new().unwrap(), Clock::default());
    let db = clock.open(file.path()).await;
    let extra = |id: &str| Item {
        target: json!(format!("{id}.rs")),
        ..extra(id)
    };
    let titled = |title: &str, id: &str| ReadingList {
        title: title.into(),
        items: vec![extra(id)],
        ..reading_list()
    };
    let set = async |session: &str, list| {
        clock.advance(1);
        db.set_reading_list(session.into(), None, list).await
    };
    let of = |list: &ReadingList| Target::List {
        scope: list.scope.clone(),
        list: list.id,
    };
    let ids = async |list: &ReadingList| {
        let view = db.list_view(of(list)).await.unwrap();
        let ids: Vec<_> = view.list.items.into_iter().map(|i| i.id).collect();
        (ids.join(" "), view.checks.into_keys().collect::<Vec<_>>())
    };
    let first = set("s", titled("Sessions", "a")).await.unwrap();
    let tick = |list: &ReadingList| db.check_item(of(list), "a".into(), json!("a.rs"), None, true);
    tick(&first).await.unwrap();
    db.add_own_items(None, of(&first), vec![extra("mine")])
        .await
        .unwrap();
    // Another title and another session each begin one. The entry with the same name and
    // place is not ticked there.
    let second = set("s", titled("Queue", "a")).await.unwrap();
    let third = set("other", titled("Sessions", "a")).await.unwrap();
    assert!(first.id < second.id && second.id < third.id);
    let one = ("a mine".to_owned(), vec!["a".to_owned()]);
    assert_eq!(ids(&first).await, one);
    assert_eq!(ids(&second).await, ("a".into(), vec![]));
    // The same explanation again is written over, and an id names any of them.
    let again = set("s", titled("Sessions", "a")).await.unwrap();
    assert_eq!((again.id, ids(&first).await), (first.id, one));
    let named = ReadingList {
        id: first.id,
        ..titled("Renamed", "b")
    };
    set("other", named).await.unwrap();
    assert_eq!(ids(&first).await, ("b mine".into(), vec![]));
    let elsewhere = ReadingList {
        id: first.id,
        scope: "elsewhere".into(),
        ..reading_list()
    };
    assert!(matches!(
        set("s", elsewhere).await,
        Err(Error::Missing(Missing::ReadingList))
    ));
    // Without an id an agent adds to its own last one, or else to the newest.
    let add = async |session: &str, id: &str| {
        let items = vec![extra(id)];
        let added = db.add_items(session.into(), None, repo_target(), items);
        added.await.unwrap()
    };
    add("s", "own").await;
    assert_eq!(ids(&second).await.0, "a own");
    add("new", "last").await;
    let lists = db.reading_lists(Some("example".into())).await.unwrap();
    let counts: Vec<_> = lists.iter().map(|l| (l.id, l.read, l.total)).collect();
    assert_eq!(
        counts,
        [(first.id, 0, 3), (third.id, 0, 1), (second.id, 0, 2)]
    );
    // It takes away only its own then, and one with the person's entries stays.
    let remove = |session: &str, target| db.remove_reading_list(session.into(), None, target);
    assert!(remove("new", repo_target()).await.is_err());
    remove("s", repo_target()).await.unwrap();
    assert!(db.list_view(of(&second)).await.is_err());
    assert!(remove("other", of(&first)).await.is_err());
    db.remove_own_reading_list(None, of(&first)).await.unwrap();
    assert_eq!(ids(&third).await.1, Vec::<String>::new());
    // A page that still shows a list that went ticks nothing on the next one.
    db.remove_own_reading_list(None, of(&third)).await.unwrap();
    let next = set("s", titled("Next", "a")).await.unwrap();
    assert!(next.id > third.id && tick(&third).await.is_err());
}

#[tokio::test]
async fn a_removed_list_comes_back_until_a_later_start() {
    let (file, clock) = (DbFile::new().unwrap(), Clock::default());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    clock.advance(now.unwrap().as_millis().try_into().unwrap());
    let db = clock.open(file.path()).await;
    let set = async |db: &Store| db.set_reading_list("s".into(), None, reading_list()).await;
    let first = set(&db).await.unwrap();
    let target = Target::List {
        scope: "example".into(),
        list: first.id,
    };
    let mine = Item {
        target: json!("mine.rs"),
        ..extra("mine")
    };
    db.add_own_items(None, target.clone(), vec![mine])
        .await
        .unwrap();
    let tick = async |db: &Store| {
        let expected = json!("mine.rs");
        db.check_item(target.clone(), "mine".into(), expected, None, true)
            .await
    };
    tick(&db).await.unwrap();
    let before = json!(db.list_view(target.clone()).await.unwrap());
    db.remove_own_reading_list(None, target.clone())
        .await
        .unwrap();
    // Nothing reaches it, and the agent that writes it again gets another one.
    assert!(db.repositories().await.unwrap().is_empty());
    assert!(tick(&db).await.is_err());
    let again = set(&db).await.unwrap();
    assert!(again.id > first.id);
    db.shutdown().await;
    let db = clock.open(file.path()).await;
    let restore = async |db: &Store| db.restore_reading_list("example".into(), first.id).await;
    restore(&db).await.unwrap();
    assert!(restore(&db).await.is_err());
    assert_eq!(json!(db.list_view(target.clone()).await.unwrap()), before);
    assert_eq!(db.reading_lists(None).await.unwrap().len(), 2);
    db.remove_own_reading_list(None, target.clone())
        .await
        .unwrap();
    db.shutdown().await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute("UPDATE reading_lists SET removed=removed-90000000", [])
        .unwrap();
    drop(sql);
    let db = clock.open(file.path()).await;
    assert!(restore(&db).await.is_err());
    assert_eq!(db.reading_lists(None).await.unwrap().len(), 1);
}

#[tokio::test]
async fn addition_refuses_a_replaced_or_removed_repository_list() {
    for action in ["replace", "remove", "recreate"] {
        let (db, kind) = list_store().await;
        let list = db.set_reading_list("s".into(), None, reading_list()).await;
        let mut list = list.unwrap();
        let worker = db.clone();
        let (release, task) = pause_items(&kind, async move {
            worker
                .add_own_items(None, repo_target(), vec![extra("late")])
                .await
        })
        .await;
        if action != "replace" {
            db.remove_reading_list("s".into(), None, repo_target())
                .await
                .unwrap();
        }
        if action != "remove" {
            // Even an identical replacement is a different list.
            if action == "recreate" {
                list = reading_list();
            }
            db.set_reading_list("other".into(), None, list)
                .await
                .unwrap();
        }
        release.send(()).unwrap();
        assert!(
            matches!(
                task.await.unwrap(),
                Err(Error::Conflict(Conflict::StaleList))
            ),
            "{action}"
        );
        if action != "remove" {
            assert_eq!(
                db.reading_list("example".into()).await.unwrap().items.len(),
                1
            );
        }
    }
}

#[tokio::test]
async fn addition_rechecks_the_review_revision_at_commit() {
    let (db, kind) = list_store().await;
    let id = submit(&db, "a").await;
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        worker
            .add_own_items(None, on_review(id), vec![extra("late")])
            .await
    })
    .await;
    db.revise("s".into(), None, next(id)).await.unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(Error::Conflict(Conflict::Superseded(..)))
    ));
    assert_eq!(db.view(id, Some(1)).await.unwrap().revision.items.len(), 1);
}

#[tokio::test]
async fn mixed_mode_amendment_rechecks_the_reader_and_revision_after_preparation() {
    for first in ["hold", "answer", "mode", "revision", "close", "withdraw"] {
        let (db, kind) = list_store().await;
        let id = submit(&db, "first").await;
        db.check(id, 1, "it_1".into(), true).await.unwrap();
        let worker = db.clone();
        let (release, task) = pause_items(&kind, async move {
            let edit = Amendment {
                mode: Some(Mode::NonBlocking),
                title: Some("Amended".into()),
                items: Some(vec![]),
                ..amendment(id)
            };
            worker.amend("s".into(), Some("switch".into()), edit).await
        })
        .await;
        match first {
            "hold" => approve(&db, id, 1).await,
            "answer" => {
                db.record_decision(
                    "other".into(),
                    None,
                    ReviewDecision {
                        review: id,
                        revision: 1,
                        option: Some("approve".into()),
                        note: None,
                        close: false,
                    },
                )
                .await
                .unwrap();
            }
            "mode" => db.mode(None, None, id, 1, Mode::NonBlocking).await.unwrap(),
            "revision" => {
                db.revise("s".into(), None, next(id)).await.unwrap();
            }
            "close" => db.close(id).await.unwrap(),
            "withdraw" => db.withdraw("s".into(), None, id).await.unwrap(),
            _ => unreachable!(),
        }
        let expected = json!(db.view(id, None).await.unwrap());
        let events = json!(poll(&db, id, Until::Any).await);
        release.send(()).unwrap();
        let error = task.await.unwrap().unwrap_err();
        assert!(
            matches!(
                (first, &error),
                ("hold", Error::Conflict(Conflict::AnswerPending))
                    | ("answer", Error::Conflict(Conflict::Answered))
                    | ("mode" | "revision", Error::Conflict(Conflict::Stale(_)))
                    | ("close" | "withdraw", Error::Conflict(Conflict::Ended))
            ),
            "{first}: {error:?}"
        );
        assert_eq!(json!(db.view(id, None).await.unwrap()), expected);
        assert_eq!(json!(poll(&db, id, Until::Any).await), events);
    }
}

#[tokio::test]
async fn amendment_refuses_an_intervening_unread_addition() {
    let (db, kind) = list_store().await;
    let id = submit(&db, "a").await;
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        let mut edit = amendment(id);
        edit.items = Some(vec![]);
        worker.amend("s".into(), None, edit).await
    })
    .await;
    db.add_own_items(None, on_review(id), vec![extra("late")])
        .await
        .unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(Error::Conflict(Conflict::Stale(_)))
    ));
    assert_eq!(
        db.view(id, None).await.unwrap().revision.items[1].id,
        "late"
    );
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted", "items.added"]
    );
}

#[tokio::test]
async fn repository_addition_numbers_after_existing_items() {
    let (db, _) = list_store().await;
    let mut list = reading_list();
    list.items[0].id.clear();
    db.set_reading_list("s".into(), None, list).await.unwrap();
    let added = db
        .add_own_items(None, repo_target(), vec![extra("")])
        .await
        .unwrap();
    assert_eq!(added[0].id, "it_2");
}

async fn concurrent_additions(first: &'static str, second: &str) {
    let (db, kind) = list_store().await;
    let id = submit(&db, "a").await;
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        worker
            .add_items("first".into(), None, on_review(id), vec![extra(first)])
            .await
    })
    .await;
    db.add_items("second".into(), None, on_review(id), vec![extra(second)])
        .await
        .unwrap();
    release.send(()).unwrap();
    let result = task.await.unwrap();
    if first.is_empty() && matches!(result, Err(Error::Conflict(Conflict::Stale(_)))) {
        db.add_items("first".into(), None, on_review(id), vec![extra(first)])
            .await
            .unwrap();
    } else {
        result.unwrap();
    }
    let items = db.view(id, None).await.unwrap().revision.items;
    assert_eq!(items.len(), 3);
    assert_eq!(items[1].id, if second.is_empty() { "it_2" } else { second });
    assert_eq!(items[2].id, if first.is_empty() { "it_3" } else { first });
    assert_eq!(
        json!(items[1].added_by),
        json!({"by":"agent","session":"second"})
    );
    assert_eq!(
        json!(items[2].added_by),
        json!({"by":"agent","session":"first"})
    );
}

#[tokio::test]
async fn concurrent_additions_with_generated_ids() {
    concurrent_additions("", "").await;
}

#[tokio::test]
async fn concurrent_additions_with_distinct_explicit_ids() {
    concurrent_additions("one", "two").await;
}

fn reader_pair() -> Vec<Item> {
    let mut other = extra("other");
    other.target = json!("context.rs");
    vec![extra("mine"), other]
}

fn replacement_items() -> Vec<Item> {
    let mut same_target = extra("agent-id");
    same_target.note = "Follow the new call site".into();
    vec![same_target]
}

fn assert_reader_items(items: &[Item]) {
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "mine");
    assert_eq!(items[0].note, "Follow the new call site");
    assert_eq!(items[1].id, "other");
    for item in items {
        assert_eq!(json!(item.added_by), json!({"by":"human"}));
    }
}

#[tokio::test]
async fn explicit_review_lists_keep_reader_targets_and_progress() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    db.add_own_items(None, on_review(id), reader_pair())
        .await
        .unwrap();
    for item in ["mine", "other"] {
        db.check(id, 1, item.into(), true).await.unwrap();
    }
    let mut edit = amendment(id);
    let mut stolen = extra("mine");
    stolen.target = json!("unrelated.rs");
    edit.items = Some(vec![stolen]);
    let kept = db.amend("s".into(), None, edit.clone()).await.unwrap();
    assert_eq!(kept.revision.items[0].target, "time.rs");
    edit.items = Some(replacement_items());
    let result = db.amend("s".into(), None, edit).await.unwrap();
    assert_reader_items(&result.revision.items);
    assert_eq!(db.view(id, None).await.unwrap().checks.len(), 2);

    let mut revision = next(id);
    let mut replacement = replacement_items();
    replacement[0].note = "Updated on revision two".into();
    revision.items = Some(replacement);
    let result = db.revise("s".into(), None, revision).await.unwrap();
    assert_eq!(result.revision.items.len(), 2);
    assert_eq!(result.revision.items[0].note, "Updated on revision two");
    assert!(
        result
            .revision
            .items
            .iter()
            .all(|i| matches!(i.added_by, Some(Author::Human { .. })))
    );
    assert_eq!(result.carried, ["mine", "other"]);

    // Even with an explicit empty list the kind maps reader targets. Only
    // a content change resets a surviving check-off.
    let mut revision = next(id);
    revision.items = Some(vec![]);
    revision.payload = json!({"identity":"new","changed":{"other":"moved.rs"}});
    let result = db.revise("s".into(), None, revision).await.unwrap();
    assert_eq!(result.revision.items[1].target, "moved.rs");
    assert_eq!(result.carried, ["mine"]);
}

#[tokio::test]
async fn explicit_repository_list_keeps_reader_targets_and_progress() {
    let db = Clock::default().memory().await;
    let mut list = reading_list();
    list.items[0].target = json!("old.rs");
    db.set_reading_list("s".into(), None, list.clone())
        .await
        .unwrap();
    db.add_own_items(None, repo_target(), reader_pair())
        .await
        .unwrap();
    for item in ["a", "mine", "other"] {
        db.check_list_item("example".into(), item.into(), true)
            .await
            .unwrap();
    }
    list.items = replacement_items();
    let result = db.set_reading_list("s".into(), None, list).await.unwrap();
    assert_reader_items(&result.items);
    let view = db.list_view(repo_target()).await.unwrap();
    assert_eq!(view.checks.keys().collect::<Vec<_>>(), ["mine", "other"]);
}

#[tokio::test]
async fn explicit_revision_remerges_but_repository_replacement_refuses_stale_list() {
    let (db, kind) = list_store().await;
    let id = submit(&db, "a").await;
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        let mut revision = next(id);
        revision.items = Some(vec![]);
        worker.revise("s".into(), None, revision).await
    })
    .await;
    db.add_own_items(None, on_review(id), reader_pair())
        .await
        .unwrap();
    release.send(()).unwrap();
    let revised = task.await.unwrap().unwrap();
    assert_eq!(revised.revision.items.len(), 2);
    assert_eq!(kind.prepares.load(Ordering::SeqCst), 2);

    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        worker
            .set_reading_list("s".into(), None, reading_list())
            .await
    })
    .await;
    db.add_own_items(None, repo_target(), reader_pair())
        .await
        .unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(Error::Conflict(Conflict::StaleList))
    ));
    assert_eq!(
        db.list_view(repo_target()).await.unwrap().list.items.len(),
        3
    );
}

#[tokio::test]
async fn reader_keys_replay_separately_from_agent_sessions() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    let key = Some("key".to_owned());
    for _ in 0..2 {
        let items = db
            .add_own_items(key.clone(), on_review(id), vec![extra("mine")])
            .await
            .unwrap();
        assert_eq!(json!(items[0].added_by), json!({"by":"human"}));
        db.add_items(
            "human".into(),
            key.clone(),
            on_review(id),
            vec![extra("agent")],
        )
        .await
        .unwrap();
    }
    assert!(matches!(
        db.add_own_items(key.clone(), on_review(id), vec![extra("other")])
            .await,
        Err(Error::KeyConflict)
    ));
    assert!(matches!(
        db.add_items(String::new(), key, on_review(id), vec![extra("mine")])
            .await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(
        names(&poll(&db, id, Until::Any).await),
        ["review.submitted", "items.added", "items.added"]
    );
}

#[tokio::test]
async fn amendments_keep_advice_in_receipts_and_preserve_pin_warnings() {
    let file = DbFile::new().unwrap();
    let kind = Arc::new(Sample::default());
    kind.fail_pin.store(true, Ordering::SeqCst);
    let db = Store::open(
        file.path(),
        vec![kind],
        Settings {
            clock: Arc::new(|| 0),
            ..Settings::default()
        },
    )
    .await
    .unwrap();
    let id = submit(&db, "partial").await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    let saved = || {
        sql.query_row(
            "SELECT json_extract(document,'$.warnings') FROM revisions WHERE review=? AND number=1",
            [id],
            |row| row.get::<_, Value>(0),
        )
        .unwrap()
    };
    let mut edit = amendment(id);
    edit.items = Some(vec![]);
    let warned = db
        .amend("s".into(), Some("edit".into()), edit.clone())
        .await
        .unwrap();
    let warnings = warned.revision.warnings;
    assert_eq!(warnings.len(), 2);
    assert_eq!(warnings[0]["code"], "pin_failed");
    assert_eq!(warnings[1]["code"], "unlisted_changes");
    assert_eq!(saved(), json!([warnings[0]]));
    let mut covered = amendment(id);
    covered.items = Some(vec![extra("clock")]);
    let result = db.amend("s".into(), None, covered).await.unwrap();
    assert_eq!(result.revision.warnings, [warnings[0].clone()]);
    assert_eq!(saved(), json!([warnings[0]]));
    let replay = db
        .amend("s".into(), Some("edit".into()), edit)
        .await
        .unwrap();
    assert_eq!(replay.revision.warnings, warnings);
}

#[tokio::test]
async fn owner_normalised_review_matches() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    db.add_own_items(None, on_review(id), reader_pair())
        .await
        .unwrap();
    let mut edit = amendment(id);
    let mut items = replacement_items();
    items[0].target = json!("./time.rs");
    edit.items = Some(items.clone());
    assert_reader_items(
        &db.amend("s".into(), None, edit)
            .await
            .unwrap()
            .revision
            .items,
    );
    let mut rev = next(id);
    rev.items = Some(items);
    assert_reader_items(
        &db.revise("s".into(), None, rev)
            .await
            .unwrap()
            .revision
            .items,
    );
}

#[tokio::test]
async fn owner_normalised_scope_matches() {
    let db = Clock::default().memory().await;
    let mut list = reading_list();
    db.set_reading_list("s".into(), None, list.clone())
        .await
        .unwrap();
    db.add_own_items(None, repo_target(), reader_pair())
        .await
        .unwrap();
    list.items = replacement_items();
    list.items[0].target = json!("./time.rs");
    assert_reader_items(
        &db.set_reading_list("s".into(), None, list)
            .await
            .unwrap()
            .items,
    );
}

#[tokio::test]
async fn owner_first_matching_note_wins() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    db.add_own_items(None, on_review(id), reader_pair())
        .await
        .unwrap();
    let mut edit = amendment(id);
    let mut items = replacement_items();
    items.push(extra("again"));
    edit.items = Some(items);
    assert_reader_items(
        &db.amend("s".into(), None, edit)
            .await
            .unwrap()
            .revision
            .items,
    );
}

#[tokio::test]
async fn owner_id_from_get_review_keeps_mapped_target() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    db.add_own_items(None, on_review(id), reader_pair())
        .await
        .unwrap();
    let mut rev = next(id);
    rev.items = Some(db.get_review(id).await.unwrap().revision.items);
    rev.payload = json!({"identity":"b","changed":{"other":"new.rs"}});
    let result = db.revise("s".into(), None, rev).await.unwrap();
    assert_eq!(result.revision.items[2].target, "new.rs");
}

#[tokio::test]
async fn owner_comment_does_not_invalidate_addition() {
    let (db, kind) = list_store().await;
    let id = submit(&db, "a").await;
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        worker
            .add_own_items(None, on_review(id), reader_pair())
            .await
    })
    .await;
    comment(&db, id).await;
    release.send(()).unwrap();
    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn owner_title_amend_has_no_other_sessions_advice() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "partial").await;
    let mut edit = amendment(id);
    edit.title = Some("updated".into());
    assert!(
        db.amend("other".into(), None, edit)
            .await
            .unwrap()
            .revision
            .warnings
            .is_empty()
    );
}

#[tokio::test]
async fn owner_scope_generated_ids_cannot_race() {
    let (db, kind) = list_store().await;
    let mut list = reading_list();
    list.items[0].id = "it_1".into();
    db.set_reading_list("s".into(), None, list).await.unwrap();
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        worker
            .add_own_items(None, repo_target(), vec![extra("")])
            .await
    })
    .await;
    db.add_own_items(None, repo_target(), vec![extra("")])
        .await
        .unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(Error::Conflict(Conflict::StaleList))
    ));
}

#[tokio::test]
async fn owner_id_checked_after_preparation() {
    let db = Clock::default().memory().await;
    db.set_reading_list(
        "s".into(),
        None,
        ReadingList {
            items: vec![extra("item-time.rs")],
            ..reading_list()
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        db.add_own_items(None, repo_target(), vec![extra("")]).await,
        Err(Error::Invalid(_))
    ));
}

#[tokio::test]
async fn owner_scope_kind_cannot_change() {
    let db = Store::open(
        ":memory:",
        vec![
            Arc::new(Sample::default()),
            Arc::new(Sample {
                alternate: true,
                ..Sample::default()
            }),
        ],
        Settings::default(),
    )
    .await
    .unwrap();
    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
    db.add_own_items(None, repo_target(), reader_pair())
        .await
        .unwrap();
    let mut list = reading_list();
    list.kind = "alternate".into();
    list.id = db.reading_list("example".into()).await.unwrap().id;
    assert!(matches!(
        db.set_reading_list("s".into(), None, list).await,
        Err(Error::Missing(Missing::ReadingList))
    ));
}

#[tokio::test]
async fn owner_removes_review_item_and_check() {
    let db = Clock::default().memory().await;
    let id = submit(&db, "a").await;
    db.add_own_items(None, on_review(id), reader_pair())
        .await
        .unwrap();
    db.check(id, 1, "mine".into(), true).await.unwrap();
    assert!(
        db.remove_own_item(None, on_review(id), "it_1".into())
            .await
            .is_err()
    );
    db.remove_own_item(None, on_review(id), "mine".into())
        .await
        .unwrap();
    let view = db.view(id, None).await.unwrap();
    assert_eq!(view.revision.items.len(), 2);
    assert!(view.checks.is_empty());
    assert_eq!(
        names(&poll(&db, id, Until::Any).await).last(),
        Some(&"item.removed")
    );
}

#[tokio::test]
async fn owner_removes_repository_item_and_check() {
    let db = Clock::default().memory().await;
    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
    db.add_own_items(None, repo_target(), reader_pair())
        .await
        .unwrap();
    db.check_list_item("example".into(), "mine".into(), true)
        .await
        .unwrap();
    db.remove_own_item(None, repo_target(), "mine".into())
        .await
        .unwrap();
    let view = db.list_view(repo_target()).await.unwrap();
    assert_eq!(view.list.items.len(), 2);
    assert!(view.checks.is_empty());
}

#[tokio::test]
async fn owner_vanished_target_stays_unread_with_or_without_replacement() {
    for replacement in [None, Some(vec![])] {
        let db = Clock::default().memory().await;
        let id = submit(&db, "a").await;
        db.add_own_items(None, on_review(id), reader_pair())
            .await
            .unwrap();
        db.check(id, 1, "mine".into(), true).await.unwrap();
        let mut rev = next(id);
        rev.items = replacement;
        rev.payload = json!({"identity":"b","changed":{"mine":null}});
        let result = db.revise("s".into(), None, rev).await.unwrap();
        let mine = result
            .revision
            .items
            .iter()
            .find(|i| i.id == "mine")
            .unwrap();
        assert_eq!(mine.target, "gone:time.rs");
        assert!(result.carried.is_empty());
        assert!(result.revision.changed.contains("mine"));
    }
}

#[tokio::test]
async fn repository_replacement_cannot_resurrect_a_removed_owner_item() {
    let (db, kind) = list_store().await;
    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
    db.add_own_items(None, repo_target(), reader_pair())
        .await
        .unwrap();
    let worker = db.clone();
    let (release, task) = pause_items(&kind, async move {
        worker
            .set_reading_list("s".into(), None, reading_list())
            .await
    })
    .await;
    db.remove_own_item(None, repo_target(), "mine".into())
        .await
        .unwrap();
    release.send(()).unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(Error::Conflict(Conflict::StaleList))
    ));
}

#[tokio::test]
async fn advice_never_enters_shared_revision_storage() {
    let file = DbFile::new().unwrap();
    let db = Store::open(
        file.path(),
        vec![Arc::new(Sample::default())],
        Settings::default(),
    )
    .await
    .unwrap();
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    let check = |receipt: Receipt| {
        assert_eq!(receipt.revision.warnings[0]["code"], "unlisted_changes");
        let warnings: Value = sql.query_row(
            "SELECT json_extract(document,'$.warnings') FROM revisions WHERE review=? AND number=?",
            (receipt.review, receipt.revision.number), |row| row.get(0)).unwrap();
        assert_eq!(warnings, json!([]));
    };
    let mut request = input("partial");
    request.items.clear();
    let submitted = db.submit("s".into(), None, request).await.unwrap();
    let id = submitted.review;
    check(submitted);
    let mut edit = amendment(id);
    edit.items = Some(input("partial").items);
    check(db.amend("s".into(), None, edit).await.unwrap());
    let mut revision = next(id);
    revision.payload = json!("partial");
    revision.items = Some(vec![]);
    check(db.revise("s".into(), None, revision).await.unwrap());
}

#[tokio::test]
async fn permanent_pin_failure_is_reported_once_and_replayed_without_retry() {
    let file = DbFile::new().unwrap();
    let kind = Arc::new(Sample::default());
    for _ in 0..2 {
        let db = Store::open(file.path(), vec![kind.clone()], Settings::default())
            .await
            .unwrap();
        let result = db
            .submit("s".into(), Some("key".into()), input("permanent"))
            .await
            .unwrap();
        let warning = json!({"code":"pin_abandoned","message":"commit unavailable"});
        assert_eq!(result.revision.warnings, std::slice::from_ref(&warning));
        db.wait_effects_idle().await.unwrap();
        let saved = db.get_review(result.review).await.unwrap();
        assert!(!saved.pin_pending);
        assert_eq!(saved.revision.warnings, [warning]);
        assert_eq!(kind.pin_calls.load(Ordering::SeqCst), 1);
        db.shutdown().await;
    }
}

#[tokio::test]
async fn answered_review_points_to_submit_revision() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "answered").await;
    approve(&db, id, 1).await;
    clock.advance(15_000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
    let error = db.amend("s".into(), None, amendment(id)).await.unwrap_err();
    assert!(error.to_string().contains("submit_revision"), "{error}");
}

#[tokio::test]
async fn older_choices_keep_their_meaning_and_retry_keys_after_restart() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let mut request = input("first");
    request.options = Some(Options::Inline(vec![
        Choice {
            id: "a".into(),
            label: "Use A".into(),
            detail: Some("Send a revision.".into()),
        }
        .into(),
    ]));
    let key = |k: &str| Some(k.to_owned());
    let a = db
        .submit_with_mode("s".into(), key("a"), request.clone(), true)
        .await
        .unwrap()
        .review;
    let b = db
        .submit("s".into(), key("b"), request.clone())
        .await
        .unwrap()
        .review;
    db.respond(a, 1, "a".into(), Some("First.".into()), Value::Null)
        .await
        .unwrap();
    clock.advance(15000);
    let before = poll(&db, a, Until::Response).await;
    let mut update = next(a);
    update.options = request.options.clone();
    db.revise("s".into(), key("next"), update.clone())
        .await
        .unwrap();
    db.respond(b, 1, "a".into(), Some("Second.".into()), Value::Null)
        .await
        .unwrap();
    db.shutdown().await;

    // Both shapes of saved submission, a revision, a held response and an
    // already delivered event, as written by the older build.
    {
        let sql = rusqlite::Connection::open(file.path()).unwrap();
        sql.execute_batch(
            r#"
            UPDATE calls SET input=json_set(input,
                CASE json_type(input) WHEN 'array' THEN '$[0].options[0].go_ahead'
                    ELSE '$.options[0].go_ahead' END,json('false')),
                result=json_set(result,'$.options[0].go_ahead',json('false'));
            UPDATE revisions SET document=json_set(document,
                '$.options[0].go_ahead',json('false'),
                '$.rules.differences."options.sets.plan".value.options[0]',
                 json('{"id":"a","label":"Use A","go_ahead":true}'));
            UPDATE responses SET answer=json_set(answer,'$.option.go_ahead',json('true'));
            UPDATE events SET data=json_set(data,'$.option.go_ahead',json('true'))
                WHERE name='response.set';
        "#,
        )
        .unwrap();
    }
    let db = clock.open(file.path()).await;
    let replay = db
        .submit_with_mode("s".into(), key("a"), request.clone(), true)
        .await
        .unwrap();
    assert_eq!(replay.review, a);
    assert_eq!(
        replay.revision.options[0].detail.as_deref(),
        Some("Send a revision.")
    );
    assert_eq!(
        db.submit("s".into(), key("b"), request.clone())
            .await
            .unwrap()
            .review,
        b
    );
    assert_eq!(
        db.revise("s".into(), key("next"), update)
            .await
            .unwrap()
            .revision
            .number,
        2
    );
    let after = poll(&db, a, Until::Response).await;
    assert_eq!(after.cursor, before.cursor);
    assert_eq!(json!(after.events), json!(before.events));
    let view = db.view(b, None).await.unwrap();
    assert_eq!(
        view.revision.rules["differences"]["options.sets.plan"]["value"]["options"][0],
        json!({"id":"a","label":"Use A"})
    );
    assert_eq!(
        view.entry.held.unwrap().response.note.as_deref(),
        Some("Second.")
    );
    clock.advance(15000);
    let event = poll(&db, b, Until::Response).await.events.remove(0);
    assert_eq!(event.data["option"], json!(replay.revision.options[0]));
    assert!(matches_answer(&db, "first", b, 1, "a").await);
    if let Some(Options::Inline(options)) = &mut request.options {
        options[0].choice.detail = Some("Publish.".into());
    }
    assert!(matches!(
        db.submit("s".into(), key("b"), request).await,
        Err(Error::KeyConflict)
    ));
}

#[tokio::test]
async fn empty_list_replays_a_legacy_submission_without_a_saved_default_mode() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let mut empty = input("first");
    empty.items.clear();
    let key = || Some("empty".to_owned());
    let db = clock.open(file.path()).await;
    let original = db.submit("s".into(), key(), empty.clone()).await.unwrap();
    // A current submission with explicit choices is still a different call.
    assert!(matches!(
        db.submit_with_mode("s".into(), key(), empty.clone(), true)
            .await,
        Err(Error::KeyConflict)
    ));
    db.shutdown().await;
    // Before configurable modes the CLI stored an empty list whether the
    // caller supplied [] or omitted items. There is no item label to migrate.
    rusqlite::Connection::open(file.path())
        .unwrap()
        .execute(
            "UPDATE calls SET result=json_set(result,'$.rules',null) WHERE tool='submit_review'",
            [],
        )
        .unwrap();
    let db = clock.open(file.path()).await;
    let replay = db
        .submit_with_mode("s".into(), key(), empty.clone(), true)
        .await
        .unwrap();
    assert_eq!(replay.review, original.review);
    assert!(replay.revision.items.is_empty());
    empty.title.push('!');
    assert!(matches!(
        db.submit_with_mode("s".into(), key(), empty, true).await,
        Err(Error::KeyConflict)
    ));
}

#[tokio::test]
async fn legacy_sections_in_documents_and_every_keyed_list_call_survive_restart() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let key = || Some("same".to_owned());
    let mut list = reading_list();
    list.items[0].section = Some("low".into());
    let mut addition = extra("mine");
    addition.section = Some("medium".into());
    let mut edit = amendment(1);
    edit.items = Some(list.items.clone());
    let mut revision = next(1);
    revision.items = Some(input("first").items);
    for pass in 0..2 {
        let db = clock.open(file.path()).await;
        let first = db
            .submit_with_mode("s".into(), key(), input("first"), true)
            .await
            .unwrap();
        assert_eq!(first.review, 1);
        assert_eq!(first.revision.items[0].section.as_deref(), Some("high"));
        if pass == 1 {
            let old = db
                .submit_with_mode("s".into(), Some("old".into()), input("first"), true)
                .await
                .unwrap();
            assert_eq!(old.review, first.review);
            assert!(old.revision.rules.is_null());
        }
        let receipt = db.amend("s".into(), key(), edit.clone()).await.unwrap();
        assert_eq!(receipt.revision.items[0].section.as_deref(), Some("low"));
        let receipt = db
            .revise("s".into(), key(), revision.clone())
            .await
            .unwrap();
        assert_eq!(receipt.revision.items[0].section.as_deref(), Some("high"));
        db.set_reading_list("s".into(), key(), list.clone())
            .await
            .unwrap();
        let added = db
            .add_own_items(key(), repo_target(), vec![addition.clone()])
            .await
            .unwrap();
        assert_eq!(added[0].section.as_deref(), Some("medium"));
        if pass == 0 {
            db.check_list_item("example".into(), "mine".into(), true)
                .await
                .unwrap();
            db.shutdown().await;
            let sql = rusqlite::Connection::open(file.path()).unwrap();
            sql.execute_batch(
                r#"
                UPDATE revisions SET document=replace(document,'"section":','"priority":');
                UPDATE reading_lists SET document=replace(document,'"section":','"priority":');
                UPDATE calls SET input=replace(input,'"section":','"priority":'),
                    result=replace(result,'"section":','"priority":');
                INSERT INTO calls SELECT session,tool,'old',review,json_extract(input,'$[0]'),
                    json_set(result,'$.rules',null) FROM calls WHERE tool='submit_review';
            "#,
            )
            .unwrap();
        } else {
            let view = db.list_view(repo_target()).await.unwrap();
            assert_eq!(view.list.items.len(), 2);
            assert_eq!(view.list.items[1], added[0]);
            assert!(view.checks.contains_key("mine"));
            assert_eq!(
                db.view(1, Some(1)).await.unwrap().revision.items[0]
                    .section
                    .as_deref(),
                Some("low")
            );
            let mut different = input("first");
            different.items[0].section = Some("Elsewhere".into());
            assert!(matches!(
                db.submit_with_mode("s".into(), key(), different, true)
                    .await,
                Err(Error::KeyConflict)
            ));
        }
    }
}

#[tokio::test]
async fn reviews_from_before_reasons_open_as_they_were() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "before").await;
    let key = || Some("fix".to_owned());
    db.revise("s".into(), key(), next(id)).await.unwrap();
    let retitle = || Amendment {
        revision: 2,
        title: Some("Order".into()),
        ..amendment(id)
    };
    db.amend("s".into(), key(), retitle()).await.unwrap();
    let before = db.view(id, None).await.unwrap();
    db.shutdown().await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    let changed = sql
        .execute(
            "UPDATE revisions SET document=json_remove(document,'$.why','$.notes_why')",
            [],
        )
        .unwrap();
    assert_eq!(changed, 2);
    sql.execute(
        "UPDATE calls SET input=json_remove(input,'$.why','$.notes_why'),
         result=json_remove(result,'$.revision.why','$.revision.notes_why',
             '$.why','$.notes_why')",
        [],
    )
    .unwrap();
    drop(sql);

    let db = clock.open(file.path()).await;
    let after = db.view(id, None).await.unwrap();
    assert_eq!(json!(after.revision), json!(before.revision));
    // A call made before the upgrade is still recognized.
    db.revise("s".into(), key(), next(id)).await.unwrap();
    db.amend("s".into(), key(), retitle()).await.unwrap();
    assert_eq!(submit(&db, "before").await, id);
    let edit = Amendment {
        revision: 2,
        why: Some("Lost".into()),
        ..amendment(id)
    };
    let amended = db.amend("s".into(), None, edit).await.unwrap().revision;
    assert_eq!([amended.why, amended.summary], ["Lost", "Expiry"]);
}

#[tokio::test]
async fn version_seven_upgrade_keeps_the_list_of_each_repository() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    clock.advance(5);
    let elsewhere = || ReadingList {
        scope: "elsewhere".into(),
        ..reading_list()
    };
    let key = || Some("set".into());
    db.set_reading_list("gone".into(), None, elsewhere())
        .await
        .unwrap();
    let id = db.reading_list("elsewhere".into()).await.unwrap().id;
    let target = Target::List {
        scope: "elsewhere".into(),
        list: id,
    };
    db.remove_own_reading_list(None, target).await.unwrap();
    // The person began the one that is there now.
    db.add_exploration_items(
        None,
        Target::Scope {
            scope: "elsewhere".into(),
            kind: "sample".into(),
        },
        vec![extra("own")],
        rvw_core::Revision::default(),
    )
    .await
    .unwrap();
    let list = db.set_reading_list("s".into(), key(), reading_list()).await;
    let list = list.unwrap();
    clock.advance(5);
    let mine = Item {
        target: json!("mine.rs"),
        ..extra("mine")
    };
    db.add_own_items(None, repo_target(), vec![mine])
        .await
        .unwrap();
    db.check_list_item("example".into(), "mine".into(), true)
        .await
        .unwrap();
    let before = db.list_view(repo_target()).await.unwrap();
    db.shutdown().await;
    // Version 7 had one list for a repository, under its path.
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        "CREATE TABLE old(scope TEXT PRIMARY KEY, document TEXT NOT NULL,
           checks TEXT NOT NULL DEFAULT '{}', partial TEXT NOT NULL DEFAULT '{}');
         INSERT INTO old SELECT scope,json_remove(document,'$.id'),checks,partial FROM reading_lists
           WHERE removed IS NULL;
         DROP TABLE reading_lists;
         ALTER TABLE old RENAME TO reading_lists;
         UPDATE events SET data=json_remove(data,'$.list');
         UPDATE calls SET result=json_remove(result,'$.id') WHERE tool='set_reading_list';
         PRAGMA user_version=7;",
    )
    .unwrap();
    drop(sql);

    let db = clock.open(file.path()).await;
    let after = db.list_view(repo_target()).await.unwrap();
    assert_eq!(json!(after.checks), json!(before.checks));
    assert_eq!(json!(after.list.items), json!(before.list.items));
    let lists = db.reading_lists(None).await.unwrap();
    let mut all: Vec<_> = lists
        .iter()
        .map(|l| {
            (
                l.scope.as_str(),
                l.session.as_deref(),
                l.at,
                l.read,
                l.total,
            )
        })
        .collect();
    all.sort_unstable();
    assert_eq!(
        all,
        [
            ("elsewhere", None, 5, 0, 1),
            ("example", Some("s"), 10, 1, 2)
        ]
    );
    // A call from before the update is still answered, and its session goes on.
    let again = db.set_reading_list("s".into(), key(), reading_list()).await;
    assert_eq!(json!(again.unwrap().items), json!(list.items));
    let id = after.list.id;
    let again = db.set_reading_list("s".into(), None, reading_list()).await;
    let again = again.unwrap();
    assert_eq!((again.id, again.items.len()), (id, 2));
    assert_eq!(db.reading_lists(None).await.unwrap().len(), 2);
}

#[tokio::test]
async fn version_three_upgrade_recovers_only_the_current_agent_and_keeps_old_reply_keys() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "before").await;
    let first = comment(&db, id).await;
    let second = comment(&db, id).await;
    let decline = |thread| Reply {
        thread,
        state: Some(State::Declined),
        ..Default::default()
    };
    db.reply("old".into(), None, decline(first)).await.unwrap();
    db.resolve(first, false).await.unwrap();
    db.reply("author".into(), Some("answer".into()), decline(first))
        .await
        .unwrap();
    db.reply("old".into(), None, decline(second)).await.unwrap();
    db.resolve(second, true).await.unwrap();
    let before = poll(&db, id, Until::Any).await;
    db.shutdown().await;
    // Version 3 stored neither the release flag nor the current state's session.
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        "ALTER TABLE reading_lists DROP COLUMN partial;
        ALTER TABLE comments DROP COLUMN push;
        ALTER TABLE threads DROP COLUMN state_session;
         UPDATE calls SET input=json_remove(input,'$.release'), result=json_remove(result,'$.state_session')
         WHERE tool='reply_to_thread';
         PRAGMA user_version=3;"
    ).unwrap();
    drop(sql);

    let db = clock.open(file.path()).await;
    let threads = db.threads(id).await.unwrap();
    assert!(!threads[0].comments[0].push);
    assert!(poll(&db, id, Until::Push).await.timed_out);
    assert_eq!(threads[0].state_session.as_deref(), Some("author"));
    assert_eq!(threads[1].state_session, None);
    let replay = db
        .reply("author".into(), Some("answer".into()), decline(first))
        .await
        .unwrap();
    assert_eq!(replay.state, State::Declined);
    assert!(replay.state_session.is_none());
    assert_eq!(json!(poll(&db, id, Until::Any).await), json!(before));
}

#[tokio::test]
async fn plain_comments_upgrade_keeps_threads_claims_mappings_and_saved_replies() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "old").await;
    db.check(id, 1, "it_1".into(), true).await.unwrap();
    db.set_reading_list("s".into(), None, reading_list())
        .await
        .unwrap();
    db.check_list_item("example".into(), "a".into(), true)
        .await
        .unwrap();
    let list = db.list_view(repo_target()).await.unwrap();
    let thread = comment(&db, id).await;
    let reply = Reply {
        thread,
        claim: true,
        body: Some("Looking".into()),
        ..Default::default()
    };
    db.reply("s".into(), Some("take".into()), reply.clone())
        .await
        .unwrap();
    db.revise("s".into(), None, next(id)).await.unwrap();
    let before = db.view(id, None).await.unwrap();
    let cursor = poll(&db, id, Until::Any).await.cursor;
    db.shutdown().await;
    let sql = rusqlite::Connection::open(file.path()).unwrap();
    sql.execute_batch(
        r#"
        DROP TABLE partial_checks;
        ALTER TABLE reading_lists DROP COLUMN partial;
        ALTER TABLE comments DROP COLUMN push;
        ALTER TABLE threads DROP COLUMN state_session;
        ALTER TABLE threads DROP COLUMN legacy_intent;
        ALTER TABLE threads ADD COLUMN intent TEXT NOT NULL DEFAULT '"question"';
        UPDATE calls SET result=json_set(result,'$.intent','question') WHERE tool='reply_to_thread';
        PRAGMA user_version=2;
    "#,
    )
    .unwrap();
    drop(sql);

    let db = clock.open(file.path()).await;
    let view = db.view(id, None).await.unwrap();
    assert_eq!(json!(view.checks), json!(before.checks));
    assert_eq!(view.checks.len(), 1);
    assert_eq!(
        json!(db.list_view(repo_target()).await.unwrap()),
        json!(list)
    );
    let mut expected = json!(before.threads[0]);
    expected["intent"] = json!("question");
    assert_eq!(json!(view.threads[0]), expected);
    let saved = db
        .reply("s".into(), Some("take".into()), reply)
        .await
        .unwrap();
    assert_eq!(saved.legacy_intent.as_deref(), Some("question"));
    assert_eq!(saved.comments.len(), 2);
    let fresh = comment(&db, id).await;
    db.resolve(thread, true).await.unwrap();
    let page = db
        .wait(
            "s".into(),
            Watch::Reviews(vec![id]),
            cursor,
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.created", "thread.state_changed"]);
    assert_eq!(
        page.events[0].data["thread"]["id"],
        thread_id::format(fresh)
    );
    assert!(page.events[0].data["thread"].get("intent").is_none());
    assert_eq!(page.reviews[&id].open_threads, 1);
}

/// A database path in its own directory, so SQLite's `-wal` and `-shm`
/// companions are removed with it even if the store's worker closes later.
struct DbFile(tempfile::TempDir);

impl DbFile {
    fn new() -> std::io::Result<Self> {
        tempfile::tempdir().map(Self)
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.path().join("reviews.sqlite")
    }
}

async fn listening_store() -> Store {
    Store::open(
        ":memory:",
        vec![Arc::new(Sample::default())],
        Settings::default(),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn only_waits_that_would_return_a_push_are_listening() {
    let db = listening_store().await;
    let id = submit(&db, "first").await;
    let answer = poll(&db, id, Until::Response).await;
    assert!(answer.timed_out);
    assert_eq!(db.listening(), Listening::new());
    // Read past the opening event so each wait below is held.
    let cursor = poll(&db, id, Until::Any).await.cursor;
    // Nobody knows whether an agent waits again.
    assert_eq!(db.listening(), Listening::new());
    let one = |watch, name: String| Listening::from([(watch, name)]);
    let here = one("review", review_id::format(id));
    for (watch, until, expected) in [
        (Watch::Reviews(vec![id]), Until::Push, here.clone()),
        (Watch::Reviews(vec![id]), Until::Actionable, here.clone()),
        (Watch::Reviews(vec![id]), Until::Any, here),
        (
            Watch::Session("s".into()),
            Until::Push,
            one("session", "s".into()),
        ),
        (
            Watch::Scope("example".into()),
            Until::Push,
            one("repo", "example".into()),
        ),
    ] {
        assert_eq!(db.listening(), Listening::new());
        let mut changes = db.listening_changes();
        let wait = tokio::spawn({
            let (db, cursor) = (db.clone(), cursor.clone());
            async move {
                db.wait("s".into(), watch, cursor, until, Duration::from_secs(600))
                    .await
            }
        });
        // Only guards against a hang.
        tokio::time::timeout(Duration::from_secs(30), changes.changed())
            .await
            .expect("a wait that starts wakes windows")
            .unwrap();
        assert_eq!(db.listening(), expected);
        wait.abort();
        assert!(wait.await.is_err());
        assert!(
            changes.has_changed().unwrap(),
            "a stopped wait wakes windows"
        );
        assert_eq!(db.listening(), Listening::new());
    }
}

#[tokio::test]
async fn a_push_says_which_agent_received_it() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let id = submit(&db, "first").await;
    let thread = db
        .comment(on_review(id), json!("line"), "Why?".into(), false, true)
        .await
        .unwrap();
    let seen = async |db: &Store| {
        let t = db.view(id, None).await.unwrap().threads.remove(0);
        (t.received_by, t.claimed_by)
    };
    let who = |name: &str| Some(name.to_owned());
    let wait = async |db: &Store, session: &str, cursor, until| {
        let watch = Watch::Reviews(vec![id]);
        db.wait(session.into(), watch, cursor, until, Duration::ZERO)
            .await
            .unwrap()
    };
    let claim = |claim| Reply {
        thread,
        claim,
        release: !claim,
        body: None,
        state: None,
    };
    // One that waits for the answer only does not get it.
    wait(&db, "deaf", None, Until::Response).await;
    assert_eq!(seen(&db).await, (None, None));
    let version = async |db: &Store| {
        db.owner_events(None, None, Duration::ZERO).await.unwrap()["version"].clone()
    };
    let before = version(&db).await;
    let cursor = wait(&db, "first", None, Until::Push).await.cursor;
    assert_eq!(seen(&db).await, (who("first"), None));
    // Windows hear of it, and agents are not told.
    assert_ne!(version(&db).await, before);
    assert_eq!(db.threads(id).await.unwrap()[0].received_by, None);
    // It has the push while it waits for more, however long it thinks.
    assert!(wait(&db, "first", cursor, Until::Push).await.timed_out);
    clock.advance(3_600_000);
    assert_eq!(seen(&db).await, (who("first"), None));
    drop(db);
    let db = clock.open(file.path()).await;
    assert_eq!(seen(&db).await, (who("first"), None));
    // The last one counts, whichever way it waits.
    wait(&db, "second", None, Until::Actionable).await;
    assert_eq!(seen(&db).await, (who("second"), None));
    // An agent that gives its claim back, or lets it run out, does not have it.
    db.reply("second".into(), None, claim(true)).await.unwrap();
    wait(&db, "second", None, Until::Any).await;
    assert_eq!(seen(&db).await, (who("first"), who("second")));
    db.reply("second".into(), None, claim(false)).await.unwrap();
    assert_eq!(seen(&db).await, (who("first"), None));
    db.reply("first".into(), None, claim(true)).await.unwrap();
    clock.advance(i64::from(Settings::default().claim_ms));
    assert_eq!(seen(&db).await, (None, None));
    // One that got it while another had claimed it still has it afterwards.
    db.reply("first".into(), None, claim(true)).await.unwrap();
    wait(&db, "third", None, Until::Any).await;
    db.reply("first".into(), None, claim(false)).await.unwrap();
    assert_eq!(seen(&db).await, (who("third"), None));
}

#[tokio::test]
async fn a_push_reaches_its_agent_when_the_note_of_that_fails() {
    let file = DbFile::new().unwrap();
    let db = Clock::default().open(file.path()).await;
    let id = submit(&db, "first").await;
    db.comment(on_review(id), json!("line"), "Why?".into(), false, true)
        .await
        .unwrap();
    rusqlite::Connection::open(file.path())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER fail_note BEFORE INSERT ON receivers
             BEGIN SELECT RAISE(ABORT,'injected fault'); END;",
        )
        .unwrap();
    let result = poll(&db, id, Until::Push).await;
    assert_eq!(names(&result), ["thread.created"]);
    assert_eq!(
        db.view(id, None).await.unwrap().threads[0].received_by,
        None
    );
}

#[tokio::test]
async fn marks_on_changes_last_a_year_and_wake_no_window() {
    let file = DbFile::new().unwrap();
    let clock = Clock::default();
    let db = clock.open(file.path()).await;
    let changes = [1, 2, 3].map(|n| [n; 32]);
    let marked = async |db: &Store| db.read_changes(changes.map(Some).into()).await.unwrap();
    let events = async |db: &Store| db.owner_events(None, None, Duration::ZERO).await.unwrap();
    let before = events(&db).await["version"].clone();
    db.mark_change(changes[0], true).await.unwrap();
    db.mark_change(changes[1], true).await.unwrap();
    db.mark_change(changes[1], false).await.unwrap();
    assert_eq!(events(&db).await["version"], before);
    assert_eq!(db.read_changes(vec![None]).await.unwrap(), [false]);
    db.shutdown().await;
    let db = clock.open(file.path()).await;
    assert_eq!(marked(&db).await, [true, false, false]);
    let day = 86_400_000;
    clock.advance(364 * day);
    db.mark_change(changes[2], true).await.unwrap();
    assert_eq!(marked(&db).await, [true, false, true]);
    clock.advance(2 * day);
    db.mark_change(changes[1], true).await.unwrap();
    assert_eq!(marked(&db).await, [false, true, true]);
}
