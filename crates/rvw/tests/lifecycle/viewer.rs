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
    assert_eq!(page["rows"][1]["head"]["ending"], "");
    assert_eq!(page["rows"][1]["changed"], false);
    assert!(page["rows"][0]["base"].is_null());
    assert!(post(path, &headers).starts_with("HTTP/1.1 200"));
    h.rvw(&["sessions", "revoke", "all"]);
    assert!(post(path, &headers).starts_with("HTTP/1.1 401"));
}

#[test]
fn files_without_a_grammar_are_coloured_after_their_rows() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(repo.join("a.rb"), "def a\nend\n").unwrap();
    fs::write(repo.join("same.rb"), "def a\nend\n").unwrap();
    fs::write(repo.join("long.rb"), "a".repeat(17 << 10)).unwrap();
    fs::write(repo.join("a.rs"), "fn a() {}\n").unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    let read = |path: &str, colour: bool| {
        let id = &receipt["review_id"];
        let request = json!({"review_id":id,"revision":1,"path":path,"colour":colour});
        let mut page = h.owner("file_rows", request.clone());
        while colour && page["colouring"] == true {
            std::thread::sleep(Duration::from_millis(20));
            page = h.owner("file_rows", request.clone());
        }
        let tokens = page["rows"][0]["head"]["tokens"].clone();
        (page["head"]["syntax"].clone(), tokens)
    };
    let syntax = |pending| json!({"name":"Ruby","pending":pending,"limit":null});
    assert_eq!(read("a.rb", false), (syntax(true), json!([])));
    let coloured = (
        syntax(false),
        json!([[1, 3, "keyword"], [5, 5, "function"]]),
    );
    assert_eq!(read("a.rb", true), coloured);
    assert_eq!(read("a.rb", false), coloured);
    assert_eq!(read("same.rb", false), coloured);
    assert_eq!(read("long.rb", false), (syntax(false), json!([])));
    let (none, tokens) = read("a.rs", false);
    assert!(none.is_null());
    assert_eq!(tokens[0], json!([1, 2, "keyword"]));
}

// This line takes the SCSS definition half a minute.
fn slow_scss() -> String {
    format!("$a: 1;\n{}\n", "a-b-".repeat(125))
}

#[test]
fn a_file_keeps_the_colours_it_had_at_the_time_limit() {
    let h = Home::new();
    let mut helper = h
        .command()
        .args([rvw_server::COLOUR_HELPER, "500"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Only its own work counts, not the time it waits on a busy machine.
    std::thread::sleep(Duration::from_millis(700));
    let mut pipe = helper.stdin.take().unwrap();
    let input = format!("SCSS\n{}", slow_scss());
    pipe.write_all(input.as_bytes()).unwrap();
    drop(pipe);
    let output = helper.wait_with_output().unwrap();
    // The daemon reads this as colours that were cut.
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.len(), "$a: 1;\n".len());
}

#[test]
fn a_request_leaves_a_slow_helper_to_the_daemon() {
    let h = Home::repo();
    fs::write(h.root.path().join("repo/a.scss"), slow_scss()).unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE"]);
    let ask = || {
        let id = &receipt["review_id"];
        let request = json!({"review_id":id,"revision":1,"path":"a.scss","colour":true});
        let page = h.owner("file_rows", request);
        assert_eq!(page["head"]["syntax"]["pending"], true);
        page["colouring"] == true
    };
    let program = h.bin.path().join("rvw");
    let helper = || -> Option<Pid> {
        let list = Command::new("ps").args(["-axo", "pid=,command="]).output();
        let list = success(list.unwrap());
        let line = list
            .lines()
            .find(|l| l.contains(program.to_str().unwrap()) && l.contains("--colour-helper"))?;
        Pid::from_raw(line.split_whitespace().next()?.parse().ok()?)
    };
    let start = Instant::now();
    let first = loop {
        assert!(ask() && start.elapsed() < Duration::from_secs(5));
        if let Some(helper) = helper() {
            break helper;
        }
    };
    assert!(ask());
    assert_eq!(helper(), Some(first));
    // One that was killed says nothing about the file.
    kill_process(first, Signal::KILL).unwrap();
    let start = Instant::now();
    while ask() {
        assert!(start.elapsed() < Duration::from_secs(5));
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
    let new = row("new", 1);
    assert!(new["base"].is_null());
    assert_eq!(new["head"], first["head"]);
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
fn changes_only_counts_the_lines_it_leaves_out() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let text = |edit: &dyn Fn(usize) -> Option<String>| {
        let lines = (1..=60).map(|i| edit(i).unwrap_or_else(|| format!("line {i}")) + "\n");
        lines.collect::<String>()
    };
    fs::write(repo.join("pieces"), text(&|_| None)).unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "before"]);
    // A line before 10, and others at 30 and 38, with one line between the two.
    let edited = |i| match i {
        10 => Some("added\nline 10".into()),
        30 | 38 => Some(format!("edited {i}")),
        _ => None,
    };
    fs::write(repo.join("pieces"), text(&edited)).unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE", "--base", "HEAD"]);
    let page = |layout: &str, runs: Value, extra: Value| {
        let mut request = json!({
            "review_id":receipt["review_id"],"revision":1,"path":"pieces",
            "layout":layout,"changes_only":true
        });
        let base = h.owner("file_rows", request.clone())["before"]["id"].take();
        request["expanded"] = json!({"base":base,"removed":[],"unchanged":runs});
        let fields = extra.as_object().unwrap().clone();
        request.as_object_mut().unwrap().extend(fields);
        h.owner("file_rows", request)
    };
    // The rows that stand for lines, with the old numbers of those.
    let left_out = |page: &Value| {
        let rows = page["rows"].as_array().unwrap().iter().enumerate();
        rows.filter(|(_, r)| r["left_out"].is_array())
            .map(|(i, r)| {
                assert!(r["head"].is_null() && r["base"].is_null());
                json!([i, r["left_out"][0], r["left_out"][1]])
            })
            .collect::<Vec<_>>()
    };
    for (layout, [second, third]) in [("unified", [8, 26]), ("split", [8, 24]), ("new", [8, 24])] {
        let folded = page(layout, json!([]), json!({}));
        let rows = [
            json!([0, 1, 6]),
            json!([second, 13, 26]),
            json!([third, 42, 60]),
        ];
        assert_eq!(left_out(&folded), rows, "{layout}");
        assert_eq!(folded["total"], third + 1);
        // The row stays, with its lines below it.
        let open = page(layout, json!([[13, 26]]), json!({}));
        assert_eq!(
            left_out(&open),
            [
                rows[0].clone(),
                rows[1].clone(),
                json!([third + 14, 42, 60])
            ],
            "{layout}"
        );
        assert_eq!(open["rows"][second + 1]["head"]["line"], 14);
        assert_eq!(open["removed"], json!([[13, 26]]));
        // So it does when a change moves the ends of the run, or splits it.
        for lines in [[11, 14], [20, 20], [8, 40]] {
            let moved = page(layout, json!([lines]), json!({}));
            assert_eq!(moved["rows"][second + 1]["head"]["line"], 14, "{lines:?}");
        }
        // Lines that were opened as removed ones are not these.
        let base = &folded["before"]["id"];
        let removed = json!({"expanded":{"base":base,"removed":[[1, 60]],"unchanged":[]}});
        assert_eq!(left_out(&page(layout, json!([]), removed)), rows);
        // The lines belong to one old file.
        let other = json!({"expanded":{"base":"0000","removed":[],"unchanged":[[13, 26]]}});
        assert_eq!(left_out(&page(layout, json!([]), other)), rows);
        // A comment on a line that is left out is on the row that counts it.
        let lines = json!({"locate":{"head":[7, 15, 28],"base":[14]}});
        let located = page(layout, json!([]), lines)["located"].take();
        let counted = json!({"row":second,"old":"unchanged"});
        assert_eq!(
            located["head"],
            json!([{"row":1}, counted, {"row":second + 1}])
        );
        assert_eq!(located["base"], json!([counted]));
    }
    // A person sets how many lines stay around a change.
    for (layout, rows) in [("unified", [2, 5, 8]), ("split", [2, 4, 6])] {
        let close = page(layout, json!([]), json!({"context":0}));
        assert_eq!(
            left_out(&close),
            [
                json!([0, 1, 9]),
                json!([rows[0], 10, 29]),
                json!([rows[1], 31, 37]),
                json!([rows[2], 39, 60])
            ]
        );
        let wide = page(layout, json!([]), json!({"context":100}));
        assert!(left_out(&wide).is_empty());
    }
    let mut request = json!({
        "review_id":receipt["review_id"],"revision":1,"path":"pieces","context":101
    });
    let refused = h.owner_status("file_rows", request.take(), 400);
    assert!(refused.to_string().contains("0 to 100"));
}

