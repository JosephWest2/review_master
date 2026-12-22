use super::*;
use std::os::unix::fs::symlink;

#[test]
fn cookie_headers_on_both_browser_landings() {
    let home = Home::repo();
    home.rvw(&["submit", "--head", "HEAD"]);
    let address = home.connect().1;
    let cookie = format!("Cookie: local={}\r\n", "x".repeat(19 * 1024));
    for path in ["/", "/pair"] {
        let result = get(address, path, &address.to_string(), &cookie);
        assert!(result.starts_with("HTTP/1.1 200"));
        assert!(!result.contains("local="));
    }
}

#[test]
fn viewer_reads_only_saved_files_for_a_paired_owner() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(h.root.path().join("outside"), "other contents").unwrap();
    symlink("../outside", repo.join("file_link")).unwrap();
    symlink("..", repo.join("directory_link")).unwrap();
    let path = "🍐 雪\t\\file\n.rs";
    fs::write(repo.join(path), "fn pear() {}\r\n// next").unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    fs::remove_file(repo.join(path)).unwrap();
    symlink("../outside", repo.join(path)).unwrap();
    fs::write(repo.join("new"), "later").unwrap();
    let request = |p: &str| json!({"review_id":receipt["review_id"],"revision":1,"path":p});
    let browser = h.pair();
    let address = h.connect().1;
    let origin = format!("Origin: http://{address}\r\n");
    let auth = format!("X-Rvw-Browser: {browser}\r\n");
    let headers = format!("{origin}{auth}");
    let post = |p: &str, headers: &str| h.post("owner/file_rows", headers, &request(p).to_string());
    for refused in [
        "../outside",
        "dir/../../outside",
        "file_link",
        "directory_link/outside",
        ".git/config",
        "new",
        h.root.path().join("outside").to_str().unwrap(),
    ] {
        let result = post(refused, &headers);
        assert!(result.starts_with("HTTP/1.1 400"), "{refused}");
        assert!(!result.contains("other contents"));
    }
    for name in ["file_tree", "file_rows", "markdown", "navigation"] {
        let route = format!("/owner/{name}");
        assert!(get(address, &route, &address.to_string(), &headers).starts_with("HTTP/1.1 405"));
        for missing in [&origin, &auth] {
            assert!(
                h.post(&route[1..], missing, "{}")
                    .starts_with("HTTP/1.1 401")
            );
        }
    }
    let page = h.owner("file_rows", request(path));
    assert_eq!(page["comparison"], false);
    assert_eq!(page["total"], 2);
    assert_eq!(page["path"], path);
    assert_eq!(page["rows"][0]["head"]["text"], "fn pear() {}");
    assert_eq!(page["rows"][0]["head"]["ending"], "\r\n");
    assert_eq!(
        page["rows"][0]["head"]["tokens"][0],
        json!([1, 2, "keyword"])
    );
    assert_eq!(page["rows"][1]["head"]["ending"], "");
    assert_eq!(page["rows"][1]["changed"], false);
    assert!(page["rows"][0]["base"].is_null());
    assert!(post(path, &headers).starts_with("HTTP/1.1 200"));
    h.rvw(&["sessions", "revoke", "all"]);
    assert!(post(path, &headers).starts_with("HTTP/1.1 401"));
}

#[test]
fn javascript_bindings_in_rows_and_markdown() {
    let h = Home::repo();
    let source = r#"class X { [require("key")](require) { return require("val"); } } require("next");
{ using console = open(); console.log(); } console.log();
{ await using require = open(); require("in"); } require("out");
function log(out = console) { out.log(1); } console.log(2);
export { console, require } from "tools"; console.log(require("x"));"#;
    let extensions = ["js", "jsx", "ts", "tsx"];
    for ext in extensions {
        fs::write(h.root.path().join(format!("repo/sample.{ext}")), source).unwrap();
    }
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    for ext in extensions {
        let page = h.owner(
            "file_rows",
            json!({"review_id":receipt["review_id"],"revision":1,"path":format!("sample.{ext}")}),
        );
        let doc = h.owner(
            "markdown",
            json!({"text":format!("~~~{ext}\n{source}\n~~~")}),
        );
        let parameter = if matches!(ext, "ts" | "tsx") {
            "variable.parameter"
        } else {
            "variable"
        };
        // In source order, for each occurrence of require, console and out.
        let global = "variable.builtin";
        let loader = "function.builtin";
        let expected: [&[&str]; 5] = [
            &[loader, parameter, "function", loader],
            &["variable", "variable", global],
            &["variable", "function", loader],
            &[parameter, global, "variable", global],
            &["variable", "variable", global, loader],
        ];
        for (i, (line, want)) in source.lines().zip(expected).enumerate() {
            let tokens = &page["rows"][i]["head"]["tokens"];
            assert_eq!(tokens, &doc["events"][0]["tokens"][i], "{ext} {line}");
            let classes: Vec<_> = tokens
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|token| {
                    let start = token[0].as_u64().unwrap() as usize - 1;
                    let end = token[1].as_u64().unwrap() as usize;
                    matches!(&line[start..end], "require" | "console" | "out")
                        .then(|| token[2].as_str().unwrap())
                })
                .collect();
            assert_eq!(classes, want, "{ext} {line}");
        }
    }
}

