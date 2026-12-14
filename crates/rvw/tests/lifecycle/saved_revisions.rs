use super::*;

fn mcp(home: &Home) -> Agent<'_> {
    Agent {
        home,
        mcp: Some(Mcp::new(home)),
        pending: None,
    }
}

// Exercise CLI flags and a live stdio session against the same store.
fn inspect(agent: &mut Agent<'_>, id: &str, revision: Option<u32>) -> Value {
    let mut args = json!({"review_id":id});
    let cli = if let Some(n) = revision {
        args["revision"] = json!(n);
        agent
            .home
            .rvw(&["status", id, "--revision", &n.to_string()])
    } else {
        agent.home.rvw(&["status", id])
    };
    assert_eq!(agent.call("get_review", args), cli);
    cli
}

#[test]
fn saved_rules_choices_and_locations_after_later_activity_and_restart() {
    let home = Home::repo();
    home.change("first\nkeep me\nlast\n");
    home.project("review.require_blocking=true\nrepo_marker_original=1");
    home.git(&["switch", "-qc", "policy"]);
    home.project(
        r#"
        review.require_read=true
        review.blocking_paths=["repo_marker_path"]
        review.rubric={topic="repo_marker_rubric"}
        options.default.blocking="repo_marker_set"
        options.sets.repo_marker_set.options=[{id="go",label="Use A",detail="repo_marker_detail"}]
        repo_marker_unknown=2
        assistant.api_key="never_return_this"
    "#,
    );
    home.rvw(&[
        "config",
        "set",
        "review.undo_ms=0",
        "guidance.instructions=private_instructions",
    ]);
    let change = home.rvw(&[
        "config",
        "set",
        "--repo",
        ".",
        "repository.default_branch=policy",
        r#"review.blocking_paths=["local"]"#,
    ]);
    let mut agent = mcp(&home);
    let first = agent.call(
        "submit_review",
        json!({
            "repo":home.root.path().join("repo"),"head":"HEAD","base":"HEAD~1",
            "title":"First","summary":"First summary",
            "items":[{"id":"a","section":"Start","path":"f","lines":[[2,2]],"note":"First note"}]
        }),
    );
    let id = first["review_id"].as_str().unwrap();
    let thread = home.owner("comment", json!({
        "review_id":id, "revision":1, "body":"Keep this line", "anchor":{"path":"f","lines":[2,2]}
    }));
    let tid = thread["thread_id"].as_str().unwrap();
    home.owner("check_item", json!({
        "review_id":id, "revision":1, "item":"a","target":{"path":"f","lines":[[2,2]]},"read":true
    }));
    home.owner(
        "respond",
        json!({"review_id":id,"revision":1,"option":"go","note":"First answer"}),
    );
    home.rvw(&["wait", id, "--response"]);

    home.rvw(&[
        "config",
        "unset",
        "--repo",
        ".",
        "repository.default_branch",
    ]);
    home.change("added\nfirst\nkeep me\nlast\n");
    agent.call(
        "submit_revision",
        json!({
            "review_id":id,"head":"HEAD","base":null,"notes":"Moved down",
            "options":[{"id":"go","label":"Use B","detail":"Publish B."}],
            "items":[{"id":"b","path":"f","lines":[[3,3]]}]
        }),
    );
    let pending = inspect(&mut agent, id, Some(1));
    assert_eq!(pending["revision"]["response"]["note"], "First answer");
    assert_eq!(pending["review"]["latest_revision"], 2);
    assert_eq!(pending["review"]["status"], "pending");
    assert!(pending["review"]["response"].is_null());
    agent.call(
        "amend_review",
        json!({
            "review_id":id, "revision":2, "title":"New title","summary":"New summary"
        }),
    );
    home.owner(
        "comment",
        json!({"review_id":id,"revision":2,"body":"Only from two"}),
    );
    home.change("added\nfirst\nlast\n");
    home.rvw(&["revise", id, "--head", "HEAD", "--addresses", tid]);
    agent.call(
        "record_review_decision",
        json!({
            "review_id":id, "revision":3, "option":"go", "note":"Last answer"
        }),
    );
    home.rvw(&["reply", tid, "--body", "Later reply"]);
    home.rvw(&["config", "set", "review.require_read=true"]);
    home.project("review.rubric={topic='todays_rubric'}");
    home.stop();

    let latest = inspect(&mut agent, id, None);
    assert_eq!(latest, inspect(&mut agent, id, Some(3)));
    let old = inspect(&mut agent, id, Some(1));
    let middle = inspect(&mut agent, id, Some(2));
    assert_eq!(latest["review"]["status"], "responded");
    assert_eq!(latest["review"]["response"]["option"]["label"], "Use B");
    assert_eq!(latest["review"]["response"], latest["revision"]["response"]);
    assert_eq!(latest["review"]["title"], "New title");
    assert_eq!(latest["review"]["latest_revision"], 3);
    assert_eq!(old["review"], latest["review"]);
    assert_eq!(middle["review"], latest["review"]);
    assert_eq!(old["threads"].as_array().unwrap().len(), 1);
    assert_eq!(middle["threads"].as_array().unwrap().len(), 2);
    assert_eq!(middle["revision"]["notes"], "Moved down");
    assert!(middle["revision"]["base"].is_null());
    assert!(middle["revision"]["policy_notice"].is_null());
    assert_eq!(middle["revision"]["items"][0]["id"], "b");
    assert_eq!(middle["revision"]["options"][0]["detail"], "Publish B.");
    assert_eq!(middle["revision"]["response"], Value::Null);
    assert_eq!(middle["revision"]["rules"]["policy"]["require_read"], false);
    assert_eq!(
        middle["revision"]["rules"]["policy"]["require_blocking"],
        true
    );
    assert_eq!(old["threads"][0]["anchor"]["data"]["lines"], json!([2, 2]));
    assert_eq!(
        middle["threads"][0]["anchor"]["data"]["lines"],
        json!([3, 3])
    );
    assert_eq!(latest["threads"][0]["outdated"], true);

    for (n, result) in [(1, &old), (2, &middle), (3, &latest)] {
        let owner = home.owner("get_review", json!({"review_id":id,"revision":n}));
        assert_eq!(result["revision"]["revision"], n);
        for field in ["title", "summary", "notes", "warnings"] {
            assert_eq!(result["revision"][field], owner["revision"][field]);
        }
        assert_eq!(result["pin_pending"], owner["pin_pending"]);
        assert_eq!(result["threads"], owner["threads"]);
        assert_eq!(result["thread_state"], "current");
        assert_eq!(result["threads"][0]["addressed_in"], 3);
        assert_eq!(result["threads"][0]["comments"][1]["body"], "Later reply");
        assert_eq!(
            result["revision"]["response"]["note"],
            owner["response"]["note"]
        );
        assert_eq!(result["revision"]["items"][0].get("url").is_some(), n == 3);
        assert_eq!(owner["entry"]["new_activity"], true);
        let text = result.to_string();
        for private in [
            "todays_rubric",
            "private_instructions",
            "never_return_this",
            "\"checks\"",
            "\"manifest\"",
        ] {
            assert!(!text.contains(private), "{private}");
        }
    }
    let rev = &old["revision"];
    assert_eq!(rev["title"], "First");
    assert_eq!(rev["base"], first["base"]);
    assert_eq!(
        rev["policy_notice"]["paths"],
        json!([".review-master/config.toml"])
    );
    assert_eq!(rev["items"][0]["note"], "First note");
    assert_eq!(rev["items"][0]["section"], "Start");
    assert_eq!(rev["options"], json!([]));
    assert_eq!(rev["repository"]["options"], first["repository"]["options"]);
    assert_eq!(rev["response"]["revision"], 1);
    assert_eq!(rev["response"]["note"], "First answer");
    assert_eq!(
        rev["response"]["repository"]["option"],
        first["repository"]["options"][0]
    );
    assert!(rev["response"].get("option").is_none());
    let rules = &rev["rules"];
    assert_eq!(rules["policy"]["require_read"], true);
    assert_eq!(rules["policy"]["require_blocking"], false);
    assert_eq!(rules["repository"]["source"], "repository");
    assert_eq!(rules["repository"]["branch"], "refs/heads/policy");
    assert_eq!(rules["repository"]["commit"], first["head"]["commit"]);
    assert_eq!(rules["repository"]["override"], true);
    assert_eq!(rules["repository"]["original"]["branch"], "refs/heads/main");
    assert_eq!(rules["repository"]["rubric"]["topic"], "repo_marker_rubric");
    assert_eq!(
        rules["repository"]["blocking_paths"],
        json!(["repo_marker_path", "local"])
    );
    assert_eq!(
        rules["repository"]["default_options"]["blocking"],
        "repository:repo_marker_set"
    );
    assert_eq!(
        rules["differences"]["repository.default_branch"]["change_id"],
        change["id"]
    );
    assert_eq!(
        rules["differences"]["review.require_blocking"]["repository"],
        true
    );
    assert!(first["warnings"].to_string().contains("unlisted_changes"));
    assert!(!rev["warnings"].to_string().contains("unlisted_changes"));
    assert!(rev["warnings"].to_string().contains("repo_marker_original"));
    let mut unmarked = rev.clone();
    unmarked["repository"].take();
    unmarked["rules"]["repository"].take();
    unmarked["response"]["repository"].take();
    for warning in unmarked["warnings"].as_array_mut().unwrap() {
        warning["repository"].take();
    }
    assert!(!unmarked.to_string().contains("repo_marker"), "{unmarked}");
}

