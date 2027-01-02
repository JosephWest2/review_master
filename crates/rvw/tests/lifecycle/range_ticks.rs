use super::{next::same_but_for_calls, *};

const FILE: &str = "one\ntwo\nthree\nfour\nfive\n";

fn setup() -> Home {
    let home = Home::repo();
    home.project("review.require_read=true");
    home.change("one\nold\nthree\nfour\nfive\n");
    home.change(FILE);
    home
}

/// The list as the reader's page has it, for a review or for a repository.
struct List<'a> {
    home: &'a Home,
    at: Value,
}
impl List<'_> {
    fn view(&self) -> Value {
        if self.at.get("repo").is_some() {
            let mut view = self.home.owner("get_reading_list", self.at.clone());
            view["items"] = view["list"]["items"].take();
            view
        } else {
            let mut view = self.home.owner("get_review", self.at.clone());
            view["items"] = view["revision"]["items"].take();
            view
        }
    }
    /// A tick on the first item, as its target stands now.
    fn request(&self, side: &str, index: usize, read: bool) -> Value {
        let mut request = self.at.clone();
        let view = self.view();
        if let Some(id) = view["list"].get("id") {
            request["list_id"] = id.clone();
        }
        let item = &view["items"][0];
        request["item"] = item["id"].clone();
        request["target"] = item["target"].clone();
        request["range"] = json!({"side":side,"index":index});
        request["read"] = json!(read);
        request
    }
    fn tick(&self, side: &str, index: usize, read: bool) {
        self.home
            .owner("check_range", self.request(side, index, read));
    }
    fn state(&self) -> (bool, Value) {
        let view = self.view();
        let partial = view["partial"].get("many").cloned().unwrap_or_default();
        (view["checks"]["many"].is_object(), partial)
    }
}

#[test]
fn ranges_are_ticked_one_by_one_and_agents_read_them() {
    let home = setup();
    let repo = home.root.path().join("repo");
    let mut agent = Agent {
        home: &home,
        mcp: Some(Mcp::new(&home)),
        pending: None,
    };
    let submitted = agent.call(
        "submit_review",
        json!({"repo":repo,"base":"HEAD~1","head":"HEAD","mode":"blocking","items":[
            {"id":"many","path":"f","lines":[[1,1],[4,5]],"base_lines":[[2,2]]},
            {"id":"single","path":"f","lines":[[3,3]]}
        ]}),
    );
    let id = &submitted["review_id"];
    let list = List {
        home: &home,
        at: json!({"review_id":id,"revision":1}),
    };
    let first = json!({"side":"head","index":0});
    list.tick("head", 0, true);
    assert_eq!(list.state(), (false, json!([first])));
    let mut status = agent.call("get_review", list.at.clone());
    let mut cli = home.rvw(&["status", id.as_str().unwrap()]);
    same_but_for_calls(&mut status, &mut cli, id);
    assert_eq!(
        status["revision"]["items"][0]["progress"],
        json!({"read":false,"ranges":[
            {"side":"head","index":0,"lines":[1,1],"read":true},
            {"side":"head","index":1,"lines":[4,5],"read":false},
            {"side":"base","index":0,"lines":[2,2],"read":false}
        ]})
    );
    assert!(status["revision"]["items"][1].get("progress").is_none());

    // Refused: another target, a range that is not there, a single range.
    let mut stale = list.request("head", 1, true);
    stale["target"]["lines"] = json!([[1, 1], [3, 5]]);
    home.owner_status("check_range", stale, 409);
    home.owner_status("check_range", list.request("head", 2, true), 400);
    let mut single = list.request("head", 0, true);
    single["item"] = json!("single");
    single["target"] = list.view()["items"][1]["target"].clone();
    home.owner_status("check_range", single.clone(), 400);
    assert_eq!(list.state(), (false, json!([first])));

    // Required reading waits for the last range, which checks the item off.
    home.owner("check_item", single);
    list.tick("head", 1, true);
    let approve = json!({"review_id":id,"revision":1,"option":"approve"});
    home.owner_status("respond", approve, 409);
    list.tick("base", 0, true);
    assert_eq!(list.state(), (true, Value::Null));
    // Clearing one range keeps the others.
    list.tick("head", 1, false);
    let left = json!([first, {"side":"base","index":0}]);
    assert_eq!(list.state(), (false, left));
    // The item's own box sets and clears every range.
    for read in [false, true, false] {
        home.owner("check_item", list.request("head", 0, read));
        assert_eq!(list.state(), (read, Value::Null));
    }
}