#[test]
fn lines_of_uses_come_from_the_snapshot_they_were_found_in() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let long = format!("{}pear(){}", "x ".repeat(400), " y".repeat(400));
    fs::write(repo.join("a.ts"), format!("one\r\n  pear(1);\r\n{long}\n")).unwrap();
    fs::write(repo.join("b.ts"), "// 🍐 pear\n").unwrap();
    h.rvw(&["list"]);
    let shot = h.owner("explore", json!({"repo":repo}));
    // The line is another one by the time that it is asked for.
    fs::write(repo.join("a.ts"), "one\ntwo\n").unwrap();
    let place = |path: &str, line, column| json!({"path":path,"line":line,"column":column});
    let read = h.owner(
        "source_lines",
        json!({
            "exploration_id":shot["exploration_id"],"side":"head",
            "places":[
                place("b.ts", 1, 6), place("a.ts", 2, 3), place("a.ts", 3, 801),
                place("a.ts", 9, 1), place("a.ts", 1, 9), place("gone.ts", 1, 1)
            ]
        }),
    );
    let lines = read["lines"].as_array().unwrap();
    assert_eq!(lines[..2], ["// 🍐 pear", "pear(1);"]);
    let part = lines[2].as_str().unwrap();
    assert!(part.contains("pear()") && part.len() <= 180, "{part}");
    assert_eq!(lines[3..], [Value::Null, Value::Null, Value::Null]);
}

