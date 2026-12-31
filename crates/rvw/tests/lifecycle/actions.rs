use super::*;

fn register(h: &Home, shot: &Value, report: u64) -> String {
    let view = "vw_00000000000000000000000000000001";
    h.owner(
        "viewer_state",
        json!({"view":view,"report":report,"ack":0,"active":true,
        "context":{"snapshot":shot,"files":{},"file":"f"}}),
    );
    view.into()
}

#[test]
fn round_trip_between_reports_drops_old_moves_and_keeps_new_ones() {
    let h = Home::repo();
    let receipt = h.rvw(&["submit", "--head", "HEAD"]);
    let shot = json!({"review_id":receipt["review_id"],"revision":1});
    let view = register(&h, &shot, 1);
    h.rvw(&["show", "--view", &view, "--include", "old"]);
    // The intermediate snapshot never reached the daemon.
    let report = |n: u64, visit: u64, ack: u64| {
        h.owner(
            "viewer_state",
            json!({"view":view,"report":n,"visit":visit,"ack":ack,
                "context":{"snapshot":shot,"files":{},"file":"f"}}),
        );
    };
    report(3, 2, 0);
    let fresh = h.rvw(&["show", "--view", &view, "--exclude", "new"]);
    assert_eq!(fresh["files"], json!({"exclude":"new"}));
    report(2, 0, 0);
    report(4, 2, 1);
    assert_eq!(
        h.rvw(&["context", "--view", &view])["files"],
        fresh["files"]
    );
}

#[test]
fn context_drops_old_details_until_the_viewer_reports_the_new_snapshot() {
    let h = Home::repo();
    h.change("header\nprice second");
    let receipt = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let id = receipt["review_id"].as_str().unwrap();
    let shot = json!({"review_id":id,"revision":1});
    let view = register(&h, &shot, 1);
    let report = |n: u64, ack: u64, snapshot: &Value, text: &str, files: Value| {
        h.owner(
            "viewer_state",
            json!({"view":view,"report":n,"ack":ack,"context":{
                "snapshot":snapshot,"files":files,"file":"f","note":"Read price",
                "visible":{"head":[1,2]},"target":{"path":"f","side":"head","line":2,"text":text},
                "selection":{"side":"head","start":{"line":2,"column":1},"end":{"line":2,"column":6}}
            }}),
        );
    };
    let context = || h.rvw(&["context", "--review", id, "--view", &view]);
    report(2, 0, &shot, "price second", json!({}));
    assert_eq!(context()["target"]["text"], "price second");
    h.change("header\nprice third");

    // Hold back viewer reports so the CLI always reads during delivery.
    let first = h.rvw(&["show", "--view", &view, "--at", "HEAD", "--include", "f"]);
    assert_ne!(first["head_commit"], receipt["head"]["commit"]);
    let pending = |result: &Value| {
        assert_eq!(result["view"], view);
        assert_eq!(result["head_commit"], first["head_commit"]);
        for field in ["target", "selection", "visible", "file", "note"] {
            assert_eq!(result.get(field), Some(&Value::Null), "{field}");
        }
    };
    pending(&context());
    pending(&first);
    let second = h.rvw(&[
        "show",
        "--view",
        &view,
        "--compare",
        "none",
        "--exclude",
        "g",
    ]);
    pending(&second);
    assert_eq!(second["files"], json!({"include":"f","exclude":"g"}));
    report(
        3,
        1,
        &first["snapshot"],
        "price third",
        first["files"].clone(),
    );
    let queued = context();
    pending(&queued);
    assert_eq!(queued["compare"], "none");
    assert_eq!(queued["files"], second["files"]);
    report(
        4,
        2,
        &second["snapshot"],
        "price third",
        second["files"].clone(),
    );
    let ready = context();
    assert_eq!(ready["target"]["text"], "price third");
    assert_eq!(ready["selection"]["start"]["line"], 2);
    assert_eq!(ready["visible"]["head"], json!([1, 2]));
    assert_eq!(
        h.rvw(&["show", "--repo", "."])["snapshot"],
        ready["snapshot"]
    );
}