#[test]
fn range_ticks_last_while_the_target_and_its_code_stay_the_same() {
    let home = setup();
    let repo = home.root.path().join("repo");
    let mut agent = Agent {
        home: &home,
        mcp: None,
        pending: None,
    };
    let item = json!({"id":"many","path":"f","lines":[[1,1],[4,5]]});
    let mut noted = item.clone();
    noted["note"] = json!("Read this first");
    noted["section"] = json!("Start");
    let mut other = item.clone();
    other["lines"] = json!([[1, 1], [5, 5]]);
    let whole = json!({"id":"whole","path":"f"});
    let ticked = (false, json!([{"side":"head","index":0}]));
    let none = (false, Value::Null);

    agent.call(
        "set_reading_list",
        json!({"repo":repo,"quiet":true,"title":"Explore","items":[item,whole]}),
    );
    let list = List {
        home: &home,
        at: json!({"repo":repo}),
    };
    list.tick("head", 0, true);
    let read = agent.call("get_reading_list", list.at.clone());
    assert_eq!(read["items"][0]["progress"]["ranges"][0]["read"], true);
    let mut mcp = Mcp::new(&home);
    let mut call = |name: &str, arguments: Value| {
        mcp.send("tools/call", json!({"name":name,"arguments":arguments}));
        mcp.receive()
    };
    let same = call("get_reading_list", list.at.clone());
    assert_eq!(same["structuredContent"], read);
    // Agents cannot write what the reader has ticked.
    let mut written = item.clone();
    written["progress"] = read["items"][0]["progress"].clone();
    let refused = call(
        "set_reading_list",
        json!({"repo":repo,"quiet":true,"title":"Explore","items":[written,whole]}),
    );
    assert_eq!(refused["isError"], true);
    assert_eq!(list.state(), ticked);
    for (item, expected) in [(&noted, &ticked), (&other, &none)] {
        agent.call(
            "set_reading_list",
            json!({"repo":repo,"quiet":true,"title":"Explore","items":[item,whole]}),
        );
        assert_eq!(&list.state(), expected);
    }

    let submitted = agent.call(
        "submit_review",
        json!({"repo":repo,"base":"HEAD~1","head":"HEAD","items":[item]}),
    );
    let id = &submitted["review_id"];
    let at = |n: u32| List {
        home: &home,
        at: json!({"review_id":id,"revision":n}),
    };
    let mut amend = |n: u32, item: &Value| {
        agent.call(
            "amend_review",
            json!({"review_id":id,"revision":n,"items":[item]}),
        )
    };
    at(1).tick("head", 0, true);
    for (item, expected) in [(&noted, &ticked), (&other, &none), (&item, &none)] {
        amend(1, item);
        assert_eq!(&at(1).state(), expected);
    }

    // Revision 2 leaves the ranges alone, 3 moves them and 4 edits one.
    let revise = || {
        home.rvw(&["revise", id.as_str().unwrap(), "--head", "HEAD"]);
    };
    at(1).tick("head", 0, true);
    home.change(&FILE.replace("two", "second"));
    revise();
    assert_eq!(at(2).state(), ticked);
    at(2).tick("head", 1, true);
    at(2).tick("head", 1, false);
    let moved = format!("zero\n{FILE}");
    home.change(&moved);
    revise();
    assert_eq!(
        at(3).view()["items"][0]["target"]["lines"][0],
        json!([2, 2])
    );
    assert_eq!(at(3).state(), none);
    at(3).tick("head", 0, true);
    home.change(&moved.replace("four", "fourth"));
    revise();
    assert_eq!(at(4).state(), none);
    assert_eq!(at(2).state(), ticked);

    // An item the reader removes and adds again starts unticked.
    amend(4, &json!({"id":"other","path":"f"}));
    home.rvw(&["reading-list", "remove"]);
    agent.call(
        "set_reading_list",
        json!({"repo":repo,"quiet":true,"title":"Explore","items":[]}),
    );
    for list in [at(4), list] {
        let mut args = list.at.clone();
        args["items"] = json!([item]);
        args["item"] = json!("many");
        for _ in 0..2 {
            home.owner("add_items", args.clone());
            assert_eq!(list.state(), none);
            let mut tick = args.clone();
            let items = list.view()["items"].take();
            let added = items.as_array().unwrap().iter();
            let added = added.clone().find(|i| i["id"] == "many").unwrap();
            tick["target"] = added["target"].clone();
            if let Some(id) = list.view()["list"].get("id") {
                tick["list_id"] = id.clone();
            }
            tick["range"] = json!({"side":"head","index":0});
            tick["read"] = json!(true);
            home.owner("check_range", tick);
            assert_eq!(list.state(), ticked);
            home.owner("remove_own_item", args.clone());
        }
    }
}