#[test]
fn new_only_lays_out_the_open_runs_of_removed_lines() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let kept = |i: usize| format!("kept {i}\n");
    let lines = |range: std::ops::RangeInclusive<usize>| range.map(kept).collect::<String>();
    fs::write(
        repo.join("runs"),
        format!(
            "start a\nstart b\n{}middle a\nmiddle b\nmiddle c\n{}before\n{}end a\nend b\n",
            lines(1..=20),
            lines(21..=39),
            kept(40)
        ),
    )
    .unwrap();
    // Every second line of a long file goes.
    let many = |keep: fn(usize) -> bool| {
        (0..1000)
            .filter(|&i| keep(i))
            .map(|i| format!("line {i}\n"))
            .collect::<String>()
    };
    fs::write(repo.join("many"), many(|_| true)).unwrap();
    fs::write(repo.join("emptied"), "one\ntwo\n").unwrap();
    for name in ["first", "last"] {
        fs::write(repo.join(name), "one\ntwo\nthree\n").unwrap();
    }
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "before"]);
    fs::write(repo.join("runs"), lines(1..=40)).unwrap();
    fs::write(repo.join("many"), many(|i| i % 2 == 0)).unwrap();
    fs::write(repo.join("emptied"), "").unwrap();
    fs::write(repo.join("first"), "two\nthree\n").unwrap();
    fs::write(repo.join("last"), "one\ntwo\n").unwrap();
    let receipt = h.rvw(&["submit", "--head", "WORKTREE", "--base", "HEAD"]);
    // A run is open with any of its old lines, in the old file that has them.
    let page = |path: &str, runs: &[usize], extra: Value| {
        let runs: Vec<_> = runs.iter().map(|&line| [line, line]).collect();
        let mut request = json!({
            "review_id":receipt["review_id"],"revision":1,"path":path,
            "layout":"new","marks":true
        });
        let base = h.owner("file_rows", request.clone())["before"]["id"].take();
        request["expanded"] = json!({"base":base,"removed":runs,"unchanged":[]});
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        h.owner("file_rows", request)
    };
    // The rows with removed lines, as text, old line, before and after.
    let removed = |page: &Value| {
        let offset = page["offset"].as_u64().unwrap() as usize;
        let rows = page["rows"].as_array().unwrap().iter().enumerate();
        rows.filter(|(_, r)| {
            !r["base"].is_null() || r["removed_before"].is_array() || r["removed_after"].is_array()
        })
        .map(|(i, r)| {
            let cell = if r["head"].is_null() { "base" } else { "head" };
            json!([
                offset + i,
                r[cell]["text"],
                r["base"]["line"],
                r["removed_before"],
                r["removed_after"]
            ])
        })
        .collect::<Vec<_>>()
    };
    let folded = page("runs", &[], json!({}));
    assert_eq!(folded["total"], 40);
    assert!(folded.get("removed").is_none());
    let marks = [
        json!([0, "kept 1", null, [1, 2], null]),
        json!([20, "kept 21", null, [23, 25], null]),
        json!([39, "kept 40", null, [45, 45], [47, 48]]),
    ];
    assert_eq!(removed(&folded), marks);
    // Without lines around changes, one stays on each side to count them on.
    let close = page("runs", &[], json!({"changes_only":true,"context":0}));
    assert_eq!(close["total"], 7);
    let counts = |row: usize, mark: &Value| {
        let mut mark = mark.clone();
        mark[0] = json!(row);
        mark
    };
    assert_eq!(
        removed(&close),
        [
            counts(0, &marks[0]),
            counts(3, &marks[1]),
            counts(6, &marks[2])
        ]
    );
    // Only the row that counts a run is marked in the overview.
    for (path, row) in [("first", 0), ("last", 1)] {
        let page = page(path, &[], json!({}));
        assert_eq!(page["marks"]["changes"], json!([[row, row]]));
        assert_eq!(page["marks"]["sign"], 2);
    }
    // Other layouts have no runs to open.
    let unified = page("runs", &[23], json!({"layout":"unified"}));
    assert_eq!(unified["total"], 48);
    assert!(
        removed(&unified)
            .iter()
            .all(|row| row[3].is_null() && row[4].is_null())
    );
    // Each side alone has all of its lines, one in each row, and none of the other.
    for (side, other, total) in [("base", "head", 48), ("head", "base", 40)] {
        let one = page("runs", &[23], json!({"layout":side}));
        assert_eq!(one["total"], total);
        for (i, row) in one["rows"].as_array().unwrap().iter().enumerate() {
            assert_eq!(row[side]["line"], i + 1);
            assert!(row[other].is_null());
        }
    }
    // A run that is not there changes nothing.
    assert_eq!(removed(&page("runs", &[7, 26], json!({}))), marks);
    // Nor do unchanged lines that were opened, and are removed now.
    let base = &folded["before"]["id"];
    let unchanged = json!({"expanded":{"base":base,"removed":[],"unchanged":[[1, 48]]}});
    assert_eq!(removed(&page("runs", &[], unchanged)), marks);
    // Nor do the runs of another old file.
    let other = json!({"expanded":{"base":"0000","removed":[[23, 25]],"unchanged":[]}});
    assert_eq!(removed(&page("runs", &[], other)), marks);
    // An unchanged line has its old number too.
    assert_eq!(folded["rows"][20]["kept"], 26);
    let middle = page("runs", &[23], json!({}));
    assert_eq!(middle["total"], 43);
    assert_eq!(middle["removed"], json!([[23, 25]]));
    // Only open old lines count for the width of the file.
    let widths = |page: &Value| ["base", "head"].map(|s| page["marks"]["columns"][s][0].clone());
    assert_eq!(widths(&folded), [0, 7]);
    assert_eq!(widths(&middle), [8, 7]);
    assert_eq!(
        [&folded, &middle].map(|p| p["marks"]["sign"].clone()),
        [2, 2]
    );
    assert_eq!(
        removed(&middle),
        [
            marks[0].clone(),
            json!([20, "middle a", 23, [23, 25], null]),
            json!([21, "middle b", 24, null, null]),
            json!([22, "middle c", 25, null, null]),
            json!([42, "kept 40", null, [45, 45], [47, 48]]),
        ]
    );
    // Runs at either end, and both runs beside the last line.
    let ends = page("runs", &[1, 45, 47], json!({}));
    assert_eq!(ends["removed"], json!([[1, 2], [45, 45], [47, 48]]));
    assert_eq!(
        removed(&ends),
        [
            json!([0, "start a", 1, [1, 2], null]),
            json!([1, "start b", 2, null, null]),
            json!([22, "kept 21", null, [23, 25], null]),
            json!([41, "before", 45, [45, 45], null]),
            json!([42, "kept 40", null, null, [47, 48]]),
            json!([43, "end a", 47, null, null]),
            json!([44, "end b", 48, null, null]),
        ]
    );
    // The rest of a run follows on the next page. An old line of an open run
    // can be found, and one of a folded run cannot.
    let rest = page("runs", &[23], json!({"offset":21,"limit":1}));
    assert_eq!(removed(&rest), [json!([21, "middle b", 24, null, null])]);
    let find = |line| {
        let extra = json!({"base_lines":[[line,line]],"limit":1});
        page("runs", &[23], extra)
    };
    assert_eq!(find(25)["offset"], 22);
    assert_eq!(find(25)["rows"][0]["base"]["selected"], true);
    assert_ne!(find(1)["rows"][0]["base"]["selected"], true);
    // Many lines are found at once: kept, gone, in an open run and in no file.
    let locate = json!({"locate":{"head":[21,99],"base":[1,3,24,25,47,48]},"offset":0,"limit":1});
    let located = page("runs", &[23], locate.clone())["located"].take();
    assert_eq!(located["head"], json!([{"row":23}, null]));
    assert_eq!(
        located["base"],
        json!([
            {"row":0,"old":"removed"}, {"row":0,"old":"replaced"}, {"row":21}, {"row":22},
            {"row":42,"old":"removed"}, {"row":42,"old":"removed"}
        ])
    );
    let mut unified = locate;
    unified["layout"] = json!("unified");
    assert_eq!(
        page("runs", &[], unified)["located"]["base"],
        json!([{"row":0}, {"row":2}, {"row":23}, {"row":24}, {"row":46}, {"row":47}])
    );
    let hunks = page("runs", &[23], json!({"changes_only":true}));
    let shown = removed(&hunks);
    assert_eq!(shown.len(), 5);
    assert_eq!(shown[1][1], "middle a");
    assert_eq!(page("emptied", &[], json!({}))["total"], 0);
    let emptied = page("emptied", &[1], json!({}));
    assert_eq!(
        removed(&emptied),
        [
            json!([0, "one", 1, [1, 2], null]),
            json!([1, "two", 2, null, null]),
        ]
    );
    let all = (1..=500).map(|i| 2 * i).collect::<Vec<_>>();
    let many = page("many", &all, json!({"offset":998,"limit":2}));
    assert_eq!(many["total"], 1000);
    assert_eq!(many["removed"].as_array().unwrap().len(), 500);
    assert_eq!(
        removed(&many),
        [
            json!([998, "line 998", null, null, [1000, 1000]]),
            json!([999, "line 999", 1000, null, null]),
        ]
    );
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
    fs::write(repo.join("binary"), b"\0").unwrap();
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
    assert_eq!(files[0]["status"], "Modified");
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
    // The file to open is named at once, also when its page is still to come.
    for (include, path, changed) in [
        ("^f$|lines", "lines", true),
        ("deleted|lines", "deleted", true),
        ("^f$", "f", false),
    ] {
        let page = h.owner(
            "file_tree",
            json!({"review_id":id,"revision":1,"include":include,"limit":1}),
        );
        assert_eq!(page["first"], json!({"path":path,"changed":changed}));
    }
    let page = |p: &str| h.owner("file_rows", json!({"review_id":id,"revision":1,"path":p}));
    let rename = page("old.rs");
    assert_eq!(rename["path"], "new.py");
    assert_eq!(rename["base"]["language"], "rust");
    assert_eq!(rename["head"]["language"], "python");
    assert_eq!(page("deleted")["rows"][0]["base"]["text"], "gone");
    assert_eq!(page("f")["rows"][0]["changed"], false);
    for (path, notice, reason) in [
        ("binary", "Binary", "Binary file, 5 bytes"),
        (
            "huge",
            "Large",
            "One line of 2.1 MB, over the 2 MB that this view shows",
        ),
    ] {
        let p = page(path);
        assert_eq!(p["notices"], json!([notice]));
        assert_eq!(p["reason"], reason);
        assert_eq!(p["rows"], json!([]));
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
    let columns = [9; 16];
    assert_eq!(
        first["marks"],
        json!({"changes":[[17769,17771]],"steps":[17770],"head":[[17770,17772]],"base":[[17769,17769]],"columns":{"base":columns,"head":columns},"sign":0})
    );
    request.as_object_mut().unwrap().remove("offset");
    for (layout, head_offset, total) in [("unified", 17770, 11), ("split", 17769, 10)] {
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
fn a_person_opens_a_repository_with_their_usual_comparison() {
    // Without an opener of its own, rvw starts the real browser on macOS.
    let h = super::actions::launch_fixture("exit 0");
    let repo = h.root.path().join("repo");
    h.git(&["branch", "steady"]);
    h.rvw(&["list"]);
    let set = |value: &str, more: &[&str]| {
        let value = format!("viewer.explore_compare={value}");
        h.rvw(&[&["config", "set", &value][..], more].concat());
    };
    let base = |shot: &Value| {
        let id = json!({"exploration_id":shot["exploration_id"]});
        h.owner("get_exploration", id)["revision"]["payload"]["base"]["requested"].clone()
    };
    let person = || h.owner("explore", json!({"repo":repo}));
    assert_eq!(base(&person()), Value::Null);
    set("HEAD", &[]);
    assert_eq!(base(&person()), "HEAD");
    set("steady", &["--repo", "."]);
    let opened = person();
    assert_eq!(base(&opened), "refs/heads/steady");
    assert!(opened.get("notice").is_none());
    // Not for an agent, a named version, or a comparison that was turned off.
    for input in [
        json!({"repo":repo,"agent":true}),
        json!({"repo":repo,"at":"HEAD"}),
        json!({"repo":repo,"compare":null}),
        json!({"from":{"exploration_id":opened["exploration_id"]},"compare":null}),
    ] {
        assert_eq!(
            base(&h.owner("explore", input.clone())),
            Value::Null,
            "{input}"
        );
    }
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", h.root.path().display());
    let output = || success(h.agent().env("PATH", &path).arg(".").output().unwrap());
    let notice = "Opened without the comparison with gone: missing local commit gone";
    assert!(!output().contains("Opened without the comparison"));
    set("gone", &["--repo", "."]);
    let opened = person();
    assert_eq!(base(&opened), Value::Null);
    assert_eq!(opened["notice"], notice);
    let text = output();
    assert!(text.contains(notice), "{text}");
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
    // Unsent drafts go by the same rule, and never to another repository.
    let other = h.root.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("new.txt"), "梨 slice\n").unwrap();
    let foreign = h.owner("explore", json!({"repo":other}))["exploration_id"].take();
    let place = |at: &Value| {
        let draft = |id: &Value, anchor: Value| json!({"exploration_id":id,"anchor":anchor});
        let drafts = [
            draft(id, json!({"path":"new.txt","side":"head","lines":[2,2]})),
            draft(id, json!({"path":"new.txt","side":"head"})),
            draft(&json!("missing"), json!({"path":"new.txt"})),
            draft(
                &foreign,
                json!({"path":"new.txt","side":"head","lines":[1,1]}),
            ),
        ];
        h.owner(
            "place_drafts",
            json!({"exploration_id":at["exploration_id"],"drafts":drafts}),
        )
    };
    let gone = json!({"gone":true});
    let whole = json!({"path":"new.txt","side":"head","lines":null,"columns":null});
    let found = place(&updated);
    assert_eq!(found[0]["anchor"]["lines"], json!([3, 3]));
    assert_eq!(found[1]["anchor"], whole);
    assert_eq!([&found[2], &found[3]], [&gone, &Value::Null]);
    fs::write(&file, "replacement\n").unwrap();
    let final_shot = h.owner("explore", json!({"repo":root}));
    assert_eq!(read(&final_shot)["threads"][0]["outdated"], true);
    let found = place(&final_shot);
    assert_eq!(found[0], gone);
    assert_eq!(found[1]["anchor"], whole);
    assert_eq!(h.rvw(&["list"])["reviews"], json!([]));
    // A list of files can be older than the version that a click opens.
    let deleted = json!({"exploration_id":final_shot["exploration_id"],"path":"deleted.rs"});
    let refused = h.owner_status("file_rows", deleted, 400);
    assert_eq!(
        refused["error"]["message"],
        "This file is not in this version"
    );
    h.owner_status("file_tree", json!({"repo":root,"at":"WORKTREE"}), 400);
    h.owner_status("get_exploration", json!({"exploration_id":"missing"}), 400);
}

#[test]
fn a_file_stays_marked_as_read_while_its_change_is_the_same() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let commit = |name: &str| {
        h.git(&["add", "-A"]);
        h.git(&["commit", "-qm", name]);
        h.git(&["branch", name]);
    };
    fs::write(repo.join("old"), "a text that moves to another name\n").unwrap();
    commit("start");
    fs::write(repo.join("a"), "one").unwrap();
    fs::rename(repo.join("old"), repo.join("new")).unwrap();
    commit("first");
    fs::write(repo.join("b"), "one").unwrap();
    commit("second");
    fs::write(repo.join("a"), "two").unwrap();
    commit("third");
    let submitted = h.rvw(&["submit", "--head", "first", "--base", "start"]);
    let review = json!({"review_id":submitted["review_id"],"revision":1});
    let shot = |head: &str, base: &str| {
        let shot = h.owner("explore", json!({"repo":repo,"at":head,"compare":base}));
        json!({"exploration_id":shot["exploration_id"]})
    };
    let read = |at: &Value| {
        let mut read = h.owner("read_files", at.clone());
        (read["total"].take(), read["files"].take())
    };
    let mark = |at: &Value, path: &str, read: bool| {
        let mut input = at.clone();
        input["mark"] = json!({"path":path,"read":read});
        input
    };
    assert_eq!(read(&review), (json!(2), json!([])));
    h.owner("read_files", mark(&review, "a", true));
    // The name before a rename is as good.
    let marked = h.owner("read_files", mark(&review, "old", true));
    assert_eq!(marked["files"], json!(["a", "new"]));
    // The same change is read in the repository too, after a commit beside it and after
    // a restart. With another text before or after, it is not.
    h.stop();
    h.rvw(&["list"]);
    let same = shot("second", "start");
    assert_eq!(read(&same), (json!(3), json!(["a", "new"])));
    assert_eq!(read(&shot("third", "start")).1, json!(["new"]));
    assert_eq!(read(&shot("third", "second")).1, json!([]));
    assert_eq!(read(&shot("start", "first")).1, json!([]));
    h.owner("read_files", mark(&same, "a", false));
    assert_eq!(read(&review).1, json!(["new"]));
    h.owner_status("read_files", mark(&review, "f", true), 400);
    // An agent hears nothing of it.
    let status = h.rvw(&["status", submitted["review_id"].as_str().unwrap()]);
    assert_eq!(status["review"]["items"]["read"], 0);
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
        json!({"repo":dir,"exploration_id":id,"items":[{"path":"file","id":"first","note":"Look"}]}),
    );
    let view = h.owner("get_exploration", json!({"exploration_id":id}));
    assert_eq!(view["git"], false);
    let item = &view["revision"]["items"][0];
    assert_eq!(item["note_events"][1]["text"], "Look");
    assert_eq!(item["added_by"]["by"], "human");
    let mut tick = json!({"repo":dir,"item":"first","target":item["target"],"read":true});
    // A page from before there were several lists does not say which one it shows.
    h.owner_status("check_item", tick.clone(), 400);
    tick["list_id"] = view["list_id"].clone();
    h.owner("check_item", tick.clone());
    let dir = dir.to_str().unwrap();
    let list = h.rvw(&["list", "--repo", dir, "--open-threads"]);
    assert_eq!(list["threads"][0]["original"]["quote"], "plain");
    h.owner(
        "comment",
        json!({"exploration_id":id,"push":true,"body":"",
        "anchor":{"path":"file","side":"head","lines":[1,1],"columns":[2,4]}}),
    );
    let pushed = h.rvw(&["wait", "--repo", dir, "--until", "push"]);
    assert_eq!(pushed["events"].as_array().unwrap().len(), 1);
    let original = &pushed["events"][0]["thread"]["original"];
    assert_eq!(original["quote"], "lai");
    assert!(original["source"]["commit"].is_null());
    assert!(original["source"]["content_id"].is_string());
    let all = h.rvw(&["wait", "--repo", dir]);
    assert!(
        all["events"]
            .as_array()
            .unwrap()
            .contains(&pushed["events"][0])
    );
    h.rvw(&[
        "reading-list",
        "set",
        "--repo",
        dir,
        "--title",
        "Tour",
        "--items",
        r#"[{"path":"file","id":"first"}]"#,
        "--quiet",
    ]);
    // The list that is open stays, with the tick. The new one has an entry of the same
    // name at the same place, which a tick that comes late does not reach.
    let view = |list: &Value| {
        h.owner(
            "get_exploration",
            json!({"exploration_id":id,"list_id":list}),
        )
    };
    let open = view(&tick["list_id"]);
    assert_eq!(open["revision"]["items"][0], *item);
    assert!(open["checks"]["first"].is_object());
    h.owner("check_item", tick.clone());
    let newest = view(&Value::Null);
    assert_eq!(newest["list_title"], "Tour");
    assert_eq!(newest["checks"], json!({}));
    let lists = h.owner("inbox", json!({}))["lists"].take();
    let count = |i: usize| (lists[i]["title"].clone(), lists[i]["read"].clone());
    assert_eq!(count(0), (json!("Tour"), json!(0)));
    assert_eq!(count(1), (json!("Reading list"), json!(1)));
    let marks = h.owner(
        "file_tree",
        json!({"exploration_id":id,"list_id":tick["list_id"]}),
    );
    assert_eq!(marks["files"][0]["items"], json!(["first"]));
    // The person takes theirs away, and the page falls back to the newest.
    let own = json!({"repo":dir,"list_id":tick["list_id"]});
    h.owner("remove_list", own);
    h.owner_status("check_item", tick.clone(), 404);
    assert_eq!(view(&tick["list_id"])["list_title"], "Tour");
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
    let index = |args: &[&str]| {
        parse(&success(
            h.agent()
                .env_remove("RVW_SESSION")
                .arg("index")
                .args(args)
                .output()
                .unwrap(),
        ))
    };
    let revision = attached["commit"].as_str().unwrap();
    let same = [
        "attach",
        revision,
        "../index.scip",
        "--language",
        "prebuilt",
    ];
    assert_eq!(index(&same[..3]), attached);
    assert_eq!(index(&same), attached);
    h.rvw(&["config", "set", "index.max_occurrences=1"]);
    let refused = h.refused(&["index", "attach", revision, "../index.scip"]);
    assert!(
        refused["message"].as_str().unwrap().contains("(now 1)"),
        "{refused}"
    );
    agent.start("attach_index", args.clone());
    let reply = agent.mcp.as_mut().unwrap().receive();
    assert_eq!(reply["isError"], true);
    assert_eq!(
        parse(reply["content"][0]["text"].as_str().unwrap())["error"],
        refused
    );
    h.rvw(&["config", "unset", "index.max_occurrences"]);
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
    // No known producer, so the reply names the shared slot, and takes it back.
    assert_eq!(attached["language"], "prebuilt");
    let slot = json!({"repo":repo,"commit":revision,"language":attached["language"]});
    assert_eq!(agent.call("detach_index", slot)["removed"], true);
    assert_ne!(query(&clean["review_id"], "head")["badge"], "scip");
    assert_eq!(index(&["detach", revision])["removed"], false);
}