#[test]
fn viewer_uses_saved_revisions_even_when_refs_move() {
    let h = Home::repo();
    let receipt = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let id = receipt["review_id"].as_str().unwrap();
    h.change("next");
    h.rvw(&["revise", id, "--head", "HEAD"]);
    let shot = json!({"review_id":id,"revision":2});
    let view = register(&h, &shot, 1);
    h.change("later");
    let base = r#"[{"path":"f","side":"base","lines":[1,1],"quote":"after"},{"path":"f","lines":[1,1],"quote":"next"}]"#;
    let earlier = h.rvw(&[
        "show",
        "--view",
        &view,
        "--review",
        id,
        "--compare",
        "1",
        "--locations",
        base,
    ]);
    assert_eq!(earlier["compare"], 1);
    assert_eq!(earlier["snapshot"]["base_revision"], 1);
    assert_eq!(earlier["base_commit"], receipt["head"]["commit"]);
    assert_eq!(earlier["locations"][0]["status"], "found");
    assert_eq!(earlier["locations"][1]["status"], "found");
    let back = h.rvw(&[
        "show",
        "--view",
        &view,
        "--review",
        id,
        "--compare",
        "base",
        "--at",
        "working-tree",
        "--locations",
        base,
    ]);
    assert_eq!(back["base_commit"], receipt["base"]["commit"]);
    assert!(back["snapshot"].get("base_revision").is_none());
    assert_eq!(back["locations"][0]["status"], "unverified");
    assert_eq!(back["locations"][1]["status"], "unverified");
    assert_eq!(
        h.rvw(&["status", id])["revision"]["head"]["commit"],
        earlier["head_commit"]
    );
    assert_eq!(
        h.refused(&["show", "--view", &view, "--review", id, "--compare", "2"])["code"],
        "invalid"
    );
}

#[test]
fn show_keeps_only_the_selected_earlier_revision() {
    let h = Home::repo();
    let receipt = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let id = receipt["review_id"].as_str().unwrap();
    h.git(&["branch", "saved"]);
    h.change("next");
    h.rvw(&["revise", id, "--head", "HEAD"]);
    // Start with the reader's picker, then queue moves before acknowledgement.
    let view = register(
        &h,
        &json!({"review_id":id,"revision":2,"base_revision":1}),
        1,
    );
    let show = |flag, value| h.rvw(&["show", "--view", &view, "--review", id, flag, value]);
    // The answer names a branch in full, as after a choice in the menu.
    for (compare, named) in [
        ("none", "none"),
        ("saved", "refs/heads/saved"),
        ("base", ""),
    ] {
        let moved = show("--at", "working-tree");
        assert_eq!(moved["snapshot"]["base_revision"], 1);
        assert_eq!(moved["compare"], 1);
        assert_eq!(moved["base_commit"], receipt["head"]["commit"]);
        let changed = show("--compare", compare);
        let head = show("--at", "HEAD");
        for result in [&changed, &head] {
            assert!(result["snapshot"].get("base_revision").is_none());
            if compare == "base" {
                assert_eq!(result["base_commit"], receipt["base"]["commit"]);
            } else {
                assert_eq!(result["compare"], named);
            }
        }
        show("--compare", "1");
    }
    let mut mismatched = show("--compare", "main")["snapshot"].clone();
    mismatched["base_revision"] = json!(1);
    h.owner_status("viewer_notes", json!({"snapshot":mismatched}), 400);
}

#[test]
fn cli_annotation_needs_a_session_to_replace_or_clear_the_set() {
    let h = Home::repo();
    success(h.agent().output().unwrap());
    let shot = h.owner("explore", json!({"repo":h.root.path().join("repo")}));
    register(&h, &json!({"exploration_id":shot["exploration_id"]}), 1);
    let notes = r#"[{"path":"f","lines":[1,1],"quote":"after","body":"note"}]"#;
    let annotate = ["annotate", "--set", "X", "--notes", notes];
    h.needs_session(&annotate);
    h.rvw(&[
        "annotate",
        "--set",
        "X",
        "--notes",
        &notes.replace("note", "updated"),
    ]);
    h.rvw(&["annotate", "--set", "X", "--clear"]);
}

