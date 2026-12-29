use super::*;

fn helper(h: &Home) -> Agent<'_> {
    let mut command = h.agent();
    command.env("RVW_SESSION", "helper");
    Agent {
        home: h,
        mcp: Some(Mcp::spawn(command)),
        pending: None,
    }
}

#[test]
fn publish_only_the_selected_question_and_deliver_it_to_the_author() {
    let h = Home::repo();
    h.change("retry 🍐\r\nnext\n");
    let review = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let id = review["review_id"].as_str().unwrap();
    let shot = json!({"review_id":id,"revision":1});
    h.owner("hold_comments", json!({"review_id":id,"hold":true}));
    let draft = h.owner(
        "comment",
        json!({"review_id":id,"revision":1,"body":"Private"}),
    );
    h.owner(
        "human_reply",
        json!({"thread_id":draft["thread_id"],"body":"Private reply"}),
    );
    h.owner(
        "human_reply",
        json!({"thread_id":draft["thread_id"],"body":"Typo"}),
    );
    let edit = ["thread", "edit", id, "--comment", "Typo"];
    let changed = h.rvw(&[&edit[..], &["--body", "Mine"]].concat());
    assert_eq!(changed, json!({"discarded":false}));
    let discard = ["thread", "edit", id, "--comment", "Mine", "--discard"];
    assert_eq!(h.rvw(&discard), json!({"discarded":true}));
    let held = h.owner("get_review", json!({"review_id":id}));
    assert_eq!(held["held_comments"], 2);
    let view = "vw_00000000000000000000000000000001";
    h.owner("viewer_state", json!({"view":view,"report":1,"ack":0,"active":true,
        "context":{"snapshot":shot,"files":{},"file":"f",
            "target":{"side":"base","line":1,"text":"after"},
            "selection":{"side":"head","whole":false,"start":{"line":1,"column":7},"end":{"line":2,"column":1}}}}));
    let mut agent = helper(&h);
    let ctx = agent.call("get_context", json!({"review_id":id,"view":view}));
    let mut request = ctx["snapshot"].clone();
    request["anchor"] = json!({"path":ctx["file"],"selection":ctx["selection"]});
    let question = "Why is this retry safe?";
    request["body"] = json!(question);
    request["key"] = json!("why");
    h.change("Different text in the checkout");
    let sent = agent.call("start_thread", request.clone());
    let retry = || {
        h.rvw(&[
            "thread",
            "start",
            "--review",
            id,
            "--revision",
            "1",
            "--anchor",
            &request["anchor"].to_string(),
            "--body",
            question,
            "--session",
            "helper",
            "--key",
            "why",
        ])
    };
    assert_eq!(retry(), sent);
    let feedback = h.rvw(&["wait", id]);
    assert_eq!(feedback["events"].as_array().unwrap().len(), 1);
    let event = &feedback["events"][0];
    assert_eq!(event["type"], "thread.created");
    assert_eq!(event["by"], "agent");
    assert_eq!(event["session"], "helper");
    let thread = &event["thread"];
    assert_eq!(thread["id"], sent["thread_id"]);
    assert_eq!(thread["revision"], 1);
    assert_eq!(thread["original"]["quote"], "🍐\r\n");
    assert_eq!(
        thread["original"]["data"],
        json!({"path":"f","side":"head","lines":[1,1],"columns":[7,8]})
    );
    let comment = &thread["comments"][0];
    assert_eq!(comment["body"], question);
    assert_eq!(comment["by"], "agent");
    assert_eq!(comment["session"], "helper");
    assert_eq!(comment["draft"], false);
    assert_eq!(
        h.rvw(&["list", "--open-threads"])["threads"],
        json!([thread])
    );
    assert_eq!(h.rvw(&["status", id])["threads"], json!([thread]));
    let reader = h.owner("get_review", shot);
    assert_eq!(reader["entry"]["hold_comments"], true);
    assert_eq!(reader["held_comments"], 2);
    assert_eq!(reader["threads"][1], *thread);
    assert_eq!(reader["threads"][0]["comments"][1]["body"], "Private reply");
    assert_eq!(
        h.refused(&[
            "reply",
            draft["thread_id"].as_str().unwrap(),
            "--body",
            "no"
        ])["code"],
        "missing"
    );

    h.change("prefix\nretry 🍐\r\nnext\n");
    h.rvw(&["revise", id, "--head", "HEAD"]);
    let moved = h.rvw(&["status", id]);
    assert_eq!(
        moved["threads"][0]["anchor"]["data"]["lines"],
        json!([2, 2])
    );
    assert_eq!(moved["threads"][0]["original"], thread["original"]);
    assert_eq!(retry(), sent);
    assert_eq!(
        h.refused(&[
            "thread",
            "start",
            "--review",
            id,
            "--revision",
            "1",
            "--body",
            question
        ])["code"],
        "conflict"
    );
    assert_eq!(
        h.refused(&[
            "thread",
            "start",
            "--review",
            id,
            "--revision",
            "2",
            "--body",
            question,
            "--key",
            "why",
            "--session",
            "helper"
        ])["code"],
        "conflict"
    );
    assert_eq!(h.rvw(&["status", id]), moved);
}