/// Requests can arrive in another order than that of the clicks when a page goes away.
#[test]
fn a_late_choice_does_not_undo_the_one_after_it() {
    let home = setup();
    let items = r#"[{"id":"many","path":"f","lines":[[1,1],[4,5]]}]"#;
    let review = home.rvw(&[
        "submit", "--head", "HEAD", "--base", "HEAD~1", "--items", items,
    ]);
    let set = ["reading-list", "set", "--quiet", "--title", "Explore"];
    home.rvw(&[&set[..], &["--items", items]].concat());
    let repo = home.root.path().join("repo");
    for at in [
        json!({"repo":repo}),
        json!({"review_id":review["review_id"],"revision":1}),
    ] {
        let list = List { home: &home, at };
        let of = |page: &str, n: u32, read: bool| {
            let mut request = list.request("head", 0, read);
            request["page"] = json!(page);
            request["turn"] = json!(n);
            request
        };
        let ticked = json!([{"side":"head","index":0}]);
        home.owner("check_range", of("a", 2, false));
        home.owner("check_range", of("a", 1, true));
        assert_eq!(list.state().1, Value::Null);
        // Another window has numbers of its own, and a request can have none.
        home.owner("check_range", of("b", 1, true));
        assert_eq!(list.state().1, ticked);
        list.tick("head", 0, false);
        assert_eq!(list.state().1, Value::Null);
        // What a page sends as it goes has all that it had no answer to. One that is
        // refused does not stop the others.
        let mut gone = of("a", 4, true);
        gone["item"] = json!("gone");
        let choices = [of("a", 2, false), of("a", 3, false), gone, of("a", 5, true)];
        let choices = choices.map(|input| json!({"action":"check_range","input":input}));
        let answers = home.owner("choices", json!({"choices":choices}));
        assert!(answers[2]["error"].is_string() && answers[3]["answer"].is_object());
        home.owner("check_range", of("a", 3, false));
        assert_eq!(list.state().1, ticked);
    }
    // One that failed is not answered as saved when it comes again. It is stored then.
    let list = List {
        home: &home,
        at: json!({"repo":repo}),
    };
    list.tick("head", 0, false);
    let mut request = list.request("head", 0, true);
    request["turn"] = json!(1);
    let away = repo.with_extension("away");
    std::fs::rename(&repo, &away).unwrap();
    let again = json!({"shared":{"page":"c"},"choices":[{"action":"check_range","input":request}]});
    for _ in 0..2 {
        assert!(home.owner("choices", again.clone())[0]["error"].is_string());
    }
    std::fs::rename(&away, &repo).unwrap();
    assert!(home.owner("choices", again)[0]["answer"].is_object());
    assert_eq!(list.state().1, json!([{"side":"head","index":0}]));
    let mark = |n: u32, read: bool| {
        home.owner(
            "read_files",
            json!({"review_id":review["review_id"],"revision":1,"page":"a","turn":n,
                "mark":{"path":"f","read":read}}),
        )["files"]
            .take()
    };
    assert_eq!(mark(2, true), json!(["f"]));
    assert_eq!(mark(1, false), json!(["f"]));
    assert_eq!(mark(3, false), json!([]));
}