#[test]
fn explicit_project_defaults_keep_their_source_across_revisions() {
    let home = Home::repo();
    home.project("options.default.non_blocking='seen'");
    let first = home.rvw(&["guidelines"]);
    let receipt = home.rvw(&["submit", "--head", "HEAD"]);
    let id = receipt["review_id"].as_str().unwrap();
    home.project(
        "options.default.blocking='approve_or_reject'\nreview.blocking_paths=[]\n\
         review.require_blocking=false\nreview.require_read=false\nreview.default_mode='blocking'",
    );
    let second = home.rvw(&["guidelines"]);
    home.rvw(&["revise", id, "--head", "HEAD"]);
    home.rvw(&[
        "config",
        "set",
        "options.default.blocking=approve_or_reject",
    ]);
    home.rvw(&["revise", id, "--head", "HEAD"]);
    home.stop();

    let mut agent = mcp(&home);
    for (number, guidelines) in [(1, first), (2, second)] {
        let result = inspect(&mut agent, id, Some(number));
        let rules = &result["revision"]["rules"];
        for mode in ["blocking", "non_blocking"] {
            for place in ["policy", "repository"] {
                assert_eq!(
                    rules[place]["default_options"][mode],
                    guidelines[place]["default_options"][mode],
                    "revision {number}, {place}, {mode}"
                );
            }
        }
        assert!(rules.get("unattributed").is_none());
        let repository = &rules["repository"];
        if number == 1 {
            assert_eq!(repository["default_options"]["non_blocking"], "seen");
        } else {
            assert_eq!(
                repository["default_options"]["blocking"],
                "approve_or_reject"
            );
            assert_eq!(repository["blocking_paths"], json!([]));
            assert!(rules["policy"]["blocking_paths"].is_null());
            for key in [
                "review.require_blocking",
                "review.require_read",
                "review.default_mode",
            ] {
                assert_eq!(rules["differences"][key]["source"], "repository");
            }
        }
    }
    let latest = inspect(&mut agent, id, None);
    let rules = &latest["revision"]["rules"];
    assert_eq!(
        rules["policy"]["default_options"]["blocking"],
        "approve_or_reject"
    );
    assert_eq!(
        rules["differences"]["options.default.blocking"]["source"],
        "user"
    );
}