#[test]
fn rendered_markdown_keeps_original_source_available() {
    let h = Home::repo();
    let source = "~~~python\rdef x():\r\n    pass\n~~~\r# 梨 🍐\n\n[link](guide.md) <img src=x>";
    fs::write(h.root.path().join("repo/notes.md"), source).unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    let doc = h.owner("markdown", json!({"text":source}));
    assert_eq!(doc["events"][0]["lines"], json!([1, 4]));
    let page = h.owner(
        "file_rows",
        json!({"review_id": receipt["review_id"], "revision":1, "path":"notes.md"}),
    );
    let mut copy = String::new();
    for row in page["rows"].as_array().unwrap() {
        copy.push_str(row["head"]["text"].as_str().unwrap());
        copy.push_str(row["head"]["ending"].as_str().unwrap());
    }
    assert_eq!(copy, source);
    let mut input =
        json!({"review_id":receipt["review_id"],"revision":1,"path":"notes.md","side":"head"});
    fs::write(h.root.path().join("repo/notes.md"), "later").unwrap();
    assert_eq!(h.owner("markdown", input.clone()), doc);
    input["side"] = json!("base");
    h.owner_status("markdown", input.clone(), 400);
    input["base_revision"] = json!(1);
    assert_eq!(h.owner("markdown", input), doc);
}

#[test]
fn markdown_uses_the_selected_side_and_respects_row_omissions() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let before = "# Before\r\n\nSame\n";
    let after = "# After\n\nSame\n";
    fs::write(repo.join("changed.md"), before).unwrap();
    fs::write(repo.join("gone.md"), "# Gone").unwrap();
    fs::write(repo.join("old.md"), "# Renamed").unwrap();
    fs::write(repo.join("binary.md"), b"\0omitted").unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "before"]);
    fs::write(repo.join("changed.md"), after).unwrap();
    fs::remove_file(repo.join("gone.md")).unwrap();
    fs::rename(repo.join("old.md"), repo.join("new.md")).unwrap();
    fs::write(repo.join("binary.md"), "# head alone").unwrap();
    fs::write(repo.join("invalid.md"), b"# \xff").unwrap();
    fs::write(repo.join("large.md"), vec![b'a'; (1 << 20) + 1]).unwrap();
    fs::write(repo.join("empty.md"), "").unwrap();
    symlink("changed.md", repo.join("link.md")).unwrap();
    h.rvw(&["list"]);
    let shot = h.owner("explore", json!({"path":repo,"compare":"HEAD"}));
    let input = |path: &str, side: &str| json!({"exploration_id":shot["exploration_id"],"path":path,"side":side});
    fs::write(repo.join("changed.md"), "later").unwrap();
    for (path, side, text) in [
        ("changed.md", "head", after),
        ("changed.md", "base", before),
        ("gone.md", "base", "# Gone"),
        ("new.md", "base", "# Renamed"),
        ("old.md", "head", "# Renamed"),
        ("empty.md", "head", ""),
    ] {
        assert_eq!(
            h.owner("markdown", input(path, side)),
            h.owner("markdown", json!({"text":text}))
        );
    }
    for path in [
        "gone.md",
        "invalid.md",
        "binary.md",
        "large.md",
        "link.md",
        "missing.md",
    ] {
        h.owner_status("markdown", input(path, "head"), 400);
    }
}

