use rvw_core::*;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

struct Sample;
impl Kind for Sample {
    fn name(&self) -> &str {
        "sample"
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
        let payload = request
            .payload
            .or_else(|| request.previous.map(|r| r.payload.clone()))
            .unwrap();
        let identity = payload
            .as_str()
            .ok_or(Error::Invalid("Expected a name".into()))?
            .to_owned();
        let mut items = request
            .items
            .unwrap_or_else(|| request.previous.unwrap().items.clone());
        if items.iter().any(|i| !i.target.is_string()) {
            return Err(Error::Invalid("Invalid target".into()));
        }
        if !items.iter().any(|i| i.id == "it_2") {
            items.push(Item {
                id: "it_2".into(),
                priority: Priority::Unlisted,
                note: String::new(),
                target: json!("time.rs"),
            });
        }
        let mut prepared = Prepared {
            payload,
            rules: json!({"edition":request.number}),
            items,
            require_blocking: identity == "strict",
            require_read: identity == "strict",
            identity: Some(identity),
            ..Prepared::default()
        };
        if request.number == 2 {
            prepared.changed.insert("it_1".into());
            prepared.items[0].target = json!("session.rs 41-110");
        }
        Ok(prepared)
    }

    fn anchor(&self, _: &str, _: Option<&Revision>, data: Value) -> Result<Anchor> {
        let summary = data
            .as_str()
            .ok_or(Error::Invalid("Expected a position".into()))?
            .to_owned();
        Ok(Anchor {
            summary,
            quote: Some("expired".into()),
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
            vec![Arc::new(Sample)],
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
        summary: "Expiry".into(),
        payload: json!(name),
        items: vec![Item {
            id: "it_1".into(),
            priority: Priority::High,
            note: "check".into(),
            target: json!("session.rs 41-97"),
        }],
        options: None,
    }
}

async fn submit(db: &Store, name: &str) -> Id {
    db.submit("s".into(), name.into(), input(name))
        .await
        .unwrap()
        .review
}
fn next(id: Id) -> RevisionInput {
    RevisionInput {
        review: id,
        payload: json!("second"),
        notes: "fix".into(),
        items: None,
        options: None,
        addresses: vec![],
    }
}
async fn comment(db: &Store, id: Id) -> Id {
    db.comment(
        Target::Review(id, 1),
        json!("session.rs 61-64"),
        Intent::MustFix,
        "Delete it".into(),
        true,
    )
    .await
    .unwrap()
}
async fn approve(db: &Store, id: Id, n: u32) {
    db.respond(id, n, "approve".into(), None, Value::Null)
        .await
        .unwrap();
}
async fn poll(db: &Store, id: Id, until: Until) -> Feedback {
    db.wait(Watch::Reviews(vec![id]), None, until, Duration::ZERO)
        .await
        .unwrap()
}
fn names(page: &Feedback) -> Vec<&str> {
    page.events.iter().map(|e| e.name.as_str()).collect()
}

#[tokio::test]
async fn two_revisions_step_by_step() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "first").await;
    let first = db.view(id, None).await.unwrap();
    assert_eq!(first.entry.review.status, Status::Pending);
    assert_eq!(first.entry.review.mode, Mode::Blocking);
    assert_eq!(first.entry.review.unread_unlisted, 1);
    assert_eq!(first.revision.items.len(), 2);
    assert_eq!(first.revision.items[0].priority, Priority::High);
    assert_eq!(first.revision.items[1].priority, Priority::Unlisted);
    assert_eq!(first.revision.options[0].label, "Approve");
    assert_eq!(first.revision.options[1].label, "Request changes");
    assert_eq!(first.revision.rules, json!({"edition":1}));
    assert_eq!(db.inbox().await.unwrap().0.len(), 1);

