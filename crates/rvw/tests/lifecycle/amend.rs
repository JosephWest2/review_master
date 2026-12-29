use super::*;

/// One file submits a review and amends it. Whatever an amendment cannot
/// change has to match the review, or the call is refused and changes nothing.
#[test]
fn a_submission_file_amends_and_what_differs_is_refused() {
    let h = Home::repo();
    let file = h.root.path().join("review.json");
    let submission = json!({"repo":".","base":"HEAD~1","head":"main","compare":"direct","mode":"blocking",
        "agent":"Writer","session":"author","title":"Order","summary":"Short",
        "options":[{"id":"ok","label":"Merge"}],"items":[{"id":"start","path":"f","lines":[[1,1]],"note":"Short"}]});
    let save = |input: &Value| fs::write(&file, input.to_string()).unwrap();
    let path = file.to_str().unwrap();
    save(&submission);
    let receipt = h.rvw(&["submit", "--input", path]);
    let id = receipt["review_id"].as_str().unwrap();
    let amend = ["amend", id, "--revision", "1", "--input", path];

    let mut longer = submission.clone();
    longer["items"][0]["note"] = json!("The old code\n\n- did **this**");
    longer["key"] = json!("longer");
    save(&longer);
    let amended = h.rvw(&amend);
    assert_eq!(amended["items"][0]["note"], longer["items"][0]["note"]);
    assert_eq!(amended["options"], receipt["options"]);
    // The file's session names the caller, as it does on submit.
    let mut unnamed = h.command();
    success(
        unnamed
            .current_dir(h.root.path().join("repo"))
            .env("PATH", std::env::var_os("PATH").unwrap())
            .args(amend)
            .output()
            .unwrap(),
    );

    let mut mcp = Mcp::new(&h);
    for (field, value) in [
        ("head", json!("HEAD~1")),
        ("base", json!("HEAD")),
        ("base", Value::Null),
        ("compare", json!("merge_base")),
        ("agent", json!("Someone")),
        ("session", json!("other")),
        ("follows", json!(id)),
        ("options", json!([{"id":"ok","label":"Release"}])),
        ("repo", json!(h.root.path().join("elsewhere"))),
    ] {
        let mut wrong = submission.clone();
        wrong["repo"] = json!(h.root.path().join("repo"));
        wrong["title"] = json!("Changed");
        wrong["review_id"] = json!(id);
        wrong["revision"] = json!(1);
        wrong[field] = value;
        fs::create_dir_all(h.root.path().join("elsewhere")).unwrap();
        save(&wrong);
        let error = h.refused(&["amend", "--input", path]);
        assert_eq!(error["code"], "invalid", "{field}: {error}");
        mcp.send(
            "tools/call",
            json!({"name":"amend_review","arguments":wrong}),
        );
        assert_eq!(mcp.receive()["isError"], true, "{field}");
    }

    // The branch now means other code than the review shows. A keyed retry
    // still returns its first result.
    h.change("newer");
    save(&longer);
    assert_eq!(h.rvw(&amend), amended);
    longer["key"] = json!("moved");
    longer["title"] = json!("Changed");
    save(&longer);
    let error = h.refused(&amend);
    assert!(error["message"].as_str().unwrap().contains("head main"));
    assert_eq!(h.rvw(&["status", id])["revision"]["title"], "Order");
    longer.as_object_mut().unwrap().remove("head");
    longer.as_object_mut().unwrap().remove("base");
    save(&longer);
    assert_eq!(h.rvw(&amend)["items"], amended["items"]);
}

/// Files the snapshot leaves out count by name, and a check that captures
/// the working tree saves none of it.
#[test]
fn a_worktree_check_sees_skipped_names_and_saves_nothing() {
    let h = Home::repo();
    h.rvw(&["config", "set", "git.untracked=0"]);
    let file = |name: &str| h.root.path().join("repo").join(name);
    fs::write(file("one"), "a").unwrap();
    fs::write(file("f"), "submitted").unwrap();
    let id = h.rvw(&["submit", "--head", "WORKTREE"])["review_id"].clone();
    let id = id.as_str().unwrap();
    let amend = [
        "amend",
        id,
        "--revision",
        "1",
        "--title",
        "New",
        "--head",
        "WORKTREE",
    ];
    let saved = || {
        let mut names: Vec<_> = fs::read_dir(h.data().join("objects"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|name| !name.to_str().unwrap().starts_with("verified-"))
            .collect();
        names.sort();
        names
    };
    let before = saved();
    assert!(!before.is_empty());
    let refused = || {
        let error = h.refused(&amend);
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("head WORKTREE is not the code"), "{error}");
        assert_eq!(saved(), before);
    };
    fs::write(file("f"), "edited").unwrap();
    refused();
    fs::write(file("f"), "submitted").unwrap();
    h.rvw(&amend);
    fs::rename(file("one"), file("two")).unwrap();
    refused();
}