#[test]
fn a_tick_goes_when_its_range_holds_other_text() {
    let home = setup();
    let mut agent = Agent {
        home: &home,
        mcp: None,
        pending: None,
    };
    // Each revision selects the same rows in total, but range 1 holds others.
    for (before, after, lines, base_lines) in [
        (
            [
                "one\ntwo\nthree\nA\nB\nA\nB\nA\nold\n",
                "one\ntwo\nthree\nA\nB\nA\nB\nA\nnew\n",
            ],
            [
                "one\ntwo\nthree\nA\nB\nA\nB\nA\nold\n",
                "A\nB\nA\nB\nA\nnew\n",
            ],
            json!([[4, 4], [5, 5]]),
            json!([[6, 6]]),
        ),
        // Only the head range moves, only the base range, and both in a replacement.
        (
            ["one\nA\nB\nold\n", "one\nA\nB\nnew\n"],
            ["one\nA\nB\nold\n", "A\nB\nnew\n"],
            json!([[2, 2]]),
            json!([[2, 3]]),
        ),
        (
            ["one\nA\nB\nold\n", "one\nA\nB\nnew\n"],
            ["A\nB\nold\n", "one\nA\nB\nnew\n"],
            json!([[2, 3]]),
            json!([[2, 2]]),
        ),
        (
            ["A\nB\nend\n", "C\nD\nend\n"],
            ["one\nA\nB\nend\n", "one\nC\nD\nend\n"],
            json!([[2, 2]]),
            json!([[2, 2]]),
        ),
    ] {
        let items = json!(
            ["many", "read"]
                .map(|id| { json!({"id":id,"path":"f","lines":lines,"base_lines":base_lines}) })
        );
        let input = json!({"repo":home.root.path().join("repo"),"base":"HEAD~1","head":"HEAD","items":items});
        for text in before {
            home.change(text);
        }
        let id = &agent.call("submit_review", input)["review_id"];
        let at = |n: u32| List {
            home: &home,
            at: json!({"review_id":id,"revision":n}),
        };
        at(1).tick("head", 0, true);
        let mut read = at(1).request("head", 0, true);
        read["item"] = json!("read");
        home.owner("check_item", read);
        for text in after {
            home.change(text);
        }
        agent.call(
            "submit_revision",
            json!({"review_id":id,"base":"HEAD~1","head":"HEAD","items":items}),
        );
        assert_eq!(at(2).state(), (false, Value::Null), "{after:?}");
        assert!(at(2).view()["checks"]["read"].is_object(), "{after:?}");
    }
}