#[test]
fn word_marks_follow_the_split_alignment_across_page_boundaries() {
    let h = Home::repo();
    let path = h.root.path().join("repo/example.rs");
    fs::write(&path, "fn first() {}\nlet fruit = 2;\nlet café = 3;\n").unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "before"]);
    fs::write(
        &path,
        "fn first() {}\nlet pears = 4;\nlet café = 30;\nextra();\n",
    )
    .unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE", "--base", "HEAD"]);
    let row = |layout: &str, offset: usize| {
        let page = h.owner(
            "file_rows",
            json!({
                "review_id":receipt["review_id"],"revision":1,"path":"example.rs",
                "layout":layout,"offset":offset,"limit":1,"changes_only":true
            }),
        );
        page["rows"][0].clone()
    };
    let first = row("split", 1);
    assert_eq!(first["base"]["words"], json!([[5, 9], [13, 13]]));
    assert_eq!(first["head"]["words"], first["base"]["words"]);
    assert_eq!(row("unified", 1)["base"], first["base"]);
    assert_eq!(row("unified", 3)["head"], first["head"]);
    // Each one-row page inside the deletion points to the same head line.
    assert_eq!(row("unified", 1)["head_anchor"], 2);
    assert_eq!(row("unified", 2)["head_anchor"], 2);
    assert!(first.get("head_anchor").is_none());
    assert_eq!(row("unified", 2)["base"]["words"], json!([[12, 12]]));
    assert_eq!(row("unified", 4)["head"]["words"], json!([[12, 13]]));
    for (layout, offset) in [("split", 0), ("unified", 5), ("split", 3)] {
        assert!(row(layout, offset)["head"].get("words").is_none());
    }
}

#[test]
fn a_header_paints_as_c_until_its_grammar_is_decided() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let cpp = |name: &str| format!("namespace {name} {{ template<class T> class B {{}}; }}\n");
    for (path, text) in [
        ("cpp.h", cpp("a")),
        ("open.h", "struct A { int f() const; };\n".into()),
        ("one.h", cpp("one")),
        ("one.c", cpp("one")),
        ("two.h", cpp("two")),
        ("two.c", cpp("two")),
    ] {
        fs::write(repo.join(path), text).unwrap();
    }
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    let rows = |path: &str, settle: bool| {
        let page = h.owner(
            "file_rows",
            json!({"review_id":receipt["review_id"],"revision":1,"path":path,"settle":settle}),
        );
        let head = &page["head"];
        let tokens = page["rows"][0]["head"]["tokens"].clone();
        (head["language"].clone(), head["settling"].clone(), tokens)
    };
    let keyword = json!([1, 9, "keyword"]);
    let (language, settling, tokens) = rows("cpp.h", false);
    assert_eq!(
        (language, settling, tokens[0].clone()),
        (json!("cpp"), Value::Null, keyword)
    );
    // A header that needs the whole decision paints as C until it is settled.
    let (language, settling, painted) = rows("open.h", false);
    assert_eq!((language, settling), (json!("c"), json!(true)));
    let (language, settling, settled) = rows("open.h", true);
    assert_eq!((language, settling), (json!("cpp"), Value::Null));
    assert_ne!(painted, settled);
    assert_eq!(rows("open.h", false), (json!("cpp"), Value::Null, settled));
    // The same blob as a header and as a C file is coloured for each.
    for order in [["one.h", "one.c"], ["two.c", "two.h"]] {
        for path in order {
            let (language, _, tokens) = rows(path, false);
            let cpp = path.ends_with(".h");
            assert_eq!(language, json!(if cpp { "cpp" } else { "c" }), "{path}");
            assert_eq!(
                tokens[0] == json!([1, 9, "keyword"]),
                cpp,
                "{path} {tokens}"
            );
        }
    }
}

