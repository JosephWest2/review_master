use super::build::{Build, Builds, Plan};
use super::current::{Next, Round};
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    sync::Arc,
    time::{Duration, Instant},
};

fn install(
    recipe: &Recipe,
    release: &Value,
    data: &Path,
    env: &[(String, String)],
) -> anyhow::Result<PathBuf> {
    super::install(&Default::default(), recipe, release, data, env)
}

fn recipe(format: Format, needs: &'static [Need]) -> &'static Recipe {
    Box::leak(Box::new(Recipe {
        language: "test",
        indexer: "test-indexer",
        markers: &["marker"],
        program: "indexer",
        format,
        copy: false,
        platforms: &[(std::env::consts::OS, std::env::consts::ARCH, "here")],
        args: |_, output| vec![output.into()],
        progress: &["step "],
        needs,
        causes: &[Cause {
            text: "no default is configured",
            missing: "a default toolchain",
            supply: "Choose one.",
        }],
        warnings: &[],
        version: "1",
        url: "",
        sha256: &[],
    }))
}

/// Serve one body per request: the bytes, and the length to announce.
fn serve(body: Vec<u8>, announce: usize) -> String {
    serve_after(body, announce, || {})
}

fn serve_after(body: Vec<u8>, announce: usize, before: impl Fn() + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            before();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {announce}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    format!("http://{address}/{{version}}/{{platform}}.gz")
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn release(url: &str, body: &[u8]) -> Value {
    json!({"version":"1","url":url,"sha256":{"here":format!("{:x}", Sha256::digest(body))}})
}

fn leftovers(home: &Path) -> Vec<String> {
    std::fs::read_dir(home)
        .map(|d| {
            d.map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn install_keeps_only_a_verified_complete_download() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::Gzip, &[]);
    let body = gzip(b"#!/bin/sh\necho indexed\n");
    let good = release(&serve(body.clone(), body.len()), &body);
    let program = install(recipe, &good, data.path(), &[]).unwrap();
    assert_eq!(
        std::fs::read(&program).unwrap(),
        b"#!/bin/sh\necho indexed\n"
    );
    assert_eq!(
        std::fs::metadata(&program).unwrap().permissions().mode() & 0o777,
        0o755
    );
    std::fs::write(&program, b"changed").unwrap();
    assert!(
        install(recipe, &good, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("executable has changed")
    );
    assert!(remove(recipe, data.path()).unwrap());

    // A changed release and a short one each leave nothing behind.
    let mut wrong = good.clone();
    wrong["sha256"]["here"] = json!("0".repeat(64));
    let short = release(&serve(body[..body.len() / 2].to_vec(), body.len()), &body);
    for (release, says) in [(wrong, "pinned checksum"), (short, "Nothing was installed")] {
        let error = format!(
            "{:#}",
            install(recipe, &release, data.path(), &[]).unwrap_err()
        );
        assert!(error.contains(says), "{error}");
        assert!(installed(recipe, data.path(), &release).is_none());
        assert!(leftovers(&recipe.home(data.path())).is_empty());
    }
}

#[test]
fn install_refuses_an_archive_that_reaches_outside_its_directory() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::TarGz, &[]);
    let entry = |name: &[u8], kind: tar::EntryType, body: &[u8]| {
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_entry_type(kind);
        header.set_size(body.len() as u64);
        header.set_mode(0o755);
        if kind == tar::EntryType::Symlink {
            header.set_link_name("/").unwrap();
        }
        header.set_cksum();
        let mut bytes = header.as_bytes().to_vec();
        bytes.extend(body);
        bytes.resize(bytes.len().next_multiple_of(512), 0);
        bytes
    };
    let archive = |entries: Vec<Vec<u8>>| gzip(&[entries.concat(), vec![0; 1024]].concat());
    let good = archive(vec![entry(b"indexer", tar::EntryType::Regular, b"ok")]);
    let program = install(
        recipe,
        &release(&serve(good.clone(), good.len()), &good),
        data.path(),
        &[],
    );
    assert_eq!(std::fs::read(program.unwrap()).unwrap(), b"ok");
    remove(recipe, data.path()).unwrap();
    for bad in [
        entry(b"../escaped", tar::EntryType::Regular, b"out"),
        entry(b"link", tar::EntryType::Symlink, b""),
    ] {
        let body = archive(vec![bad, entry(b"indexer", tar::EntryType::Regular, b"ok")]);
        let error = install(
            recipe,
            &release(&serve(body.clone(), body.len()), &body),
            data.path(),
            &[],
        );
        assert!(format!("{:#}", error.unwrap_err()).contains("outside plain files"));
        assert!(!recipe.home(data.path()).join("escaped").exists());
        assert!(leftovers(&recipe.home(data.path())).is_empty());
    }
}

struct Run {
    data: tempfile::TempDir,
    builds: Arc<Builds>,
    recipe: &'static Recipe,
}

impl Run {
    /// Put a script in place as the installed indexer.
    fn new(script: &str, needs: &'static [Need]) -> Self {
        let data = tempfile::tempdir().unwrap();
        let recipe = recipe(Format::Gzip, needs);
        let dir = install::target(recipe, data.path(), &json!({"version":"1"}));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("indexer"), format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::write(
            dir.join("indexer.hash"),
            blake3::hash(&std::fs::read(dir.join("indexer")).unwrap()).to_string(),
        )
        .unwrap();
        std::fs::set_permissions(dir.join("indexer"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        Self {
            data,
            builds: Default::default(),
            recipe,
        }
    }

    fn pid(&self) -> Option<i32> {
        let text = std::fs::read_to_string(self.data.path().join("pid")).ok()?;
        text.trim().parse().ok()
    }

    fn plan(&self, memory: u64, time: Duration) -> Plan {
        Plan {
            named: false,
            automatic: false,
            recheck: false,
            allowed: true,
            project: ".".into(),
            reader: rvw_git::Reader::new(
                self.data.path(),
                Arc::new(rvw_git::DirectoryStore::new(self.data.path()).unwrap()),
            )
            .unwrap(),
            recipe: self.recipe,
            release: json!({"version":"1"}),
            data: self.data.path().to_owned(),
            // As every request arrives, by dispatch. macOS links to its
            // temporary directory.
            root: self.data.path().canonicalize().unwrap(),
            environment: vec![(
                "PATH".into(),
                format!("{}:/usr/bin:/bin", self.data.path().display()),
            )],
            given: vec![],
            without: vec![],
            shell: true,
            owner: String::new(),
            unasked: false,
            fetch: true,
            memory,
            time,
        }
    }

    async fn run(&self, memory: u64, time: Duration, cancel_after: Option<Duration>) -> Build {
        let start = Build::new("repo".into(), self.recipe, "1".into());
        let (build, cancel) = self.builds.start_one(start).ok().unwrap();
        let plan = self.plan(memory, time);
        let (published, result) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(self.builds.clone().run(
            build.id,
            cancel.unwrap(),
            plan,
            move |file, inputs| async move {
                let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
                let mut report = build;
                report.state = "attached";
                report.warnings = inputs.built.warnings;
                report.attached = Some(json!({"bytes":size}));
                assert!(published.send(report).is_ok());
                Ok(Value::Null)
            },
        ));
        if let Some(after) = cancel_after {
            tokio::time::sleep(after).await;
            assert!(self.builds.cancel("repo").unwrap().is_some());
        }
        task.await.unwrap();
        let mut attempts = self.builds.list(Some("repo")).unwrap();
        if let Ok(report) = result.await {
            assert!(attempts.is_empty());
            return report;
        }
        attempts.pop().unwrap()
    }
}

const MINUTE: Duration = Duration::from_secs(60);
const GIB: u64 = 1 << 30;

#[tokio::test]
async fn a_finished_build_hands_its_output_to_attach() {
    let run = Run::new(
        "echo 'step one'\necho \"Left out $PWD/a.py: Error: Debug Failure\"\necho 'Left out b.py: x'\necho 'WARN `cargo metadata` failed and returning succeeded result with `--no-deps` error=error: failed to get `missing-path-dep` as a dependency of package `fixture`' >&2\nprintf index > \"$1\"",
        &[],
    );
    let build = run.run(GIB, MINUTE, None).await;
    assert_eq!(build.state, "attached", "{:?}", build.error);
    assert_eq!(build.attached, Some(json!({"bytes":5})));
    assert!(
        build
            .warnings
            .iter()
            .any(|w| w.contains("missing-path-dep") && w.contains("will not resolve"))
    );
    let left = "test-indexer could not finish a.py and 1 more. The parser answers there.";
    assert!(
        build.warnings.iter().any(|w| w == left),
        "{:?}",
        build.warnings
    );
    assert!(
        leftovers(&run.data.path().join("indexers"))
            .iter()
            .all(|f| f == "test")
    );
}

#[tokio::test]
async fn cancel_timeout_and_memory_each_end_every_process() {
    // Linux cuts the name of this unrelated process inside a letter.
    let other = tempfile::tempdir().unwrap();
    let program = other.path().join("Проверка-почты");
    std::os::unix::fs::symlink("/bin/sh", &program).unwrap();
    let mut other = std::process::Command::new(&program);
    let other = other.args(["-c", "echo; read line"]);
    let other = other.stdin(std::process::Stdio::piped());
    let mut other = other.stdout(std::process::Stdio::piped()).spawn().unwrap();
    // It has its name once it writes.
    std::io::Read::read_exact(other.stdout.as_mut().unwrap(), &mut [0]).unwrap();
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read(format!("/proc/{}/stat", other.id())).unwrap();
        assert!(String::from_utf8(stat).is_err());
    }
    // Go starts its compilers in a process group of their own.
    let wait =
        "perl -e 'setpgrp; exec qw(sleep 30)' & echo $! > \"$(dirname \"$1\")/../pid\"; wait";
    let grow = "s=x; i=0; while [ $i -lt 26 ]; do s=$s$s; i=$((i+1)); done; sleep 30";
    for (script, memory, time, cancel, says) in [
        (
            wait,
            GIB,
            MINUTE,
            Some(Duration::from_millis(500)),
            "cancelled",
        ),
        (
            wait,
            GIB,
            Duration::from_secs(1),
            None,
            "ran longer than index.timeout_minutes allows",
        ),
        (grow, 32 << 20, MINUTE, None, "used more than 32 MB"),
    ] {
        let run = Run::new(script, &[]);
        let build = run.run(memory, time, cancel).await;
        let outcome = format!("{} {}", build.state, build.error.unwrap_or_default());
        assert!(outcome.contains(says), "{outcome}");
        if let Some(pid) = run.pid() {
            // A killed child is gone once something reaps it.
            let start = std::time::Instant::now();
            // SAFETY: signal 0 only checks that the process exists.
            while unsafe { libc::kill(pid, 0) } == 0 {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "the indexer's child outlived it"
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
    // Its input ends, and with it the process.
    drop(other.stdin.take());
    other.wait().unwrap();
}

// Another Cargo can hold a lock while this one is asked about a package.
#[tokio::test]
async fn a_build_can_end_while_cargo_is_asked() {
    let mut run = Run::new("sleep 20", &[]);
    run.recipe = Box::leak(Box::new(Recipe {
        language: "rust",
        format: Format::Gzip,
        ..*run.recipe
    }));
    let at = |name: &str| run.data.path().join(name);
    std::fs::rename(at("indexers/test"), at("indexers/rust")).unwrap();
    let cargo = "#!/bin/sh\necho \"$RUSTUP_AUTO_INSTALL\" > \"$0.asked\"\nexec sleep 20\n";
    std::fs::create_dir(at("copies")).unwrap();
    for (name, text) in [
        (".gitignore", "copies"),
        ("copies/Cargo.toml", "[package]"),
        ("cargo", cargo),
    ] {
        std::fs::write(at(name), text).unwrap();
    }
    std::fs::set_permissions(at("cargo"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let start = std::time::Instant::now();
    let asked = || std::fs::read_to_string(at("cargo.asked")).unwrap_or_default();
    let cancel = async {
        while asked().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(15));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        run.builds.cancel("repo").unwrap();
    };
    let (build, ()) = tokio::join!(run.run(GIB, MINUTE, None), cancel);
    assert_eq!(build.state, "cancelled");
    // rustup must not fetch a toolchain for this.
    assert_eq!(asked(), "0\n");
    let build = run.run(GIB, Duration::from_millis(100), None).await;
    let error = build.error.unwrap();
    assert!(error.contains("ran longer than"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(15));
}

#[tokio::test]
async fn a_failed_build_names_what_is_missing() {
    static NEEDS: &[Need] = &[Need {
        program: "no-such-toolchain",
        homes: &[],
        missing: "the toolchain",
        supply: "Install it.",
    }];
    let build = Run::new("exit 0", NEEDS).run(GIB, MINUTE, None).await;
    assert_eq!(
        (
            build.state,
            build.missing.as_deref(),
            build.supply.as_deref()
        ),
        ("failed", Some("the toolchain"), Some("Install it."))
    );
    let run = Run::new("echo 'error: no default is configured' >&2\nexit 1", &[]);
    let build = run.run(GIB, MINUTE, None).await;
    assert_eq!(build.missing.as_deref(), Some("a default toolchain"));
    let error = build.error.unwrap();
    assert!(
        error.contains("The indexer said: error: no default is configured"),
        "{error}"
    );
    let build = Run::new("echo unexpected; exit 3", &[])
        .run(GIB, MINUTE, None)
        .await;
    let error = build.error.unwrap();
    assert!(
        error.contains("exit status: 3") && error.contains("unexpected"),
        "{error}"
    );
}

#[tokio::test]
async fn one_build_runs_at_a_time_and_a_repeat_request_joins_it() {
    let builds = Builds::default();
    let recipe = recipe(Format::Gzip, &[]);
    let first = builds
        .start_one(Build::new("a".into(), recipe, "1".into()))
        .ok()
        .unwrap();
    let again = builds
        .start_one(Build::new("a".into(), recipe, "1".into()))
        .ok()
        .unwrap();
    assert_eq!((again.0.id, again.1.is_none()), (first.0.id, true));
    let mut second = Build::new("a".into(), recipe, "1".into());
    second.project = "lib".into();
    let refused = builds.start_one(second).err().unwrap().to_string();
    assert!(refused.contains("running for a."), "{refused}");
    // Another repository takes its turn.
    let other = builds.start_one(Build::new("b".into(), recipe, "1".into()));
    let (other, cancel) = other.ok().unwrap();
    assert_eq!(other.progress, "Waiting for the index build of a");
    let told = |repo| {
        let told = builds.told(repo);
        [&told["running"], &told["waits"]].map(|v| v == true)
    };
    assert_eq!([told("a"), told("b")], [[true, false], [false, true]]);
    let turn = builds.turn(other.id, cancel.as_ref().unwrap());
    tokio::pin!(turn);
    tokio::select! {
        biased;
        () = &mut turn => panic!("two builds at once"),
        () = std::future::ready(()) => {}
    }
    builds.finish(first.0, vec![]);
    turn.await;
    assert_eq!(told("b"), [true, false]);
}

#[test]
fn a_cancel_after_the_index_attached_says_so() -> anyhow::Result<()> {
    let builds = Builds::default();
    let request = |i: usize| Build::new("repo".into(), &RECIPES[i], "1".into());
    let cancel = || builds.cancel("repo").map(|b| b.map(|b| (b.id, b.state)));
    let dir = tempfile::tempdir()?;
    let attach = |transfer: &Transfer| {
        let file = tempfile::NamedTempFile::new_in(&dir)?;
        transfer.attach(file, &dir.path().join("index"))
    };
    let (build, transfer) = builds.start_one(request(0))?;
    attach(&transfer.unwrap())?;
    assert_eq!(cancel()?, Some((build.id, "attached")));
    builds.detach("repo", None, None);
    assert_eq!(cancel()?, None);
    builds.finish(build, vec![]);
    assert_eq!(cancel()?, None);
    // A build queued behind an attached one can still be stopped.
    let mut batch = [request(0), request(1)];
    let jobs = builds.start(&mut batch)?;
    attach(&jobs[0].1)?;
    assert_eq!(cancel()?, Some((batch[1].id, "queued")));
    Ok(())
}

#[test]
fn a_release_setting_needs_a_version_a_url_and_checksums() {
    let pinned = RECIPES[0].release();
    assert!(valid_release("rust", &pinned));
    for (key, value) in [
        ("version", json!("../up")),
        ("url", json!("file:///tmp/x")),
        ("sha256", json!({"here":"short"})),
        ("extra", json!(1)),
    ] {
        let mut changed = pinned.clone();
        changed[key] = value;
        assert!(!valid_release("rust", &changed), "{key}");
    }
}

#[test]
fn a_cached_attachment_cannot_replace_a_running_build() {
    let builds = Builds::default();
    let request = || Build::new("repo".into(), &RECIPES[0], "1".into());
    let (running, _) = builds.start_one(request()).unwrap();
    let mut cached = request();
    cached.state = "attached";
    builds.start(std::slice::from_mut(&mut cached)).unwrap();
    assert_eq!(cached.state, "attached");
    let reused = builds.reused("repo").unwrap();
    assert_eq!(reused.len(), 1);
    assert_eq!(reused[0].key(), cached.key());
    let (joined, cancel) = builds.start_one(request()).unwrap();
    assert_eq!(running.id, joined.id);
    assert!(cancel.is_none());
    let listed = builds.list(None).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, running.id);
    assert_eq!(builds.cancel("repo").unwrap().unwrap().id, running.id);
}

#[test]
fn a_changed_url_or_checksum_never_reuses_an_installed_release() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::Gzip, &[]);
    let body = gzip(b"original");
    let mut pin = release(&serve(body.clone(), body.len()), &body);
    let program = install(recipe, &pin, data.path(), &[]).unwrap();
    pin["url"] = json!(serve(body.clone(), body.len()));
    assert!(
        !describe(recipe, &pin, data.path())["installed"]
            .as_bool()
            .unwrap()
    );
    assert_ne!(program, install(recipe, &pin, data.path(), &[]).unwrap());
    pin["sha256"]["here"] = json!("0".repeat(64));
    assert!(installed(recipe, data.path(), &pin).is_none());
    assert!(
        install(recipe, &pin, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("pinned checksum")
    );
}

#[test]
fn the_installer_uses_the_callers_trust_and_proxy_settings() {
    let data = tempfile::tempdir().unwrap();
    let recipe = recipe(Format::Gzip, &[]);
    let body = gzip(b"test");
    let pin = release(&serve(body.clone(), body.len()), &body);
    let mut env = vec![(
        "SSL_CERT_FILE".into(),
        data.path().join("absent").display().to_string(),
    )];
    assert!(
        install(recipe, &pin, data.path(), &env)
            .unwrap_err()
            .to_string()
            .contains("SSL_CERT_FILE")
    );
    env[0] = ("https_proxy".into(), "http://127.0.0.1:0".into());
    assert!(install(recipe, &pin, data.path(), &env).is_err());
    env.push(("NO_PROXY".into(), "127.0.0.1".into()));
    install(recipe, &pin, data.path(), &env).unwrap();
}

#[tokio::test(start_paused = true)]
async fn slow_or_missing_memory_samples_leave_a_visible_time_only_limit() {
    let builds = Builds::default();
    let (b, _) = builds
        .start_one(Build::new("repo".into(), &RECIPES[0], "1".into()))
        .unwrap();
    // The run ends before the warning, as with an indexer that is ending.
    let ending = builds.measure(b.id, std::future::ready(None));
    let ended = tokio::time::timeout(Duration::from_secs(1), ending).await;
    assert!(ended.is_err());
    assert!(builds.list(None).unwrap()[0].warnings.is_empty());
    let start = tokio::time::Instant::now();
    assert!(builds.measure(b.id, std::future::pending()).await.is_none());
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(builds.list(None).unwrap()[0].warnings[0].contains("memory limit is not enforced"));
    assert!(!builds.list(None).unwrap()[0].finished());
    assert!(builds.cancel("repo").unwrap().is_some());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn linux_reads_the_session_without_ps() {
    // SAFETY: getsid changes nothing.
    let session = unsafe { libc::getsid(0) };
    // Dropping a group ends it, and this one is the test's own.
    let of = |leader| std::mem::ManuallyDrop::new(build::Group::new(Some(leader), false));
    assert!(of(session).resident().await.unwrap() > 0);
    assert!(of(-2).resident().await.is_none());
    // One that cannot be read does not count as nothing.
    assert_eq!(build::total(&[(1, Some(4)), (2, None)]), None);
}

#[tokio::test]
async fn slow_explicit_install_waits_for_the_verified_release() {
    slow_install(false).await;
    slow_install(true).await;
}

async fn slow_install(expire: bool) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let data = tempfile::tempdir().unwrap();
    let listener = crate::bind(0).await.unwrap();
    let address = listener.local_addr().unwrap();
    let api = crate::Api::open(data.path(), address.port(), "a".repeat(64))
        .await
        .unwrap();
    let download = crate::bind(0).await.unwrap();
    let body = gzip(b"#!/bin/sh\n");
    let mut pin = RECIPES[0].release();
    pin["url"] = json!(format!(
        "http://{}/release.gz",
        download.local_addr().unwrap()
    ));
    pin["sha256"][RECIPES[0].platform().unwrap()] = json!(format!("{:x}", Sha256::digest(&body)));
    api.settings
        .execute(
            crate::operations::Action::Change,
            "test".into(),
            None,
            json!({"changes":[{"key":"index.rust","value":pin}]}),
        )
        .await
        .unwrap();
    let (_, commands) = tokio::sync::mpsc::channel(1);
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(crate::serve(
        listener,
        api.clone(),
        crate::Limits {
            public: 2,
            short: 2,
            waits: 1,
        },
        commands,
        async { stopped.await.unwrap() },
    ));
    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    let payload = r#"{"language":"rust"}"#;
    client.write_all(format!(
        "POST /api/install_indexer HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nX-Rvw-Session: test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        "a".repeat(64), payload.len()).as_bytes()).await.unwrap();
    let (mut stream, _) = tokio::time::timeout(Duration::from_secs(5), download.accept())
        .await
        .unwrap()
        .unwrap();
    stream.read_exact(&mut [0; 4]).await.unwrap();
    stream
        .write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes())
        .await
        .unwrap();
    // Pass both the old handler deadline and the command's grace period.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(if expire { 700 } else { 96 })).await;
    tokio::task::yield_now().await;
    tokio::time::resume();
    if !expire {
        stream.write_all(&body).await.unwrap();
    }
    let mut response = String::new();
    client.read_to_string(&mut response).await.unwrap();
    if expire {
        assert!(response.contains("Request timed out"), "{response}");
        // The server still holds the body. A detached worker would keep its
        // connection open until the download deadline in real time.
        tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut Vec::new()))
            .await
            .expect("the timed-out install kept downloading")
            .unwrap();
        assert!(installed(&RECIPES[0], data.path(), &pin).is_none());
    } else {
        assert!(response.contains(r#""installed":true"#), "{response}");
    }
    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
    api.shutdown().await;
}

#[tokio::test]
async fn cancellation_and_shutdown_before_publication_discard_the_import() {
    for shutdown in [false, true] {
        let run = Run::new("cp fixture \"$1\"", &[]);
        let root = run.data.path();
        std::fs::write(root.join("a.rs"), "fn add() {}\nfn go() { add() }\n").unwrap();
        std::fs::write(root.join("fixture"), b"\x12\x28\x0a\x04a.rs\x12\x10\x0a\x03\0\x03\x06\x12\x07local 1\x18\x01\x12\x0e\x0a\x03\x01\x0a\x0d\x12\x07local 1").unwrap();
        let plan = run.plan(GIB, MINUTE);
        let reader = plan.reader.clone();
        let (build, cancel) = run
            .builds
            .start_one(Build::new("repo".into(), run.recipe, "1".into()))
            .unwrap();
        let builds = &run.builds;
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path();
        builds
            .clone()
            .run(build.id, cancel.unwrap(), plan, |file, inputs| async move {
                assert_eq!(builds.list(None).unwrap()[0].state, "attaching");
                let snapshot = reader.snapshot("WORKTREE").unwrap();
                if shutdown {
                    builds.stop();
                } else {
                    assert!(builds.cancel("repo").unwrap().is_some());
                }
                crate::scip::change(
                    data,
                    root.to_str().unwrap(),
                    &reader,
                    &snapshot,
                    Some(&file),
                    Some(&inputs),
                    (None, None),
                    &Default::default(),
                )
                .map_err(|e| e.to_string())
            })
            .await;
        assert!(leftovers(&directory.path().join("scip")).is_empty());
        let result = builds.list(None).unwrap();
        assert_eq!(result[0].state, "cancelled", "{:?}", result[0].error);
    }
}

#[test]
fn script_releases_check_each_part_and_verify_the_installed_tree() {
    let data = tempfile::tempdir().unwrap();
    let r = super::recipe("javascript").unwrap();
    assert_eq!(r.language, "typescript");
    for recipe in RECIPES {
        assert!(valid_release(recipe.language, &recipe.release()));
    }
    let (node_url, node_hash) = tar_pin("runtime/bin/node", b"runtime");
    let (url, hash) = tar_pin("package/dist/src/main.js", b"index");
    let (dep_url, dep_hash) = tar_pin("package/index.js", b"dep");
    let mut pin = json!({"url":url,"version":"1","sha256":{"any":hash},
        "node":{"url":node_url,"version":"2","sha256":{(r.platform().unwrap()):node_hash}},
        "packages":{"@scope/dep":{"url":dep_url,"version":"3","sha256":{"any":"0".repeat(64)}}}});
    for name in ["../escape", "@scope/..", "/root", "@scope/a/b"] {
        let mut bad = pin.clone();
        bad["packages"][name] = pin["packages"]["@scope/dep"].clone();
        assert!(!valid_release("typescript", &bad));
    }
    assert!(
        install(r, &pin, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("checksum")
    );
    assert!(leftovers(&r.home(data.path())).is_empty());
    pin["packages"]["@scope/dep"]["sha256"]["any"] = json!(dep_hash);
    let node = install(r, &pin, data.path(), &[]).unwrap();
    let module = node
        .parent()
        .unwrap()
        .join("node_modules/@scope/dep/index.js");
    assert_eq!(std::fs::read(&module).unwrap(), b"dep");
    std::fs::write(module, "changed").unwrap();
    assert!(
        install(r, &pin, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("changed")
    );
}

#[test]
fn an_unsupported_platform_is_reported() {
    let data = tempfile::tempdir().unwrap();
    let r = Recipe {
        platforms: &[],
        ..languages::GO
    };
    let pin = r.release();
    assert_eq!(describe(&r, &pin, data.path())["available"], false);
    assert!(
        install(&r, &pin, data.path(), &[])
            .unwrap_err()
            .to_string()
            .contains("publishes no build")
    );
}

#[tokio::test]
async fn a_script_build_uses_private_node_for_each_root_language() {
    use crate::operations::Action;
    let data = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path().canonicalize().unwrap();
    let scope = root.to_str().unwrap().to_owned();
    std::fs::write(root.join(".gitignore"), "base.json\n.venv\n").unwrap();
    std::fs::write(root.join("package.json"), PACKAGE).unwrap();
    std::fs::write(root.join("pyproject.toml"), "project.name = \"shop\"").unwrap();
    std::fs::write(root.join("a.py"), "").unwrap();
    std::fs::write(root.join("a.js"), "fn add() {}\nfn go() { add() }\n").unwrap();
    std::fs::write(root.join("fixture"),b"\x12\x28\x0a\x04a.js\x12\x10\x0a\x03\0\x03\x06\x12\x07local 1\x18\x01\x12\x0e\x0a\x03\x01\x0a\x0d\x12\x07local 1").unwrap();
    let api = crate::Api::open(data.path(), 0, "a".repeat(64))
        .await
        .unwrap();
    for (language, script) in [("typescript", "dist/src/main.js"), ("python", "index.js")] {
        let r = super::recipe(language).unwrap();
        let mut pin = r.release();
        let (url, hash) = tar_pin(&format!("package/{script}"), b"script");
        pin["url"] = json!(url);
        pin["sha256"]["any"] = json!(hash);
        pin["packages"] = json!({});
        let (url, hash) = tar_pin(
            "node/bin/node",
            br#"#!/bin/sh
set -e
if [ "$1" = --require ]; then
    test -s "$2"
    printf '{"files":{"%s/base.json":""}}' "$PWD" > "$RVW_CONFIGS"
    shift 2
fi
case "$NODE_OPTIONS" in --max-old-space-size=[1-9]*) ;; *) exit 1 ;; esac
test -f "$1"
test "$2" = index
if test -f full; then echo 'Allocation failed - JavaScript heap out of memory' >&2; exit 134; fi
test "$3" = --output
case "$NODE_OPTIONS" in
*' "--require='*) # python
    hook=${NODE_OPTIONS#*--require=}
    /usr/bin/grep -q 'Left out' "${hook%\"}"
    test "$5" = --environment
    test "$7" = --project-name=shop
    if test -d .venv; then
        /usr/bin/grep -q '"name":"dep"' "$6"
        # Its own Python is not run.
        case "$RVW_PYTHON" in *'"minor":13,'*) ;; *) exit 1 ;; esac
        case "$PATH" in *.venv*) exit 1 ;; esac
    fi ;;
*) test -f "$5" ;;
esac
/bin/cp fixture "$4"
"#,
        );
        pin["node"]["url"] = json!(url);
        pin["node"]["sha256"][r.platform().unwrap()] = json!(hash);
        api.settings
            .execute(
                Action::Change,
                "test".into(),
                None,
                json!({"changes":[{"key":r.setting(),"value":pin}]}),
            )
            .await
            .unwrap();
    }
    let build = async |args: Value| {
        api.indexing(Action::BuildIndex, scope.clone(), args)
            .await
            .unwrap()
    };
    let list = async || {
        api.indexing(Action::ListIndexers, scope.clone(), json!({"wait":true}))
            .await
            .unwrap()
    };
    // A failed first job cannot strand the second.
    std::fs::create_dir(root.join("base.json")).unwrap();
    let batch = build(json!({})).await;
    assert_eq!(batch["builds"][0]["language"], "typescript");
    assert_eq!(batch["builds"][1]["state"], "queued");
    let warnings = batch["builds"][1]["warnings"].to_string();
    assert!(warnings.contains("virtual environment"), "{batch}");
    let result = list().await;
    assert_eq!(result["builds"][0]["state"], "failed", "{result}");
    assert_eq!(result["builds"][1]["state"], "attached", "{result}");
    let parser = result["parser"].as_array().unwrap();
    assert_eq!(parser.len(), 1);
    assert_eq!(
        (&parser[0]["project"], &parser[0]["state"]),
        (&json!("."), &json!("not_built"))
    );
    std::fs::remove_dir(root.join("base.json")).unwrap();
    // Reused, and listed ahead of what failed.
    let batch = build(json!({})).await;
    assert_eq!(batch["builds"][0]["state"], "attached", "{batch}");
    let result = list().await;
    for (i, marker) in ["node_modules", "virtual environment"].iter().enumerate() {
        let built = &result["builds"][i];
        assert_eq!(built["state"], "attached", "{result}");
        assert!(built["warnings"].to_string().contains(marker), "{built}");
    }
    assert!(!root.join("tsconfig.json").exists());
    assert_eq!(result["parser"], json!([]));
    let kept = build(json!({"language":"python"})).await;
    assert_eq!(kept["builds"].as_array().unwrap().len(), 1);
    assert_eq!(kept["build"]["language"], "python");
    assert_eq!(kept["build"]["state"], "attached");
    std::fs::write(root.join("base.json"), "{}").unwrap();
    let stale = list().await;
    assert_eq!(stale["builds"][0]["state"], "stale", "{stale}");
    assert!(
        stale["builds"][0]["error"]
            .as_str()
            .unwrap()
            .contains("base.json")
    );
    assert_eq!(stale["builds"][1]["state"], "attached");
    api.change_index(
        scope.clone(),
        "WORKTREE".into(),
        None,
        (Some("typescript"), None),
    )
    .await
    .unwrap();
    assert_eq!(list().await["builds"].as_array().unwrap().len(), 1);
    std::fs::remove_file(root.join("base.json")).unwrap();
    let env = json!({"VIRTUAL_ENV":data.path().join("other")});
    let listed = api
        .indexing(
            Action::ListIndexers,
            scope.clone(),
            json!({"environment":env}),
        )
        .await
        .unwrap();
    assert_eq!(listed["builds"][0]["state"], "attached");
    let opened = api.explore(json!({"path":root})).await.unwrap();
    let python = opened["navigation"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["language"] == "python")
        .unwrap();
    assert_eq!(python["attached"], true, "{python}");
    assert_eq!(python["settings"], json!({"VIRTUAL_ENV":null}));
    let request = api
        .indexing(
            Action::BuildIndex,
            scope.clone(),
            json!({"language":"python","environment":env}),
        )
        .await
        .unwrap();
    assert_ne!(request["build"]["state"], "attached");
    let result = api
        .indexing(Action::ListIndexers, scope.clone(), json!({"wait":true}))
        .await
        .unwrap();
    let failed = &result["builds"][0];
    assert_eq!(failed["state"], "failed");
    assert_eq!(result["builds"][1]["state"], "attached");
    assert_eq!(result["builds"][1]["settings"], json!({"VIRTUAL_ENV":null}));
    let message = failed["error"].as_str().unwrap();
    assert!(
        message.contains(env["VIRTUAL_ENV"].as_str().unwrap()),
        "{message}"
    );
    assert!(message.contains("Activate or recreate"), "{message}");
    std::fs::write(root.join("full"), "").unwrap();
    build(json!({"language":"typescript"})).await;
    let result = list().await;
    let mut builds = result["builds"].as_array().unwrap().iter();
    let full = builds.find(|b| b["language"] == "typescript").unwrap();
    assert_eq!(full["missing"], "memory for the indexer", "{result}");
    std::fs::remove_file(root.join("full")).unwrap();
    // The project's own environment is used and then reused without being
    // active.
    let dep = root.join(".venv/lib/python3.13/site-packages/dep-1.dist-info");
    std::fs::create_dir_all(&dep).unwrap();
    std::fs::write(dep.join("METADATA"), "Name: dep\nVersion: 1\n").unwrap();
    std::fs::write(root.join(".venv/pyvenv.cfg"), "").unwrap();
    build(json!({"language":"python"})).await;
    let result = list().await;
    let mut builds = result["builds"].as_array().unwrap().iter();
    let own = builds.find(|b| b["language"] == "python").unwrap();
    assert_eq!(own["state"], "attached", "{result}");
    assert_eq!(own["settings"], json!({"VIRTUAL_ENV":root.join(".venv")}));
    let again = build(json!({"language":"python"})).await;
    assert_eq!(again["build"]["state"], "attached", "{again}");
    api.shutdown().await;
}

fn tar_pin(path: &str, content: &[u8]) -> (String, String) {
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(content.len() as u64);
    header.set_mode(0o644);
    tar.append_data(&mut header, path, content).unwrap();
    let body = gzip(&tar.into_inner().unwrap());
    (
        serve(body.clone(), body.len()),
        format!("{:x}", Sha256::digest(body)),
    )
}

#[tokio::test]
async fn go_checks_the_callers_toolchain_and_modules_before_indexing() {
    use crate::operations::Action;
    let r = super::recipe("go").unwrap();
    let Some(platform) = r.platform() else { return };
    let data = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path().canonicalize().unwrap();
    std::fs::write(root.join("go.mod"), "module example").unwrap();
    std::fs::write(root.join("a.go"), "package example").unwrap();
    let scope = root.to_str().unwrap().to_owned();
    let api = crate::Api::open(data.path(), 0, "a".repeat(64))
        .await
        .unwrap();
    let (url, hash) = tar_pin("scip-go", b"#!/bin/sh\nexit 1");
    let pin = json!({"url":url,"version":"1","sha256":{(platform):hash}});
    api.settings
        .execute(
            Action::Change,
            "test".into(),
            None,
            json!({"changes":[{"key":"index.go","value":pin}]}),
        )
        .await
        .unwrap();
    let embed = "ui/serve.go:15:12: pattern build/*: no matching files found";
    let older = "go: module . listed in go.work file requires go >= 1.27.0, but go.work lists go 1.24; to update it:";
    // What go says next, so the advice is for the message before.
    for (remedy, next) in [
        ("go.dev", "a.go:3:8: module lookup disabled by GOPROXY=off"),
        ("go mod download", embed),
        ("Build or generate them", older),
        (
            "version on PATH, run go work use .",
            "go: go.mod file not found",
        ),
        ("Name a directory", "go: errors parsing go.mod:"),
        ("", ""),
    ] {
        if remedy == "Name a directory" {
            std::fs::rename(root.join("go.mod"), root.join("setup.py")).unwrap();
        }
        api.indexing(
            Action::BuildIndex,
            scope.clone(),
            json!({"language":"go","environment":{"PATH":data.path(),"GOPROXY":"https://own.example"}}),
        )
        .await
        .unwrap();
        let result = api
            .indexing(Action::ListIndexers, scope.clone(), json!({"wait":true}))
            .await
            .unwrap();
        let build = &result["builds"][0];
        assert_eq!(build["state"], "failed");
        let supply = build["supply"].as_str();
        assert_eq!(supply.is_none(), remedy.is_empty(), "{build}");
        assert!(supply.unwrap_or_default().contains(remedy), "{build}");
        if supply.is_none() {
            // Nobody knows what helps. What Go said comes first.
            let said = "Go cannot load the packages of this module:\ngo: errors parsing go.mod:";
            assert!(
                build["error"].as_str().unwrap().starts_with(said),
                "{build}"
            );
        }
        let go = data.path().join("go");
        std::fs::write(&go, format!("#!/bin/sh\ntest \"$GOPROXY\" = https://own.example || exit 0\nif [ \"$1\" = env ]; then echo '{{}}'; exit; fi\necho 'go: downloading a v1' >&2\necho '{next}' >&2\nexit 1")).unwrap();
        std::fs::set_permissions(go, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    api.shutdown().await;
}

#[test]
fn resolution_keeps_install_markers_python_versions_and_go_selection() -> anyhow::Result<()> {
    use std::fs;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let bin = root.join("bin");
    let packages = root.join("lib/python3.12/site-packages");
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(&packages)?;
    fs::create_dir_all(root.join("node_modules"))?;
    fs::create_dir_all(root.join("vendor"))?;
    fs::create_dir(packages.join("sample-1.0.dist-info"))?;
    let env = vec![
        ("VIRTUAL_ENV".into(), root.to_str().unwrap().into()),
        ("PATH".into(), bin.to_str().unwrap().into()),
    ];
    fs::create_dir(root.join("tsconfig.json"))?;
    let error = Resolution::default()
        .capture(root, root, "typescript", &env)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("resolution input") && error.contains("tsconfig.json"),
        "{error}"
    );
    fs::remove_dir(root.join("tsconfig.json"))?;
    fs::create_dir(packages.join("broken.pth"))?;
    let error = Resolution::default()
        .capture(root, root, "python", &env)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("resolution input") && error.contains("broken.pth"),
        "{error}"
    );
    fs::remove_dir(packages.join("broken.pth"))?;
    fs::write(bin.join("go"), "go executable")?;
    fs::set_permissions(bin.join("go"), fs::Permissions::from_mode(0o755))?;
    for (language, path) in [
        ("typescript", "node_modules/.package-lock.json"),
        ("typescript", "node_modules/.modules.yaml"),
        ("typescript", "node_modules/.yarn-state.yml"),
        ("typescript", "yarn.lock"),
        ("python", "pyvenv.cfg"),
        ("python", "bin/python"),
        ("python", "lib/python3.12/site-packages/local.pth"),
        ("go", "go.mod"),
        ("go", "go.sum"),
        ("go", "go.work"),
        ("go", "vendor/modules.txt"),
        ("go", "bin/go"),
    ] {
        fs::write(root.join(path), "before")?;
        let mut inputs = Resolution::default();
        inputs.capture(root, root, language, &env)?;
        assert_eq!(inputs.changed(&mut Seen::new()), None);
        fs::write(root.join(path), "updated")?;
        assert!(inputs.changed(&mut Seen::new()).is_some(), "{path}");
    }
    let mut python = Resolution::default();
    python.capture(root, root, "python", &env)?;
    fs::rename(
        packages.join("sample-1.0.dist-info"),
        packages.join("sample-1.1.dist-info"),
    )?;
    assert!(
        python
            .changed(&mut Seen::new())
            .unwrap()
            .contains("site-packages")
    );
    python.capture(root, root, "python", &env)?;
    fs::create_dir(packages.join("__pycache__"))?;
    assert_eq!(python.changed(&mut Seen::new()), None);
    fs::write(packages.join("single.py"), "")?;
    assert!(python.changed(&mut Seen::new()).is_some());
    // Packages that are installed only after the build.
    fs::remove_dir_all(root.join("node_modules"))?;
    let mut script = Resolution::default();
    script.capture(root, root, "typescript", &[])?;
    assert_eq!(script.changed(&mut Seen::new()), None);
    fs::create_dir_all(root.join("node_modules/.cache"))?;
    assert_eq!(script.changed(&mut Seen::new()), None);
    fs::create_dir(root.join("node_modules/package"))?;
    assert!(script.changed(&mut Seen::new()).is_some());
    let mut python = Resolution::default();
    python.capture(root, root, "python", &[])?;
    fs::create_dir(root.join(".venv"))?;
    assert_eq!(python.changed(&mut Seen::new()), None);
    fs::write(root.join(".venv/pyvenv.cfg"), "")?;
    assert!(python.changed(&mut Seen::new()).is_some());
    let mut go = Resolution::default();
    go.capture(root, root, "go", &env)?;
    for name in ["GOOS", "GOARCH", "GOFLAGS", "GOWORK"] {
        let mut other = env.clone();
        other.push((name.into(), "-tags=other".into()));
        assert!(
            go.environment != resolution::identity("go", &other),
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn go_workspace_keeps_checksum_writes_out_of_the_checkout() -> anyhow::Result<()> {
    use crate::operations::Action;
    use std::{fs, process::Command};
    let recipe = super::recipe("go").unwrap();
    let Some(platform) = recipe.platform() else {
        return Ok(());
    };
    let data = tempfile::tempdir()?;
    let project = tempfile::tempdir()?;
    let root = project.path().canonicalize()?;
    let repo = root.to_str().unwrap().to_owned();
    fs::write(
        root.join("go.mod"),
        "module example.org/demo\n\ngo 1.23\nrequire github.com/google/uuid v1.6.0\n",
    )?;
    fs::write(
        root.join("a.go"),
        "package demo\nimport \"github.com/google/uuid\"\nvar ID = uuid.New()\n",
    )?;
    fs::write(
        root.join("go.work"),
        "go 1.23\nuse .\nreplace example.org/other => \"../local path\"\n",
    )?;
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .current_dir(&root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        String::from_utf8(o.stdout).unwrap()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "workspace"]);
    fs::copy(root.join("go.work"), root.join("custom.work"))?;
    fs::write(root.join("custom.work.sum"), "original\n")?;
    fs::create_dir(root.join("vendor"))?;
    git(&["add", "custom.work.sum"]);
    git(&["add", "custom.work"]);
    git(&["commit", "-qm", "alternate workspace"]);
    fs::write(root.join(".git/info/exclude"), "go.work.sum\n")?;
    // A local Go stand-in models offline package loading and its checksum
    // write. Both commands must see exactly the same relocated workspace.
    let go = data.path().join("go");
    fs::write(
        &go,
        r#"#!/bin/sh
set -eu
case "$1" in
env)
    if test -n "${GOWORK:-}"; then
        printf '{"GOWORK":"%s"}' "$GOWORK"
    elif test -f "${PATH%%:*}/plain"; then
        echo '{"GOWORK":"","GOFLAGS":"-mod=mod"}'
    else
        workspace=go.work
        if test -n "${GOFLAGS:-}"; then workspace=custom.work; fi
        printf '{"GOWORK":"%s/%s","GOFLAGS":"%s","GOOS":"linux","GOARCH":"amd64","GOENV":"%s/go.env"}' "$PWD" "$workspace" "${GOFLAGS:-}" "${PATH%%:*}"
    fi ;;
work)
    if test -e "${PATH%%:*}/bad"; then
        echo '{}'
        echo "$4:1: invalid workspace" >&2
        exit 1
    fi
    if test "$3" = -json; then
        if test -e "${PATH%%:*}/missing"; then
            echo '{"Use":[{"DiskPath":"."},{"DiskPath":"./unavailable"}]}'
            exit 0
        fi
        if test -e "${PATH%%:*}/alone"; then
            echo '{"Use":[{"DiskPath":"./other"}]}'
            exit 0
        fi
        echo '{"Use":[{"DiskPath":"."}],"Replace":[{"Old":{"Path":"example.org/other"},"New":{"Path":"../local path"}}]}'
    else
        test "$3" = -dropuse=.
        test "$4" = "-use=$PWD"
        test "$5" = "-replace=example.org/other=$PWD/../local path"
        echo relocated > "$6"
    fi ;;
list)
    echo called > "${PATH%%:*}/list"
    if test "$GOWORK" = off; then
        test -e "${PATH%%:*}/alone" || test "$GOFLAGS" = -mod=readonly
        echo "missing go.sum entry for module providing package github.com/google/uuid" >&2
        exit 1
    fi
    test "$GOWORK" != "$PWD/go.work"
    read line < "$GOWORK"
    test "$line" = relocated
    if test -n "${GOFLAGS:-}"; then
        read old < "$GOWORK.sum"
        test "$old" = original
        test -L "${GOWORK%/*}/vendor"
    fi
    echo checksum > "$GOWORK.sum"
    echo "$GOWORK" > "${PATH%%:*}/work" ;;
*) exit 1 ;;
esac
"#,
    )?;
    fs::set_permissions(&go, fs::Permissions::from_mode(0o755))?;
    fs::write(
        data.path().join("fixture"),
        b"\x12\x18\x0a\x04a.go\x12\x10\x0a\x03\0\x08\x0c\x12\x07local 1\x18\x01",
    )?;
    let (url, hash) = tar_pin(
        "scip-go",
        br#"#!/bin/sh
set -eu
read file < "${PATH%%:*}/work"
test "$GOWORK" = "$file"
test -s "$GOWORK.sum"
/bin/cp "${PATH%%:*}/fixture" "$3"
"#,
    );
    let api = crate::Api::open(data.path(), 0, "a".repeat(64)).await?;
    api.settings.execute(Action::Change,"test".into(),None,json!({"changes":[{"key":"index.go","value":{"url":url,"version":"1","sha256":{(platform):hash}}}]})).await?;
    let run = async || -> anyhow::Result<Value> {
        api.indexing(
            Action::BuildIndex,
            repo.clone(),
            json!({"environment":{"PATH":data.path()}}),
        )
        .await?;
        Ok(api
            .indexing(Action::ListIndexers, repo.clone(), json!({"wait":true}))
            .await?["builds"][0]
            .clone())
    };
    let absent = root.join("missing.work");
    api.indexing(
        Action::BuildIndex,
        repo.clone(),
        json!({"environment":{"PATH":data.path(),"GOWORK":absent}}),
    )
    .await?;
    let result = api
        .indexing(Action::ListIndexers, repo.clone(), json!({"wait":true}))
        .await?;
    let error = result["builds"][0]["error"].as_str().unwrap();
    for expected in [absent.to_str().unwrap(), "GOWORK", "unset"] {
        assert!(error.contains(expected), "{error}");
    }
    assert!(!data.path().join("list").exists());
    fs::write(data.path().join("bad"), "")?;
    let bad = run().await?;
    assert_eq!(bad["state"], "failed");
    let named = format!("{repo}/go.work:1: invalid workspace");
    assert!(bad["error"].as_str().unwrap().contains(&named), "{bad}");
    assert!(!data.path().join("list").exists());
    fs::remove_file(data.path().join("bad"))?;
    fs::write(data.path().join("missing"), "")?;
    let missing = run().await?;
    assert_eq!(missing["state"], "failed");
    let message = missing["error"].as_str().unwrap();
    assert!(
        message.contains("./unavailable") && message.contains("go.work"),
        "{message}"
    );
    assert!(!data.path().join("list").exists());
    fs::remove_file(data.path().join("missing"))?;
    fs::write(data.path().join("plain"), "")?;
    let missing = run().await?;
    assert!(
        missing["missing"].as_str().unwrap_or("").contains("go.sum"),
        "{missing}"
    );
    assert!(
        missing["supply"]
            .as_str()
            .unwrap()
            .contains("go mod download all")
    );
    fs::remove_file(data.path().join("plain"))?;
    // go.work lists another module only, so this one is built without it.
    fs::write(data.path().join("alone"), "")?;
    let alone = run().await?;
    assert!(alone["missing"].to_string().contains("go.sum"), "{alone}");
    fs::remove_file(data.path().join("alone"))?;
    let built = run().await?;
    assert_eq!(built["state"], "attached", "{built}");
    assert_eq!(git(&["status", "--porcelain"]), "");
    assert!(!Path::new(fs::read_to_string(data.path().join("work"))?.trim()).exists());
    let list = async |api: &crate::Api, flags: &str, expected: &str| -> anyhow::Result<()> {
        let args = json!({"wait":true,"environment":{"PATH":data.path(),"GOFLAGS":flags}});
        let state = api
            .indexing(Action::ListIndexers, String::new(), args)
            .await?;
        let builds = state["builds"].as_array().unwrap();
        assert_eq!(builds.len(), 1);
        let b = &builds[0];
        assert_eq!(b["state"], "attached", "{b}");
        assert_eq!(b["settings"]["GOFLAGS"], expected, "{b}");
        assert_eq!(b["settings"]["GOOS"], "linux");
        Ok(())
    };
    let open = async |api: &crate::Api, expected: &str| -> anyhow::Result<()> {
        let shot = api.explore(json!({"path":root})).await?;
        let status = &shot["navigation"][0];
        assert_eq!(status["attached"], true, "{status}");
        assert_eq!(status["settings"]["GOFLAGS"], expected, "{status}");
        Ok(())
    };
    fs::write(root.join("go.work.sum"), "new checksum")?;
    let stale = api
        .indexing(Action::ListIndexers, repo.clone(), json!({}))
        .await?;
    assert_eq!(stale["builds"][0]["state"], "stale");
    fs::remove_file(root.join("go.work.sum"))?;
    let flags = "-tags=other";
    open(&api, "").await?;
    list(&api, flags, "").await?;
    open(&api, "").await?;
    api.shutdown().await;
    let api = crate::Api::open(data.path(), 0, "b".repeat(64)).await?;
    list(&api, flags, "").await?;
    open(&api, "").await?;
    let args = json!({"environment":{"PATH":data.path(),"GOFLAGS":flags}});
    let request = api
        .indexing(Action::BuildIndex, repo.clone(), args.clone())
        .await?;
    assert_ne!(request["build"]["state"], "attached");
    list(&api, flags, flags).await?;
    assert_eq!(git(&["status", "--porcelain"]), "");
    open(&api, flags).await?;
    // A later failure leaves both its own diagnostic and the active settings visible.
    api.indexing(
        Action::BuildIndex,
        repo.clone(),
        json!({"environment":{"PATH":data.path(),"GOWORK":absent}}),
    )
    .await?;
    let failed = api
        .indexing(Action::ListIndexers, repo.clone(), json!({"wait":true}))
        .await?;
    assert_eq!(failed["builds"][0]["state"], "failed");
    assert_eq!(failed["builds"][1]["settings"]["GOFLAGS"], flags);
    open(&api, flags).await?;
    let kept = api.indexing(Action::BuildIndex, repo.clone(), args).await?;
    assert_eq!(kept["build"]["state"], "attached");
    assert_eq!(kept["build"]["settings"]["GOFLAGS"], flags);
    list(&api, flags, flags).await?;
    api.shutdown().await;
    let api = crate::Api::open(data.path(), 0, "c".repeat(64)).await?;
    open(&api, flags).await?;
    list(&api, "", flags).await?;
    {
        let path = data.path().join("go.env");
        fs::write(&path, "changed")?;
        let stale = api
            .indexing(Action::ListIndexers, repo.clone(), json!({}))
            .await?;
        assert_eq!(stale["builds"][0]["state"], "stale", "{path:?}");
        assert!(
            stale["builds"][0]["error"]
                .as_str()
                .unwrap()
                .contains(path.to_str().unwrap())
        );
        fs::remove_file(path)?;
    }
    // A tracked workspace change selects a different tree entirely.
    fs::write(root.join("custom.work"), "changed")?;
    let changed = api
        .indexing(Action::ListIndexers, repo.clone(), json!({}))
        .await?;
    assert_eq!(changed["builds"], json!([]));
    let opened = api.explore(json!({"path":root})).await?;
    assert_eq!(opened["navigation"][0]["attached"], false);
    api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn cancelling_a_batch_keeps_one_attempt_per_language() {
    let run = Run::new("exit 1", &[]);
    let builds = &run.builds;
    let request = |i: usize| Build::new("repo".into(), &RECIPES[i], "1".into());
    let mut batch = [request(0), request(1)];
    let jobs = builds.start(&mut batch).unwrap();
    let (joined, cancel) = builds.start_one(request(1)).unwrap();
    assert!(cancel.is_none());
    assert_eq!(joined.id, batch[1].id);
    assert!(builds.start_one(request(2)).is_err());
    assert!(builds.cancel("other").unwrap().is_none());
    assert_eq!(builds.cancel("repo").unwrap().unwrap().id, batch[0].id);
    for (b, transfer) in jobs {
        assert!(transfer.cancelled());
        builds
            .clone()
            .run(b.id, transfer, run.plan(GIB, MINUTE), |_, _| async {
                panic!("cancelled build published")
            })
            .await;
    }
    let cancelled = builds.list(None).unwrap();
    assert_eq!(cancelled.len(), 2);
    assert!(cancelled.iter().all(|b| b.state == "cancelled"));
    let mut cached = request(1);
    cached.state = "attached";
    assert!(builds.start(&mut [cached]).unwrap().is_empty());
    let left = builds.list(None).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, batch[0].id);
}

#[tokio::test]
async fn reuse_follows_the_tree_after_cargo_creates_the_lockfile() -> anyhow::Result<()> {
    use crate::operations::Action::{BuildIndex, ListIndexers};
    use std::fs;
    let data = tempfile::tempdir()?;
    let repo = tempfile::tempdir()?;
    let root = repo.path().canonicalize()?;
    let scope = root.to_str().unwrap().to_owned();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .status()?
            .success()
    );
    fs::write(root.join(".gitignore"), "target/\n")?;
    let api = crate::Api::open(data.path(), 0, "a".repeat(64)).await?;
    let executable = |file: &Path, script: &str| -> std::io::Result<()> {
        fs::write(file, script)?;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))
    };
    executable(&data.path().join("cargo"), "#!/bin/sh\nexit 0\n")?;
    executable(&data.path().join("go"), "#!/bin/sh\necho '{}'\n")?;
    for (lang, file, setup, arg) in [
        (
            "rust",
            "a.rs",
            r#"/bin/mkdir -p target
printf '%s' "${CARGO_TARGET_DIR-}" > target/selected
test -f Cargo.lock || echo lock > Cargo.lock"#,
            4,
        ),
        ("typescript", "a.ts", "echo '{}' > \"$RVW_CONFIGS\"", 6),
        ("python", "a.py", ":", 4),
        ("go", "a.go", ":", 3),
    ] {
        let r = super::recipe(lang).unwrap();
        fs::write(root.join(r.markers[0]), "{}")?;
        fs::write(root.join(file), "fn add() {}\n")?;
        let dir = install::target(r, data.path(), &api.settings().value(&r.setting()));
        fs::create_dir_all(&dir)?;
        let program = dir.join(r.program);
        let script = format!("#!/bin/sh\nset -e\n{setup}\n/bin/cp \"{file}.scip\" \"${arg}\"\n");
        executable(&program, &script)?;
        fs::write(
            program.with_extension("hash"),
            blake3::hash(script.as_bytes()).to_string(),
        )?;
        fs::write(
            root.join(format!("{file}.scip")),
            format!("\x12\x18\x0a\x04{file}\x12\x10\x0a\x03\0\x03\x06\x12\x07local 1\x18\x01"),
        )?;
    }
    let env = json!({"PATH":data.path()});
    let list = async |app: &crate::Api| {
        app.indexing(ListIndexers, scope.clone(), json!({"wait":true}))
            .await
            .unwrap()
    };
    api.indexing(
        BuildIndex,
        scope.clone(),
        json!({"language":"typescript","environment":env}),
    )
    .await?;
    let first = list(&api).await;
    assert_eq!(first["builds"][0]["state"], "attached", "{first}");
    assert!(!root.join("Cargo.lock").exists());
    // A page keeps showing this tree.
    api.explore(json!({"path":root})).await?;
    api.indexing(BuildIndex, scope.clone(), json!({"environment":env}))
        .await?;
    let batch = list(&api).await;
    let tree = api
        .code
        .reader(&scope)?
        .snapshot("WORKTREE")?
        .tree()
        .to_owned();
    assert!(root.join("Cargo.lock").exists());
    // Moving OUT_DIR outside the checkout hides generated signatures from
    // rust-analyzer. Leave target selection to Cargo.
    assert_eq!(
        fs::read(root.join("target/selected"))?,
        std::env::var_os("CARGO_TARGET_DIR")
            .unwrap_or_default()
            .as_encoded_bytes()
    );
    assert_ne!(first["builds"][0]["attached"]["tree"], tree);
    api.shutdown().await;
    let restarted = crate::Api::open(data.path(), 0, "a".repeat(64)).await?;
    let restored = list(&restarted).await;
    for result in [&batch, &restored] {
        assert_eq!(result["parser"], json!([]), "{result}");
        assert_eq!(result["builds"].as_array().unwrap().len(), 4);
        for (i, r) in RECIPES[..4].iter().enumerate() {
            let row = &result["builds"][i];
            assert_eq!(row["language"], r.language);
            assert_eq!(row["state"], "attached", "{row}");
            assert_eq!(row["attached"]["tree"], tree);
        }
    }
    // A Rust rebuild on an unchanged tree must still reuse the other three.
    restarted
        .change_index(scope.clone(), "WORKTREE".into(), None, (Some("rust"), None))
        .await?;
    restarted
        .indexing(BuildIndex, scope.clone(), json!({"environment":env}))
        .await?;
    let repeated = list(&restarted).await;
    assert_eq!(repeated["builds"][0]["state"], "attached", "{repeated}");
    let reader = restarted.code.reader(&scope)?;
    assert_eq!(
        restarted.reused(&reader, &scope)?,
        ["typescript", "python", "go"].map(|l| (l, ".".into()))
    );
    for i in 1..4 {
        assert_eq!(
            repeated["builds"][i]["id"], batch["builds"][i]["id"],
            "{repeated}"
        );
    }
    // Back at the first tree TypeScript has its first index, which this request
    // did not reuse. Its result does not return with the tree it was for.
    let lock = fs::read(root.join("Cargo.lock"))?;
    fs::remove_file(root.join("Cargo.lock"))?;
    let earlier = list(&restarted).await;
    assert_eq!(earlier["builds"][0]["id"], first["builds"][0]["id"]);
    assert_eq!(restarted.reused(&reader, &scope)?, []);
    fs::write(root.join("Cargo.lock"), lock)?;
    assert_eq!(restarted.reused(&reader, &scope)?, []);
    restarted.shutdown().await;
    Ok(())
}

