use super::*;

impl Home {
    fn unnamed(&self, args: &[&str]) -> Value {
        let out = self
            .agent()
            .env_remove("RVW_SESSION")
            .args(args)
            .output()
            .unwrap();
        parse(&success(out))
    }
}

/// Both interfaces say the same, each with its own calls.
pub(super) fn same_but_for_calls(mcp: &mut Value, cli: &mut Value, id: &Value) {
    let text = |reply: &mut Value| reply.as_object_mut().unwrap().remove("next");
    match (text(mcp), text(cli)) {
        (Some(mcp), Some(cli)) => {
            let wait = format!("rvw wait {}", id.as_str().unwrap());
            assert!(mcp.as_str().unwrap().contains("wait_for_feedback"));
            assert!(cli.as_str().unwrap().contains(&wait));
        }
        (mcp, cli) => assert_eq!(mcp, cli),
    }
    assert_eq!(mcp, cli);
}

#[test]
fn an_unnamed_blocking_submission_gives_the_call_that_waits() {
    let h = Home::repo();
    let receipt = h.unnamed(&["submit", "--head", "HEAD", "--mode", "blocking"]);
    let id = receipt["review_id"].as_str().unwrap();
    let session = format!("--session={}", receipt["session"].as_str().unwrap());
    let next = receipt["next"].as_str().unwrap();
    let wait: Vec<_> = next.split('`').nth(1).unwrap().split(' ').collect();
    assert_eq!(wait, ["rvw", "wait", id, &session]);

    let comment = json!({"review_id":id,"revision":1,"body":"Why?"});
    let thread = h.owner("comment", comment)["thread_id"].clone();
    let feedback = h.unnamed(&wait[1..]);
    assert_eq!(feedback["events"][0]["thread"]["id"], thread);
    let status = h.unnamed(&["status", id, &session]);
    assert_eq!(status["next"], format!("{next} Open discussions: 1."));
    // Whoever only reads the review is not the one the reader answers.
    assert!(h.unnamed(&["status", id]).get("next").is_none());
    let other = h.unnamed(&["status", id, "--session=other"]);
    assert!(other.get("next").is_none());

    // Only the session with the claim can say that this addresses the thread.
    let thread = thread.as_str().unwrap();
    h.rvw(&["reply", thread, "--claim"]);
    h.needs_session(&["amend", id, "--revision", "1", "--title", "Changed"]);
    h.needs_session(&["revise", id, "--head", "HEAD", "--addresses", thread]);

    h.rvw(&["decide", id, "--revision", "2", "--option", "approve"]);
    let status = h.unnamed(&["status", id, &session]);
    assert!(status.get("next").is_none());
}

#[test]
fn an_mcp_reply_gives_the_tool_call_and_only_when_an_answer_is_awaited() {
    let h = Home::repo();
    let mut command = h.agent();
    command.env_remove("RVW_SESSION");
    let mut mcp = Agent {
        home: &h,
        mcp: Some(Mcp::spawn(command)),
        pending: None,
    };
    let mut submission =
        json!({"repo":h.root.path().join("repo"),"head":"HEAD","mode":"blocking","caller":"lead"});
    let receipt = mcp.call("submit_review", submission.clone());
    let call = receipt["next"].as_str().unwrap().split('`').nth(1).unwrap();
    assert_eq!(
        parse(call.strip_prefix("wait_for_feedback ").unwrap()),
        json!({"reviews":[receipt["review_id"]],"caller":"lead"})
    );
    submission["mode"] = json!("non_blocking");
    assert!(mcp.call("submit_review", submission).get("next").is_none());
}