#[test]
fn entries_of_a_repository_list_follow_their_code() {
    let home = setup();
    let repo = home.root.path().join("repo");
    let mut agent = Agent {
        home: &home,
        mcp: None,
        pending: None,
    };
    let write = |text: &str| std::fs::write(repo.join("f"), text).unwrap();
    // The page shows a version of its own, and agents read the files as they are.
    let page = || home.owner("explore", json!({"path":repo}))["exploration_id"].clone();
    let shown = |id: &Value| {
        let view = home.owner("get_exploration", json!({"exploration_id":id}));
        view["revision"]["items"][0].clone()
    };
    let mut set = |items: Value| {
        agent.call(
            "set_reading_list",
            json!({"repo":repo,"quiet":true,"title":"Explore","items":items}),
        )["items"][0]
            .take()
    };
    let read = || {
        let list = home.rvw(&["reading-list", "get", "--repo", repo.to_str().unwrap()]);
        list["items"][0].clone()
    };
    let sent = |item: &Value| {
        let mut item = item.clone();
        for name in ["added_by", "progress"] {
            item.as_object_mut().unwrap().remove(name);
        }
        json!([item])
    };
    let lines = json!([[1, 1], [4, 5]]);
    set(json!([{"id":"many","path":"f","lines":lines}]));
    let before = page();

    write(&format!("a\nb\nc\n{FILE}"));
    let moved = json!([[4, 4], [7, 8]]);
    let after = page();
    assert_eq!(shown(&before)["target"]["lines"], lines);
    assert_eq!(shown(&after)["target"]["lines"], moved);
    assert!(shown(&after).get("origin").is_none());
    assert_eq!(read()["lines"], moved);
    // A tick on the lines that the page shows counts, and one on other lines does not.
    let mut tick = json!({"repo":repo,"list_id":"rl_1","exploration_id":after,"item":"many","read":true,
        "range":{"side":"head","index":0},"target":shown(&after)["target"]});
    home.owner("check_range", tick.clone());
    // Nor on the numbers that the list was written with, which are other code by now.
    for other in [json!([[4, 4], [6, 8]]), lines.clone()] {
        tick["target"]["lines"] = other;
        home.owner_status("check_range", tick.clone(), 409);
    }
    let ticked = || read()["progress"]["ranges"][0]["read"] == true;
    assert!(ticked());
    // An agent that sends back what it read changes nothing.
    assert_eq!(set(sent(&read()))["lines"], moved);
    assert!(ticked());

    // A line inside a range can change. Without its first or last line it is gone.
    write("a\none\ntwo\nthree\nfour\nand\nfive\n");
    assert_eq!(read()["lines"], json!([[2, 2], [5, 7]]));
    write("a\none\ntwo\nthree\nother\nfive\n");
    let part = read();
    assert_eq!(part["lines"], json!([[2, 2], [7, 8]]));
    assert_eq!(part["gone"], json!([1]));
    assert_eq!(shown(&page())["target"]["gone"], json!([1]));
    set(sent(&part));
    assert_eq!(read(), part);
    write("two\nthree\nother\n");
    let lost = read();
    assert_eq!((&lost["missing"], &lost["lines"]), (&json!(true), &moved));
    assert_eq!(shown(&page())["target"]["missing"], true);
    set(sent(&lost));
    assert_eq!(read(), lost);
    // The same numbers without the mark are new lines.
    write("new\nmore\nand\nmore\nagain\nand\non\nand\non\n");
    assert_eq!(read()["missing"], true);
    let list = home.rvw(&["reading-list", "get", "--repo", repo.to_str().unwrap()]);
    let mut again = sent(&list["items"][0]);
    again[0].as_object_mut().unwrap().remove("missing");
    assert_eq!(set(again)["lines"], moved);
    assert!(read().get("missing").is_none());
    write(FILE);
    set(json!([{"id":"many","path":"f","lines":lines}]));
    home.owner(
        "check_range",
        json!({"repo":repo,"list_id":"rl_1","item":"many","read":true,
        "range":{"side":"head","index":0},"target":{"path":"f","lines":lines}}),
    );
    write(FILE);
    assert_eq!(read()["lines"], lines);
    assert!(read().get("missing").is_none());
    assert!(ticked());
    std::fs::rename(repo.join("f"), repo.join("g")).unwrap();
    assert_eq!(read()["path"], "g");
    assert_eq!(shown(&page())["target"]["path"], "g");
    std::fs::remove_file(repo.join("g")).unwrap();
    assert_eq!(read()["missing"], true);
}

