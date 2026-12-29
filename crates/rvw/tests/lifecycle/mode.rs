use super::*;

fn change(id: &str, revision: u32, mode: &str) -> Value {
    json!({"review_id":id, "revision":revision, "mode":mode, "key":"switch"})
}

// Both agent transports attempt a mixed edit. The reader changes only the mode.
fn rejected(h: &Home, id: &str, revision: u32) {
    let target = json!({"review_id":id});
    let before = h.owner("get_review", target.clone());
    let mut edit = change(id, revision, "non_blocking");
    edit["key"] = json!("refused");
    let owner = h.owner_status("amend_review", edit.clone(), 409);
    edit["title"] = json!("New title");
    edit["items"] = json!([]);
    let file = h.root.path().join("edit.json");
    fs::write(&file, edit.to_string()).unwrap();
    let cli = h.refused(&["amend", "--input", file.to_str().unwrap()]);
    assert_eq!(cli, owner["error"]);
    let mut mcp = Mcp::new(h);
    mcp.send(
        "tools/call",
        json!({"name":"amend_review","arguments":edit}),
    );
    let result = mcp.receive();
    assert_eq!(result["isError"], true);
    assert_eq!(parse(result["content"][0]["text"].as_str().unwrap()), owner);
    assert_eq!(h.owner("get_review", target), before);
}