#[test]
fn an_mcp_wait_names_the_session_that_submitted() {
    let h = Home::repo();
    let mut command = h.agent();
    command.env_remove("RVW_SESSION");
    let mut mcp = Agent {
        home: &h,
        mcp: Some(Mcp::spawn(command)),
        pending: None,
    };
    let repo = h.root.path().join("repo");
    let submission = json!({"repo":repo,"head":"HEAD","mode":"blocking","session":"lead"});
    let receipt = mcp.call("submit_review", submission);
    let id = &receipt["review_id"];
    let status = json!({"review_id":id,"caller":"lead"});
    assert_eq!(mcp.call("get_review", status)["next"], receipt["next"]);
    let reader = mcp.call("get_review", json!({"review_id":id}));
    assert!(reader.get("next").is_none());

    // The agent's own comment is not news to it. The reader's is.
    let own = json!({"review_id":id,"revision":1,"body":"Note","caller":"lead"});
    mcp.call("start_thread", own);
    let comment = json!({"review_id":id,"revision":1,"body":"Why?"});
    let thread = h.owner("comment", comment)["thread_id"].clone();
    let call = receipt["next"].as_str().unwrap().split('`').nth(1).unwrap();
    let args = parse(call.strip_prefix("wait_for_feedback ").unwrap());
    let feedback = mcp.call("wait_for_feedback", args);
    assert_eq!(feedback["events"].as_array().unwrap().len(), 1);
    assert_eq!(feedback["events"][0]["thread"]["id"], thread);

    let amend = json!({"review_id":id,"revision":1,"title":"Changed"});
    let amended = mcp.call("amend_review", amend);
    assert!(amended["next"].as_str().unwrap().contains(call));
    assert_eq!(amended["session"], "lead");

    // This connection's name is fixed, and it refuses a wait as anyone else.
    mcp.mcp = Some(Mcp::new(&h));
    let amend = json!({"review_id":id,"revision":1,"title":"Again"});
    let amended = mcp.call("amend_review", amend);
    assert_eq!(amended["session"], "author");
    let call = amended["next"].as_str().unwrap().split('`').nth(1).unwrap();
    let args = parse(call.strip_prefix("wait_for_feedback ").unwrap());
    assert_eq!(args["caller"], "author");
    mcp.call("wait_for_feedback", args);
}

#[test]
fn an_agent_that_amends_anothers_review_goes_on_under_its_own_name() {
    let h = Home::repo();
    let receipt = h.rvw(&["submit", "--head", "HEAD", "--mode", "blocking"]);
    let id = receipt["review_id"].as_str().unwrap();
    for args in [
        &["amend", id, "--revision", "1", "--title", "Changed"][..],
        &["revise", id, "--head", "HEAD"],
    ] {
        let reply = h.unnamed(&[args, &["--session=bob"]].concat());
        assert_eq!(reply["session"], "bob");
        let wait = format!("`rvw wait {id} --session=bob`");
        assert!(reply["next"].as_str().unwrap().contains(&wait), "{reply}");
    }
}

#[test]
fn a_review_given_as_the_gates_commit_is_pointed_to_its_flag() {
    let h = Home::repo();
    let out = h
        .agent()
        .args(["gate", "rv_1", "--commit", "HEAD"])
        .output();
    let out = out.unwrap();
    assert_eq!(out.status.code(), Some(2));
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("--review names the review"), "{said}");
}

#[test]
fn an_unnamed_key_only_finds_an_exact_repeat() {
    let h = Home::repo();
    let submit = ["submit", "--head", "HEAD", "--key", "main"];
    let first = h.unnamed(&submit);
    assert_eq!(h.unnamed(&submit), first);
    let sub = h.root.path().join("repo/sub");
    fs::create_dir(&sub).unwrap();
    let mut below = h.agent();
    below.env_remove("RVW_SESSION").current_dir(sub);
    let again = below.args(submit).output().unwrap();
    assert_eq!(parse(&success(again)), first);
    let list = r#"[{"path":"f","note":"Read this"}]"#;
    let changed = h.unnamed(&[&submit[..], &["--items", list]].concat());
    assert_ne!(changed["review_id"], first["review_id"]);

    let other = h.root.path().join("other");
    h.git(&["clone", "-q", ".", other.to_str().unwrap()]);
    let elsewhere = h
        .agent()
        .env_remove("RVW_SESSION")
        .current_dir(other)
        .args(submit)
        .output()
        .unwrap();
    let elsewhere = parse(&success(elsewhere));
    assert_ne!(elsewhere["review_id"], first["review_id"]);
}