fn repository(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("repo");
    for (path, body) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&root)
        .status();
    assert!(git.unwrap().success());
    (dir, root)
}

fn commit(root: &Path) {
    for args in ["add .", "commit -qm all"] {
        let git = std::process::Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
            .args(args.split(' '))
            .current_dir(root)
            .status();
        assert!(git.unwrap().success());
    }
}

#[tokio::test]
async fn a_build_removes_indexes_of_working_trees_that_nothing_shows() -> anyhow::Result<()> {
    use std::fs;
    let (_dir, root) = repository(&[
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
        ("lib/go.mod", ""),
        ("lib/a.go", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    fake_index(&root, "lib", &["a.go"])?;
    let (_other, other) = repository(&[("setup.py", ""), ("a.py", "fn add() {}\n")]);
    fake_index(&other, ".", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    let api = &fake.api;
    let indexes = |snapshot: &rvw_git::Snapshot| {
        crate::scip::Database::all(fake.data.path(), &fake.scope, snapshot, None)
    };
    let edit = |name: &str| fs::write(root.join("a.py"), format!("fn add() {{}}\n{name}\n"));
    let build = async || -> anyhow::Result<rvw_git::Snapshot> {
        fake.build(json!({})).await?;
        let list = fake.settled().await;
        assert_eq!(names(&list["builds"]), ["python .", "go lib"], "{list}");
        api.code.reader(&fake.scope)?.snapshot("WORKTREE")
    };
    let explorations = fake.data.path().join("explorations");
    let explore = async || -> anyhow::Result<String> {
        let shot = api.explore(json!({"path":root})).await?;
        Ok(shot["exploration_id"].as_str().unwrap().to_owned())
    };
    // The last page to read it did so two days ago.
    let leave = |id: &str| -> std::io::Result<()> {
        let time = std::time::SystemTime::now() - Duration::from_secs(48 * 3600);
        fs::File::open(explorations.join(id))?.set_modified(time)
    };

    let mut states = vec![];
    states.push(("before the first commit", build().await?, 0));
    edit("first")?;
    states.push(("in the first commit", build().await?, 2));
    commit(&root);
    states.push(("a commit", build().await?, 2));
    // An open window holds it, with one that nobody read for days.
    let at = api.explore(json!({"path":root,"at":"HEAD"})).await?;
    let at = at["exploration_id"].as_str().unwrap();
    leave(at)?;
    api.viewer.open_exploration(at);
    edit("reviewed")?;
    states.push(("in a review", build().await?, 2));
    let review = rvw_core::Submission {
        kind: "code".into(),
        scope: fake.scope.clone(),
        agent: "test".into(),
        mode: rvw_core::Mode::NonBlocking,
        title: "Test".into(),
        why: String::new(),
        summary: String::new(),
        follows: None,
        payload: json!({"head":"WORKTREE"}),
        items: vec![],
        options: None,
    };
    api.store.submit("test".into(), None, review).await?;
    edit("commented")?;
    states.push(("with a comment", build().await?, 2));
    let anchor = json!({"path":"a.py","side":"head","lines":[1,1]});
    let id = explore().await?;
    let comment = json!({"exploration_id":id,"anchor":anchor,"body":"Why?"});
    api.exploration_comment(comment).await?;
    leave(&id)?;
    edit("left")?;
    states.push(("on a page left long ago", build().await?, 0));
    // The index of lib cannot be deleted. That does not hold up the others.
    let scip = fs::read_dir(fake.data.path().join("scip"))?.flatten();
    let projects = scip.map(|e| e.path()).filter(|p| p.is_dir());
    let written = |p: &PathBuf| fs::metadata(p).unwrap().modified().unwrap();
    let locked = projects.max_by_key(written).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500))?;
    // It can for root.
    states[5].2 = usize::from(fs::write(locked.join("probe"), "").is_err());
    let _ = fs::remove_file(locked.join("probe"));
    leave(&explore().await?)?;
    edit("open")?;
    states.push(("on a page that stays open", build().await?, 2));
    let id = explore().await?;
    leave(&id)?;
    api.viewer.open_exploration(&id);
    edit("shown")?;
    states.push(("on a page in use", build().await?, 2));
    let id = explore().await?;
    leave(&id)?;
    api.exploration(&id).await?;
    edit("base")?;
    states.push(("on the base side of a page", build().await?, 2));
    let compare = json!({"path":root,"at":"HEAD","compare":"WORKTREE"});
    api.explore(compare).await?;
    edit("by hand")?;
    let (scope, index) = (fake.scope.clone(), root.join("index"));
    let only = (Some("python"), None);
    api.change_index(scope.clone(), "WORKTREE".into(), Some(index), only)
        .await?;
    let snapshot = api.code.reader(&scope)?.snapshot("WORKTREE")?;
    states.push(("attached by hand", snapshot, 1));
    edit("gone")?;
    states.push(("gone", build().await?, 0));
    let open = indexes(&states.last().unwrap().1);
    edit("committed")?;
    states.push(("committed afterwards", build().await?, 2));
    // The page that follows the working tree saved it before the commit.
    explore().await?;
    commit(&root);
    edit("elsewhere")?;
    let elsewhere = other.to_str().unwrap().to_owned();
    let input = json!({"environment":{"PATH":fake.data.path()},"wait":true});
    use crate::operations::Action::{BuildIndex, ListIndexers};
    for action in [BuildIndex, ListIndexers] {
        api.indexing(action, elsewhere.clone(), input.clone())
            .await?;
    }
    fs::write(other.join("a.py"), "fn add() {}\nchanged\n")?;
    states.push(("now", build().await?, 2));

    for (state, snapshot, left) in &states {
        assert_eq!(indexes(snapshot).len(), *left, "{state}");
    }
    assert!(crate::scip::repositories(fake.data.path()).contains(&elsewhere));
    let size = || crate::scip::size(fake.data.path(), &fake.scope);
    let (before, bytes) = size();
    assert!(bytes > 0);
    // Of the commits that no window shows, only the last one stays, also when
    // a page read them today.
    commit(&root);
    edit("last")?;
    fake.set("index.max_commits", 1).await;
    build().await?;
    for (state, snapshot, left) in &states {
        let left = match *state {
            "committed afterwards" => 0,
            _ => *left,
        };
        assert_eq!(indexes(snapshot).len(), left, "{state}");
    }
    assert_eq!(size().0, before);
    let empty = |e: &fs::DirEntry| fs::read_dir(e.path()).is_ok_and(|mut d| d.next().is_none());
    let scip = fs::read_dir(fake.data.path().join("scip"))?.flatten();
    assert_eq!(scip.filter(empty).count(), 0);
    if locked.exists() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700))?;
    }
    // A request that has it open goes on.
    assert_eq!(open.len(), 2);
    assert!(open[0].file("a.py", None).is_ok());
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_index_answers_for_every_commit_with_its_tree() -> anyhow::Result<()> {
    use std::fs;
    let (_dir, root) = repository(&[
        (".gitignore", "index"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
        ("lib/go.mod", ""),
        ("lib/a.go", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    fake_index(&root, "lib", &["a.go"])?;
    commit(&root);
    let fake = Fake::new(&root).await?;
    let reader = fake.api.code.reader(&fake.scope)?;
    let git = |args: &str| {
        let identity = ["-c", "user.name=T", "-c", "user.email=t@example.invalid"];
        let mut git = std::process::Command::new("git");
        git.args(identity).args(args.split(' ')).current_dir(&root);
        assert!(git.status().unwrap().success(), "{args}");
    };
    let found = |scope: &str, at: &str| -> anyhow::Result<Vec<String>> {
        let snapshot = reader.snapshot(at)?;
        let all = crate::scip::Database::all(fake.data.path(), scope, &snapshot, None);
        Ok(all.into_iter().map(|db| db.id).collect())
    };
    let here = |at: &str| found(&fake.scope, at);

    git("switch -qc side");
    fs::write(root.join("a.py"), "fn add() {}\nedited\n")?;
    fake.build(json!({})).await?;
    fake.settled().await;
    let built = here("WORKTREE")?;
    assert_eq!(built.len(), 2);
    commit(&root);
    git("commit -q --amend -m again");
    git("switch -q -");
    assert!(here("WORKTREE")?.is_empty(), "another tree");
    git("merge -q --no-ff -m merge side");
    for at in ["WORKTREE", "HEAD", "side"] {
        assert_eq!(here(at)?, built, "{at}");
    }
    assert!(here("HEAD~1")?.is_empty(), "another tree");
    assert!(found("/elsewhere", "HEAD")?.is_empty());

    // An earlier version looked only for the current commit, so it could have
    // built a second one. The newest answers, and detaching removes both.
    let (scope, head) = (&fake.scope, reader.snapshot("HEAD")?);
    let second = crate::scip::path(fake.data.path(), scope, &head);
    let earlier = fs::read_dir(second.parent().unwrap())?.flatten();
    let earlier = earlier.map(|e| e.path()).find(|p| p.is_file()).unwrap();
    fs::copy(&earlier, &second)?;
    let conn = rusqlite::Connection::open(&second)?;
    conn.execute("UPDATE attachment SET id='second'", [])?;
    let ids = here("side")?;
    assert!(ids.len() == 2 && ids.contains(&"second".into()), "{ids:?}");
    let python = (Some("python"), None);
    let api = &fake.api;
    api.change_index(scope.clone(), "WORKTREE".into(), None, python)
        .await?;
    assert_eq!(here("side")?.len(), 1);
    fake.api.shutdown().await;
    Ok(())
}

// An agent works in one, and Git does not ignore it by itself.
#[tokio::test]
async fn a_worktree_inside_the_repository_is_not_its_code() -> anyhow::Result<()> {
    use std::fs;
    let (_dir, root) = repository(&[
        (".gitignore", "index\nwait\n"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    commit(&root);
    let fake = Fake::new(&root).await?;
    fake.build(json!({})).await?;
    let state = |list: Value| list["builds"][0]["state"].clone();
    assert_eq!(state(fake.settled().await), "attached");
    let mut git = std::process::Command::new("git");
    git.args("worktree add -q --detach trees/one".split(' '));
    assert!(git.current_dir(&root).status()?.success());
    assert_eq!(state(fake.settled().await), "attached");
    let api = &fake.api;
    let python = (Some("python"), None);
    api.change_index(fake.scope.clone(), "WORKTREE".into(), None, python)
        .await?;
    fs::write(root.join("wait"), "")?;
    fake.build(json!({})).await?;
    // Once it runs, it knows the files.
    while state(
        api.indexing(
            crate::operations::Action::ListIndexers,
            fake.scope.clone(),
            json!({}),
        )
        .await?,
    ) != "running"
    {
        tokio::task::yield_now().await;
    }
    fs::write(root.join("trees/one/a.py"), "edited")?;
    fs::remove_file(root.join("wait"))?;
    let list = fake.settled().await;
    assert_eq!(list["builds"][0]["state"], "attached", "{list}");
    // A file is in the way and named, not the worktree before it. macOS refuses such a name.
    if cfg!(target_os = "linux") {
        use std::os::unix::ffi::OsStrExt;
        fs::write(root.join(std::ffi::OsStr::from_bytes(b"z\xff.txt")), "")?;
        fs::write(root.join("a.py"), "fn add() {}\n#\n")?;
        fake.build(json!({})).await?;
        let error = fake.settled().await["builds"][0]["error"].to_string();
        assert!(error.contains("This one lacks \\\"z"), "{error}");
    }
    fake.api.shutdown().await;
    Ok(())
}

// This checkout is a linked worktree, so the link of its submodule names that too.
#[tokio::test]
async fn code_that_an_index_was_built_from_is_compared_wherever_it_is() -> anyhow::Result<()> {
    use std::fs;
    let add = "fn add() {}\n";
    let (_shared, shared) = repository(&[("pick.py", add), ("other.py", add)]);
    commit(&shared);
    let (dir, main) = repository(&[
        (".gitignore", "index\ndirs\ntrees\n"),
        ("setup.py", ""),
        ("a.py", add),
        ("lib/go.mod", ""),
        ("lib/a.go", add),
    ]);
    let git = |at: &Path, args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "protocol.file.allow=always"]).args(args);
        let done = git.current_dir(at).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    git(
        &main,
        &["submodule", "add", "-q", shared.to_str().unwrap(), "shared"],
    );
    commit(&main);
    git(&main, &["worktree", "add", "-q", "--detach", "../work"]);
    let root = dir.path().canonicalize()?.join("work");
    git(&root, &["submodule", "update", "-q", "--init"]);
    for tree in ["trees/one", "trees/two", "trees/one/trees/in"] {
        git(&root, &["worktree", "add", "-q", "--detach", tree]);
    }
    fake_index(&root, ".", &["a.py", "shared/pick.py", "trees/one/a.py"])?;
    fake_index(&root, "lib", &["a.go"])?;
    // Go says which packages it reads. The export of a project has only its own.
    let used = root.join("trees/one/lib");
    let inner = root.join("trees/one/trees/in/lib");
    let read = format!("{}\n{}\n", used.display(), inner.display());
    fs::write(root.join("lib/dirs"), read)?;
    let fake = Fake::new(&root).await?;
    let ids = async || -> anyhow::Result<[u64; 2]> {
        fake.build(json!({})).await?;
        let list = fake.settled().await;
        Ok(["go", "python"].map(|language| {
            let all = list["builds"].as_array().unwrap();
            let build = all.iter().find(|b| b["language"] == language).unwrap();
            assert_eq!(build["state"], "attached", "{build}");
            build["id"].as_u64().unwrap()
        }))
    };
    let mut before = ids().await?;
    for (file, [go, python]) in [
        ("shared/pick.py", [false, true]),
        // Not in the export, so only a build request looks.
        ("shared/other.py", [false, true]),
        ("trees/one/a.py", [false, true]),
        ("trees/one/lib/a.go", [true, false]),
        ("trees/one/trees/in/lib/a.go", [true, false]),
        ("trees/two/a.py", [false, false]),
        ("trees/two/lib/a.go", [false, false]),
    ] {
        fs::write(root.join(file), "fn add() {}\nedited\n")?;
        let list = fake.settled().await.to_string();
        let told = python && !file.ends_with("other.py");
        assert_eq!(list.contains(&format!("{file} changed")), told, "{file}");
        let now = ids().await?;
        assert_eq!(
            [now[0] != before[0], now[1] != before[1]],
            [go, python],
            "{file}"
        );
        before = now;
    }
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_index_attached_by_hand_to_another_commit_outlives_a_build() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        (".gitignore", "index"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    commit(&root);
    let fake = Fake::new(&root).await?;
    let api = &fake.api;
    let change = async |file| {
        let (scope, python) = (fake.scope.clone(), (Some("python"), None));
        api.change_index(scope, "HEAD".into(), file, python).await
    };
    change(Some(root.join("index"))).await?;
    let git = std::process::Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .args(["commit", "-q", "--allow-empty", "-m", "same code"])
        .current_dir(&root)
        .status()?;
    assert!(git.success());
    fake.build(json!({})).await?;
    fake.settled().await;
    let files = || std::fs::read_dir(fake.data.path().join("scip")).unwrap();
    assert_eq!(files().count(), 2);
    let snapshot = api.code.reader(&fake.scope)?.snapshot("HEAD")?;
    let all = crate::scip::Database::all(fake.data.path(), &fake.scope, &snapshot, None);
    assert!(
        all.len() == 1 && all[0].built.is_some(),
        "the newer one answers"
    );
    change(None).await?;
    assert_eq!(files().count(), 0);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn listing_indexes_stores_nothing() -> anyhow::Result<()> {
    use std::fs;
    let (_dir, root) = repository(&[("setup.py", ""), ("a.py", "fn add() {}\n")]);
    fake_index(&root, ".", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    commit(&root);
    fs::write(root.join("a.py"), "fn add() {}\nchanged\n")?;
    fake.build(json!({})).await?;
    assert_eq!(fake.settled().await["builds"][0]["state"], "attached");
    let objects = fake.data.path().join("objects");
    // The next list finds the index without the copies that the build kept.
    fs::remove_dir_all(&objects)?;
    fs::create_dir(&objects)?;
    let list = fake.settled().await;
    assert_eq!(list["builds"][0]["state"], "attached", "{list}");
    fs::write(root.join("a.py"), "fn add() {}\nchanged again\n")?;
    fs::write(root.join("new.py"), "untracked")?;
    let list = fake.settled().await;
    assert_eq!(list["parser"][0]["state"], "stale", "{list}");
    let saved: Vec<_> = fs::read_dir(&objects)?.flatten().collect();
    assert!(saved.is_empty(), "{saved:?}");
    fake.api.shutdown().await;
    Ok(())
}

#[test]
fn projects_are_saved_directories_with_source_of_their_own_largest_first() -> anyhow::Result<()> {
    let (dir, root) = repository(&[
        // Options from a package.json are only for files no config claims.
        ("package.json", "{}"),
        ("setup.js", ""),
        ("web/tsconfig.json", "{}"),
        ("web/a.ts", ""),
        ("web/lib/package.json", "{}"),
        ("web/lib/a.ts", ""),
        ("web/lib/b.ts", ""),
        ("tools/package.json", "{}"),
        ("tools/a.js", ""),
        // Go does not reach into nested modules.
        ("api/go.mod", ""),
        ("api/a.go", ""),
        ("api/sub/go.mod", ""),
        ("api/sub/a.go", ""),
        ("Cargo.toml", ""),
        ("crates/a/Cargo.toml", ""),
        ("crates/a/a.rs", ""),
        ("docs/requirements.txt", ""),
        ("tests/py/setup.py", ""),
        ("tests/py/a.py", ""),
        (".github/setup.py", ""),
        (".github/a.py", ""),
        (".gitignore", "out/\n"),
        ("out/go.mod", ""),
        ("out/a.go", ""),
        ("outside/a.py", ""),
        ("../elsewhere/setup.py", ""),
        ("../elsewhere/a.py", ""),
    ]);
    let elsewhere = dir.path().canonicalize()?.join("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, root.join("link"))?;
    std::os::unix::fs::symlink(elsewhere.join("setup.py"), root.join("outside/setup.py"))?;
    let store = Arc::new(rvw_git::DirectoryStore::new(dir.path())?);
    let snapshot = rvw_git::Reader::new(&root, store)?.snapshot("WORKTREE")?;
    let list = |selected| -> Vec<_> {
        let found = projects(&snapshot, selected).into_iter();
        found
            .map(|p| (p.recipe.language, p.directory, p.sources))
            .collect()
    };
    let expected = [
        ("typescript", "web", 3),
        ("typescript", ".", 2),
        ("typescript", "web/lib", 2),
        ("rust", ".", 1),
        ("go", "api", 1),
        ("go", "api/sub", 1),
        ("rust", "crates/a", 1),
        ("typescript", "tools", 1),
    ]
    .map(|(l, d, n)| (l, d.to_owned(), n));
    assert_eq!(list(None), expected);
    assert_eq!(list(Some("tests/py")), [("python", "tests/py".into(), 2)]);
    assert_eq!(
        super::projects::separate(&snapshot, "."),
        ["web", "web/lib"]
    );
    let found = projects(&snapshot, None);
    let covers = |outer: usize, inner: usize| found[outer].covers(&found[inner]);
    assert!(covers(0, 2) && covers(1, 7) && covers(3, 6));
    assert!(!covers(1, 0) && !covers(1, 2) && !covers(4, 5) && !covers(6, 3));
    Ok(())
}

/// Indexers that copy the file named index in their project, or fail there.
struct Fake {
    data: tempfile::TempDir,
    api: crate::Api,
    scope: String,
}

impl Fake {
    async fn new(root: &Path) -> anyhow::Result<Self> {
        Self::within(tempfile::tempdir()?, root).await
    }
    async fn within(data: tempfile::TempDir, root: &Path) -> anyhow::Result<Self> {
        use std::fs;
        let api = crate::Api::open(data.path(), 0, "a".repeat(64)).await?;
        let executable = |file: &Path, script: &str| -> std::io::Result<()> {
            fs::write(file, script)?;
            fs::set_permissions(file, fs::Permissions::from_mode(0o755))
        };
        executable(&data.path().join("cargo"), "#!/bin/sh\nexit 0\n")?;
        let go = "#!/bin/sh\nif test $1 = list; then test ! -f lacks; if test -f dirs; then /bin/cat dirs; fi; fi\necho '{}'\n";
        executable(
            &data.path().join("go"),
            &go.replace(
                "lacks;",
                "lacks || { echo 'module lookup disabled by GOPROXY=off' >&2; exit 1; };",
            ),
        )?;
        for (lang, arg) in [("rust", 4), ("typescript", 6), ("python", 4), ("go", 3)] {
            let r = super::recipe(lang).unwrap();
            let dir = install::target(r, data.path(), &api.settings().value(&r.setting()));
            fs::create_dir_all(&dir)?;
            let program = dir.join(r.program);
            let script = format!(
                "#!/bin/sh\nset -e\ntest ! -f fail\n\
                 if test -f lacks; then echo 'no valid pip command'; exit 1; fi\nwhile test -f wait; do /bin/sleep 0.05; done\nfor last; do :; done\n\
                 if test -d site; then found=; while read -r line || test \"$line\"; do\n\
                 case $line in */web/app/site*) case $line in */web/tsconfig.json*) found=1 ;; esac ;; esac; done < \"$last\"; test \"$found\"\n\
                 case $RVW_CONFIG in */web/tsconfig.json) ;; *) exit 1 ;; esac; fi\n\
                 if test -f lock && test ! -f Cargo.lock; then echo > Cargo.lock; fi\n\
                 if test -f log; then echo >> log; fi\n\
                 echo '{{}}' > \"${{RVW_CONFIGS-/dev/null}}\"\n/bin/cp index \"${arg}\"\n"
            );
            executable(&program, &script)?;
            fs::write(
                program.with_extension("hash"),
                blake3::hash(script.as_bytes()).to_string(),
            )?;
        }
        let scope = root.to_str().unwrap().to_owned();
        Ok(Self { data, api, scope })
    }
    async fn build(&self, mut args: Value) -> rvw_core::Result<Value> {
        args["environment"] = json!({"PATH":self.data.path()});
        let action = crate::operations::Action::BuildIndex;
        self.api.indexing(action, self.scope.clone(), args).await
    }
    async fn settled(&self) -> Value {
        let action = crate::operations::Action::ListIndexers;
        let wait = json!({"wait":true});
        let list = self.api.indexing(action, self.scope.clone(), wait).await;
        list.unwrap()
    }
    async fn restarted(self) -> anyhow::Result<Self> {
        self.api.shutdown().await;
        let api = crate::Api::open(self.data.path(), 0, "a".repeat(64)).await?;
        Ok(Self { api, ..self })
    }
    async fn limit(&self, projects: usize) {
        self.set("index.max_projects", projects).await;
    }
    async fn set(&self, key: &str, value: usize) {
        let change = json!({"changes":[{"key":key,"value":value}]});
        let action = crate::operations::Action::Change;
        let settings = &self.api.settings;
        let saved = settings.execute(action, "test".into(), None, change);
        saved.await.unwrap();
    }
}

fn fake_index(root: &Path, project: &str, files: &[&str]) -> std::io::Result<()> {
    let docs = files.iter().map(|file| {
        let (doc, name) = (file.len() + 20, file.len());
        format!(
            "\x12{}\x0a{}{file}\x12\x10\x0a\x03\0\x03\x06\x12\x07local 1\x18\x01",
            doc as u8 as char, name as u8 as char
        )
    });
    std::fs::write(root.join(project).join("index"), docs.collect::<String>())
}

/// One statement for each state. The window makes the offer.
#[tokio::test]
async fn an_agent_is_told_the_state_of_the_index() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        (".gitignore", "wait\nfail\n.venv\n"),
        ("requirements.txt", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        let done = git.arg("-C").arg(&root).args(args).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    git(&["add", "-A"]);
    let commit = [
        "-c",
        "user.name=a",
        "-c",
        "user.email=a",
        "commit",
        "-qm",
        "a",
    ];
    git(&commit);
    std::fs::write(root.join("a.py"), "fn add() {}\n#\n")?;
    git(&[&commit[..], &["-a"]].concat());
    let fake = Fake::new(&root).await?;
    let told = async |at: Option<&str>| {
        let mut input = json!({"path":root});
        if let Some(at) = at {
            input["at"] = json!(at);
        }
        let mut shot = fake.api.explore(input).await.unwrap();
        let rows = &mut shot["navigation"];
        // As the CLI and the MCP server do.
        super::navigation_requirements(
            rows,
            root.to_str().unwrap(),
            Some("Lacks {missing}"),
            |_| None,
        );
        assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
        let text = rows[0]["guidance"].as_str().unwrap().to_owned();
        assert!(!text.contains(['{', '}']), "{text}");
        let offered = text.contains("offers the person one");
        // It has no environment, which only matters to a build.
        let helps = ["not_built", "stale", "failed", "cancelled"];
        let helps = helps.iter().any(|s| rows[0]["state"] == *s);
        assert_eq!(rows[0]["warnings"].is_array(), helps, "{rows}");
        // The list uses the same words for the working tree.
        if helps && at.is_none() {
            let list = crate::operations::Action::ListIndexers;
            let list = fake.api.indexing(list, fake.scope.clone(), json!({}));
            let list = list.await.unwrap();
            assert_eq!(list["parser"][0]["state"], rows[0]["state"], "{list}");
        }
        (rows[0]["state"].as_str().unwrap().to_owned(), offered, text)
    };
    let expect =
        |(state, offered, text): (String, bool, String), wanted: &str, offer: bool, says: &str| {
            assert_eq!((&*state, offered), (wanted, offer), "{text}");
            assert!(text.contains(says), "{text}");
        };
    expect(told(None).await, "not_built", true, "No index covers");
    // An index of the working tree would not answer there.
    expect(
        told(Some("HEAD~1")).await,
        "other_code",
        false,
        "differs from the working tree",
    );
    expect(
        told(Some("HEAD")).await,
        "not_built",
        true,
        "No index covers",
    );
    std::fs::write(root.join("wait"), "")?;
    fake.build(json!({})).await?;
    expect(told(None).await, "building", false, "is being built");
    std::fs::remove_file(root.join("wait"))?;
    fake.settled().await;
    expect(
        told(None).await,
        "attached",
        false,
        "Precise index attached.",
    );
    std::fs::write(root.join("a.py"), "fn add() {}\n##\n")?;
    expect(
        told(None).await,
        "stale",
        false,
        "another state of the code",
    );
    std::fs::write(root.join("fail"), "")?;
    fake.build(json!({})).await?;
    fake.settled().await;
    expect(
        told(None).await,
        "failed",
        false,
        "scip-python stopped without an index",
    );
    // That says nothing about other code, and still holds for this.
    std::fs::write(root.join("a.py"), "fn add() {}\n#\n#\n")?;
    expect(
        told(None).await,
        "stale",
        false,
        "another state of the code",
    );
    std::fs::write(root.join("a.py"), "fn add() {}\n##\n")?;
    std::fs::write(root.join("Cargo.lock"), "")?;
    expect(told(None).await, "failed", false, "stopped without");
    std::fs::remove_file(root.join("fail"))?;
    std::fs::write(root.join("wait"), "")?;
    // The error of this one says to build again, so that is offered.
    fake.build(json!({})).await?;
    let list = async || {
        let list = crate::operations::Action::ListIndexers;
        let list = fake.api.indexing(list, fake.scope.clone(), json!({}));
        list.await.unwrap()["builds"].clone()
    };
    while list().await[0]["state"] != "running" {
        tokio::task::yield_now().await;
    }
    std::fs::create_dir(root.join(".venv"))?;
    std::fs::write(root.join(".venv/a.py"), "")?;
    std::fs::remove_file(root.join("wait"))?;
    fake.settled().await;
    let error = list().await[0]["error"].to_string();
    assert!(error.contains(".venv/a.py was added"), "{error}");
    expect(
        told(None).await,
        "stale",
        false,
        "another state of the code",
    );
    std::fs::remove_dir_all(root.join(".venv"))?;
    std::fs::write(root.join("wait"), "")?;
    fake.build(json!({})).await?;
    let cancel = crate::operations::Action::CancelBuild;
    fake.api
        .indexing(cancel, fake.scope.clone(), json!({}))
        .await?;
    fake.settled().await;
    expect(told(None).await, "cancelled", false, "was cancelled");
    std::fs::write(root.join("a.py"), "fn add() {}\n")?;
    expect(told(None).await, "stale", false, "agreed to an index");
    std::fs::remove_dir_all(root.join(".git"))?;
    expect(
        told(None).await,
        "no_git",
        false,
        "needs a Git working tree",
    );
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_inner_index_answers_for_what_the_outer_one_leaves_out() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let inner: Vec<_> = (0..10).map(|i| format!("lib/in/{i}.py")).collect();
    let mut files = vec![
        ("pyproject.toml", ""),
        ("a.py", add),
        // The root index holds two of 13 here, and its own one of them.
        ("lib/setup.cfg", ""),
        ("lib/a.py", add),
        ("lib/b.py", add),
        ("lib/c.py", add),
        // The configuration leaves this out.
        ("docs/requirements.txt", ""),
        ("docs/conf.py", ""),
        // Code of others does not count.
        ("vendor/v.py", ""),
    ];
    files.extend(inner.iter().map(|file| (file.as_str(), add)));
    let (_dir, root) = repository(&files);
    fake_index(&root, ".", &["a.py", "lib/a.py", "lib/b.py"])?;
    fake_index(&root, "lib", &["a.py", "c.py"])?;
    fake_index(&root, "docs", &[])?;
    let fake = Fake::new(&root).await?;
    fake.build(json!({})).await?;
    let list = fake.settled().await;
    assert_eq!(
        names(&list["builds"]),
        ["python .", "python docs", "python lib"],
        "{list}"
    );
    assert_eq!(list["parser"], json!([]));
    let answers = || {
        let reader = fake.api.code.reader(&fake.scope).unwrap();
        let snapshot = reader.snapshot("WORKTREE").unwrap();
        let all = crate::scip::Database::all(fake.data.path(), &fake.scope, &snapshot, None);
        let all: Vec<_> = all.iter().collect();
        ["lib/a.py", "lib/b.py", "lib/c.py"].map(|path| {
            let owner = crate::scip::owner(&all, path);
            owner.map_or("", |db| db.project()).to_owned()
        })
    };
    assert_eq!(answers(), [".", ".", "lib"]);
    // The list always says which files have no precise answers. Agents hear it
    // on opening where that is more than a few files.
    let left = [
        (None, "", false),
        (Some(json!({"files":1,"of":1})), "1 of 1. ", false),
        (
            Some(json!({"files":10,"of":13})),
            "10 of 13: lib/in (10). ",
            true,
        ),
    ];
    let open = fake.api.explore(json!({"path":root})).await?["navigation"].clone();
    for (i, (count, text, told)) in left.iter().enumerate() {
        let row = &list["builds"][i];
        assert_eq!(row["unanswered"], json!(count), "{row}");
        assert!(row["warnings"].to_string().contains(text), "{row}");
        assert_eq!(open[i]["warnings"].is_array(), *told, "{open}");
    }
    let detach = async |project: &str| {
        let what = (Some("python"), Some(project.to_owned()));
        let change = fake
            .api
            .change_index(fake.scope.clone(), "WORKTREE".into(), None, what);
        change.await.unwrap();
    };
    // The root's is what it was, whoever asks.
    let named = fake.build(json!({"project":"."})).await?;
    assert_eq!(named["build"]["state"], "attached", "{named}");
    // Asked for by name, the inner one is built again and answers for all it holds.
    let named = fake.build(json!({"project":"lib"})).await?;
    assert_ne!(named["build"]["state"], "attached", "{named}");
    fake.settled().await;
    assert_eq!(answers(), ["lib", ".", "lib"]);
    let again = fake.build(json!({"project":"lib"})).await?;
    assert_eq!(again["build"]["state"], "attached", "{again}");
    detach("lib").await;
    fake.build(json!({})).await?;
    fake.settled().await;
    assert_eq!(answers(), [".", ".", "lib"]);
    // Without the outer one it is all there is.
    detach(".").await;
    assert_eq!(answers(), ["lib", "", "lib"]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_comparison_says_which_projects_only_one_side_has_an_index_for() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let (_dir, root) = repository(&[
        (".gitignore", "index\n"),
        ("a/go.mod", ""),
        ("a/a.go", add),
        ("b/go.mod", ""),
        ("b/a.go", add),
    ]);
    fake_index(&root, "a", &["a.go"])?;
    fake_index(&root, "b", &["a.go"])?;
    commit(&root);
    let fake = Fake::new(&root).await?;
    let build = async |project: &str| {
        fake.build(json!({"project":project})).await.unwrap();
        fake.settled().await;
    };
    let said = async || {
        let input = json!({"path":root,"compare":"HEAD"});
        let open = fake.api.explore(input).await.unwrap();
        let rows = open["navigation"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 3, "{rows:?}");
        let said = |row: &Value| {
            let text = row["warnings"].to_string();
            match (
                text.contains("Its base has"),
                text.contains("Only the head"),
            ) {
                (true, false) => "base",
                (false, true) => "head",
                _ => "",
            }
        };
        rows.iter().map(said).collect::<Vec<_>>()
    };
    build("a").await;
    // A module that the base does not have says nothing about it.
    std::fs::create_dir(root.join("c"))?;
    std::fs::write(root.join("c/go.mod"), "")?;
    std::fs::write(root.join("c/a.go"), add)?;
    fake_index(&root, "c", &["a.go"])?;
    assert_eq!(said().await, ["base", "", ""]);
    build("a").await;
    build("c").await;
    // Both sides have one for a, and neither has one for b.
    assert_eq!(said().await, ["", "", ""]);
    build("b").await;
    assert_eq!(said().await, ["", "head", ""]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn what_lacked_something_is_built_first_and_said_once() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let (_dir, root) = repository(&[
        (".gitignore", "lacks\n"),
        ("a/go.mod", ""),
        ("a/a.go", add),
        ("b/go.mod", ""),
        ("b/a.go", add),
        ("c/go.mod", ""),
        ("c/a.go", add),
    ]);
    for project in ["a", "b", "c"] {
        fake_index(&root, project, &["a.go"])?;
    }
    for project in ["a", "b"] {
        std::fs::write(root.join(project).join("lacks"), "")?;
    }
    let fake = Fake::new(&root).await?;
    fake.limit(2).await;
    let build = async || names(&fake.build(json!({})).await.unwrap()["builds"]);
    assert_eq!(build().await, ["go a", "go b"]);
    let list = fake.settled().await;
    assert_eq!(
        names(&list["builds"]),
        ["go a failed", "go b failed"],
        "{list}"
    );
    let [first, second] = [0, 1].map(|i| list["builds"][i]["error"].as_str().unwrap());
    assert!(
        first.contains("build again. The same stopped b. The indexer said: "),
        "{first}"
    );
    assert!(second.starts_with("Missing Go packages required by this module, as for a. The"));
    let mut open = fake.api.explore(json!({"path":root})).await?["navigation"].take();
    super::navigation_requirements(&mut open, &fake.scope, Some(""), |_| {
        Some(fake.data.path().into())
    });
    assert!(
        open[0]["guidance"].as_str().unwrap().contains("stopped b"),
        "{open}"
    );
    assert_eq!(open[1]["guidance"], Value::Null, "{open}");
    // The person followed the advice in one of the two.
    std::fs::remove_file(root.join("a/lacks"))?;
    assert_eq!(build().await, ["go a", "go b"]);
    fake.settled().await;
    // The other had its second chance. What is current takes no place.
    assert_eq!(build().await, ["go a", "go c", "go b"]);
    fake.settled().await;
    fake.api.shutdown().await;
    Ok(())
}

/// The project around them goes first then, and normally holds them.
#[tokio::test]
async fn projects_inside_one_that_lacked_something_wait_for_it() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let (_dir, root) = repository(&[
        (".gitignore", "lacks\n"),
        ("setup.py", ""),
        ("a.py", add),
        ("in/setup.py", ""),
        ("in/a.py", add),
        ("in/b.py", add),
    ]);
    fake_index(&root, ".", &["a.py", "in/a.py", "in/b.py"])?;
    fake_index(&root, "in", &["a.py"])?;
    let lacks = |project: &str| root.join(project).join("lacks");
    for project in [".", "in"] {
        std::fs::write(lacks(project), "")?;
    }
    let fake = Fake::new(&root).await?;
    let build = async |fake: &Fake| {
        let started = names(&fake.build(json!({})).await.unwrap()["builds"]);
        assert_eq!(started, ["python ."]);
        names(&fake.settled().await["builds"])
    };
    assert_eq!(build(&fake).await, ["python . failed", "python in failed"]);
    std::fs::remove_file(lacks("."))?;
    // Nothing is left of the failure inside it.
    assert_eq!(build(&fake).await, ["python ."]);
    fake.api.shutdown().await;
    // If it still fails, the one inside is built after it.
    std::fs::write(lacks("."), "")?;
    let fake = Fake::new(&root).await?;
    assert_eq!(build(&fake).await, ["python . failed", "python in failed"]);
    std::fs::remove_file(lacks("in"))?;
    assert_eq!(build(&fake).await, ["python . failed", "python in"]);
    // The first of these does not match its file.
    let index = std::fs::read(root.join("in/index"))?;
    let other = "\x12\x18\x0a\x04b.py\x12\x10\x0a\x03\0\x63\x66\x12\x07local 1\x18\x01";
    std::fs::write(root.join("in/index"), [&index, other.as_bytes()].concat())?;
    fake.build(json!({"project":"in"})).await?;
    let list = fake.settled().await;
    let why = "2 of 3: in/b.py, in/setup.py. Review Master leaves out 1 of them, such as in/b.py: SCIP column outside the line. The indexer or the project's configuration can leave out the rest.";
    assert!(list["builds"].to_string().contains(why), "{list}");
    fake.api.shutdown().await;
    Ok(())
}

/// Also where only one of the indexers has to be fetched.
#[tokio::test]
async fn projects_in_two_languages_share_an_offer() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        ("setup.py", ""),
        ("a.py", ""),
        ("package.json", "{}"),
        ("a.js", ""),
        (".gitignore", "wait\nfail\n"),
    ]);
    let fake = Fake::new(&root).await?;
    // Python is queued. What fails is the code that is there when its turn comes.
    std::fs::write(root.join("wait"), "")?;
    fake.build(json!({})).await?;
    std::fs::write(root.join("a.py"), "1")?;
    std::fs::write(root.join("fail"), "")?;
    std::fs::remove_file(root.join("wait"))?;
    let list = fake.settled().await;
    assert_eq!(list["parser"][1]["state"], "failed", "{list}");
    std::fs::write(root.join("a.py"), "2")?;
    // The code of the other one is still what failed.
    let list = fake.settled().await;
    assert_eq!(
        names(&list["parser"]),
        ["typescript . failed", "python ."],
        "{list}"
    );
    std::fs::write(root.join("a.js"), "2")?;
    let offers = async || {
        let open = fake.api.explore(json!({"path":root})).await.unwrap();
        let rows = open["navigation"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["guidance"], rows[1]["guidance"]);
        rows[0]["guidance"].as_str().unwrap().contains("downloads")
    };
    assert!(!offers().await);
    let remove = crate::operations::Action::RemoveIndexer;
    let python = json!({"language":"python"});
    fake.api.indexing(remove, String::new(), python).await?;
    assert!(offers().await);
    fake.api.shutdown().await;
    Ok(())
}

/// Each project and, unless it was built, what became of it.
fn names(rows: &Value) -> Vec<String> {
    let rows = rows.as_array().unwrap().iter();
    rows.map(|r| {
        let state = match r["state"].as_str() {
            Some(state @ ("failed" | "cancelled")) => format!(" {state}"),
            _ => String::new(),
        };
        let [language, project] = ["language", "project"].map(|k| r[k].as_str().unwrap());
        format!("{language} {project}{state}")
    })
    .collect()
}

#[tokio::test]
async fn one_request_builds_each_project_below_the_root() -> anyhow::Result<()> {
    use std::fs;
    let add = "fn add() {}\n";
    let (_dir, root) = repository(&[
        // The root index holds half of lib and nothing of tools.
        ("pyproject.toml", ""),
        ("a.py", add),
        ("lib/setup.py", ""),
        ("lib/b.py", add),
        ("tools/setup.py", ""),
        ("tools/c.py", add),
        // The second Cargo project changes the tree the first was built for.
        ("agent/Cargo.toml", ""),
        ("agent/a.rs", add),
        ("agent/b.rs", add),
        ("native/Cargo.toml", ""),
        ("native/a.rs", add),
        ("native/lock", ""),
        ("web/tsconfig.json", "{}"),
        ("web/fail", ""),
        ("web/a.ts", add),
        ("web/app/package.json", "{}"),
        ("web/app/a.ts", add),
        ("web/app/site/tsconfig.json", "{}"),
        ("web/app/site/a.ts", add),
        ("api/go.mod", ""),
        ("api/a.go", add),
    ]);
    let scope = root.to_str().unwrap().to_owned();
    let write = |project: &str, files: &[&str]| fake_index(&root, project, files);
    write(".", &["a.py", "lib/b.py"])?;
    write("lib", &["b.py"])?;
    write("tools", &["c.py"])?;
    write("agent", &["a.rs", "b.rs"])?;
    write("native", &["a.rs"])?;
    write("web", &["a.ts"])?;
    write("web/app", &["a.ts"])?;
    write("web/app/site", &["a.ts"])?;
    // Packages installed at the root serve every project.
    fs::create_dir(root.join("node_modules"))?;
    write("api", &["a.go"])?;
    let fake = Fake::new(&root).await?;
    let api = &fake.api;
    let build = async |args: Value| fake.build(args).await;
    let settled = async || fake.settled().await;
    let open = api.explore(json!({"path":root})).await?;
    let rows = open["navigation"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|r| r["state"] == "not_built"));
    let started = build(json!({})).await?;
    assert_eq!(
        names(&started["builds"]),
        [
            "rust agent",
            "rust native",
            "python .",
            "typescript web",
            "go api"
        ]
    );
    assert_eq!(started["left_out"], json!([]));
    let list = settled().await;
    // web failed, so web/app got an index of its own. Its default options
    // leave web/app/site out, which is one more than the default limit.
    assert_eq!(
        names(&list["builds"]),
        [
            "typescript web failed",
            "rust agent",
            "rust native",
            "typescript web/app",
            "python .",
            "python tools",
            "go api"
        ],
        "{list}"
    );
    assert_eq!(
        names(&list["parser"]),
        ["typescript web failed", "typescript web/app/site"]
    );
    assert!(!list.to_string().contains("No node_modules"), "{list}");
    let partly = |list: &Value| {
        let mut rows = list["builds"].as_array().unwrap().iter();
        let outer = rows.find(|r| r["language"] == "python" && r["project"] == ".");
        outer.unwrap()["partly_covered"].clone()
    };
    assert_eq!(partly(&list), json!([{"project":"lib","files":1,"of":2}]));

    // A named project is built where another index already holds it.
    let named = build(json!({"project":"./lib/"})).await?;
    assert_eq!(names(&named["builds"]), ["python lib"]);
    let list = settled().await;
    assert!(names(&list["builds"]).contains(&"python lib".into()));
    assert_eq!(partly(&list), Value::Null);
    let detach = json!({"repo":scope,"commit":"WORKTREE","language":"python","project":"./lib/"});
    let mut operations = crate::operations::OPERATIONS.iter();
    let op = operations.find(|o| o.name == "detach_index").unwrap();
    let caller = rvw_core::AgentSession::new("test".into())?;
    let detached = api.dispatch(op, caller, detach).await?;
    assert_eq!(detached["removed"], true);
    let list = settled().await;
    assert!(names(&list["builds"]).contains(&"python .".into()));
    assert!(!names(&list["builds"]).contains(&"python lib".into()));
    // Both read a path the same way. Only a project here can be detached.
    let detach = json!({"repo":scope,"commit":"WORKTREE","project":"web/../lib"});
    let caller = rvw_core::AgentSession::new("test".into())?;
    let error = api.dispatch(op, caller, detach).await.unwrap_err();
    assert!(error.to_string().contains("contains \"..\""), "{error}");
    for project in ["..", "web/../lib", "a.py", "missing", "/", "/lib"] {
        assert!(
            build(json!({"language":"python","project":project}))
                .await
                .is_err(),
            "{project}"
        );
    }

    // The limit counts what has to be built. Asking again continues.
    api.change_index(scope.clone(), "WORKTREE".into(), None, (None, None))
        .await?;
    fs::remove_file(root.join("web/fail"))?;
    fake.limit(3).await;
    let first = build(json!({})).await?;
    assert_eq!(
        names(&first["left_out"]),
        [
            "go api",
            "typescript web/app",
            "typescript web/app/site",
            "typescript web"
        ]
    );
    // The limit also holds for what a finished index left out.
    let list = settled().await;
    assert!(names(&list["parser"]).contains(&"python tools".into()));
    let second = build(json!({})).await?;
    assert_eq!(
        names(&second["left_out"]),
        ["typescript web/app/site", "typescript web"],
        "{second}"
    );
    assert_eq!(names(&second["builds"]).len(), 6);
    settled().await;
    assert_eq!(build(json!({})).await?["left_out"], json!([]));
    assert_eq!(settled().await["parser"], json!([]));
    // Detaching one project leaves the others and what is said about them.
    api.change_index(
        scope.clone(),
        "WORKTREE".into(),
        None,
        (None, Some(".".into())),
    )
    .await?;
    let reused = || {
        api.reused(&api.code.reader(&scope).unwrap(), &scope)
            .unwrap()
    };
    assert!(reused().contains(&("rust", "native".into())));
    assert!(!reused().contains(&("python", ".".into())));
    // This applies to the module from outside, so the saved tree is the same.
    let module = ("go", "api".into());
    assert!(reused().contains(&module));
    fs::write(root.join("../go.work"), "")?;
    assert!(!reused().contains(&module));
    assert!(crate::scip::repositories(fake.data.path()).contains(&scope));
    fake.api.shutdown().await;
    Ok(())
}

// Cargo runs the build scripts for rust-analyzer, which reports each and then
// loads what they wrote.
#[tokio::test]
async fn generated_code_is_final_once_the_last_build_script_was_reported() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        (".gitignore", "target\nlate\nread\n"),
        ("Cargo.toml", ""),
        ("a.rs", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.rs"])?;
    let out = root.join("target/debug/build/fruit-1/out");
    std::fs::create_dir_all(&out)?;
    std::fs::write(out.join("a.rs"), "before")?;
    let fake = Fake::new(&root).await?;
    let recipe = super::recipe("rust").unwrap();
    let release = fake.api.settings().value(&recipe.setting());
    let program = install::target(recipe, fake.data.path(), &release).join(recipe.program);
    let script = "#!/bin/sh\nset -e\nreport() { echo \"rust-analyzer: Loading build script $1 run\"; /bin/sleep 0.1; }\n\
        code=target/debug/build/fruit-1/out/a.rs\n\
        report stone\necho one > $code\nreport fruit\n\
        if test -f late; then while ! test -f read; do /bin/sleep 0.02; done; echo two > $code; fi\n\
        echo 'Generating SCIP finished'\n/bin/cp index \"$4\"\n";
    std::fs::write(&program, script)?;
    let hash = blake3::hash(script.as_bytes()).to_string();
    std::fs::write(program.with_extension("hash"), hash)?;
    fake.build(json!({})).await?;
    let list = fake.settled().await;
    assert_eq!(list["builds"][0]["state"], "attached", "{list}");
    std::fs::write(out.join("a.rs"), "before")?;
    std::fs::write(root.join("late"), "")?;
    fake.build(json!({})).await?;
    // The script goes on once the last report was read.
    let read = || {
        fake.api.builds.list(None).unwrap()[0]
            .progress
            .contains("fruit")
    };
    let start = std::time::Instant::now();
    while !read() {
        assert!(start.elapsed() < Duration::from_secs(15));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    std::fs::write(root.join("read"), "")?;
    let error = fake.settled().await["builds"][0]["error"].to_string();
    assert!(error.contains("out/a.rs changed"), "{error}");
    fake.api.shutdown().await;
    Ok(())
}

/// A project that needs a package installed.
const PACKAGE: &str = r#"{"devDependencies":{"typescript":"5"}}"#;

#[tokio::test]
async fn packages_missing_inside_a_project_are_said_before_it_is_built() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        ("tsconfig.json", r#"{"include":["root.ts"]}"#),
        ("root.ts", "fn add() {}\n"),
        // Nothing to install.
        (
            "none/package.json",
            r#"{"name":"none","version":"1.0.0","dependencies":{}}"#,
        ),
        ("none/a.ts", ""),
        ("a/tsconfig.json", "{}"),
        ("a/package.json", PACKAGE),
        ("a/a.ts", ""),
        // Declared above.
        ("a/in/tsconfig.json", "{}"),
        ("a/in/a.ts", ""),
        ("b/package.json", r#"{"peerDependencies":{"a":"1"}}"#),
        ("b/a.ts", ""),
        ("c/package.json", "unreadable"),
        ("c/a.ts", ""),
    ]);
    fake_index(&root, ".", &["root.ts"])?;
    let fake = Fake::new(&root).await?;
    fake.limit(1).await;
    let line =
        "Projects inside this one with packages that are not installed, 4: a, a/in, b and 1 more. ";
    let said = |row: &Value| {
        let warnings = row["warnings"].as_array().unwrap();
        assert!(
            warnings.len() == 1 && warnings[0].as_str().unwrap().starts_with(line),
            "{row}"
        );
    };
    said(&fake.settled().await["parser"][0]);
    said(&fake.api.explore(json!({"path":root})).await?["navigation"][0]);
    said(&fake.build(json!({})).await?["build"]);
    // The finished index holds the outer project, which lacks nothing.
    let done = fake.settled().await;
    let built = done["builds"][0]["warnings"].to_string();
    assert!(!built.contains("node_modules"), "{done}");
    // Said once for the three that have none.
    let rows = done["parser"].as_array().unwrap();
    let warned: Vec<_> = rows.iter().filter(|r| r["warnings"].is_array()).collect();
    assert_eq!(warned.len(), 1, "{done}");
    assert_eq!(warned[0]["project"], "a");
    let text = warned[0]["warnings"][0].as_str().unwrap();
    assert!(text.ends_with("The same for b, c."), "{text}");
    // The root has packages installed now, all but one of its own. Those of
    // a and a/in are still missing.
    std::fs::create_dir(root.join("node_modules"))?;
    std::fs::write(root.join("package.json"), PACKAGE)?;
    std::fs::write(root.join("root.ts"), "fn add() {}\n\n")?;
    let stale = fake.settled().await["parser"][0].clone();
    assert_eq!(
        (
            &stale["project"],
            &stale["state"],
            &stale["projects_inside"]
        ),
        (&json!("."), &json!("stale"), &json!(5))
    );
    let warnings = [0, 1].map(|i| stale["warnings"][i].as_str().unwrap());
    assert!(warnings[0].contains("1 of 1"), "{stale}");
    assert!(warnings[1].contains("not installed, 2: a, a/in. "));
    fake.api.shutdown().await;
    Ok(())
}

#[test]
fn packages_count_as_installed_where_node_finds_them() -> anyhow::Result<()> {
    let own = r#"{"dependencies":{"@a/b":"1","c":"1"},"peerDependencies":{"d":"1"}}"#;
    let (_dir, root) = repository(&[("package.json", PACKAGE), ("app/package.json", own)]);
    let said = || {
        languages::lacking(
            &mut Reads::default(),
            "typescript",
            &root.join("app"),
            &root,
            None,
        )
    };
    let starts = |text: &str| assert!(said().unwrap().starts_with(text), "{:?}", said());
    let install = |at: &str| std::fs::create_dir_all(root.join(at));
    starts("No node_modules.");
    // Those of the root say nothing about an app that installs its own.
    install("node_modules/@a/b")?;
    starts("Packages named in package.json that are not installed: 1 of 2.");
    install("app/node_modules/c")?;
    assert_eq!(said(), None);
    std::fs::remove_dir_all(root.join("node_modules"))?;
    std::fs::write(root.join(".pnp.cjs"), "")?;
    starts("Packages are installed with Yarn Plug'n'Play");
    Ok(())
}

#[test]
fn python_finds_the_projects_own_environment_and_its_packages() -> anyhow::Result<()> {
    use std::fs::write;
    // scip-python's parser rejects the last line.
    let config = "[project]\nname = \"Shop\"\nversion = \"1.0\"\ndependencies = [\"Typing_Extensions>=4\", \"attrs\", \"old; python_version < '3'\"]\n[tool.x]\na = [1, \"b\"]\n";
    let (_dir, root) = repository(&[("pyproject.toml", config), ("app/a.py", "")]);
    let python = super::recipe("python").unwrap();
    let given = [("PATH".to_owned(), "/bin".to_owned())];
    let app = root.join("app");
    // A file in the output says nothing about pip.
    let mut causes = python.causes.iter();
    assert!(causes.all(|c| !"src/pipeline.py".contains(c.text)));
    let chosen = |env: &[_]| super::python::chosen(&mut Reads::default(), python, env, &app, &root);
    let lacks = |env| languages::lacking(&mut Reads::default(), "python", &app, &root, env);
    assert_eq!(chosen(&given), given);
    assert!(lacks(None).unwrap().starts_with("No active Python virtual"));
    let own = root.join(".venv");
    let site = own.join("lib/python3.13/site-packages");
    let put = |path: &str, text: &str| {
        let path = site.join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        write(path, text)
    };
    let dist = "typing_extensions-4.1.dist-info";
    put(
        &format!("{dist}/METADATA"),
        "Name: typing_extensions\nVersion: 4.1\n",
    )?;
    put(
        &format!("{dist}/RECORD"),
        "typing_extensions.py,sha256=a,1\n../../../bin/x.py,,\nREADME,,\n",
    )?;
    // What another Python left is not read.
    std::fs::create_dir_all(own.join("lib/python3.14/site-packages"))?;
    let home = root.join("home");
    std::fs::create_dir_all(home.join("bin"))?;
    std::fs::create_dir_all(home.join("lib/python3.13"))?;
    write(home.join("bin/python3.13"), "")?;
    write(home.join("lib/python3.13/os.py"), "")?;
    // Homebrew has a link there.
    let brew = root.join("brew/bin");
    std::fs::create_dir_all(&brew)?;
    std::os::unix::fs::symlink(home.join("bin/python3.13"), brew.join("python3.13"))?;
    let settings = format!("home = {}\nversion = 3.13.1\n", brew.display());
    write(own.join("pyvenv.cfg"), &settings)?;
    // It can come with the repository, so its programs are not on the PATH.
    let env = chosen(&given);
    let dir = own.to_str().unwrap();
    let named = |name: &str| (name.to_owned(), dir.to_owned());
    assert_eq!(env[0], given[0]);
    assert_eq!(env[1..], [named("VIRTUAL_ENV"), named("RVW_PYTHON")]);
    // An environment that is active decides.
    let other = [("VIRTUAL_ENV".to_owned(), "/other".to_owned())];
    assert_eq!(chosen(&other), other);
    let empty = [("VIRTUAL_ENV".to_owned(), String::new())];
    assert_eq!(chosen(&empty), env[1..]);
    // Neither pip nor a package with a condition is needed.
    assert_eq!(
        json!(super::python::answer(&own).unwrap().1),
        json!([{"name":"typing_extensions","version":"4.1","files":["typing_extensions.py"]}])
    );
    assert!(lacks(Some(dir)).unwrap().contains(".venv: 1 of 2."));
    // The kinds that setup.py leaves, and one installed for editing.
    let meta = |name| format!("Name: {name}\nVersion: 1\n");
    put("attrs-1.egg-info/PKG-INFO", &meta("attrs"))?;
    let author = b"Name: latin\nVersion: 1\nAuthor: J\xf6rg\n";
    write(site.join("latin-1.egg-info"), author)?;
    put(
        "attrs-1.egg-info/installed-files.txt",
        "../attr.py\nPKG-INFO\n",
    )?;
    put("attr.py", "")?;
    put("file-1.egg-info", &meta("file"))?;
    put("old-1.egg/EGG-INFO/PKG-INFO", &meta("old"))?;
    put("old-1.egg/EGG-INFO/SOURCES.txt", "setup.cfg\nold.py\n")?;
    // The source says more than the environment about that one.
    put("edited-1.dist-info/METADATA", &meta("edited"))?;
    put("../../../../src/edited.egg-info/PKG-INFO", &meta("edited"))?;
    put("../../../../src/edited.egg-info/SOURCES.txt", "edited.py\n")?;
    put("a.txt", "../../../../src\n")?;
    put("z.pth", "../../../../src\n")?;
    put(
        "easy-install.pth",
        "# note\nimport x\n\n./old-1.egg\n./gone\n",
    )?;
    let (mut answer, found) = super::python::answer(&own).unwrap();
    let package = |name: &str| found.iter().find(|p| p["name"] == name).unwrap();
    let files = |name: &str| package(name)["files"].clone();
    assert_eq!(files("attrs"), json!(["attr.py"]));
    assert_eq!(files("old"), json!(["old.py"]));
    assert_eq!(files("edited"), json!(["edited.py"]));
    assert!(
        ["file", "latin", "edited"]
            .iter()
            .all(|n| package(n)["version"] == "1")
    );
    assert_eq!(lacks(Some(dir)), None);
    // Opening the project says the same.
    let mut opened = json!([{"language":"python","project":"app"}]);
    super::navigation_requirements(&mut opened, root.to_str().unwrap(), None, |_| None);
    assert_eq!(opened[0]["warnings"], Value::Null, "{opened}");
    let library = home.canonicalize()?.join("lib/python3.13");
    let sites = ["./old-1.egg", "../../../../src"];
    let mut path = vec![library.clone(), library.join("lib-dynload"), site.clone()];
    path.extend(sites.iter().map(|s| site.join(s)));
    // PYTHONPATH comes first where the tests run with one.
    let paths = answer["path"].take();
    assert!(
        paths
            .as_array()
            .unwrap()
            .ends_with(json!(path).as_array().unwrap())
    );
    assert_eq!(
        answer,
        json!({"path":null,"prefix":own,"major":3,"minor":13})
    );
    // uv has another word for the version.
    write(
        own.join("pyvenv.cfg"),
        settings.replace("version", "version_info"),
    )?;
    assert_eq!(super::python::answer(&own).unwrap().0["minor"], 13);
    // Only its own Python can list these. It is not run, so pip is asked if
    // the environment is active, and otherwise it is not used.
    let not_used = || {
        assert!(super::python::answer(&own).is_none());
        assert_eq!(chosen(&given), given);
        assert!(lacks(None).unwrap().contains(".venv is not used, because"));
    };
    put("zip.pth", "zipped.egg\n")?;
    put("zipped.egg", "")?;
    not_used();
    std::fs::remove_file(site.join("zip.pth"))?;
    assert_ne!(chosen(&given), given);
    write(
        own.join("pyvenv.cfg"),
        format!("{settings}include-system-site-packages = true\n"),
    )?;
    not_used();
    let args = ["--project-name=Shop", "--project-version=1.0"];
    assert_eq!(super::python::identity(&app, &root), args);
    // A valid file is no fault of the project, and matters only with settings.
    let unread = || super::python::unread(&app, &root, &python.warnings[0]);
    assert_eq!(unread(), None);
    write(
        root.join("pyproject.toml"),
        format!("{config}[tool.pyright]\n"),
    )?;
    assert!(unread().unwrap().contains("although it is valid"));
    write(root.join("pyproject.toml"), "[")?;
    assert!(unread().unwrap().starts_with("Missing readable Python"));
    Ok(())
}

/// Names through l29 take the disk many times as long as others. macOS allows
/// 32 links and 1,024 characters.
fn chain(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::symlink;
    std::fs::create_dir(dir.join("step"))?;
    symlink(".", dir.join("l0"))?;
    for i in 1..30 {
        let to = format!("{}l{}", "step/../".repeat(50), i - 1);
        symlink(to, dir.join(format!("l{i}")))?;
    }
    Ok(())
}

#[test]
fn what_was_not_read_is_not_called_missing() -> anyhow::Result<()> {
    use std::fs::{create_dir, write};
    let (_dir, root) = repository(&[("in/a.ts", ""), ("two/package.json", PACKAGE)]);
    let lacks = |reads: &mut Reads, at: &str| {
        languages::lacking(reads, "typescript", &root.join(at), &root, None).unwrap()
    };
    // One package.json is over the limit, and the other's package is missing.
    create_dir(root.join("node_modules"))?;
    let large = format!("{}{PACKAGE}", " ".repeat(1 << 20));
    write(root.join("in/package.json"), large)?;
    let project = |at| Project::new(super::recipe("typescript").unwrap(), at);
    let (outer, one, two) = (project("."), project("in"), project("two"));
    let inside =
        |of: &[&Project]| lacking_inside(&mut Reads::default(), root.to_str().unwrap(), &outer, of);
    let said = inside(&[&one]).unwrap();
    assert!(said.contains("in/package.json was not read."), "{said}");
    assert!(!said.contains("nstall their"), "{said}");
    let said = inside(&[&one, &two]).unwrap();
    assert!(said.contains("not installed, 1: two."), "{said}");
    assert!(said.contains("in/package.json was not read."), "{said}");
    // Looking up each name uses the budget, a fiftieth of it here.
    chain(&root)?;
    let hostile = root.join("hostile");
    create_dir(&hostile)?;
    std::os::unix::fs::symlink("../l28", hostile.join("node_modules"))?;
    let names: serde_json::Map<_, _> = (0..20_000).map(|i| (format!("p{i}"), json!("1"))).collect();
    let package = json!({"dependencies":names}).to_string();
    write(hostile.join("package.json"), package)?;
    let mut reads = Reads::default();
    reads.left /= 50;
    let said = lacks(&mut reads, "hostile");
    assert!(
        said.contains("was not read. Reading the files before it took too long"),
        "{said}"
    );
    assert_eq!(reads.left, 0);
    // Nor is an environment.
    let own = root.join(".venv");
    std::fs::create_dir_all(own.join("lib/python3.13/site-packages"))?;
    write(own.join("pyvenv.cfg"), "")?;
    assert_eq!(super::python::nearby(&mut reads, &root, &root), None);
    let said = languages::lacking(&mut reads, "python", &root, &root, None).unwrap();
    assert!(
        said.contains(".venv") && said.contains("was not read."),
        "{said}"
    );
    Ok(())
}

#[test]
fn python_says_what_the_projects_files_say_about_its_packages() -> anyhow::Result<()> {
    let build = "[build-system]\nrequires = []\n";
    let me = "[project]\nname = \"Me\"\ndependencies = [\"me[all]\", \"attrs\"]\n";
    let groups = "[dependency-groups]\ndev = []\n\"a`b\" = []\ntests = []\n";
    let groups = &[me, groups, &"n".repeat(40), " = []\n"].concat();
    let many: String = (0..5000).map(|i| format!("g{i} = []\n")).collect();
    let many = &[me, "[dependency-groups]\n", &many].concat();
    let own = "into its own .venv, which counts once no other environment is active, then build the index.";
    for (files, says) in [
        (
            vec![("pyproject.toml", &**groups), ("uv.lock", "")],
            "The project has a uv.lock with the dependency groups dev, tests and more. Install its packages with uv",
        ),
        (
            vec![("pyproject.toml", me), ("../uv.lock", "")],
            "The project has a uv.lock further up. Install its packages with uv",
        ),
        // That lock file is of another project.
        (
            vec![
                ("requirements.txt", ""),
                ("../uv.lock", ""),
                ("../pyproject.toml", me),
            ],
            "The project has requirements.txt. Install its packages",
        ),
        (
            vec![("poetry.lock", "")],
            "has a poetry.lock. Install its packages with Poetry",
        ),
        (
            vec![("pdm.lock", "")],
            "has a pdm.lock. Install its packages with PDM",
        ),
        (
            vec![("Pipfile.lock", "")],
            "has a Pipfile.lock. Install its packages with Pipenv",
        ),
        (
            vec![
                ("requirements.txt", ""),
                ("requirements-dev.txt", ""),
                ("requirements`x.txt", ""),
                ("setup.py", ""),
            ],
            "The project has requirements-dev.txt, requirements.txt, setup.py and more. Install its packages",
        ),
        // Of another directory, or only settings.
        (
            vec![
                ("pyproject.toml", "[tool.x]"),
                ("../poetry.lock", ""),
                ("../setup.py", ""),
            ],
            "may be missing. Install its packages",
        ),
        (
            vec![("pyproject.toml", build)],
            "The project has pyproject.toml. Install its packages",
        ),
    ] {
        let (_dir, root) = repository(&[("app/a.py", "")]);
        let app = root.join("app");
        for (name, text) in &files {
            std::fs::write(app.join(name), text)?;
        }
        let said = languages::lacking(&mut Reads::default(), "python", &app, &root, None).unwrap();
        assert!(said.contains(&format!("{says} {own}")), "{files:?} {said}");
    }
    let (_dir, root) = repository(&[("pyproject.toml", many)]);
    let said = languages::lacking(&mut Reads::default(), "python", &root, &root, None).unwrap();
    assert!(said.contains(" and more. ") && said.len() < 500, "{said}");
    // An environment that is there, and what is no package in either file.
    let (_dir, root) = repository(&[("pyproject.toml", me), ("requirements.txt", "")]);
    let own = root.join(".venv");
    std::fs::create_dir_all(own.join("lib/python3.13t/site-packages"))?;
    std::fs::write(own.join("pyvenv.cfg"), "version_info = 3.13.1\n")?;
    let lacks =
        || languages::lacking(&mut Reads::default(), "python", &root, &root, own.to_str()).unwrap();
    assert!(lacks().contains(": 1 of 1."), "{}", lacks());
    assert!(
        lacks().contains("Install its packages into its own .venv,"),
        "{}",
        lacks()
    );
    // Another one that is active is what the build uses.
    let other = root.join("other");
    std::fs::create_dir_all(other.join("lib/python3.13/site-packages"))?;
    std::fs::write(other.join("pyvenv.cfg"), "")?;
    let said = languages::lacking(
        &mut Reads::default(),
        "python",
        &root,
        &root,
        other.to_str(),
    );
    let place = "into the active environment if that is meant for this project, or else into its own .venv,";
    assert!(said.unwrap().contains(place));
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"Me\"\n")?;
    let lines = "attrs==1 # why; not\nsix\t# why\nurl @ https://x.y/z\nme[all]\n-r other.txt\n--no-index\nhttps://x.y/z\ngit+https://x.y/z\ndist/a.whl\nb-1-py3-none-any.whl\n\n";
    std::fs::write(root.join("requirements.txt"), lines)?;
    assert!(lacks().contains(": 3 of 3."), "{}", lacks());
    Ok(())
}

/// What a hostile repository can put where the project's files are read.
#[test]
fn reading_a_project_has_limits_and_takes_no_text_from_elsewhere() -> anyhow::Result<()> {
    use std::{fs::write, os::unix::fs::symlink};
    let (dir, root) = repository(&[("a.py", "")]);
    let project = |name: &str| -> anyhow::Result<PathBuf> {
        let site = root.join(name).join(".venv/lib/python3.13/site-packages");
        std::fs::create_dir_all(site.join("x-1.dist-info"))?;
        write(root.join(name).join("pyproject.toml"), "")?;
        write(
            root.join(name).join(".venv/pyvenv.cfg"),
            "version = 3.13.1\n",
        )?;
        write(site.join("x-1.dist-info/METADATA"), "Name: X\nVersion: 1\n")?;
        Ok(site)
    };
    let python = super::recipe("python").unwrap();
    // Too much for one file, one that has no size and no end, and one that
    // is not a file.
    let large = dir.path().join("large");
    std::fs::File::create(&large)?.set_len((16 << 20) + 1)?;
    let mut endless = vec![large.as_path(), Path::new("/dev/zero")];
    if cfg!(target_os = "linux") {
        endless.push(Path::new("/proc/self/pagemap"));
    }
    let start = Instant::now();
    let refused = |name: &str| {
        let at = root.join(name);
        let env = super::python::chosen(&mut Reads::default(), python, &[], &at, &root);
        assert_eq!(env, [], "{name}");
        let said = languages::lacking(&mut Reads::default(), "python", &at, &root, None);
        let said = said.unwrap();
        assert!(
            said.contains(".venv is not used, because its files"),
            "{name}: {said}"
        );
        assert!(super::python::answer(&at.join(".venv")).is_none());
    };
    for (i, target) in endless.iter().enumerate() {
        let inside = [
            "../../../pyvenv.cfg",
            "many.pth",
            "x-1.dist-info/METADATA",
            "x-1.dist-info/RECORD",
            "y-1.egg-info",
        ];
        for (j, file) in inside.iter().enumerate() {
            let name = format!("env{i}{j}");
            let file = project(&name)?.join(file);
            std::fs::remove_file(&file).ok();
            symlink(target, file)?;
            refused(&name);
        }
        for (language, file) in [
            ("typescript", "package.json"),
            ("python", "requirements.txt"),
            ("python", "pyproject.toml"),
        ] {
            let name = format!("{language}{i}{file}");
            project(&name)?;
            let at = root.join(&name);
            std::fs::remove_file(at.join(file)).ok();
            symlink(target, at.join(file))?;
            let own = super::python::nearby(&mut Reads::default(), &at, &root).unwrap();
            for installed in [false, true] {
                let said =
                    languages::lacking(&mut Reads::default(), language, &at, &root, own.to_str());
                let said = said.unwrap();
                assert!(said.contains(&format!("{file} was not read.")), "{said}");
                if !installed {
                    std::fs::create_dir(at.join("node_modules"))?;
                }
            }
        }
    }
    // One directory by thousands of names is read once.
    let site = project("routes")?;
    let mut routes = String::new();
    for i in 0..300 {
        let name = format!("p{i}-1.dist-info");
        std::fs::create_dir(site.join(&name))?;
        write(
            site.join(&name).join("METADATA"),
            format!("Name: p{i}\nVersion: 1\n"),
        )?;
        for by in ["", "x-1.dist-info/../", "p7-1.dist-info/../"] {
            routes.push_str(&format!("{by}{name}/..\n"));
        }
    }
    write(site.join("many.pth"), routes)?;
    let (answer, found) = super::python::answer(&root.join("routes/.venv")).unwrap();
    assert_eq!(
        (answer["path"].as_array().unwrap().len() - 2, found.len()),
        (1, 301)
    );
    // Too many directories, too many Pythons and too much in all.
    let site = project("directories")?;
    let mut lines = String::new();
    for i in 0..1001 {
        std::fs::create_dir(site.join(format!("d{i}")))?;
        lines.push_str(&format!("d{i}\n"));
    }
    write(site.join("many.pth"), lines)?;
    refused("directories");
    let site = project("pythons")?;
    for i in 0..8 {
        symlink("python3.13", site.join(format!("../../python{i}")))?;
    }
    refused("pythons");
    let site = project("chain")?;
    chain(&site)?;
    write(site.join("many.pth"), "l29/gone\n".repeat(100_000))?;
    // 50 ms of the budget.
    let mut reads = Reads::default();
    reads.left /= 200;
    assert_eq!(
        super::python::nearby(&mut reads, &root.join("chain"), &root),
        None
    );
    assert_eq!(reads.left, 0);
    let site = project("links")?;
    std::fs::File::create(site.join("record"))?.set_len(1 << 20)?;
    for i in 0..40 {
        let package = site.join(format!("p{i}-1.dist-info"));
        std::fs::create_dir(&package)?;
        symlink("../x-1.dist-info/METADATA", package.join("METADATA"))?;
        symlink("../record", package.join("RECORD"))?;
    }
    reads = Reads::default();
    reads.left /= 20;
    assert_eq!(
        super::python::nearby(&mut reads, &root.join("links"), &root),
        None
    );
    // Generous, for a debug build on a busy machine.
    assert!(
        start.elapsed() < Duration::from_secs(60),
        "{:?}",
        start.elapsed()
    );

    // Only what the directory is called gets into the index.
    let outside = dir.path().join("secret");
    write(&outside, "Name: hunter6-token\nVersion: hunter7\n")?;
    let site = project("secret")?;
    std::fs::remove_file(site.join("x-1.dist-info/METADATA"))?;
    symlink(&outside, site.join("x-1.dist-info/METADATA"))?;
    let sentence = dir.path().join("sentence");
    write(&sentence, "Name: w\nVersion: 7 secret words\n")?;
    std::fs::create_dir(site.join("w.egg-info"))?;
    symlink(&sentence, site.join("w.egg-info/PKG-INFO"))?;
    for name in ["y-2-py3.13.egg-info", "z.egg-info"] {
        std::fs::create_dir(site.join(name))?;
        symlink(&outside, site.join(name).join("PKG-INFO"))?;
    }
    // As uv links them.
    let real = dir.path().join("real");
    write(&real, "Name: Real.Name\nVersion: 1.0+a\n")?;
    std::fs::create_dir(site.join("real_name-1.0_a.dist-info"))?;
    symlink(&real, site.join("real_name-1.0_a.dist-info/METADATA"))?;
    let (_, found) = super::python::answer(&root.join("secret/.venv")).unwrap();
    let found: Vec<_> = found.iter().map(|p| [&p["name"], &p["version"]]).collect();
    assert_eq!(
        json!(found),
        json!([["Real.Name", "1.0+a"], ["x", "1"], ["y", "2"]])
    );
    Ok(())
}

#[test]
fn the_hook_goes_on_from_an_import_unless_another_declaration_has_its_name() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let script = dir.path().join("scip-python.js");
    // As in scip-python 0.6.8, which keeps a symbol for each place in the
    // source. Pyright gives an import the type 8.
    std::fs::write(
        &script,
        r#"class V{constructor(all){this.said=[];this.globalSymbols=new Map([[7,"First"]]);this.documentSymbols=new Map;
this.evaluator={resolveAliasDeclaration:d=>d.to,getDeclarationsForNameNode:e=>e.found,lookUpSymbolRecursive:()=>({symbol:{getDeclarations:()=>all}})}}
getPackageInfo(n){return n.own}
getScipSymbol(n){return this.globalSymbols.get(n.id)??n.id}
pushNewOccurrence(e,s){this.said.push(`${e.start}-${e.length} lacks ${s}`)}
visitName(e){const t=this.evaluator.getDeclarationsForNameNode(e)||[];const i=t[0];return this.emitDeclaration(e,i)}
emitDeclaration(e,t){this.said.push(this.getScipSymbol(t.node))}
makeScipSymbol(i){const e=this.evaluator.getDeclarationsForNameNode(i.name);if(e){const t=e[0],s=this.evaluator.resolveAliasDeclaration(t,!0);return s.node.id}}}
/*throw{currentFilepath:i.getFilePath(),error:e} e.initializeFromJson(t,i) e.matchFiles(this.pyrightConfig.include,this.pyrightConfig.exclude)*/
const file={statements:[{},{start:20,length:9}]},place=(id,own=true)=>({type:1,node:{id,own,parent:file}});
const star=(to,own=true)=>({type:8,node:{id:7,isWildcardImport:true,own},to});
const named=(to)=>({type:8,node:{id:"import",own:true},to});
const module_=(path)=>({type:8,node:{id:path,own:true},to:{type:8,path,node:{}}});
const say=(all,node={parent:file},found=all)=>{const v=new V(all);v.visitName({...node,found});console.log(v.said.join(", "))};
const base=place("base"),late=place("late"),local=place("local");
say([star(base)]);say([star(place("library",false))]);say([local]);
say([star(base),local]);say([star(base),star(late)]);say([named(base),local]);say([local,star(base)]);
say([star(base),local],undefined,[star(base)]);
const at={id:"local",own:true,parent:file};const own={type:1,node:at};at.found=[star(base),own];const v=new V(at.found);v.visitName(at);console.log(v.said.join(", "));
say([star(base),star(base)]);
const trySuite={},except={parent:{trySuite,exceptClauses:[]}},under={type:1,isInExceptSuite:true,node:{id:"local",own:true,parent:{parent:except}}};except.parent.exceptClauses.push(except);
const json=module_("json");json.node.parent={parent:trySuite};say([json,under]);say([star(base),under]);say([module_("os"),module_("os")]);say([star(place("library",false),false),local]);
const second={name:{found:[named(base)]}};second.name.found.push({type:8,node:second,to:late});console.log(new V().makeScipSymbol(second))"#,
    )?;
    let hook = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/indexing/python.cjs");
    let mut node = std::process::Command::new("node");
    node.arg("--require").arg(&hook).arg(&script);
    let said = String::from_utf8(node.output()?.stdout)?;
    let expected = [
        // One declaration, in the project, in a library and without an import.
        "base",
        "7",
        "local",
        // The parser answers, and the uses of what is covered lack this one.
        "0-29 lacks base",
        "0-29 lacks base, 0-29 lacks late",
        "0-29 lacks base",
        "0-29 lacks base",
        // "prod.DEBUG", for which Pyright gives the import only.
        "0-29 lacks base",
        // The covering declaration is still one.
        "local, 0-29 lacks base, 0-29 lacks local",
        // The same twice, and a fallback of "except ImportError".
        "base",
        "json",
        // The "except" of another statement than the import's.
        "0-29 lacks base",
        "os",
        // Two declarations in a library, as of "os.path".
        "7",
        // The name in the second of two imports.
        "late",
    ];
    assert_eq!(said.lines().collect::<Vec<_>>(), expected);
    Ok(())
}

#[test]
fn the_hook_leaves_out_a_file_that_stops_pyright_and_answers_for_python() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let script = dir.path().join("scip-python.js");
    // As in scip-python 0.6.8, without the two other texts that the hook replaces.
    let other = "python.cjs does not fit this scip-python\n";
    assert!((super::languages::PYTHON.warnings.iter()).any(|c| other.contains(c.text)));
    std::fs::write(
        &script,
        r#"["a.py","b.py"].forEach((p=>{const i={getFilePath:()=>p};try{if(p==="a.py")throw Error("Debug Failure")}catch(e){throw{currentFilepath:i.getFilePath(),error:e}}console.log(`indexed ${p}`)}));
const programs=require("child_process");
const tried=(f)=>{try{return String(f()).trim()}catch(e){return e.message}};
console.log(programs.execFileSync("sh",["-c","echo ran"],{encoding:"utf8"}).trim());
for(const f of [()=>programs.spawnSync("sh",["-c","echo ran"]).stdout,()=>programs.execSync("echo ran"),()=>programs.execFileSync("echo",["ran"])])console.log(tried(f));
console.log(tried(()=>programs.execSync("git rev-parse HEAD",{stdio:"pipe"})).startsWith("Review"));
const {writeFileSync}=require("fs"),{join}=require("path");
process.env.RVW_PYTHON_FILES=join(__dirname,"list");writeFileSync(process.env.RVW_PYTHON_FILES,'["src/a.py","tests/t.py","gen/g.py"]');
const spec=(d)=>({d,regExp:RegExp("^"+join(process.cwd(),d)+"($|/)")});
class C{initializeFromJson(d,m){this.include=d.include;this.exclude=(d.exclude??[]).map(spec)}files(){const s={matchFiles:(i)=>i?.map((f)=>join(process.cwd(),f))??["all"]};return new Set(s.matchFiles(this.pyrightConfig.include,this.pyrightConfig.exclude))}}
for(const d of [{},{include:["src/a.py"]},{include:["src/a.py",".ci/c.py"],exclude:["gen",".ci"]},{include:["src/a.py"],extends:"x"}]){const a=new C();a.pyrightConfig=a;a.initializeFromJson(d,1);
console.log([...a.files()].map((f)=>f.replace(process.cwd()+"/","")).join())}"#,
    )?;
    let hook = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/indexing/python.cjs");
    for (answer, said) in [
        (None, "ran\nran\nran\nran"),
        (
            Some("{}"),
            "{}\nReview Master does not run sh\nReview Master does not run echo ran\nReview Master does not run echo",
        ),
    ] {
        let mut node = std::process::Command::new("node");
        node.arg("--require").arg(&hook).arg(&script);
        node.env_remove("RVW_PYTHON");
        node.envs(answer.map(|a| ("RVW_PYTHON", a)));
        let expected = format!(
            "{other}{other}Left out a.py: Error: Debug Failure\nindexed b.py\n{said}\nfalse\nall\nsrc/a.py,tests/t.py,gen/g.py\nsrc/a.py,.ci/c.py,tests/t.py\nsrc/a.py\n"
        );
        assert_eq!(String::from_utf8(node.output()?.stdout)?, expected);
    }
    Ok(())
}

#[test]
fn the_hook_says_which_worktrees_are_read_also_through_a_link() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let trees = ["one", "two", "three"].map(|tree| root.join(tree));
    for tree in &trees {
        std::fs::create_dir(tree)?;
        std::fs::write(tree.join("a"), "text")?;
    }
    std::os::unix::fs::symlink(&trees[1], root.join("link"))?;
    let hook = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/indexing/worktrees.cjs");
    let read = "const fs=require('fs');for(const f of ['link/a','link/a','three/a'])console.log(fs.readFileSync(f,'utf8'))";
    let mut node = std::process::Command::new("node");
    node.arg("--require").arg(hook).args(["-e", read]);
    node.env("RVW_WORKTREES", json!(trees[..2]).to_string());
    let out = node.current_dir(&root).output()?.stdout;
    assert_eq!(
        String::from_utf8(out)?,
        "Read in worktree 1\ntext\ntext\ntext\n"
    );
    Ok(())
}