#[test]
fn pages_match_both_sides_and_explorer_even_outside_the_list() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let old = (1..=20000)
        .map(|i| format!("row {i}\n"))
        .collect::<String>();
    fs::write(repo.join("lines"), &old).unwrap();
    fs::write(repo.join("deleted"), "gone").unwrap();
    fs::write(repo.join("old.rs"), "fn pear() {}").unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "before"]);
    fs::write(
        repo.join("lines"),
        old.replace("row 17770\n", "new\nextra\n"),
    )
    .unwrap();
    fs::remove_file(repo.join("deleted")).unwrap();
    fs::rename(repo.join("old.rs"), repo.join("new.py")).unwrap();
    fs::write(repo.join("binary"), b"\0file").unwrap();
    fs::write(repo.join("huge"), vec![b'a'; (2 << 20) + 1]).unwrap();
    h.git(&["add", "-A"]);
    h.git(&["commit", "-qm", "after"]);
    let receipt = h.rvw(&[
        "submit",
        "--head",
        "HEAD",
        "--base",
        "HEAD~1",
        "--items",
        r#"[{"path":"lines","id":"focus","priority":"high"}]"#,
    ]);
    let id = &receipt["review_id"];
    let mut request = json!({"review_id":id,"revision":1});
    let tree = h.owner("file_tree", request.clone());
    let files = tree["files"].as_array().unwrap();
    assert_eq!(files.len(), 6);
    assert_eq!(files[0]["status"], "Added");
    assert_eq!(files[1]["status"], "Deleted");
    assert_eq!(files[2]["status"], Value::Null);
    assert_eq!(files[4]["items"], json!(["focus"]));
    assert_eq!(files[5]["status"], "Renamed");
    assert_eq!(files[5]["previous"], "old.rs");
    let filtered=h.owner("file_tree",json!({"review_id":id,"revision":1,"changed_only":true,"include":"old|lines|binary|^f$","exclude":"binary","limit":1}));
    assert_eq!(filtered["total"], 2);
    assert_eq!(filtered["unfiltered_total"], files.len());
    assert_eq!(filtered["next"], 1);
    assert_eq!(filtered["files"][0]["path"], "lines");
    let page = |p: &str| h.owner("file_rows", json!({"review_id":id,"revision":1,"path":p}));
    let rename = page("old.rs");
    assert_eq!(rename["path"], "new.py");
    assert_eq!(rename["base"]["language"], "rust");
    assert_eq!(rename["head"]["language"], "python");
    assert_ne!(
        rename["rows"][0]["base"]["tokens"],
        rename["rows"][0]["head"]["tokens"]
    );
    assert_eq!(page("deleted")["rows"][0]["base"]["text"], "gone");
    assert_eq!(page("f")["rows"][0]["changed"], false);
    for (path, notice) in [("binary", "Binary"), ("huge", "Large")] {
        let p = page(path);
        assert_eq!(p["notices"], json!([notice]));
        assert_eq!(p["rows"], json!([]));
        assert!(p["after"]["size"].as_u64().unwrap() > 0);
    }
    request["path"] = json!("lines");
    request["marks"] = json!(true);
    request["limit"] = json!(2);
    request["offset"] = json!(0);
    request["lines"] = json!([[17770, 17772]]);
    request["base_lines"] = json!([[17770, 17770]]);
    let rows = |req: &Value| h.owner("file_rows", req.clone());
    let first = rows(&request);
    assert_eq!(first["next"], 2);
    assert_eq!(first["total"], 20002);
    assert_eq!(
        first["marks"],
        json!({"changes":[[17769,17771]],"head":[[17770,17772]],"base":[[17769,17769]]})
    );
    request.as_object_mut().unwrap().remove("offset");
    for (layout, head_offset, total) in [("unified", 17770, 9), ("split", 17769, 8)] {
        request["layout"] = json!(layout);
        request["base_lines"] = json!([[17770, 17770]]);
        request["changes_only"] = json!(false);
        let base = rows(&request);
        assert_eq!(base["offset"], 17769);
        assert_eq!(base["rows"][0]["base"]["selected"], true);
        assert_eq!(base["rows"][0]["base"]["text"], "row 17770");
        request["base_lines"] = json!([]);
        let head = rows(&request);
        assert_eq!(head["offset"], head_offset);
        assert_eq!(head["rows"][0]["head"]["text"], "new");
        assert_eq!(head["rows"][1]["head"]["text"], "extra");
        request["changes_only"] = json!(true);
        assert_eq!(rows(&request)["total"], total);
    }
    request["base_revision"] = Value::Null;
    assert_eq!(rows(&request)["total"], 20001);
    request["base_revision"] = json!(1);
    assert_eq!(rows(&request)["total"], 0);
}

#[test]
#[ignore = "Run in release mode to measure first-screen service over loopback"]
fn first_screen() {
    let h = Home::repo();
    let path = h.root.path().join("repo/stock.rs");
    let source=(0..1000).map(|i|format!("// Stock at {i}\npub fn stock_{i}(a: u32, b: u32) -> u32 {{\n    let n = a.min(b);\n    n\n}}\n")).collect::<String>();
    fs::write(&path, &source).unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "stock"]);
    fs::write(&path, source.replacen("a.min(b)", "b.min(a)", 1)).unwrap();
    h.git(&["commit", "-qam", "update"]);
    let receipt = h.rvw(&["submit", "--base", "HEAD~1", "--head", "HEAD"]);
    let req=json!({"review_id":receipt["review_id"],"revision":1,"path":"stock.rs","marks":true,"limit":80}).to_string();
    let headers = format!(
        "Origin: http://{}\r\nX-Rvw-Browser: {}\r\n",
        h.connect().1,
        h.pair()
    );
    let measure = || {
        let start = Instant::now();
        let reply = h.post("owner/file_rows", &headers, &req);
        let elapsed = start.elapsed();
        let page = parse(reply.split_once("\r\n\r\n").unwrap().1);
        assert_eq!(page["head"]["lines"], 5000);
        assert_eq!(page["rows"].as_array().unwrap().len(), 80);
        assert_eq!(page["rows"][0]["head"]["tokens"][0][2], "comment");
        elapsed
    };
    let cold = measure();
    let mut warm = [(); 11].map(|_| measure());
    warm.sort();
    println!(
        "5,000 lines, 80 rows, cold {cold:?}, cached median {:?}",
        warm[5]
    );
}