#[test]
fn help_says_which_mode_waits_for_an_answer() {
    let h = Home::repo();
    let help = success(h.agent().args(["submit", "--help"]).output().unwrap());
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(help.contains("blocking: the reader will answer"), "{help}");
}

#[test]
fn json_in_place_of_a_file_name_is_explained() {
    let h = Home::repo();
    let out = h
        .agent()
        .args(["submit", "--input", r#"{"head":"HEAD"}"#])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let message = String::from_utf8(out.stderr).unwrap();
    assert!(
        message.contains("--input takes a file name, or -"),
        "{message}"
    );
}

#[test]
fn the_reason_is_kept_apart_from_the_text_it_comes_with() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    for mcp in [None, Some(Mcp::spawn(h.agent()))] {
        let mut agent = Agent {
            home: &h,
            mcp,
            pending: None,
        };
        // Four spaces make this a block of code. Without them it is HTML and shows nothing.
        let code = "    <div>before</div>";
        let file = json!({"repo":repo,"head":"HEAD","why":"Lost receipts","summary":code});
        let id = agent.call("submit_review", file)["review_id"].clone();
        let mut check = |change: Value, why: &str, summary: &str| {
            let mut amend = json!({"review_id":id,"revision":1});
            amend
                .as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            agent.call("amend_review", amend);
            let saved = agent.call("get_review", json!({"review_id":id}))["revision"].take();
            assert_eq!([&saved["why"], &saved["summary"]], [why, summary]);
        };
        // The same reason sent again is not a second one, and needs no summary.
        let titled = json!({"title":"Receipts","why":"Lost receipts"});
        check(titled, "Lost receipts", code);
        check(json!({"summary":"Saved"}), "Lost receipts", "Saved");
        check(json!({"why":"Late receipts"}), "Late receipts", "Saved");

        let fix = json!({"review_id":id,"head":"HEAD","why":"Still late","notes":code});
        agent.call("submit_revision", fix);
        let saved = agent.call("get_review", json!({"review_id":id}))["revision"].take();
        assert_eq!(
            ["why", "summary", "notes_why", "notes"].map(|field| saved[field].as_str().unwrap()),
            ["Late receipts", "Saved", "Still late", code]
        );

        // Each reason is corrected by its own name, and the reply shows both.
        for (change, reasons) in [
            (json!({"notes_why":"Slow"}), ["Late receipts", "Slow"]),
            (json!({"why":"No receipts"}), ["No receipts", "Slow"]),
        ] {
            let mut amend = change;
            amend["review_id"] = id.clone();
            amend["revision"] = json!(2);
            let reply = agent.call("amend_review", amend);
            assert_eq!([&reply["why"], &reply["notes_why"]], reasons);
            let saved = agent.call("get_review", json!({"review_id":id}))["revision"].take();
            assert_eq!([&saved["why"], &saved["notes_why"]], reasons);
        }
        // An event calls each reason what the review calls it.
        let wait = json!({"reviews":[id],"until":"any"});
        let events = agent.call("wait_for_feedback", wait)["events"].take();
        let events = events.as_array().unwrap();
        let reasons: Vec<_> = events[events.len() - 3..]
            .iter()
            .map(|e| (e["type"].as_str().unwrap(), &e["why"], &e["notes_why"]))
            .collect();
        assert_eq!(
            reasons,
            [
                ("revision.added", &Value::Null, &json!("Still late")),
                ("review.amended", &Value::Null, &json!("Slow")),
                ("review.amended", &json!("No receipts"), &Value::Null),
            ]
        );
    }
}

#[test]
fn a_command_ends_with_the_call_that_waits() {
    let h = Home::repo();
    let run = |args: &[&str]| {
        let out = h.agent().args(args).output().unwrap();
        let said = String::from_utf8(out.stderr.clone()).unwrap();
        (parse(&success(out)), said)
    };
    let (receipt, said) = run(&["submit", "--head", "HEAD", "--mode", "blocking"]);
    assert_eq!(said.trim_end(), receipt["next"].as_str().unwrap());
    let id = receipt["review_id"].as_str().unwrap();
    for args in [
        &["amend", id, "--revision", "1", "--title", "Changed"][..],
        &["revise", id, "--head", "HEAD"],
    ] {
        assert_eq!(run(args).1, said);
    }
    let informed = ["submit", "--head", "HEAD", "--mode", "non_blocking"];
    assert_eq!(run(&informed).1, "");
}

#[test]
fn the_first_revision_has_no_reason_of_its_own() {
    let h = Home::repo();
    let receipt = h.rvw(&["submit", "--head", "HEAD", "--why", "Lost receipts"]);
    let id = receipt["review_id"].as_str().unwrap();
    let error = h.refused(&["amend", id, "--revision", "1", "--notes-why", "Slow"]);
    assert_eq!(error["code"], "invalid");
    assert!(error["message"].as_str().unwrap().contains("as why"));
}

fn closed() -> std::io::PipeWriter {
    std::io::pipe().unwrap().1
}

/// A script that retries on failure would otherwise save a second review.
#[test]
fn a_lost_reply_does_not_make_a_saved_change_a_failure() {
    let h = Home::repo();
    let submit = ["submit", "--head", "HEAD", "--mode", "blocking"];
    let out = h.agent().args(submit).stderr(closed()).output().unwrap();
    let id = parse(&success(out))["review_id"].clone();
    let out = h.agent().args(submit).stdout(closed()).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("reply could not be written"), "{said}");
    assert_eq!(h.rvw(&["list"])["reviews"].as_array().unwrap().len(), 2);

    // Nothing was done here but to read, or to refuse. A hook takes the gate's
    // status for its answer.
    let id = id.as_str().unwrap();
    h.rvw(&["withdraw", "rv_2"]);
    h.rvw(&["decide", id, "--revision", "1", "--option", "approve"]);
    let answer = ["--revision", "1", "--option", "approve"];
    let gate = [&["gate", "HEAD", "--review", id][..], &answer].concat();
    assert_eq!(h.rvw(&gate)["allowed"], true);
    for args in [
        &gate[..],
        &["status", id],
        &["status", "rv_99"],
        &["wait", id, "--until", "any"],
        &["list"],
        &["amend", id, "--revision", "2", "--title", "Changed"],
        &["install", "--dry-run"],
    ] {
        let out = h.agent().args(args).stdout(closed()).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(!said.contains("succeeded"), "{args:?}: {said}");
        assert!(said.contains("writ"), "{args:?}: {said}");
        let mut unheard = h.agent();
        unheard.args(args).stdout(closed()).stderr(closed());
        assert_eq!(unheard.status().unwrap().code(), Some(2), "{args:?}");
    }
}