#[test]
fn an_entry_takes_in_no_neighbour() {
    let home = setup();
    let path = home.root.path().join("repo/f");
    let after = |old: &str, lines: [usize; 2], new: &str| {
        std::fs::write(&path, old).unwrap();
        let items = json!([{"path":"f","lines":[lines]}]).to_string();
        home.rvw(&[
            "reading-list",
            "set",
            "--quiet",
            "--title",
            "List",
            "--items",
            &items,
        ]);
        std::fs::write(&path, new).unwrap();
        let list = home.rvw(&["reading-list", "get"]);
        list["items"][0]["lines"][0].clone()
    };
    let total = "function total(prices, tax) {\n  const sum = add(prices);\n";
    let main = "\nfunction main() {\n  show(total([1], 2));\n}\n";
    let round = "\nfunction round(value) {\n  return Math.round(value);\n}\n";
    let old = format!("{total}  return sum + tax;\n}}\n{main}");
    let new = format!("{total}  return round(sum + tax);\n}}\n{round}{main}");
    assert_eq!(after(&old, [1, 4], &new), json!([1, 4]));
    // Nor at its start, where another test begins in the same way.
    let test = |name: &str, body: &str| {
        format!("    #[test]\n    fn {name}() {{\n        {body}\n    }}\n\n")
    };
    let old = test("adds", "check(1);\n        more();");
    let new = test("counts", "count();") + &test("adds_up", "check(1);\n        more();");
    assert_eq!(after(&old, [1, 5], &new), json!([6, 10]));
    // Nor when some of its lines moved there.
    let old = "fn all() {\n    one();\n    two();\n    three();\n}\n";
    let new =
        "fn all() {\n    one();\n    two();\n    last();\n}\n\nfn last() {\n    three();\n}\n";
    assert_eq!(after(old, [1, 5], new), json!([1, 5]));
    // Nor when most of them did.
    let old = "fn a() {\n    one();\n    two();\n    three();\n    four();\n}\n";
    let new = "fn a() {\n    one();\n    help();\n}\n\nfn help() {\n    two();\n    three();\n    four();\n}\n";
    assert_eq!(after(old, [1, 6], new), json!([1, 4]));
    // Nor when only the comment above it is found there.
    let old = "// Adds\nfn a() {\n    one();\n    two();\n}\n";
    let new = format!("// Adds\nfn b() {{\n    three();\n}}\n\n{}", &old[8..]);
    assert_eq!(after(old, [1, 5], &new), json!([1, 9]));
    // A blank line at its end is like any other one.
    let old = "fn all() {\n    one();\n    two();\n}\n\nfn next() {}\n";
    let new = old.replace("one();", "one();\n\n");
    assert_eq!(after(old, [1, 5], &new), json!([1, 7]));
}