/// A field that no option has is refused instead of dropped. A keyed call from
/// before that still returns its first result.
#[test]
fn an_option_with_an_unknown_field_is_refused() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let plain =
        json!({"repo":repo,"head":"HEAD","key":"first","options":[{"id":"ok","label":"Merge"}]});
    let mut extra = plain.clone();
    extra["options"][0]["color"] = json!("green");
    let file = h.root.path().join("review.json");
    let path = file.to_str().unwrap();
    let save = |input: &Value| fs::write(&file, input.to_string()).unwrap();
    save(&plain);
    let first = h.rvw(&["submit", "--input", path]);
    save(&extra);
    assert_eq!(h.rvw(&["submit", "--input", path]), first);

    let mut mcp = Mcp::new(&h);
    let id = &first["review_id"];
    extra.as_object_mut().unwrap().remove("key");
    for (command, tool, target) in [
        ("submit", "submit_review", json!({})),
        ("revise", "submit_revision", json!({"review_id":id})),
        (
            "amend",
            "amend_review",
            json!({"review_id":id,"revision":1}),
        ),
    ] {
        let mut input = extra.clone();
        if command == "revise" {
            input.as_object_mut().unwrap().remove("repo");
        }
        for (name, value) in target.as_object().unwrap() {
            input[name] = value.clone();
        }
        save(&input);
        let error = h.refused(&[command, "--input", path]);
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(r#""color" in option "ok""#), "{error}");
        mcp.send("tools/call", json!({"name":tool,"arguments":input}));
        let result = mcp.receive();
        assert_eq!(result["isError"], true, "{result}");
        assert!(result.to_string().contains("in option"), "{result}");
    }
    for (option, problem) in [
        (json!({"id":"ok","title":"Merge"}), "Option 2 has no label"),
        (json!({"label":"Merge"}), "Option 2 has no id"),
        (
            json!({"id":"ok","label":5}),
            "Option 2 needs a string as its label",
        ),
    ] {
        let good = json!({"id":"no","label":"Wait","detail":null});
        save(&json!({"head":"HEAD","options":[good, option]}));
        let error = h.refused(&["submit", "--input", path]);
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(problem), "{error}");
    }
    let list = h.rvw(&["list", "--repo", repo.to_str().unwrap()]);
    assert_eq!(list["reviews"].as_array().unwrap().len(), 1);
}

