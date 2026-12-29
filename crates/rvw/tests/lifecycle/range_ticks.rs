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
        let item = &self.view()["items"][0];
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
        json!({"repo":repo,"title":"Explore","items":[item,whole]}),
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
        json!({"repo":repo,"title":"Explore","items":[written,whole]}),
    );
    assert_eq!(refused["isError"], true);
    assert_eq!(list.state(), ticked);
    for (item, expected) in [(&noted, &ticked), (&other, &none)] {
        agent.call(
            "set_reading_list",
            json!({"repo":repo,"title":"Explore","items":[item,whole]}),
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
        json!({"repo":repo,"title":"Explore","items":[]}),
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
            tick["range"] = json!({"side":"head","index":0});
            tick["read"] = json!(true);
            home.owner("check_range", tick);
            assert_eq!(list.state(), ticked);
            home.owner("remove_own_item", args.clone());
        }
    }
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
            json!({"repo":repo,"title":"Explore","items":items}),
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
    let mut tick = json!({"repo":repo,"exploration_id":after,"item":"many","read":true,
        "range":{"side":"head","index":0},"target":shown(&after)["target"]});
    home.owner("check_range", tick.clone());
    tick["target"]["lines"] = json!([[4, 4], [6, 8]]);
    home.owner_status("check_range", tick, 409);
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
    assert_eq!(part["lines"], json!([[2, 2], [4, 5]]));
    assert_eq!(part["gone"], json!([1]));
    assert_eq!(shown(&page())["target"]["gone"], json!([1]));
    set(sent(&part));
    assert_eq!(read(), part);
    write("two\nthree\nother\n");
    let lost = read();
    assert_eq!(
        (&lost["missing"], &lost["lines"]),
        (&json!(true), &json!([[1, 1], [4, 5]]))
    );
    assert_eq!(shown(&page())["target"]["missing"], true);
    set(sent(&lost));
    assert_eq!(read(), lost);
    // The same numbers without the mark are new lines.
    write("new\nmore\nand\nmore\nagain\n");
    assert_eq!(read()["missing"], true);
    let list = home.rvw(&["reading-list", "get", "--repo", repo.to_str().unwrap()]);
    let mut again = sent(&list["items"][0]);
    again[0].as_object_mut().unwrap().remove("missing");
    assert_eq!(set(again)["lines"], lines);
    assert!(read().get("missing").is_none());
    write(FILE);
    set(json!([{"id":"many","path":"f","lines":lines}]));
    home.owner(
        "check_range",
        json!({"repo":repo,"item":"many","read":true,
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