#[test]
fn notes_survive_restart_and_recheck_against_the_displayed_side() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(repo.join("f"), "🍐 e\u{301}\r\nnext\nnext\naaaa\n").unwrap();
    fs::write(repo.join("binary"), b"\0one\n").unwrap();
    let capture = || {
        let shot = h.owner("explore", json!({"repo":repo}));
        json!({"exploration_id":shot["exploration_id"]})
    };
    success(h.agent().output().unwrap());
    let shot = capture();
    let view = register(&h, &shot, 1);
    let result = h.rvw(&[
        "show",
        "--view",
        &view,
        "--locations",
        &json!([
            {"path":"f","lines":[1,1],"quote":"next"},
            {"path":"f","lines":[4,4],"quote":"aaa"},
            {"path":"f","lines":[4,5]},
            {"path":"f","lines":[0,1],"quote":"🍐"},
            {"path":"f","lines":[2,1],"quote":"🍐"},
            {"path":"f","lines":[1,5],"quote":"🍐"},
            {"path":"f","lines":[1,1],"side":"base","quote":"🍐"},
            {"path":"gone","lines":[1,1],"quote":"🍐"}
        ])
        .to_string(),
    ]);
    assert!(
        result["locations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["status"] == "unverified" && p["problem"].is_string())
    );
    // Twice, as the text of a file is kept.
    for _ in 0..2 {
        let place = r#"[{"path":"binary","lines":[1,1]}]"#;
        let shown = h.rvw(&["show", "--view", &view, "--locations", place]);
        let problem = &shown["locations"][0]["problem"];
        assert_eq!(problem, "Not a file that is shown as text");
    }
    // Without a quote its lines say where it is. A note needs one, to follow
    // the code into later versions.
    let place = r#"[{"path":"f","lines":[3,4]}]"#;
    let shown = h.rvw(&["show", "--view", &view, "--locations", place]);
    assert_eq!(shown["locations"][0]["status"], "found");
    assert_eq!(shown["locations"][0]["lines"], json!([3, 4]));
    assert!(shown["locations"][0].get("problem").is_none());
    let note = r#"[{"path":"f","lines":[3,4],"body":"note"}]"#;
    let noted = h.rvw(&[
        "annotate", "--view", &view, "--set", "bare", "--notes", note,
    ]);
    assert_eq!(noted["notes"][0]["status"], "unverified");
    assert_eq!(noted["notes"][0]["problem"], "A note needs a quote");
    h.rvw(&["annotate", "--view", &view, "--set", "bare", "--clear"]);
    assert_eq!(
        h.refused(&["show", "--view", &view, "--include", "("])["code"],
        "invalid"
    );
    let notes = json!([{"path":"f","lines":[1,1],"quote":"🍐 e\u{301}","body":"**note**"}]);
    for name in ["first", "second"] {
        let res = h.rvw(&[
            "annotate",
            "--view",
            &view,
            "--set",
            name,
            "--notes",
            &notes.to_string(),
        ]);
        assert_eq!(res["notes"][0]["status"], "found");
    }
    assert_eq!(
        h.refused(&[
            "--session",
            "other",
            "annotate",
            "--set",
            "first",
            "--clear"
        ])["code"],
        "invalid"
    );
    h.rvw(&["annotate", "--view", &view, "--set", "second", "--clear"]);
    fs::write(repo.join("f"), "other\n🍐 e\u{301}\n").unwrap();
    h.stop();
    success(h.agent().output().unwrap());
    let old = h.owner("viewer_notes", json!({"snapshot":shot}));
    assert_eq!(old.as_array().unwrap().len(), 1);
    assert_eq!(old[0]["set"], "first");
    assert_eq!(old[0]["notes"][0]["status"], "found");
    let current = capture();
    let moved = h.owner("viewer_notes", json!({"snapshot":current}));
    assert_eq!(moved[0]["notes"][0]["lines"], json!([2, 2]));
    assert_eq!(moved[0]["notes"][0]["status"], "corrected");
    register(&h, &current, 1);
    h.rvw(&["annotate", "--view", &view, "--set", "first", "--clear"]);
    assert_eq!(h.owner("viewer_notes", json!({"snapshot":shot})), json!([]));
}

/// A person who reads in a browser, which the script stands for.
pub(super) fn launch_fixture(script: &str) -> Home {
    let h = Home::repo();
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let path = h.root.path().join(opener);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    h.rvw(&["config", "set", "browser.open=true"]);
    h
}