/// A commit and a working tree list the files they skip in different orders.
#[test]
fn skipped_names_compare_in_any_order() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    // Only in the index, because macOS has no files with such names.
    let mut blob = Command::new("git");
    blob.current_dir(&repo).args(["rev-parse", ":f"]);
    let blob = success(blob.output().unwrap());
    let mut index = Command::new("git")
        .current_dir(&repo)
        .args(["update-index", "-z", "--index-info"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = index.stdin.take().unwrap();
    for name in [&b"b\xff"[..], b"a/c\xff"] {
        write!(input, "100644 {} 0\t", blob.trim()).unwrap();
        input.write_all(&[name, b"\0"].concat()).unwrap();
    }
    drop(input);
    assert!(index.wait().unwrap().success());
    h.git(&["commit", "-qm", "names"]);
    let receipt = h.rvw(&["submit", "--head", "HEAD"]);
    assert_eq!(receipt["head"]["omitted_count"], 2, "{receipt}");
    let id = receipt["review_id"].as_str().unwrap();
    let amend = ["amend", id, "--revision", "1", "--title", "New"];
    h.rvw(&[&amend[..], &["--head", "WORKTREE"]].concat());
}

#[test]
fn an_older_revision_and_an_unknown_item_field_are_named() {
    let h = Home::repo();
    let id = h.rvw(&["submit", "--head", "HEAD"])["review_id"].clone();
    let id = id.as_str().unwrap();
    h.rvw(&["revise", id, "--head", "HEAD"]);
    let error = h.refused(&["amend", id, "--revision", "1", "--title", "Changed"]);
    let message = "Revision 1 is not the latest. The latest is revision 2.";
    assert_eq!(error, json!({"code":"conflict","message":message}));
    let start = ["thread", "start", "--review", id, "--revision", "1"];
    let error = h.refused(&[&start[..], &["--body", "Why?"]].concat());
    assert_eq!(error, json!({"code":"conflict","message":message}));
    let items = r#"[{"path":"f","title":"Start"}]"#;
    let error = h.refused(&["amend", id, "--revision", "2", "--items", items]);
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(r#"Unknown field "title""#), "{error}");
    assert!(
        message.contains("note, lines, base_lines, section"),
        "{error}"
    );
}

#[test]
fn a_refused_field_is_named_with_what_is_accepted() {
    let h = Home::repo();
    let mut mcp = Mcp::new(&h);
    for (fields, message) in [
        (
            json!({"reviews":["rv_1"],"since":1}),
            r#"Unknown field "since" for wait_for_feedback"#,
        ),
        (
            json!({"reviews":["rv_1"],"until":"answer"}),
            "Invalid until for wait_for_feedback. Expected one of any, actionable, response, push.",
        ),
    ] {
        mcp.send(
            "tools/call",
            json!({"name":"wait_for_feedback","arguments":fields}),
        );
        let reply = mcp.receive();
        let error = parse(reply["content"][0]["text"].as_str().unwrap())["error"].clone();
        assert_eq!(error, json!({"code":"invalid","message":message}));
    }
}

/// The same head contents on another history compare against another base.
#[test]
fn an_amendment_resolves_the_comparison_as_a_submission_does() {
    let h = Home::repo();
    h.git(&["checkout", "-qb", "topic"]);
    h.change("topic");
    h.git(&["checkout", "-q", "main"]);
    h.change("other");
    let mut input = json!({"repo":".","base":"main","head":"topic"});
    let file = h.root.path().join("review.json");
    fs::write(&file, input.to_string()).unwrap();
    let path = file.to_str().unwrap();
    let id = h.rvw(&["submit", "--input", path])["review_id"].clone();
    let id = id.as_str().unwrap();
    let amend = ["amend", id, "--revision", "1", "--input", path];
    input["title"] = json!("Order");
    fs::write(&file, input.to_string()).unwrap();
    h.rvw(&amend);
    h.change("topic");
    h.git(&["branch", "-f", "topic", "main"]);
    for args in [
        &amend[..],
        &[
            "amend",
            id,
            "--revision",
            "1",
            "--title",
            "New",
            "--head",
            "topic",
        ],
    ] {
        let error = h.refused(args);
        assert!(error["message"].as_str().unwrap().contains("comparison"));
    }
}

#[test]
fn a_flag_and_the_file_have_to_agree() {
    let h = Home::repo();
    let other = h.root.path().join("other");
    fs::create_dir(&other).unwrap();
    let file = h.root.path().join("review.json");
    let path = file.to_str().unwrap();
    let id = h.rvw(&["submit", "--head", "HEAD", "--title", "Order"])["review_id"].clone();
    let id = id.as_str().unwrap();
    let amend = ["amend", id, "--revision", "1", "--input", path];
    // Each flag is right for the review, and the file is not.
    for (field, flag, value) in [
        ("repo", ".", json!(other)),
        ("head", "HEAD", json!("HEAD~1")),
        ("base", "null", json!("HEAD~1")),
        ("agent", "author", json!("Someone")),
        ("title", "New", json!("Other")),
        ("summary", "New", json!("Other")),
        ("items", "[]", json!([{"path":"f"}])),
    ] {
        fs::write(&file, json!({field:value}).to_string()).unwrap();
        let name = format!("--{field}");
        let flags = [&amend[..], &[&name, flag]].concat();
        let output = h.agent().args(&flags).output().unwrap();
        assert!(!output.status.success(), "{field}");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(&format!("Conflicting {field}")), "{text}");
    }
    fs::write(&file, json!({"repo":other}).to_string()).unwrap();
    let output = h
        .agent()
        .args(["withdraw", id, "--repo", ".", "--input", path])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let repo = h.root.path().join("repo");
    fs::write(&file, json!({"repo":repo,"title":"New"}).to_string()).unwrap();
    h.rvw(&[&amend[..], &["--repo", ".", "--title", "New"]].concat());
}

#[test]
fn repo_is_checked_alike_wherever_a_review_or_thread_is_named() {
    let h = Home::repo();
    let id = h.rvw(&["submit", "--head", "HEAD"])["review_id"].clone();
    let id = id.as_str().unwrap();
    let thread = h.rvw(&[
        "thread",
        "start",
        "--review",
        id,
        "--revision",
        "1",
        "--body",
        "Why?",
    ]);
    let thread = thread["thread_id"].as_str().unwrap();
    let other = h.root.path().join("other");
    fs::create_dir(&other).unwrap();
    let other = other.to_str().unwrap();
    let items = r#"[{"path":"f"}]"#;
    let commands: [&[&str]; 11] = [
        &["status", id],
        &["wait", id, "--until", "any"],
        &["context", "--review", id],
        &["show", "--review", id],
        &["annotate", "--review", id, "--set", "s", "--clear"],
        &[
            "add-items",
            "--review",
            id,
            "--revision",
            "1",
            "--items",
            items,
        ],
        &[
            "thread",
            "start",
            "--review",
            id,
            "--revision",
            "1",
            "--body",
            "More",
        ],
        &["reply", thread, "--body", "Because"],
        &["amend", id, "--revision", "1", "--title", "New"],
        &["revise", id, "--head", "HEAD"],
        &["decide", id, "--revision", "2", "--option", "approve"],
    ];
    for command in commands.into_iter().chain([&["withdraw", id][..]]) {
        let error = h.refused(&[command, &["--repo", other]].concat());
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(" belongs to "), "{command:?}: {message}");
    }
    let sql = rusqlite::Connection::open(h.data().join("reviews.sqlite")).unwrap();
    let known: String = sql
        .query_row("SELECT group_concat(name) FROM scopes", [], |r| r.get(0))
        .unwrap();
    assert!(!known.contains("other"), "{known}");
    // The right repository changes nothing about the call. Windows need a reader.
    for command in commands {
        if !matches!(command[0], "context" | "show" | "annotate") {
            h.rvw(&[command, &["--repo", "."]].concat());
        }
    }
}

