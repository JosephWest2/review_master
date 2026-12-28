use super::*;

fn inbox_row(entry: &Value) -> Value {
    let review = &entry["review"];
    let mut row = json!({"new_activity":entry["new_activity"]});
    for key in [
        "id",
        "scope",
        "title",
        "mode",
        "status",
        "latest_revision",
        "items",
        "open_threads",
        "updated",
    ] {
        row[key] = review[key].clone();
    }
    row
}

#[test]
fn cross_repository_inbox_matches_reader_counts_without_acknowledging_activity() {
    let h = Home::repo();
    let here = h.root.path().join("repo").canonicalize().unwrap();
    let other = here.with_file_name("other");
    h.git(&["clone", "-q", "--no-local", ".", other.to_str().unwrap()]);
    let submit = |root: &std::path::Path, title: &str| {
        h.rvw(&[
            "submit",
            "--repo",
            root.to_str().unwrap(),
            "--head",
            "HEAD",
            "--title",
            title,
            "--mode",
            "blocking",
            "--items",
            r#"[{"id":"secret-item","path":"f"}]"#,
        ])["review_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let comment = |id: &str| {
        h.owner(
            "comment",
            json!({"review_id":id,"revision":1,"body":"private to this project",
            "anchor":{"path":"f","lines":[1,1]}}),
        )["thread_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // The first one that the person opens comes before those of agents, whatever its path.
    let first = || h.owner("inbox", json!({}))["repositories"][0].take();
    h.rvw(&["config", "log"]);
    h.owner("explore", json!({"repo":here}));
    let pending = submit(&here, "Pending");
    let claimed = comment(&pending);
    h.rvw(&["reply", &claimed, "--claim"]);
    let answered = submit(&other, "Answered");
    assert_eq!(first(), json!(here));
    let thread = comment(&answered);
    let view = h.owner("get_review", json!({"review_id":answered}));
    h.owner(
        "check_item",
        json!({"review_id":answered,"revision":1,"item":"secret-item","read":true,
        "target":view["revision"]["items"][0]["target"]}),
    );
    h.rvw(&[
        "decide",
        &answered,
        "--revision",
        "1",
        "--option",
        "approve",
        "--note",
        "private answer",
    ]);
    h.rvw(&["reply", &thread, "--body", "private reply"]);
    let closed = submit(&other, "Closed");
    comment(&closed);
    h.rvw(&["decide", &closed, "--revision", "1", "--close"]);
    let withdrawn = submit(&other, "Withdrawn");
    h.rvw(&["withdraw", &withdrawn]);
    let held = submit(&other, "Held");
    h.rvw(&["config", "set", "review.undo_ms=600000"]);
    h.owner(
        "respond",
        json!({"review_id":held,"revision":1,"option":"reject","note":"private held answer"}),
    );
    h.owner("hold_comments", json!({"review_id":held,"hold":true}));
    comment(&held);
    let owner = h.owner("inbox", json!({}));
    let mut expected: Vec<_> = ["queue", "history"]
        .iter()
        .flat_map(|&key| owner[key].as_array().unwrap())
        .map(inbox_row)
        .collect();
    expected.sort_by_key(|r| {
        std::cmp::Reverse((
            r["updated"].as_i64().unwrap(),
            r["id"].as_str().unwrap().to_owned(),
        ))
    });
    assert_eq!(expected.len(), 5);
    let row = |id: &str| expected.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(row(&answered)["scope"], json!(other));
    assert_eq!(row(&answered)["new_activity"], true);
    assert_eq!(row(&answered)["items"], json!({"read":1,"unread":0}));
    assert_eq!(row(&held)["status"], "pending");
    assert_eq!(row(&held)["open_threads"], 0);
    let all = json!({"reviews":expected,"threads":[]});
    assert_eq!(h.rvw(&["list", "--all"]), all);
    assert_eq!(h.rvw(&["list"])["reviews"].as_array().unwrap().len(), 1);
    let filtered = h.rvw(&["list", "--all", "--status", "responded", "--open-threads"]);
    assert_eq!(filtered, json!({"reviews":[row(&answered)],"threads":[]}));
    let mine = h.rvw(&["list", "--all", "--open-threads"]);
    assert_eq!(mine["reviews"].as_array().unwrap().len(), 2);
    assert_eq!(mine["threads"], json!([]));
    let local = h.rvw(&[
        "list",
        "--repo",
        other.to_str().unwrap(),
        "--status",
        "responded",
    ]);
    assert_eq!(local["reviews"][0]["id"], answered);
    assert_eq!(local["reviews"][0]["new_activity"], true);
    assert_eq!(local["reviews"][0]["response"]["note"], "private answer");

    h.stop();
    let mut mcp = h.agent();
    mcp.env("RVW_SESSION", "another-session");
    let mut agent = Agent {
        home: &h,
        mcp: Some(Mcp::spawn(mcp)),
        pending: None,
    };
    let mut list = |args| agent.call("list_reviews", args);
    assert_eq!(list(json!({"all_repositories":true})), all);
    assert_eq!(
        list(json!({"all_repositories":true,"open_threads":true})),
        filtered
    );
    assert_eq!(
        list(json!({"all_repositories":true,"open_threads":true,"status":"pending"})),
        json!({"reviews":[],"threads":[]})
    );
    for status in ["pending", "closed", "withdrawn", "responded"] {
        let rows: Vec<_> = expected.iter().filter(|r| r["status"] == status).collect();
        assert_eq!(
            list(json!({"all_repositories":true,"status":status}))["reviews"],
            json!(rows)
        );
    }
    let local = json!({"repo":other,"status":"responded","all_repositories":false});
    assert_eq!(list(local.clone())["reviews"][0]["new_activity"], true);
    let owner = h.owner("inbox", json!({}));
    assert!(
        owner["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["review"]["id"] == answered && e["new_activity"] == true)
    );
    h.owner("opened", json!({"review_id":answered}));
    assert_eq!(list(local)["reviews"][0]["new_activity"], false);
    assert_eq!(
        h.rvw(&["list", "--all", "--status", "responded"])["reviews"][0]["new_activity"],
        false
    );
    fs::rename(&other, here.with_file_name("moved")).unwrap();
    // Exploring one that is gone says so, and does not list its parent.
    let repositories = h.owner("inbox", json!({}))["repositories"].take();
    let error = h.owner_status("explore", json!({"repo":other}), 400);
    assert!(error.to_string().contains("is not there"), "{error}");
    assert_eq!(h.owner("inbox", json!({}))["repositories"], repositories);
    // The one opened last comes first, and one that is gone last, however late it was used.
    let names = |v: &Value| v["repositories"].as_array().unwrap().clone();
    assert_eq!(
        names(&h.owner("inbox", json!({}))).last(),
        Some(&json!(other))
    );
    // A file that was typed on the start page is there.
    let file = here.join("typed.txt");
    fs::write(&file, "text").unwrap();
    let id = h.owner("explore", json!({"repo":file}))["exploration_id"].take();
    let typed = h.owner("get_exploration", json!({"exploration_id":id}));
    assert_eq!(typed["target"]["path"], "typed.txt", "{typed}");
    // Opening it does not wait for that to be stored. Another write comes after it.
    let order = || {
        h.owner("set_flag", json!({"review_id":pending,"flagged":true}));
        names(&h.owner("inbox", json!({})))
    };
    assert_eq!(order()[0], json!(here));
    // Only what the person opens moves, also one that is in the list already. What an
    // agent does in a project moves none, and one that it adds comes after the others.
    let clone = |name: &str| {
        let path = here.with_file_name(name);
        h.git(&["clone", "-q", "--no-local", ".", path.to_str().unwrap()]);
        path
    };
    let (berry, cherry, added) = (clone("berry"), clone("cherry"), clone("added"));
    h.owner("explore", json!({"repo":berry}));
    h.owner("explore", json!({"repo":cherry}));
    submit(&added, "Added");
    // It fails without a browser, after it has read the project.
    for args in [&["context"][..], &["annotate", "--set", "notes", "--clear"]] {
        let mut agent = h.agent();
        agent.env("PATH", h.root.path()).current_dir(&berry);
        assert!(!agent.args(args).output().unwrap().status.success());
    }
    assert_eq!(
        order()[..4],
        [&cherry, &berry, &here, &added].map(|p| json!(p))
    );
    h.owner("explore", json!({"repo":here}));
    assert_eq!(
        order()[..4],
        [&here, &cherry, &berry, &added].map(|p| json!(p))
    );
    assert_eq!(
        list(json!({"all_repositories":true}))["reviews"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn wider_discovery_needs_an_explicit_unambiguous_request() {
    let h = Home::repo();
    let root = h.root.path().join("repo");
    h.rvw(&[
        "submit",
        "--head",
        "HEAD",
        "--title",
        "Only in this repository",
    ]);
    let mut mcp = Mcp::new(&h);
    for input in [
        json!({}),
        json!({"all_repositories":false}),
        json!({"all_repositories":"true"}),
        json!({"all_repositories":true,"repo":root}),
        json!({"all_repositories":true,"repo":null}),
        json!({"all_repositories":true,"repo":""}),
        json!({"all_repositories":1}),
    ] {
        mcp.send(
            "tools/call",
            json!({"name":"list_reviews","arguments":input}),
        );
        let result = mcp.receive();
        assert_eq!(result["isError"], true, "{input}");
        assert!(!result.to_string().contains("Only in this repository"));
    }
    let file = h.root.path().join("query.json");
    for (raw, args) in [
        (
            r#"{"all_repositories":false,"all_repositories":true}"#,
            vec![],
        ),
        (r#"{"all_repositories":false}"#, vec!["--all"]),
        (r#"{"repo":"."}"#, vec!["--all"]),
        (r#"{"all_repositories":true}"#, vec!["--repo", "."]),
        (r#"{"repo":"other"}"#, vec!["--repo", "."]),
        ("{}", vec!["--all", "--repo", "."]),
    ] {
        fs::write(&file, raw).unwrap();
        let out = h
            .agent()
            .args(["list", "--input"])
            .arg(&file)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{raw}: {out:?}");
    }
    let run = |args: &[&str]| {
        h.agent()
            .current_dir(h.root.path())
            .args(args)
            .output()
            .unwrap()
    };
    assert!(!run(&["list"]).status.success());
    let global = parse(&success(run(&["list", "--all"])));
    assert_eq!(global["reviews"][0]["title"], "Only in this repository");
}

#[test]
fn activity_cannot_signal_that_an_answer_is_still_private() {
    let h = Home::repo();
    h.rvw(&["config", "set", "review.undo_ms=600000"]);
    let review = h.rvw(&["submit", "--head", "HEAD", "--mode", "blocking"]);
    let id = review["review_id"].as_str().unwrap();
    h.owner(
        "respond",
        json!({"review_id":id,"revision":1,"option":"approve"}),
    );
    h.rvw(&[
        "thread",
        "start",
        "--review",
        id,
        "--revision",
        "1",
        "--body",
        "One more question",
    ]);
    let reader = h.owner("get_review", json!({"review_id":id,"revision":1}));
    assert_eq!(reader["entry"]["new_activity"], true);
    assert!(reader["entry"]["held"].is_object());
    let mut agent = Agent {
        home: &h,
        mcp: None,
        pending: None,
    };
    for row in [
        h.rvw(&["list"])["reviews"][0].clone(),
        h.rvw(&["list", "--all"])["reviews"][0].clone(),
        agent.call("list_reviews", json!({"all_repositories":true}))["reviews"][0].clone(),
        agent.call("get_review", json!({"review_id":id}))["review"].clone(),
    ] {
        assert_eq!(row["status"], "pending");
        assert_eq!(row["new_activity"], false);
        assert!(row["response"].is_null());
    }
    h.owner("undo_response", json!({"review_id":id}));
    assert_eq!(
        h.rvw(&["list", "--all"])["reviews"][0]["new_activity"],
        false
    );
}