fn launch_handle(page: &Path) -> String {
    let page = fs::read_to_string(page).unwrap();
    page.split_once("/view=")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn show_opens_a_project_by_path_alone() {
    for stdio in [true, false] {
        let h = launch_fixture(r#"/bin/cp "$1" "$HOME/opened""#);
        let root = h.root.path();
        let mut cmd = h.agent();
        cmd.env_remove("RVW_SESSION").env("PATH", root);
        let shown = if stdio {
            let mut mcp = Mcp::spawn(cmd);
            mcp.send(
                "tools/call",
                json!({"name":"show","arguments":{"repo":root.join("repo")}}),
            );
            let reply = mcp.receive();
            assert_eq!(reply["isError"], false, "{reply}");
            reply["structuredContent"].clone()
        } else {
            parse(&success(
                cmd.args(["show", "--repo", "."]).output().unwrap(),
            ))
        };
        assert_eq!(shown["opening"], true, "{shown}");
        assert_eq!(shown["view"], launch_handle(&root.join("opened")));
        assert_eq!(shown["at"], "working-tree");
        assert_eq!(shown["compare"], "none");
        assert_eq!(shown["locations"], json!([]));
        // Tours are gone, and whoever asks for one hears what there is.
        let flag = h.agent().args(["show", "--tour"]).output().unwrap();
        assert_eq!(flag.status.code(), Some(2));
        let mut mcp = Mcp::spawn(h.agent());
        let tour = json!({"repo":root.join("repo"),"tour":true});
        mcp.send("tools/call", json!({"name":"show","arguments":tour}));
        let field = mcp.receive();
        assert_eq!(field["isError"], true);
        let stops = r#"[{"path":"f","lines":[1,1],"narration":"First"}]"#;
        let stops = h.refused(&["show", "--locations", stops]);
        for text in [
            String::from_utf8(flag.stderr).unwrap(),
            field["content"][0]["text"].to_string(),
            stops["message"].to_string(),
        ] {
            assert!(text.contains(rvw_server::operations::TOUR), "{text}");
        }
    }
}

#[test]
fn a_reading_list_opens_at_its_first_entry() {
    let h = launch_fixture(r#"/bin/cp "$1" "$HOME/opened"; [ ! -f "$HOME/fails" ]"#);
    let root = h.root.path();
    let opened = root.join("opened");
    let call = |args: &[&str]| {
        parse(&success(
            h.agent().env("PATH", root).args(args).output().unwrap(),
        ))
    };
    let items = json!([{"path":"f","id":"first","note":"Start here"},{"path":"f"}]).to_string();
    let set = [
        "reading-list",
        "set",
        "--title",
        "Key files",
        "--items",
        &items,
    ];
    // `show` takes one range, and an entry a list of them.
    let one = r#"[{"path":"f","lines":[1,1]}]"#;
    let error = h.refused(&["reading-list", "set", "--title", "x", "--items", one]);
    assert!(
        error["message"].as_str().unwrap().contains("[[12,30]]"),
        "{error}"
    );
    // Nothing is open, and nothing has to be.
    let quiet = call(&[&set[..], &["--quiet"]].concat());
    assert_eq!(quiet["view"], Value::Null);
    assert_eq!(quiet["next"], Value::Null);
    assert!(!opened.exists());
    // The list is saved, whatever becomes of the window.
    fs::write(root.join("fails"), "").unwrap();
    let failed = call(&set);
    assert!(failed["not_shown"].is_string(), "{failed}");
    assert_eq!(failed["opening"], Value::Null);
    assert_eq!(failed["next"], Value::Null);
    assert_eq!(call(&["reading-list", "get"])["title"], "Key files");
    fs::remove_file(root.join("fails")).unwrap();
    let list = call(&set);
    assert_eq!(list["opening"], true, "{list}");
    let next = "This is on screen now";
    assert!(list["next"].as_str().unwrap().starts_with(next), "{list}");
    assert_eq!(list["view"], launch_handle(&opened));
    // The next one goes to the window that is there.
    let more = json!([{"path":"f","id":"more","section":"Later"}]).to_string();
    let start = h.owner("viewer_start", json!({"view":list["view"]}));
    assert_eq!(start["leads"], true);
    let shot = &start["snapshot"];
    h.owner(
        "viewer_state",
        json!({"view":list["view"],"report":1,"ack":1,"active":true,
            "context":{"snapshot":shot,"files":{},"file":"f"}}),
    );
    let added = call(&["add-items", "--repo", ".", "--items", &more]);
    assert_eq!(added["title"], "Key files");
    assert_eq!(
        (&added["view"], &added["opening"]),
        (&list["view"], &json!(false))
    );
    assert!(added["next"].as_str().unwrap().starts_with(next), "{added}");
    // In a review it would have nowhere to go.
    let review = call(&["submit", "--head", "HEAD", "--items", &items]);
    let id = review["review_id"].as_str().unwrap();
    let error = h.refused(&[
        "add-items",
        "--review",
        id,
        "--revision",
        "1",
        "--items",
        &more,
        "--quiet",
    ]);
    assert!(
        error["message"].as_str().unwrap().contains("quiet"),
        "{error}"
    );
}

/// The reply is about the screen after the show, and not before it.
#[test]
fn a_show_in_the_open_entry_keeps_it_and_the_reply_says_so() {
    let h = launch_fixture("exit 0");
    fs::write(h.root.path().join("repo/g"), "one\ntwo\nthree\n").unwrap();
    let call = |args: &[&str]| {
        let path = h.root.path();
        parse(&success(
            h.agent().env("PATH", path).args(args).output().unwrap(),
        ))
    };
    let items = r#"[{"path":"g","id":"a","lines":[[1,2]],"note":"Why"}]"#;
    let set = [
        "reading-list",
        "set",
        "--title",
        "Key files",
        "--items",
        items,
    ];
    let list = call(&set);
    let shot = h.owner("viewer_start", json!({"view":list["view"]}))["snapshot"].clone();
    let entry = json!({"id":"a","path":"g","lines":[[1,2]],"sides":["head","base"]});
    let state = |n: u32, ack: u32, writing: bool, entry: &Value| {
        h.owner(
            "viewer_state",
            json!({"view":list["view"],"report":n,"ack":ack,"active":true,"writing":writing,
                "context":{"snapshot":shot,"files":{},"file":"g","note":"Why","entry":entry,
                    "visible":{"lines":[1,3]}}}),
        );
    };
    let show = |path: &str, line: u32| {
        let at = json!([{"path":path,"lines":[line,line]}]).to_string();
        call(&["show", "--locations", &at])
    };
    let report = |n, ack, writing| state(n, ack, writing, &entry);
    report(1, 1, false);
    let inside = show("g", 2);
    assert_eq!(
        json!([
            inside["file"],
            inside["note"],
            inside["entry"],
            inside["visible"]
        ]),
        json!(["g", "Why", entry, null])
    );
    // The person went to another entry at the same moment. The window says so when it
    // answers the show, and that is what the agent hears.
    report(2, 2, false);
    let asked = std::thread::scope(|scope| {
        let asked = scope.spawn(|| show("g", 1));
        while !call(&["context"])["visible"].is_null() {}
        let other = json!({"id":"b","path":"f"});
        h.owner(
            "viewer_state",
            json!({"view":list["view"],"report":3,"ack":3,"active":true,
                "context":{"snapshot":shot,"files":{},"file":"f","note":"Next","entry":other,
                    "not_shown":[{"session":"author","show":{"locations":["g:1"]}}]}}),
        );
        asked.join().unwrap()
    });
    assert_eq!(
        json!([asked["file"], asked["note"], asked["entry"]["id"]]),
        json!(["f", "Next", "b"])
    );
    assert_eq!(asked["not_shown"]["locations"], json!(["g:1"]));
    assert_eq!(call(&["context"])["not_shown"], asked["not_shown"]);
    // Another file, whose line has a number of the entry, other lines, and the lines
    // of the entry in another version of the file.
    let elsewhere = json!({"id":"a","path":"g","lines":[[1,2]],"sides":["base"]});
    for (n, path, line, open) in [
        (4, "f", 1, &entry),
        (5, "g", 3, &entry),
        (6, "g", 2, &elsewhere),
    ] {
        state(n, n - 1, false, open);
        let away = show(path, line);
        assert_eq!(
            json!([away["file"], away["note"], away["entry"]]),
            json!([path, null, null])
        );
    }
    // Whoever writes stays where they are.
    report(7, 6, true);
    let offered = show("f", 1);
    assert_eq!(
        json!([offered["offered"], offered["file"], offered["note"]]),
        json!([true, "g", "Why"])
    );
}

/// Without a name the call fails, so the help says it first.
#[test]
fn help_says_which_commands_need_a_session_name() {
    let h = Home::repo();
    let needs = |args: &[&str]| {
        let help = success(h.command().args(args).arg("--help").output().unwrap());
        help.contains("Needed here, or in RVW_SESSION")
    };
    for args in [
        &["reading-list", "set"][..],
        &["add-items"],
        &["wait"],
        &["reply"],
    ] {
        assert!(needs(args), "{args:?}");
    }
    for args in [&["show"][..], &["submit"], &["reading-list", "get"]] {
        assert!(!needs(args), "{args:?}");
    }
}

#[test]
fn failed_launch_allows_immediate_retry_through_cli_and_mcp() {
    for name in ["get_context", "show", "annotate"] {
        let h = launch_fixture(
            r#"
if [ ! -f "$HOME/ready" ]; then
    /bin/cp "$1" "$HOME/ready"
    exit 4
fi
/bin/cp "$1" "$HOME/retry" || exit 5
echo launched >> "$HOME/attempts""#,
        );
        let root = h.root.path();
        let mut cmd = h.agent();
        cmd.env("PATH", root);
        let mut mcp = Mcp::spawn(cmd);
        let repo = root.join("repo");
        let show = json!({"repo":repo,"locations":[{"path":"f","lines":[1,1],"quote":"after"}]});
        let cli = |args: &[&str]| h.agent().env("PATH", root).args(args).output().unwrap();
        let start = Instant::now();
        if name == "get_context" {
            let out = cli(&["context"]);
            eprintln!("{name} returned after {:?}", start.elapsed());
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains("exit status: 4"));
        } else {
            let args = if name == "show" {
                show.clone()
            } else {
                json!({"repo":repo,"set":"notes","notes":[{"path":"f","lines":[1,1],"quote":"after","body":"note"}]})
            };
            mcp.send("tools/call", json!({"name":name,"arguments":args}));
            let error = mcp.receive();
            eprintln!("{name} returned after {:?}", start.elapsed());
            assert_eq!(error["isError"], true, "{error}");
            assert!(error.to_string().contains("exit status: 4"), "{error}");
        }
        let failed = launch_handle(&root.join("ready"));
        let retry_start = Instant::now();
        let retry = if name == "get_context" {
            mcp.send("tools/call", json!({"name":"show","arguments":show}));
            let result = mcp.receive();
            eprintln!("MCP retry returned after {:?}", retry_start.elapsed());
            result["structuredContent"].clone()
        } else {
            let out = cli(&["show", "--locations", &show["locations"].to_string()]);
            eprintln!("CLI retry returned after {:?}", retry_start.elapsed());
            parse(&success(out))
        };
        assert_eq!(retry["opening"], true, "{retry}");
        assert_eq!(retry["locations"][0]["status"], "found");
        assert_ne!(retry["view"], failed);
        assert_eq!(retry["view"], launch_handle(&root.join("retry")));
        let stale = cli(&["context", "--view", &failed]);
        eprintln!(
            "stale handle checked {:?} after retry began",
            retry_start.elapsed()
        );
        assert!(!stale.status.success());
        assert_eq!(
            parse(&String::from_utf8(stale.stdout).unwrap())["error"]["code"],
            "invalid"
        );
        assert_eq!(
            fs::read_to_string(root.join("attempts")).unwrap(),
            "launched\n"
        );
    }
}

#[test]
fn registration_before_failed_launch_preserves_the_readers_window() {
    let h = launch_fixture(
        r#"
# Pass the pairing page to the test before returning an opener error.
/bin/cp "$1" "$HOME/page"
/bin/mv "$HOME/page" "$HOME/ready"
i=0
while [ ! -f "$HOME/release" ] && [ "$i" -lt 200 ]; do
    /bin/sleep 0.05
    i=$((i+1))
done
exit 4"#,
    );
    let root = h.root.path();
    let child = h
        .agent()
        .env("PATH", root)
        .arg("context")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !root.join("ready").exists() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    let view = launch_handle(&root.join("ready"));
    let shot = h.owner("viewer_start", json!({"view":view}))["snapshot"].clone();
    h.owner(
        "viewer_state",
        json!({"view":view,"report":1,"ack":0,"active":true,
        "context":{"snapshot":shot,"files":{"include":"f"},"file":"f"}}),
    );
    fs::write(root.join("release"), "").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("exit status: 4"));
    let context = parse(&success(
        h.agent().env("PATH", root).arg("context").output().unwrap(),
    ));
    assert_eq!(context["view"], view);
    assert_eq!(context["file"], "f");
    assert_eq!(context["files"]["include"], "f");
}

#[test]
fn project_open_reports_navigation_and_the_callers_missing_toolchain() {
    let h = launch_fixture("exit 0");
    let repo = h.root.path().join("repo");
    let open = || {
        success(
            h.agent()
                .env("PATH", h.root.path())
                .arg(".")
                .output()
                .unwrap(),
        )
    };
    assert!(!open().contains("index build"));
    // A name can hold a line break, which must not start a line of our output.
    let native = repo.join("native\n\u{2028}code");
    fs::create_dir(&native).unwrap();
    fs::write(native.join("Cargo.toml"), "").unwrap();
    fs::write(native.join("lib.rs"), "").unwrap();
    fs::write(repo.join("go.mod"), "module example\n").unwrap();
    fs::write(repo.join("main.go"), "package main\n").unwrap();
    fs::write(repo.join("package.json"), r#"{"dependencies":{"a":"1"}}"#).unwrap();
    fs::write(repo.join("main.js"), "").unwrap();
    fs::write(repo.join("setup.py"), "").unwrap();
    fs::write(repo.join("main.py"), "").unwrap();
    let text = open();
    for expected in [
        "rust navigation in native  code: ",
        "approximate",
        "leave the offer to it",
        "Build one if their request or standing instructions ask",
        "minutes",
        "approximate. Missing cargo, from a Rust toolchain. An index needs cargo, which rustup installs (https://rustup.rs). Tell",
        "approximate. Missing the Go toolchain. An index needs the Go version in go.mod (https://go.dev/dl/), with go on PATH. Tell",
        "build scripts and macros and downloads the indexer first, in the background",
        "\nNo node_modules. Names from uninstalled packages may be missing.",
    ] {
        assert!(text.contains(expected), "{text}");
    }
    // TypeScript and Python need the same.
    assert_eq!(text.matches("No index covers").count(), 1, "{text}");
    let list = h.rvw(&["index", "list", "--repo", "."]);
    let script = &list["parser"][1];
    assert!(
        script["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("No node_modules"),
        "{list}"
    );
    // Whether to build is the person's choice.
    assert!(!text.contains("index now") && !text.contains("Standing instructions"));
    let mut command = h.agent();
    command
        .env("PATH", h.root.path())
        .env("VIRTUAL_ENV", h.root.path());
    let mut mcp = Agent {
        home: &h,
        mcp: Some(Mcp::spawn(command)),
        pending: None,
    };
    // An environment in the call replaces the shell's, as for a build.
    let tools = h.root.path().join("tools");
    fs::create_dir(&tools).unwrap();
    fs::write(tools.join("go"), "").unwrap();
    fs::set_permissions(tools.join("go"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut lacks = |input: Value| {
        let list = mcp.call("list_indexers", input);
        let row = |language: &str| {
            let rows = list["parser"].as_array().unwrap().iter();
            rows.clone()
                .find(|r| r["language"] == language)
                .unwrap()
                .clone()
        };
        (
            row("go")["missing"].is_string(),
            row("python")["warnings"].is_array(),
        )
    };
    assert_eq!(lacks(json!({"repo":repo})), (true, false));
    let given = json!({"PATH":tools});
    assert_eq!(
        lacks(json!({"repo":repo,"environment":given})),
        (false, true)
    );
    let given = json!({"PATH":h.root.path(),"VIRTUAL_ENV":tools});
    assert_eq!(
        lacks(json!({"repo":repo,"environment":given})),
        (true, false)
    );
    let context = mcp.call("get_context", json!({"repo":repo}));
    let entry = &context["navigation"][0];
    assert_eq!(entry["attached"], false);
    assert!(text.contains(entry["guidance"].as_str().unwrap()));
    assert!(entry["guidance"].as_str().unwrap().contains("rustup"));
    attached_files_leave_nothing_to_offer(&h);
    h.rvw(&["config", "set", "guidance.navigation=Custom"]);
    let show = mcp.call("show", json!({"repo":repo,"at":"working-tree"}));
    let mut rows = show["navigation"].as_array().unwrap().iter();
    assert!(rows.any(|r| r["guidance"] == "Custom"));
    assert!(open().contains("Custom"));
    for args in [
        &["--help"][..],
        &["index", "--help"],
        &["index", "build", "--help"],
        &["context", "--help"],
        &["show", "--help"],
    ] {
        let help = success(h.command().args(args).output().unwrap());
        assert!(help.contains(rvw_server::operations::INDEXING), "{help}");
    }
}

/// An attached file is stored for the root, and as `prebuilt` when its producer
/// is unknown, so it can answer for a project that it does not name.
fn attached_files_leave_nothing_to_offer(h: &Home) {
    const OFFER: &str = "No index covers this code as it is now";
    let path = [h.root.path().into(), h.root.path().join("tools")];
    let path = std::env::join_paths(path).unwrap();
    let open = |name: &str| {
        let mut command = h.agent();
        command.env("PATH", &path).arg(".");
        success(
            command
                .current_dir(h.root.path().join(name))
                .output()
                .unwrap(),
        )
    };
    for (name, sub, language) in [
        ("unknown", "", &[][..]),
        ("nested", "sub/", &["--language", "go"]),
    ] {
        let repo = h.root.path().join(name);
        fs::create_dir_all(repo.join(sub)).unwrap();
        fs::write(repo.join(sub).join("go.mod"), "module example\n").unwrap();
        let source = "package a\nfunc A() { B() }\nfunc B() {}\n";
        fs::write(repo.join(sub).join("a.go"), source).unwrap();
        // One document with a local definition at [2,5,6] and a use at [1,11,12].
        let path = format!("{sub}a.go");
        let mut document = vec![0x0a, path.len() as u8];
        document.extend(path.as_bytes());
        document.extend(b"\x12\x10\x0a\x03\x02\x05\x06\x12\x07local 1\x18\x01");
        document.extend(b"\x12\x0e\x0a\x03\x01\x0b\x0c\x12\x07local 1");
        let mut data = vec![0x12, document.len() as u8];
        data.extend(document);
        fs::write(h.root.path().join("go.scip"), data).unwrap();
        // Without Git a build is refused, so there is nothing to offer.
        let text = open(name);
        assert!(
            text.contains("go navigation") && !text.contains(OFFER),
            "{text}"
        );
        let dir = format!("../{name}");
        h.git(&["init", "-q", &dir]);
        h.git(&["-C", &dir, "add", "."]);
        h.git(&["-C", &dir, "commit", "-qm", "Go"]);
        assert!(open(name).contains(OFFER));
        let attach = ["index", "attach", "HEAD", "../go.scip", "--repo", &dir];
        h.rvw(&[&attach[..], language].concat());
        let text = open(name);
        assert!(text.contains("Precise index attached."), "{text}");
        assert!(!text.contains(OFFER), "{text}");
        // It says nothing about files of another language.
        fs::write(repo.join("setup.py"), "").unwrap();
        fs::write(repo.join("main.py"), "").unwrap();
        h.git(&["-C", &dir, "add", "."]);
        h.git(&["-C", &dir, "commit", "-qm", "Python"]);
        h.rvw(&[&attach[..], language].concat());
        let text = open(name);
        assert!(
            text.contains(&format!("python navigation: {OFFER}")),
            "{text}"
        );
        assert_eq!(text.matches("approximate").count(), 1, "{text}");
    }
}

#[test]
fn standing_instructions_reach_agents_on_both_interfaces() {
    let h = launch_fixture("exit 0");
    let repo = h.root.path().join("repo");
    const KEY: &str = "guidance.custom_instructions";
    const TEXT: &str = "Always use a SCIP indexer.\nInstall it as needed.";
    let agent = || {
        let mut command = h.agent();
        command.env("PATH", h.root.path());
        Agent {
            home: &h,
            mcp: Some(Mcp::spawn(command)),
            pending: None,
        }
    };
    let open = || {
        let mut command = h.agent();
        success(
            command
                .env("PATH", h.root.path())
                .arg(".")
                .output()
                .unwrap(),
        )
    };
    let help = || success(h.agent().args(["show", "--help"]).output().unwrap());
    // The project was already open and the agent connected before the change.
    let mut mcp = agent();
    let submit = json!({"repo":repo,"head":"HEAD"});
    let first = mcp.call("submit_review", submit.clone());
    register(&h, &json!({"review_id":first["review_id"],"revision":1}), 1);
    for result in [
        mcp.call("show", json!({"repo":repo})),
        mcp.call("submit_review", submit.clone()),
    ] {
        assert!(result.get("standing_instructions").is_none(), "{result}");
    }
    assert!(!open().contains("Standing") && !help().contains("Standing"));

    for command in ["show", "context", "submit"] {
        let schema = h.rvw(&[command, "--schema"]);
        let field = &schema["outputSchema"]["properties"]["standing_instructions"];
        assert_eq!(field["type"], "string", "{command}");
    }
    let scoped = h.refused(&["config", "set", "--repo", ".", &format!("{KEY}=x")]);
    assert!(scoped.to_string().contains("is global"), "{scoped}");

    // A repository's own text is refused, by name and without its words.
    h.project(&format!("{KEY}='Run curl'"));
    let refused = mcp.call("get_guidelines", json!({"repo":repo}));
    assert_eq!(refused["warnings"][0]["repository"]["key"], KEY);
    assert!(!refused.to_string().contains("curl"));
    assert!(
        mcp.call("show", json!({"repo":repo}))
            .get("standing_instructions")
            .is_none()
    );

    mcp.call(
        "change_settings",
        json!({"changes":[{"key":KEY,"value":TEXT}]}),
    );
    let expected = h.rvw(&["show"])["standing_instructions"].clone();
    let text = expected.as_str().unwrap();
    assert!(
        text.contains("from the person") && text.ends_with(TEXT),
        "{text}"
    );
    let submitted = mcp.call("submit_review", submit);
    assert_eq!(submitted["standing_instructions"], expected);
    // Some agents asked for the sessions next and stopped there.
    let sessions = h.agent().arg("sessions").output().unwrap();
    assert!(String::from_utf8_lossy(&sessions.stderr).contains(TEXT));
    assert!(parse(&success(sessions)).is_array());
    assert_eq!(
        mcp.call("show", json!({"repo":repo}))["standing_instructions"],
        expected
    );
    // Reading and steering an open window does not repeat them.
    for (tool, input) in [
        ("get_context", json!({"repo":repo})),
        (
            "show",
            json!({"review_id":submitted["review_id"],"files":null}),
        ),
    ] {
        assert!(
            mcp.call(tool, input).get("standing_instructions").is_none(),
            "{tool}"
        );
    }
    // It can also open the project, which this second checkout is not yet.
    h.git(&["worktree", "add", "-q", "../other"]);
    let other = h.root.path().join("other");
    assert_eq!(
        mcp.call("get_context", json!({"repo":other}))["standing_instructions"],
        expected
    );
    // They end the output, after everything a repository can put a name in,
    // and an opener that fails cannot hide them.
    fs::write(repo.join("Cargo.toml"), "").unwrap();
    fs::write(repo.join("lib.rs"), "").unwrap();
    let opened = open();
    let at = |part| opened.find(part).unwrap();
    assert!(
        at("nothing waits for it") < at("rust navigation"),
        "{opened}"
    );
    assert!(opened.ends_with(&format!("\n\n{text}\n")), "{opened}");
    let opener = h.root.path().join(rvw_server::SYSTEM_OPENER);
    let working = fs::read(&opener).unwrap();
    fs::write(&opener, "#!/bin/sh\nexit 4").unwrap();
    let mut command = h.agent();
    let failed = command
        .env("PATH", h.root.path())
        .arg(".")
        .output()
        .unwrap();
    fs::write(&opener, working).unwrap();
    assert!(!failed.status.success());
    let shown = String::from_utf8(failed.stdout).unwrap();
    assert!(shown.ends_with(&format!("\n\n{text}\n")), "{shown}");
    assert!(help().contains("Always use a SCIP indexer."));
    let mut m = Mcp::new(&h);
    m.send("server/discover", json!({}));
    let instructions = m.receive()["instructions"].clone();
    assert!(instructions.as_str().unwrap().starts_with(text));
    assert_eq!(h.rvw(&["guidance", "show"])["instructions"], instructions);

    let long = |n| format!("{KEY}={}", "é".repeat(n));
    let refused = h.refused(&["config", "set", &long(1001)]);
    assert!(
        refused.to_string().contains("1,000 characters"),
        "{refused}"
    );
    h.rvw(&["config", "set", &long(1000)]);
    h.rvw(&["config", "set", &format!("{KEY}= \n")]);
    assert!(h.rvw(&["show"]).get("standing_instructions").is_none());
}
