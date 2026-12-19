//! Exercise the real CLI with an isolated home, an OS-assigned port and no runtime tools.
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, kill_process};
use tempfile::TempDir;

struct Home {
    root: TempDir,
    bin: TempDir,
}

impl Home {
    fn new() -> Self {
        // Cargo may replace its published binary during another test run.
        // Keep a stable executable for both the launcher and its child.
        let exe = Path::new(env!("CARGO_BIN_EXE_rvw"));
        let bin = tempfile::tempdir_in(exe.parent().unwrap()).unwrap();
        let start = Instant::now();
        while let Err(error) = fs::hard_link(exe, bin.path().join("rvw")) {
            assert!(
                error.kind() == std::io::ErrorKind::NotFound
                    && start.elapsed() < Duration::from_secs(3),
                "{error}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        Self {
            root: tempfile::tempdir_in("/tmp").unwrap(),
            bin,
        }
    }

    fn data(&self) -> PathBuf {
        let mut base = self.root.path().to_owned();
        if cfg!(target_os = "macos") {
            base.push("Library/Application Support");
        }
        base.join("review-master")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.bin.path().join("rvw"));
        command
            .env_clear()
            .env("HOME", self.root.path())
            .env("PATH", "")
            .env("XDG_DATA_HOME", self.root.path())
            .env("RVW_PORT", "0")
            .current_dir(self.root.path());
        command
    }

    fn connect(&self) -> (UnixStream, SocketAddr) {
        let socket = UnixStream::connect(self.data().join("daemon.sock")).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut greeting = String::new();
        BufReader::new(&socket).read_line(&mut greeting).unwrap();
        let (build, port) = greeting.trim_end().rsplit_once('.').unwrap();
        assert!(build.starts_with(concat!(env!("CARGO_PKG_VERSION"), "+")));
        (socket, rvw_server::address(port.parse().unwrap()).into())
    }

    fn foreground(&self) -> Child {
        Self::foreground_with(self.command())
    }