#[test]
fn an_entry_that_cannot_be_read_keeps_its_lines() {
    let home = setup();
    let repo = home.root.path().join("repo");
    let git = |args: &[&str]| home.git(args);
    let write = |name: &str, text: &str| std::fs::write(repo.join(name), text).unwrap();
    let set = |items: Value| {
        let items = items.to_string();
        home.rvw(&[
            "reading-list",
            "set",
            "--quiet",
            "--title",
            "List",
            "--items",
            &items,
        ])
    };
    let get = || {
        let list = home.rvw(&["reading-list", "get"]);
        let items = list["items"].as_array().unwrap().clone();
        let of = |i: &Value| {
            (
                i["path"].clone(),
                i["lines"][0].clone(),
                i["missing"] == true,
            )
        };
        items.iter().map(of).collect::<Vec<_>>()
    };
    // Both branches change the same line of a file.
    let conflict = |name: &str| {
        git(&["tag", "-f", "base"]);
        for branch in ["theirs", "ours"] {
            git(&["checkout", "-q", "-B", branch, "base"]);
            write(name, &FILE.replace("two", branch));
            git(&["commit", "-qam", branch]);
        }
        git(&["read-tree", "-m", "base", "ours", "theirs"]);
    };
    for name in ["k", "gone", "other"] {
        write(name, FILE);
    }
    git(&["add", "."]);
    git(&["commit", "-qm", "files"]);
    let items =
        json!([{"id":"f","path":"f","lines":[[3,4]]},{"id":"k","path":"k","lines":[[3,4]]}]);
    set(items.clone());
    conflict("f");
    write("k", &format!("zero\n{FILE}"));
    let here = |path: &str, lines: [usize; 2]| (json!(path), json!(lines), false);
    // Until it is over all of them stay, and the list can be read and set.
    assert_eq!(get(), [here("f", [3, 4]), here("k", [3, 4])]);
    set(json!([{"id":"k","path":"k","lines":[[4,5]]}]));
    assert_eq!(get(), [here("k", [4, 5])]);
    git(&["reset", "-q"]);
    // Set meanwhile, it goes to none of the files like it when its own goes.
    std::fs::remove_file(repo.join("k")).unwrap();
    assert_eq!(get(), [(json!("k"), json!([4, 5]), true)]);

    // One in a file of no entry, while a listed file has gone.
    write("k", FILE);
    set(json!([{"id":"k","path":"k","lines":[[3,4]]},{"id":"g","path":"gone","lines":[[1,2]]}]));
    conflict("other");
    write("k", &format!("zero\n{FILE}"));
    std::fs::remove_file(repo.join("gone")).unwrap();
    assert_eq!(get(), [here("k", [3, 4]), here("gone", [1, 2])]);
    git(&["reset", "-q"]);
    let left = [here("k", [4, 5]), (json!("gone"), json!([1, 2]), true)];
    assert_eq!(get(), left);

    // Git drops the commit that the page showed.
    write("k", FILE);
    let late = FILE.replace("five", "a text of its own");
    write("late", &late);
    git(&["add", "."]);
    git(&["commit", "-qm", "late"]);
    set(json!([]));
    let page = home.owner("explore", json!({"path":repo}))["exploration_id"].clone();
    let items = json!([{"path":"late","lines":[[3,4]]}]);
    home.owner(
        "add_items",
        json!({"repo":repo,"exploration_id":page,"items":items}),
    );
    write("late", &format!("zero\n{late}"));
    git(&["commit", "-qa", "--amend", "-m", "later"]);
    git(&["reflog", "expire", "--expire=now", "--all"]);
    git(&["gc", "-q", "--prune=now"]);
    assert_eq!(get(), [here("late", [4, 5])]);
}

#[test]
fn an_entry_sent_back_keeps_its_place_and_a_new_one_does_not() {
    let home = setup();
    let repo = home.root.path().join("repo");
    let git = |args: &[&str]| home.git(args);
    let write = |name: &str, text: &str| std::fs::write(repo.join(name), text).unwrap();
    let set = |items: Value| {
        let items = items.to_string();
        home.rvw(&[
            "reading-list",
            "set",
            "--quiet",
            "--title",
            "List",
            "--items",
            &items,
        ]);
    };
    let k = |lines: Value| json!({"id":"k","path":"k","lines":lines});
    let get = || {
        let list = home.rvw(&["reading-list", "get"]);
        let item = list["items"].as_array().unwrap().last().unwrap().clone();
        let ticked = item["progress"]["ranges"][0]["read"] == true;
        (item["lines"].clone(), ticked)
    };
    write("k", FILE);
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    let stored = json!([[1, 1], [3, 4]]);
    let moved = json!([[2, 2], [4, 5]]);
    set(json!([{"id":"f","path":"f","lines":[[3,4]]}, k(stored.clone())]));
    home.owner(
        "check_range",
        json!({"repo":repo,"list_id":"rl_1","item":"k","read":true,
        "range":{"side":"head","index":0},"target":{"path":"k","lines":stored}}),
    );

    // During a conflict in another file, an agent reads the stored lines and sends them back.
    git(&["tag", "base"]);
    for branch in ["theirs", "ours"] {
        git(&["checkout", "-q", "-B", branch, "base"]);
        write("f", &FILE.replace("two", branch));
        git(&["commit", "-qam", branch]);
    }
    git(&["read-tree", "-m", "base", "ours", "theirs"]);
    write("k", &format!("zero\n{FILE}"));
    assert_eq!(get(), (stored.clone(), true));
    set(json!([k(stored.clone())]));
    git(&["reset", "-q"]);
    assert_eq!(get(), (moved.clone(), true));

    // Sent when the list says others, the stored lines are a new place in the file as it is.
    set(json!([k(stored.clone())]));
    assert_eq!(get(), (stored, false));
    write("k", &format!("more\nzero\n{FILE}"));
    assert_eq!(get(), (moved, false));
}

