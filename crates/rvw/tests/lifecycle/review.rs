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
    fn owner(&self, action: &str, args: Value) -> Value {
        let result = self.post(
            &format!("owner/{action}"),
            &format!(
                "Origin: http://{}\r\nCookie: rvw_browser={}\r\n",
                self.connect().1,
                self.secret("browser")
            ),
            &args.to_string(),
        );
        assert!(result.starts_with("HTTP/1.1 200"), "{result}");
        parse(result.split_once("\r\n\r\n").unwrap().1)
    }
    fn gate(&self, expected: bool) {
        let out = self.agent().args(["gate", "HEAD"]).output().unwrap();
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
    let guidelines = agent.call("get_guidelines", json!({"repo":"."}));
    assert_eq!(
        guidelines["option_sets"]["approve_or_reject"][0]["go_ahead"],
        true
    );
    let items = json!([{"path":"f","priority":"high","lines":[[1,1]],"note":"read this"}]);
    let submit = json!({"repo":".","base":"HEAD~1","head":"HEAD","mode":"blocking","items":items,"key":"first"});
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
    let thread=home.owner("comment",json!({"review_id":id,"revision":1,"intent":"must_fix","body":"Fix","anchor":{"path":"f","lines":[1,1]}}));
    let feedback = agent.finish();
    assert_eq!(feedback["events"][0]["type"], "thread.created");
    let answer = json!({"review_id":id,"revision":1,"option":"reject","note":"Change it"});
    home.owner("respond", answer);
    let response = agent.call(
        "wait_for_feedback",
        json!({"reviews":[id],"until":"response","cursor":feedback["cursor"]}),
    );
    assert_eq!(response["events"][0]["option"]["id"], "reject");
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
    let list = agent.call(
        "set_reading_list",
        json!({"repo":".","title":"Tour","items":items}),
    );
    assert_eq!(list, agent.call("get_reading_list", json!({"repo":"."})));
    agent.call("add_items", json!({"repo":".","items":items}));
    assert_eq!(
        agent.call("get_reading_list", json!({"repo":"."}))["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    agent.call("remove_reading_list", json!({"repo":"."}));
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
        agent.call("list_reviews", json!({"repo":"."}))["reviews"][0],
        status["review"]
    );
    let other = agent.call("submit_review", json!({"repo":".","head":"HEAD"}));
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
    assert_eq!(m.receive()["supportedVersions"][0], "2026-07-28");
    m.send("tools/list", json!({}));
    let tools = m.receive()["tools"].clone();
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
    let browser = home.secret("browser");
    assert_ne!(token, browser);
    let check = |s: &str| assert!(!s.contains(&token) && !s.contains(&browser));
    check(&result);
    let bearer = format!("Authorization: Bearer {token}\r\n");
    let valid = format!("{bearer}X-Rvw-Session: test\r\n");
    let origin = format!("Origin: http://{}\r\n", home.connect().1);
    for (path, headers, code) in [
        ("owner/respond", format!("{valid}{origin}"), 401),
        (
            "owner/comment",
            format!("{valid}{origin}Cookie: rvw_browser={browser}\r\n"),
            401,
        ),
        (
            "owner/comment",
            format!("{origin}Cookie: rvw_browser={token}\r\n"),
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
    for value in [&token, &browser] {
        let response = home.post(
            "api/amend_review",
            &valid,
            &json!({"review_id":"rv_1","revision":1,"title":value}).to_string(),
        );
        assert!(response.starts_with("HTTP/1.1 400"));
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
    let gemini = root.join(".gemini");
    fs::create_dir(&codex).unwrap();
    fs::create_dir(&gemini).unwrap();
    let toml = codex.join("config.toml");
    let settings = gemini.join("settings.json");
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
    fs::write(&launcher, "#!/bin/sh\nprintf '%s' \"$1\" > \"$HOME/url\"\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let run = |args: &[&str]| success(home.agent().env("PATH", root).args(args).output().unwrap());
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
    run(&["open", "rv_a"]);
    let url = fs::read_to_string(root.join("url")).unwrap();
    let origin = format!("http://{}", home.connect().1);
    assert!(url.starts_with(&format!("{origin}/pair#")) && url.ends_with("/rv_a"));
    assert!(!url.contains(&home.secret("browser")) && !url.contains(&home.secret("token")));
    let ticket = url.split_once('#').unwrap().1.split('/').next().unwrap();
    let pair = || home.post("pair", &format!("Origin: {origin}\r\n"), ticket);
    let response = pair();
    assert!(response.contains(&format!("rvw_browser={};", home.secret("browser"))));
    assert!(response.contains("HttpOnly; SameSite=Strict"));
    assert!(pair().starts_with("HTTP/1.1 401"));
}
