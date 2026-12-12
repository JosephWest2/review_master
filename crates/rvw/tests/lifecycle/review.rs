use super::*;
use rvw_server::operations::{Action, OPERATIONS};
use serde_json::{Value, json};

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| panic!("Invalid JSON: {text}"))
}

impl Home {
    fn agent(&self) -> Command {
        let mut cmd = self.command();
        cmd.env("PATH", std::env::var_os("PATH").unwrap())
            .env("RVW_SESSION", "author")
            .env("XDG_CONFIG_HOME", self.root.path().join("config"))
            .env("XDG_CACHE_HOME", self.root.path().join("cache"))
            .env("XDG_STATE_HOME", self.root.path().join("state"))
            .current_dir(self.root.path().join("repo"));
        cmd
    }
    fn repo() -> Self {
        let home = Home::new();
        fs::create_dir(home.root.path().join("repo")).unwrap();
        home.git(&["init", "-q", "-b", "main"]);
        home.change("before");
        home.change("after");
        home
    }
    fn git(&self, args: &[&str]) {
        success(
            Command::new("git")
                .current_dir(self.root.path().join("repo"))
                .env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap())
                .env("HOME", self.root.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "maintenance.auto=false",
                    "-c",
                    "gc.auto=0",
                ])
                .args(args)
                .output()
                .unwrap(),
        );
    }
    fn change(&self, text: &str) {
        fs::write(self.root.path().join("repo/f"), text).unwrap();
        self.git(&["add", "f"]);
        self.git(&["commit", "-qm", "change"]);
    }
    fn secret(&self, name: &str) -> String {
        fs::read_to_string(self.data().join(name)).unwrap()
    }
    fn post(&self, path: &str, headers: &str, body: &str) -> String {
        let address = self.connect().1;
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(stream,"POST /{path} HTTP/1.1\r\nHost: {address}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }
    fn pair(&self) -> String {
        let (mut socket, addr) = self.connect();
        socket.write_all(b"pair \n").unwrap();
        let mut file = String::new();
        socket.read_to_string(&mut file).unwrap();
        let path = self.data().join(file.trim());
        let text = fs::read_to_string(&path).unwrap();
        let ticket = text.split_once('#').unwrap().1.split('/').next().unwrap();
        let reply = self.post("pair", &format!("Origin: http://{addr}\r\n"), ticket);
        assert!(!reply.to_ascii_lowercase().contains("set-cookie"));
        assert!(!path.exists());
        parse(reply.split_once("\r\n\r\n").unwrap().1)["session"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn owner(&self, action: &str, args: Value) -> Value {
        let result = self.post(
            &format!("owner/{action}"),
            &format!(
                "Origin: http://{}\r\nX-Rvw-Browser: {}\r\n",
                self.connect().1,
                self.pair()
            ),
            &args.to_string(),
        );
        assert!(result.starts_with("HTTP/1.1 200"), "{result}");
        parse(result.split_once("\r\n\r\n").unwrap().1)
    }
    fn gate(&self, expected: bool) {
        let out = self
            .agent()
            .env_remove("RVW_SESSION")
            .current_dir(self.root.path().join("repo/sub"))
            .args(["gate", "HEAD"])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(if expected { 0 } else { 1 }),
            "{out:?}"
        );
        assert_eq!(
            parse(&String::from_utf8(out.stdout).unwrap())["allowed"],
            expected
        );
    }
}

struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u32,
}
use std::process::{ChildStdin, ChildStdout};
impl Mcp {
    fn new(home: &Home) -> Self {
        let mut child = home
            .agent()
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            id: 0,
        }
    }
    fn send(&mut self, method: &str, mut params: Value) {
        self.id += 1;
        params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}});
        writeln!(
            self.input,
            "{}",
            json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params})
        )
        .unwrap();
    }
    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let msg = parse(&line);
        assert_eq!(msg["id"], self.id, "{msg}");
        assert_eq!(msg["result"]["resultType"], "complete", "{msg}");
        msg["result"].clone()
    }
}
impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Agent<'a> {
    home: &'a Home,
    mcp: Option<Mcp>,
    pending: Option<Child>,
}
impl Agent<'_> {
    fn start(&mut self, name: &str, args: Value) {
        if let Some(m) = self.mcp.as_mut() {
            m.send("tools/call", json!({"name":name,"arguments":args}));
        } else {
            let op = OPERATIONS.iter().find(|op| op.name == name).unwrap();
            let mut child = self
                .home
                .agent()
                .args(op.command.split(' '))
                .args(["--input", "-", "--json"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(child.stdin.take().unwrap(), "{args}").unwrap();
            self.pending = Some(child);
        }
    }
    fn finish(&mut self) -> Value {
        if let Some(m) = self.mcp.as_mut() {
            let result = m.receive();
            assert_eq!(result["isError"], false, "{result}");
            assert_eq!(
                result["structuredContent"],
                parse(result["content"][0]["text"].as_str().unwrap())
            );
            result["structuredContent"].clone()
        } else {
            parse(&success(
                self.pending.take().unwrap().wait_with_output().unwrap(),
            ))
        }
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.start(name, args);
        self.finish()
    }
}

#[test]
fn command_review() {
    run(false)
}
#[test]
fn stdio_review() {
    run(true)
}

fn run(stdio: bool) {
    let home = Home::repo();
    let mut agent = Agent {
        home: &home,
        mcp: stdio.then(|| Mcp::new(&home)),
        pending: None,
    };
    let sub = home.root.path().join("repo/sub");
    fs::create_dir(&sub).unwrap();
    let repo = if stdio { sub.to_str().unwrap() } else { "sub" };
    let guidelines = agent.call("get_guidelines", json!({"repo":repo}));
    assert_eq!(
        guidelines["option_sets"]["approve_or_reject"][0]["go_ahead"],
        true
    );
    let items = json!([{"path":"f","priority":"high","lines":[[1,1]],"note":"read this"}]);
    let submit = json!({"repo":repo,"base":"HEAD~1","head":"HEAD","mode":"blocking","title":"rvwb_","summary":"rvwt_","items":items,"key":"first"});
    let mut refused = submit.clone();
    refused["title"] = json!(format!("rvwt_{}", "b".repeat(64)));
    agent.start("submit_review", refused);
    let error = if let Some(m) = agent.mcp.as_mut() {
        let reply = m.receive();
        assert_eq!(reply["isError"], true);
        reply["content"][0]["text"].as_str().unwrap().to_owned()
    } else {
        let reply = agent.pending.take().unwrap().wait_with_output().unwrap();
        assert_eq!(reply.status.code(), Some(2));
        String::from_utf8(reply.stdout).unwrap()
    };
    assert!(error.contains("credential") && !error.contains("rvwt_"));
    let first = agent.call("submit_review", submit.clone());
    assert_eq!(first, agent.call("submit_review", submit));
    assert_eq!(first["review_id"], "rv_1");
    assert_eq!(first["revision"], 1);
    assert_eq!(first["mode"], "blocking");
    assert_eq!(first["stats"], json!({"files":1,"added":1,"removed":1}));
    assert_eq!(
        first["items"][0]["url"],
        format!("http://{}/r/rv_1/it_1", home.connect().1)
    );
    assert!(first["warnings"].is_array());
    let id = &first["review_id"];
    agent.call(
        "amend_review",
        json!({"review_id":id,"revision":1,"title":"Amended"}),
    );
    let added = agent.call(
        "add_items",
        json!({"review_id":id,"revision":1,"items":[{"path":"f","priority":"low"}]}),
    );
    assert_eq!(added["items"][0]["added_by"]["session"], "author");
    home.gate(false);
    agent.start("wait_for_feedback", json!({"reviews":[id]}));
    let thread=home.owner("comment",json!({"review_id":id,"revision":1,"intent":"must_fix","body":"Fix rvwt_ and rvwb_","anchor":{"path":"f","lines":[1,1]}}));
    let feedback = agent.finish();
    assert_eq!(feedback["events"][0]["type"], "thread.created");
    let threads = agent.call("list_reviews", json!({"repo":repo,"open_threads":true}));
    assert_eq!(threads["threads"][0]["id"], thread["thread_id"]);
    let answer = json!({"review_id":id,"revision":1,"option":"reject","note":"Change it"});
    home.owner("respond", answer);
    let response = agent.call(
        "wait_for_feedback",
        json!({"reviews":[id],"until":"response","cursor":feedback["cursor"]}),
    );
    assert_eq!(response["events"][0]["option"]["id"], "reject");
    let browser = response["events"][0]["browser_session"].as_i64().unwrap();
    let db = rusqlite::Connection::open(home.data().join("reviews.sqlite")).unwrap();
    let paired: i64=db.query_row("SELECT at FROM events WHERE name='browser.paired' AND json_extract(data,'$.browser_session')=?", [browser], |row|row.get(0)).unwrap();
    assert!(paired <= response["events"][0]["answered_at"].as_i64().unwrap());
    agent.call(
        "reply_to_thread",
        json!({"thread_id":thread["thread_id"],"body":"Fixed"}),
    );
    home.change("fixed");
    let second = agent.call(
        "submit_revision",
        json!({"review_id":id,"head":"HEAD","notes":"fixed","addresses":[thread["thread_id"]]}),
    );
    assert_eq!(second["revision"], 2);
    assert_eq!(
        second["base"]["requested_commit"],
        first["base"]["requested_commit"]
    );
    home.owner(
        "respond",
        json!({"review_id":id,"revision":2,"option":"approve"}),
    );
    home.gate(false);
    fs::create_dir_all(home.root.path().join("repo/crates")).unwrap();
    fs::write(home.root.path().join("repo/crates/rvwt_parser.rs"), "").unwrap();
    let list = agent.call(
        "set_reading_list",
        json!({"repo":repo,"title":"Tour rvwb_","items":[{"path":"crates/rvwt_parser.rs","priority":"high"}]}),
    );
    assert_eq!(
        Path::new(list["repo"].as_str().unwrap()),
        home.root.path().join("repo").canonicalize().unwrap()
    );
    let feed = agent.call("wait_for_feedback", json!({"repo":repo,"until":"any"}));
    assert!(
        feed["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["type"] == "reading_list.set")
    );
    assert_eq!(list, agent.call("get_reading_list", json!({"repo":repo})));
    agent.call("add_items", json!({"repo":repo,"items":items}));
    assert_eq!(
        agent.call("get_reading_list", json!({"repo":repo}))["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    agent.call("remove_reading_list", json!({"repo":repo}));
    let approval = agent.call(
        "wait_for_feedback",
        json!({"reviews":[id],"until":"response","cursor":response["cursor"]}),
    );
    assert_eq!(approval["events"][0]["option"]["go_ahead"], true);
    home.gate(true);
    let status = agent.call("get_review", json!({"review_id":id}));
    assert_eq!(status["review"]["status"], "responded");
    assert_eq!(status["review"]["title"], "Amended");
    assert_eq!(
        agent.call("list_reviews", json!({"repo":repo}))["reviews"][0],
        status["review"]
    );
    success(
        home.agent()
            .args(["sessions", "revoke", &browser.to_string()])
            .output()
            .unwrap(),
    );
    let history = parse(&success(
        home.agent()
            .args(["sessions", "--history"])
            .output()
            .unwrap(),
    ));
    let audit = history
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == browser)
        .unwrap();
    assert_eq!(audit["ended"], "revoked");
    assert_eq!(audit["responses"], json!([{"review_id":id,"revision":1}]));
    let other = agent.call("submit_review", json!({"repo":repo,"head":"HEAD"}));
    home.gate(false);
    agent.call("withdraw_review", json!({"review_id":other["review_id"]}));
    home.gate(true);
    home.change("unreviewed");
    home.gate(false);
}

#[test]
fn commands_http_and_tools_have_one_contract() {
    let home = Home::repo();
    success(home.agent().output().unwrap());
    let mut m = Mcp::new(&home);
    m.send("server/discover", json!({}));
    let discovery = m.receive();
    assert_eq!(discovery["supportedVersions"][0], "2026-07-28");
    m.send("tools/list", json!({}));
    let listing = m.receive();
    for reply in [&discovery, &listing] {
        assert_eq!(reply["ttlMs"], 0);
        assert_eq!(reply["cacheScope"], "private");
    }
    let tools = listing["tools"].clone();
    let response = home.post(
        "api/schema",
        &format!(
            "Authorization: Bearer {}\r\nX-Rvw-Session: test\r\n",
            home.secret("token")
        ),
        "{}",
    );
    let http = parse(response.split_once("\r\n\r\n").unwrap().1);
    assert_eq!(
        http["operations"].as_array().unwrap().len(),
        OPERATIONS.len()
    );
    assert_eq!(tools.as_array().unwrap().len(), OPERATIONS.len() - 1);
    for (op, schema) in OPERATIONS
        .iter()
        .zip(http["operations"].as_array().unwrap())
    {
        let cli = parse(&success(
            home.agent()
                .args(op.command.split(' '))
                .arg("--schema")
                .output()
                .unwrap(),
        ));
        assert_eq!(&cli, schema);
        assert_eq!(
            tools.as_array().unwrap().contains(schema),
            op.action != Action::Gate
        );
    }
    m.send(
        "tools/call",
        json!({"name":"get_review","arguments":{"review_id":"rv_1"}}),
    );
    assert_eq!(m.receive()["isError"], true);
    let mut legacy = Mcp::new(&home);
    for (id, method, params) in [
        (
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
        ),
        (2, "tools/list", json!({})),
    ] {
        writeln!(
            legacy.input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        legacy.output.read_line(&mut line).unwrap();
        let value = parse(&line);
        if id == 1 {
            assert_eq!(value["result"]["protocolVersion"], "2025-11-25");
            writeln!(
                legacy.input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .unwrap();
        } else {
            assert_eq!(value["result"]["tools"], tools);
        }
    }
}

#[test]
fn agents_and_browsers_have_distinct_credentials() {
    let home = Home::repo();
    let args = home.root.path().join("input.json");
    fs::write(&args, r#"{"head":"HEAD","mode":"non_blocking"}"#).unwrap();
    let result = success(
        home.agent()
            .env_remove("RVW_SESSION")
            .args(["submit", "--session", "test", "--input"])
            .arg(&args)
            .output()
            .unwrap(),
    );
    assert_eq!(parse(&result)["options"][0]["id"], "seen");
    let token = home.secret("token");
    let browser = home.pair();
    assert_ne!(token, browser);
    let check = |s: &str| assert!(!s.contains(&token) && !s.contains(&browser));
    check(&result);
    let bearer = format!("Authorization: Bearer {token}\r\n");
    let valid = format!("{bearer}X-Rvw-Session: test\r\n");
    let origin = format!("Origin: http://{}\r\n", home.connect().1);
    for (path, headers, code) in [
        ("owner/respond", format!("{valid}{origin}"), 401),
        (
            "owner/respond",
            format!("{origin}{origin}X-Rvw-Browser: {browser}\r\n"),
            401,
        ),
        (
            "owner/respond",
            format!("{origin}X-Rvw-Browser: {browser}\r\nX-Rvw-Browser: {browser}\r\n"),
            401,
        ),
        (
            "owner/respond",
            format!("X-Rvw-Browser: {browser}\r\n"),
            401,
        ),
        (
            "api/get_review",
            format!("{valid}X-Rvw-Browser: {browser}\r\n"),
            401,
        ),
        ("api/schema", bearer.clone(), 400),
        ("api/schema", format!("{bearer}X-Rvw-Session:   \r\n"), 400),
        (
            "owner/comment",
            format!("{valid}{origin}X-Rvw-Browser: {browser}\r\n"),
            401,
        ),
        (
            "owner/comment",
            format!("{origin}X-Rvw-Browser: {token}\r\n"),
            401,
        ),
        (
            "api/get_review",
            format!("Authorization: Bearer {browser}\r\nX-Rvw-Session: test\r\n"),
            401,
        ),
        ("api/get_review", bearer.clone(), 400),
        (
            "api/get_review",
            format!("{bearer}X-Rvw-Session:    \r\n"),
            400,
        ),
        (
            "api/get_review",
            format!("{valid}Origin: https://elsewhere.invalid\r\n"),
            403,
        ),
        ("api/remove_own_item", valid.clone(), 404),
        ("api/respond", valid.clone(), 404),
        ("api/check", valid.clone(), 404),
        (
            "api/get_review",
            format!("{bearer}X-Rvw-Session: {token}\r\n"),
            400,
        ),
    ] {
        let response = home.post(path, &headers, r#"{"review_id":"rv_1"}"#);
        check(&response);
        assert!(
            response.starts_with(&format!("HTTP/1.1 {code}")),
            "{path} {code}"
        );
    }
    let mismatch = home.post(
        "api/get_review",
        &valid,
        r#"{"review_id":"rv_1","caller":"another"}"#,
    );
    assert!(mismatch.starts_with("HTTP/1.1 400") && mismatch.contains("caller session"));
    for value in [&token, &browser, &format!("rvwt_{}", "a".repeat(64))] {
        let response = home.post(
            "api/amend_review",
            &valid,
            &json!({"review_id":"rv_1","revision":1,"title":value}).to_string(),
        );
        assert!(response.starts_with("HTTP/1.1 400"));
        assert!(response.contains("credential"), "{response}");
        check(&response);
        let response = home.post(
            "owner/comment",
            &format!("{origin}X-Rvw-Browser: {browser}\r\n"),
            &json!({"body":value}).to_string(),
        );
        assert!(response.starts_with("HTTP/1.1 400") && response.contains("credential"));
        check(&response);
    }
    check(&home.secret("daemon.log"));
    let db = rusqlite::Connection::open(home.data().join("reviews.sqlite")).unwrap();
    check(
        &db.query_row("SELECT group_concat(data) FROM events", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM scopes", [], |r| r.get::<_, i32>(0))
            .unwrap(),
        1
    );
}

#[test]
fn installation_preserves_existing_config_and_pairs_once_per_ticket() {
    use std::os::unix::fs::MetadataExt;
    let home = Home::repo();
    let root = home.root.path();
    let codex = root.join(".codex");
    let gemini = root.join(".gemini/config");
    fs::create_dir(&codex).unwrap();
    fs::create_dir_all(&gemini).unwrap();
    let toml = codex.join("config.toml");
    let settings = gemini.join("mcp_config.json");
    let original = "# comments stay\r\n[other]\r\nx = 1  # unknown\r\n[mcp_servers.other]\r\ncommand = 'other'";
    let json_text = r#"  { "mcpServers" : { "other": { "command": "other" } }, "z":1.00 } "#;
    fs::write(&toml, original).unwrap();
    fs::write(&settings, json_text).unwrap();
    fs::write(codex.join("auth.json"), "sentinel").unwrap();
    let launcher = root.join(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    fs::write(&launcher, "#!/bin/sh\nprintf '%s' \"$1\" > \"$HOME/url\"\n{ printf '%s\\n' \"$@\"; /usr/bin/env; } >> \"$HOME/trace\"\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let desktop = [
        ("KDE_SESSION_VERSION", "6"),
        ("DISPLAY", ":1"),
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=test"),
        ("XDG_CURRENT_DESKTOP", "KDE"),
        ("XDG_EXTRA", "test"),
    ];
    let run = |args: &[&str]| {
        success(
            home.agent()
                .env("PATH", root)
                .envs(desktop)
                .env("RVW_PRIVATE", "hidden")
                .args(args)
                .output()
                .unwrap(),
        )
    };
    assert_eq!(
        run(&["install", "--dry-run"]).matches("Would add").count(),
        2
    );
    assert!(!home.data().exists() && !root.join("url").exists());
    assert_eq!(fs::read_to_string(&toml).unwrap(), original);
    assert_eq!(fs::read_to_string(&settings).unwrap(), json_text);
    assert_eq!(run(&["install"]).matches("Added").count(), 2);
    let after = fs::read_to_string(&toml).unwrap();
    assert!(after.starts_with(original));
    let doc = toml_edit::Document::parse(after.as_str()).unwrap();
    assert_eq!(
        doc["mcp_servers"]["review_master"]["args"][0].as_str(),
        Some("mcp")
    );
    let data = fs::read_to_string(&settings).unwrap();
    let inserted = parse(&data)["mcpServers"]["review_master"].clone();
    assert_eq!(inserted["args"], json!(["mcp"]));
    assert_eq!(
        inserted["command"],
        doc["mcp_servers"]["review_master"]["command"]
            .as_str()
            .unwrap()
    );
    assert_eq!(
        data.replace(&format!("\"review_master\":{inserted},"), ""),
        json_text
    );
    let before = [&toml, &settings].map(|p| p.metadata().unwrap().ino());
    assert_eq!(run(&["install"]).matches("Unchanged").count(), 2);
    assert_eq!(
        before,
        [&toml, &settings].map(|p| p.metadata().unwrap().ino())
    );
    assert_eq!(
        fs::read_to_string(codex.join("auth.json")).unwrap(),
        "sentinel"
    );
    assert_eq!(codex.read_dir().unwrap().count(), 2);
    assert_eq!(gemini.read_dir().unwrap().count(), 1);
    let message = run(&["open", "rv_a"]);
    run(&["uninstall"]);
    assert_eq!(fs::read_to_string(&toml).unwrap(), original);
    assert_eq!(fs::read_to_string(&settings).unwrap(), json_text);
    let file = fs::read_to_string(root.join("url")).unwrap();
    let path = Path::new(&file);
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
    let html = fs::read_to_string(path).unwrap();
    let origin = format!("http://{}", home.connect().1);
    assert!(html.contains(&format!("{origin}/pair#")) && html.contains("/rv_a"));
    let ticket = html.split_once('#').unwrap().1.split('/').next().unwrap();
    let trace = fs::read_to_string(root.join("trace")).unwrap();
    assert!(message.contains(&file) && message.contains("Asked") && !message.contains("Opened"));
    for (k, v) in desktop {
        assert!(trace.lines().any(|line| line == format!("{k}={v}")));
    }
    assert!(!trace.contains("RVW_"));
    assert!(!trace.contains("rvwt_"));
    assert!(!trace.contains(ticket) && !trace.contains(&home.secret("token")));
    assert!(!home.secret("daemon.log").contains(ticket));
    let pair = || home.post("pair", &format!("Origin: {origin}\r\n"), ticket);
    let response = pair();
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(!response.to_lowercase().contains("set-cookie"));
    assert!(!path.exists());
    assert!(pair().starts_with("HTTP/1.1 401"));
}

#[test]
fn refusal_reads_the_body_even_when_headers_arrive_first() {
    let home = Home::new();
    success(home.command().output().unwrap());
    let address = home.connect().1;
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    write!(stream,"POST /api/schema HTTP/1.1\r\nHost: {address}\r\nOrigin: https://elsewhere.invalid\r\nContent-Length: 2\r\nConnection: close\r\n\r\n").unwrap();
    let mut byte = [0];
    let err = stream.peek(&mut byte).unwrap_err();
    assert!(matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ));
    stream.write_all(b"{}").unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 403"));
}

#[test]
fn partial_headers_have_a_deadline() {
    let home = Home::new();
    success(home.command().output().unwrap());
    let mut stream = TcpStream::connect(home.connect().1).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\nHost: ").unwrap();
    let mut bytes = vec![];
    stream.read_to_end(&mut bytes).unwrap();
}

#[test]
fn tool_inputs_are_objects_without_top_level_alternatives() {
    for op in OPERATIONS {
        let input = &op.tool()["inputSchema"];
        assert_eq!(input["type"], "object");
        for key in ["oneOf", "anyOf", "allOf"] {
            assert!(input.get(key).is_none(), "{} has {key}", op.name);
        }
    }
}

#[test]
fn hook_and_cli_flags() {
    let home = Home::repo();
    let out = home
        .agent()
        .env_remove("RVW_SESSION")
        .args(["gate", "HEAD"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let receipt = parse(&success(
        home.agent()
            .args(["submit", "--head", "HEAD", "--base", "null"])
            .output()
            .unwrap(),
    ));
    assert!(receipt["base"].is_null());
}

#[test]
fn repository_scope_and_errors() {
    let home = Home::repo();
    let root = home.root.path().join("repo");
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    let call =
        |cwd: &Path, args: &[&str]| home.agent().current_dir(cwd).args(args).output().unwrap();
    let submit = parse(&success(call(&sub, &["submit", "--head", "HEAD"])));
    let list = parse(&success(call(&root, &["list"])));
    assert_eq!(list["reviews"][0]["id"], submit["review_id"]);
    home.git(&["worktree", "add", "-q", "--detach", "../linked"]);
    assert_eq!(
        parse(&success(call(&home.root.path().join("linked"), &["list"])))["reviews"],
        json!([])
    );
    let plain = home.root.path().join("plain");
    fs::create_dir(&plain).unwrap();
    for path in [
        Path::new("/"),
        home.root.path(),
        &plain,
        &root.join("absent"),
    ] {
        let output = home
            .agent()
            .args(["list", "--repo"])
            .arg(path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
    let refused = call(home.root.path(), &["reading-list", "get"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stdout).contains("home directory"));
    success(call(
        &plain,
        &["reading-list", "set", "--title", "Explore", "--items", "[]"],
    ));
    let error = call(&root, &["submit", "--head", "absent"]);
    let message = String::from_utf8(error.stdout).unwrap();
    assert!(
        message.contains("missing local commit")
            && !message.contains("fatal:")
            && !message.contains("git rev-parse"),
        "{message}"
    );
    let mut m = Mcp::new(&home);
    m.send(
        "tools/call",
        json!({"name":"list_reviews","arguments":{"repo":"."}}),
    );
    assert!(
        m.receive()["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("absolute")
    );
}

#[test]
fn malformed_stdio_lines_do_not_end_the_session() {
    let home = Home::repo();
    let mut m = Mcp::new(&home);
    let mut oversized = br#"{"jsonrpc":"2.0","method":"ping","id":7}"#.to_vec();
    oversized.resize((2 << 20) + 1, b' ');
    for line in [vec![0xff], oversized] {
        m.input.write_all(&line).unwrap();
        m.input.write_all(b"\n").unwrap();
        let mut response = String::new();
        m.output.read_line(&mut response).unwrap();
        assert_eq!(parse(&response)["error"]["code"], -32700);
        if line.len() > 1 {
            assert!(response.contains("exceeds 2 MiB"));
        }
        m.send("ping", json!({}));
        m.receive();
    }
}

#[test]
fn browser_sessions_are_independent_and_revocable() {
    let home = Home::repo();
    success(home.agent().output().unwrap());
    let first = home.pair();
    let second = home.pair();
    assert_ne!(first, second);
    let sessions = |args: &[&str]| {
        parse(&success(
            home.agent().arg("sessions").args(args).output().unwrap(),
        ))
    };
    let list = sessions(&[]);
    assert_eq!(list.as_array().unwrap().len(), 2);
    let db = rusqlite::Connection::open(home.data().join("reviews.sqlite")).unwrap();
    let check = |key: &str, status: u16| {
        let response = home.post(
            "owner/respond",
            &format!(
                "Origin: http://{}\r\nX-Rvw-Browser: {key}\r\n",
                home.connect().1
            ),
            "{}",
        );
        assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
    };
    check(&first, 400);
    check(&second, 400);
    let bytes = fs::read(home.data().join("reviews.sqlite")).unwrap();
    for key in [&first, &second] {
        let secret = key.split_once('.').unwrap().1;
        assert!(!bytes.windows(secret.len()).any(|s| s == secret.as_bytes()));
        assert!(!list.to_string().contains(secret));
    }
    assert_eq!(
        sessions(&["revoke", &list[0]["id"].to_string()])["revoked"],
        1
    );
    check(&first, 401);
    check(&second, 400);
    db.execute("UPDATE browsers SET expires=0", []).unwrap();
    check(&second, 401);
    let last = home.pair();
    assert_eq!(sessions(&["revoke", "all"])["revoked"], 1);
    check(&last, 401);
    let history = sessions(&["--history"]);
    assert_eq!(history.as_array().unwrap().len(), 3);
    for (i, reason) in ["revoked", "expired", "revoked"].iter().enumerate() {
        let row = &history[i];
        assert_eq!(row["ended"], *reason);
        assert!(
            row["ended_at"].is_number()
                && row["last_used"].is_number()
                && row["paired_at"].is_number()
        );
        assert_eq!(row["responses"], json!([]));
    }
    assert_eq!(history[1]["ended_at"], 0);
    assert!(
        !history
            .to_string()
            .contains(first.split_once('.').unwrap().1)
    );
}

#[test]
fn stdio_empty_environment_and_shutdown() {
    let home = Home::repo();
    let mut child = home
        .agent()
        .env("RVW_SESSION", "")
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let message = |id, name: &str, args: Value| json!({"id":id,"jsonrpc":"2.0","method":"tools/call","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}},"name":name,"arguments":args}});
    let list = message(
        1,
        "list_reviews",
        json!({"caller":"named","repo":home.root.path().join("repo")}),
    );
    writeln!(input, "{list}").unwrap();
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(parse(&line)["result"]["isError"], false, "{line}");
    let wait = message(
        2,
        "wait_for_feedback",
        json!({"caller":"named","session":"other"}),
    );
    writeln!(input, "{wait}").unwrap();
    drop(input);
    line.clear();
    output.read_line(&mut line).unwrap();
    assert_eq!(
        parse(&line)["result"]["structuredContent"]["timed_out"],
        true
    );
    assert!(child.wait().unwrap().success());
}

#[test]
fn installation_plans_all_clients_and_repairs_and_removes_its_own_entries() {
    let home = Home::repo();
    let root = home.root.path();
    let codex = root.join("codex");
    let gemini = root.join("legacy/.gemini");
    let claude = root.join("claude");
    for dir in [&codex, &gemini, &claude] {
        fs::create_dir_all(dir).unwrap();
    }
    let toml = codex.join("config.toml");
    let settings = gemini.join("settings.json");
    let config = claude.join(".claude.json");
    let original = "\u{feff}{ \"other\":1.00 }";
    fs::write(&settings, original).unwrap();
    fs::write(&config, "{ // retained\n }").unwrap();
    let launcher = root.join(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    fs::write(&launcher, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let run = |args: &[&str]| {
        home.agent()
            .env("PATH", root)
            .env("CODEX_HOME", &codex)
            .env("GEMINI_CLI_HOME", root.join("legacy"))
            .env("CLAUDE_CONFIG_DIR", &claude)
            .args(args)
            .output()
            .unwrap()
    };
    let legacy = root.join("gemini");
    fs::write(&legacy, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&legacy, fs::Permissions::from_mode(0o700)).unwrap();
    let err = run(&["install"]);
    assert!(!err.status.success() && String::from_utf8_lossy(&err.stderr).contains("comments"));
    assert!(!String::from_utf8_lossy(&err.stdout).contains("Added"));
    assert!(!toml.exists() && !home.data().exists());
    assert_eq!(fs::read_to_string(&settings).unwrap(), original);
    fs::write(&config, r#"{"mcpServers":{"other":{}}}"#).unwrap();
    let message = success(run(&["install"]));
    assert!(message.contains("Verified") && message.contains("Restart Claude Code"));
    assert!(toml.exists());
    let contents = fs::read_to_string(&config).unwrap();
    let server = &parse(&contents)["mcpServers"]["review_master"];
    assert_eq!(server["type"], "stdio");
    assert_eq!(server["env"]["RVW_PORT"], "0");
    home.stop(); // Start from the registered entry alone, with Git on PATH.
    let mut shim = Command::new(server["command"].as_str().unwrap());
    shim.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap());
    for (key, value) in server["env"].as_object().unwrap() {
        shim.env(key, value.as_str().unwrap());
    }
    let mut shim = shim
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(shim.stdin.take().unwrap(),"{}",json!({"id":1,"jsonrpc":"2.0","method":"tools/call",
        "params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}},
            "name":"list_reviews","arguments":{"repo":root.join("repo"),"caller":"explicit"}}})).unwrap();
    assert_eq!(
        parse(&success(shim.wait_with_output().unwrap()))["result"]["isError"],
        false
    );
    assert_eq!(
        server["env"]["XDG_DATA_HOME"],
        home.data().parent().unwrap().to_str().unwrap()
    );
    let broken = contents.replace(server["command"].as_str().unwrap(), "/missing/rvw");
    fs::write(&config, broken).unwrap();
    success(run(&["install"]));
    assert_eq!(fs::read_to_string(&config).unwrap(), contents);
    assert!(
        fs::read_to_string(&settings)
            .unwrap()
            .starts_with('\u{feff}')
    );
    success(run(&["uninstall", "--dry-run"]));
    assert!(toml.exists());
    success(run(&["uninstall"]));
    assert!(!toml.exists(), "{:?}", fs::read_to_string(&toml));
    assert_eq!(fs::read_to_string(&settings).unwrap(), original);
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        r#"{"mcpServers":{"other":{}}}"#
    );
    fs::write(
        &config,
        r#"{"mcpServers":{"review_master":{"command":"custom"}}}"#,
    )
    .unwrap();
    success(run(&["install"]));
    success(run(&["uninstall"]));
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        r#"{"mcpServers":{"review_master":{"command":"custom"}}}"#
    );
}

#[test]
fn missing_and_failing_openers_leave_manual_instructions() {
    let home = Home::new();
    let root = home.root.path();
    fs::create_dir(root.join(".codex")).unwrap();
    fs::create_dir(root.join(".gemini")).unwrap();
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    for (command, reason) in [("install", "No such file"), ("open", "status")] {
        let output = home
            .command()
            .env("PATH", root)
            .arg(command)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        assert!(err.contains(opener) && err.contains(reason), "{err}");
        assert!(out.contains("pair-") && out.contains(".html") && !out.contains("rvwt_"));
        if command == "install" {
            assert!(err.contains("rvw open") && out.contains("Added"));
            assert!(root.join(".codex/config.toml").exists());
            assert!(!root.join(".gemini/settings.json").exists());
        }
        fs::write(root.join(opener), "#!/bin/sh\nexit 17\n").unwrap();
        fs::set_permissions(root.join(opener), fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn revoke_all_cancels_pending_pairing() {
    let home = Home::new();
    success(home.command().output().unwrap());
    let (mut socket, addr) = home.connect();
    socket.write_all(b"pair \n").unwrap();
    let mut file = String::new();
    socket.read_to_string(&mut file).unwrap();
    let html = home.secret(file.trim());
    let ticket = html.split_once('#').unwrap().1.split('/').next().unwrap();
    success(
        home.command()
            .args(["sessions", "revoke", "all"])
            .output()
            .unwrap(),
    );
    assert!(
        home.post("pair", &format!("Origin: http://{addr}\r\n"), ticket)
            .starts_with("HTTP/1.1 401")
    );
}

#[test]
fn repository_probe_reports_git_errors() {
    for (script, expected) in [
        ("exit 1", "Git failed"),
        ("exec /bin/sleep 20", "Git timed out"),
    ] {
        let home = Home::repo();
        let git = home.root.path().join("git");
        fs::write(&git,format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo git version 2.42.0; exit; fi\n{script}\n")).unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).unwrap();
        let output = home
            .agent()
            .env("PATH", home.root.path())
            .arg("list")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(expected),
            "{output:?}"
        );
    }
}

#[test]
fn idle_http_connections_leave_room_for_commands() {
    let home = Home::repo();
    let daemon = home.agent();
    let server = daemon.get_program().to_owned();
    let mut command = Command::new("/bin/sh");
    command
        .env_clear()
        .envs(daemon.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .current_dir(daemon.get_current_dir().unwrap())
        .args(["-c", "ulimit -n 80 && ulimit -Sn 40 && exec \"$0\" serve"])
        .arg(&server);
    let mut child = command.stderr(Stdio::piped()).spawn().unwrap();
    let mut ready = String::new();
    BufReader::new(child.stderr.as_mut().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert!(ready.contains("listening"), "{ready}");
    let addr = home.connect().1;
    let mut keep_alive = TcpStream::connect(addr).unwrap();
    keep_alive
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    write!(keep_alive, "GET /health HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut reader = BufReader::new(keep_alive);
    let mut line = String::new();
    while !line.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
    }
    assert!(line.contains("200 OK"));
    line.clear();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, "ok\n");
    let mut idle = Vec::new();
    for _ in 0..96 {
        let stream = TcpStream::connect(addr).unwrap();
        idle.push(stream);
    }
    let mut byte = [0];
    // A soft limit of 40 would admit only the keep-alive connection.
    idle[0]
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    assert!(matches!(
        idle[0].peek(&mut byte).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ));
    idle.last()
        .unwrap()
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    match idle.last().unwrap().peek(&mut byte) {
        Ok(0) => {}
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
        other => panic!("{other:?}"),
    }
    assert!(child.try_wait().unwrap().is_none());
    success(home.agent().arg("sessions").output().unwrap());
    success(home.agent().arg("list").output().unwrap());
    fs::create_dir(home.root.path().join("repo/sub")).unwrap();
    home.gate(false);
    let mut shim = Mcp::new(&home);
    shim.send(
        "tools/call",
        json!({"name":"list_reviews","arguments":{"repo":home.root.path().join("repo")}}),
    );
    assert_eq!(shim.receive()["isError"], false);
    assert_eq!(reader.read(&mut byte).unwrap(), 0);
    for stream in &mut idle {
        stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        assert_eq!(stream.read(&mut byte).unwrap(), 0);
    }
    assert!(get(addr, "/health", &addr.to_string(), "").contains("200 OK"));
    home.stop();
    assert!(child.wait().unwrap().success());
}

#[test]
fn held_private_waits_leave_room_for_list_and_gate() {
    let home = Home::repo();
    fs::create_dir(home.root.path().join("repo/sub")).unwrap();
    success(
        home.agent()
            .args(["submit", "--head", "HEAD"])
            .output()
            .unwrap(),
    );
    let token = home.secret("token");
    let mut waits = vec![];
    for _ in 0..64 {
        let (mut socket, addr) = home.connect();
        socket.write_all(b"http\n").unwrap();
        let mut ack = [0; 3];
        socket.read_exact(&mut ack).unwrap();
        assert_eq!(&ack, b"ok\n");
        let body = r#"{"reviews":["rv_1"]}"#;
        write!(socket,"POST /api/wait_for_feedback HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nX-Rvw-Session: author\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        waits.push(socket);
    }
    let start = Instant::now();
    success(home.agent().arg("list").output().unwrap());
    home.gate(false);
    assert!(start.elapsed() < Duration::from_secs(5));
    home.owner("comment",json!({"review_id":"rv_1","revision":1,"intent":"must_fix","body":"Update","anchor":{"path":"f","lines":[1,1]}}));
    for mut wait in waits {
        let mut response = String::new();
        wait.read_to_string(&mut response).unwrap();
        assert!(
            response.starts_with("HTTP/1.1 200") && response.contains("thread.created"),
            "{response}"
        );
    }
}

#[test]
fn private_handshake_preserves_pipelined_http() {
    let home = Home::new();
    success(home.command().output().unwrap());
    let (mut socket, addr) = home.connect();
    let request =
        format!("http\nGET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    socket.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    assert!(
        response.starts_with("ok\nHTTP/1.1 200") && response.ends_with("ok\n"),
        "{response}"
    );
}

#[test]
fn daemon_reports_an_unusable_file_limit() {
    let home = Home::new();
    let daemon = home.command();
    let output = Command::new("/bin/sh")
        .env_clear()
        .envs(daemon.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .args(["-c", "ulimit -n 65 && exec \"$0\" serve"])
        .arg(daemon.get_program())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("at least 80 open files"),
        "{output:?}"
    );
}

#[test]
fn install_without_gemini_removes_only_its_recorded_entry() {
    let home = Home::new();
    let root = home.root.path();
    let settings = root.join(".gemini/settings.json");
    fs::create_dir(root.join(".gemini")).unwrap();
    let original = r#"{"other":true}"#;
    fs::write(&settings, original).unwrap();
    let launcher = root.join(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    fs::write(&launcher, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let gemini = root.join("gemini");
    fs::hard_link(&launcher, &gemini).unwrap();
    let install = |args: &[&str]| {
        success(
            home.command()
                .env("PATH", root)
                .arg("install")
                .args(args)
                .output()
                .unwrap(),
        )
    };
    install(&[]);
    fs::remove_file(gemini).unwrap();
    let managed = fs::read_to_string(&settings).unwrap();
    assert!(install(&["--dry-run"]).contains("Would remove"));
    assert_eq!(fs::read_to_string(&settings).unwrap(), managed);
    fs::write(&settings, managed.replace("mcp\"", "custom\"")).unwrap();
    assert!(install(&[]).contains("Unchanged"));
    assert!(fs::read_to_string(&settings).unwrap().contains("custom"));
    fs::write(&settings, managed).unwrap();
    let message = install(&[]);
    assert!(
        message.contains("Removed") && message.contains("No supported MCP clients"),
        "{message}"
    );
    assert_eq!(fs::read_to_string(settings).unwrap(), original);
    assert!(!home.data().join("installed.json").exists());
}