#[test]
fn exploration_uses_the_named_capture_on_both_sides_even_after_an_edit() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(repo.join("f"), "hello\nthere\n").unwrap();
    success(h.agent().output().unwrap());
    let shot = h.owner("explore", json!({"repo":repo,"compare":"HEAD"}));
    let id = shot["exploration_id"].as_str().unwrap();
    fs::write(repo.join("f"), "added\nhello\nthere\n").unwrap();
    let later = h.owner("explore", json!({"repo":repo,"compare":"HEAD"}));
    let anchor = json!({"path":"f","side":"base","lines":[1,1],"columns":[2,4]});
    let start = || {
        h.rvw(&[
            "--session",
            "helper",
            "thread",
            "start",
            "--exploration-id",
            id,
            "--anchor",
            &anchor.to_string(),
            "--body",
            "Older",
            "--key",
            "left",
        ])
    };
    let base = start();
    let mut agent = helper(&h);
    let head = agent.call(
        "start_thread",
        json!({"exploration_id":id,
        "anchor":{"path":"f","side":"head","lines":[1,2],"columns":[4,2]},"body":"Newer"}),
    );
    let available = h.rvw(&["list", "--open-threads"]);
    assert_eq!(available["reviews"], json!([]));
    let threads = &available["threads"];
    assert_eq!(threads.as_array().unwrap().len(), 2);
    let page = h.rvw(&["wait", "--repo", "."]);
    for (i, sent, side, quote) in [
        (0, base.clone(), "base", "fte"),
        (1, head, "head", "lo\nth"),
    ] {
        let t = &threads[i];
        assert_eq!(t["id"], sent["thread_id"]);
        assert!(t["review"].is_null());
        assert_eq!(t["original"]["data"]["exploration_id"], id);
        assert_eq!(t["original"]["data"]["side"], side);
        assert!(t["original"]["data"]["content_id"].is_string());
        assert_eq!(t["original"]["quote"], quote);
        assert_eq!(page["events"][i]["thread"], *t);
    }
    let viewer = h.owner("get_exploration", later);
    assert_eq!(
        viewer["threads"][1]["anchor"]["data"]["lines"],
        json!([2, 3])
    );
    assert_eq!(viewer["threads"][1]["original"], threads[1]["original"]);
    drop(agent);
    h.stop();
    assert_eq!(start(), base);
    assert_eq!(h.rvw(&["list", "--open-threads"]), available);
}