#[test]
#[ignore = "Live test in an isolated environment with rustup and network access"]
fn real_indexer_attaches_generated_sources() {
    let h = Home::repo();
    let root = h.root.path();
    let repo = root.join("repo");
    let build = |dir: &Path| {
        let run = |args: &[&str]| {
            let mut cmd = h.agent();
            for key in ["RUSTUP_HOME", "RUSTUP_TOOLCHAIN"] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            cmd.env("CARGO_HOME", root.join("cargo")).current_dir(dir);
            parse(&success(cmd.args(args).output().unwrap()))
        };
        let started = run(&["index", "build"]);
        let listing = run(&["index", "list", "--wait"]);
        let built = listing["builds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["id"] == started["build"]["id"])
            .unwrap();
        assert_eq!(built["state"], "attached", "{built}");
        assert_eq!(built["attached"]["tool"], "rust-analyzer", "{built}");
        assert!(built["attached"]["occurrences"].as_u64().unwrap() > 0);
    };
    fs::create_dir(repo.join("src")).unwrap();
    fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname='generated'\nversion='0.1.0'\nedition='2021'\n",
    )
    .unwrap();
    fs::write(repo.join(".gitignore"), "src/generated.rs\ntarget/\n").unwrap();
    fs::write(
        repo.join("src/lib.rs"),
        "mod generated; pub use generated::pick;",
    )
    .unwrap();
    let generated = repo.join("src/generated.rs");
    fs::write(&generated, "pub fn pick() {}").unwrap();
    fs::write(
        repo.join("build.rs"),
        r#"
        fn main() {
            println!("cargo:rerun-if-changed=always-missing");
            std::fs::write("src/generated.rs", "pub fn pick() {}").unwrap();
        }
    "#,
    )
    .unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "Generated source"]);
    for _ in 0..2 {
        let before = fs::metadata(&generated).unwrap().modified().unwrap();
        build(&repo);
        assert_ne!(
            before,
            fs::metadata(&generated).unwrap().modified().unwrap()
        );
        assert_eq!(h.rvw(&["index", "detach", "WORKTREE"])["removed"], true);
    }

    h.git(&[
        "clone",
        "-q",
        "--depth=1",
        "--branch=2.0.17",
        "--no-checkout",
        "https://github.com/dtolnay/thiserror.git",
        "../thiserror",
    ]);
    h.git(&[
        "-C",
        "../thiserror",
        "checkout",
        "-q",
        "72ae716e6d6a7f7fdabdc394018c745b4d39ca45",
    ]);
    let project = root.join("thiserror");
    build(&project);
    let generated_module = |dir: PathBuf| {
        fs::read_dir(dir.join("debug/build"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("thiserror-")
                    && entry.path().join("out/private.rs").is_file()
            })
    };
    assert!(
        generated_module(project.join("target"))
            || std::env::var_os("CARGO_BUILD_BUILD_DIR")
                .is_some_and(|dir| generated_module(dir.into()))
    );
}

