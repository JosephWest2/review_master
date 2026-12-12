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
    for compare in ["none", "saved", "base"] {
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
                assert_eq!(result["compare"], compare);
            }
        }
        show("--compare", "1");
    }
    let mut mismatched = show("--compare", "main")["snapshot"].clone();
    mismatched["base_revision"] = json!(1);
    h.owner_status("viewer_notes", json!({"snapshot":mismatched}), 400);
}

#[test]
fn notes_survive_restart_and_recheck_against_the_displayed_side() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(repo.join("f"), "🍐 e\u{301}\r\nnext\nnext\naaaa\n").unwrap();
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
            {"path":"f","lines":[1,1]},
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
            .all(|p| p["status"] == "unverified")
    );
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