#[test]
fn standalone_whole_lines_are_quoted_from_the_saved_directory() {
    let h = Home::repo();
    let dir = h.root.path().join("plain");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("f"), "first\r\nsecond\nlast").unwrap();
    success(h.agent().output().unwrap());
    let shot = h.owner("explore", json!({"repo":dir}));
    let view = "vw_00000000000000000000000000000001";
    h.owner(
        "viewer_state",
        json!({"view":view,"report":1,"ack":0,"active":true,
            "context":{"snapshot":{"exploration_id":shot["exploration_id"]},"files":{},"file":"f",
                "selection":{"side":"head","whole":true,
                    "start":{"line":1,"column":1},"end":{"line":2,"column":1}}}}),
    );
    let context = h.rvw(&["context", "--repo", dir.to_str().unwrap(), "--view", view]);
    assert_eq!(context["opening"], false);
    let mut question = context["snapshot"].clone();
    question["anchor"] = json!({"path":context["file"],"selection":context["selection"]});
    question["body"] = json!("Why?");
    fs::write(dir.join("f"), "new\nlines\n").unwrap();
    let sent = helper(&h).call("start_thread", question);
    let threads = h.rvw(&["list", "--repo", dir.to_str().unwrap(), "--open-threads"]);
    let thread = &threads["threads"][0];
    assert_eq!(thread["id"], sent["thread_id"]);
    assert_eq!(thread["original"]["quote"], "first\r\nsecond");
    let data = &thread["original"]["data"];
    assert_eq!(data["lines"], json!([1, 2]));
    assert!(data["columns"].is_null());
    assert_eq!(
        data["exploration_id"],
        context["snapshot"]["exploration_id"]
    );
    let newer = h.owner("explore", json!({"repo":dir}));
    let viewed = h.owner("get_exploration", newer);
    assert_eq!(viewed["threads"][0]["outdated"], true);
    assert_eq!(viewed["threads"][0]["original"], thread["original"]);
}

#[test]
fn base_threads_follow_the_old_name_without_resolving_on_unrelated_edits() {
    let h = Home::repo();
    h.rvw(&["config", "set", "review.auto_resolve=true"]);
    h.git(&["mv", "f", "renamed"]);
    h.git(&["commit", "-qm", "rename"]);
    let review = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let id = review["review_id"].as_str().unwrap();
    let mut agent = helper(&h);
    for path in ["f", "renamed"] {
        let created = agent.call(
            "start_thread",
            json!({"review_id":id,"revision":1,"body":"Why?",
                "anchor":{"path":path,"side":"base","lines":[1,1]}}),
        );
        h.rvw(&[
            "reply",
            created["thread_id"].as_str().unwrap(),
            "--state",
            "addressed",
        ]);
    }
    fs::write(h.root.path().join("repo/other"), "unrelated").unwrap();
    h.git(&["add", "other"]);
    h.git(&["commit", "-qm", "unrelated"]);
    h.rvw(&["revise", id, "--head", "HEAD", "--base", "HEAD~2"]);
    let threads = h.rvw(&["status", id])["threads"].clone();
    assert_eq!(threads.as_array().unwrap().len(), 2);
    for thread in threads.as_array().unwrap() {
        assert_eq!(thread["state"], "addressed");
        assert_eq!(thread["outdated"], false);
        assert_eq!(thread["anchor"]["data"]["path"], "renamed");
        assert_eq!(thread["anchor"]["data"]["side"], "base");
        assert_eq!(thread["anchor"]["quote"], "after");
    }
}

#[test]
fn viewer_carets_end_before_the_separator_or_on_the_next_line() {
    let h = Home::repo();
    h.change("abc\r\nnext\n");
    let review = h.rvw(&["submit", "--head", "HEAD"]);
    let id = review["review_id"].as_str().unwrap();
    let mut agent = helper(&h);
    let mut request = json!({"review_id":id,"revision":1,"body":"Separator","key":"newline",
        "anchor":{"path":"f","selection":{"side":"head","whole":false,
            "start":{"line":1,"column":4},"end":{"line":1,"column":5}}}});
    let file = h.root.path().join("question.json");
    fs::write(&file, request.to_string()).unwrap();
    assert_eq!(
        h.refused(&["thread", "start", "--input", file.to_str().unwrap()])["code"],
        "invalid"
    );
    agent.start("start_thread", request.clone());
    assert_eq!(agent.mcp.as_mut().unwrap().receive()["isError"], true);
    assert_eq!(h.rvw(&["status", id])["threads"], json!([]));

    request["anchor"]["selection"]["end"] = json!({"line":2,"column":1});
    agent.call("start_thread", request);
    let explicit = r#"{"path":"f","side":"head","lines":[1,1],"columns":[4,4]}"#;
    h.rvw(&[
        "thread",
        "start",
        "--review",
        id,
        "--revision",
        "1",
        "--body",
        "Explicit",
        "--anchor",
        explicit,
    ]);
    let threads = h.rvw(&["status", id])["threads"].clone();
    assert_eq!(threads[0]["original"]["quote"], "\r\n");
    assert_eq!(threads[0]["original"], threads[1]["original"]);
    h.change("abc\nnext\n");
    h.rvw(&["revise", id, "--head", "HEAD"]);
    let moved = h.rvw(&["status", id]);
    assert_eq!(moved["threads"][0]["outdated"], true);
    assert_eq!(moved["threads"][1]["outdated"], true);
}

