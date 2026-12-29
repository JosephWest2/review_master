use super::*;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

// A program that this process has open for writing cannot start, and a child
// that another test forks meanwhile keeps it open. So a whole one comes back as
// a link, and a part of one is written by a process that has ended.
fn part(of: &Path, bytes: usize, to: &Path) {
    let bytes = bytes.to_string();
    // The head of macOS refuses 0 bytes.
    let script = r#": > "$3" && { [ "$1" = 0 ] || head -c "$1" "$2" > "$3"; } && chmod 755 "$3""#;
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", script, "sh", &bytes]).args([of, to]);
    assert!(shell.status().unwrap().success());
}

/// An update replaces the program under an agent that runs `rvw mcp`.
#[test]
fn mcp_starts_the_daemon_from_a_replaced_program() {
    let h = Home::repo();
    let program = h.bin.path().join("rvw");
    let whole = h.bin.path().join("whole");
    fs::hard_link(&program, &whole).unwrap();
    let mut mcp = Mcp::new(&h);
    // An answer shows that the process runs before its file goes.
    mcp.send("tools/call", json!({"name":"unknown"}));
    mcp.output.read_line(&mut String::new()).unwrap();
    fs::remove_file(&program).unwrap();
    let list = json!({"name":"list_reviews","arguments":{"all_repositories":true}});
    for (method, params) in [("tools/list", json!({})), ("tools/call", list.clone())] {
        mcp.send(method, params);
        let mut line = String::new();
        mcp.output.read_line(&mut line).unwrap();
        let path = program.strip_prefix(program.ancestors().nth(2).unwrap());
        let path = path.unwrap().display().to_string();
        assert!(
            line.contains("no longer at") && line.contains(&path),
            "{line}"
        );
    }
    fs::hard_link(&whole, &program).unwrap();
    mcp.send("tools/call", list);
    let result = mcp.receive();
    assert_eq!(result["isError"], false, "{result}");
}

/// The file lists of a large repository are freed in many threads, and nothing
/// else gives them back while nobody reads.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn a_submission_gives_its_memory_back() {
    let h = Home::repo();
    let mut import =
        "commit refs/heads/large\ncommitter T <t@example.invalid> 0 +0000\ndata 0\n\n".to_owned();
    for i in 0..50_000 {
        import += &format!("M 644 inline {}/file{i}\ndata 0\n\n", i / 500);
    }
    let file = h.root.path().join("import");
    fs::write(&file, import).unwrap();
    let imported = Command::new("git")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", h.root.path())
        .args(["fast-import", "--quiet"])
        .current_dir(h.root.path().join("repo"))
        .stdin(fs::File::open(&file).unwrap())
        .status();
    assert!(imported.unwrap().success());
    let mut server = Home::foreground_with(h.agent());
    let status = format!("/proc/{}/status", server.id());
    let resident = || {
        let status = fs::read_to_string(&status).unwrap();
        let line = status.lines().find(|l| l.starts_with("VmRSS:")).unwrap();
        line.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<usize>()
            .unwrap()
            >> 10
    };
    let before = resident();
    for _ in 0..3 {
        h.rvw(&["submit", "--head", "large", "--mode", "non_blocking"]);
    }
    let start = Instant::now();
    while resident() > before + 20 {
        let after = resident();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{before} MiB, then {after}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    h.stop();
    server.wait().unwrap();
}

/// The first call comes while an update still writes the file, or after it left
/// one that cannot start.
#[test]
fn a_program_that_cannot_start_leaves_the_daemon_running() {
    let h = Home::repo();
    let program = h.bin.path().join("rvw");
    h.rvw(&["list", "--all"]);
    let socket = fs::metadata(h.data().join("daemon.sock")).unwrap();
    let whole = h.bin.path().join("whole");
    fs::hard_link(&program, &whole).unwrap();
    let size = fs::metadata(&whole).unwrap().len() as usize;
    for (bytes, mode) in [(0, 0o755), (size / 5, 0o755), (size - 1, 0o644)] {
        let mut mcp = Mcp::new(&h);
        mcp.send("tools/call", json!({"name":"unknown"}));
        mcp.output.read_line(&mut String::new()).unwrap();
        fs::remove_file(&program).unwrap();
        part(&whole, bytes, &program);
        fs::set_permissions(&program, fs::Permissions::from_mode(mode)).unwrap();
        let list = json!({"name":"list_reviews","arguments":{"all_repositories":true}});
        mcp.send("tools/call", list);
        let result = mcp.receive();
        assert_eq!(result["isError"], false, "{bytes} {result}");
        fs::remove_file(&program).unwrap();
        fs::hard_link(&whole, &program).unwrap();
    }
    let now = fs::metadata(h.data().join("daemon.sock")).unwrap();
    assert_eq!(
        (now.ino(), now.ctime_nsec()),
        (socket.ino(), socket.ctime_nsec())
    );
}

/// A person can paste a key where a name belongs. The answer to their command
/// shows it, and the log does not keep it.
#[test]
fn the_log_has_no_name_from_a_settings_file() {
    let h = Home::repo();
    fs::create_dir_all(h.config_file().parent().unwrap()).unwrap();
    let mut server = Home::foreground_with(h.agent());
    for text in [
        "'sk-pasted' = 1",
        "[repo.sk-pasted]\nreview.undo_ms = 1",
        "options.sets.sk-pasted = 1",
        "shortcuts.settings = ['sk-pasted']",
        "guidance.guidelines = { markdown = 'sk-pasted.md' }",
    ] {
        h.replace_config(text);
        let found = h.rvw(&["config", "search", "port"]);
        let warnings = found["warnings"].to_string();
        assert!(warnings.contains("sk-pasted"), "{warnings}");
    }
    h.stop();
    let mut log = String::new();
    server
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut log)
        .unwrap();
    server.wait().unwrap();
    assert!(!log.contains("sk-pasted"), "{log}");
    for part in [
        "config.toml: line 1 (not a setting).",
        "line 1 (a repository).",
        "line 1 (an option set).",
        "line 1 (shortcuts.settings).",
        "line 1 (guidance.guidelines).",
    ] {
        assert!(log.contains(part), "{log}");
    }
}