#[test]
fn mode_requests_need_one_unambiguous_target_and_a_valid_mode() {
    let h = Home::repo();
    let first = h.rvw(&["submit", "--head", "HEAD"]);
    let id = first["review_id"].as_str().unwrap();
    let other = h.rvw(&["submit", "--head", "HEAD"]);
    let other = other["review_id"].as_str().unwrap();
    let file = h.root.path().join("edit.json");
    let edit = change(id, 1, "non_blocking");
    fs::write(&file, edit.to_string()).unwrap();
    let amend = |args: &[&str]| {
        h.agent()
            .args(["amend", "--input"])
            .arg(&file)
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        &[other][..],
        &["--review", other],
        &["--revision", "2"],
        &["--mode", "blocking"],
    ] {
        assert!(!amend(args).status.success());
    }
    fs::write(
        &file,
        format!(r#"{{"review_id":"{id}","revision":1,"mode":"blocking","mode":"non_blocking"}}"#),
    )
    .unwrap();
    assert!(!amend(&[]).status.success());
    let mut mcp = Mcp::new(&h);
    for invalid in [
        Value::Null,
        json!("informational"),
        json!({"non_blocking":null}),
    ] {
        let mut input = edit.clone();
        input["mode"] = invalid;
        h.owner_status("amend_review", input.clone(), 400);
        input["title"] = json!("Wrong");
        mcp.send(
            "tools/call",
            json!({"name":"amend_review","arguments":input}),
        );
        assert_eq!(mcp.receive()["isError"], true);
    }
    for field in ["caller", "title", "summary", "session", "browser_session"] {
        let mut input = edit.clone();
        input[field] = json!("agent");
        h.owner_status("amend_review", input, 400);
    }
    for review in [id, other] {
        assert_eq!(h.rvw(&["status", review])["review"]["mode"], "blocking");
    }
    h.owner("amend_review", edit);
    assert_eq!(h.rvw(&["status", id])["review"]["mode"], "non_blocking");
}

#[test]
fn mode_conflicts_are_atomic_for_holds_answers_stale_and_ended_reviews() {
    let h = Home::repo();
    h.rvw(&["config", "set", "review.undo_ms=3600000"]);
    let submitted = h.rvw(&["submit", "--head", "HEAD", "--items", r#"[{"path":"f"}]"#]);
    let id = submitted["review_id"].as_str().unwrap();
    h.owner("hold_comments", json!({"review_id":id,"hold":true}));
    h.owner(
        "comment",
        json!({"review_id":id,"revision":1,"anchor":null,"body":"Draft"}),
    );
    h.owner(
        "respond",
        json!({"review_id":id,"revision":1,"option":"approve"}),
    );
    rejected(&h, id, 1);
    // Existing edits that omit mode are still possible during undo.
    h.rvw(&["amend", id, "--revision", "1", "--summary", "Details"]);
    h.rvw(&["revise", id, "--head", "HEAD"]);
    rejected(&h, id, 2);
    h.owner("undo_response", json!({"review_id":id}));
    rejected(&h, id, 1);
    h.rvw(&["decide", id, "--revision", "2", "--option", "approve"]);
    rejected(&h, id, 2);
    h.owner("close_review", json!({"review_id":id}));
    rejected(&h, id, 2);
    let other = h.rvw(&["submit", "--head", "HEAD"]);
    let other = other["review_id"].as_str().unwrap();
    h.rvw(&["withdraw", other]);
    rejected(&h, other, 1);
}

#[test]
fn mode_uses_saved_rules_and_repository_answers_even_for_older_documents() {
    for legacy in [false, true] {
        let h = Home::repo();
        h.project(
            r#"
review.blocking_paths=["f"]
options.default.blocking="release"
options.sets.release.options=[{id="ship",label="Publish",detail="Ship this version."}]
"#,
        );
        let matched = h.rvw(&["submit", "--head", "HEAD", "--mode", "non_blocking"]);
        assert_eq!(matched["mode"], "blocking");
        // Only the config file changed. Merely containing f doesn't require a block.
        let unmatched = h.rvw(&["submit", "--base", "HEAD~1", "--head", "HEAD"]);
        let id = unmatched["review_id"].as_str().unwrap();
        let original = h.owner("get_review", json!({"review_id":id}));
        assert_eq!(original["revision"]["blocking_required"], false);
        assert_eq!(original["revision"]["repository_options"], true);
        assert_eq!(unmatched["repository"]["options"][0]["id"], "ship");
        h.project("review.require_blocking=true");
        let required = h.rvw(&["submit", "--head", "HEAD", "--mode", "non_blocking"]);
        if legacy {
            h.stop();
            let sql = rusqlite::Connection::open(h.data().join("reviews.sqlite")).unwrap();
            sql.execute_batch(
                "UPDATE revisions SET document=json_remove(document,'$.blocking_required')",
            )
            .unwrap();
        }
        let changed = h.rvw(&["amend", id, "--revision", "1", "--mode", "non_blocking"]);
        assert_eq!(changed["mode"], "non_blocking");
        assert_eq!(changed["repository"], unmatched["repository"]);
        assert_eq!(changed["options"], json!([]));
        h.owner("amend_review", change(id, 1, "blocking"));
        let after = h.owner("get_review", json!({"review_id":id}));
        assert_eq!(after, original);
        h.project("review.require_blocking=false");
        for review in [&matched, &required] {
            let view = h.owner("get_review", json!({"review_id":review["review_id"]}));
            assert_eq!(view["revision"]["blocking_required"], true);
            rejected(&h, review["review_id"].as_str().unwrap(), 1);
        }
        let result = h.rvw(&["decide", id, "--revision", "1", "--option", "ship"]);
        assert_eq!(
            result["review"]["response"]["repository"]["option"],
            unmatched["repository"]["options"][0]
        );
        assert!(result["review"]["response"].get("option").is_none());
        if legacy {
            h.stop();
            let sql = rusqlite::Connection::open(h.data().join("reviews.sqlite")).unwrap();
            // Viewing or switching an older review didn't rewrite any revision.
            assert_eq!(
                sql.query_row(
                    "SELECT count(*) FROM revisions WHERE json_type(document,'$.blocking_required') IS NOT NULL",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
            sql.execute_batch(
                "UPDATE revisions SET document=json_remove(document,'$.payload.head.manifest')",
            )
            .unwrap();
            drop(sql);
            // An unverifiable path match still prevents lifting the block.
            let id = matched["review_id"].as_str().unwrap();
            h.refused(&["amend", id, "--revision", "1", "--mode", "non_blocking"]);
            let view = h.owner("get_review", json!({"review_id":id}));
            assert!(view["revision"].get("blocking_required").is_none());
            assert_eq!(view["entry"]["review"]["mode"], "blocking");
        }
    }
}

#[test]
fn mode_changes_wake_waiters_refresh_the_queue_and_keep_exact_answer_checks() {
    let h = Home::repo();
    fs::create_dir(h.root.path().join("repo/sub")).unwrap();
    h.rvw(&["config", "set", "server.wait_ms=3000"]);
    let answered = h.rvw(&[
        "submit",
        "--head",
        "HEAD",
        "--options",
        r#"[{"id":"land","label":"Ship it"}]"#,
    ]);
    let other = answered["review_id"].as_str().unwrap();
    h.rvw(&["decide", other, "--revision", "1", "--option", "land"]);
    let submitted = h.rvw(&["submit", "--head", "HEAD"]);
    let id = submitted["review_id"].as_str().unwrap();
    h.gate(other, 1, "land", false);
    let mut waiter = Agent {
        home: &h,
        mcp: Some(Mcp::new(&h)),
        pending: None,
    };
    let mut editor = Agent {
        home: &h,
        mcp: Some(Mcp::spawn({
            let mut command = h.agent();
            command.env("RVW_SESSION", "human");
            command
        })),
        pending: None,
    };
    let version = h.owner("events", json!({}))["version"].clone();
    waiter.start("wait_for_feedback", json!({"reviews":[id]}));
    let request = change(id, 1, "non_blocking");
    let edited = editor.call("amend_review", request.clone());
    assert_eq!(edited["options"], submitted["options"]);
    assert_eq!(edited["mode"], "non_blocking");
    let page = waiter.finish();
    assert_eq!(page["reviews"][id]["mode"], "non_blocking");
    let events = page["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["type"], "review.mode_changed");
    assert_eq!(events[0]["by"], "agent");
    assert_eq!(events[0]["session"], "human");
    assert!(events[0].get("browser_session").is_none());
    assert_ne!(
        h.owner("events", json!({"version":version}))["version"],
        version
    );
    assert_eq!(
        h.owner("inbox", json!({}))["queue"][0]["review"]["mode"],
        "non_blocking"
    );
    h.gate(other, 1, "land", true);
    h.gate(other, 1, "wrong", false);
    h.gate(id, 1, "approve", false);

    waiter.start(
        "wait_for_feedback",
        json!({"reviews":[id],"cursor":page["cursor"]}),
    );
    let reader = change(id, 1, "blocking");
    h.owner("amend_review", reader.clone());
    let page = waiter.finish();
    let event = &page["events"][0];
    assert_eq!(event["type"], "review.mode_changed");
    assert_eq!(event["by"], "human");
    assert!(event["browser_session"].is_number());
    assert!(event.get("session").is_none());
    assert_eq!(page["reviews"][id]["mode"], "blocking");
    h.gate(other, 1, "land", false);

    // A keyed retry from the other transport returns the original receipt.
    let mut replay = h.rvw(&[
        "amend",
        id,
        "--revision",
        "1",
        "--mode",
        "non_blocking",
        "--session",
        "human",
        "--key",
        "switch",
    ]);
    // What is expected now follows the review, which waits again.
    assert!(replay["next"].take().is_string());
    replay.as_object_mut().unwrap().remove("next");
    assert_eq!(replay, edited);
    assert_eq!(h.rvw(&["status", id])["review"]["mode"], "blocking");
    // The same key from another session is another call, and its reply names that session.
    let mut cli = h.rvw(&[
        "amend",
        id,
        "--revision",
        "1",
        "--mode",
        "non_blocking",
        "--key",
        "switch",
    ]);
    assert_eq!(cli["session"].take(), "author");
    cli["session"] = json!("human");
    assert_eq!(cli, edited);
    h.owner("amend_review", reader);
    h.gate(other, 1, "land", true);
    h.gate(id, 1, "approve", false);
    assert_eq!(
        h.rvw(&["list", "--status", "pending"])["reviews"][0]["mode"],
        "non_blocking"
    );
    let page = waiter.call(
        "wait_for_feedback",
        json!({"reviews":[id],"cursor":page["cursor"],"until":"any"}),
    );
    assert_eq!(page["events"].as_array().unwrap().len(), 1);
    assert_eq!(page["events"][0]["session"], "author");
    h.stop();
    let replay = waiter.call("amend_review", request);
    assert_eq!(replay["mode"], "non_blocking");
    assert_eq!(replay["options"], submitted["options"]);
    h.gate(other, 1, "land", true);
    h.gate(id, 1, "approve", false);
    h.rvw(&["decide", id, "--revision", "1", "--option", "reject"]);
    h.gate(id, 1, "approve", false);
    h.gate(id, 1, "reject", true);
}