#[test]
fn require_one_immutable_target_and_validate_before_publishing() {
    let h = Home::repo();
    let r = h.rvw(&["submit", "--head", "HEAD"]);
    let id = r["review_id"].as_str().unwrap();
    let shot = h.owner("explore", json!({"repo":h.root.path().join("repo")}));
    let exploration = &shot["exploration_id"];
    let file = h.root.path().join("start.json");
    let reject = |mut v: Value| {
        v["body"] = json!("Question");
        v["key"] = json!("first");
        fs::write(&file, v.to_string()).unwrap();
        assert_eq!(
            h.refused(&["thread", "start", "--input", file.to_str().unwrap()])["code"],
            "invalid",
            "{v}"
        );
    };
    for invalid in [
        json!({}),
        json!({"review_id":id}),
        json!({"review_id":id,"revision":0}),
        json!({"revision":1}),
        json!({"exploration_id":exploration}),
        json!({"exploration_id":exploration,"revision":1,"anchor":{"path":"f"}}),
        json!({"review_id":id,"revision":1,"exploration_id":exploration,"anchor":{"path":"f"}}),
        json!({"review_id":id,"revision":1,"base_revision":null}),
        json!({"review_id":id,"revision":1,"agent":"someone else"}),
        json!({"review_id":id,"revision":1,"caller":"someone else"}),
        json!({"exploration_id":"not-a-capture","anchor":{"path":"f"}}),
    ] {
        reject(invalid);
    }
    for anchor in [
        Value::Null,
        json!({}),
        json!({"path":"gone"}),
        json!({"path":"../f"}),
        json!({"path":"f","side":"base"}),
        json!({"path":"f","side":"other"}),
        json!({"path":"f","side":null}),
        json!({"path":"f","lines":null}),
        json!({"path":"f","lines":[0,1]}),
        json!({"path":"f","lines":[1,2]}),
        json!({"path":"f","columns":[1,2]}),
        json!({"path":"f","lines":[1,1],"columns":[3,2]}),
        json!({"path":"f","lines":[1,1],"columns":[1,6]}),
        json!({"path":"f","lines":[1,1],"quote":"spoofed"}),
        json!({"path":"f","selection":null}),
        json!({"path":"f","selection":{"side":"head","whole":false,"start":{"line":1,"column":1},"end":{"line":2,"column":1}}}),
        json!({"path":"f","selection":{"side":"head","whole":false,"start":[1,1],"end":[1,2]}}),
        json!({"path":"f","selection":{"side":"head","whole":true,"start":{"line":1,"column":2},"end":{"line":1,"column":1}}}),
        json!({"path":"f","selection":{"side":"head","whole":false,"start":{"line":1,"column":2},"end":{"line":1,"column":2}}}),
        json!({"path":"f","lines":[1,1],"selection":{"side":"head","whole":true,"start":{"line":1,"column":1},"end":{"line":1,"column":1}}}),
    ] {
        reject(json!({"review_id":id,"revision":1,"anchor":anchor}));
        reject(json!({"exploration_id":exploration,"anchor":anchor}));
    }
    for body in ["", " \n "] {
        assert_eq!(
            h.refused(&[
                "thread",
                "start",
                "--review",
                id,
                "--revision",
                "1",
                "--body",
                body
            ])["code"],
            "invalid"
        );
    }
    assert_eq!(h.rvw(&["list", "--open-threads"])["threads"], json!([]));
    let review = h.rvw(&[
        "thread",
        "start",
        "--review",
        id,
        "--revision",
        "1",
        "--body",
        "General",
        "--key",
        "first",
    ]);
    let whole = h.rvw(&[
        "thread",
        "start",
        "--review",
        id,
        "--revision",
        "1",
        "--body",
        "File",
        "--anchor",
        r#"{"path":"f"}"#,
    ]);
    let threads = h.rvw(&["status", id])["threads"].clone();
    assert_eq!(threads[0]["id"], review["thread_id"]);
    assert!(threads[0]["anchor"]["data"].is_null());
    assert_eq!(threads[1]["id"], whole["thread_id"]);
    assert_eq!(threads[1]["anchor"]["data"]["path"], "f");
    assert!(threads[1]["anchor"]["data"]["lines"].is_null());
    h.rvw(&["withdraw", id]);
    assert_eq!(
        h.refused(&[
            "thread",
            "start",
            "--review",
            id,
            "--revision",
            "1",
            "--body",
            "Late"
        ])["code"],
        "conflict"
    );
    assert_eq!(h.rvw(&["status", id])["threads"], threads);
}