#[test]
fn help_shows_how_to_write_an_item() {
    let h = Home::new();
    for command in ["submit", "revise", "amend"] {
        let help = success(h.command().args([command, "--help"]).output().unwrap());
        for text in [
            "note: For a reader",
            "lines: ",
            "base_lines: ",
            "in backticks",
            "what could go wrong",
        ] {
            assert!(help.contains(text), "{command}: {text}");
        }
    }
}

/// The last of two equal fields would silently win.
#[test]
fn a_repeated_field_is_refused_and_named_wherever_json_is_given() {
    let h = Home::repo();
    let id = h.rvw(&["submit", "--head", "HEAD"])["review_id"].clone();
    let id = id.as_str().unwrap();
    let before = h.rvw(&["status", id]);
    let items = r#"[{"path":"f","path":"g"}]"#;
    let options = r#"[{"id":"ok","label":"Yes","label":"No"}]"#;
    let [list, whole] = ["items.json", "whole.json"].map(|name| h.root.path().join(name));
    fs::write(&list, items).unwrap();
    fs::write(&whole, format!(r#"{{"head":"HEAD","items":{items}}}"#)).unwrap();
    let [list, whole] = [&list, &whole].map(|path| path.to_str().unwrap());
    let amend = ["amend", id, "--revision", "1", "--items"];
    let submit = ["submit", "--head", "HEAD"];
    for (args, field) in [
        ([&amend[..], &[items]].concat(), "path"),
        ([&amend[..], &[list]].concat(), "path"),
        ([&submit[..], &["--items", items]].concat(), "path"),
        ([&submit[..], &["--options", options]].concat(), "label"),
        (vec!["submit", "--input", whole], "path"),
    ] {
        let out = h.agent().args(&args).output().unwrap();
        let text = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
        let refusal = format!("Duplicate field \"{field}\"");
        assert!(!out.status.success(), "{args:?}");
        assert!(text.replace('\\', "").contains(&refusal), "{args:?} {text}");
    }
    assert_eq!(h.rvw(&["status", id]), before);
}

/// A refusal gives the start of a name back, and no credential.
#[test]
fn a_refusal_shortens_the_name_of_a_field() {
    let h = Home::repo();
    h.rvw(&["list", "--all"]);
    let token = h.secret("token");
    let headers = format!("Authorization: Bearer {token}\r\nX-Rvw-Session: author\r\n");
    let long = "n".repeat(300_000);
    let short = format!("{}\\\"…", "n".repeat(20));
    let repo = json!(h.root.path().join("repo"));
    for (operation, body) in [
        ("list_reviews", format!(r#"{{"{long}":1,"{long}":2}}"#)),
        ("list_reviews", format!(r#"{{"{long}":1}}"#)),
        (
            "submit_review",
            format!(r#"{{"repo":{repo},"head":"HEAD","items":[{{"path":"f","{long}":1}}]}}"#),
        ),
        (
            "submit_review",
            format!(
                r#"{{"repo":{repo},"head":"HEAD","options":[{{"id":"{long}","label":"b","{long}":1}}]}}"#
            ),
        ),
    ] {
        let reply = h.post(&format!("api/{operation}"), &headers, &body);
        assert!(reply.len() < 1000, "{}", reply.len());
        assert!(reply.contains(&short), "{reply}");
        assert!(!reply.contains(&"n".repeat(21)), "{reply}");
    }
    let argument = h.agent().args(["submit", &long[..64]]).output().unwrap();
    let said = String::from_utf8_lossy(&argument.stderr);
    assert!(said.contains(&format!("'{}…'", "n".repeat(20))), "{said}");
    // A file needs its option.
    let file = h.agent().args(["submit", "review.json"]).output().unwrap();
    let said = String::from_utf8_lossy(&file.stderr);
    assert!(said.contains("--input <file>"), "{said}");
    let other = h.agent().args(["stop", "x.json"]).output().unwrap();
    let said = String::from_utf8_lossy(&other.stderr);
    assert!(
        said.contains("x.json") && !said.contains("--input"),
        "{said}"
    );
    // Nor does a value that does not fit come back whole.
    for (operation, field) in [
        ("submit_review", json!({"options":long})),
        (
            "submit_review",
            json!({"items":[{"path":"f","lines":long}]}),
        ),
        ("show", json!({"locations":[long]})),
        ("show", json!({"locations":[{&long:1}]})),
        ("build_index", json!({"project":long})),
    ] {
        let mut body = json!({"repo":h.root.path().join("repo")});
        if operation == "submit_review" {
            body["head"] = json!("HEAD");
        }
        body.as_object_mut()
            .unwrap()
            .extend(field.as_object().unwrap().clone());
        let reply = h.post(&format!("api/{operation}"), &headers, &body.to_string());
        assert!(reply.len() < 1000, "{operation} {}", reply.len());
        let cut = |mark| reply.contains(&format!("{}{mark}…", "n".repeat(20)));
        assert!(cut("\\\"") || cut("`"), "{reply}");
        assert!(!reply.contains(&"n".repeat(21)), "{reply}");
    }
    let twice = format!(r#"{{"{token}":1,"{token}":2}}"#);
    let reply = h.post("api/list_reviews", &headers, &twice);
    assert!(
        !reply.contains(&token[..8]) && reply.contains("credential"),
        "{reply}"
    );
}

/// Only a Git filter could tell whether the file changed, and it is not run.
#[test]
fn an_agent_learns_which_files_may_have_changed() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let refused = |args: &[&str]| {
        let out = h.agent().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
    };
    h.git(&["config", "filter.nb.clean", "sed s/OUT.*//"]);
    fs::write(repo.join(".gitattributes"), "*.nb filter=nb\n").unwrap();
    fs::write(repo.join("a.nb"), "limit = 1\nOUT xxxx\n").unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "notebook"]);
    h.project("review.blocking_paths=['a.nb']");
    fs::write(repo.join("a.nb"), "limit = 9\nOUT xxxx\n").unwrap();
    let submit = ["submit", "--head", "WORKTREE", "--base", "HEAD"];
    let error = refused(&submit);
    assert!(
        error.contains("no changes between snapshots. But these files may have changed")
            && error.contains("a.nb"),
        "{error}"
    );

    fs::write(repo.join("f"), "another").unwrap();
    let receipt = h.rvw(&[&submit[..], &["--mode", "non_blocking"]].concat());
    assert_eq!(receipt["mode"], "blocking");
    let codes = receipt["warnings"].as_array().unwrap();
    let warning = codes.iter().find(|w| w["code"] == "maybe_changed").unwrap();
    assert_eq!(warning["paths"], json!(["a.nb"]));
    assert!(warning["message"].as_str().unwrap().contains("git add"));
    let id = receipt["review_id"].as_str().unwrap();
    let status = h.rvw(&["status", id]);
    assert_eq!(status["revision"]["head"]["maybe_changed"], json!(["a.nb"]));
    // Nor is the working tree known to be what the revision holds.
    let amend = ["amend", id, "--revision", "1", "--title", "New", "--head"];
    let error = refused(&[&amend[..], &["WORKTREE"]].concat());
    assert!(error.contains("may not be the code"), "{error}");
}