/// These did their work, and what they had to say about it is gone.
#[test]
fn a_command_that_opens_or_installs_says_that_its_output_was_lost() {
    let h = Home::repo();
    for name in ["open", "xdg-open"] {
        let opener = h.root.path().join(name);
        fs::write(&opener, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::create_dir(h.root.path().join(".codex")).unwrap();
    h.rvw(&["config", "set", "browser.open=true"]);
    let paths = std::env::var_os("PATH").unwrap();
    let paths = [h.root.path().to_owned()]
        .into_iter()
        .chain(std::env::split_paths(&paths));
    let paths = std::env::join_paths(paths).unwrap();
    for command in [".", "open", "install", "uninstall"] {
        let out = h
            .agent()
            .env("PATH", &paths)
            .arg(command)
            .stdout(closed())
            .output()
            .unwrap();
        assert!(out.status.success(), "{command}: {out:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        let lost = "output could not be written";
        assert_eq!(said.matches(lost).count(), 1, "{command}: {said}");
    }
}

#[test]
fn flags_over_the_request_limit_are_refused_as_a_file_is() {
    let h = Home::repo();
    // JSON writes each of these characters as six.
    let text = "\u{1}".repeat(125_000);
    let out = h
        .agent()
        .args(["submit", "--head", "HEAD", "--title", &text])
        .args(["--summary", &text, "--agent", &text])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "rvw: Input exceeds 2 MiB\n"
    );
}