#[test]
fn inspection_keeps_held_answers_checks_and_drafts_private_and_claims_untouched() {
    let home = Home::repo();
    home.rvw(&["config", "set", "review.undo_ms=3600000"]);
    let receipt = home.rvw(&[
        "submit",
        "--head",
        "HEAD",
        "--items",
        r#"[{"id":"one","path":"f"}]"#,
    ]);
    let id = receipt["review_id"].as_str().unwrap();
    home.owner(
        "check_item",
        json!({"review_id":id,"revision":1,"item":"one","target":{"path":"f"},"read":true}),
    );
    let published = home.owner(
        "comment",
        json!({"review_id":id,"revision":1,"body":"Published"}),
    );
    let tid = published["thread_id"].as_str().unwrap();
    home.owner("hold_comments", json!({"review_id":id,"hold":true}));
    home.owner(
        "human_reply",
        json!({"thread_id":tid,"body":"private reply"}),
    );
    home.owner(
        "comment",
        json!({"review_id":id,"revision":1,"body":"private thread"}),
    );
    home.owner(
        "respond",
        json!({"review_id":id,"revision":1,"option":"approve","note":"private choice"}),
    );
    home.rvw(&["revise", id, "--head", "HEAD"]);
    home.rvw(&["reply", tid, "--claim"]);
    home.stop();
    let reader = home.rvw(&["--session", "observer", "status", id]);
    assert_eq!(reader["review"]["items"], json!({"read":1,"unread":0}));
    let owner = || home.owner("get_review", json!({"review_id":id,"revision":1}));
    let before = owner();
    assert_eq!(before["held_comments"], 2);
    assert!(before["checks"]["one"].is_object());
    assert_eq!(
        before["entry"]["held"]["response"]["note"],
        "private choice"
    );
    let sql = rusqlite::Connection::open(home.data().join("reviews.sqlite")).unwrap();
    let state = || -> (bool, i64, i64) {
        sql.query_row(
            "SELECT opened,(SELECT max(seq) FROM events WHERE review=r.id),expires
             FROM reviews r JOIN threads t ON r.id=t.review WHERE claimed_by='author'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    };
    let initial = state();
    let mut agent = mcp(&home);
    for revision in [Some(1), None] {
        let result = inspect(&mut agent, id, revision);
        assert_eq!(result["review"]["status"], "pending");
        assert_eq!(result["review"]["response"], Value::Null);
        assert_eq!(result["revision"].get("response"), Some(&Value::Null));
        assert_eq!(result["threads"].as_array().unwrap().len(), 1);
        assert_eq!(
            result["threads"][0]["comments"].as_array().unwrap().len(),
            1
        );
        let text = result.to_string();
        for field in ["private ", "\"checks\"", "\"carried\"", "\"held\""] {
            assert!(!text.contains(field), "{field}");
        }
    }
    assert_eq!(state(), initial);
    assert!(!initial.0);
    assert_eq!(before, owner());
    home.rvw(&["withdraw", id]);
    let unsent = inspect(&mut agent, id, Some(1));
    assert!(unsent["revision"]["response"].is_null());
    assert!(!unsent.to_string().contains("private "));
}

#[test]
fn missing_pruned_and_invalid_revisions_never_fall_back_to_latest() {
    let home = Home::repo();
    let first = home.rvw(&["submit", "--head", "HEAD"]);
    let id = first["review_id"].as_str().unwrap();
    home.rvw(&["revise", id, "--head", "HEAD"]);
    home.stop();
    // Simulate a store in which just the earlier revision is no longer retained.
    rusqlite::Connection::open(home.data().join("reviews.sqlite"))
        .unwrap()
        .execute("DELETE FROM revisions WHERE number=1", [])
        .unwrap();
    let mut agent = mcp(&home);
    for (n, code) in [
        (json!(1), "missing"),
        (json!(3), "missing"),
        (json!(0), "invalid"),
        (json!(null), "invalid"),
        (json!("1"), "invalid"),
        (json!(1.5), "invalid"),
        (json!(4294967296_i64), "invalid"),
    ] {
        let args = json!({"review_id":id,"revision":n});
        agent.start("get_review", args);
        let reply = agent.mcp.as_mut().unwrap().receive();
        assert_eq!(reply["isError"], true, "{n}");
        let error = parse(reply["content"][0]["text"].as_str().unwrap());
        assert_eq!(error["error"]["code"], code, "{n}");
        assert_eq!(
            home.refused(&["status", id, "--revision", &n.to_string()]),
            error["error"]
        );
    }
    assert_eq!(inspect(&mut agent, id, None)["revision"]["revision"], 2);

    // Reading into a JSON object first would discard the pruned revision.
    let input = home.root.path().join("status.json");
    let raw = format!(r#"{{"review_id":"{id}","revision":1,"revision":2}}"#);
    fs::write(&input, &raw).unwrap();
    let result = home
        .agent()
        .args(["status", "--input"])
        .arg(input)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("Duplicate"));
    let headers = format!(
        "Authorization: Bearer {}\r\nX-Rvw-Session: author\r\n",
        home.secret("token")
    );
    let reply = home.post("api/get_review", &headers, &raw);
    assert!(reply.starts_with("HTTP/1.1 400") && reply.contains("Duplicate"));
}

#[test]
fn status_reads_only_the_review_and_revision_that_were_requested() {
    let home = Home::repo();
    let review = home.rvw(&["submit", "--head", "HEAD"]);
    let id = review["review_id"].as_str().unwrap();
    let input = home.root.path().join("saved.json");
    let status = |fields: Value, flags: &[&str]| {
        fs::write(&input, fields.to_string()).unwrap();
        home.agent()
            .args(["status", "--input"])
            .arg(&input)
            .args(flags)
            .output()
            .unwrap()
    };
    let explicit = json!({"review_id":id,"revision":1});
    for (fields, flags) in [
        (
            json!({"review_id":id,"revision":9}),
            vec!["--revision", "1"],
        ),
        (json!({"review_id":"rv_ff","revision":1}), vec![id]),
        (explicit.clone(), vec!["--review", "rv_ff", id]),
        (
            json!({"review_id":id}),
            vec!["--revision", r#"{"$serde_json::private::RawValue":"1"}"#],
        ),
    ] {
        let result = status(fields, &flags);
        assert_eq!(result.status.code(), Some(2), "{flags:?}");
    }
    let result = status(explicit, &[id, "--review", id, "--revision", "1"]);
    assert_eq!(parse(&success(result))["revision"]["revision"], 1);
}