#[test]
fn exploration_reads_are_immutable_and_comments_follow_their_quotes() {
    let h = Home::repo();
    let root = h.root.path().join("repo");
    let file = root.join("new.txt");
    fs::write(&file, "alpha\n梨 slice\nbeta\n").unwrap();
    h.rvw(&["list"]);
    let opened = h.owner("explore", json!({"path":file,"line":2,"compare":"HEAD"}));
    let id = &opened["exploration_id"];
    let shot = json!({"exploration_id":id});
    let get = || h.owner("get_exploration", shot.clone());
    let first = get();
    assert_eq!(first["target"], json!({"path":"new.txt","lines":[[2,2]]}));
    assert!(first.get("entry").is_none());
    assert!(
        first["revision"]["payload"]["head"]
            .get("manifest")
            .is_none()
    );
    assert_eq!(h.owner("inbox", json!({}))["queue"], json!([]));
    assert!(!root.join(".git/refs/review-master").exists());
    fs::write(&file, "prefix\nalpha\n梨 slice\nbeta\n").unwrap();
    let count = || fs::read_dir(h.data().join("explorations")).unwrap().count();
    let n = count();
    assert_eq!(get(), first);
    let page = h.owner("file_rows", json!({"exploration_id":id,"path":"new.txt"}));
    assert_eq!(page["rows"][1]["head"]["text"], "梨 slice");
    assert_eq!(count(), n);
    h.owner("comment",json!({"exploration_id":id,"anchor":{"path":"new.txt","side":"head","lines":[2,2],"columns":[1,1]},"body":"Fruit"}));
    let listed = h.rvw(&["list", "--open-threads"]);
    let thread = &listed["threads"][0];
    assert!(thread["review"].is_null());
    assert_eq!(thread["original"]["quote"], "梨");
    assert_eq!(
        thread["original"]["data"]["content_id"],
        page["after"]["id"]
    );
    let updated = h.owner(
        "explore",
        json!({"from":shot,"refresh":true,"watching":"new.txt"}),
    );
    assert_eq!(updated["changed"], true);
    let read = |v: &Value| {
        h.owner(
            "get_exploration",
            json!({"exploration_id":v["exploration_id"]}),
        )
    };
    assert_eq!(
        read(&updated)["threads"][0]["anchor"]["data"]["lines"],
        json!([3, 3])
    );
    assert_eq!(
        get()["threads"][0]["anchor"]["data"]["lines"],
        json!([2, 2])
    );
    fs::write(file, "replacement\n").unwrap();
    let final_shot = h.owner("explore", json!({"repo":root}));
    assert_eq!(read(&final_shot)["threads"][0]["outdated"], true);
    assert_eq!(h.rvw(&["list"])["reviews"], json!([]));
    h.owner_status("file_tree", json!({"repo":root,"at":"WORKTREE"}), 400);
    h.owner_status("get_exploration", json!({"exploration_id":"missing"}), 400);
}

#[test]
fn plain_exploration_has_a_list_and_open_threads_but_no_comparison() {
    let h = Home::repo();
    h.rvw(&["list"]);
    let dir = h.root.path().join("plain");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("file"), "plain").unwrap();
    let result = h.owner("explore", json!({"repo":dir}));
    let id = &result["exploration_id"];
    h.owner_status("explore", json!({"repo":dir,"compare":"HEAD"}), 400);
    h.owner("comment",json!({"exploration_id":id,"anchor":{"path":"file","side":"head","lines":[1,1]},"body":"Check me"}));
    h.owner(
        "add_items",
        json!({"repo":dir,"exploration_id":id,"items":[{"path":"file","id":"first"}]}),
    );
    let view = h.owner("get_exploration", json!({"exploration_id":id}));
    assert_eq!(view["git"], false);
    let item = &view["revision"]["items"][0];
    assert_eq!(item["added_by"]["by"], "human");
    h.owner(
        "check_item",
        json!({"repo":dir,"item":"first","target":item["target"],"read":true}),
    );
    let dir = dir.to_str().unwrap();
    let list = h.rvw(&["list", "--repo", dir, "--open-threads"]);
    assert_eq!(list["threads"][0]["original"]["quote"], "plain");
    h.rvw(&[
        "reading-list",
        "set",
        "--repo",
        dir,
        "--title",
        "Tour",
        "--items",
        "[]",
    ]);
    let view = h.owner("get_exploration", json!({"exploration_id":id}));
    assert_eq!(view["revision"]["items"][0], *item);
    assert!(view["checks"]["first"].is_object());
    assert_eq!(view["list_title"], "Tour");
}

