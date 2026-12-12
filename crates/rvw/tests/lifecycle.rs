//! Exercise the real CLI with an isolated home and no runtime tools.
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

use rvw_server::ADDRESS;
use tempfile::TempDir;

struct Home(TempDir);

impl Home {
    fn data(&self) -> PathBuf {
        let mut base = self.0.path().to_owned();
        if cfg!(target_os = "macos") {
            base.push("Library/Application Support");
        }
        base.join("review-master")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rvw"));
        command
            .env_clear()
            .env("HOME", self.0.path())
            .env("PATH", "")
            .env("XDG_DATA_HOME", self.0.path())
            .current_dir(self.0.path());
        command
    }

    fn stop(&self) -> std::io::Result<()> {
        let mut socket = UnixStream::connect(self.data().join("daemon.sock"))?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut version = String::new();
        BufReader::new(&socket).read_line(&mut version)?;
        socket.write_all(b"stop\n")?;
        socket.read_exact(&mut [0])
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn get(path: &str, host: &str, origin: &str) -> String {
    let mut stream = TcpStream::connect(ADDRESS).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn lifecycle() {
    let home = Home(tempfile::tempdir_in("/tmp").unwrap());
    let reserved = TcpListener::bind(ADDRESS);
    let occupied = home.command().arg("help").output().unwrap();
    assert!(!occupied.status.success());
    assert!(String::from_utf8_lossy(&occupied.stderr).contains(&ADDRESS.to_string()));
    if reserved.is_err() {
        // Leave a developer's running daemon alone. CI requires the full smoke test.
        assert!(
            std::env::var_os("CI").is_none(),
            "{ADDRESS} is already in use"
        );
        eprintln!("Skipping startup checks because {ADDRESS} is in use");
        return;
    }
    drop(reserved);

    let commands = ["--version", "help", "--help", "help"].map(|arg| {
        home.command()
            .arg(arg)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    });
    for (i, command) in commands.into_iter().enumerate() {
        let result = command.wait_with_output().unwrap();
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(text.contains(if i == 0 {
            env!("CARGO_PKG_VERSION")
        } else {
            "serve"
        }));
    }

    check_client();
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

    let host = ADDRESS.to_string();
    home.stop().unwrap();

    let mut server = home
        .command()
        .arg("serve")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(server.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains(&host), "{line}");
    assert!(get("/health", &host, "").starts_with("HTTP/1.1 200"));
    assert_eq!(fs::read_to_string(token).unwrap(), original);
    home.stop().unwrap();
    assert!(server.wait().unwrap().success());
}

fn check_client() {
    let host = ADDRESS.to_string();
    assert!(get("/health", &host, "").ends_with("\r\n\r\nok\n"));
    let html = get("/", &host, "");
    assert!(html.contains("<title>Review Master</title>"));
    let script = html
        .split_once("src=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let js = get(script, &host, &format!("Origin: http://{host}\r\n"));
    assert!(js.starts_with("HTTP/1.1 200"));
    assert!(js.contains("javascript"));
    assert!(get("/missing", &host, "").starts_with("HTTP/1.1 404"));
    assert!(get("/", "other.test", "").starts_with("HTTP/1.1 403"));
    assert!(get("/", &host, "Origin: https://other.test\r\n").starts_with("HTTP/1.1 403"));
}
