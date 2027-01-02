use super::*;

/// The package with a script in the place of the app.
fn package(h: &Home, script: &str) -> PathBuf {
    let (resources, app) = if cfg!(target_os = "macos") {
        ("package/Resources", "package/MacOS/Electron")
    } else {
        ("package/resources", "package/review-master")
    };
    let (rvw, app) = (h.bin.path().join(resources), h.bin.path().join(app));
    fs::create_dir_all(&rvw).unwrap();
    fs::create_dir_all(app.parent().unwrap()).unwrap();
    fs::hard_link(h.bin.path().join("rvw"), rvw.join("rvw")).unwrap();
    fs::write(&app, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
    rvw.join("rvw")
}

fn open(h: &Home, rvw: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(rvw);
    command
        .env_clear()
        .envs(h.agent().get_envs().filter_map(|(k, v)| Some((k, v?))))
        .env("DISPLAY", ":none")
        .env("AGENT_KEY", "hidden")
        .current_dir(h.root.path().join("repo"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn refusal(mut command: Command) -> String {
    let out = command.output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    String::from_utf8(out.stderr).unwrap()
}

/// The app connects as its window does.
fn window(h: &Home) -> (Value, BufReader<UnixStream>) {
    let mut stream = BufReader::new(h.connect().0);
    stream.get_mut().write_all(b"desktop\n").unwrap();
    let mut welcome = String::new();
    stream.read_line(&mut welcome).unwrap();
    (parse(&welcome), stream)
}

fn next_page(window: &mut BufReader<UnixStream>) -> String {
    let mut path = String::new();
    window.read_line(&mut path).unwrap();
    window.get_mut().write_all(b"+").unwrap();
    path.trim_end().to_owned()
}

#[test]
fn commands_at_once_start_one_app_that_gets_every_page() {
    let h = Home::repo();
    let script = r#"echo "$@" >> "$HOME/started"
/usr/bin/env > "$HOME/env.new"; /bin/mv "$HOME/env.new" "$HOME/env"
while [ -e "$HOME/started" ]; do /bin/sleep 0.05; done"#;
    let rvw = package(&h, script);
    let targets = ["rv_a", "rv_b", "rv_c"];
    let commands = targets.map(|target| open(&h, &rvw, &["open", target]).spawn().unwrap());
    let start = Instant::now();
    while !h.root.path().join("env").exists() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(10));
    }
    let (welcome, mut app) = window(&h);
    assert_eq!(welcome["asked"], true);
    let mut pages = targets.map(|_| next_page(&mut app));
    pages.sort();
    assert_eq!(pages, ["/r/rv_a", "/r/rv_b", "/r/rv_c"]);
    for command in commands {
        let said = success(command.wait_with_output().unwrap());
        assert!(
            said.contains("Opened in the Review Master window."),
            "{said}"
        );
    }
    let data = h.data();
    assert_eq!(
        fs::read_to_string(h.root.path().join("started")).unwrap(),
        format!("--rvw-data={}\n", data.display())
    );
    let env = fs::read_to_string(h.root.path().join("env")).unwrap();
    assert!(
        env.contains("DISPLAY=:none") && !env.contains("AGENT_KEY"),
        "{env}"
    );
    // What an agent shows goes to the app, whichever browser tab was used last.
    let shown = open(&h, &rvw, &["show"]).spawn().unwrap();
    assert!(next_page(&mut app).contains("#view=vw_"));
    success(shown.wait_with_output().unwrap());
    fs::remove_file(h.root.path().join("started")).unwrap();
}

#[test]
fn a_page_that_cannot_be_on_screen_is_an_error_and_opens_no_browser() {
    let h = Home::repo();
    let opener = h.root.path().join(rvw_server::SYSTEM_OPENER);
    fs::write(&opener, "#!/bin/sh\n: > \"$HOME/browser\"\n").unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
    // The fake opener is the first one there.
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", h.root.path().display());
    let alone = h.bin.path().join("rvw");
    let failing = package(&h, "exit 3");
    let mut cases = vec![
        (&alone, ":none", "is not installed"),
        (&failing, ":none", "did not start"),
    ];
    if !cfg!(target_os = "macos") {
        cases.push((&failing, "", "there is no display here"));
    }
    for (rvw, display, reason) in cases {
        for args in [&["open"][..], &["."], &["show"]] {
            let mut command = open(&h, rvw, args);
            command.env("PATH", &path).env("DISPLAY", display);
            let said = refusal(command);
            assert!(
                said.contains("Nothing is on screen: ") && said.contains(reason),
                "{said}"
            );
            assert_eq!(said.trim_end().lines().count(), 1, "{said}");
        }
    }
    assert!(!h.root.path().join("browser").exists());
}

/// Its pages can be gone without a word, as after a crash.
#[test]
fn after_the_app_closed_a_show_needs_a_new_one() {
    let h = Home::repo();
    success(h.agent().arg("list").output().unwrap());
    let rvw = package(&h, "exit 3");
    let (_, mut app) = window(&h);
    let shown = open(&h, &rvw, &["show"]).spawn().unwrap();
    let page = next_page(&mut app);
    success(shown.wait_with_output().unwrap());
    let view = page.split_once("#view=").unwrap().1;
    let start = h.owner("viewer_start", json!({"view":view}));
    // A show without a place leaves a review its summary.
    assert_eq!(start["leads"], false);
    let shot = &start["snapshot"];
    h.owner(
        "viewer_state",
        json!({"view":view,"report":1,"ack":0,"context":{"snapshot":shot,"files":{}}}),
    );
    success(open(&h, &rvw, &["show"]).output().unwrap());
    // The daemon ends its side once it knows.
    app.get_mut().shutdown(std::net::Shutdown::Write).unwrap();
    app.read_to_string(&mut String::new()).unwrap();
    assert!(refusal(open(&h, &rvw, &["show"])).contains("Nothing is on screen: "));
}

/// An app that is started in a sandbox made for the command goes with it, so none is.
#[cfg(target_os = "linux")]
#[test]
fn an_app_that_would_end_with_the_command_is_not_started() {
    let h = Home::repo();
    // The daemon is there, as when the person's own command started it.
    success(h.agent().arg("list").output().unwrap());
    let rvw = package(&h, ": > \"$HOME/started\"; exit 3");
    let inside = |args: &[&str]| {
        let mut command = open(
            &h,
            Path::new("/usr/bin/unshare"),
            &["--user", "--map-root-user"],
        );
        command
            .args(["--pid", "--fork", "--kill-child", "--mount-proc"])
            .args(args);
        command
    };
    // Some systems let only root make one.
    if !inside(&["/bin/true"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("Skipped: no namespace can be made here");
        return;
    }
    let said = refusal(inside(&[rvw.to_str().unwrap(), "."]));
    assert!(
        said.contains("Nothing is on screen: this command runs in a sandbox"),
        "{said}"
    );
    assert!(!h.root.path().join("started").exists());
}

/// The MCP server of an agent lives on through an update, and asks as it did before.
#[test]
fn an_agent_from_before_an_update_is_told_that_nothing_is_on_screen() {
    let h = Home::repo();
    success(h.agent().arg("list").output().unwrap());
    let ask = || {
        let mut stream = BufReader::new(h.connect().0);
        stream.get_mut().write_all(b"open rv_a\n").unwrap();
        stream
    };
    let answer = |mut stream: BufReader<UnixStream>| {
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    };
    let reply = answer(ask());
    // It takes only an answer without a newline at its end for a refusal.
    assert!(reply.starts_with("error Nothing is on screen: ") && !reply.contains('\n'));
    assert!(reply.contains("rvw open") && reply.contains("Restart the agent"));
    let (_, mut app) = window(&h);
    let asked = ask();
    assert_eq!(next_page(&mut app), "/r/rv_a");
    assert_eq!(answer(asked), "window\n");
}

#[test]
fn calls_that_waited_for_a_start_that_failed_do_not_start_again() {
    let h = Home::repo();
    success(h.agent().arg("list").output().unwrap());
    let rvw = package(&h, r#"echo x >> "$HOME/starts"; /bin/sleep 1; exit 3"#);
    let starts = || fs::read_to_string(h.root.path().join("starts")).unwrap();
    let calls = [0; 3].map(|_| open(&h, &rvw, &["open"]).spawn().unwrap());
    for call in calls {
        let out = call.wait_with_output().unwrap();
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(said.contains("did not start (exit status: 3)"), "{said}");
    }
    assert_eq!(starts(), "x\n");
    // A later one tries again.
    assert!(refusal(open(&h, &rvw, &["open"])).contains("did not start"));
    assert_eq!(starts(), "x\nx\n");
}

#[test]
fn a_page_that_a_browser_took_over_gets_no_show() {
    let h = Home::repo();
    success(h.agent().arg("list").output().unwrap());
    let rvw = package(&h, "exit 3");
    let (_, mut app) = window(&h);
    let limit = Some(Duration::from_secs(20));
    app.get_ref().set_read_timeout(limit).unwrap();
    let mut show = || {
        let call = open(&h, &rvw, &["show"]).spawn().unwrap();
        let page = next_page(&mut app);
        success(call.wait_with_output().unwrap());
        page.split_once("#view=").unwrap().1.to_owned()
    };
    let view = show();
    let shot = h.owner("viewer_start", json!({"view":view}))["snapshot"].clone();
    h.page(
        "viewer_state",
        json!({"view":view,"report":1,"ack":0,"context":{"snapshot":shot,"files":{}}}),
        200,
        "",
    );
    assert_ne!(show(), view);
}