#[test]
fn index_build_fetches_the_indexer_and_attaches_through_both_interfaces() {
    use sha2::Digest;
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    fs::write(repo.join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
    fs::write(repo.join("a.rs"), "fn add() {}\nfn go() { add() }\n").unwrap();
    // A name can hold a line break, which must not start a line of our output.
    let generated = "g\ne\u{2028}n\u{2029}erated.rs";
    fs::write(repo.join(".gitignore"), "g*erated.rs\n").unwrap();
    fs::write(repo.join(generated), "pub use crate::a::pick;").unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "Rust"]);
    // The released "indexer" writes the attach test's SCIP to its output.
    let fixture = h.root.path().join("fixture.scip");
    fs::write(&fixture, b"\x12\x28\x0a\x04a.rs\x12\x10\x0a\x03\0\x03\x06\x12\x07local 1\x18\x01\x12\x0e\x0a\x03\x01\x0a\x0d\x12\x07local 1\x12\x15\x0a\x13g\ne\xe2\x80\xa8n\xe2\x80\xa9erated.rs").unwrap();
    // With a file named slow in the repository it waits, leaving its pid.
    let pid = h.root.path().join("pid");
    let script = format!(
        "#!/bin/sh\nif [ -e \"$2/slow\" ]; then /bin/sleep 30 & echo $! > '{}'; wait; fi\n/bin/cp '{}' \"$4\"\nif [ -e \"$2/edit\" ]; then printf 'fn add() {{}}\\nfn go() {{ add() }} // changed\\n' > \"$2/a.rs\"; fi\n",
        pid.display(),
        fixture.display()
    );
    let mut gzip = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    gzip.write_all(script.as_bytes()).unwrap();
    let body = gzip.finish().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/{{version}}/{{platform}}.gz",
        listener.local_addr().unwrap()
    );
    let downloads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (served, count) = (body.clone(), downloads.clone());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 4096]);
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                served.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), &served].concat());
        }
    });
    let hash = format!("{:x}", sha2::Sha256::digest(&body));
    let platforms = [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
    ];
    let sha256: serde_json::Map<_, _> = platforms
        .iter()
        .map(|p| (p.to_string(), json!(hash)))
        .collect();
    let release = json!({"version":"test","url":url,"sha256":sha256});
    // A daemon whose PATH holds only Git builds with the caller's PATH.
    let git = h.root.path().join("git-only");
    fs::create_dir(&git).unwrap();
    let found = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap();
    symlink(found, git.join("git")).unwrap();
    success(
        h.command()
            .env("PATH", &git)
            .args(["index", "list"])
            .output()
            .unwrap(),
    );
    // A fresh CLI caller per command and one unnamed MCP connection.
    let mut command = h.agent();
    command.env_remove("RVW_SESSION");
    let mut mcp = Agent {
        home: &h,
        mcp: Some(Mcp::spawn(command)),
        pending: None,
    };
    let mut cli = Agent {
        home: &h,
        mcp: None,
        pending: None,
    };
    mcp.call(
        "change_settings",
        json!({"changes":[{"key":"index.rust","value":release}]}),
    );
    let settle = |agent: &mut Agent| {
        let builds =
            agent.call("list_indexers", json!({"repo":repo,"wait":true}))["builds"].clone();
        assert_eq!(builds.as_array().unwrap().len(), 1, "{builds}");
        builds[0].clone()
    };

    // With no cargo where the caller or rustup would put it, the build
    // fetches the indexer, then says what is missing.
    let empty = h.root.path().join("empty");
    fs::create_dir(&empty).unwrap();
    fs::write(empty.join("cargo"), "not executable").unwrap();
    let started = mcp.call(
        "build_index",
        json!({"repo":repo,"environment":{"PATH":empty}}),
    );
    assert_eq!(started["build"]["language"], "rust");
    let failed = settle(&mut mcp);
    assert_eq!(
        (&failed["state"], &failed["missing"]),
        (&json!("failed"), &json!("cargo, from a Rust toolchain"))
    );
    assert!(failed["supply"].as_str().unwrap().contains("rustup"));
    let index = |args: &[&str]| {
        parse(&success(
            h.agent()
                .env_remove("RVW_SESSION")
                .env("PATH", "../bin")
                .arg("index")
                .args(args)
                .output()
                .unwrap(),
        ))
    };
    let listed = index(&["list"])["indexers"][0].clone();
    assert_eq!(
        (&listed["installed"], &listed["version"]),
        (&json!(true), &json!("test"))
    );

    // Attachments belong to the snapshot across both interfaces.
    mcp.call(
        "attach_index",
        json!({"repo":repo,"commit":"HEAD","file":fixture}),
    );
    assert_eq!(index(&["detach", "HEAD"])["removed"], true);
    index(&[
        "attach",
        "HEAD",
        "../fixture.scip",
        "--language",
        "javascript",
    ]);
    mcp.call(
        "attach_index",
        json!({"repo":repo,"commit":"HEAD","file":fixture,"language":"python"}),
    );
    assert_eq!(
        index(&["detach", "HEAD", "--language", "typescript"])["removed"],
        true
    );
    assert_eq!(
        index(&["detach", "HEAD", "--language", "javascript"])["removed"],
        false
    );
    assert_eq!(
        mcp.call(
            "detach_index",
            json!({"repo":repo,"commit":"HEAD","language":"python"})
        )["removed"],
        true
    );

    // Supplied, the next build attaches to the working tree.
    let bin = h.root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("cargo"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(bin.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
    // Relative entries refer to the caller's working directory.
    let started = index(&["build"]);
    let built = &index(&["list", "--wait"])["builds"][0];
    assert_eq!(built["id"], started["build"]["id"]);
    assert_eq!(built["state"], "attached", "{built}");
    assert_eq!(built["attached"]["occurrences"], 2);
    let opener = git.join(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    fs::write(&opener, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
    let open = || {
        success(
            h.agent()
                .env("PATH", &git)
                .args([".", "--browser"])
                .output()
                .unwrap(),
        )
    };
    let text = open();
    assert!(text.contains("Precise index attached."), "{text}");
    assert!(!text.contains("rustup"));
    let review = h.rvw(&["submit", "--head", "WORKTREE"]);
    let answer = h.owner("navigation", json!({"review_id":review["review_id"],"revision":1,"action":"definition","path":"a.rs","side":"head","line":2,"column":12}));
    assert_eq!(answer["answer"]["badge"], "scip", "{answer}");

    // Asking again keeps that index; installing again fetches nothing.
    let again = mcp.call("build_index", json!({"repo":repo}))["build"].clone();
    assert_eq!(again["state"], "attached");
    assert_eq!(
        mcp.call("install_indexer", json!({"language":"rust"}))["indexer"]["installed"],
        true
    );
    assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Detach through each interface and immediately ask both, without restarting.
    for via_mcp in [false, true] {
        let removed = if via_mcp {
            mcp.call("detach_index", json!({"repo":repo,"commit":"WORKTREE"}))
        } else {
            index(&["detach", "WORKTREE"])
        };
        assert_eq!(removed["removed"], true);
        assert_eq!(index(&["list"])["builds"], json!([]));
        assert_eq!(
            mcp.call("list_indexers", json!({"repo":repo}))["builds"],
            json!([])
        );
        index(&["build"]);
        assert_eq!(settle(&mut mcp)["state"], "attached");
    }

    // The installed program belongs to the language, even across callers.
    assert_eq!(
        mcp.call("remove_indexer", json!({"language":"rust"}))["removed"],
        true
    );
    let install = ["install", "rust", "--environment", r#"{"PATH":"/usr/bin"}"#];
    assert_eq!(index(&install)["indexer"]["installed"], true);
    let list = |flag, value| {
        let args = ["index", "list", flag, value];
        let output = h.agent().args(args).output().unwrap();
        assert!(!output.status.success());
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    };
    assert!(list("--environment", "PATH=/x").contains("object of texts after --environment"));
    assert!(list("--environment", r#"{"PATH":5}"#).contains("object of texts"));
    let twice = h.root.path().join("twice.json");
    fs::write(&twice, r#"{"environment":{"PATH":"/a","PATH":"/b"}}"#).unwrap();
    assert!(list("--input", twice.to_str().unwrap()).contains("Duplicate field"));
    assert_eq!(index(&["remove", "rust"])["removed"], true);
    assert_eq!(
        mcp.call("install_indexer", json!({"language":"rust"}))["indexer"]["installed"],
        true
    );

    // A generated module is missing from the saved tree but can change
    // the resolution of names in it. Even the reader's warm cache must yield.
    fs::write(repo.join(generated), "pub use crate::b::pick;").unwrap();
    let stale = open();
    assert!(stale.contains("Missing cargo"), "{stale}");
    let with = std::env::join_paths([&git, &h.root.path().join("bin")]).unwrap();
    let stale = success(
        h.agent()
            .env("PATH", with)
            .args([".", "--browser"])
            .output()
            .unwrap(),
    );
    assert!(stale.contains("rvw index build"), "{stale}");
    assert!(
        stale.contains("navigation: Index out of date. g e n erated.rs changed. Def"),
        "{stale}"
    );
    let answer = h.owner("navigation", json!({"review_id":review["review_id"],"revision":1,"action":"definition","path":"a.rs","side":"head","line":2,"column":12}));
    assert_ne!(answer["answer"]["badge"], "scip", "{answer}");
    let start_build = |agent: &mut Agent| {
        agent.call(
            "build_index",
            json!({"repo":repo,"environment":{"PATH":bin}}),
        )["build"]
            .clone()
    };
    assert_eq!(start_build(&mut mcp)["state"], "installing");
    assert_eq!(settle(&mut cli)["state"], "attached");

    // The script changes a source after writing an otherwise usable export.
    fs::write(repo.join("edit"), "").unwrap();
    start_build(&mut cli);
    let result = settle(&mut mcp);
    assert_eq!(result["state"], "failed", "{result}");
    assert!(result["error"].as_str().unwrap().contains("Build again"));
    fs::remove_file(repo.join("edit")).unwrap();

    // Cancel a CLI build over MCP, then stop the daemon during the next build.
    fs::write(repo.join("slow"), "").unwrap();
    let start = Instant::now();
    for cancel in [true, false] {
        let started = index(&["build"]);
        while !pid.exists() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(20));
        }
        if cancel {
            let waited = Instant::now();
            let listing = index(&["list", "--wait", "1"]);
            assert_eq!(listing["builds"][0]["state"], "running", "{listing}");
            assert!((1..20).contains(&waited.elapsed().as_secs()));
            let cancelled = mcp.call("cancel_index_build", json!({"repo":repo}));
            assert_eq!(cancelled["build"]["id"], started["build"]["id"]);
            assert_eq!(settle(&mut mcp)["state"], "cancelled");
            fs::remove_file(&pid).unwrap();
        }
    }
    drop(mcp);
    h.stop();
    let pid: i32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    while kill_process(Pid::from_raw(pid).unwrap(), Signal::CONT).is_ok() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the indexer outlived the daemon"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut mcp = Agent {
        home: &h,
        mcp: Some(Mcp::new(&h)),
        pending: None,
    };

    assert!(
        h.refused(&["index", "cancel"])["message"]
            .as_str()
            .unwrap()
            .contains("No index build")
    );

    // A release that does not match its pin installs nothing.
    let mut changed = release.clone();
    changed["sha256"][platforms[0]] = json!("0".repeat(64));
    changed["sha256"][platforms[2]] = json!("0".repeat(64));
    changed["sha256"][platforms[1]] = json!("0".repeat(64));
    changed["sha256"][platforms[3]] = json!("0".repeat(64));
    mcp.call(
        "change_settings",
        json!({"changes":[{"key":"index.rust","value":changed}]}),
    );
    let refused = h.refused(&["index", "install", "rust"]);
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("pinned checksum"),
        "{refused}"
    );
    assert_eq!(h.rvw(&["index", "list"])["indexers"][0]["installed"], false);
    start_build(&mut mcp);
    let failed = settle(&mut cli);
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("pinned checksum"),
        "{failed}"
    );
    assert_eq!(h.rvw(&["index", "remove", "rust"])["removed"], true);
    // Hold a valid release just after its headers. Cancellation and shutdown
    // must close the socket even when the server never sends another byte.
    drop(mcp);
    for stop in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut stalled = release.clone();
        stalled["url"] = json!(format!(
            "http://{}/{{version}}/{{platform}}.gz",
            listener.local_addr().unwrap()
        ));
        cli.call(
            "change_settings",
            json!({"changes":[{"key":"index.rust","value":stalled}]}),
        );
        let (ready, pending) = std::sync::mpsc::channel();
        let len = body.len();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = BufReader::new(&stream);
            while request.read_line(&mut String::new()).unwrap() > 2 {}
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n").unwrap();
            ready.send(()).unwrap();
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        });
        assert_eq!(index(&["build"])["build"]["state"], "installing");
        pending.recv_timeout(Duration::from_secs(5)).unwrap();
        if stop {
            h.stop();
        } else {
            index(&["cancel"]);
            assert_eq!(
                index(&["list", "--wait"])["builds"][0]["state"],
                "cancelled"
            );
        }
        server.join().unwrap();
        assert_eq!(h.rvw(&["index", "list"])["indexers"][0]["installed"], false);
    }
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