    fn foreground_with(mut command: Command) -> Child {
        let mut server = command.arg("serve").stderr(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(server.stderr.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert!(line.contains("listening at http://127.0.0.1:"), "{line}");
        server
    }

    fn stop(&self) {
        success(self.command().arg("stop").output().unwrap());
        assert!(!self.data().join("daemon.sock").exists());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if self.data().join("daemon.sock").exists() {
            let _ = self.command().arg("stop").output();
        }
    }
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn occupied_port_does_not_prevent_help_or_isolated_startup() {
    let home = Home::new();
    let reserved = TcpListener::bind(rvw_server::address(0)).unwrap();
    let busy = reserved.local_addr().unwrap();
    for arg in ["--version", "help", "--help"] {
        let output = home
            .command()
            .env("RVW_PORT", busy.port().to_string())
            .arg(arg)
            .output()
            .unwrap();
        assert!(success(output).contains(if arg == "--version" {
            env!("CARGO_PKG_VERSION")
        } else {
            "serve"
        }));
    }
    assert!(!home.data().exists());
    let occupied = home
        .command()
        .env("RVW_PORT", busy.port().to_string())
        .output()
        .unwrap();
    assert!(!occupied.status.success());
    assert!(String::from_utf8_lossy(&occupied.stderr).contains(&busy.to_string()));
    assert!(
        fs::read_to_string(home.data().join("daemon.log"))
            .unwrap()
            .contains(&busy.to_string())
    );

    // Keep the conflicting listener alive. The smoke test must still reach HTTP.
    success(home.command().output().unwrap());
    let (_, address) = home.connect();
    assert_ne!(address, busy);
    check_client(address);
    home.stop();
}

/// Command help reads each field's text from the operation schema, so MCP and
/// the command line cannot drift apart.
#[test]
fn command_help_uses_the_schema_field_descriptions() {
    let home = Home::new();
    for (command, field) in [
        ("submit", "head"),
        ("submit", "base"),
        ("revise", "base"),
        ("wait", "until"),
        ("wait", "session"),
        ("decide", "key"),
    ] {
        let op = rvw_server::operations::OPERATIONS
            .iter()
            .find(|op| op.command == command)
            .unwrap();
        let schema = op.input();
        let text = schema["properties"][field]["description"].as_str().unwrap();
        let help = success(home.command().args([command, "--help"]).output().unwrap());
        let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            words(&help).contains(&words(text)),
            "{command} {field}: {help}"
        );
    }
}

#[test]
fn concurrent_start_and_stop() {
    let home = Home::new();
    let commands = [(); 4].map(|_| {
        home.command()
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    });
    for command in commands {
        success(command.wait_with_output().unwrap());
    }
    let (_idle, address) = home.connect();
    // A second connection must get a greeting before the idle peer times out.
    assert_eq!(home.connect().1, address);
    check_client(address);
    let token = home.data().join("token");
    let original = fs::read_to_string(&token).unwrap();
    assert_eq!(original.len(), 64);
    assert!(original.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        fs::metadata(&token).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(home.data()).unwrap().permissions().mode() & 0o777,
        0o700
    );
    home.stop();
    assert!(TcpStream::connect(address).is_err());
    home.stop();

    let mut server = home.foreground();
    check_client(home.connect().1);
    assert_eq!(fs::read_to_string(token).unwrap(), original);
    home.stop();
    assert!(server.wait().unwrap().success());
}

#[test]
fn termination_removes_the_socket() {
    let home = Home::new();
    for signal in [Signal::TERM, Signal::INT] {
        let mut server = home.foreground();
        kill_process(Pid::from_raw(server.id() as i32).unwrap(), signal).unwrap();
        assert!(server.wait().unwrap().success());
        assert!(!home.data().join("daemon.sock").exists());
    }
}

#[test]
fn long_path_and_bad_tokens_have_actionable_errors() {
    let home = Home::new();
    let long = home.root.path().join("d".repeat(110));
    let output = home
        .command()
        .env("HOME", &long)
        .env("XDG_DATA_HOME", &long)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("too long"));

    let token = home.data().join("token");
    fs::create_dir_all(home.data()).unwrap();
    fs::write(&token, "").unwrap();
    for (mode, suggestion) in [(0o644, "chmod 600"), (0o600, "Remove it")] {
        fs::set_permissions(&token, fs::Permissions::from_mode(mode)).unwrap();
        let output = home.command().output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(suggestion));
    }
}

fn get(address: SocketAddr, path: &str, host: &str, headers: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let lower = response.to_ascii_lowercase();
    assert!(lower.contains("cross-origin-resource-policy: same-origin"));
    assert!(lower.contains("x-content-type-options: nosniff"));
    response
}

fn check_client(address: SocketAddr) {
    let host = address.to_string();
    let request = |path: &str, headers: &str| get(address, path, &host, headers);
    assert!(request("/health", "").ends_with("\r\n\r\nok\n"));
    let html = request("/", "Sec-Fetch-Site: none\r\n");
    assert!(html.contains("<title>Review Master</title>"));
    let script = html
        .split_once("src=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let js = request(
        script,
        &format!("Origin: http://{host}\r\nSec-Fetch-Site: same-origin\r\n"),
    );
    assert!(js.starts_with("HTTP/1.1 200"));
    assert!(js.contains("javascript"));
    assert!(request("/missing", "").starts_with("HTTP/1.1 404"));
    let localhost = get(address, "/", &format!("localhost:{}", address.port()), "");
    assert!(localhost.starts_with("HTTP/1.1 403"));
    assert!(localhost.contains(&format!("http://{host}/")));
    for headers in [
        "Origin: https://other.test\r\n",
        "Sec-Fetch-Site: cross-site\r\n",
        "Sec-Fetch-Site: same-site\r\n",
        "Sec-Fetch-Site: unknown\r\n",
    ] {
        assert!(request(script, headers).starts_with("HTTP/1.1 403"));
    }
}

#[path = "lifecycle/review.rs"]
mod review;