#[test]
fn an_entry_goes_to_no_file_that_was_there_before() {
    let home = setup();
    let repo = home.root.path().join("repo");
    let part = |name: &str| {
        let lines = (1..=12).map(|n| format!("  const part{n} = style({n});\n"));
        format!(
            "export function {name}() {{\n{}}}\n",
            lines.collect::<String>()
        )
    };
    let names = ["button.tsx", "link.tsx", "press.tsx"];
    let get = || home.rvw(&["reading-list", "get"])["items"][0].clone();
    for page in [true, false] {
        std::fs::write(repo.join(names[0]), part("Button")).unwrap();
        std::fs::write(repo.join(names[1]), part("Link")).unwrap();
        home.git(&["add", "."]);
        home.git(&["commit", "-qm", "parts", "--allow-empty"]);
        let items = json!([{"path":names[0],"lines":[[4,8]]}]);
        home.rvw(&[
            "reading-list",
            "set",
            "--quiet",
            "--title",
            "List",
            "--items",
            "[]",
        ]);
        if page {
            let page = home.owner("explore", json!({"path":repo}))["exploration_id"].clone();
            let add = json!({"repo":repo,"exploration_id":page,"items":items});
            home.owner("add_items", add);
        } else {
            let items = items.to_string();
            home.rvw(&[
                "reading-list",
                "set",
                "--quiet",
                "--title",
                "List",
                "--items",
                &items,
            ]);
        }
        std::fs::remove_file(repo.join(names[0])).unwrap();
        let gone = get();
        assert_eq!(
            (&gone["path"], &gone["missing"]),
            (&json!(names[0]), &json!(true))
        );
        // Renamed with an edit, it is found, and not the older one.
        let renamed = part("Press").replace("style(12)", "style(120)");
        std::fs::write(repo.join(names[2]), format!("// New\n{renamed}")).unwrap();
        let moved = get();
        assert_eq!(
            (&moved["path"], &moved["lines"]),
            (&json!(names[2]), &json!([[5, 9]]))
        );
        std::fs::remove_file(repo.join(names[2])).unwrap();
    }
}

#[test]
fn a_damaged_store_is_logged_and_leaves_the_entries() {
    let home = setup();
    let path = home.root.path().join("repo/f");
    let text = "a text\nof its own\nin the store\n";
    std::fs::write(&path, text).unwrap();
    let items = json!([{"path":"f","lines":[[1,2]]},{"path":"f","lines":[[2,3]]}]).to_string();
    home.rvw(&[
        "reading-list",
        "set",
        "--quiet",
        "--title",
        "List",
        "--items",
        &items,
    ]);
    std::fs::write(&path, format!("new\n{text}")).unwrap();
    let mut damaged = 0;
    let mut folders = vec![home.data().join("objects")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if std::fs::read(&path).unwrap() == text.as_bytes() {
                std::fs::write(&path, "damaged").unwrap();
                damaged += 1;
            }
        }
    }
    assert_eq!(damaged, 1);
    let list = home.rvw(&["reading-list", "get"]);
    let lines = |i: usize| list["items"][i]["lines"].clone();
    assert_eq!([lines(0), lines(1)], [json!([[1, 2]]), json!([[2, 3]])]);
    let log = std::fs::read_to_string(home.data().join("daemon.log")).unwrap();
    assert_eq!(log.matches("keep their old lines").count(), 1, "{log}");
}