    db.check(id, 1, "it_2".into(), true).await.unwrap();
    let thread = comment(&db, id).await;
    let page = poll(&db, id, Until::Actionable).await;
    assert_eq!(names(&page), ["thread.created"]);
    assert_eq!(page.events[0].data["thread"]["anchor"]["quote"], "expired");
    assert_eq!(page.reviews[&id].open_must_fix, 1);
    assert_eq!(page.reviews[&id].read, 1);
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
    assert!(!db.gate("first".into()).await.unwrap());

    clock.advance(5000);
    let mut revision = next(id);
    revision.addresses.push(thread);
    db.revise("s".into(), "2".into(), revision).await.unwrap();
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

    clock.advance(10000);
    let page = db
        .wait(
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
    for name in ["first", "second"] {
        assert!(!db.gate(name.into()).await.unwrap());
    }

    db.check(id, 2, "it_1".into(), true).await.unwrap();
    approve(&db, id, 2).await;
    assert_eq!(db.get(id).await.unwrap().status, Status::Pending);
    clock.advance(15000);
    assert_eq!(db.get(id).await.unwrap().status, Status::Responded);
    assert!(db.inbox().await.unwrap().0.is_empty());
    assert!(db.gate("second".into()).await.unwrap());

    clock.advance(604800000);
    let old = db.view(id, Some(1)).await.unwrap();
    assert_eq!(old.revision.items, first.revision.items);
    assert_eq!(old.revision.rules, first.revision.rules);
    assert_eq!(old.checks.len(), 1);
    assert!(!old.checks["it_2"].carried);
    assert_eq!(old.threads[0].anchor.summary, "session.rs 61-64");
    assert!(!old.threads[0].outdated);
    assert_eq!(old.response.unwrap().option.id, "approve");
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
            "guess".into(),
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
        page.reviews[&id].response.as_ref().unwrap().option.id,
        "reject"
    );
    assert!(matches!(
        db.threads(id).await.unwrap()[0].comments[0].by,
        Author::Human {
            assistant_drafted: true
        }
    ));
    assert!(!db.gate("a".into()).await.unwrap());
    assert!(
        db.respond(id, 1, "approve".into(), None, Value::Null)
            .await
            .is_err()
    );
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
    db.withdraw("s".into(), "withdraw".into(), b).await.unwrap();
    clock.advance(30000);
    assert_eq!(
        names(&poll(&db, a, Until::Actionable).await),
        ["thread.created", "response.set", "review.closed"]
    );
    assert_eq!(
        names(&poll(&db, b, Until::Response).await),
        ["review.withdrawn"]
    );
    assert!(db.gate("a".into()).await.unwrap());
    assert!(!db.gate("b".into()).await.unwrap());
    let history = db.view(b, None).await.unwrap();
    assert_eq!(history.entry.held.unwrap().due, None);
    assert!(history.threads[0].comments[0].draft);
    assert!(db.publish(b).await.is_err());
    assert!(db.threads(b).await.unwrap().is_empty());
    for id in [a, b] {
        assert!(matches!(
            db.revise("s".into(), format!("rev{id}"), next(id)).await,
            Err(Error::Ended)
        ));
        assert!(db.mode(id, Mode::NonBlocking).await.is_err());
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
    drop(db);
    clock.advance(8000);
    let db = clock.open(&path).await;
    assert_eq!(submit(&db, "a").await, a);
    let page = db
        .wait(Watch::Reviews(vec![a]), cursor, Until::Any, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.created", "response.set"]);
    assert_eq!(db.get(b).await.unwrap().status, Status::Pending);
    assert_eq!(
        db.view(b, None).await.unwrap().entry.held.unwrap().due,
        Some(23000)
    );
    clock.advance(7000);
    assert!(db.gate("b".into()).await.unwrap());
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
            both.clone(),
            page.cursor.clone(),
            Until::Any,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert!(empty.timed_out);
    assert_eq!(empty.cursor, page.cursor);
    db.opened(a).await.unwrap();
    db.opened(a).await.unwrap();
    db.mode(b, Mode::NonBlocking).await.unwrap();
    let page = db
        .wait(both.clone(), page.cursor, Until::Actionable, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(names(&page), ["review.mode_changed"]);
    db.close(a).await.unwrap();
    let end = db
        .wait(both.clone(), page.cursor, Until::Response, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(names(&end), ["review.closed"]);
    db.remove(a).await.unwrap();
    let removed = db
        .wait(both, end.cursor, Until::Any, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(removed.removed, [a]);
    assert!(matches!(
        db.submit("s".into(), "a".into(), input("a")).await,
        Err(Error::Removed)
    ));
    assert!(!removed.timed_out);
    assert!(
        db.wait(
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
        .wait(watch.clone(), None, Until::Actionable, Duration::ZERO)
        .await
        .unwrap();
    assert!(first.more);
    assert_eq!(first.events.len(), 100);
    let last = db
        .wait(watch, first.cursor, Until::Actionable, Duration::ZERO)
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
        vec![Arc::new(Sample)],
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
        .submit("other".into(), "a".into(), input("a"))
        .await
        .unwrap()
        .review;
    assert_ne!(a, b);
    let rev = db.revise("s".into(), "a".into(), next(a)).await.unwrap();
    assert_eq!(rev.revision.number, 2);
    assert_eq!(
        db.submit("s".into(), "a".into(), input("a"))
            .await
            .unwrap()
            .revision
            .number,
        1
    );
    assert!(matches!(
        db.submit("s".into(), "a".into(), input("b")).await,
        Err(Error::KeyConflict)
    ));
    assert_eq!(
        names(&poll(&db, a, Until::Any).await),
        ["review.submitted", "revision.added"]
    );
    let mut bad = next(a);
    bad.addresses.push(9999);
    assert!(db.revise("s".into(), "bad".into(), bad).await.is_err());
    assert_eq!(db.get(a).await.unwrap().latest_revision, 2);
    assert_eq!(poll(&db, a, Until::Any).await.events.len(), 2);
    assert_eq!(
        db.revise("s".into(), "bad".into(), next(a))
            .await
            .unwrap()
            .revision
            .number,
        3
    );
}

#[tokio::test]
async fn gate_requires_one_latest_go_ahead_and_no_pending_blocker() {
    let clock = Clock::default();
    let db = clock.memory().await;
    assert!(!db.gate("tree".into()).await.unwrap());
    let a = submit(&db, "tree").await;
    approve(&db, a, 1).await;
    clock.advance(15000);
    assert!(db.gate("tree".into()).await.unwrap());
    let mut request = input("tree");
    request.options = Some(Options::Named("seen".into()));
    let b = db
        .submit("s".into(), "b".into(), request)
        .await
        .unwrap()
        .review;
    assert!(!db.gate("tree".into()).await.unwrap());
    db.respond(b, 1, "seen".into(), None, Value::Null)
        .await
        .unwrap();
    assert!(!db.gate("tree".into()).await.unwrap());
    clock.advance(15000);
    assert!(db.gate("tree".into()).await.unwrap());
    db.withdraw("s".into(), "end".into(), a).await.unwrap();
    assert!(!db.gate("tree".into()).await.unwrap());
    let mut request = input("tree");
    request.options = Some(Options::Inline(vec![Choice {
        id: "ship".into(),
        label: "Ship".into(),
        detail: None,
        go_ahead: true,
    }]));
    let c = db
        .submit("s".into(), "c".into(), request)
        .await
        .unwrap()
        .review;
    db.respond(c, 1, "ship".into(), None, Value::Null)
        .await
        .unwrap();
    db.close(c).await.unwrap();
    assert!(db.gate("tree".into()).await.unwrap());
    let d = db
        .submit("s".into(), "d".into(), input("tree"))
        .await
        .unwrap()
        .review;
    db.mode(d, Mode::NonBlocking).await.unwrap();
    assert!(db.gate("tree".into()).await.unwrap());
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
            Intent::Question,
            "Why?".into(),
            false,
        )
        .await
        .unwrap();
    let watch = Watch::Scope("example".into());
    let page = db
        .wait(watch.clone(), None, Until::Actionable, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(names(&page), ["thread.created"]);
    assert!(page.events[0].review.is_none());
    let claim = Reply {
        thread,
        claim: true,
        ..Reply::default()
    };
    db.reply("one".into(), "take".into(), claim.clone())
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
        matches!(db.reply("two".into(),"take".into(),claim.clone()).await,Err(Error::Claimed(s)) if s=="one")
    );
    clock.advance(1799999);
    assert_eq!(
        db.open_threads("example".into(), "two".into())
            .await
            .unwrap()
            .len(),
        1
    );
    db.reply("two".into(), "take".into(), claim).await.unwrap();
    let mut reply = Reply {
        thread,
        body: Some("Done".into()),
        state: Some(State::Resolved),
        claim: false,
    };
    assert!(
        db.reply("two".into(), "answer".into(), reply.clone())
            .await
            .is_err()
    );
    reply.state = Some(State::Addressed);
    let t = db
        .reply("two".into(), "answer".into(), reply)
        .await
        .unwrap();
    assert_eq!(t.state, State::Addressed);
    assert_eq!(t.comments.len(), 2);
    assert!(matches!(&t.comments[1].by,Author::Agent{session} if session=="two"));
    db.resolve(thread, true).await.unwrap();
    db.resolve(thread, false).await.unwrap();
    let log = db
        .wait(watch, page.cursor, Until::Any, Duration::ZERO)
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
async fn amendments_track_lowered_and_removed_items_and_refuse_stale_edits() {
    let db = Clock::default().memory().await;
    let mut request = input("a");
    let mut lower = request.items[0].clone();
    lower.id = "third".into();
    request.items.push(lower.clone());
    let id = db
        .submit("s".into(), "a".into(), request)
        .await
        .unwrap()
        .review;
    for item in ["it_1", "third"] {
        db.check(id, 1, item.into(), true).await.unwrap();
    }
    lower.priority = Priority::Low;
    let edit = Amendment {
        review: id,
        revision: 1,
        title: Some("Changed".into()),
        summary: None,
        items: Some(vec![lower]),
    };
    db.amend("s".into(), "edit".into(), edit.clone())
        .await
        .unwrap();
    let page = poll(&db, id, Until::Any).await;
    assert_eq!(
        page.events[1].data,
        json!({"revision":1,"lowered":["third"],"removed":["it_1"]})
    );
    assert_eq!(page.reviews[&id].read, 1);
    db.revise("s".into(), "r".into(), next(id)).await.unwrap();
    assert!(
        matches!(db.amend("s".into(),"again".into(),edit).await,Err(Error::Stale(s)) if s.latest_revision==2)
    );
}

#[tokio::test]
async fn old_revision_can_be_answered_and_a_second_hold_supersedes_it() {
    let clock = Clock::default();
    let db = clock.memory().await;
    let id = submit(&db, "a").await;
    let mut revision = next(id);
    revision.options = Some(Options::Named("seen".into()));
    db.revise("s".into(), "r".into(), revision).await.unwrap();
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
    let b = db.submit("s".into(), "b".into(), request).await.unwrap();
    assert_eq!(b.revision.options[0].id, "seen");
    assert_eq!(db.inbox().await.unwrap().0[0].review.id, a);
    approve(&db, a, 1).await;
    clock.advance(15000);
    let reply = Reply {
        thread,
        body: Some("Thanks".into()),
        ..Reply::default()
    };
    db.reply("s".into(), "reply".into(), reply).await.unwrap();
    let (queue, history) = db.inbox().await.unwrap();
    assert_eq!(queue.len(), 1);
    assert!(history[0].new_activity);
    db.opened(a).await.unwrap();
    assert!(!db.inbox().await.unwrap().1[0].new_activity);
    db.revise("s".into(), "r".into(), next(a)).await.unwrap();
    assert_eq!(db.inbox().await.unwrap().0.len(), 2);
    assert!(!db.gate("a".into()).await.unwrap());
}

#[tokio::test]
async fn invalid_kind_data_and_options_are_rejected_without_events() {
    let db = Clock::default().memory().await;
    let mut bad = input("a");
    bad.payload = Value::Null;
    assert!(db.submit("s".into(), "a".into(), bad).await.is_err());
    let mut bad = input("a");
    bad.items[0].target = Value::Null;
    assert!(db.submit("s".into(), "a".into(), bad).await.is_err());
    for options in [Options::Named("unknown".into()), Options::Inline(vec![])] {
        let mut bad = input("a");
        bad.options = Some(options);
        assert!(db.submit("s".into(), "a".into(), bad).await.is_err());
    }
    assert!(db.list("example".into()).await.unwrap().is_empty());
    let id = submit(&db, "a").await;
    assert!(
        db.comment(
            Target::Review(id, 1),
            Value::Null,
            Intent::Note,
            "bad".into(),
            false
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
            id: format!("it_{i}"),
            priority: Priority::Medium,
            note: "Inspect this section".into(),
            target: json!(format!("section {i}")),
        })
        .collect();
    let mut times = vec![];
    for i in 0..50 {
        let start = std::time::Instant::now();
        db.submit("s".into(), i.to_string(), request.clone())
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
        .reply("s".into(), "key".into(), reply.clone())
        .await
        .unwrap();
    assert_eq!(result.comments.len(), 2);
    db.publish(id).await.unwrap();
    let replay = db.reply("s".into(), "key".into(), reply).await.unwrap();
    assert_eq!(replay.comments.len(), 2);
    let page = db
        .wait(
            Watch::Reviews(vec![id]),
            cursor,
            Until::Actionable,
            Duration::ZERO,
        )
        .await
        .unwrap();
    assert_eq!(names(&page), ["comment.added"]);
    assert_eq!(page.events[0].data["comment"]["body"], "Draft");
    assert!(poll(&db, id, Until::Response).await.timed_out);
    db.resolve(thread, false).await.unwrap();
    assert_eq!(db.threads(id).await.unwrap()[0].state, State::Open);
}

#[tokio::test]
async fn policy_precedes_defaults_and_checks_only_go_aheads() {
    let db = Clock::default().memory().await;
    let mut input = input("strict");
    input.mode = Mode::NonBlocking;
    let receipt = db.submit("s".into(), "policy".into(), input).await.unwrap();
    let id = receipt.review;
    assert_eq!(receipt.mode, Mode::Blocking);
    assert!(receipt.revision.options[0].go_ahead);
    db.respond(id, 1, "reject".into(), None, Value::Null)
        .await
        .unwrap();
    assert!(
        db.respond(id, 1, "approve".into(), None, Value::Null)
            .await
            .is_err()
    );
    assert_eq!(
        db.view(id, None)
            .await
            .unwrap()
            .entry
            .held
            .unwrap()
            .response
            .option
            .id,
        "reject"
    );
    for item in receipt.revision.items {
        db.check(id, 1, item.id, true).await.unwrap();
    }
    approve(&db, id, 1).await;
}

#[tokio::test]
async fn surviving_anchors_move_and_only_changed_addressed_threads_auto_resolve() {
    let db = Store::open(
        ":memory:",
        vec![Arc::new(Sample)],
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
            Target::Review(id, 1),
            json!("survives"),
            Intent::Suggestion,
            "Read".into(),
            false,
        )
        .await
        .unwrap();
    let mut revision = next(id);
    revision.addresses = vec![changed, survives];
    db.revise("s".into(), "revision".into(), revision)
        .await
        .unwrap();
    let threads = db.threads(id).await.unwrap();
    assert_eq!(threads[0].state, State::Resolved);
    assert_eq!(threads[1].state, State::Addressed);
    assert_eq!(threads[1].original.summary, "survives");
    assert_eq!(threads[1].anchor.summary, "moved to 2");
    assert_eq!(
        db.view(id, Some(1)).await.unwrap().threads[1]
            .anchor
            .summary,
        "survives"
    );
}