#[tokio::test]
async fn what_an_index_will_lack_is_said_before_it_is_built() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let (_dir, root) = repository(&[
        (".gitignore", "wait\n"),
        ("package.json", PACKAGE),
        ("a.js", add),
        ("b.js", add),
        ("c.js", add),
        ("in/one/package.json", "{}"),
        ("in/one/a.js", add),
        ("in/two/package.json", "{}"),
        ("in/two/a.js", add),
        ("web/tsconfig.json", "{}"),
        ("web/package.json", PACKAGE),
        ("web/a.ts", add),
        ("wait", ""),
    ]);
    // The root index leaves out what is inside.
    fake_index(&root, ".", &["a.js", "b.js", "c.js"])?;
    fake_index(&root, "in/one", &["a.js"])?;
    fake_index(&root, "web", &["a.ts"])?;
    let fake = Fake::new(&root).await?;
    fake.limit(3).await;
    let list = async || {
        let action = crate::operations::Action::ListIndexers;
        let list = fake.api.indexing(action, fake.scope.clone(), json!({}));
        list.await.unwrap()
    };
    let mut first = list().await["parser"].clone();
    let once = |warnings: &Value| {
        let text = warnings[0].as_str().unwrap();
        assert!(text.starts_with("No node_modules"), "{text}");
        assert!(text.ends_with(" The same for web."), "{text}");
    };
    once(
        &first[0]
            .as_object_mut()
            .unwrap()
            .remove("warnings")
            .unwrap(),
    );
    assert_eq!(
        first,
        json!([
            {"repo":fake.scope,"language":"typescript","project":".","state":"not_built","projects_inside":2},
            {"repo":fake.scope,"language":"typescript","project":"web","state":"not_built"}
        ])
    );
    let started = fake.build(json!({})).await?;
    assert_eq!(
        names(&started["builds"]),
        ["typescript .", "typescript web"]
    );
    once(&started["build"]["warnings"]);
    assert_eq!(started["builds"][1]["warnings"], Value::Null);
    assert_eq!(started["left_out"], json!([]));
    let note = started["note"].as_str().unwrap();
    assert!(note.contains("not named here: 2."), "{note}");
    // Without a repository, the list would leave out one with no saved index.
    let call = format!("rvw index list --repo {}, or", fake.scope);
    assert!(note.contains(&call), "{note}");
    // Installed while its build was queued.
    std::fs::create_dir_all(root.join("web/node_modules/typescript"))?;
    std::fs::remove_file(root.join("wait"))?;
    let done = fake.settled().await;
    // A busy machine can add a warning that memory was not measured.
    let warned = |i: usize| {
        let warnings = done["builds"][i]["warnings"].to_string();
        warnings.contains("No node_modules")
    };
    assert_eq!(
        names(&done["builds"]),
        ["typescript .", "typescript in/one", "typescript web"]
    );
    assert!(warned(0) && !warned(1) && !warned(2), "{done}");
    let text = done["builds"][0]["warnings"].to_string();
    assert!(text.contains("The same for in/one."), "{text}");
    let left = done["parser"].as_array().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(
        (&left[0]["project"], &left[0]["state"]),
        (&json!("in/two"), &json!("not_built"))
    );
    let next = fake.build(json!({})).await?;
    assert_eq!(next["note"], Value::Null, "{next}");
    fake.settled().await;
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_failed_project_makes_room_for_those_inside_it() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        ("a/setup.py", ""),
        ("a/fail", ""),
        ("a/a.py", ""),
        ("a/in/setup.py", ""),
        ("a/in/a.py", "fn add() {}\n"),
        ("b/setup.py", ""),
        ("b/fail", ""),
        ("b/a.py", ""),
        ("b/in/setup.py", ""),
        ("b/in/a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, "a/in", &["a.py"])?;
    fake_index(&root, "b/in", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    fake.limit(2).await;
    let first = fake.build(json!({})).await?;
    assert_eq!(names(&first["builds"]), ["python a", "python b"]);
    fake.settled().await;
    fake.limit(1).await;
    let second = fake.build(json!({})).await?;
    assert_eq!(names(&second["builds"]), ["python a/in"]);
    assert_eq!(
        names(&second["left_out"]),
        ["python b/in", "python a", "python b"]
    );
    fake.settled().await;
    // Those that failed take turns, so a repaired one is built.
    std::fs::remove_file(root.join("b/fail"))?;
    fake_index(&root, "b", &["a.py", "in/a.py"])?;
    fake.limit(3).await;
    let third = fake.build(json!({})).await?;
    let builds = ["python a/in", "python b/in", "python a"];
    assert_eq!(names(&third["builds"]), builds);
    fake.settled().await;
    fake.limit(1).await;
    let fourth = fake.build(json!({})).await?;
    assert_eq!(names(&fourth["left_out"]), ["python a"], "{fourth}");
    fake.settled().await;
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn the_members_of_a_cargo_workspace_are_built_with_it() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let workspace = "[workspace]\nmembers = [\"*\"]\nexclude = [\"apart\"]\n";
    let (_dir, root) = repository(&[
        (".gitignore", "index\nfail\n"),
        ("fail", ""),
        ("Cargo.toml", workspace),
        ("member/Cargo.toml", "[package]\nname = \"member\"\n"),
        ("member/a.rs", add),
        ("member/data/b.rs", add),
        ("member/data/c.rs", add),
        ("apart/Cargo.toml", ""),
        ("apart/a.rs", add),
        ("own/Cargo.toml", "[workspace]\n"),
        ("own/a.rs", add),
        // Cargo refuses it here, and the index of the root lacks it.
        ("stray/Cargo.toml", ""),
        ("stray/a.rs", add),
    ]);
    fake_index(&root, ".", &["member/a.rs"])?;
    for project in ["member", "apart", "own", "stray"] {
        fake_index(&root, project, &["a.rs"])?;
    }
    let fake = Fake::new(&root).await?;
    let built = async || -> anyhow::Result<Vec<String>> {
        fake.build(json!({})).await?;
        let mut built = names(&fake.settled().await["builds"]);
        built.sort();
        Ok(built)
    };
    assert_eq!(built().await?, ["rust . failed", "rust apart", "rust own"]);
    std::fs::remove_file(root.join("fail"))?;
    let all = ["rust .", "rust apart", "rust own", "rust stray"];
    assert_eq!(built().await?, all);
    // Cargo reads neither file in data.
    let snapshot = fake.api.code.reader(&fake.scope)?.snapshot("WORKTREE")?;
    let rows = fake.api.snapshot_indexes(&fake.scope, &snapshot);
    assert!(rows.iter().all(|r| r["unanswered"].is_null()), "{rows:?}");
    fake.api.shutdown().await;
    Ok(())
}

/// One round that builds. The one before it can find that the tree moved.
async fn rebuilt(api: &crate::Api, scope: &str) -> Option<String> {
    let before = api.builds.list(Some(scope)).unwrap().last().map(|b| b.id);
    loop {
        let done = api.keep(scope).await;
        if done.is_some() || api.builds.list(Some(scope)).unwrap().last().map(|b| b.id) != before {
            return done;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_wait_for_quiet_begins_again_with_each_edit() {
    let watches = super::Watches::default();
    let seconds = Duration::from_secs;
    // The window looks every few seconds, whether something changed or not.
    let waited = async |looks: &[(&str, u64)]| {
        let start = tokio::time::Instant::now();
        let window = async {
            for (tree, time) in looks {
                watches.looked("repo", tree, seconds(*time));
                tokio::time::sleep(seconds(4)).await;
            }
        };
        let still = async {
            tokio::task::yield_now().await;
            watches.still("repo").await;
            start.elapsed()
        };
        tokio::join!(window, still).1
    };
    let looks = ["one", "one", "two", "two", "three", "three"].map(|tree| (tree, 10));
    assert_eq!(waited(&looks).await, seconds(4 * 4 + 10));
    // Another number holds at once, also for a wait that has begun.
    let looks = [("four", 100), ("five", 100), ("five", 10), ("five", 10)];
    assert_eq!(waited(&looks).await, seconds(4 + 10));
}

/// Two hours with a window that looks every 2.5 s, sometimes late, with edits at
/// random times and, if asked, a build that writes a file. Gives the time of each
/// edit and of each index, and how the builds began.
async fn session(seed: u64, wait: u64, takes: u64, edits: f64, writes: bool) -> Session {
    use std::sync::{Arc, Mutex};
    let watches = Arc::new(super::Watches::default());
    let log = Arc::new(Mutex::new(Session::default()));
    let start = tokio::time::Instant::now();
    let hours = Duration::from_secs(7200);
    let mut random = seed;
    let mut next = move || {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % 1_000_000) as f64 / 1e6
    };
    let editor = async {
        while start.elapsed() < hours {
            tokio::time::sleep(Duration::from_secs_f64(-edits * (1.0 - next()).ln())).await;
            let mut log = log.lock().unwrap();
            log.tree += 1;
            log.edits.push(start.elapsed().as_secs_f64());
        }
    };
    let window = async {
        let mut before = String::new();
        for look in 0.. {
            if start.elapsed() > hours * 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2500)).await;
            let now = log.lock().unwrap().tree.to_string();
            // Every third answer is one from before.
            let seen = if look % 3 == 0 { &before } else { &now };
            if watches.looked("repo", seen, Duration::from_secs(wait)) {
                let (watches, log) = (watches.clone(), log.clone());
                tokio::spawn(async move {
                    loop {
                        watches.still("repo").await;
                        let tree = || log.lock().unwrap().tree.to_string();
                        let before = tree();
                        let more = match watches.next("repo", &before) {
                            Next::Wait => true,
                            Next::Nothing => false,
                            Next::Build => {
                                log.lock().unwrap().builds += 1;
                                tokio::time::sleep(Duration::from_secs(takes)).await;
                                if writes {
                                    log.lock().unwrap().tree += 1;
                                }
                                let round = Round {
                                    attached: tree() == before,
                                    failed: tree() != before,
                                    ..Default::default()
                                };
                                if round.attached {
                                    let mut log = log.lock().unwrap();
                                    log.indexes.push(start.elapsed().as_secs_f64());
                                }
                                watches.ended("repo", [&before, &tree()], round)
                            }
                        };
                        if watches.gave_up("repo") {
                            log.lock()
                                .unwrap()
                                .gave_up
                                .push(start.elapsed().as_secs_f64());
                        }
                        if more {
                            watches.again("repo");
                        } else if watches.over("repo", &tree()) {
                            return;
                        }
                    }
                });
            }
            before = now;
        }
    };
    tokio::join!(editor, window);
    std::mem::take(&mut *log.lock().unwrap())
}

#[derive(Default)]
struct Session {
    tree: u64,
    builds: usize,
    edits: Vec<f64>,
    indexes: Vec<f64>,
    gave_up: Vec<f64>,
}

#[tokio::test(start_paused = true)]
async fn an_index_comes_after_each_pause_however_much_was_edited_before() {
    let (mut pauses, mut told) = (0, 0);
    for (wait, takes) in [(30, 46), (5, 46)] {
        // A build that runs already, the wait and a build, with three late looks.
        let enough = (takes + wait + takes) as f64 + 3.0 * 2.5;
        for seed in 1..=16 {
            let mean = [60.0, 120.0][seed as usize % 2];
            let s = session(seed * 7919, wait, takes, mean, false).await;
            let ends = s.edits.iter().skip(1).copied().chain([f64::MAX]);
            for (edit, next) in s.edits.iter().zip(ends).filter(|(e, n)| n - *e > enough) {
                let during = |times: &[f64]| times.iter().any(|t| t > edit && *t <= edit + enough);
                pauses += 1;
                if !during(&s.indexes) {
                    // Three builds, each with an edit during it and none after it.
                    assert!(
                        during(&s.gave_up),
                        "{wait} {seed}: nothing after {edit}, {next}"
                    );
                    told += 1;
                }
            }
        }
        // One that writes files ends, and the next edit gives it three more.
        for seed in 1..=4 {
            let s = session(seed * 104_729, wait, takes, 900.0, true).await;
            assert!(s.indexes.is_empty() && s.builds >= 3);
            // The first look counts like an edit.
            let most = 3 * (s.edits.len() + 1);
            assert!(s.builds <= most, "{} of {most}", s.builds);
        }
    }
    assert!(pauses > 200 && told * 20 < pauses, "{told} of {pauses}");
}

#[tokio::test]
async fn a_detached_project_is_built_again_only_if_somebody_asks() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    let (_dir, root) = repository(&[
        (".gitignore", "index\nwait\n"),
        ("one/setup.py", ""),
        ("one/a.py", add),
        ("two/setup.py", ""),
        ("two/a.py", add),
    ]);
    fake_index(&root, "one", &["a.py"])?;
    fake_index(&root, "two", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    let (api, scope) = (&fake.api, &fake.scope);
    fake.set("index.rebuild_seconds", 1).await;
    api.viewer.open(scope, json!({}));
    let edit = |n: usize| {
        for project in ["one", "two"] {
            let text = format!("{add}{}", "#\n".repeat(n));
            std::fs::write(root.join(project).join("a.py"), text).unwrap();
        }
    };
    let current = || {
        let snapshot = api
            .code
            .reader(scope)
            .unwrap()
            .snapshot("WORKTREE")
            .unwrap();
        let all = crate::scip::Database::all(fake.data.path(), scope, &snapshot, None);
        let mut all: Vec<_> = all.iter().map(|db| db.project().to_owned()).collect();
        all.sort();
        all
    };
    let attached = async || {
        while api.keep(scope).await.is_none() {}
        current()
    };
    fake.build(json!({})).await?;
    fake.settled().await;
    // An index of an earlier state is left, as with a review.
    let shot = api.explore(json!({"path":root})).await?;
    api.exploration(shot["exploration_id"].as_str().unwrap())
        .await?;
    edit(1);
    assert_eq!(attached().await, ["one", "two"]);
    let one = (Some("python"), Some("one".into()));
    api.change_index(scope.clone(), "WORKTREE".into(), None, one)
        .await?;
    edit(2);
    assert_eq!(attached().await, ["two"]);
    // A request for the other one says nothing about it.
    fake.build(json!({"project":"two"})).await?;
    fake.settled().await;
    edit(3);
    assert_eq!(attached().await, ["two"]);
    fake.build(json!({"project":"one"})).await?;
    fake.settled().await;
    edit(4);
    assert_eq!(attached().await, ["one", "two"]);
    // The second one does not begin once somebody edits again.
    let wait = ["one/wait", "two/wait"].map(|p| root.join(p));
    for file in &wait {
        std::fs::write(file, "")?;
    }
    edit(5);
    assert_eq!(api.keep(scope).await, None, "it moved");
    let edits = async {
        let mut changes = api.builds.changed.subscribe();
        while api.builds.told(scope)["running"] == false {
            changes.changed().await.unwrap();
        }
        api.watches
            .looked(scope, "another tree", Duration::from_secs(1));
        wait.iter().try_for_each(std::fs::remove_file)
    };
    let (done, edited) = tokio::join!(api.keep(scope), edits);
    edited?;
    assert_eq!(done, None, "it waits again");
    assert_eq!(current().len(), 1);
    assert_eq!(attached().await, ["one", "two"]);
    // Nor once the setting is off.
    for file in &wait {
        std::fs::write(file, "")?;
    }
    edit(6);
    assert_eq!(api.keep(scope).await, None, "it moved");
    let off = async {
        let mut changes = api.builds.changed.subscribe();
        while api.builds.told(scope)["running"] == false {
            changes.changed().await.unwrap();
        }
        fake.set("index.rebuild_seconds", 0).await;
        wait.iter().try_for_each(std::fs::remove_file)
    };
    let (_, off) = tokio::join!(api.keep(scope), off);
    off?;
    assert_eq!(current().len(), 1);
    // Nor what waited for another repository while the window was closed.
    let build = Build::new(scope.clone(), super::recipe("python").unwrap(), "1".into());
    fake.set("index.rebuild_seconds", 1).await;
    let tree = api
        .code
        .reader(scope)?
        .snapshot("WORKTREE")?
        .tree()
        .to_owned();
    api.watches.next(scope, &tree);
    let again = super::current::Again {
        built: Default::default(),
        more: 0,
        detached: Default::default(),
        failed: Default::default(),
        without: Default::default(),
        tree,
    };
    assert!(api.wanted(&build, &again));
    let build = Build::new(
        "closed".into(),
        super::recipe("python").unwrap(),
        "1".into(),
    );
    api.watches.next("closed", &again.tree);
    assert!(!api.wanted(&build, &again));

    // A detach while a request runs outlasts it.
    std::fs::write(&wait[1], "")?;
    edit(7);
    fake.build(json!({})).await?;
    let one = (Some("python"), Some("one".into()));
    let mut changes = api.builds.changed.subscribe();
    while !current().contains(&"one".to_owned()) {
        changes.changed().await?;
    }
    api.change_index(scope.clone(), "WORKTREE".into(), None, one)
        .await?;
    std::fs::remove_file(&wait[1])?;
    fake.settled().await;
    edit(8);
    assert_eq!(attached().await, ["two"]);

    // A detach also ends the build of it that nobody asked for.
    fake.build(json!({"project":"one"})).await?;
    fake.settled().await;
    for file in &wait {
        std::fs::write(file, "")?;
    }
    edit(9);
    assert_eq!(api.keep(scope).await, None, "it moved");
    let detach = async {
        let mut changes = api.builds.changed.subscribe();
        while api.builds.told(scope)["running"] == false {
            changes.changed().await?;
        }
        let one = (Some("python"), Some("one".into()));
        let detached = api.change_index(scope.clone(), "WORKTREE".into(), None, one);
        assert_eq!(detached.await?["removed"], true);
        wait.iter().try_for_each(std::fs::remove_file)?;
        anyhow::Ok(())
    };
    let (_, detached) = tokio::join!(api.keep(scope), detach);
    detached?;
    assert_eq!(attached().await, ["two"]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_index_is_built_again_after_an_edit_but_never_in_a_loop() -> anyhow::Result<()> {
    use std::fs;
    let (_dir, root) = repository(&[
        (".gitignore", "index\nfail\nwait\n"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    let (api, scope) = (&fake.api, &fake.scope);
    fake.set("index.rebuild_seconds", 1).await;
    let edit = || {
        let mut text = fs::read_to_string(root.join("a.py")).unwrap();
        text.push_str("#\n");
        fs::write(root.join("a.py"), text).unwrap();
    };
    // What a window that looks starts, without the waiting.
    let looks = async || {
        for round in 0.. {
            assert!(round < 9, "a loop");
            if api.keep(scope).await.is_some() {
                break;
            }
        }
    };
    let last = async || {
        let list = fake.settled().await;
        let build = list["builds"].as_array().unwrap().last().cloned();
        build.map(|b| (b["id"].as_u64().unwrap(), b["state"].clone()))
    };
    api.viewer.open(scope, json!({}));
    looks().await;
    assert_eq!(last().await, None, "nobody asked for one yet");
    fake.build(json!({})).await?;
    let first = last().await.unwrap();
    let told = api.builds.told(scope);
    assert_eq!(told["ended"]["attached"], 1);
    edit();
    looks().await;
    let second = last().await.unwrap();
    assert!(second.0 > first.0 && second.1 == "attached", "{second:?}");
    assert_eq!(api.builds.told(scope), told, "a notice nobody waits for");
    // Without an edit there is nothing to do.
    looks().await;
    assert_eq!(last().await.unwrap(), second);

    // A build that writes a file that is not ignored.
    fs::write(root.join("log"), "")?;
    looks().await;
    let builds = || fs::read_to_string(root.join("log")).unwrap().len();
    assert_eq!(builds(), 3);
    looks().await;
    assert_eq!(builds(), 3);
    assert!(api.gave_up(scope));
    let shot = api.explore(json!({"path":root})).await?;
    let id = shot["exploration_id"].as_str().unwrap();
    let explored = api.saved_exploration(id).await?;
    let revision = rvw_core::Revision {
        payload: explored.payload,
        ..Default::default()
    };
    let list = crate::operations::Action::ListIndexers;
    let head = json!({"side":"head"});
    let panel = api
        .window_indexes(list, scope.clone(), revision, head)
        .await?;
    let why = panel["indexes"][0]["warnings"].to_string();
    assert!(why.contains("before the next edit"), "{panel}");
    // An edit gives it three tries again, after the last one and between two.
    edit();
    looks().await;
    assert_eq!(builds(), 3 + 3);
    api.watches.asked(scope, &[]);
    for _ in 0..2 {
        assert!(rebuilt(api, scope).await.is_none());
    }
    edit();
    looks().await;
    assert_eq!(builds(), 3 + 3 + 2 + 3);
    fs::remove_file(root.join("log"))?;

    // One that fails waits for an edit, and after three for a request.
    fake.build(json!({})).await?;
    fake.settled().await;
    fs::write(root.join("fail"), "")?;
    let mut before = 0;
    for failure in 1..5 {
        edit();
        looks().await;
        let (id, state) = last().await.unwrap();
        assert_eq!((id != before, state), (failure < 4, json!("failed")));
        before = id;
    }
    fs::remove_file(root.join("fail"))?;
    fake.build(json!({})).await?;
    fake.settled().await;

    // One that somebody asks for goes first.
    fs::write(root.join("wait"), "")?;
    edit();
    let asks = async {
        let mut changes = api.builds.changed.subscribe();
        while api.builds.told(scope)["running"] == false {
            changes.changed().await?;
        }
        let unasked = api.builds.list(Some(scope))?.last().unwrap().id;
        let asked = fake.build(json!({})).await?["build"]["id"].as_u64();
        assert!(asked > Some(unasked), "it does not wait for the other one");
        fs::remove_file(root.join("wait"))?;
        assert_eq!(last().await.unwrap(), (asked.unwrap(), json!("attached")));
        anyhow::Ok(())
    };
    let ((), asked) = tokio::join!(looks(), asks);
    asked?;
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn the_panel_says_what_a_build_would_lack_before_it_runs() -> anyhow::Result<()> {
    let require = "{\"dependencies\":{\"none\":\"1\"}}";
    let (_dir, root) = repository(&[("package.json", require), ("a.js", "")]);
    let fake = Fake::new(&root).await?;
    let shot = fake.api.explore(json!({"path":root})).await?;
    let id = shot["exploration_id"].as_str().unwrap();
    let revision = rvw_core::Revision {
        payload: fake.api.saved_exploration(id).await?.payload,
        ..Default::default()
    };
    let list = crate::operations::Action::ListIndexers;
    let head = json!({"side":"head"});
    let panel = fake
        .api
        .window_indexes(list, fake.scope.clone(), revision, head);
    let row = panel.await?["indexes"][0].clone();
    assert_eq!(row["state"], "parser", "{row}");
    assert!(
        row["warnings"].to_string().contains("No node_modules"),
        "{row}"
    );
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_build_that_attached_its_index_is_listed_once() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[("setup.py", ""), ("a.py", "fn add() {}\n")]);
    fake_index(&root, ".", &["a.py"])?;
    let Fake { data, api, scope } = Fake::new(&root).await?;
    let request = Build::new(scope.clone(), super::recipe("python").unwrap(), "1".into());
    let (mut build, _) = api.builds.start_one(request)?;
    let snapshot = api.code.reader(&scope)?.snapshot("WORKTREE")?;
    let mut inputs = crate::scip::Inputs::capture(&root, snapshot, Default::default(), "python")?;
    inputs.built.id = build.id;
    inputs.built.resolution.environment = "test".into();
    let index = data.path().join("index");
    std::fs::copy(root.join("index"), &index)?;
    api.attach_built(scope.clone(), index, inputs).await?;
    let states = async || -> anyhow::Result<Vec<Value>> {
        let action = crate::operations::Action::ListIndexers;
        let list = api.indexing(action, scope.clone(), json!({})).await?;
        let builds = list["builds"].as_array().unwrap().iter();
        Ok(builds.map(|b| b["state"].clone()).collect())
    };
    assert_eq!(states().await?, [json!(build.state)]);
    build.state = "attached";
    api.builds.finish(build, vec![]);
    assert_eq!(states().await?, ["attached"]);
    api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn every_index_attached_by_hand_is_listed() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        ("go.mod", "module example\n"),
        ("a.go", "package a\n"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    let fake = Fake::new(&root).await?;
    for (language, file) in [("go", "a.go"), ("python", "a.py")] {
        fake_index(&root, "..", &[file])?;
        let (scope, index) = (fake.scope.clone(), root.join("../index"));
        let only = (Some(language), None);
        let change = fake
            .api
            .change_index(scope, "WORKTREE".into(), Some(index), only);
        // It waits for another import to end.
        let running = fake.api.viewer.importing.clone().acquire_owned().await?;
        let (changed, ()) = tokio::join!(change, async { drop(running) });
        changed?;
    }
    let running = fake.api.viewer.importing.clone().acquire_owned().await?;
    tokio::time::pause();
    let detach = fake
        .api
        .change_index(fake.scope.clone(), "HEAD".into(), None, (None, None));
    let late = detach.await.unwrap_err().to_string();
    tokio::time::resume();
    drop(running);
    assert!(late.contains("still being imported"), "{late}");
    let list = fake.settled().await;
    let mut listed = names(&list["builds"]);
    listed.sort();
    assert_eq!(listed, ["go .", "python ."], "{list}");
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_project_detached_during_a_request_is_not_built_again() -> anyhow::Result<()> {
    let add = "fn add() {}\n";
    // Each index leaves out what is below it, which follows from it. The
    // project with the most files goes first.
    let (_dir, root) = repository(&[
        (".gitignore", "wait\n"),
        ("setup.py", ""),
        ("a.py", add),
        ("a/setup.py", ""),
        ("a/a.py", add),
        ("a/b.py", add),
        ("a/c.py", add),
        ("b/setup.py", ""),
        ("b/a.py", add),
        ("b/c/setup.py", ""),
        ("b/c/a.py", add),
    ]);
    for project in [".", "a", "b", "b/c"] {
        fake_index(&root, project, &["a.py"])?;
    }
    std::fs::write(root.join("b/wait"), "")?;
    let fake = Fake::new(&root).await?;
    let detach = async |project: Option<&str>| {
        let only = (Some("python"), project.map(str::to_owned));
        let scope = fake.scope.clone();
        let change = fake.api.change_index(scope, "WORKTREE".into(), None, only);
        change.await.is_ok_and(|v| v["removed"] == true)
    };
    fake.build(json!({})).await?;
    tokio::time::timeout(Duration::from_secs(20), async {
        while !detach(Some("a")).await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    // Neither this nor these stop the others.
    fake.api.builds.detach("another", None, None);
    fake.api.builds.detach(&fake.scope, Some("rust"), None);
    std::fs::remove_file(root.join("b/wait"))?;
    let list = fake.settled().await;
    assert_eq!(
        names(&list["builds"]),
        ["python .", "python b", "python b/c"],
        "{list}"
    );
    // That does not outlast the request.
    assert!(detach(None).await);
    fake.build(json!({})).await?;
    let list = fake.settled().await;
    let all = ["python .", "python a", "python b", "python b/c"];
    assert_eq!(names(&list["builds"]), all, "{list}");
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn one_request_builds_what_is_inside_the_last_project_to_fail() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        ("setup.py", ""),
        ("fail", ""),
        ("a.py", ""),
        ("in/setup.py", ""),
        ("in/a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, "in", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    fake.build(json!({})).await?;
    let list = fake.settled().await;
    assert_eq!(names(&list["builds"]), ["python . failed", "python in"]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_index_outdated_by_an_earlier_build_counts_towards_the_limit() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        ("a/tsconfig.json", "{}"),
        ("a/a.ts", "fn add() {}\n"),
        ("b/tsconfig.json", "{}"),
        ("b/a.ts", "fn add() {}\n"),
        ("native/a.rs", "fn add() {}\n"),
        ("native/lock", ""),
    ]);
    for (project, file) in [("a", "a.ts"), ("b", "a.ts"), ("native", "a.rs")] {
        fake_index(&root, project, &[file])?;
    }
    let fake = Fake::new(&root).await?;
    fake.build(json!({})).await?;
    fake.settled().await;
    std::fs::write(root.join("native/Cargo.toml"), "")?;
    fake.build(json!({"language":"typescript"})).await?;
    fake.settled().await;
    // The Rust build writes Cargo.lock, so neither index can be reused.
    fake.limit(2).await;
    let started = fake.build(json!({})).await?;
    assert_eq!(started["left_out"], json!([]));
    let list = fake.settled().await;
    assert_eq!(
        names(&list["builds"]),
        ["typescript b cancelled", "rust native", "typescript a"],
        "{list}"
    );
    let error = list["builds"][0]["error"].as_str().unwrap();
    assert!(error.contains("index.max_projects"), "{error}");
    assert_eq!(names(&list["parser"]), ["typescript b cancelled"]);
    // Those that can be reused leave room for what a failure makes due.
    std::fs::create_dir_all(root.join("c/in"))?;
    for file in ["setup.py", "fail", "a.py", "in/setup.py", "in/a.py"] {
        std::fs::write(root.join("c").join(file), "fn add() {}\n")?;
    }
    fake_index(&root, "c/in", &["a.py"])?;
    fake.build(json!({"language":"typescript"})).await?;
    fake.settled().await;
    fake.limit(3).await;
    fake.build(json!({})).await?;
    let list = fake.settled().await;
    let builds = names(&list["builds"]);
    assert!(builds.contains(&"python c/in".into()), "{list}");
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_directory_replaced_during_the_install_is_not_built() {
    let run = Run::new("exit 1", &[]);
    let outside = tempfile::tempdir().unwrap();
    let web = run.data.path().join("web");
    std::fs::create_dir(&web).unwrap();
    let ran = outside.path().join("ran");
    let body = gzip(format!("#!/bin/sh\necho > '{}'\n", ran.display()).as_bytes());
    let (link, target) = (web.clone(), outside.path().to_owned());
    let url = serve_after(body.clone(), body.len(), move || {
        let _ = std::fs::remove_dir(&link);
        let _ = std::os::unix::fs::symlink(&target, &link);
    });
    let start = Build::new("repo".into(), run.recipe, "1".into());
    let (build, cancel) = run.builds.start_one(start).ok().unwrap();
    let mut plan = run.plan(GIB, MINUTE);
    plan.project = "web".into();
    plan.release = release(&url, &body);
    let attach = async |_, _| Ok(Value::Null);
    let done = run
        .builds
        .attempt(build.id, &cancel.unwrap(), plan, attach)
        .await
        .unwrap();
    assert!(web.is_symlink());
    let error = done.error.unwrap_or_default();
    assert!(error.contains("no longer a directory"), "{error}");
    assert!(!ran.exists());
}

#[test]
fn cancelling_an_attached_build_still_ends_what_would_follow() {
    let builds = Builds::default();
    let new = || Build::new("repo".into(), &RECIPES[0], "1".into());
    let jobs = builds.start(&mut [new()]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    jobs[0].1.attach(file, &dir.path().join("index")).unwrap();
    builds.cancel("repo").unwrap();
    assert!(builds.finish(jobs[0].0.clone(), vec![new()]).is_empty());
}

/// What a window does about an index that nobody asked for: `looks` as its page does,
/// and `until` waits for the builds that follow.
struct Shown<'a>(&'a Fake, &'a Path);
impl Shown<'_> {
    fn reader(&self) -> rvw_git::Reader {
        self.0.api.code.reader(self.1.to_str().unwrap()).unwrap()
    }
    fn scope(&self) -> &str {
        self.1.to_str().unwrap()
    }
    /// Whether the window has an offer after it looked.
    fn looks(&self) -> bool {
        let api = &self.0.api;
        let now = self.reader().snapshot("WORKTREE").unwrap();
        let tree = now.tree().to_owned();
        api.viewer.open(self.scope(), json!({}));
        api.watches.waiting(self.scope());
        api.looked(&self.reader(), self.scope(), &tree, || Some(now));
        api.offers(self.scope())
    }
    async fn keeps(&self) {
        while self.0.api.keep(self.scope()).await.is_none() {}
    }
    fn projects(&self) -> Vec<String> {
        let all = crate::scip::built(self.0.data.path(), self.scope());
        let mut all: Vec<_> = all.into_iter().map(|(l, p)| format!("{l} {p}")).collect();
        all.sort();
        all.dedup();
        all
    }
    async fn wants(&self, repository: bool, answer: &str) {
        let change = json!({"changes":[{"key":"index.build","value":answer}]});
        let action = crate::operations::Action::Change;
        let reader = repository.then(|| self.reader());
        let settings = &self.0.api.settings;
        let saved = settings.execute(action, "test".into(), reader, change);
        saved.await.unwrap();
    }
    fn wish(&self) -> String {
        let value = self.0.api.settings().resolve(self.scope(), "index.build");
        value.0.as_str().unwrap().into()
    }
}

fn python_projects() -> (tempfile::TempDir, std::path::PathBuf) {
    let add = "fn add() {}\n";
    let (dir, root) = repository(&[
        (".gitignore", "index\nfail\nwait\n"),
        ("one/setup.py", ""),
        ("one/a.py", add),
        ("two/setup.py", ""),
        ("two/a.py", add),
    ]);
    for project in ["one", "two"] {
        fake_index(&root, project, &["a.py"]).unwrap();
    }
    (dir, root)
}

#[tokio::test]
async fn an_index_is_offered_once_and_a_yes_holds_for_the_repository() -> anyhow::Result<()> {
    let (_dir, root) = python_projects();
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let window = Shown(&fake, &root);
    // Two windows show the same offer, and nothing is built meanwhile.
    assert!(window.looks() && window.looks());
    window.keeps().await;
    assert!(window.projects().is_empty());
    // Asking for one project is no yes for the others, but ends the offer.
    let from_agent = |args: Value| {
        let mut args = args;
        args["repo"] = json!(root);
        args["environment"] = json!({"PATH":fake.data.path()});
        let mut all = crate::operations::OPERATIONS.iter();
        let op = all.find(|o| o.name == "build_index").unwrap();
        let caller = rvw_core::AgentSession::new("agent".into()).unwrap();
        fake.api.dispatch(op, caller, args)
    };
    from_agent(json!({"project":"one"})).await?;
    fake.settled().await;
    assert!(!window.looks());
    assert_eq!(window.wish(), "offer");
    let edit = |text: &str| {
        for project in ["one", "two"] {
            std::fs::write(root.join(project).join("a.py"), text).unwrap();
        }
    };
    edit("fn add() {}\n#1\n");
    window.looks();
    window.keeps().await;
    assert_eq!(window.projects(), ["python one"]);
    // A build of everything is one, also for what comes later.
    from_agent(json!({})).await?;
    fake.settled().await;
    assert_eq!(window.wish(), "always");
    std::fs::create_dir(root.join("three"))?;
    std::fs::write(root.join("three/setup.py"), "")?;
    std::fs::write(root.join("three/a.py"), "fn add() {}\n")?;
    fake_index(&root, "three", &["a.py"])?;
    window.looks();
    window.keeps().await;
    assert_eq!(
        window.projects(),
        ["python one", "python three", "python two"]
    );
    // But not beyond the limit, except for what was built before.
    fake.limit(3).await;
    std::fs::create_dir(root.join("four"))?;
    std::fs::write(root.join("four/setup.py"), "")?;
    std::fs::write(root.join("four/a.py"), "fn add() {}\n")?;
    fake_index(&root, "four", &["a.py"])?;
    window.looks();
    window.keeps().await;
    assert_eq!(window.projects().len(), 3);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn an_ignored_offer_and_a_no_do_not_come_back() -> anyhow::Result<()> {
    let (_dir, root) = python_projects();
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let window = Shown(&fake, &root);
    assert!(window.looks());
    // As after a restart.
    let again = crate::Api::open(fake.data.path(), 0, "a".repeat(64)).await?;
    let later = Fake {
        data: tempfile::tempdir()?,
        api: again,
        scope: fake.scope.clone(),
    };
    assert!(!Shown(&later, &root).looks(), "it was ignored");
    // Whoever says no is not asked, and nothing is built, also not what was before.
    fake.build(json!({})).await?;
    fake.settled().await;
    window.wants(true, "never").await;
    std::fs::write(root.join("one/a.py"), "fn add() {}\n#\n")?;
    let before = crate::scip::size(fake.data.path(), &fake.scope);
    assert!(!window.looks());
    window.keeps().await;
    assert_eq!(crate::scip::size(fake.data.path(), &fake.scope), before);
    let told = fake.api.explore(json!({"path":root})).await?;
    let entry = &told["navigation"][0];
    assert_eq!(entry["state"], "declined", "{told}");
    let text = entry["guidance"].as_str().unwrap();
    assert!(text.contains("do not offer one"), "{text}");
    // An agent's build is one build then. The person's own is a yes.
    fake.api
        .agreed(&fake.scope, "agent".into(), true, false)
        .await;
    assert_eq!(window.wish(), "never");
    fake.api
        .agreed(&fake.scope, "browser:1".into(), true, true)
        .await;
    assert_eq!(window.wish(), "always");
    later.api.shutdown().await;
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_worktree_has_the_answer_of_its_repository_and_no_file_in_it_can_give_one()
-> anyhow::Result<()> {
    let (dir, root) = python_projects();
    let run = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.arg("-C")
            .arg(&root)
            .args(["-c", "user.name=a", "-c", "user.email=a"]);
        let done = git.args(args).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    std::fs::create_dir(root.join(".review-master"))?;
    let own = "[index]\nbuild = \"always\"\n";
    std::fs::write(root.join(".review-master/config.toml"), own)?;
    run(&["add", "-A"]);
    run(&["commit", "-qm", "a"]);
    let linked = dir.path().canonicalize()?.join("linked");
    run(&["worktree", "add", "-q", linked.to_str().unwrap()]);
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let (main, other) = (Shown(&fake, &root), Shown(&fake, &linked));
    assert!(main.looks(), "its own file says always");
    main.keeps().await;
    assert!(main.projects().is_empty());
    assert!(!other.looks(), "one offer for both");
    // What was built in one before there was a setting is built in the other.
    for project in ["one", "two"] {
        fake_index(&linked, project, &["a.py"])?;
    }
    fake.build(json!({"project":"one"})).await?;
    fake.settled().await;
    other.keeps().await;
    assert_eq!(other.projects(), ["python one"]);
    main.wants(true, "always").await;
    assert!(!main.looks());
    other.looks();
    other.keeps().await;
    assert_eq!(other.projects(), ["python one", "python two"]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_build_that_fails_unasked_is_told_once_and_holds_up_no_other() -> anyhow::Result<()> {
    let (_dir, root) = python_projects();
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let window = Shown(&fake, &root);
    window.wants(false, "always").await;
    std::fs::write(root.join("one/fail"), "")?;
    let mut ended = vec![];
    for n in 0..5 {
        let text = format!("fn add() {{}}\n#{n}\n");
        std::fs::write(root.join("two/a.py"), text)?;
        assert!(!window.looks(), "nobody is asked");
        window.keeps().await;
        ended.push(fake.api.builds.told(&fake.scope)["ended"].clone());
        let snapshot = window.reader().snapshot("WORKTREE")?;
        let all = crate::scip::Database::all(fake.data.path(), &fake.scope, &snapshot, None);
        assert_eq!(all.len(), 1, "the other one is current");
    }
    assert_eq!(
        (&ended[0]["failed"], &ended[0]["unasked"]),
        (&json!(1), &json!(true))
    );
    assert!(ended.iter().all(|e| *e == ended[0]), "{ended:?}");
    // Three tries, until somebody asks.
    std::fs::remove_file(root.join("one/fail"))?;
    std::fs::write(root.join("two/a.py"), "fn add() {}\n")?;
    window.keeps().await;
    assert_eq!(window.projects(), ["python two"]);
    fake.build(json!({})).await?;
    fake.settled().await;
    assert_eq!(window.projects(), ["python one", "python two"]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn a_build_nobody_asked_for_leaves_the_machine_its_memory() -> anyhow::Result<()> {
    assert!(super::build::short([8 << 30, 900 << 20]) && !super::build::short([8 << 30, 2 << 30]));
    assert!(!super::build::short([2 << 30, 300 << 20]));
    let (_dir, root) = python_projects();
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let window = Shown(&fake, &root);
    window.wants(false, "always").await;
    *fake.api.builds.memory.lock().unwrap() = || Some([8 << 30, 1 << 20]);
    for project in ["one", "two"] {
        std::fs::write(root.join(project).join("wait"), "")?;
    }
    window.looks();
    let ends = tokio::time::timeout(Duration::from_secs(20), window.keeps());
    ends.await.expect("the build is stopped");
    let list = fake.settled().await;
    let error = list["builds"][0]["error"].as_str().unwrap_or_default();
    assert!(error.contains("almost no memory left"), "{list}");
    for project in ["one", "two"] {
        std::fs::remove_file(root.join(project).join("wait"))?;
    }
    fake.build(json!({})).await?;
    fake.settled().await;
    assert_eq!(window.projects(), ["python one", "python two"]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn packages_installed_after_a_build_failed_start_another() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        (".gitignore", "index\nfail\nnode_modules\n"),
        ("package.json", r#"{"dependencies":{"a":"1"}}"#),
        ("a.js", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.js"])?;
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let window = Shown(&fake, &root);
    window.wants(false, "always").await;
    std::fs::write(root.join("fail"), "")?;
    window.looks();
    window.keeps().await;
    let id = async || fake.settled().await["builds"][0]["id"].clone();
    let first = id().await;
    // The same would fail again.
    std::fs::remove_file(root.join("fail"))?;
    window.keeps().await;
    assert_eq!(id().await, first);
    std::fs::create_dir_all(root.join("node_modules/a"))?;
    window.keeps().await;
    assert_eq!(window.projects(), ["typescript ."]);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_window_that_stays_open_looks_for_installed_packages() {
    let watches = super::Watches::default();
    let mut starts = 0;
    for _ in 0..200 {
        let time = Duration::from_secs(10);
        if watches.looked("repo", "tree", time) || watches.due("repo", time) {
            starts += 1;
            watches.still("repo").await;
            assert_eq!(watches.next("repo", "tree"), Next::Build);
            assert!(watches.over("repo", "tree"));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert_eq!(starts, 4);
}

/// The last index of each project here.
fn last(fake: &Fake) -> Vec<crate::scip::Built> {
    crate::scip::builds(fake.data.path(), &fake.scope)
}

/// Whether a file here holds this.
fn holds(directory: &Path, text: &str) -> bool {
    let mut entries = std::fs::read_dir(directory).unwrap().map(|e| e.unwrap());
    entries.any(|entry| match entry.file_type().unwrap().is_dir() {
        true => holds(&entry.path(), text),
        false => {
            let bytes = std::fs::read(entry.path()).unwrap_or_default();
            bytes.windows(text.len()).any(|w| w == text.as_bytes())
        }
    })
}

#[tokio::test]
async fn a_build_nobody_asked_for_has_what_the_index_was_built_with() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        (".gitignore", "index\n"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let outside = tempfile::tempdir()?;
    std::fs::create_dir_all(outside.path().join("lib/python3.13/site-packages"))?;
    std::fs::write(outside.path().join("pyvenv.cfg"), "")?;
    let environment = json!({
        "PATH":fake.data.path(),
        "VIRTUAL_ENV":outside.path(),
        "HTTPS_PROXY":"http://me:hunter2@127.0.0.1:1",
        "GOPROXY":"http://me:hunter2@127.0.0.1:1",
    });
    let action = crate::operations::Action::BuildIndex;
    let shell = json!({"environment":environment});
    fake.api.indexing(action, fake.scope.clone(), shell).await?;
    fake.settled().await;
    let first = last(&fake)[0].clone();
    // The caller's environment is gone with the run.
    let fake = fake.restarted().await?;
    let window = Shown(&fake, &root);
    window.looks();
    window.keeps().await;
    assert_eq!(last(&fake)[0].id, first.id, "it was current");
    std::fs::write(root.join("a.py"), "fn add() {}\n#\n")?;
    window.looks();
    window.keeps().await;
    let second = last(&fake)[0].clone();
    assert_ne!(second.id, first.id);
    let settings = json!({"VIRTUAL_ENV":outside.path()});
    assert_eq!(second.resolution.settings, settings);
    // The same for the button.
    std::fs::write(root.join("a.py"), "fn add() {}\n##\n")?;
    let button = fake.api.indexing(action, fake.scope.clone(), json!({}));
    button.await?;
    fake.settled().await;
    let third = last(&fake)[0].clone();
    assert_ne!(third.id, second.id);
    assert_eq!(third.resolution.settings, settings);
    assert!(!holds(fake.data.path(), "hunter2"));

    // An index from before this was kept. Nobody knows all that it was built with.
    let stored = std::fs::read_dir(fake.data.path().join("scip"))?;
    let mut files = vec![];
    for entry in stored {
        let path = entry?.path();
        match path.is_dir() {
            true => files.extend(std::fs::read_dir(path)?.map(|e| e.unwrap().path())),
            false => files.push(path),
        }
    }
    for path in files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "sqlite"))
    {
        let forget = "UPDATE inputs SET build=json_remove(build,'$.owner','$.given')";
        let old = "UPDATE inputs SET build=json_set(build,'$.format',0)";
        for change in [forget, old] {
            rusqlite::Connection::open(path)?.execute(change, [])?;
        }
    }
    let fake = fake.restarted().await?;
    let window = Shown(&fake, &root);
    window.looks();
    window.keeps().await;
    assert!(
        !fake
            .api
            .watches
            .held(&fake.scope, &json!({"language":"python","project":"."}))
    );
    assert_eq!(last(&fake)[0].id, third.id, "it is current");
    std::fs::write(root.join("a.py"), "fn add() {}\n###\n")?;
    window.looks();
    window.keeps().await;
    assert_eq!(last(&fake)[0].id, third.id, "it stays as it is");
    let shot = fake.api.explore(json!({"path":root})).await?;
    let text = shot["navigation"][0]["guidance"].as_str().unwrap();
    assert!(!text.contains("builds it by itself"), "{text}");
    let id = shot["exploration_id"].as_str().unwrap();
    let revision = rvw_core::Revision {
        payload: fake.api.saved_exploration(id).await?.payload,
        ..Default::default()
    };
    let list = crate::operations::Action::ListIndexers;
    let head = json!({"side":"head"});
    let panel = fake
        .api
        .window_indexes(list, fake.scope.clone(), revision, head);
    let row = panel.await?["indexes"][0].clone();
    assert!(
        row["warnings"].to_string().contains("Run rvw index build"),
        "{row}"
    );
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn go_asks_no_server_without_the_settings_of_a_shell() -> anyhow::Result<()> {
    let (_dir, root) = repository(&[
        (".gitignore", "index\nlacks\nasked\n"),
        ("go.mod", "module a\n"),
        ("a.go", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.go"])?;
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let go = fake.data.path().join("go");
    let says = "#!/bin/sh\necho \"$GOPROXY $GONOPROXY $GOTOOLCHAIN $GOSUMDB $GOFLAGS\" >> asked\nif test \"$2\" = -e; then echo own.example/x; exit; fi";
    let script = std::fs::read_to_string(&go)?.replace("#!/bin/sh", says);
    let script = script.replace("echo '{}'", "echo \"{\\\"GOFLAGS\\\":\\\"$GOFLAGS\\\"}\"");
    std::fs::write(&go, script)?;
    let asked = || {
        let text = std::fs::read_to_string(root.join("asked")).unwrap();
        std::fs::remove_file(root.join("asked")).unwrap();
        let lines: HashSet<_> = text.lines().map(str::to_owned).collect();
        lines.into_iter().collect::<Vec<_>>()
    };
    let environment =
        json!({"PATH":fake.data.path(),"GOPROXY":"https://own.example","GOFLAGS":"-tags=a"});
    let action = crate::operations::Action::BuildIndex;
    let shell = json!({"environment":environment});
    fake.api.indexing(action, fake.scope.clone(), shell).await?;
    fake.settled().await;
    let own = ["https://own.example    -tags=a"];
    assert_eq!(asked(), own);
    let edit = |n: usize| std::fs::write(root.join("a.go"), format!("fn add() {{}}\n//{n}\n"));
    // One in the same run has them still.
    edit(1)?;
    let window = Shown(&fake, &root);
    window.looks();
    window.keeps().await;
    assert_eq!(asked(), own);
    // After a restart neither the timer nor the button asks.
    let fake = fake.restarted().await?;
    let window = Shown(&fake, &root);
    let offline = ["off none local off -tags=a"];
    edit(2)?;
    window.looks();
    window.keeps().await;
    assert_eq!(asked(), offline);
    std::fs::write(root.join("lacks"), "")?;
    edit(3)?;
    fake.api
        .indexing(action, fake.scope.clone(), json!({}))
        .await?;
    let failed = fake.settled().await["builds"][0].clone();
    assert_eq!(asked(), offline);
    assert!(
        failed["supply"]
            .as_str()
            .unwrap()
            .contains("Run rvw index build in a terminal"),
        "{failed}"
    );
    let error = failed["error"].as_str().unwrap();
    assert!(error.contains("Not loaded: own.example/x"), "{failed}");
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn undoing_a_yes_is_a_no() -> anyhow::Result<()> {
    let (_dir, root) = python_projects();
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    fake.build(json!({})).await?;
    fake.settled().await;
    fake.api
        .agreed(&fake.scope, "agent:a".into(), true, false)
        .await;
    assert_eq!(Shown(&fake, &root).wish(), "always");
    let undo = crate::operations::Action::Undo;
    let done = fake
        .api
        .settings
        .execute(undo, "browser:1".into(), None, json!({}));
    done.await?;
    let before = last(&fake).len();
    assert_eq!(before, 2, "what the agent built stays");
    std::fs::write(root.join("one/a.py"), "fn add() {}\n#\n")?;
    let fake = fake.restarted().await?;
    let window = Shown(&fake, &root);
    assert_eq!(window.wish(), "never");
    assert!(!window.looks());
    window.keeps().await;
    assert_eq!(last(&fake).len(), before);
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn another_repository_in_the_place_of_a_worktree_is_asked_for_itself() -> anyhow::Result<()> {
    let (dir, root) = python_projects();
    commit(&root);
    let place = dir.path().canonicalize()?.join("place");
    let git = |at: &Path, args: &[&str]| {
        let mut git = std::process::Command::new("git");
        assert!(git.arg("-C").arg(at).args(args).status().unwrap().success());
    };
    git(&root, &["worktree", "add", "-q", place.to_str().unwrap()]);
    for project in ["one", "two"] {
        fake_index(&place, project, &["a.py"])?;
    }
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    Shown(&fake, &root).wants(true, "always").await;
    let window = Shown(&fake, &place);
    window.looks();
    window.keeps().await;
    assert_eq!(window.projects().len(), 2);
    let count = || crate::scip::builds(fake.data.path(), window.scope()).len();
    let before = count();
    let shell = [("GOPRIVATE".into(), "corp.example".into())];
    fake.api.watches.asked(window.scope(), &shell);
    std::fs::remove_dir_all(&place)?;
    std::fs::create_dir_all(place.join("one"))?;
    git(&place, &["init", "-q"]);
    std::fs::write(place.join(".gitignore"), "index\n")?;
    std::fs::write(place.join("one/setup.py"), "")?;
    std::fs::write(place.join("one/a.py"), "fn add() {}\n# other\n")?;
    fake_index(&place, "one", &["a.py"])?;
    // Also while a wait of the old one has begun.
    window.keeps().await;
    assert_eq!(count(), before);
    assert!(window.looks(), "it has an offer of its own");
    assert!(fake.api.watches.environment(window.scope()).is_empty());
    window.keeps().await;
    assert_eq!(count(), before);
    fake.api.shutdown().await;
    Ok(())
}

/// A home directory with JDKs that only start, and one that does not.
fn jdk(at: &Path, version: &str, starts: bool) -> PathBuf {
    let home = at.join(format!("jdk-{version}"));
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(
        home.join("release"),
        format!("IMPLEMENTOR=\"x\"\nJAVA_VERSION=\"{version}\"\n"),
    )
    .unwrap();
    for program in ["java", "javac"] {
        let file = home.join("bin").join(program);
        std::fs::write(&file, format!("#!/bin/sh\nexit {}\n", i32::from(!starts))).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    home
}

#[tokio::test]
async fn java_uses_the_persons_own_jdk_if_it_is_new_enough_and_starts() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().canonicalize().unwrap();
    let [old, broken, good] = [("1.8.0_392", true), ("27", false), ("17.0.9", true)]
        .map(|(version, starts)| jdk(&at, version, starts));
    let vars = [
        ("JAVA_HOME", broken.clone().into_os_string()),
        ("PATH", good.join("bin").into_os_string()),
    ];
    let get = |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
    let mut found = java::jdks(get);
    // Whatever this machine has comes after these.
    found.truncate(2);
    assert_eq!(java::working_jdk(found).await.ok().unwrap().home, good);
    let vars = [("JAVA_HOME", old.into_os_string())];
    let get = |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
    let mut found = java::jdks(get);
    found.truncate(1);
    found.push(java::Jdk {
        home: broken,
        version: 27,
    });
    let error = java::working_jdk(found).await.err().unwrap();
    assert!(error.contains("JDK 8 at") && error.contains("too old"));
    assert!(error.contains("JDK 27 at") && error.contains("does not start"));
}

#[tokio::test]
async fn java_builds_a_private_copy_and_leaves_the_checkout_alone() -> anyhow::Result<()> {
    use std::fs;
    let add = "fn add() {}\n";
    let (dir, root) = repository(&[
        (
            ".gitignore",
            "target/\nlocal.properties\nmaven.config\nindex\nsays\nreal\nother\n",
        ),
        ("app/pom.xml", ""),
        ("app/core/pom.xml", ""),
        ("app/core/src/main/java/A.java", add),
        ("app/core/src/main/java/target/B.java", add),
        ("app/core/src/test/java/T.java", add),
        // Not executable and above the project, so scip-java would miss it.
        (
            "mvnw",
            // Some run the installed Maven, with the JDK chosen here.
            "test \"$1\" = compile && mkdir target && mvn && java && pwd > target/ran",
        ),
        ("app/local.properties", "x=1"),
        ("app/.mvn/maven.config", "-Plocal"),
        ("app/target/kept.xml", "kept"),
    ]);
    let git = |args: &[&str]| {
        let run = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(run.status.success(), "{args:?}");
        String::from_utf8(run.stdout).unwrap()
    };
    std::os::unix::fs::symlink("core", root.join("app/link"))?;
    git(&["add", "."]);
    git(&["commit", "-qm", "first"]);
    let head = git(&["rev-parse", "HEAD"]);
    git(&["worktree", "add", "-q", "other"]);
    fake_index(
        &root,
        "app",
        &["core/src/main/java/A.java", "target/gen/G.java"],
    )?;
    let fake = Fake::new(&root).await?;
    let program = {
        let r = super::recipe("java").unwrap();
        let release = fake.api.settings().value(&r.setting());
        install::target(r, fake.data.path(), &release).join(r.program)
    };
    let real = root.display();
    let script = |then: &str| -> std::io::Result<()> {
        fs::create_dir_all(program.parent().unwrap())?;
        let text = format!("#!/bin/sh\nset -e\n{then}\n");
        let hash = blake3::hash(text.as_bytes()).to_string();
        fs::write(&program, text)?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        fs::write(program.with_extension("hash"), hash)
    };
    script(&format!(
        "test \"$(cat local.properties)\" = x=1
        test ! -e target
        test -f core/src/main/java/target/B.java
        test \"$(cat .mvn/maven.config)\" = -Plocal
        test \"$(cd -P link && pwd)\" = \"$(cd -P core && pwd)\"
        test \"$(basename \"$(cd .. && pwd)\")\" = {}
        test \"$(git rev-parse HEAD)\" = {}
        test -z \"$(git status --porcelain)\"
        test \"$4\" = --build-tool=maven
        mvn compile
        test -s target/ran
        test \"$(command -v java)\" = \"$JAVA_HOME/bin/java\"
        echo built > '{real}/app/target/new.xml'
        test ! -e ../other
        echo >> '{real}/other/app/core/src/main/java/A.java'
        cp '{real}/app/index' \"$3\"",
        root.file_name().unwrap().display(),
        head.trim()
    ))?;
    let home = jdk(dir.path(), "21.0.1", true);
    let own = jdk(dir.path(), "28", false).join("bin");
    fs::copy(home.join("bin/java"), own.join("mvn"))?;
    let path = format!("{}:/usr/bin:/bin", own.display());
    let environment = json!({"JAVA_HOME":home,"PATH":path});
    let build = async || {
        let args = json!({"environment":environment,"project":"app"});
        let action = crate::operations::Action::BuildIndex;
        let scope = fake.scope.clone();
        let started = fake.api.indexing(action, scope, args).await.unwrap();
        assert_eq!(names(&started["builds"]), ["java app"]);
        let list = fake.settled().await;
        // Its modules are part of it.
        assert_ne!(names(&list["parser"]), ["java app/core"]);
        list["builds"][0].clone()
    };
    let built = build().await;
    assert_eq!(built["state"], "attached", "{built}");
    assert_eq!(built["attached"]["documents"], 1);
    assert_eq!(built["attached"]["skipped"], 1);
    let warnings = built["warnings"].to_string();
    assert!(
        warnings.contains("Source files without precise answers, 1 of 2: app/core/src/test"),
        "{warnings}"
    );
    assert_eq!(built["settings"]["build"], "mvnw");
    assert_eq!(built["settings"]["java"], 21);
    assert_eq!(git(&["status", "--porcelain"]), "");
    assert_eq!(
        fs::read_to_string(root.join("app/target/kept.xml"))?,
        "kept"
    );
    assert!(!root.join("app/target/ran").exists());
    let left = leftovers(program.parent().unwrap().parent().unwrap());
    assert_eq!(left.len(), 1, "{left:?}");

    // An ignored input counts, the build's own output does not.
    let id = built["id"].clone();
    assert_eq!(build().await["id"], id);
    fs::write(root.join("app/local.properties"), "x=1\n")?;
    let second = build().await["id"].clone();
    assert_ne!(second, id);
    fs::write(root.join("app/.mvn/maven.config"), "-Plocal\n")?;
    assert_ne!(build().await["id"], second);

    fs::write(root.join("app/core/src/main/java/A.java"), "class A {")?;
    let source = "echo \"[ERROR] $PWD/core/src/main/java/A.java:[1,10] reached end\"; exit 1";
    for (says, missing, shows) in [
        (
            source,
            "source that compiles",
            "app/core/src/main/java/A.java:[1,10]",
        ),
        (
            "echo '> Could not resolve all files for configuration'; exit 1",
            "own modules that is not installed, or a library",
            "writes target/ directories into the checkout",
        ),
        (
            "echo 'No SCIP shards found. This typically means'",
            "compiler output",
            "<executable>",
        ),
        ("true", "compiler output", "<executable>"),
        (
            "echo 'Downloading https://example.com/gradle.zip'
            echo 'Exception in thread \"main\" java.net.ConnectException: Connection refused'
            for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21; do echo '\tat x'; done
            exit 1",
            "could not be fetched",
            "ConnectException: Connection refused",
        ),
        (
            "echo 'Exception in thread \"main\" java.io.IOException: Downloading from https://example.com/gradle.zip failed: timeout (10000ms)'; exit 1",
            "could not be fetched",
            "failed: timeout",
        ),
        (
            "echo '[ERROR] A.java:[2,8] error while writing A: No space left on device'; exit 1",
            "disk space",
            "No space left",
        ),
        (
            "echo '[WARNING] Could not resolve old artifacts'
            echo 'warning: could not resolve'
            echo 'A.java:1: warning: could not resolve'
            echo '[ERROR] A.java:[1,10] reached end'; exit 1",
            "source that compiles",
            "[1,10] reached end",
        ),
        (
            "echo '[WARNING] A.java:[1,1] deprecated'; echo '[ERROR] killed'; exit 1",
            "",
            "[ERROR] killed",
        ),
    ] {
        script(says)?;
        let failed = build().await;
        assert_eq!(failed["state"], "failed", "{failed}");
        let named = failed["missing"].as_str().unwrap_or_default();
        assert!(
            named.contains(missing) && named.is_empty() == missing.is_empty(),
            "{failed}"
        );
        let error = failed["error"].as_str().unwrap();
        assert!(error.contains(shows), "{error}");
        assert!(!error.contains(".install-"), "{error}");
        let jdk = format!(
            "JDK 21 at {}. If the project needs another, set JAVA_HOME",
            home.display()
        );
        assert_eq!(error.contains(&jdk), missing.is_empty(), "{error}");
    }
    // A Gradle daemon has a session of its own, and what started it is gone.
    script(&format!(
        "(perl -MPOSIX -e 'POSIX::setsid(); sleep 30' & echo $! > '{0}/pid'; sleep 1.5)
        : > '{0}/left'; sleep 30",
        fake.data.path().display()
    ))?;
    use crate::operations::Action::{BuildIndex, CancelBuild};
    let args = json!({"environment":environment,"project":"app"});
    let scope = || fake.scope.clone();
    fake.api.indexing(BuildIndex, scope(), args).await?;
    while !fake.data.path().join("left").exists() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    fake.api.indexing(CancelBuild, scope(), json!({})).await?;
    fake.settled().await;
    let pid: i32 = fs::read_to_string(fake.data.path().join("pid"))?
        .trim()
        .parse()?;
    let start = std::time::Instant::now();
    // SAFETY: signal 0 only checks that the process exists.
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "it outlived the build"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    fs::remove_file(root.join("mvnw"))?;
    let bare = json!({"project":"app","environment":{"JAVA_HOME":home,"PATH":fake.data.path()}});
    fake.api.indexing(BuildIndex, scope(), bare).await?;
    let failed = fake.settled().await["builds"][0].clone();
    assert_eq!(failed["missing"], "Maven", "{failed}");

    // An installed Maven can share a directory with a JDK that does not work.
    fs::write(root.join("app/core/src/main/java/A.java"), add)?;
    let shared = jdk(fake.data.path(), "27", false).join("bin");
    fs::copy(home.join("bin/java"), shared.join("mvn"))?;
    script(&format!("mvn; java; cp '{real}/app/index' \"$3\""))?;
    let path = format!("{}:/usr/bin:/bin", shared.display());
    let args = json!({"project":"app","environment":{"JAVA_HOME":home,"PATH":path}});
    fake.api.indexing(BuildIndex, scope(), args).await?;
    let built = fake.settled().await["builds"][0].clone();
    assert_eq!(built["state"], "attached", "{built}");

    // Nothing shows whether a source outside the repository stayed the same.
    std::os::unix::fs::symlink(fake.data.path(), root.join("app/out"))?;
    fs::write(fake.data.path().join("O.java"), add)?;
    fake_index(&root, "app", &["core/src/main/java/A.java", "out/O.java"])?;
    let args = json!({"project":"app","environment":{"JAVA_HOME":home,"PATH":path}});
    fake.api.indexing(BuildIndex, scope(), args).await?;
    let failed = fake.settled().await["builds"][0].clone();
    let error = failed["error"].as_str().unwrap_or_default();
    assert!(error.contains("app/out/O.java stayed the same"), "{failed}");
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn java_builds_without_spaces_or_links_that_lead_out() -> anyhow::Result<()> {
    use std::{fs, os::unix::fs::symlink};
    let add = "fn add() {}\n";
    let (dir, root) = repository(&[
        (".gitignore", "out/\nindex\nmvnw\n"),
        ("we are/app/pom.xml", ""),
        ("we are/app/mvnw", "echo new > target/kept"),
        ("we are/app/A.java", add),
        ("we are/app/in/pom.xml", ""),
        ("we are/app/in/B.java", add),
        ("docs/fail", ""),
        ("we_are/README", ""),
        ("out/kept", "mine"),
    ]);
    let real = root.canonicalize()?;
    let links = root.join("docs");
    for (target, name) in [
        (real.join("out"), "../we are/app/target"),
        ("..".into(), "up"),
        (real.join("docs/up/we are"), "chain"),
        (
            format!("../../{}/docs", root.file_name().unwrap().display()).into(),
            "around",
        ),
        (real.join("later/file"), "later"),
        ("../..".into(), "away"),
        ("up/../../x".into(), "missing"),
        (dir.path().join("jdk-21"), "jdk"),
        ("../out/kept".into(), "notes"),
        ("/".into(), "root"),
        ("loop".into(), "loop"),
    ] {
        symlink(target, links.join(name))?;
    }
    let mut files = vec!["A.java".to_owned(), "in/B.java".into()];
    files.extend((0..18).map(|n| format!("N{n}.java")));
    for file in files[2..]
        .iter()
        .map(String::as_str)
        .chain(["Unbuilt.java"])
    {
        fs::write(root.join("we are/app").join(file), add)?;
    }
    let indexed: Vec<_> = files.iter().map(String::as_str).collect();
    fake_index(&root, "we are/app", &indexed)?;
    // As on macOS.
    let data = tempfile::Builder::new().prefix("rvw data ").tempdir()?;
    let fake = Fake::within(data, &root).await?;
    let r = super::recipe("java").unwrap();
    let release = fake.api.settings().value(&r.setting());
    let program = install::target(r, fake.data.path(), &release).join(r.program);
    fs::create_dir_all(program.parent().unwrap())?;
    let script = format!(
        "#!/bin/sh
        set -e
        case \"$(pwd -P)\" in *' '*) echo spaces; exit 1; esac
        copy=$(cd -P ../.. && pwd)
        cd \"$copy/docs\"
        for link in *; do test ! -L $link || echo \"$link $(readlink $link)\"; done
        test \"$(cd -P up && pwd)\" = \"$copy\"
        test -f chain/app/A.java
        cd - > /dev/null
        mvn
        # Bash 3.2 needs a JVM option there, even to print the version.
        for last; do :; done
        compiler=${{last#*executable=}}
        printf '#!/bin/sh\\ntest \"$1\" = -version && test \"${{2#-J}}\" != \"$2\"\\n' > \"${{compiler%/*}}/javac\"
        chmod +x \"${{compiler%/*}}/javac\"
        \"$compiler\" -version
        echo \"$PWD/A.java\"
        test ! -f \"$copy/docs/fail\"
        cp '{}/we are/app/index' \"$3\"
        ",
        root.display()
    );
    fs::write(&program, &script)?;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
    let hash = blake3::hash(script.as_bytes()).to_string();
    fs::write(program.with_extension("hash"), hash)?;
    let home = jdk(dir.path(), "21", true);
    let caches = dir.path().join("caches");
    let build = async |caches: &Path| {
        let args = json!({"project":"we are/app","environment":{"JAVA_HOME":home,"PATH":"/usr/bin:/bin","XDG_CACHE_HOME":caches}});
        let action = crate::operations::Action::BuildIndex;
        let started = fake.api.indexing(action, fake.scope.clone(), args).await;
        started.unwrap();
        fake.settled().await["builds"][0].clone()
    };
    let failed = build(&dir.path().join("my caches")).await;
    let error = failed["error"].as_str().unwrap();
    assert!(error.contains("XDG_CACHE_HOME"), "{error}");
    let failed = build(&caches).await;
    let error = failed["error"].as_str().unwrap();
    // The links that lead outside are not there.
    let said = "\naround docs\nchain we are\nlater later/file\nnotes ../out/kept\nup ..\nwe are/app/A.java\n";
    assert!(error.contains(said), "{error}");
    // The project inside it can be independent.
    let list = fake.settled().await;
    assert_eq!(
        names(&list["parser"]),
        ["java we are/app failed", "java we are/app/in"]
    );
    assert!(list["parser"][0]["warnings"].is_null(), "{list}");
    fs::remove_file(root.join("docs/fail"))?;
    let built = build(&caches).await;
    assert_eq!(built["state"], "attached", "{built}");
    assert_eq!(built["attached"]["documents"], 20);
    // A link that leads nowhere is not news.
    let warnings = built["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    let named = "docs/away, docs/jdk, docs/notes and 1 more.";
    assert!(
        warnings[0].as_str().unwrap().contains(named),
        "{warnings:?}"
    );
    assert_eq!(built["settings"]["build"], "we are/app/mvnw");
    assert_eq!(fs::read_to_string(root.join("out/kept"))?, "mine");
    assert!(leftovers(&caches.join("review-master")).is_empty());
    fake.api.shutdown().await;
    Ok(())
}

/// A Maven project whose indexer refuses source with "broken" in it. The JDK is
/// in the first directory.
async fn java_project() -> anyhow::Result<(tempfile::TempDir, PathBuf, Fake)> {
    use std::fs;
    let (dir, root) = repository(&[
        (".gitignore", "index\n"),
        ("pom.xml", ""),
        ("mvnw", ""),
        ("A.java", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["A.java"])?;
    let fake = Fake::new(&root).await?;
    let r = super::recipe("java").unwrap();
    let release = fake.api.settings().value(&r.setting());
    let program = install::target(r, fake.data.path(), &release).join(r.program);
    fs::create_dir_all(program.parent().unwrap())?;
    let script = format!(
        "#!/bin/sh\nif grep -q broken A.java; then echo \"[ERROR] $PWD/A.java:[2,1] class expected\"; exit 1; fi\ncp '{}/index' \"$3\"\n",
        root.display()
    );
    fs::write(&program, &script)?;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
    let hash = blake3::hash(script.as_bytes()).to_string();
    fs::write(program.with_extension("hash"), hash)?;
    fake.set("index.rebuild_seconds", 1).await;
    Ok((dir, root, fake))
}

#[tokio::test]
async fn java_source_that_does_not_compile_yet_is_tried_less_often() -> anyhow::Result<()> {
    use std::fs;
    let (dir, root, fake) = java_project().await?;
    let (api, scope) = (&fake.api, &fake.scope);
    api.viewer.open(scope, json!({}));
    let home = jdk(dir.path(), "21", true);
    let args = json!({"environment":{"JAVA_HOME":home,"PATH":"/usr/bin:/bin"}});
    let action = crate::operations::Action::BuildIndex;
    api.indexing(action, scope.clone(), args).await?;
    fake.settled().await;
    let told = api.builds.told(scope);
    assert_eq!(told["ended"]["attached"], 1, "{told}");
    let edit = async |text: String| {
        fs::write(root.join("A.java"), format!("fn add() {{}}\n{text}\n")).unwrap();
        rebuilt(api, scope).await;
        fake.settled().await["builds"][0].clone()
    };
    let mut before = json!(0);
    for n in 0..3 {
        assert_eq!(api.builds.told(scope), told, "a notice for each edit");
        let build = edit(format!("broken {n}")).await;
        assert_eq!(build["missing"], "source that compiles", "{build}");
        assert_ne!(build["id"], before);
        before = build["id"].clone();
    }
    // It is said once, and does not go on with each edit.
    let said = api.builds.told(scope);
    assert_eq!(
        (&said["ended"]["failed"], &said["ended"]["unasked"]),
        (&json!(1), &json!(true))
    );
    assert_eq!(edit("broken still".into()).await["id"], before);
    api.watches.rested(scope);
    assert_ne!(edit("broken later".into()).await["id"], before);
    assert_eq!(api.builds.told(scope), said);
    // Mended, it is built without anybody asking, if later.
    api.watches.rested(scope);
    assert_eq!(edit("done".into()).await["state"], "attached");
    fake.api.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn java_is_not_built_by_itself_with_less_than_before() -> anyhow::Result<()> {
    let (dir, root, fake) = java_project().await?;
    let home = jdk(dir.path(), "21", true);
    let build = async |fake: &Fake, options: Option<&str>| {
        let mut environment = json!({"JAVA_HOME":home,"PATH":"/usr/bin:/bin"});
        if let Some(options) = options {
            environment["MAVEN_ARGS"] = json!(options);
        }
        let args = json!({"environment":environment});
        let action = crate::operations::Action::BuildIndex;
        fake.api
            .indexing(action, fake.scope.clone(), args)
            .await
            .unwrap();
        fake.settled().await;
    };
    let edited = async |fake: &Fake, n: usize| {
        std::fs::write(root.join("A.java"), format!("fn add() {{}}\n//{n}\n")).unwrap();
        let window = Shown(fake, &root);
        window.looks();
        window.keeps().await;
        last(fake)[0].clone()
    };
    build(&fake, None).await;
    let first = last(&fake)[0].clone();
    let fake = fake.restarted().await?;
    let second = edited(&fake, 1).await;
    assert_ne!(second.id, first.id);
    assert_eq!(second.resolution.settings["JAVA_HOME"], json!(home));
    // Options can hold a password, so only that there were some is kept.
    build(&fake, Some("-Prelease -Dpassword=hunter2")).await;
    let third = last(&fake)[0].clone();
    assert_ne!(third.id, second.id);
    let fourth = edited(&fake, 2).await;
    assert_ne!(fourth.id, third.id, "this run has them still");
    let fake = fake.restarted().await?;
    assert_eq!(edited(&fake, 3).await.id, fourth.id);
    let entry = json!({"language":"java","project":"."});
    assert!(fake.api.watches.held(&fake.scope, &entry));
    assert!(!holds(fake.data.path(), "hunter2"));
    fake.api.shutdown().await;
    Ok(())
}

/// A virtual environment outside the project.
fn outside(at: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(at.join("lib/python3.13/site-packages"))?;
    std::fs::write(at.join("pyvenv.cfg"), "")
}

#[tokio::test]
async fn what_is_gone_since_the_last_build_does_not_stop_the_next_one() -> anyhow::Result<()> {
    let (dir, root) = repository(&[
        (".gitignore", "index\n.venv\n"),
        ("setup.py", ""),
        ("a.py", "fn add() {}\n"),
    ]);
    fake_index(&root, ".", &["a.py"])?;
    let fake = Fake::new(&root).await?;
    fake.set("index.rebuild_seconds", 1).await;
    let old = dir.path().canonicalize()?.join("old");
    outside(&old)?;
    let action = crate::operations::Action::BuildIndex;
    let shell = json!({"environment":{"PATH":fake.data.path(),"VIRTUAL_ENV":old}});
    fake.api.indexing(action, fake.scope.clone(), shell).await?;
    fake.settled().await;
    std::fs::remove_dir_all(&old)?;
    let fake = fake.restarted().await?;
    let window = Shown(&fake, &root);
    // With none in its place the index says what it lacks, and the next one too.
    let says = |fake: &Fake| {
        let warnings = last(fake)[0].warnings.join(" ");
        warnings.contains("Built without VIRTUAL_ENV")
            && warnings.contains("Run rvw index build in the shell")
    };
    for n in 0..2 {
        let before = last(&fake)[0].id;
        std::fs::write(root.join("a.py"), format!("fn add() {{}}\n#{n}\n"))?;
        window.looks();
        window.keeps().await;
        assert_ne!(last(&fake)[0].id, before);
        assert!(says(&fake), "{:?}", last(&fake)[0].warnings);
    }
    // The project's own takes its place, also for the button.
    outside(&root.join(".venv"))?;
    fake.api
        .indexing(action, fake.scope.clone(), json!({}))
        .await?;
    fake.settled().await;
    let built = last(&fake)[0].clone();
    assert_eq!(
        built.resolution.settings["VIRTUAL_ENV"],
        json!(root.join(".venv"))
    );
    assert!(!says(&fake), "{:?}", built.warnings);
    assert!(!built.given.iter().any(|(k, _)| k == "VIRTUAL_ENV"));
    fake.api.shutdown().await;
    Ok(())
}

#[test]
fn a_build_without_a_caller_has_what_is_still_there() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let at = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    std::fs::create_dir_all(at("there/toolchains/1.80-linux"))?;
    std::fs::create_dir_all(at("there/lib"))?;
    let own = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let given = |last: &[(String, String)], run: &[(String, String)]| {
        super::kept::given(Some(last), run, dir.path())
    };
    // The daemon's PATH comes after what is left of the kept one.
    let path = format!("{}:{}", at("gone"), at("there"));
    let found = given(&[own("PATH", &path)], &[]).environment[0].1.clone();
    let mut dirs = std::env::split_paths(&found);
    assert_eq!(dirs.next(), Some(at("there").into()));
    let daemon = std::env::var_os("PATH").unwrap();
    assert!(std::env::split_paths(&daemon).all(|d| std::env::split_paths(&found).any(|f| f == d)));
    let paths = [
        "RUSTUP_HOME",
        "CARGO_HOME",
        "GOENV",
        "GOWORK",
        "GOPATH",
        "GOMODCACHE",
        "GOROOT",
        "GOCACHE",
        "VIRTUAL_ENV",
        "JAVA_HOME",
        "MAVEN_USER_HOME",
        "GRADLE_USER_HOME",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "XDG_CACHE_HOME",
    ];
    for name in paths {
        let is = |v: &super::kept::Given| (v.environment.len(), v.kept.len(), v.gone.len());
        assert_eq!(
            is(&given(&[own(name, &at("there"))], &[])),
            (1, 1, 0),
            "{name}"
        );
        assert_eq!(
            is(&given(&[own(name, &at("gone"))], &[])),
            (0, 1, 1),
            "{name}"
        );
        // A caller since then has another one.
        let run = [own(name, &at("there"))];
        let new = given(&[own(name, &at("gone"))], &run);
        assert_eq!(
            (&new.environment[..], &new.kept[..]),
            (&run[..], &run[..]),
            "{name}"
        );
    }
    let toolchain = |version: &str| {
        let last = [
            own("RUSTUP_HOME", &at("there")),
            own("RUSTUP_TOOLCHAIN", version),
        ];
        given(&last, &[]).environment.len()
    };
    assert_eq!((toolchain("1.80"), toolchain("1.8")), (2, 1));
    for (name, value) in [("GOFLAGS", "-tags=a"), ("GOWORK", "off"), ("GOENV", "off")] {
        assert_eq!(given(&[own(name, value)], &[]).environment.len(), 1);
    }
    Ok(())
}

#[tokio::test]
async fn a_missing_program_is_sought_in_the_persons_shell() {
    const NEEDS: &[Need] = &[Need {
        program: "no-such-program",
        homes: &[],
        missing: "it",
        supply: "Install it.",
    }];
    let run = Run::new("exit 0", NEEDS);
    for shell in [true, false] {
        let start = Build::new("repo".into(), run.recipe, "1".into());
        let (build, cancel) = run.builds.start_one(start).unwrap();
        let mut plan = run.plan(GIB, MINUTE);
        plan.shell = shell;
        let attach = async |_, _| Ok(Value::Null);
        let done = run
            .builds
            .attempt(build.id, &cancel.unwrap(), plan, attach)
            .await
            .unwrap();
        let error = done.error.clone().unwrap();
        assert_eq!(
            error.contains("run rvw index build in the shell"),
            !shell,
            "{error}"
        );
        run.builds.finish(done, vec![]);
    }
}

/// A directory with a .NET SDK that only this test knows. It accepts every project
/// but one that asks for SDK 99, and runs these scripts for its commands.
fn dotnet(at: &Path, restore: &str, index: &str) -> std::io::Result<PathBuf> {
    use std::fs;
    let root = at.join("dotnet");
    fs::create_dir_all(root.join("shared/Microsoft.NETCore.App/9.0.4"))?;
    fs::create_dir_all(root.join("sdk/9.0.100"))?;
    fs::write(root.join("sdk/9.0.100/.version"), "x")?;
    let script = format!(
        "#!/bin/sh\nset -e\n\
        test \"$DOTNET_CLI_TELEMETRY_OPTOUT $MSBUILDDISABLENODEREUSE $DOTNET_CLI_USE_MSBUILD_SERVER\" = '1 1 0'\n\
        test \"$UseSharedCompilation $UseRazorBuildServer $EnableSourceControlManagerQueries\" = 'false false false'\n\
        case $1 in\n\
        --version) if test -f global.json; then echo 'Requested SDK version: 99.0.100'; exit 145; fi\n\
        echo 9.0.100 ;;\n\
        restore) {restore}\n;;\n\
        */tools/net9.0/any/scip-dotnet.dll) for last; do :; done\n{index}\n;;\n\
        *) exit 9 ;;\nesac\n"
    );
    fs::write(root.join("dotnet"), script)?;
    fs::set_permissions(root.join("dotnet"), fs::Permissions::from_mode(0o755))?;
    Ok(root)
}

#[tokio::test]
async fn csharp_says_which_sdk_is_missing() -> anyhow::Result<()> {
    let temporary = tempfile::tempdir()?;
    // The search follows links, and on macOS this directory is behind one.
    let dir = temporary.path().canonicalize()?;
    let own = dotnet(&dir, "", "")?;
    // Its only runtime is too old for scip-dotnet.
    let old = dir.join("old");
    std::fs::create_dir_all(old.join("shared/Microsoft.NETCore.App/6.0.36"))?;
    std::fs::create_dir_all(old.join("sdk"))?;
    std::fs::write(old.join("dotnet"), "")?;
    let ours = |vars: [(&str, &Path); 2]| {
        let get = move |k: &str| {
            let found = vars.iter().find(|(name, _)| *name == k);
            found.map(|(_, v)| v.as_os_str().to_owned())
        };
        let mut found = csharp::dotnets(get);
        found.retain(|d| d.root.starts_with(&dir));
        found
    };
    assert!(ours([("DOTNET_ROOT", &old), ("PATH", &old)]).is_empty());
    let found = ours([("DOTNET_ROOT", &old), ("PATH", &own)]);
    assert_eq!((found[0].tool, found[0].newer), ("net9.0", false));
    let (_, version) = csharp::sdk(found, &dir, &[]).await.ok().unwrap();
    assert_eq!(version, "9.0.100");
    std::fs::write(dir.join("global.json"), "{}")?;
    let found = ours([("DOTNET_ROOT", &own), ("PATH", &own)]);
    assert_eq!(found.len(), 1);
    let error = csharp::sdk(found, &dir, &[]).await.err().unwrap();
    assert!(
        error.contains("global.json asks for SDK 99.0.100"),
        "{error}"
    );
    Ok(())
}

#[tokio::test]
async fn csharp_builds_a_private_copy_and_says_what_msbuild_left_out() -> anyhow::Result<()> {
    use std::fs;
    let add = "fn add() {}\n";
    let project = "<TargetFrameworks>net8.0;net9.0</TargetFrameworks>";
    let (dir, root) = repository(&[
        (".gitignore", "obj/\nindex\npid\n"),
        ("src/All.sln", "\"A\\A.csproj\" \"T\\T.csproj\""),
        ("src/A.sln", "\"A\\A.csproj\""),
        ("src/A/A.csproj", project),
        ("src/A/A.cs", add),
        ("src/T/T.csproj", ""),
        ("src/T/T.cs", add),
        ("src/A/obj/kept", "kept"),
    ]);
    fake_index(&root, "src", &["A/A.cs", "T/T.cs"])?;
    let fake = Fake::new(&root).await?;
    let r = super::recipe("csharp").unwrap();
    let release = fake.api.settings().value(&r.setting());
    let program = install::target(r, fake.data.path(), &release).join(r.program);
    fs::create_dir_all(program.parent().unwrap())?;
    fs::write(&program, "")?;
    // It covers the whole installation, by path, mode and content.
    fs::write(
        program.with_extension("hash"),
        install::fingerprint(&program)?,
    )?;
    let real = root.display();
    let copy = format!("cp '{real}/src/index' \"$last\"");
    let start = async |restore: &str, index: &str| -> anyhow::Result<()> {
        let home = dotnet(dir.path(), restore, index)?;
        // Another input, so that no earlier build answers.
        let props = format!("<!-- {restore} {index} -->");
        fs::write(root.join("src/Directory.Build.props"), props)?;
        let args = json!({"environment":{"DOTNET_ROOT":home,"PATH":"/usr/bin:/bin"}});
        let action = crate::operations::Action::BuildIndex;
        let scope = fake.scope.clone();
        let started = fake.api.indexing(action, scope, args).await.unwrap();
        assert_eq!(names(&started["builds"])[0], "csharp src");
        Ok(())
    };
    let build = async |restore: &str, index: &str| -> anyhow::Result<Value> {
        start(restore, index).await?;
        let list = fake.settled().await;
        let mut builds = list["builds"].as_array().unwrap().iter();
        Ok(builds.find(|b| b["project"] == "src").unwrap().clone())
    };
    let failure = "msbuild: Workspace[0] Failure: Msbuild failed when processing the file 'T/T.csproj' with message: no (occurred 2 times)";
    let restore = "test ! -e A/obj; mkdir A/obj; echo > A/obj/project.assets.json";
    let built = build(
        restore,
        &format!("test \"$3 $4\" = \"$PWD/All.sln --skip-dotnet-restore\"\ntest -f A/obj/project.assets.json\n{copy}"),
    )
    .await?;
    assert_eq!(built["state"], "attached", "{built}");
    assert_eq!(built["attached"]["documents"], 2, "{built}");
    assert_eq!(built["settings"]["loads"], json!(["All.sln"]));
    let warnings = built["warnings"].to_string();
    assert!(warnings.contains("several frameworks"), "{warnings}");
    assert_eq!(fs::read_dir(root.join("src/A/obj"))?.count(), 1);

    let built = build("", &format!("echo \"{failure}\"\n{copy}")).await?;
    assert_eq!(built["state"], "attached", "{built}");
    let warnings = built["warnings"].to_string();
    assert!(warnings.contains("1: 'T/T.csproj': no"), "{warnings}");

    let nothing =
        format!("echo \"{failure}\"\necho 'but no documents were indexed.'\n: > \"$last\"");
    let failed = build("", &nothing).await?;
    assert_eq!(failed["state"], "failed", "{failed}");
    assert!(failed["error"].to_string().contains("T/T.csproj"));

    let refused = "echo 'x : error NU1301: Unable to load https://me:hunter2@host.test/s3cret/index.json for P'; exit 1";
    let failed = build(refused, "").await?;
    let text = failed.to_string();
    assert!(
        text.contains("NuGet packages that could not be restored") && text.contains("//host.test/"),
        "{text}"
    );
    assert!(!text.contains("hunter2") && !text.contains("s3cret"));

    let edit = format!("{copy}\necho // >> '{real}/src/A/A.cs'");
    let failed = build("", &edit).await?;
    let error = failed["error"].to_string();
    assert!(error.contains("src/A/A.cs changed"), "{failed}");

    let server =
        format!("sleep 60 &\necho $! > '{real}/pid.new'; mv '{real}/pid.new' '{real}/pid'\nwait");
    start("", &server).await?;
    while !root.join("pid").exists() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let action = crate::operations::Action::CancelBuild;
    let scope = fake.scope.clone();
    fake.api.indexing(action, scope, json!({})).await.unwrap();
    assert_eq!(fake.settled().await["builds"][0]["state"], "cancelled");
    let pid: i32 = fs::read_to_string(root.join("pid"))?.trim().parse()?;
    let until = tokio::time::Instant::now() + MINUTE;
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(tokio::time::Instant::now() < until, "a server still runs");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let left = leftovers(
        install::target(r, fake.data.path(), &release)
            .parent()
            .unwrap(),
    );
    assert_eq!(left.len(), 1, "{left:?}");
    fake.api.shutdown().await;
    Ok(())
}