#[test]
fn the_installed_binary_does_not_require_a_system_openssl() {
    let (tool, option) = if cfg!(target_os = "macos") {
        ("otool", "-L")
    } else {
        ("readelf", "-d")
    };
    let output = Command::new(tool)
        .args([option, env!("CARGO_BIN_EXE_rvw")])
        .output()
        .unwrap();
    assert!(output.status.success());
    let libraries = String::from_utf8(output.stdout).unwrap();
    for name in ["libssl.", "libcrypto."] {
        assert!(!libraries.contains(name), "{libraries}");
    }
}

#[test]
fn skipped_scip_source_preserves_definitions_and_marks_only_affected_uses() {
    let h = Home::repo();
    let repo = h.root.path().join("repo");
    let main =
        "import { calculate } from './core';\ncalculate();\nconst clean = 0;\nconst used = 0;\n";
    let mut core = "// core\nexport function calculate() { return used; }\n".to_owned();
    core.push_str(&" ".repeat((2 << 20) - core.len()));
    fs::write(repo.join("main.ts"), main).unwrap();
    fs::write(repo.join("core.ts"), &core).unwrap();
    h.git(&["add", "."]);
    h.git(&["commit", "-qm", "At the saved source limit"]);
    core.push('\n');
    fs::write(repo.join("core.ts"), &core).unwrap();
    h.git(&["commit", "-qam", "One byte over"]);

    fn field(tag: u8, bytes: &[u8]) -> Vec<u8> {
        let mut len = bytes.len();
        let mut result = vec![tag];
        while len >= 128 {
            result.push(len as u8 | 128);
            len >>= 7;
        }
        result.push(len as u8);
        result.extend(bytes);
        result
    }
    let site = |name: &str, line, column, def| {
        let key = format!("scip-typescript npm fixture 1 core/{name}.");
        let mut record = field(10, &[line, column, column + name.len() as u8]);
        record.extend(field(18, key.as_bytes()));
        record.extend([24, def]);
        field(18, &record)
    };
    let main = [
        field(10, b"main.ts"),
        site("calculate", 0, 9, 0),
        site("calculate", 1, 0, 0),
        site("clean", 2, 6, 1),
        site("used", 3, 6, 1),
    ]
    .concat();
    let core = [
        field(10, b"core.ts"),
        site("calculate", 1, 16, 1),
        site("calculate", 1, 16, 0),
        site("used", 1, 37, 0),
    ]
    .concat();
    let data = [field(18, &main), field(18, &core)].concat();
    fs::write(h.root.path().join("index.scip"), data).unwrap();
    for rev in ["HEAD~1", "HEAD"] {
        let result = h.rvw(&["index", "attach", rev, "../index.scip"]);
        assert_eq!(result["skipped"], usize::from(rev == "HEAD"), "{result}");
    }
    let review = h.rvw(&["submit", "--head", "HEAD", "--base", "HEAD~1"]);
    let query = |side: &str, action: &str, line, column| {
        let start = Instant::now();
        loop {
            let result=h.owner("navigation",json!({"review_id":review["review_id"],"revision":1,"action":action,"path":"main.ts","side":side,"line":line,"column":column}));
            if result["pending"] == false {
                return result;
            }
            // The daemon reads 2 MiB of names in the background for each side,
            // in an unoptimised build. Only a hang takes this long.
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    for (side, skipped) in [("base", false), ("head", true)] {
        query(side, "links", 1, 1);
        let result = query(side, "definition", 2, 1);
        let answer = &result["answer"];
        assert_eq!(answer["kind"], "jump", "{result}");
        assert_eq!(answer["target"]["path"], "core.ts");
        assert_eq!(answer["target"]["line"], if skipped { 1 } else { 2 });
        assert_eq!(
            answer["target"]["signature"]
                .to_string()
                .contains("too large"),
            skipped
        );
        let uses = query(side, "references", 2, 1);
        assert_eq!(
            uses["answer"]["targets"].as_array().unwrap().len(),
            2,
            "{uses}"
        );
        assert_eq!(uses["incomplete"], skipped, "{uses}");
        assert_eq!(query(side, "references", 3, 7)["incomplete"], false);
        let used = query(side, "definition", 4, 7);
        assert_eq!(used["answer"]["kind"], "jump", "{used}");
        assert_eq!(used["answer"]["target"]["path"], "main.ts");
        assert_eq!(query(side, "references", 4, 7)["incomplete"], skipped);
    }
}