#[test]
fn attached_scip_follows_the_snapshot_across_mcp_cli_restart_and_failed_replacement() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(repo.join("a.rs"), "fn add() {}\nfn go() { add() }\n").unwrap();
    h.git(&["add", "a.rs"]);
    h.git(&["commit", "-qm", "Rust"]);
    // One SCIP document, a local definition at [0,3,6] and a use at [1,10,13].
    let file = h.root.path().join("index.scip");
    let data = b"\x12\x28\x0a\x04a.rs\x12\x10\x0a\x03\0\x03\x06\x12\x07local 1\x18\x01\x12\x0e\x0a\x03\x01\x0a\x0d\x12\x07local 1";
    fs::write(&file, data).unwrap();
    let args = json!({"repo":repo,"commit":"HEAD","file":file});
    let mut agent = Agent {
        home: &h,
        mcp: Some(Mcp::new(&h)),
        pending: None,
    };
    let attached = agent.call("attach_index", args.clone());
    assert_eq!(attached["occurrences"], 2);
    assert_eq!(attached["documents"], 1);
    assert_eq!(
        (&attached["skipped"], &attached["skipped_files"]),
        (&json!(0), &json!([]))
    );
    let revision = attached["commit"].as_str().unwrap();
    assert_eq!(
        h.rvw(&["index", "attach", revision, "../index.scip"]),
        attached
    );
    // A clean working copy can use the commit's index, a change anywhere
    // in the tree (even outside a.rs) must not carry the answer along.
    let clean = h.rvw(&["submit", "--head", "WORKTREE"]);
    fs::write(repo.join("f"), "dirty").unwrap();
    let dirty = h.rvw(&["submit", "--head", "WORKTREE", "--base", "HEAD"]);
    fs::write(&file, b"truncated").unwrap();
    h.refused(&["index", "attach", "HEAD", "../index.scip"]);
    fs::remove_file(file).unwrap();
    drop(agent);
    h.stop();
    h.rvw(&["status", clean["review_id"].as_str().unwrap()]);
    let query = |id: &Value, side: &str| {
        let start = Instant::now();
        loop {
            let result=h.owner("navigation",json!({"review_id":id,"revision":1,"action":"definition","path":"a.rs","side":side,"line":2,"column":12}));
            if result["pending"] == false {
                return result["answer"].clone();
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let answer = query(&clean["review_id"], "head");
    assert_eq!(answer["badge"], "scip");
    assert_eq!(answer["target"]["line"], 1);
    assert_eq!(query(&dirty["review_id"], "base"), answer);
    assert_ne!(query(&dirty["review_id"], "head")["badge"], "scip");
    let mut agent = Agent {
        home: &h,
        mcp: Some(Mcp::new(&h)),
        pending: None,
    };
    assert_eq!(
        agent.call("detach_index", json!({"repo":repo,"commit":revision}))["removed"],
        true
    );
    assert_ne!(query(&clean["review_id"], "head")["badge"], "scip");
    assert_eq!(h.rvw(&["index", "detach", revision])["removed"], false);
}

#[test]
fn navigation_uses_only_the_requested_snapshot_and_streams_after_rows() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(
        repo.join("a.py"),
        "from dep import greet, bye\ngreet(); bye(); greet()\n",
    )
    .unwrap();
    fs::write(
        repo.join("dep.py"),
        "def greet(): \"Original\"\ndef bye(): \"Goodbye\"\n",
    )
    .unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "first"]);
    fs::write(
        repo.join("dep.py"),
        "\n\ndef greet(): \"Revised 🍐\"\ndef bye(): \"Goodbye\"\n",
    )
    .unwrap();
    let receipt = h.rvw(&["submit", "--base", "HEAD", "--head", "WORKTREE"]);
    fs::write(repo.join("dep.py"), "def unrelated(): pass\n").unwrap();
    let id = &receipt["review_id"];
    let session = h.pair();
    let addr = h.connect().1;
    let auth = format!("Origin: http://{addr}\r\nX-Rvw-Browser: {session}\r\n");
    let fetch = |request: Value| {
        let start = Instant::now();
        loop {
            let reply = h.post("owner/navigation", &auth, &request.to_string());
            assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
            let data = parse(reply.split_once("\r\n\r\n").unwrap().1);
            if data["pending"] == false {
                return data;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    for (side, line) in [("base", 1), ("head", 3)] {
        let query = json!({"review_id":id,"revision":1,"side":side,"path":"a.py","action":"definition","line":2,"column":2});
        let data = fetch(query);
        assert_eq!(data["columns"], json!([1, 5]));
        assert_eq!(data["answer"]["target"]["path"], "dep.py", "{data}");
        assert_eq!(data["answer"]["target"]["line"], line);
        assert_eq!(data["incomplete"], false);
        let refs = fetch(
            json!({"review_id":id,"revision":1,"side":side,"path":"dep.py","action":"references","line":line,"column":6}),
        );
        assert_eq!(refs["columns"], json!([5, 9]));
        assert_eq!(refs["answer"]["badge"], "syntactic");
        assert!(
            refs["answer"]["targets"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["path"] == "a.py" && t["line"] == 2)
        );
    }
    let req = json!({"review_id":id,"revision":1,"path":"a.py","navigation":true,"limit":1});
    let reply = h.post("owner/file_rows", &auth, &req.to_string());
    assert!(reply.contains("application/x-ndjson"), "{reply}");
    let mut body = reply.split_once("\r\n\r\n").unwrap().1;
    let mut records = String::new();
    loop {
        let (hex, rest) = body.split_once("\r\n").unwrap();
        let count = usize::from_str_radix(hex, 16).unwrap();
        if count == 0 {
            break;
        }
        records.push_str(&rest[..count]);
        body = &rest[count + 2..];
    }
    let values = records.lines().map(parse).collect::<Vec<_>>();
    assert_eq!(values[0]["rows"].as_array().unwrap().len(), 1);
    for (side, line) in [("base", 1), ("head", 3)] {
        let batch = &values[1][side];
        let greeting = if side == "base" {
            "Original"
        } else {
            "Revised 🍐"
        };
        assert_eq!(batch["docs"], json!([greeting, "Goodbye"]));
        let links = batch["links"].as_array().unwrap();
        let calls = &links[links.len() - 3..];
        assert_eq!(calls[0]["doc"], 0);
        assert_eq!(calls[1]["doc"], 1);
        assert_eq!(calls[2]["doc"], 0);
        // Each page has its own table. Here the same two comments are
        // needed in the opposite order, starting at the call to bye.
        let tail = fetch(
            json!({"review_id":id,"revision":1,"side":side,"action":"links","path":"a.py","offset":links.len()-2}),
        );
        assert_eq!(tail["docs"], json!(["Goodbye", greeting]));
        assert_eq!(tail["links"][0]["doc"], 0);
        assert_eq!(tail["links"][1]["doc"], 1);
        let link = &calls[2];
        assert_eq!(link["line"], 2);
        assert_eq!(link["answer"]["target"]["line"], line);
    }
    let only = fetch(
        json!({"review_id":id,"revision":1,"base_revision":null,"side":"head","action":"links","path":"a.py"}),
    );
    assert_eq!(
        only["links"].as_array().unwrap().last().unwrap()["answer"]["target"]["line"],
        3
    );
    // The consumer is unchanged again. Its answer must follow the selected
    // revision of the dependency, even with an earlier head as the base.
    fs::write(
        repo.join("dep.py"),
        "\ndef greet(): pass\ndef bye(): \"Goodbye\"\n",
    )
    .unwrap();
    h.rvw(&["revise", id.as_str().unwrap(), "--head", "WORKTREE"]);
    for (side, line) in [("base", 3), ("head", 2)] {
        let result = fetch(
            json!({"review_id":id,"revision":2,"base_revision":1,"side":side,"path":"a.py","action":"definition","line":2,"column":1}),
        );
        assert_eq!(result["answer"]["target"]["line"], line);
    }
    let revised = fetch(
        json!({"review_id":id,"revision":2,"base_revision":1,"side":"head","action":"links","path":"a.py"}),
    );
    assert_eq!(revised["docs"], json!(["Goodbye"]));
    let last = revised["links"].as_array().unwrap().last().unwrap();
    assert_eq!(last["answer"]["target"]["line"], 2);
    assert!(last["doc"].is_null());
    let bad = json!({"review_id":id,"revision":1,"base_revision":null,"side":"base","action":"links","path":"a.py"});
    assert!(
        h.post("owner/navigation", &auth, &bad.to_string())
            .starts_with("HTTP/1.1 400")
    );
}

#[test]
#[ignore = "Measure release owner navigation over loopback"]
fn navigation_transport() {
    let h = Home::repo();
    let source=(0..1000).map(|i|format!("// Stock at {i}\npub fn stock_{i}(a: u32, b: u32) -> u32 {{\n    let n = a.min(b);\n    n\n}}\n")).collect::<String>();
    fs::write(h.root.path().join("repo/stock.rs"), source).unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    let session = h.pair();
    let addr = h.connect().1;
    let auth = format!("Origin: http://{addr}\r\nX-Rvw-Browser: {session}\r\n");
    let req=json!({"review_id":receipt["review_id"],"revision":1,"path":"stock.rs","side":"head","action":"definition","line":4,"column":5}).to_string();
    let rows=json!({"review_id":receipt["review_id"],"revision":1,"path":"stock.rs","limit":80,"navigation":true}).to_string();
    let start = Instant::now();
    let first = h.post("owner/file_rows", &auth, &rows);
    println!(
        "Cold rows and tail {:?} bytes {}",
        start.elapsed(),
        first.len()
    );
    let mut times = vec![];
    while times.len() < 100 {
        let now = Instant::now();
        let reply = h.post("owner/navigation", &auth, &req);
        let elapsed = now.elapsed();
        let answer = parse(reply.split_once("\r\n\r\n").unwrap().1);
        assert!(start.elapsed() < Duration::from_secs(10));
        if answer["pending"] == true {
            continue;
        }
        assert_eq!(answer["answer"]["target"]["line"], 3);
        times.push(elapsed);
    }
    times.sort();
    println!(
        "Warm owner lookup p95 {:?} over {} connections",
        times[94],
        times.len()
    );
    let start = Instant::now();
    let reply = h.post("owner/file_rows", &auth, &rows);
    println!(
        "Warm rows and tail {:?} bytes {}",
        start.elapsed(),
        reply.len()
    );
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[tokio::test]
#[ignore = "Measure release daemon RSS across a full minute of navigation inactivity"]
async fn navigation_idle_memory() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    for i in 0..5000 {
        let source = (0..24)
            .map(|j| format!("pub fn stock_{i}_{j}(count: u32) -> u32 {{\n    count + 1\n}}\n"))
            .collect::<String>();
        fs::write(repo.join(format!("stock_{i}.rs")), source).unwrap();
    }
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "stock"]);
    let receipt = h.rvw(&["submit", "--head", "HEAD"]);
    let socket = tokio::net::UnixStream::connect(h.data().join("daemon.sock"))
        .await
        .unwrap();
    let pid = socket.peer_cred().unwrap().pid().unwrap();
    drop(socket);
    let rss = || {
        let stats = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap();
        let line = stats.lines().find(|s| s.starts_with("Rss:")).unwrap();
        line.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u64>()
            .unwrap()
            * 1024
    };
    let auth = format!(
        "Origin: http://{}\r\nX-Rvw-Browser: {}\r\n",
        h.connect().1,
        h.pair()
    );
    let req = json!({"review_id":receipt["review_id"],"revision":1,"path":"stock_0.rs",
        "side":"head","action":"definition","line":2,"column":6})
    .to_string();
    let lookup = || {
        let reply = h.post("owner/navigation", &auth, &req);
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        parse(reply.split_once("\r\n\r\n").unwrap().1)
    };
    for cycle in 0..2 {
        let start = Instant::now();
        let mut answer = lookup();
        assert_eq!(answer["pending"], true);
        while answer["pending"] == true {
            assert!(start.elapsed() < Duration::from_secs(30));
            tokio::time::sleep(Duration::from_millis(100)).await;
            answer = lookup();
        }
        assert_eq!(answer["answer"]["target"]["line"], 1);
        assert_eq!(answer["incomplete"], false);
        println!("Ready in {:?}, {} bytes resident", start.elapsed(), rss());
        if cycle == 0 {
            // Expiry runs every ten seconds after a minute without requests.
            tokio::time::sleep(Duration::from_secs(75)).await;
            let idle = rss();
            println!("Idle after eviction: {idle} bytes resident");
            assert!(idle < 50_000_000);
        }
    }
}
