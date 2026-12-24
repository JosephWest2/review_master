use super::build::{Build, Builds, Plan};
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    sync::Arc,
    time::Duration,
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
            root: self.data.path().to_owned(),
            environment: vec![("PATH".into(), "/usr/bin:/bin".into())],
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
        "echo 'step one'\necho 'WARN `cargo metadata` failed and returning succeeded result with `--no-deps` error=error: failed to get `missing-path-dep` as a dependency of package `fixture`' >&2\nprintf index > \"$1\"",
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
    assert!(
        leftovers(&run.data.path().join("indexers"))
            .iter()
            .all(|f| f == "test")
    );
}

#[tokio::test]
async fn cancel_timeout_and_memory_each_end_the_whole_process_group() {
    let wait = "sleep 30 & echo $! > \"$(dirname \"$1\")/../pid\"; wait";
    let grow = "s=x; i=0; while [ $i -lt 26 ]; do s=$s$s; i=$((i+1)); done; sleep 30";
    for (script, memory, time, cancel, says) in [
        (
            wait,
            GIB,
            MINUTE,
            Some(Duration::from_millis(500)),
            "cancelled",
        ),
        (wait, GIB, Duration::from_secs(1), None, "ran longer than"),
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

#[test]
fn one_build_runs_at_a_time_and_a_repeat_request_joins_it() {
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
    let other = builds.start_one(Build::new("b".into(), recipe, "1".into()));
    assert!(other.err().unwrap().to_string().contains("running for a."));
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
    assert_eq!(
        builds.reused("repo").unwrap(),
        [(cached.language, ".".into())]
    );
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
    let start = tokio::time::Instant::now();
    assert!(builds.measure(b.id, std::future::pending()).await.is_none());
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(builds.list(None).unwrap()[0].warnings[0].contains("memory limit is not enforced"));
    assert!(!builds.list(None).unwrap()[0].finished());
    assert!(builds.cancel("repo").unwrap().is_some());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn linux_reads_the_group_without_ps() {
    // SAFETY: getpgrp takes no arguments and changes nothing.
    let group = unsafe { libc::getpgrp() };
    // Dropping a group ends it, and this one is the test's own.
    let own = std::mem::ManuallyDrop::new(build::Group::new(Some(group), false));
    assert!(own.resident().await.unwrap() > 0);
    let none = std::mem::ManuallyDrop::new(build::Group::new(Some(-2), false));
    assert!(none.resident().await.is_none());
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
    std::fs::write(root.join(".gitignore"), "base.json\n").unwrap();
    std::fs::write(root.join("package.json"), PACKAGE).unwrap();
    std::fs::write(root.join("pyproject.toml"), "").unwrap();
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
test -f "$1"
test "$2" = index
test "$3" = --output
test -f "$5" || { test "$5" = --environment && test -f "$6"; }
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
        (&json!("."), &json!("failed"))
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
    // What go says next, so the advice is for the message before.
    for (remedy, next) in [
        ("go.dev", "module lookup disabled"),
        ("go mod download", embed),
        ("Build or generate them", ""),
    ] {
        api.indexing(
            Action::BuildIndex,
            scope.clone(),
            json!({"environment":{"PATH":data.path()}}),
        )
        .await
        .unwrap();
        let result = api
            .indexing(Action::ListIndexers, scope.clone(), json!({"wait":true}))
            .await
            .unwrap();
        let build = &result["builds"][0];
        assert_eq!(build["state"], "failed");
        assert!(
            build["supply"].as_str().unwrap().contains(remedy),
            "{build}"
        );
        let go = data.path().join("go");
        std::fs::write(&go, format!("#!/bin/sh\ntest \"$GOPROXY\" = off || exit 0\nif [ \"$1\" = env ]; then echo '{{}}'; exit; fi\necho '{next}' >&2\nexit 1")).unwrap();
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
        echo 'invalid workspace' >&2
        exit 1
    fi
    if test "$3" = -json; then
        if test -e "${PATH%%:*}/missing"; then
            echo '{"Use":[{"DiskPath":"./unavailable"}]}'
            exit 0
        fi
        test "$4" != "$PWD/go.work"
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
        test "$GOFLAGS" = -mod=readonly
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
    assert!(bad["error"].as_str().unwrap().contains("invalid workspace"));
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
    assert_eq!(
        restarted.builds.reused(&scope)?,
        ["typescript", "python", "go"].map(|l| (l, ".".into()))
    );
    for i in 1..4 {
        assert_eq!(
            repeated["builds"][i]["id"], batch["builds"][i]["id"],
            "{repeated}"
        );
    }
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
        executable(&data.path().join("go"), "#!/bin/sh\necho '{}'\n")?;
        for (lang, arg) in [("rust", 4), ("typescript", 6), ("python", 4), ("go", 3)] {
            let r = super::recipe(lang).unwrap();
            let dir = install::target(r, data.path(), &api.settings().value(&r.setting()));
            fs::create_dir_all(&dir)?;
            let program = dir.join(r.program);
            let script = format!(
                "#!/bin/sh\nset -e\ntest ! -f fail\nwhile test -f wait; do /bin/sleep 0.05; done\nfor last; do :; done\n\
                 if test -d site; then found=; while read -r line || test \"$line\"; do\n\
                 case $line in */web/app/site*) case $line in */web/tsconfig.json*) found=1 ;; esac ;; esac; done < \"$last\"; test \"$found\"\n\
                 case $RVW_CONFIG in */web/tsconfig.json) ;; *) exit 1 ;; esac; fi\n\
                 if test -f lock && test ! -f Cargo.lock; then echo > Cargo.lock; fi\n\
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
    async fn limit(&self, projects: usize) {
        let change = json!({"changes":[{"key":"index.max_projects","value":projects}]});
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
        // The root index holds lib but not tools.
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
    assert_eq!(rows.iter().filter(|r| r["guidance"].is_string()).count(), 1);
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

    // A named project is built where another index already holds it.
    let named = build(json!({"project":"./lib/"})).await?;
    assert_eq!(names(&named["builds"]), ["python lib"]);
    assert!(names(&settled().await["builds"]).contains(&"python lib".into()));
    let only = (Some("python"), Some("lib".to_owned()));
    api.change_index(scope.clone(), "WORKTREE".into(), None, only)
        .await?;
    let list = settled().await;
    assert!(names(&list["builds"]).contains(&"python .".into()));
    assert!(!names(&list["builds"]).contains(&"python lib".into()));
    for project in ["..", "web/../lib", "a.py", "missing"] {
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
    let reused = api.builds.reused(&scope)?;
    assert!(reused.contains(&("rust", "native".into())));
    assert!(!reused.contains(&("python", ".".into())));
    assert!(crate::scip::repositories(fake.data.path()).contains(&scope));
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
    let line = "Projects inside this one without node_modules, 4: a, a/in, b and 1 more. ";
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
    for row in done["parser"].as_array().unwrap() {
        let warned = row["warnings"].is_array();
        assert_eq!(warned, row["project"] != "none", "{row}");
    }
    fake.api.shutdown().await;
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
    for row in first.as_array_mut().unwrap() {
        let warnings = row.as_object_mut().unwrap().remove("warnings");
        assert!(
            warnings.unwrap()[0]
                .as_str()
                .unwrap()
                .starts_with("No node_modules")
        );
    }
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
    for build in started["builds"].as_array().unwrap() {
        let warnings = build["warnings"].to_string();
        assert!(warnings.contains("No node_modules"), "{started}");
    }
    assert_eq!(started["left_out"], json!([]));
    let note = started["note"].as_str().unwrap();
    assert!(note.contains("not named here: 2."), "{note}");
    // Without a repository, the list would leave out one with no saved index.
    let call = format!("rvw index list --repo {}, or", fake.scope);
    assert!(note.contains(&call), "{note}");
    // Installed while its build was queued.
    std::fs::create_dir(root.join("web/node_modules"))?;
    std::fs::remove_file(root.join("wait"))?;
    let done = fake.settled().await;
    let warned = |i: usize| {
        let warnings = done["builds"][i]["warnings"].to_string();
        warnings.contains("No node_modules")
    };
    assert_eq!(
        names(&done["builds"]),
        ["typescript .", "typescript in/one", "typescript web"]
    );
    assert!(warned(0) && warned(1) && !warned(2), "{done}");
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
        change.await?;
    }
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
            "target/\nlocal.properties\nmaven.config\nindex\nsays\nreal\n",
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
        warnings.contains(
            "saw 1 of the project's 2 Java files. The others can belong to projects inside this one"
        ),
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
    // The index is nearly complete, and a link that leads nowhere is not news.
    let warnings = built["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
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