#[test]
fn reject_ambiguous_thread_targets_on_each_transport() {
    let h = Home::repo();
    let r = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let id = r["review_id"].as_str().unwrap();
    let headers = format!(
        "Authorization: Bearer {}\r\nX-Rvw-Session: author\r\n",
        h.secret("token")
    );
    let file = h.root.path().join("start.json");
    let reject = |raw: &str, args: &[&str]| {
        fs::write(&file, raw).unwrap();
        let out = h
            .agent()
            .args(["thread", "start", "--input"])
            .arg(&file)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    let mut m = Mcp::new(&h);
    let meta = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28",
        "io.modelcontextprotocol/clientCapabilities":{}});
    let anchor = r#"{"path":"f","s\u0069de":"base","side":"head","lines":[1,1]}"#;
    let valid =
        json!({"review_id":id,"revision":1,"body":"Ask","anchor":{"path":"f","side":"head"}});
    for duplicate in [
        format!(r#"{{"body":"other",{}"#, &valid.to_string()[1..]),
        format!(r#"{{"review_id":"{id}","revision":1,"body":"Ask","anchor":{anchor}}}"#),
    ] {
        assert!(reject(&duplicate, &[]).contains("Duplicate"));
        let response = h.post("api/start_thread", &headers, &duplicate);
        assert!(response.starts_with("HTTP/1.1 400") && response.contains("Duplicate"));
        writeln!(m.input,r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"_meta":{meta},"name":"start_thread","arguments":{duplicate}}}}}"#).unwrap();
        let mut line = String::new();
        m.output.read_line(&mut line).unwrap();
        assert_eq!(parse(&line)["error"]["code"], -32602);
    }
    assert!(reject(&valid.to_string(), &["--anchor", anchor]).contains("Duplicate"));
    // Keep object-valued input as objects, just as on the two server transports.
    // Supplying the same review, number and path as scalars would publish a comment.
    let target = json!({"review_id":id,"body":"Ask"}).to_string();
    reject(
        &target,
        &["--revision", r#"{"$serde_json::private::RawValue":"1"}"#],
    );
    reject(
        &target,
        &[
            "--revision",
            "1",
            "--anchor",
            r#"{"path":{"$serde_json::private::RawValue":"\"f\""}}"#,
        ],
    );
    for args in [
        ["--review", "rv_2"],
        ["--revision", "2"],
        ["--body", "other"],
        ["--anchor", r#"{"path":"f","side":"base"}"#],
    ] {
        assert!(reject(&valid.to_string(), &args).contains("Conflicting"));
    }
    assert_eq!(h.rvw(&["status", id])["threads"], json!([]));
}
